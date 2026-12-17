//! C language implementation.

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::import::{ImportEntry, ImportGroup};
use crate::lang::capability::{
    FunctionCapability, FunctionCapabilityProfile, FunctionContext, FunctionForm,
    LanguageCapabilities, TypeCapability, TypeDeclarationCapability, TypeKindCapabilityProfile,
    VariantCapability, VariantCapabilityProfile,
};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};
#[expect(
    deprecated,
    reason = "re-export or import released compatibility inputs"
)]
use crate::spec::where_spec::TypeParamSpec;
use crate::type_name::TypeName;

/// C language implementation.
///
/// Field declarations reject known predefined macros (such as `__FILE__`)
/// and selected compiler built-ins. This does not model every toolchain, user
/// macro, or included header. Ordinary name references still allow macro use.
///
/// C-specific behaviors:
/// - Type-before-name declarations (`int count`, not `count: int`)
/// - Return type as prefix (`int add(int a, int b)`)
/// - `#include` directives (system `<>` vs local `""`)
/// - Semicolons after statements and after struct/enum closing braces
/// - No function keyword (no `fn`/`func`/`def`)
/// - No visibility keywords, generics, or inheritance
/// - `/* ... */` doc comments
///
/// # Import conventions
///
/// Use [`crate::type_name::TypeName::importable`] with the header path as the module:
/// ```text
/// TypeName::importable("stdio.h", "printf")    // #include <stdio.h>
/// TypeName::importable("./config.h", "Config")  // #include "config.h"
/// ```
///
/// System headers (no `./` or `../` prefix) get `#include <...>`.
/// Local headers (starting with `./` or `../`) get `#include "..."`.
///
/// # Header guards
///
/// Use `FileSpec::header` for `#pragma once` or include guards:
/// ```text
/// fb.header(CodeBlock::of("#pragma once", ()).unwrap());
/// ```
#[derive(Debug, Clone)]
pub struct C {
    /// Indent with this string (default: "    " — 4 spaces).
    pub indent: String,
    /// File extension (default: "c"). Set to "h" for header files.
    pub extension: String,
}

impl Default for C {
    fn default() -> Self {
        Self {
            indent: "    ".to_string(),
            extension: "c".to_string(),
        }
    }
}

impl C {
    /// Create a new C language instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Create a C configured for header files (.h extension).
    pub fn header() -> Self {
        Self {
            indent: "    ".to_string(),
            extension: "h".to_string(),
        }
    }

    /// Set the indent string (e.g., `"    "` for 4-space default, `"\t"` for tabs).
    pub fn with_indent(mut self, s: &str) -> Self {
        self.indent = s.to_string();
        self
    }

    /// Set the file extension (e.g., `"c"` or `"h"`).
    pub fn with_extension(mut self, s: &str) -> Self {
        self.extension = s.to_string();
        self
    }
}

const C_RESERVED: &[&str] = &[
    "auto",
    "break",
    "case",
    "char",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extern",
    "float",
    "for",
    "goto",
    "if",
    "inline",
    "int",
    "long",
    "register",
    "restrict",
    "return",
    "short",
    "signed",
    "sizeof",
    "static",
    "struct",
    "switch",
    "typedef",
    "union",
    "unsigned",
    "void",
    "volatile",
    "while",
    // C11 additions
    "_Alignas",
    "_Alignof",
    "_Atomic",
    "_Bool",
    "_Complex",
    "_Generic",
    "_Imaginary",
    "_Noreturn",
    "_Static_assert",
    "_Thread_local",
];

/// Returns true if the header path looks like a system header (no `./` or `../` prefix).
fn is_system_header(module: &str) -> bool {
    !module.starts_with("./") && !module.starts_with("../")
}

/// Strip leading `./` from local header paths for the `#include` directive.
fn strip_local_prefix(module: &str) -> &str {
    module.strip_prefix("./").unwrap_or(module)
}

#[deny(deprecated)]
impl RendererLang for C {
    fn lower_type_name(
        &self,
        type_name: &crate::type_name::TypeName,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::type_name_lowering::c(type_name)
    }
    fn file_extension(&self) -> &str {
        &self.extension
    }

    fn reserved_words(&self) -> &[&str] {
        C_RESERVED
    }

    fn render_string_literal(&self, s: &str) -> String {
        crate::lang::escape_double_quoted_string(s, "\\000")
    }

