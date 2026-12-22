use crate::error::{ImportError, SigilStitchError};
use crate::import::ImportGroup;
use crate::lang::CodeLang;

pub(crate) fn reject_aliases(
    lang: &dyn CodeLang,
    imports: &ImportGroup,
) -> Result<(), SigilStitchError> {
    if imports.entries().iter().any(|entry| entry.alias.is_some()) {
        return Err(ImportError::InvalidResolvedImports {
            language: lang.file_extension().to_string(),
            reason: "the current target import form cannot express a local alias".to_string(),
        }
        .into());
    }
    Ok(())
}

pub(crate) fn validate_identifier_aliases(
    lang: &dyn CodeLang,
    imports: &ImportGroup,
    is_valid: impl Fn(&str) -> bool,
) -> Result<(), SigilStitchError> {
    for alias in imports
        .entries()
        .iter()
        .filter_map(|entry| entry.alias.as_deref())
    {
        if !is_valid(alias) {
            return Err(ImportError::InvalidResolvedImports {
                language: lang.file_extension().to_string(),
                reason: format!("import alias {alias:?} is not a valid target identifier"),
            }
            .into());
        }
    }
    Ok(())
}

/// Words that cannot be used as an ES-module `ImportedBinding` (`BindingIdentifier[~Yield, +Await]`)
/// in JavaScript or TypeScript.
///
/// ES modules are always strict mode and allow top-level `await`, so reserved words,
/// strict-mode future reserved words, `await`, `yield`, `eval`, and `arguments` are
/// rejected as local import bindings. Contextual keywords (such as `type`, `from`,
/// `of`, `get`, `set`, `async`, `string`, `number`, `any`, `assert`, `defer`) remain
/// legal import bindings.
#[rustfmt::skip]
const ECMASCRIPT_IMPORT_BINDING_RESERVED: &[&str] = &[
    // ECMAScript reserved words (including `await` in the Module goal)
    "await", "break", "case", "catch", "class", "const", "continue", "debugger",
    "default", "delete", "do", "else", "enum", "export", "extends", "false",
    "finally", "for", "function", "if", "import", "in", "instanceof", "new",
    "null", "return", "super", "switch", "this", "throw", "true", "try",
    "typeof", "var", "void", "while", "with",
    // Strict-mode reserved words
    "implements", "interface", "let", "package", "private", "protected",
    "public", "static", "yield",
    // Strict-mode forbidden BindingIdentifier names
    "eval", "arguments",
];

pub(crate) fn is_ecmascript_identifier_name(name: &str) -> bool {
    let mut characters = name.chars();
    characters.next().is_some_and(|character| {
        character == '_' || character == '$' || unicode_id_start::is_id_start(character)
    }) && characters.all(|character| {
        character == '$'
            || character == '\u{200c}'
            || character == '\u{200d}'
            || unicode_id_start::is_id_continue(character)
    })
}

pub(crate) fn is_valid_ecmascript_import_binding(binding: &str) -> bool {
    is_ecmascript_identifier_name(binding) && !ECMASCRIPT_IMPORT_BINDING_RESERVED.contains(&binding)
}

pub(crate) fn ecmascript_namespace_alias(module: &str) -> String {
    crate::import::module_to_prefix(module)
}

pub(crate) fn validate_ecmascript_import_bindings(
    lang: &dyn CodeLang,
    language_name: &str,
    imports: &ImportGroup,
) -> Result<(), SigilStitchError> {
    let mut bindings = std::collections::HashSet::new();
    for entry in imports.entries() {
        if entry.is_side_effect {
            if entry.is_wildcard
                || !entry.name.is_empty()
                || entry.alias.is_some()
                || entry.is_type_only
            {
                return Err(ImportError::InvalidResolvedImports {
                    language: lang.file_extension().to_string(),
                    reason: format!(
                        "{language_name} side-effect import cannot carry a name, alias, wildcard, or type-only marker"
                    ),
                }.into());
            }
            continue;
        }
        let binding = if entry.is_wildcard {
            if !entry.name.is_empty() || entry.alias.is_some() || entry.is_type_only {
                return Err(ImportError::InvalidResolvedImports {
                    language: lang.file_extension().to_string(),
                    reason: format!(
                        "{language_name} wildcard import cannot carry a name, alias, or type-only marker"
                    ),
                }.into());
            }
            ecmascript_namespace_alias(&entry.module)
        } else {
            if !is_ecmascript_identifier_name(&entry.name) {
                return Err(ImportError::InvalidResolvedImports {
                    language: lang.file_extension().to_string(),
                    reason: format!(
                        "{language_name} imported export name {:?} is not a valid identifier name",
                        entry.name
                    ),
                }
                .into());
            }
            entry.resolved_name().to_string()
        };
        if !is_valid_ecmascript_import_binding(&binding) {
            return Err(ImportError::InvalidResolvedImports {
                language: lang.file_extension().to_string(),
                reason: format!(
                    "{language_name} import binding {binding:?} is not a valid identifier"
                ),
            }
            .into());
        }
        if !bindings.insert(binding.clone()) {
            return Err(ImportError::InvalidResolvedImports {
                language: lang.file_extension().to_string(),
                reason: format!(
                    "multiple {language_name} imports produce the local binding {binding:?}"
                ),
            }
            .into());
        }
    }
    Ok(())
}
