//! PHP language implementation.
//!
//! PHP characteristics:
//! - `<?php` opening tag (not emitted — callers add it via `add("%L", "<?php\n");`)
//! - C-style braces with semicolons
//! - `$`-prefixed variables (use `$$var` in `sigil_quote!`)
//! - `function` keyword, no function keyword needed for `__construct`
//! - `: Type` return type declaration (PHP 7+)
//! - `use Namespace\Class;` imports with `\` separator
//! - `public`/`private`/`protected` visibility
//! - `class`, `interface`, `trait`, `enum` (PHP 8.1+) type keywords
//! - `#[...]` attributes (PHP 8.0+), same syntax as Rust
//! - `/** ... */` PHPDoc comments
//! - `readonly` keyword for immutable properties (PHP 8.1+)
//! - `?Type` nullable type declarations
//! - 4-space indent by PSR-12 convention
//!
//! # Dollar-sign escaping
//!
//! PHP variables use `$` prefixes (`$var`). Since `$` is sigil_quote's
//! interpolation marker, every `$` in PHP code must be written as `$$` inside
//! `sigil_quote!(Php { ... })`:
//!
//! ```text
//! sigil_quote!(Php {
//!     $$name = $S("Alice");
//!     echo $$name;
//! })
//! ```
//!
//! The `$$` escape is handled automatically by the parser and renders as a
//! literal `$` in the output.
//!
//! # Attributes
//!
//! PHP 8 attributes use `#[...]` syntax, identical to Rust. Use `$attr(...)`:
//!
//! ```text
//! sigil_quote!(Php {
//!     $attr("Override")
//!     public function toString(): string { return $$this->name; }
//! })
//! ```

use crate::code_block::CodeBlock;
use crate::error::{ImportError, SigilStitchError};
use crate::import::ImportGroup;
use crate::lang::capability::{
    FunctionBodyPolicy, FunctionCapability, FunctionCapabilityProfile, FunctionContext,
    FunctionForm, LanguageCapabilities, TypeCapability, TypeDeclarationCapability,
    TypeKindCapabilityProfile, VariantCapability, VariantCapabilityProfile,
};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};

/// PHP language implementation.
///
/// Configurable indent (default: 4 spaces per PSR-12) and file extension
/// (default: `"php"`).
#[derive(Debug, Clone)]
pub struct Php {
    /// Indent with this string (default: `"    "` — 4 spaces).
    pub indent: String,
    /// File extension (default: `"php"`).
    pub extension: String,
}

impl Default for Php {
    fn default() -> Self {
        Self {
            indent: "    ".to_string(),
            extension: "php".to_string(),
        }
    }
}

impl Php {
    /// Create a new PHP language instance with default settings.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the indent string (e.g., `"    "` for 4-space, `"\t"` for tabs).
    pub fn with_indent(mut self, s: &str) -> Self {
        self.indent = s.to_string();
        self
    }

    /// Set the file extension (default: `"php"`).
    pub fn with_extension(mut self, s: &str) -> Self {
        self.extension = s.to_string();
        self
    }
}

/// Wrapping style of a quoted PHP `= rhs` assignment lowered from
/// `sigil_quote!(Php { ... })`.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhpEqualsWrapStyle {
    /// 4-tier `Flat` -> `AdaptiveFirstLine` -> `AllLinesFlat(+1x)` -> `Fallback(+1x)`.
    Standard,
    /// 3-tier `Flat` -> `AllLinesFlat(+1x)` -> `Fallback(+1x)` for binary
    /// expressions containing calls (`$a - veryLongCall(...)`).
    BreakAfterEquals,
}

/// Build the `= rhs` layout of a PHP assignment or property initializer
/// authored inside `sigil_quote!(Php { ... })`.
#[doc(hidden)]
pub fn __sigil_attached_equals_rhs(rhs: CodeBlock, style: PhpEqualsWrapStyle) -> CodeBlock {
    let wrap_style = match style {
        PhpEqualsWrapStyle::Standard => crate::lang::php_layout::RhsWrapStyle::Standard,
        PhpEqualsWrapStyle::BreakAfterEquals => {
            crate::lang::php_layout::RhsWrapStyle::BreakAfterEquals
        }
    };
    crate::lang::php_layout::attached_equals_rhs(rhs, wrap_style)
}

