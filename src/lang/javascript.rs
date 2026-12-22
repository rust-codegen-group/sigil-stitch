//! JavaScript language implementation.

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::import::{ImportEntry, ImportGroup};
use crate::lang::capability::{
    FunctionBodyPolicy, FunctionCapability, FunctionCapabilityProfile, FunctionContext,
    FunctionForm, LanguageCapabilities, TypeCapability, TypeDeclarationCapability,
    TypeKindCapabilityProfile, VariantCapability, VariantCapabilityProfile,
};
#[expect(deprecated, reason = "0.6.8 compatibility implementation")]
use crate::lang::config::{
    BlockSyntaxConfig, EnumAndAnnotationConfig, FunctionSyntaxConfig, GenericSyntaxConfig,
    QuoteStyle, TypeDeclSyntaxConfig, TypePresentationConfig,
};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};
#[expect(deprecated, reason = "0.6.8 compatibility implementation")]
use crate::type_name::TypePresentation;

/// JavaScript language implementation.
///
/// JavaScript-specific behaviors:
/// - `import { X } from 'module'` (ESM) — no `import type`
/// - `/** ... */` JSDoc doc comments
/// - `export` for top-level visibility, no member visibility keywords
/// - `class` keyword only (no `interface`, no `abstract`)
/// - No type annotations on parameters, fields, or return types
/// - Configurable semicolons and quote style
///
/// # Type annotations
///
/// JavaScript has no type annotations. Use `TypeName::primitive("")` for
/// parameter and field types, and don't call `.returns()` on `FunSpecBuilder`:
/// ```text
/// // Parameter without type annotation:
/// ParameterSpec::new("name", TypeName::primitive(""))
///
/// // Field without type annotation:
/// FieldSpec::builder("count", TypeName::primitive("")).build()
///
/// // Function without return type — just don't call .returns():
/// let mut fb = FunSpec::builder("greet");
/// fb.add_param(ParameterSpec::new("name", TypeName::primitive("")));
/// fb.body(body);
/// ```
///
/// # Private fields
///
/// ES2022 private fields use `#` prefix. Name the field directly:
/// ```text
/// FieldSpec::builder("#count", TypeName::primitive("")).build()
/// ```
#[derive(Debug, Clone)]
pub struct JavaScript {
    /// Quote style for string literals and import paths.
    #[deprecated(
        note = "legacy 0.6.8 field; use JavaScript::with_single_quotes() or JavaScript::with_double_quotes()"
    )]
    #[expect(deprecated, reason = "0.6.8 compatibility field")]
    pub quote_style: QuoteStyle,
    /// Indent with this string (default: "  ").
    pub indent: String,
    /// File extension (default: "js"). Set to "mjs" or "cjs" for explicit module type.
    pub extension: String,
    /// Whether to emit semicolons (default: true).
    pub semicolons: bool,
}

impl Default for JavaScript {
    #[expect(deprecated, reason = "0.6.8 quote-style compatibility bridge")]
    fn default() -> Self {
        Self {
            quote_style: QuoteStyle::Single,
            indent: "  ".to_string(),
            extension: "js".to_string(),
            semicolons: true,
        }
    }
}

impl JavaScript {
    /// Create a new JavaScript language instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Create a JavaScript configured for ES modules (.mjs extension).
    pub fn esm() -> Self {
        Self {
            extension: "mjs".to_string(),
            ..Self::default()
        }
    }

    /// Create a JavaScript configured for CommonJS modules (.cjs extension).
    pub fn cjs() -> Self {
        Self {
            extension: "cjs".to_string(),
            ..Self::default()
        }
    }

