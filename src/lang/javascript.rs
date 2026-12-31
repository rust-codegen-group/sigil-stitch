//! JavaScript language implementation.

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::import::{ImportEntry, ImportGroup};
use crate::lang::capability::{
    FunctionBodyPolicy, FunctionCapability, FunctionCapabilityProfile, FunctionContext,
    FunctionForm, LanguageCapabilities, TypeCapability, TypeDeclarationCapability,
    TypeKindCapabilityProfile, VariantCapability, VariantCapabilityProfile,
};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};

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
    quote: char,
    /// Indent with this string (default: "  ").
    pub indent: String,
    /// File extension (default: "js"). Set to "mjs" or "cjs" for explicit module type.
    pub extension: String,
    /// Whether to emit semicolons (default: true).
    pub semicolons: bool,
}

impl Default for JavaScript {
    fn default() -> Self {
        Self {
            quote: '\'',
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

    /// Use single quotes for string literals and import paths.
    pub fn with_single_quotes(mut self) -> Self {
        self.quote = '\'';
        self
    }

    /// Use double quotes for string literals and import paths.
    pub fn with_double_quotes(mut self) -> Self {
        self.quote = '"';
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

    fn format_named_import(
        &self,
        names: &[String],
        module: &str,
        semi: &str,
        width: usize,
    ) -> String {
        let module_literal = self.render_string_literal(module);
        let single_line = format!(
            "import {{ {} }} from {module_literal}{semi}",
            names.join(", ")
        );
        if names.len() <= 1 || crate::code_renderer::text_display_width(&single_line) <= width {
            return single_line;
        }

        let mut out = String::from("import {\n");
        for name in names {
            out.push_str(&self.indent);
            out.push_str(name);
            out.push_str(",\n");
        }
        out.push_str(&format!("}} from {module_literal}{semi}"));
        out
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
        let quote = self.quote;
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

#[deny(deprecated)]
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
        self.render_imports_with_width(imports, usize::MAX)
    }

    fn render_imports_with_width(&self, imports: &ImportGroup, width: usize) -> String {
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
                lines.push(self.format_named_import(&names, module, semi, width));
            }
        }

        lines.join("\n")
    }

    fn import_only_file_suffix(&self) -> &str {
        ""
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
}

#[cfg(test)]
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
    fn quote_selection_can_restore_the_default() {
        let input = "'\"\\\n";
        let default = JavaScript::new().render_string_literal(input);
        let other = JavaScript::new().with_double_quotes();
        assert_ne!(other.render_string_literal(input), default);
        assert_eq!(
            other.with_single_quotes().render_string_literal(input),
            default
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
            .with_double_quotes()
            .with_extension("mjs")
            .with_indent("    ");
        assert_eq!(js.render_statement_end().unwrap(), "");
        assert_eq!(js.file_extension(), "mjs");
        assert_eq!(js.indent_unit(), "    ");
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

    #[test]
    fn render_imports_with_width_wraps_multi_name_and_keeps_single_name_flat() {
        let single_long = ImportGroup::from(vec![ImportEntry {
            module: "./very/long/configuration/module/path".into(),
            name: "VeryLongConfigurationObject".into(),
            alias: None,
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        assert_eq!(
            JavaScript::new().render_imports_with_width(&single_long, 40),
            "import { VeryLongConfigurationObject } from './very/long/configuration/module/path';"
        );

        let multi = ImportGroup::from(vec![
            ImportEntry {
                module: "./http".into(),
                name: "requestHandler".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "./http".into(),
                name: "responseParser".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        assert_eq!(
            JavaScript::new().render_imports_with_width(&multi, 80),
            "import { requestHandler, responseParser } from './http';"
        );
        assert_eq!(
            JavaScript::new().render_imports_with_width(&multi, 40),
            "import {\n  requestHandler,\n  responseParser,\n} from './http';"
        );
        assert_eq!(
            JavaScript::new()
                .with_double_quotes()
                .with_indent("    ")
                .with_semicolons(false)
                .render_imports_with_width(&multi, 40),
            "import {\n    requestHandler,\n    responseParser,\n} from \"./http\""
        );
        assert_eq!(JavaScript::new().import_only_file_suffix(), "");
    }
}