    fn line_comment_prefix(&self) -> &str {
        "//"
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn type_presentation(&self) -> crate::lang::config::TypePresentationConfig<'_> {
        crate::lang::config::TypePresentationConfig {
            optional: crate::type_name::TypePresentation::Postfix { suffix: "*" },
            pointer: crate::type_name::TypePresentation::Postfix { suffix: "*" },
            reference: crate::type_name::TypePresentation::Surround {
                prefix: "const ",
                suffix: "*",
            },
            reference_mut: crate::type_name::TypePresentation::Postfix { suffix: "*" },
            function: crate::type_name::FunctionPresentation {
                arrow: "",
                return_first: true,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn generic_syntax(&self) -> crate::lang::config::GenericSyntaxConfig<'_> {
        crate::lang::config::GenericSyntaxConfig {
            constraint_keyword: "",
            constraint_separator: "",
            context_bound_keyword: "",
            ..Default::default()
        }
    }

    fn indent_unit(&self) -> &str {
        &self.indent
    }

    fn render_statement_end(&self) -> Result<&str, crate::error::SigilStitchError> {
        Ok(";")
    }

    fn render_block_open(
        &self,
        _intent: crate::code_node::BlockIntent,
        _condition: &str,
    ) -> Result<&str, crate::error::SigilStitchError> {
        Ok(" {")
    }

    fn render_block_close(
        &self,
        _intent: crate::code_node::BlockIntent,
        _condition: &str,
    ) -> Result<&str, crate::error::SigilStitchError> {
        Ok("}")
    }

    fn render_branch_transition(
        &self,
        _intent: crate::code_node::BlockIntent,
        _condition: &str,
    ) -> Result<String, crate::error::SigilStitchError> {
        Ok("} ".to_string())
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn block_syntax(&self) -> crate::lang::config::BlockSyntaxConfig<'_> {
        crate::lang::config::BlockSyntaxConfig {
            indent_unit: &self.indent,
            field_terminator: ";",
            type_close_terminator: ";",
            ..Default::default()
        }
    }
}

const C_RECORD_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] =
    &[TypeDeclarationCapability::Attributes];
const C_RECORD_CAPABILITIES: &[TypeCapability] = &[TypeCapability::RecordFields];
const C_ENUM_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] =
    &[TypeDeclarationCapability::Attributes];
const C_ENUM_CAPABILITIES: &[TypeCapability] = &[TypeCapability::Variants];
const C_TYPES: &[TypeKindCapabilityProfile] = &[
    TypeKindCapabilityProfile::new(
        TypeKind::Struct,
        C_RECORD_DECLARATION_CAPABILITIES,
        C_RECORD_CAPABILITIES,
    ),
    // Class is represented as a C struct.
    TypeKindCapabilityProfile::new(
        TypeKind::Class,
        C_RECORD_DECLARATION_CAPABILITIES,
        C_RECORD_CAPABILITIES,
    ),
    // Interface/Trait are represented as C structs.
    TypeKindCapabilityProfile::new(
        TypeKind::Interface,
        C_RECORD_DECLARATION_CAPABILITIES,
        C_RECORD_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Trait,
        C_RECORD_DECLARATION_CAPABILITIES,
        C_RECORD_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Enum,
        C_ENUM_DECLARATION_CAPABILITIES,
        C_ENUM_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(TypeKind::TypeAlias, &[], &[]),
];

const C_VARIANTS: &[VariantCapabilityProfile] = &[VariantCapabilityProfile::new(
    TypeKind::Enum,
    &[
        VariantCapability::Discriminant,
        VariantCapability::Attributes,
    ],
)];

const C_TOP_LEVEL_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    // Attributes = __attribute__((...))
    FunctionCapability::Attributes,
    // ExplicitReturns = C result type
    FunctionCapability::ExplicitReturns,
    // TypedParameters = C parameter declarations
    FunctionCapability::TypedParameters,
    // StaticFunction = internal-linkage function
    FunctionCapability::StaticFunction,
];
const C_FUNCTIONS: &[FunctionCapabilityProfile] = &[FunctionCapabilityProfile::new(
    FunctionContext::TopLevel,
    FunctionForm::Function,
    C_TOP_LEVEL_FUNCTION_CAPABILITIES,
)
.with_required_capabilities(&[
    FunctionCapability::ExplicitReturns,
    FunctionCapability::TypedParameters,
])];

impl CodeLang for C {
    fn validate_function(
        &self,
        function: crate::lang::FunctionIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::c_function_lowering::validate_returns(self, function)
    }