    /// Set the quote style used for string literals and import paths.
    #[deprecated(
        note = "legacy 0.6.8 setter; use JavaScript::with_single_quotes() or JavaScript::with_double_quotes()"
    )]
    #[expect(deprecated, reason = "0.6.8 compatibility setter")]
    pub fn with_quote_style(mut self, qs: QuoteStyle) -> Self {
        self.quote_style = qs;
        self
    }

    /// Use single quotes for string literals and import paths.
    #[expect(deprecated, reason = "updates the 0.6.8 compatibility field")]
    pub fn with_single_quotes(mut self) -> Self {
        self.quote_style = QuoteStyle::Single;
        self
    }

    /// Use double quotes for string literals and import paths.
    #[expect(deprecated, reason = "updates the 0.6.8 compatibility field")]
    pub fn with_double_quotes(mut self) -> Self {
        self.quote_style = QuoteStyle::Double;
        self
    }

    /// Set the indent string (e.g., `"  "`, `"    "`, `"\t"`).
    pub fn with_indent(mut self, s: &str) -> Self {
        self.indent = s.to_string();
        self
    }

    /// Control whether statements are terminated with `;`.
    pub fn with_semicolons(mut self, b: bool) -> Self {
        self.semicolons = b;
        self
    }

    /// Set the file extension (e.g., `"js"`, `"mjs"`, `"cjs"`).
    pub fn with_extension(mut self, s: &str) -> Self {
        self.extension = s.to_string();
        self
    }

    #[expect(deprecated, reason = "0.6.8 quote compatibility bridge")]
    fn quote_char(&self) -> char {
        match self.quote_style {
            QuoteStyle::Single => '\'',
            QuoteStyle::Double => '"',
        }
    }
}

#[rustfmt::skip]
const JS_RESERVED: &[&str] = &[
    // ECMAScript reserved words
    "break", "case", "catch", "class", "const", "continue", "debugger",
    "default", "delete", "do", "else", "enum", "export", "extends", "false",
    "finally", "for", "function", "if", "import", "in", "instanceof", "new",
    "null", "return", "super", "switch", "this", "throw", "true", "try",
    "typeof", "var", "void", "while", "with",
    // Strict-mode reserved words
    "implements", "interface", "let", "package", "private", "protected",
    "public", "static", "yield",
    // Async/await (ES2017+)
    "async", "await",
];

fn validate_import_bindings(
    lang: &JavaScript,
    imports: &ImportGroup,
) -> Result<(), SigilStitchError> {
    crate::lang::import_validation::validate_ecmascript_import_bindings(lang, "JavaScript", imports)
}

#[deny(deprecated)]
impl RendererLang for JavaScript {
    fn lower_type_name(
        &self,
        type_name: &crate::type_name::TypeName,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::type_name_lowering::javascript(type_name)
    }
    fn file_extension(&self) -> &str {
        &self.extension
    }

    fn reserved_words(&self) -> &[&str] {
        JS_RESERVED
    }

    fn render_string_literal(&self, s: &str) -> String {
        let quote = self.quote_char();
        let mut escaped = String::with_capacity(s.len() + 2);
        escaped.push(quote);
        for ch in s.chars() {
            match ch {
                '\\' => escaped.push_str("\\\\"),
                value if value == quote => {
                    escaped.push('\\');
                    escaped.push(value);
                }
                '\u{0008}' => escaped.push_str("\\b"),
                '\t' => escaped.push_str("\\t"),
                '\n' => escaped.push_str("\\n"),
                '\u{000B}' => escaped.push_str("\\v"),
                '\u{000C}' => escaped.push_str("\\f"),
                '\r' => escaped.push_str("\\r"),
                value @ ('\u{0000}'..='\u{001F}' | '\u{007F}'..='\u{009F}') => {
                    escaped.push_str(&format!("\\x{:02X}", value as u32));
                }
                value @ ('\u{2028}' | '\u{2029}') => {
                    escaped.push_str(&format!("\\u{:04X}", value as u32));
                }
                value => escaped.push(value),
            }
        }
        escaped.push(quote);
        escaped
    }

    fn render_verbatim_string(&self, s: &str) -> String {
        let escaped = s.replace('\\', "\\\\").replace('`', "\\`");
        format!("`{escaped}`")
    }

    fn line_comment_prefix(&self) -> &str {
        "//"
    }

    // --- Config struct accessors ---

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn type_presentation(&self) -> TypePresentationConfig<'_> {
        TypePresentationConfig {
            tuple: TypePresentation::Delimited {
                open: "[",
                sep: ", ",
                close: "]",
            },
            ..Default::default()
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn generic_syntax(&self) -> GenericSyntaxConfig<'_> {
        GenericSyntaxConfig {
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
        Ok(if self.semicolons { ";" } else { "" })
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
    fn block_syntax(&self) -> BlockSyntaxConfig<'_> {
        BlockSyntaxConfig {
            indent_unit: &self.indent,
            uses_semicolons: self.semicolons,
            field_terminator: ";",
            ..Default::default()
        }
    }
}

const JS_CLASS_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] =
    &[TypeDeclarationCapability::Attributes];