/// Build a PHP `match` arm `=> rhs` attachment authored inside
/// `sigil_quote!(Php { ... })`.
#[doc(hidden)]
pub fn __sigil_attached_match_arrow_rhs(rhs: CodeBlock) -> CodeBlock {
    crate::lang::php_layout::attached_match_arrow_rhs(rhs)
}

/// Build a PHP single-compound-argument hugging call (`process([...])`,
/// `outer(inner(...))`) authored inside `sigil_quote!(Php { ... })`.
#[doc(hidden)]
pub fn __sigil_hugging_call(children: CodeBlock) -> CodeBlock {
    crate::lang::php_layout::hugging_call(children)
}

/// Build one PHP `extends` or `implements` header clause authored inside
/// `sigil_quote!(Php { ... })`.
#[doc(hidden)]
pub fn __sigil_header_clause(
    leading_keyword: &str,
    items: CodeBlock,
    trailing_text: &str,
) -> CodeBlock {
    crate::lang::php_layout::header_clause(leading_keyword, items, trailing_text)
}

/// Body termination shape of a quoted PHP function, method, or constructor
/// lowered from `sigil_quote!(Php { ... })`.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhpFunctionBodyShape {
    /// Bodyless interface or abstract signature terminated with `;`.
    SignatureOnly,
    /// Empty declaration body collapsed onto the signature tail as ` {}`.
    EmptyBody,
    /// Non-empty declaration body using Allman `\n{` for single-line parameters
    /// and K&R ` {` for multiline parameters.
    NonEmptyBody,
}

/// Build the parameter list, return-type tail, and opening brace (or `;` /
/// ` {}`) for a quoted PHP function, method, or constructor authored inside
/// `sigil_quote!(Php { ... })`.
#[doc(hidden)]
pub fn __sigil_function_tail(
    params_inner: CodeBlock,
    tail: CodeBlock,
    force_break: crate::code_node::LayoutForceBreak,
    trailing_comma: crate::code_node::TrailingCommaPolicy,
    body_shape: PhpFunctionBodyShape,
) -> CodeBlock {
    let param_break = match force_break {
        crate::code_node::LayoutForceBreak::Automatic => {
            crate::lang::php_layout::ParameterListBreak::Automatic
        }
        crate::code_node::LayoutForceBreak::Forced => {
            crate::lang::php_layout::ParameterListBreak::Forced
        }
    };
    let body = match body_shape {
        PhpFunctionBodyShape::SignatureOnly => {
            crate::lang::php_layout::FunctionBodyShape::SignatureOnly
        }
        PhpFunctionBodyShape::EmptyBody => crate::lang::php_layout::FunctionBodyShape::EmptyBody,
        PhpFunctionBodyShape::NonEmptyBody => {
            crate::lang::php_layout::FunctionBodyShape::NonEmptyBody
        }
    };
    crate::lang::php_layout::quoted_function_tail(
        params_inner,
        tail,
        param_break,
        trailing_comma,
        body,
    )
}

#[rustfmt::skip]
const PHP_RESERVED: &[&str] = &[
    // Strict keywords
    "abstract", "and", "array", "as", "break", "callable", "case", "catch",
    "class", "clone", "const", "continue", "declare", "default", "die",
    "do", "echo", "else", "elseif", "empty", "enddeclare", "endfor",
    "endforeach", "endif", "endswitch", "endwhile", "eval", "exit", "extends",
    "final", "finally", "fn", "for", "foreach", "function", "global",
    "goto", "if", "implements", "include", "include_once", "instanceof",
    "insteadof", "interface", "isset", "list", "match", "namespace", "new",
    "or", "print", "private", "protected", "public", "readonly", "require",
    "require_once", "return", "static", "switch", "throw", "trait", "try",
    "unset", "use", "var", "while", "xor", "yield",
    // Soft reserved (type names)
    "int", "float", "bool", "string", "true", "false", "null", "void",
    "never", "mixed", "iterable", "self", "parent", "enum",
    "from",
    // Compile-time constants
    "__class__", "__dir__", "__file__", "__function__", "__line__",
    "__method__", "__namespace__", "__trait__",
];