    fn validate_resolved_imports(
        &self,
        imports: &crate::import::ImportGroup,
    ) -> Result<(), crate::error::SigilStitchError> {
        crate::lang::import_validation::reject_aliases(self, imports)
    }
    fn capabilities(&self) -> LanguageCapabilities<'_> {
        LanguageCapabilities::strict()
            .with_types(C_TYPES)
            .with_functions(C_FUNCTIONS)
            .with_variants(C_VARIANTS)
            .with_fields(crate::lang::field_lowering::c::PROFILES)
    }

    fn validate_type(&self, type_: crate::lang::TypeIntent<'_>) -> Result<(), SigilStitchError> {
        crate::lang::type_lowering::c::validate(self, type_)
    }

    fn lower_type(
        &self,
        type_: crate::lang::ValidatedType<'_>,
    ) -> Result<Vec<CodeBlock>, SigilStitchError> {
        crate::lang::type_lowering::c::lower(self, type_)
    }

    fn lower_function(
        &self,
        function: crate::spec::fun_spec::ValidatedFunction<'_>,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::c_function_lowering::lower(self, function)
    }

    fn validate_fields(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::field_lowering::c::validate(self, fields)
    }

    fn collect_field_validation_errors(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        crate::lang::field_lowering::c::collect_validation_errors(self, fields, errors);
    }

    fn lower_fields(
        &self,
        fields: crate::lang::ValidatedFields<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::field_lowering::c::lower(self, fields)
    }

    fn lower_variants(
        &self,
        variants: crate::lang::ValidatedVariants<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::variant_lowering::c::lower(self, variants)
    }

    fn function_visibility_is_valid(
        &self,
        context: FunctionContext,
        _form: FunctionForm,
        is_static: bool,
        visibility: Visibility,
    ) -> bool {
        context == FunctionContext::TopLevel
            && match visibility {
                Visibility::Inherited => true,
                Visibility::Public => !is_static,
                Visibility::Private => is_static,
                Visibility::Protected | Visibility::PublicCrate | Visibility::PublicSuper => false,
            }
    }

    fn render_imports(&self, imports: &ImportGroup) -> String {
        if imports.entries().is_empty() {
            return String::new();
        }

        // Deduplicate to header-level: C includes entire headers, not symbols.
        let mut seen = std::collections::BTreeSet::new();
        let mut system_headers: Vec<&ImportEntry> = Vec::new();
        let mut local_headers: Vec<&ImportEntry> = Vec::new();

        for entry in imports.entries() {
            if seen.contains(&entry.module) {
                continue;
            }
            seen.insert(&entry.module);
            if is_system_header(&entry.module) {
                system_headers.push(entry);
            } else {
                local_headers.push(entry);
            }
        }

        system_headers.sort_by_key(|e| &e.module);
        local_headers.sort_by_key(|e| &e.module);

        let mut lines: Vec<String> = Vec::new();

        for entry in &system_headers {
            lines.push(format!("#include <{}>", entry.module));
        }

        if !system_headers.is_empty() && !local_headers.is_empty() {
            lines.push(String::new());
        }

        for entry in &local_headers {
            lines.push(format!(
                "#include \"{}\"",
                strip_local_prefix(&entry.module)
            ));
        }

        lines.join("\n")
    }

    fn render_doc_comment(&self, lines: &[&str]) -> String {
        if lines.len() == 1 {
            format!("/* {} */", lines[0])
        } else {
            let mut result = String::from("/*");
            for line in lines {
                result.push('\n');
                if line.is_empty() {
                    result.push_str(" *");
                } else {
                    result.push_str(" * ");
                    result.push_str(line);
                }
            }
            result.push_str("\n */");
            result
        }
    }

    fn render_visibility(&self, _vis: Visibility, _ctx: DeclarationContext) -> &str {
        // C has no visibility keywords.
        ""
    }

    fn function_keyword(&self, _ctx: DeclarationContext) -> &str {
        // C has no function keyword.
        ""
    }

    fn type_keyword(&self, kind: TypeKind) -> &str {
        match kind {
            TypeKind::Struct | TypeKind::Class => "struct",
            TypeKind::Enum => "enum",
            TypeKind::Interface | TypeKind::Trait => "struct",
            TypeKind::TypeAlias => "typedef",
            TypeKind::Newtype => "typedef",
        }
    }

    fn methods_inside_type_body(&self, _kind: TypeKind) -> bool {
        false
    }

    fn render_newtype_line(&self, _visibility: &str, name: &str, inner: &str) -> String {
        format!("typedef {inner} {name};")
    }

    #[expect(
        deprecated,
        reason = "retain released compatibility metadata and hooks"
    )]
    fn emit_newtype_decl(
        &self,
        _visibility: &str,
        name: &str,
        _type_params: &[TypeParamSpec],
        inner: &TypeName,
    ) -> Result<CodeBlock, SigilStitchError> {
        CodeBlock::of(&format!("typedef %T {name};"), inner.clone())
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn optional_field_style(&self) -> crate::lang::config::OptionalFieldStyle {
        crate::lang::config::OptionalFieldStyle::TypePrefix("*")
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn function_syntax(&self) -> crate::lang::config::FunctionSyntaxConfig<'_> {
        crate::lang::config::FunctionSyntaxConfig {
            return_type_separator: " ",
            ..Default::default()
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn type_decl_syntax(&self) -> crate::lang::config::TypeDeclSyntaxConfig<'_> {
        crate::lang::config::TypeDeclSyntaxConfig {
            type_before_name: true,
            return_type_is_prefix: true,
            type_alias_target_first: true,
            ..Default::default()
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn enum_and_annotation(&self) -> crate::lang::config::EnumAndAnnotationConfig<'_> {
        crate::lang::config::EnumAndAnnotationConfig {
            annotation_prefix: "__attribute__((",
            annotation_suffix: "))",
            ..Default::default()
        }
    }
}

#[cfg(test)]
#[expect(deprecated, reason = "0.6.8 compatibility assertions")]
mod tests {
    use super::*;

    #[test]
    fn test_file_extension() {
        let c = C::new();
        assert_eq!(c.file_extension(), "c");
    }

    #[test]
    fn test_header_extension() {
        let c = C::header();
        assert_eq!(c.file_extension(), "h");
    }

    #[test]
    fn test_escape_reserved() {
        let c = C::new();
        assert_eq!(c.escape_reserved("int"), "int_");
        assert_eq!(c.escape_reserved("struct"), "struct_");
        assert_eq!(c.escape_reserved("name"), "name");
    }

    #[test]
    fn test_render_imports_system() {
        let c = C::new();
        let imports = ImportGroup::from(vec![ImportEntry {
            module: "stdio.h".into(),
            name: "printf".into(),
            alias: None,
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        assert_eq!(c.render_imports(&imports), "#include <stdio.h>");
    }

    #[test]
    fn test_render_imports_local() {
        let c = C::new();
        let imports = ImportGroup::from(vec![ImportEntry {
            module: "./config.h".into(),
            name: "Config".into(),
            alias: None,
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        assert_eq!(c.render_imports(&imports), "#include \"config.h\"");
    }

    #[test]
    fn test_render_imports_grouped() {
        let c = C::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "stdio.h".into(),
                name: "printf".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "stdlib.h".into(),
                name: "malloc".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "./config.h".into(),
                name: "Config".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        let output = c.render_imports(&imports);
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines[0], "#include <stdio.h>");
        assert_eq!(lines[1], "#include <stdlib.h>");
        assert_eq!(lines[2], "");
        assert_eq!(lines[3], "#include \"config.h\"");
    }

    #[test]
    fn test_render_imports_dedup() {
        let c = C::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "stdio.h".into(),
                name: "printf".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "stdio.h".into(),
                name: "fprintf".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        assert_eq!(c.render_imports(&imports), "#include <stdio.h>");
    }

    #[test]
    fn test_doc_comment_single() {
        let c = C::new();
        assert_eq!(
            c.render_doc_comment(&["A brief description."]),
            "/* A brief description. */"
        );
    }

    #[test]
    fn test_doc_comment_multi() {
        let c = C::new();
        let doc = c.render_doc_comment(&["Configuration struct.", "", "Thread-safe."]);
        assert!(doc.starts_with("/*"));
        assert!(doc.ends_with(" */"));
        assert!(doc.contains(" * Configuration struct."));
        assert!(doc.contains(" *\n"));
        assert!(doc.contains(" * Thread-safe."));
    }

    #[test]
    fn test_string_literal() {
        let c = C::new();
        assert_eq!(c.render_string_literal("hello"), "\"hello\"");
        assert_eq!(c.render_string_literal("it\"s"), "\"it\\\"s\"");
        assert_eq!(c.render_string_literal("new\nline"), "\"new\\nline\"");
        assert_eq!(c.render_string_literal("a\x007\r\t"), "\"a\\0007\\r\\t\"");
    }

    #[test]
    fn test_type_before_name() {
        let c = C::new();
        assert!(c.type_decl_syntax().type_before_name);
    }

    #[test]
    fn test_return_type_is_prefix() {
        let c = C::new();
        assert!(c.type_decl_syntax().return_type_is_prefix);
    }

    #[test]
    fn test_type_close_terminator() {
        let c = C::new();
        assert_eq!(c.block_syntax().type_close_terminator, ";");
    }

    #[test]
    fn test_is_system_header() {
        assert!(is_system_header("stdio.h"));
        assert!(is_system_header("stdlib.h"));
        assert!(is_system_header("string.h"));
        assert!(!is_system_header("./config.h"));
        assert!(!is_system_header("../utils/helper.h"));
    }

    #[test]
    fn test_c_builder_fluent() {
        let c = C::new().with_indent("\t").with_extension("h");
        assert_eq!(c.file_extension(), "h");
        assert_eq!(c.block_syntax().indent_unit, "\t");
    }

    #[test]
    fn test_module_separator() {
        let c = C::new();
        assert_eq!(c.module_separator(), None);
    }
}