const JS_CLASS_CAPABILITIES: &[TypeCapability] = &[
    TypeCapability::RecordFields,
    TypeCapability::AccessorMethods,
    TypeCapability::Methods,
    TypeCapability::NominalSubtyping,
];
const JS_CONTRACT_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] =
    &[TypeDeclarationCapability::Attributes];
const JS_CONTRACT_CAPABILITIES: &[TypeCapability] = &[
    TypeCapability::RecordFields,
    TypeCapability::AccessorMethods,
    TypeCapability::Methods,
    TypeCapability::NominalSubtyping,
];
const JS_TYPES: &[TypeKindCapabilityProfile] = &[
    TypeKindCapabilityProfile::new(
        TypeKind::Class,
        JS_CLASS_DECLARATION_CAPABILITIES,
        JS_CLASS_CAPABILITIES,
    ),
    // Struct is represented as a JavaScript class.
    TypeKindCapabilityProfile::new(
        TypeKind::Struct,
        JS_CLASS_DECLARATION_CAPABILITIES,
        JS_CLASS_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Interface,
        JS_CONTRACT_DECLARATION_CAPABILITIES,
        JS_CONTRACT_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Trait,
        JS_CONTRACT_DECLARATION_CAPABILITIES,
        JS_CONTRACT_CAPABILITIES,
    ),
    // Enum is represented as a class with static members.
    TypeKindCapabilityProfile::new(
        TypeKind::Enum,
        &[],
        &[
            TypeCapability::RecordFields,
            TypeCapability::AccessorMethods,
            TypeCapability::Methods,
            TypeCapability::Variants,
        ],
    ),
];

const JS_VARIANTS: &[VariantCapabilityProfile] = &[VariantCapabilityProfile::new(
    TypeKind::Enum,
    &[VariantCapability::Discriminant],
)];

const JS_TOP_LEVEL_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    // AsyncEffect = async
    FunctionCapability::AsyncEffect,
    // DefaultParameters = default parameters
    FunctionCapability::DefaultParameters,
    // VariadicParameters = rest parameters
    FunctionCapability::VariadicParameters,
];
const JS_MEMBER_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    // AsyncEffect = async
    FunctionCapability::AsyncEffect,
    // DefaultParameters = default parameters
    FunctionCapability::DefaultParameters,
    // StaticMethod = static
    FunctionCapability::StaticMethod,
    // VariadicParameters = rest parameters
    FunctionCapability::VariadicParameters,
];
const JS_CONSTRUCTOR_CAPABILITIES: &[FunctionCapability] = &[
    FunctionCapability::ConstructorDelegation,
    FunctionCapability::DefaultParameters,
    FunctionCapability::VariadicParameters,
];
const JS_FUNCTIONS: &[FunctionCapabilityProfile] = &[
    FunctionCapabilityProfile::new(
        FunctionContext::TopLevel,
        FunctionForm::Function,
        JS_TOP_LEVEL_FUNCTION_CAPABILITIES,
    )
    .with_body_policy(FunctionBodyPolicy::Required),
    FunctionCapabilityProfile::new(
        FunctionContext::Member,
        FunctionForm::Function,
        JS_MEMBER_FUNCTION_CAPABILITIES,
    )
    .with_body_policy(FunctionBodyPolicy::Required),
    FunctionCapabilityProfile::new(
        FunctionContext::Member,
        FunctionForm::Constructor,
        JS_CONSTRUCTOR_CAPABILITIES,
    )
    .with_body_policy(FunctionBodyPolicy::Required),
    FunctionCapabilityProfile::new(
        FunctionContext::InterfaceMember,
        FunctionForm::Function,
        JS_MEMBER_FUNCTION_CAPABILITIES,
    )
    .with_body_policy(FunctionBodyPolicy::Required),
    FunctionCapabilityProfile::new(
        FunctionContext::InterfaceMember,
        FunctionForm::Constructor,
        JS_CONSTRUCTOR_CAPABILITIES,
    )
    .with_body_policy(FunctionBodyPolicy::Required),
];