fn is_valid_import_alias(alias: &str) -> bool {
    let mut characters = alias.chars();
    characters.next().is_some_and(|character| {
        character == '_' || character.is_ascii_alphabetic() || !character.is_ascii()
    }) && characters.all(|character| {
        character == '_' || character.is_ascii_alphanumeric() || !character.is_ascii()
    }) && !PHP_RESERVED
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(alias))
}

#[deny(deprecated)]
impl RendererLang for Php {
    fn lower_type_name(
        &self,
        type_name: &crate::type_name::TypeName,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::type_name_lowering::php(type_name)
    }
    fn file_extension(&self) -> &str {
        &self.extension
    }

    fn line_comment_prefix(&self) -> &str {
        "//"
    }

    fn reserved_words(&self) -> &[&str] {
        PHP_RESERVED
    }

    fn render_string_literal(&self, s: &str) -> String {
        format!(
            "\"{}\"",
            s.replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('$', "\\$")
                .replace('\n', "\\n")
                .replace('\t', "\\t")
                .replace('\r', "\\r")
                .replace('\0', "\\x00")
        )
    }

    fn render_verbatim_string(&self, s: &str) -> String {
        let escaped = s
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('$', "\\$");
        format!("\"{escaped}\"")
    }

    fn render_attribute(&self, text: &str) -> String {
        format!("#[{text}]")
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
}

const PHP_CLASS_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] =
    &[TypeDeclarationCapability::Attributes];
const PHP_CLASS_CAPABILITIES: &[TypeCapability] = &[
    TypeCapability::RecordFields,
    TypeCapability::AccessorMethods,
    TypeCapability::Methods,
    TypeCapability::NominalSubtyping,
    TypeCapability::InterfaceImplementation,
];
const PHP_TYPES: &[TypeKindCapabilityProfile] = &[
    TypeKindCapabilityProfile::new(
        TypeKind::Class,
        PHP_CLASS_DECLARATION_CAPABILITIES,
        PHP_CLASS_CAPABILITIES,
    ),
    // Struct is represented as a PHP class.
    TypeKindCapabilityProfile::new(
        TypeKind::Struct,
        PHP_CLASS_DECLARATION_CAPABILITIES,
        PHP_CLASS_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Interface,
        &[TypeDeclarationCapability::Attributes],
        &[TypeCapability::Methods, TypeCapability::NominalSubtyping],
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Trait,
        &[TypeDeclarationCapability::Attributes],
        &[
            TypeCapability::RecordFields,
            TypeCapability::AccessorMethods,
            TypeCapability::Methods,
        ],
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Enum,
        &[TypeDeclarationCapability::Attributes],
        &[
            TypeCapability::Methods,
            TypeCapability::InterfaceImplementation,
            TypeCapability::Variants,
        ],
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Newtype,
        &[TypeDeclarationCapability::Attributes],
        &[],
    ),
];

const PHP_VARIANTS: &[VariantCapabilityProfile] = &[VariantCapabilityProfile::new(
    TypeKind::Enum,
    &[VariantCapability::Attributes],
)];