impl CodeLang for JavaScript {
    fn validate_resolved_imports(
        &self,
        imports: &crate::import::ImportGroup,
    ) -> Result<(), crate::error::SigilStitchError> {
        validate_import_bindings(self, imports)
    }
    fn capabilities(&self) -> LanguageCapabilities<'_> {
        LanguageCapabilities::strict()
            .with_types(JS_TYPES)
            .with_functions(JS_FUNCTIONS)
            .with_variants(JS_VARIANTS)
            .with_fields(crate::lang::field_lowering::javascript::PROFILES)
            .with_properties(crate::lang::property_lowering::javascript::PROFILES)
    }

    fn validate_type(&self, type_: crate::lang::TypeIntent<'_>) -> Result<(), SigilStitchError> {
        crate::lang::type_lowering::javascript::validate(self, type_)
    }

    fn lower_type(
        &self,
        type_: crate::lang::ValidatedType<'_>,
    ) -> Result<Vec<CodeBlock>, SigilStitchError> {
        crate::lang::type_lowering::javascript::lower(self, type_)
    }

    fn lower_function(
        &self,
        function: crate::spec::fun_spec::ValidatedFunction<'_>,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::javascript_function_lowering::lower(self, function)
    }

    fn validate_type_members(
        &self,
        members: crate::lang::TypeMembersIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        use crate::lang::field_lowering::ecmascript::Syntax;
        crate::lang::type_members_validation::ecmascript::validate(
            self,
            Syntax::JavaScript,
            members,
        )
    }

    fn collect_type_members_validation_errors(
        &self,
        members: crate::lang::TypeMembersIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        use crate::lang::field_lowering::ecmascript::Syntax;
        crate::lang::type_members_validation::ecmascript::collect_validation_errors(
            self,
            Syntax::JavaScript,
            members,
            errors,
        );
    }

    fn escape_field_name(&self, name: &str) -> String {
        crate::lang::field_lowering::ecmascript::property_spelling(name)
    }

    fn validate_fields(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
    ) -> Result<(), crate::error::SigilStitchError> {
        crate::lang::field_lowering::javascript::validate(self, fields)
    }

    fn collect_field_validation_errors(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
        errors: &mut Vec<crate::error::SigilStitchError>,
    ) {
        crate::lang::field_lowering::javascript::collect_validation_errors(self, fields, errors);
    }

    fn lower_fields(
        &self,
        fields: crate::lang::ValidatedFields<'_>,
    ) -> Result<CodeBlock, crate::error::SigilStitchError> {
        crate::lang::field_lowering::javascript::lower(self, fields)
    }

    fn validate_property(
        &self,
        property: crate::lang::PropertyIntent<'_>,
    ) -> Result<(), crate::error::SigilStitchError> {
        crate::lang::property_lowering::javascript::validate(self, property)
    }

    fn collect_property_validation_errors(
        &self,
        property: crate::lang::PropertyIntent<'_>,
        errors: &mut Vec<crate::error::SigilStitchError>,
    ) {
        crate::lang::property_lowering::javascript::collect_validation_errors(
            self, property, errors,
        );
    }

    fn lower_property(
        &self,
        property: crate::lang::ValidatedProperty<'_>,
    ) -> Result<Vec<CodeBlock>, crate::error::SigilStitchError> {
        crate::lang::property_lowering::javascript::lower(self, property)
    }

    fn lower_variants(
        &self,
        variants: crate::lang::ValidatedVariants<'_>,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::variant_lowering::javascript::lower(self, variants)
    }

    fn function_visibility_is_valid(
        &self,
        context: FunctionContext,
        _form: FunctionForm,
        _is_static: bool,
        visibility: Visibility,
    ) -> bool {
        match context {
            FunctionContext::TopLevel => matches!(
                visibility,
                Visibility::Inherited | Visibility::Public | Visibility::Private
            ),
            FunctionContext::Member | FunctionContext::InterfaceMember => {
                matches!(visibility, Visibility::Inherited | Visibility::Public)
            }
            FunctionContext::ReceiverMethod => false,
        }
    }

    fn constructor_name_matches(&self, name: &str, _declaring_type: Option<&str>) -> bool {
        name == "constructor"
    }

    fn static_constructor_name_matches(&self, _name: &str, _declaring_type: Option<&str>) -> bool {
        false
    }

    fn constructor_name_is_valid(&self, name: &str, _declaring_type: Option<&str>) -> bool {
        name == "constructor"
    }

    fn render_imports(&self, imports: &ImportGroup) -> String {
        let mut lines = Vec::new();
        let semi = if self.semicolons { ";" } else { "" };

        // Group entries by module path.
        let mut by_module: std::collections::BTreeMap<&str, Vec<&ImportEntry>> =
            std::collections::BTreeMap::new();
        for entry in imports.entries() {
            if entry.is_side_effect {
                lines.push(format!(
                    "import {}{semi}",
                    self.render_string_literal(&entry.module)
                ));
                continue;
            }
            if entry.is_wildcard {
                let alias =
                    crate::lang::import_validation::ecmascript_namespace_alias(&entry.module);
                lines.push(format!(
                    "import * as {} from {}{semi}",
                    alias,
                    self.render_string_literal(&entry.module),
                ));
                continue;
            }
            by_module.entry(&entry.module).or_default().push(entry);
        }

        for (module, entries) in &by_module {
            // JavaScript has no `import type` — all entries are value imports.
            let mut names: Vec<String> = Vec::new();

            for entry in entries {
                let spec = if let Some(alias) = &entry.alias {
                    format!("{} as {}", entry.name, alias)
                } else {
                    entry.name.clone()
                };
                names.push(spec);
            }

            names.sort();

            if !names.is_empty() {
                lines.push(format!(
                    "import {{ {} }} from {}{semi}",
                    names.join(", "),
                    self.render_string_literal(module),
                ));
            }
        }

        lines.join("\n")
    }

    fn render_doc_comment(&self, lines: &[&str]) -> String {
        if lines.is_empty() {
            return String::new();
        }
        let mut out = String::from("/**\n");
        for line in lines {
            if line.is_empty() {
                out.push_str(" *\n");
            } else {
                out.push_str(&format!(" * {line}\n"));
            }
        }
        out.push_str(" */");
        out
    }

    fn render_visibility(&self, vis: Visibility, ctx: DeclarationContext) -> &str {
        match ctx {
            DeclarationContext::TopLevel => match vis {
                Visibility::Public => "export ",
                _ => "",
            },
            // JavaScript has no member visibility keywords.
            // Use #name convention for private fields.
            DeclarationContext::Member | DeclarationContext::InterfaceMember => "",
        }
    }

    fn function_keyword(&self, ctx: DeclarationContext) -> &str {
        match ctx {
            DeclarationContext::TopLevel => "function",
            DeclarationContext::Member | DeclarationContext::InterfaceMember => "",
        }
    }

    fn type_keyword(&self, kind: TypeKind) -> &str {
        match kind {
            TypeKind::Class | TypeKind::Struct => "class",
            TypeKind::Interface | TypeKind::Trait => "class",
            TypeKind::Enum => "class",
            TypeKind::TypeAlias | TypeKind::Newtype => "class",
        }
    }

    fn methods_inside_type_body(&self, _kind: TypeKind) -> bool {
        true
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn function_syntax(&self) -> FunctionSyntaxConfig<'_> {
        FunctionSyntaxConfig {
            abstract_keyword: "",
            ..Default::default()
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn type_decl_syntax(&self) -> TypeDeclSyntaxConfig<'_> {
        TypeDeclSyntaxConfig {
            super_type_keyword: " extends ",
            ..Default::default()
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn enum_and_annotation(&self) -> EnumAndAnnotationConfig<'_> {
        EnumAndAnnotationConfig {
            variant_separator: "",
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
        let js = JavaScript::new();
        assert_eq!(js.file_extension(), "js");
    }

    #[test]
    fn test_esm_extension() {
        let js = JavaScript::esm();
        assert_eq!(js.file_extension(), "mjs");
    }

    #[test]
    fn test_cjs_extension() {
        let js = JavaScript::cjs();
        assert_eq!(js.file_extension(), "cjs");
    }

    #[test]
    fn test_escape_reserved() {
        let js = JavaScript::new();
        assert_eq!(js.escape_reserved("class"), "class_");
        assert_eq!(js.escape_reserved("async"), "async_");
        assert_eq!(js.escape_reserved("yield"), "yield_");
        assert_eq!(js.escape_reserved("myVar"), "myVar");
        // TS-specific keywords are NOT reserved in JS.
        assert_eq!(js.escape_reserved("type"), "type");
        assert_eq!(js.escape_reserved("interface"), "interface_");
        assert_eq!(js.escape_reserved("any"), "any");
        assert_eq!(js.escape_reserved("string"), "string");
    }

    #[test]
    fn test_render_imports_basic() {
        let js = JavaScript::new();
        let imports = ImportGroup::from(vec![ImportEntry {
            module: "./utils".into(),
            name: "formatDate".into(),
            alias: None,
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        assert_eq!(
            js.render_imports(&imports),
            "import { formatDate } from './utils';"
        );
    }

    #[test]
    fn test_render_imports_no_import_type() {
        let js = JavaScript::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "./models".into(),
                name: "User".into(),
                alias: None,
                is_type_only: true, // Should be ignored in JS.
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "./models".into(),
                name: "createUser".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        let output = js.render_imports(&imports);
        // Both should be in a single import statement, no `import type`.
        assert_eq!(output, "import { User, createUser } from './models';");
        assert!(!output.contains("import type"));
    }

    #[test]
    fn test_render_imports_with_alias() {
        let js = JavaScript::new();
        let imports = ImportGroup::from(vec![ImportEntry {
            module: "./other".into(),
            name: "User".into(),
            alias: Some("OtherUser".into()),
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        assert_eq!(
            js.render_imports(&imports),
            "import { User as OtherUser } from './other';"
        );
    }

    #[test]
    fn import_paths_use_language_owned_string_escaping() {
        let js = JavaScript::new().with_double_quotes();
        let imports = ImportGroup::from(vec![ImportEntry {
            module: "./path\\segment\t\u{2028}".into(),
            name: "value".into(),
            alias: None,
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        assert_eq!(
            js.render_imports(&imports),
            "import { value } from \"./path\\\\segment\\t\\u2028\";"
        );
    }

    #[test]
    fn test_render_imports_multiple_modules() {
        let js = JavaScript::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "./models".into(),
                name: "User".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "./utils".into(),
                name: "format".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        let output = js.render_imports(&imports);
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], "import { User } from './models';");
        assert_eq!(lines[1], "import { format } from './utils';");
    }

    #[test]
    fn test_render_imports_no_semicolons() {
        let js = JavaScript {
            semicolons: false,
            ..Default::default()
        };
        let imports = ImportGroup::from(vec![ImportEntry {
            module: "./utils".into(),
            name: "format".into(),
            alias: None,
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        assert_eq!(
            js.render_imports(&imports),
            "import { format } from './utils'"
        );
    }

    #[test]
    fn test_doc_comment_single() {
        let js = JavaScript::new();
        let doc = js.render_doc_comment(&["A brief description."]);
        assert!(doc.starts_with("/**\n"));
        assert!(doc.contains(" * A brief description.\n"));
        assert!(doc.ends_with(" */"));
    }

    #[test]
    fn test_doc_comment_multi() {
        let js = JavaScript::new();
        let doc = js.render_doc_comment(&["Get user.", "", "Returns null if not found."]);
        assert!(doc.contains(" * Get user.\n"));
        assert!(doc.contains(" *\n"));
        assert!(doc.contains(" * Returns null if not found.\n"));
    }

    #[test]
    fn test_string_literal_single_quotes() {
        let js = JavaScript::new();
        assert_eq!(js.render_string_literal("hello"), "'hello'");
        assert_eq!(js.render_string_literal("it's"), "'it\\'s'");
    }

    #[test]
    fn test_string_literal_double_quotes() {
        let js = JavaScript::new().with_double_quotes();
        assert_eq!(js.render_string_literal("hello"), "\"hello\"");
    }

    #[test]
    fn quote_selection_apis_are_equivalent() {
        let input = "'\"\\\n";
        let legacy_setter = JavaScript::new().with_quote_style(QuoteStyle::Double);
        let mut legacy_field = JavaScript::new();
        legacy_field.quote_style = QuoteStyle::Double;
        let convenience = JavaScript::new().with_double_quotes();

        assert_eq!(
            legacy_setter.render_string_literal(input),
            legacy_field.render_string_literal(input)
        );
        assert_eq!(
            legacy_setter.render_string_literal(input),
            convenience.render_string_literal(input)
        );
        assert_eq!(
            JavaScript::new()
                .with_single_quotes()
                .render_string_literal(input),
            JavaScript::new().render_string_literal(input)
        );
    }

    #[test]
    fn string_literals_escape_source_controls_without_rewriting_unicode() {
        let js = JavaScript::new();
        assert_eq!(js.render_string_literal(""), "''");
        assert_eq!(
            js.render_string_literal("\0\u{0001}\u{0008}\t\n\u{000B}\u{000C}\r\u{001F}\u{007F}\u{0085}\u{2028}\u{2029}雪😀"),
            "'\\x00\\x01\\b\\t\\n\\v\\f\\r\\x1F\\x7F\\x85\\u2028\\u2029雪😀'"
        );
        assert_eq!(
            js.render_string_literal("\0\u{0037}\u{0001}A$#{value}"),
            "'\\x007\\x01A$#{value}'"
        );
        assert_eq!(
            JavaScript::new()
                .with_double_quotes()
                .render_string_literal("'\"\\\r"),
            "\"'\\\"\\\\\\r\""
        );
    }

    #[test]
    fn test_javascript_builder_fluent() {
        let js = JavaScript::new()
            .with_semicolons(false)
            .with_quote_style(QuoteStyle::Double)
            .with_extension("mjs")
            .with_indent("    ");
        assert!(!js.block_syntax().uses_semicolons);
        assert_eq!(js.file_extension(), "mjs");
        assert_eq!(js.block_syntax().indent_unit, "    ");
        assert_eq!(js.render_string_literal("hi"), "\"hi\"");
    }

    #[test]
    fn test_visibility_top_level() {
        let js = JavaScript::new();
        assert_eq!(
            js.render_visibility(Visibility::Public, DeclarationContext::TopLevel),
            "export "
        );
        assert_eq!(
            js.render_visibility(Visibility::Private, DeclarationContext::TopLevel),
            ""
        );
    }

    #[test]
    fn test_visibility_member() {
        let js = JavaScript::new();
        // JS has no member visibility keywords.
        assert_eq!(
            js.render_visibility(Visibility::Public, DeclarationContext::Member),
            ""
        );
        assert_eq!(
            js.render_visibility(Visibility::Private, DeclarationContext::Member),
            ""
        );
        assert_eq!(
            js.render_visibility(Visibility::Protected, DeclarationContext::Member),
            ""
        );
    }

    #[test]
    fn test_no_abstract() {
        let js = JavaScript::new();
        assert_eq!(js.function_syntax().abstract_keyword, "");
    }

    #[test]
    fn test_no_implements() {
        let js = JavaScript::new();
        assert_eq!(js.type_decl_syntax().implements_keyword, "");
    }

    #[test]
    fn test_type_keyword() {
        let js = JavaScript::new();
        assert_eq!(js.type_keyword(TypeKind::Class), "class");
        assert_eq!(js.type_keyword(TypeKind::Struct), "class");
        assert_eq!(js.type_keyword(TypeKind::Interface), "class");
        assert_eq!(js.type_keyword(TypeKind::Enum), "class");
    }

    #[test]
    fn test_module_separator() {
        let js = JavaScript::new();
        assert_eq!(js.module_separator(), None);
    }

    #[test]
    fn import_validation_allows_async_and_contextual_names_and_handles_hyphenated_wildcards() {
        let js = JavaScript::new();

        for allowed in ["async", "from", "of", "get", "set", "type", "string"] {
            let group = ImportGroup::from(vec![ImportEntry {
                module: "pkg".into(),
                name: allowed.into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            }]);
            assert!(
                js.validate_resolved_imports(&group).is_ok(),
                "expected {allowed:?} to be a valid JS import binding"
            );
        }

        for rejected in ["await", "yield", "let", "eval", "arguments", "default"] {
            let group = ImportGroup::from(vec![ImportEntry {
                module: "pkg".into(),
                name: "x".into(),
                alias: Some(rejected.into()),
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            }]);
            assert!(
                matches!(
                    js.validate_resolved_imports(&group),
                    Err(SigilStitchError::Import {
                        source: crate::error::ImportError::InvalidResolvedImports { .. }
                    })
                ),
                "expected {rejected:?} to be rejected as JS import binding"
            );
        }

        let wildcard = ImportGroup::from(vec![ImportEntry {
            module: "@scope/my-pkg".into(),
            name: String::new(),
            alias: None,
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: true,
        }]);
        assert!(js.validate_resolved_imports(&wildcard).is_ok());
        assert_eq!(
            js.render_imports(&wildcard),
            "import * as MyPkg from '@scope/my-pkg';"
        );
    }
}