const PHP_TOP_LEVEL_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    // Attributes = attributes #[...]
    FunctionCapability::Attributes,
    // DefaultParameters = default parameter values
    FunctionCapability::DefaultParameters,
    // ExplicitReturns = return type declaration
    FunctionCapability::ExplicitReturns,
    // TypedParameters = optional parameter declarations
    FunctionCapability::TypedParameters,
];
const PHP_MEMBER_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    // AbstractMethod = abstract
    FunctionCapability::AbstractMethod,
    // Attributes = attributes #[...]
    FunctionCapability::Attributes,
    // DefaultParameters = default parameter values
    FunctionCapability::DefaultParameters,
    // ExplicitReturns = return type declaration
    FunctionCapability::ExplicitReturns,
    // TypedParameters = optional parameter declarations
    FunctionCapability::TypedParameters,
    // Override = #[Override]
    FunctionCapability::Override,
    // StaticMethod = static
    FunctionCapability::StaticMethod,
];
const PHP_INTERFACE_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    FunctionCapability::Attributes,
    FunctionCapability::DefaultParameters,
    FunctionCapability::ExplicitReturns,
    FunctionCapability::TypedParameters,
    FunctionCapability::Override,
    FunctionCapability::StaticMethod,
];
const PHP_CONSTRUCTOR_CAPABILITIES: &[FunctionCapability] = &[
    FunctionCapability::AbstractMethod,
    FunctionCapability::Attributes,
    FunctionCapability::DefaultParameters,
    FunctionCapability::TypedParameters,
];
const PHP_INTERFACE_CONSTRUCTOR_CAPABILITIES: &[FunctionCapability] = &[
    FunctionCapability::Attributes,
    FunctionCapability::DefaultParameters,
    FunctionCapability::TypedParameters,
];
const PHP_FUNCTIONS: &[FunctionCapabilityProfile] = &[
    FunctionCapabilityProfile::new(
        FunctionContext::TopLevel,
        FunctionForm::Function,
        PHP_TOP_LEVEL_FUNCTION_CAPABILITIES,
    )
    .with_body_policy(FunctionBodyPolicy::Required),
    FunctionCapabilityProfile::new(
        FunctionContext::Member,
        FunctionForm::Function,
        PHP_MEMBER_FUNCTION_CAPABILITIES,
    )
    .with_body_policy(FunctionBodyPolicy::Required),
    FunctionCapabilityProfile::new(
        FunctionContext::Member,
        FunctionForm::Constructor,
        PHP_CONSTRUCTOR_CAPABILITIES,
    )
    .with_body_policy(FunctionBodyPolicy::Required),
    FunctionCapabilityProfile::new(
        FunctionContext::InterfaceMember,
        FunctionForm::Function,
        PHP_INTERFACE_FUNCTION_CAPABILITIES,
    )
    .with_body_policy(FunctionBodyPolicy::Forbidden),
    FunctionCapabilityProfile::new(
        FunctionContext::InterfaceMember,
        FunctionForm::Constructor,
        PHP_INTERFACE_CONSTRUCTOR_CAPABILITIES,
    )
    .with_body_policy(FunctionBodyPolicy::Forbidden),
];

#[deny(deprecated)]
impl CodeLang for Php {
    fn validate_function(
        &self,
        function: crate::lang::FunctionIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::php_function_lowering::validate_returns(self, function)
    }

    fn validate_resolved_imports(
        &self,
        imports: &crate::import::ImportGroup,
    ) -> Result<(), crate::error::SigilStitchError> {
        crate::lang::import_validation::validate_identifier_aliases(
            self,
            imports,
            is_valid_import_alias,
        )?;
        if imports
            .entries()
            .iter()
            .any(|entry| entry.is_side_effect || entry.is_wildcard)
        {
            return Err(ImportError::InvalidResolvedImports {
                language: self.file_extension().to_string(),
                reason: "PHP has no side-effect or wildcard import form".to_string(),
            }
            .into());
        }
        Ok(())
    }
    fn capabilities(&self) -> LanguageCapabilities<'_> {
        LanguageCapabilities::strict()
            .with_types(PHP_TYPES)
            .with_functions(PHP_FUNCTIONS)
            .with_variants(PHP_VARIANTS)
            .with_fields(crate::lang::field_lowering::php::PROFILES)
            .with_properties(crate::lang::property_lowering::php::PROFILES)
    }

    fn validate_type(&self, type_: crate::lang::TypeIntent<'_>) -> Result<(), SigilStitchError> {
        crate::lang::type_lowering::php::validate(self, type_)
    }

    fn lower_type(
        &self,
        type_: crate::lang::ValidatedType<'_>,
    ) -> Result<Vec<CodeBlock>, SigilStitchError> {
        crate::lang::type_lowering::php::lower(self, type_)
    }

    fn lower_function(
        &self,
        function: crate::spec::fun_spec::ValidatedFunction<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::php_function_lowering::lower(self, function)
    }

    fn escape_field_name(&self, name: &str) -> String {
        name.to_string()
    }

    fn validate_fields(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
    ) -> Result<(), crate::error::SigilStitchError> {
        crate::lang::field_lowering::php::validate(self, fields)
    }

    fn collect_field_validation_errors(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
        errors: &mut Vec<crate::error::SigilStitchError>,
    ) {
        crate::lang::field_lowering::php::collect_validation_errors(self, fields, errors);
    }

    fn lower_fields(
        &self,
        fields: crate::lang::ValidatedFields<'_>,
    ) -> Result<CodeBlock, crate::error::SigilStitchError> {
        crate::lang::field_lowering::php::lower(self, fields)
    }

    fn validate_property(
        &self,
        property: crate::lang::PropertyIntent<'_>,
    ) -> Result<(), crate::error::SigilStitchError> {
        crate::lang::property_lowering::php::validate(self, property)
    }

    fn collect_property_validation_errors(
        &self,
        property: crate::lang::PropertyIntent<'_>,
        errors: &mut Vec<crate::error::SigilStitchError>,
    ) {
        crate::lang::property_lowering::php::collect_validation_errors(self, property, errors);
    }

    fn lower_property(
        &self,
        property: crate::lang::ValidatedProperty<'_>,
    ) -> Result<Vec<CodeBlock>, crate::error::SigilStitchError> {
        crate::lang::property_lowering::php::lower(self, property)
    }

    fn validate_type_members(
        &self,
        members: crate::lang::TypeMembersIntent<'_>,
    ) -> Result<(), crate::error::SigilStitchError> {
        crate::lang::type_members_validation::php::validate(self, members)
    }

    fn collect_type_members_validation_errors(
        &self,
        members: crate::lang::TypeMembersIntent<'_>,
        errors: &mut Vec<crate::error::SigilStitchError>,
    ) {
        crate::lang::type_members_validation::php::collect_validation_errors(self, members, errors);
    }

    fn lower_variants(
        &self,
        variants: crate::lang::ValidatedVariants<'_>,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::variant_lowering::php::lower(self, variants)
    }

    fn function_visibility_is_valid(
        &self,
        context: FunctionContext,
        _form: FunctionForm,
        _is_static: bool,
        visibility: Visibility,
    ) -> bool {
        match context {
            FunctionContext::TopLevel => {
                matches!(visibility, Visibility::Inherited | Visibility::Public)
            }
            FunctionContext::Member => matches!(
                visibility,
                Visibility::Inherited
                    | Visibility::Public
                    | Visibility::Private
                    | Visibility::Protected
            ),
            FunctionContext::InterfaceMember => {
                matches!(visibility, Visibility::Inherited | Visibility::Public)
            }
            FunctionContext::ReceiverMethod => false,
        }
    }

    fn constructor_name_matches(&self, name: &str, _declaring_type: Option<&str>) -> bool {
        name == "__construct"
    }

    fn constructor_name_is_valid(&self, name: &str, _declaring_type: Option<&str>) -> bool {
        name == "__construct"
    }

    fn type_member_declaration_context(&self, kind: TypeKind) -> DeclarationContext {
        if kind == TypeKind::Interface {
            DeclarationContext::InterfaceMember
        } else {
            DeclarationContext::Member
        }
    }

    fn render_imports(&self, imports: &ImportGroup) -> String {
        if imports.entries().is_empty() {
            return String::new();
        }

        let mut seen = std::collections::BTreeSet::new();
        let mut entries: Vec<(String, Option<String>)> = Vec::new();

        for entry in imports.entries() {
            // PHP has no side-effect or wildcard imports.
            if entry.is_side_effect || entry.is_wildcard {
                continue;
            }

            let fqn = if entry.module.is_empty() {
                entry.name.clone()
            } else {
                format!("{}\\{}", entry.module, entry.name)
            };

            if !seen.insert((fqn.clone(), entry.alias.clone())) {
                continue;
            }

            entries.push((fqn, entry.alias.clone()));
        }

        // Match `mago 1.74.1` `sort-uses = "alphanumeric-ascending"`, which
        // compares FQNs case-insensitively in ASCII byte order (`0-9` < `\` <
        // `_` < `a-z`), with deterministic ordinal and alias tie-breaking.
        entries.sort_by(|(left_fqn, left_alias), (right_fqn, right_alias)| {
            left_fqn
                .bytes()
                .map(|b| b.to_ascii_lowercase())
                .cmp(right_fqn.bytes().map(|b| b.to_ascii_lowercase()))
                .then_with(|| left_fqn.cmp(right_fqn))
                .then_with(|| left_alias.cmp(right_alias))
        });

        entries
            .into_iter()
            .map(|(fqn, alias)| match alias {
                Some(alias) => format!("use {fqn} as {alias};"),
                None => format!("use {fqn};"),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn render_doc_comment(&self, lines: &[&str]) -> String {
        let mut result = String::from("/**");
        for line in lines {
            result.push('\n');
            if line.is_empty() {
                result.push_str(" *");
            } else {
                result.push_str(" * ");
                result.push_str(line);
            }
        }
        result.push('\n');
        result.push_str(" */");
        result
    }

    fn render_visibility(&self, vis: Visibility, ctx: DeclarationContext) -> &str {
        match ctx {
            DeclarationContext::TopLevel => "",
            DeclarationContext::Member => match vis {
                Visibility::Public => "public ",
                Visibility::Private => "private ",
                Visibility::Protected => "protected ",
                Visibility::Inherited => "public ",
                Visibility::PublicCrate | Visibility::PublicSuper => "public ",
            },
            DeclarationContext::InterfaceMember => match vis {
                Visibility::Public => "public ",
                _ => "",
            },
        }
    }

    fn import_only_file_suffix(&self) -> &str {
        ""
    }

    fn trim_trailing_blank_lines(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::ImportEntry;

    #[test]
    fn test_file_extension() {
        let php = Php::new();
        assert_eq!(php.file_extension(), "php");
    }

    #[test]
    fn test_line_comment() {
        let php = Php::new();
        assert_eq!(php.line_comment_prefix(), "//");
    }

    #[test]
    fn test_escape_reserved() {
        let php = Php::new();
        assert_eq!(php.escape_reserved("class"), "class_");
        assert_eq!(php.escape_reserved("function"), "function_");
        assert_eq!(php.escape_reserved("echo"), "echo_");
        assert_eq!(php.escape_reserved("name"), "name");
    }

    #[test]
    fn test_render_string_literal() {
        let php = Php::new();
        assert_eq!(php.render_string_literal("hello"), "\"hello\"");
        assert_eq!(
            php.render_string_literal("say \"hi\""),
            "\"say \\\"hi\\\"\""
        );
        assert_eq!(php.render_string_literal("$var"), "\"\\$var\"");
        assert_eq!(php.render_string_literal("new\nline"), "\"new\\nline\"");
        assert_eq!(php.render_string_literal("a\x007\r\t"), "\"a\\x007\\r\\t\"");
    }

    #[test]
    fn test_render_verbatim_string_escapes_dollar() {
        let php = Php::new();
        let out = php.render_verbatim_string("Hello $name");
        assert_eq!(out, "\"Hello \\$name\"");
    }

    #[test]
    fn test_render_attribute() {
        let php = Php::new();
        assert_eq!(php.render_attribute("Override"), "#[Override]");
    }

    #[test]
    fn test_block_rendering() {
        let php = Php::new();
        assert_eq!(
            php.render_block_open(crate::code_node::BlockIntent::Generic, "")
                .unwrap(),
            " {"
        );
        assert_eq!(
            php.render_block_close(crate::code_node::BlockIntent::Generic, "")
                .unwrap(),
            "}"
        );
        assert_eq!(php.render_statement_end().unwrap(), ";");
        assert_eq!(php.indent_unit(), "    ");
    }

    #[test]
    fn test_render_doc_comment() {
        let php = Php::new();
        assert_eq!(
            php.render_doc_comment(&["A brief description."]),
            "/**\n * A brief description.\n */"
        );
    }

    #[test]
    fn test_render_doc_comment_multi() {
        let php = Php::new();
        let doc = php.render_doc_comment(&["Container class.", "", "@param T $value"]);
        assert_eq!(doc, "/**\n * Container class.\n *\n * @param T $value\n */");
    }

    #[test]
    fn test_render_imports_single() {
        let php = Php::new();
        let imports = ImportGroup::from(vec![ImportEntry {
            module: "App\\Models".into(),
            name: "User".into(),
            alias: None,
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        assert_eq!(php.render_imports(&imports), "use App\\Models\\User;");
    }

    #[test]
    fn test_render_imports_sorted() {
        let php = Php::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "App\\Models".into(),
                name: "User".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "App\\Http".into(),
                name: "Controller".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        let output = php.render_imports(&imports);
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines[0], "use App\\Http\\Controller;");
        assert_eq!(lines[1], "use App\\Models\\User;");
    }

    #[test]
    fn test_render_imports_dedup() {
        let php = Php::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "App\\Models".into(),
                name: "User".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "App\\Models".into(),
                name: "User".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        assert_eq!(php.render_imports(&imports), "use App\\Models\\User;");
    }

    #[test]
    fn test_render_imports_with_alias() {
        let php = Php::new();
        let imports = ImportGroup::from(vec![ImportEntry {
            module: "App\\Models".into(),
            name: "User".into(),
            alias: Some("UserModel".into()),
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        assert_eq!(
            php.render_imports(&imports),
            "use App\\Models\\User as UserModel;"
        );
    }

    #[test]
    fn test_visibility_member() {
        let php = Php::new();
        assert_eq!(
            php.render_visibility(Visibility::Public, DeclarationContext::Member),
            "public "
        );
        assert_eq!(
            php.render_visibility(Visibility::Private, DeclarationContext::Member),
            "private "
        );
        assert_eq!(
            php.render_visibility(Visibility::Protected, DeclarationContext::Member),
            "protected "
        );
    }

    #[test]
    fn test_visibility_top_level() {
        let php = Php::new();
        assert_eq!(
            php.render_visibility(Visibility::Public, DeclarationContext::TopLevel),
            ""
        );
    }

    #[test]
    fn test_visibility_interface_member() {
        let php = Php::new();
        assert_eq!(
            php.render_visibility(Visibility::Public, DeclarationContext::InterfaceMember),
            "public "
        );
        assert_eq!(
            php.render_visibility(Visibility::Private, DeclarationContext::InterfaceMember),
            ""
        );
    }

    #[test]
    fn newtype_promotes_the_wrapped_value() {
        let php = Php::new();
        let blocks = crate::spec::type_spec::TypeSpec::builder("Name", TypeKind::Newtype)
            .extends(crate::type_name::TypeName::primitive("string"))
            .build()
            .unwrap()
            .emit(&php)
            .unwrap();
        let line = blocks[0].render_standalone(&php, 80).unwrap();
        assert!(line.contains("class Name"));
        assert!(line.contains("__construct"));
        assert!(line.contains("private string $value"));
    }

    #[test]
    fn test_builder_fluent() {
        let php = Php::new().with_indent("\t").with_extension("phtml");
        assert_eq!(php.file_extension(), "phtml");
        assert_eq!(php.indent_unit(), "\t");
    }
}
