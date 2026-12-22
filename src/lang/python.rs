//! Python language implementation.

use crate::code_block::CodeBlock;
use crate::code_node::{BlockIntent, CodeNode};
use crate::error::{FunctionLoweringError, ImportError, SigilStitchError};
use crate::import::{ImportEntry, ImportGroup};
use crate::lang::capability::{
    FunctionCapability, FunctionCapabilityProfile, FunctionContext, FunctionForm,
    LanguageCapabilities, TypeCapability, TypeDeclarationCapability, TypeKindCapabilityProfile,
    VariantCapability, VariantCapabilityProfile,
};
#[expect(deprecated, reason = "0.6.8 compatibility implementation")]
use crate::lang::config::{
    BlockSyntaxConfig, EnumAndAnnotationConfig, FunctionSyntaxConfig, GenericSyntaxConfig,
    QuoteStyle, TypeDeclSyntaxConfig, TypePresentationConfig,
};
use crate::lang::{CodeLang, CommentLayout, FunctionIntent, RendererLang};
use crate::spec::annotation_spec::AnnotationNameRef;
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};
#[expect(
    deprecated,
    reason = "re-export or import released compatibility inputs"
)]
use crate::spec::where_spec::TypeParamSpec;
#[expect(deprecated, reason = "0.6.8 compatibility implementation")]
use crate::type_name::{AssociatedTypeStyle, FunctionPresentation, TypeName, TypePresentation};

use unicode_width::UnicodeWidthStr;

/// Python language implementation.
///
/// Python-specific behaviors:
/// - 4-space indentation (PEP 8 default)
/// - Indent-based blocks (`:` to open, no closing delimiter)
/// - No semicolons
/// - `from module import name` imports with PEP 8 grouping
/// - Visibility by naming convention (no keywords)
/// - `class` keyword for all type kinds
/// - `[T]` generic syntax for type hints (PEP 585+)
/// - Docstrings inside function/class bodies
/// - Decorators via the existing `annotations` mechanism
///
/// # Type hints
///
/// Python uses `[]` for generic type hints. Use [`crate::type_name::TypeName::generic`] for
/// parameterized types:
/// ```text
/// TypeName::generic("list", vec![TypeName::primitive("int")])   // list[int]
/// TypeName::generic("dict", vec![                               // dict[str, int]
///     TypeName::primitive("str"),
///     TypeName::primitive("int"),
/// ])
/// TypeName::generic("Optional", vec![TypeName::primitive("str")]) // Optional[str]
/// ```
///
/// # Decorators
///
/// Use the `annotation()` builder method on `FunSpec` or `TypeSpec`:
/// ```text
/// fb.annotation(CodeBlock::of("@staticmethod", ()).unwrap());
/// tb.annotation(CodeBlock::of("@dataclass", ()).unwrap());
/// ```
#[derive(Debug, Clone)]
pub struct Python {
    /// Indent with this string (default: "    " — 4 spaces per PEP 8).
    pub indent: String,
    /// Quote style for string literals. Python accepts both; `Double` is the
    /// Ruff-compatible default preference and chooses the quote requiring fewer
    /// escapes, while `Single` remains available explicitly.
    #[deprecated(
        note = "legacy 0.6.8 field; use Python::with_single_quotes() or Python::with_double_quotes()"
    )]
    #[expect(deprecated, reason = "0.6.8 compatibility field")]
    pub quote_style: QuoteStyle,
    /// File extension (default: "py"). Set to "pyi" for stub files.
    pub extension: String,
}

/// Construct a standalone Python keyword argument fragment (`label=value`).
///
/// Use this when a structured fragment is built separately from its outer call;
/// the fragment preserves the existing `CodeBlock` structure without being
/// mistaken for a statement assignment.
pub fn keyword_argument(label: CodeBlock, value: CodeBlock) -> CodeBlock {
    crate::lang::python_layout::keyword_argument(label, value)
}

impl Default for Python {
    #[expect(deprecated, reason = "0.6.8 quote-style compatibility bridge")]
    fn default() -> Self {
        Self {
            indent: "    ".to_string(),
            quote_style: QuoteStyle::Double,
            extension: "py".to_string(),
        }
    }
}

impl Python {
    /// Create a new Python language instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the quote style used for string literals.
    #[deprecated(
        note = "legacy 0.6.8 setter; use Python::with_single_quotes() or Python::with_double_quotes()"
    )]
    #[expect(deprecated, reason = "0.6.8 compatibility setter")]
    pub fn with_quote_style(mut self, qs: QuoteStyle) -> Self {
        self.quote_style = qs;
        self
    }

    /// Use single quotes for string literals.
    #[expect(deprecated, reason = "updates the 0.6.8 compatibility field")]
    pub fn with_single_quotes(mut self) -> Self {
        self.quote_style = QuoteStyle::Single;
        self
    }

    /// Use double quotes for string literals.
    #[expect(deprecated, reason = "updates the 0.6.8 compatibility field")]
    pub fn with_double_quotes(mut self) -> Self {
        self.quote_style = QuoteStyle::Double;
        self
    }

    /// Set the indent string (e.g., `"    "` for 4-space PEP 8, `"  "` for 2-space).
    pub fn with_indent(mut self, s: &str) -> Self {
        self.indent = s.to_string();
        self
    }

    /// Set the file extension (e.g., `"py"` or `"pyi"`).
    pub fn with_extension(mut self, s: &str) -> Self {
        self.extension = s.to_string();
        self
    }

    #[expect(deprecated, reason = "0.6.8 quote compatibility bridge")]
    fn quote_char_for(&self, value: &str) -> char {
        match self.quote_style {
            QuoteStyle::Single => '\'',
            QuoteStyle::Double => {
                let single_quotes = value.chars().filter(|&character| character == '\'').count();
                let double_quotes = value.chars().filter(|&character| character == '"').count();
                if double_quotes > single_quotes {
                    '\''
                } else {
                    '"'
                }
            }
        }
    }
}

fn python_block_open_from_condition_text(condition: &str) -> Option<&'static str> {
    if condition.trim_end().ends_with(':') {
        Some("")
    } else {
        None
    }
}

const PYTHON_RESERVED: &[&str] = &[
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue",
    "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import",
    "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while",
    "with", "yield",
];

fn is_valid_python_import_name(name: &str) -> bool {
    use unicode_normalization::UnicodeNormalization;

    let mut characters = name.chars();
    let valid_lexeme = characters
        .next()
        .is_some_and(|character| character == '_' || unicode_ident::is_xid_start(character))
        && characters.all(unicode_ident::is_xid_continue);
    if !valid_lexeme {
        return false;
    }
    let normalized: String = name.nfkc().collect();
    !PYTHON_RESERVED.contains(&normalized.as_str())
}

fn normalized_python_import_binding(binding: &str) -> Option<String> {
    use unicode_normalization::UnicodeNormalization;

    let mut characters = binding.chars();
    let valid_lexeme = characters
        .next()
        .is_some_and(|character| character == '_' || unicode_ident::is_xid_start(character))
        && characters.all(unicode_ident::is_xid_continue);
    if !valid_lexeme {
        return None;
    }
    let normalized: String = binding.nfkc().collect();
    (normalized != "__debug__" && !PYTHON_RESERVED.contains(&normalized.as_str()))
        .then_some(normalized)
}

/// Common Python stdlib top-level module names.
/// Used to separate stdlib imports from third-party imports (PEP 8).
const PYTHON_STDLIB: &[&str] = &[
    "abc",
    "argparse",
    "ast",
    "asyncio",
    "base64",
    "bisect",
    "builtins",
    "calendar",
    "cmath",
    "collections",
    "concurrent",
    "contextlib",
    "copy",
    "csv",
    "ctypes",
    "dataclasses",
    "datetime",
    "decimal",
    "difflib",
    "email",
    "enum",
    "errno",
    "functools",
    "glob",
    "gzip",
    "hashlib",
    "heapq",
    "hmac",
    "html",
    "http",
    "importlib",
    "inspect",
    "io",
    "itertools",
    "json",
    "logging",
    "math",
    "mimetypes",
    "multiprocessing",
    "operator",
    "os",
    "pathlib",
    "pickle",
    "platform",
    "pprint",
    "queue",
    "random",
    "re",
    "secrets",
    "shutil",
    "signal",
    "socket",
    "sqlite3",
    "ssl",
    "statistics",
    "string",
    "struct",
    "subprocess",
    "sys",
    "tempfile",
    "textwrap",
    "threading",
    "time",
    "timeit",
    "traceback",
    "types",
    "typing",
    "unittest",
    "urllib",
    "uuid",
    "warnings",
    "weakref",
    "xml",
    "zipfile",
    "zlib",
];

/// Returns true if the module path looks like a Python stdlib package.
fn is_stdlib(module: &str) -> bool {
    let top = module.split('.').next().unwrap_or(module);
    PYTHON_STDLIB.contains(&top)
}

#[deny(deprecated)]
impl RendererLang for Python {
    fn lower_type_name(
        &self,
        type_name: &crate::type_name::TypeName,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::type_name_lowering::python(type_name)
    }
    fn file_extension(&self) -> &str {
        &self.extension
    }

    fn reserved_words(&self) -> &[&str] {
        PYTHON_RESERVED
    }

    fn render_string_literal(&self, s: &str) -> String {
        let quote = self.quote_char_for(s);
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
        let quote = self.quote_char_for(s);
        let mut escaped = String::with_capacity(s.len() + 3);
        escaped.push('f');
        escaped.push(quote);
        for character in s.chars() {
            match character {
                '\\' => escaped.push_str("\\\\"),
                value if value == quote => {
                    escaped.push('\\');
                    escaped.push(value);
                }
                value => escaped.push(value),
            }
        }
        escaped.push(quote);
        escaped
    }

    fn line_comment_prefix(&self) -> &str {
        "#"
    }

    fn comment_layout(&self, text: &str) -> CommentLayout {
        if is_pragma_comment(text) {
            CommentLayout::WidthOpaque
        } else {
            CommentLayout::WidthAware
        }
    }

    fn block_open_for(&self, condition: &str) -> Option<&str> {
        python_block_open_from_condition_text(condition)
    }

    fn block_open_for_intent(&self, _intent: BlockIntent, condition: &str) -> Option<&str> {
        if condition.trim_end().ends_with(':') {
            Some("")
        } else {
            Some(":")
        }
    }

    fn module_separator(&self) -> Option<&str> {
        Some(".")
    }

    // --- Config struct accessors ---

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn type_presentation(&self) -> TypePresentationConfig<'_> {
        TypePresentationConfig {
            array: TypePresentation::GenericWrap { name: "list" },
            readonly_array: Some(TypePresentation::GenericWrap { name: "list" }),
            optional_absent_literal: "None",
            map: TypePresentation::Delimited {
                open: "dict[",
                sep: ", ",
                close: "]",
            },
            tuple: TypePresentation::GenericWrap { name: "tuple" },
            function: FunctionPresentation {
                keyword: "",
                params_open: "Callable[[",
                params_sep: ", ",
                params_close: "]",
                arrow: ", ",
                return_first: false,
                curried: false,
                wrapper_open: "",
                wrapper_close: "]",
            },
            associated_type: AssociatedTypeStyle::DotAccess,
            ..Default::default()
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn generic_syntax(&self) -> GenericSyntaxConfig<'_> {
        GenericSyntaxConfig {
            open: "[",
            close: "]",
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
        Ok("")
    }

    fn render_block_open(
        &self,
        _intent: BlockIntent,
        condition: &str,
    ) -> Result<&str, crate::error::SigilStitchError> {
        Ok(python_block_open_from_condition_text(condition).unwrap_or(":"))
    }

    fn render_block_close(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<&str, crate::error::SigilStitchError> {
        Ok("")
    }

    fn render_branch_transition(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<String, crate::error::SigilStitchError> {
        Ok(String::new())
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn block_syntax(&self) -> BlockSyntaxConfig<'_> {
        BlockSyntaxConfig {
            block_open: ":",
            block_close: "",
            indent_unit: &self.indent,
            uses_semicolons: false,
            field_terminator: "",
            bases_close: ")",
            ..Default::default()
        }
    }
}

const PY_CLASS_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] =
    &[TypeDeclarationCapability::Attributes];
const PY_CLASS_CAPABILITIES: &[TypeCapability] = &[
    TypeCapability::RecordFields,
    TypeCapability::Methods,
    TypeCapability::NominalSubtyping,
    TypeCapability::InterfaceImplementation,
];
const PY_TYPES: &[TypeKindCapabilityProfile] = &[
    TypeKindCapabilityProfile::new(
        TypeKind::Class,
        PY_CLASS_DECLARATION_CAPABILITIES,
        PY_CLASS_CAPABILITIES,
    ),
    // Struct/Interface/Trait are represented as Python classes.
    TypeKindCapabilityProfile::new(
        TypeKind::Struct,
        PY_CLASS_DECLARATION_CAPABILITIES,
        PY_CLASS_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Interface,
        PY_CLASS_DECLARATION_CAPABILITIES,
        PY_CLASS_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Trait,
        PY_CLASS_DECLARATION_CAPABILITIES,
        PY_CLASS_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Enum,
        &[],
        &[
            TypeCapability::Methods,
            TypeCapability::NominalSubtyping,
            TypeCapability::Variants,
        ],
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::TypeAlias,
        &[TypeDeclarationCapability::ParametricPolymorphism],
        &[],
    ),
    TypeKindCapabilityProfile::new(TypeKind::Newtype, &[], &[]),
];

const PY_VARIANTS: &[VariantCapabilityProfile] = &[VariantCapabilityProfile::new(
    TypeKind::Enum,
    &[VariantCapability::Discriminant],
)];

const PY_TOP_LEVEL_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    // AsyncEffect = async def
    FunctionCapability::AsyncEffect,
    // Attributes = decorators
    FunctionCapability::Attributes,
    // default parameter values
    FunctionCapability::DefaultParameters,
    // ExplicitReturns = return annotation
    FunctionCapability::ExplicitReturns,
    FunctionCapability::TypedParameters,
];
const PY_MEMBER_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    // AsyncEffect = async def
    FunctionCapability::AsyncEffect,
    // Attributes = decorators
    FunctionCapability::Attributes,
    // default parameter values
    FunctionCapability::DefaultParameters,
    // ExplicitReturns = return annotation
    FunctionCapability::ExplicitReturns,
    // StaticMethod = is_static paired with the frozen decorator recognizer
    FunctionCapability::StaticMethod,
    FunctionCapability::TypedParameters,
];
const PY_CONSTRUCTOR_CAPABILITIES: &[FunctionCapability] = &[
    FunctionCapability::Attributes,
    FunctionCapability::ConstructorDelegation,
    FunctionCapability::DefaultParameters,
    FunctionCapability::ExplicitReturns,
    FunctionCapability::TypedParameters,
];
const PY_FUNCTIONS: &[FunctionCapabilityProfile] = &[
    FunctionCapabilityProfile::new(
        FunctionContext::TopLevel,
        FunctionForm::Function,
        PY_TOP_LEVEL_FUNCTION_CAPABILITIES,
    ),
    FunctionCapabilityProfile::new(
        FunctionContext::Member,
        FunctionForm::Function,
        PY_MEMBER_FUNCTION_CAPABILITIES,
    ),
    FunctionCapabilityProfile::new(
        FunctionContext::Member,
        FunctionForm::Constructor,
        PY_CONSTRUCTOR_CAPABILITIES,
    ),
    FunctionCapabilityProfile::new(
        FunctionContext::InterfaceMember,
        FunctionForm::Function,
        PY_MEMBER_FUNCTION_CAPABILITIES,
    ),
    FunctionCapabilityProfile::new(
        FunctionContext::InterfaceMember,
        FunctionForm::Constructor,
        PY_CONSTRUCTOR_CAPABILITIES,
    ),
];

/// Recognize the exact decorator spellings used by the documented 0.6.8
/// `is_static().annotation(...)` pattern. This is intentionally private and
/// Python-local: raw annotation blocks remain opaque to generic specs and
/// lowerers, and no shared syntax hook grows from this compatibility case.
fn has_legacy_static_decorator(function: FunctionIntent<'_>) -> bool {
    function.annotation_specs().iter().any(|annotation| {
        let name = match annotation.name() {
            AnnotationNameRef::Simple(name) => Some(name),
            AnnotationNameRef::Importable(type_name) => type_name.simple_name(),
        };
        matches!(name, Some("staticmethod" | "classmethod"))
    }) || function
        .annotations()
        .iter()
        .filter_map(python_plain_decorator_name)
        .any(|name| matches!(name.as_str(), "staticmethod" | "classmethod"))
}

fn python_plain_decorator_name(block: &CodeBlock) -> Option<String> {
    if let [CodeNode::Attribute(name)] = block.nodes.as_slice() {
        return Some(name.trim().to_string());
    }

    fn append_plain_text(nodes: &[CodeNode], text: &mut String) -> bool {
        for node in nodes {
            match node {
                CodeNode::Literal(part) | CodeNode::InlineLiteral(part) => text.push_str(part),
                CodeNode::Nested(block) if append_plain_text(&block.nodes, text) => {}
                _ => return false,
            }
        }
        true
    }

    let mut text = String::new();
    if !append_plain_text(&block.nodes, &mut text) {
        return None;
    }
    text.trim()
        .strip_prefix('@')
        .map(|name| name.trim().to_string())
}

impl CodeLang for Python {
    fn validate_resolved_imports(
        &self,
        imports: &crate::import::ImportGroup,
    ) -> Result<(), crate::error::SigilStitchError> {
        if imports
            .entries()
            .iter()
            .any(|entry| entry.module == "__future__" && (entry.is_wildcard || entry.name == "*"))
        {
            return Err(ImportError::InvalidResolvedImports {
                language: self.file_extension().to_string(),
                reason: "Python does not permit wildcard imports from __future__".to_string(),
            }
            .into());
        }
        let mut normalized_bindings = std::collections::HashSet::new();
        for entry in imports.entries() {
            if entry.is_side_effect {
                if entry.is_wildcard
                    || !entry.name.is_empty()
                    || entry.alias.is_some()
                    || entry.is_type_only
                {
                    return Err(ImportError::InvalidResolvedImports {
                        language: self.file_extension().to_string(),
                        reason: "Python side-effect import cannot carry a name, alias, wildcard, or type-only marker"
                            .to_string(),
                    }.into());
                }
                continue;
            }
            if entry.is_wildcard {
                if !entry.name.is_empty() || entry.alias.is_some() || entry.is_type_only {
                    return Err(ImportError::InvalidResolvedImports {
                        language: self.file_extension().to_string(),
                        reason:
                            "Python wildcard import cannot carry a name, alias, or type-only marker"
                                .to_string(),
                    }
                    .into());
                }
                continue;
            }
            if !is_valid_python_import_name(&entry.name) {
                return Err(ImportError::InvalidResolvedImports {
                    language: self.file_extension().to_string(),
                    reason: format!(
                        "Python imported name {:?} is not a valid identifier",
                        entry.name
                    ),
                }
                .into());
            }
            let binding = entry.resolved_name();
            let Some(normalized) = normalized_python_import_binding(binding) else {
                return Err(ImportError::InvalidResolvedImports {
                    language: self.file_extension().to_string(),
                    reason: format!("Python import binding {binding:?} is not a valid identifier"),
                }
                .into());
            };
            if !normalized_bindings.insert(normalized) {
                return Err(ImportError::InvalidResolvedImports {
                    language: self.file_extension().to_string(),
                    reason: format!(
                        "multiple Python imports produce the normalized local binding {binding:?}"
                    ),
                }
                .into());
            }
        }
        Ok(())
    }
    fn capabilities(&self) -> LanguageCapabilities<'_> {
        LanguageCapabilities::strict()
            .with_types(PY_TYPES)
            .with_functions(PY_FUNCTIONS)
            .with_variants(PY_VARIANTS)
            .with_fields(crate::lang::field_lowering::python::PROFILES)
    }

    fn validate_type(&self, type_: crate::lang::TypeIntent<'_>) -> Result<(), SigilStitchError> {
        crate::lang::type_lowering::python::validate(self, type_)
    }

    fn lower_type(
        &self,
        type_: crate::lang::ValidatedType<'_>,
    ) -> Result<Vec<CodeBlock>, SigilStitchError> {
        crate::lang::type_lowering::python::lower(self, type_)
    }

    fn lower_function(
        &self,
        function: crate::spec::fun_spec::ValidatedFunction<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::python_function_lowering::lower(self, function)
    }

    fn validate_fields(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::field_lowering::python::validate(self, fields)
    }

    fn collect_field_validation_errors(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        crate::lang::field_lowering::python::collect_validation_errors(self, fields, errors);
    }

    fn lower_fields(
        &self,
        fields: crate::lang::ValidatedFields<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::field_lowering::python::lower(self, fields)
    }

    fn lower_variants(
        &self,
        variants: crate::lang::ValidatedVariants<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::variant_lowering::python::lower(self, variants)
    }

    fn constructor_name_matches(&self, name: &str, _declaring_type: Option<&str>) -> bool {
        name == "__init__"
    }

    fn static_constructor_name_matches(&self, _name: &str, _declaring_type: Option<&str>) -> bool {
        false
    }

    fn constructor_name_is_valid(&self, name: &str, _declaring_type: Option<&str>) -> bool {
        name == "__init__"
    }

    fn validate_function(&self, function: FunctionIntent<'_>) -> Result<(), SigilStitchError> {
        if let Some(returns) = function.returns() {
            crate::lang::python_function_lowering::validate_returns(self, function)?;
            if function.form() == FunctionForm::Constructor
                && let [return_type] = returns
                && return_type.simple_name() != Some("None")
            {
                return Err(FunctionLoweringError::InvalidConstructorReturnType {
                    language: self.file_extension().into(),
                    function_name: function.name().into(),
                    return_type: format!("{return_type:?}"),
                }
                .into());
            }
        }
        let legacy_static_decorator = matches!(
            function.function_context(),
            FunctionContext::Member | FunctionContext::InterfaceMember
        ) && function.form() != FunctionForm::Constructor
            && function.modifiers().is_static
            && has_legacy_static_decorator(function);
        if function.modifiers().is_static
            && function.form() != FunctionForm::Constructor
            && !legacy_static_decorator
        {
            return Err(FunctionLoweringError::UnsupportedFunctionCapabilities {
                language: self.file_extension().to_string(),
                function_name: function.name().to_string(),
                context: function.function_context(),
                form: function.form(),
                capabilities: vec![FunctionCapability::StaticMethod],
            }
            .into());
        }
        Ok(())
    }

    fn function_parameters_require_trailing_defaults(
        &self,
        _context: FunctionContext,
        _form: FunctionForm,
    ) -> bool {
        true
    }

    fn render_imports(&self, imports: &ImportGroup) -> String {
        self.render_imports_with_width(imports, usize::MAX)
    }

    fn render_imports_with_width(&self, imports: &ImportGroup, width: usize) -> String {
        if imports.entries().is_empty() {
            return String::new();
        }

        let mut future: Vec<&ImportEntry> = Vec::new();
        let mut side_effect_and_wildcard: Vec<String> = Vec::new();
        let mut stdlib: std::collections::BTreeMap<&str, Vec<&ImportEntry>> =
            std::collections::BTreeMap::new();
        let mut thirdparty: std::collections::BTreeMap<&str, Vec<&ImportEntry>> =
            std::collections::BTreeMap::new();

        for entry in imports.entries() {
            if entry.is_side_effect {
                side_effect_and_wildcard.push(format!("import {}", entry.module));
            } else if entry.is_wildcard {
                side_effect_and_wildcard.push(format!("from {} import *", entry.module));
            } else if entry.module == "__future__" {
                future.push(entry);
            } else if is_stdlib(&entry.module) {
                stdlib.entry(entry.module.as_str()).or_default().push(entry);
            } else {
                thirdparty
                    .entry(entry.module.as_str())
                    .or_default()
                    .push(entry);
            }
        }

        let mut sections: Vec<String> = Vec::new();
        if !future.is_empty() {
            sections.push(render_from_import(
                "__future__",
                &future,
                width,
                imports,
                &self.indent,
            ));
        }
        if !side_effect_and_wildcard.is_empty() {
            sections.push(side_effect_and_wildcard.join("\n"));
        }
        for group in [&stdlib, &thirdparty] {
            if !group.is_empty() {
                let rendered: Vec<String> = group
                    .iter()
                    .map(|(module, entries)| {
                        render_from_import(module, entries, width, imports, &self.indent)
                    })
                    .collect();
                sections.push(rendered.join("\n"));
            }
        }

        sections.join("\n\n")
    }

    fn import_only_file_suffix(&self) -> &str {
        ""
    }

    fn top_level_member_separator(&self) -> &str {
        "\n\n"
    }

    fn trim_trailing_blank_lines(&self) -> bool {
        true
    }

    fn render_doc_comment(&self, lines: &[&str]) -> String {
        if lines.len() == 1 {
            format!("\"\"\"{}\"\"\"", lines[0])
        } else {
            let mut result = String::from("\"\"\"");
            for line in lines {
                result.push('\n');
                result.push_str(line);
            }
            result.push_str("\n\"\"\"");
            result
        }
    }

    fn render_visibility(&self, _vis: Visibility, _ctx: DeclarationContext) -> &str {
        // Python uses naming conventions (_private, __mangled), not keywords.
        ""
    }

    fn function_keyword(&self, _ctx: DeclarationContext) -> &str {
        "def"
    }

    fn type_keyword(&self, kind: TypeKind) -> &str {
        match kind {
            TypeKind::TypeAlias => "type",
            TypeKind::Newtype => "class",
            _ => "class",
        }
    }

    fn methods_inside_type_body(&self, _kind: TypeKind) -> bool {
        true
    }

    fn render_newtype_line(&self, _visibility: &str, name: &str, inner: &str) -> String {
        format!("{name} = NewType(\"{name}\", {inner})")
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
        CodeBlock::of(&format!("{name} = NewType(\"{name}\", %T)"), inner.clone())
    }

    fn doc_comment_inside_body(&self) -> bool {
        true
    }

    fn fun_block_open(&self) -> &str {
        ":"
    }

    fn type_header_block_open(&self, _kind: crate::spec::modifiers::TypeKind) -> &str {
        ":"
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn optional_field_style(&self) -> crate::lang::config::OptionalFieldStyle {
        crate::lang::config::OptionalFieldStyle::UnionWithNone(" | ")
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn function_syntax(&self) -> FunctionSyntaxConfig<'_> {
        FunctionSyntaxConfig {
            return_type_separator: " -> ",
            constructor_keyword: "def",
            empty_body: "...",
            static_keyword: "",
            ..Default::default()
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn type_decl_syntax(&self) -> TypeDeclSyntaxConfig<'_> {
        TypeDeclSyntaxConfig {
            super_type_keyword: "(",
            implements_keyword: ", ",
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

/// Tool directives on Python source lines do not influence expression fit.
pub(crate) fn is_pragma_comment(comment: &str) -> bool {
    let comment = comment.trim_start();
    comment.starts_with("type: ignore")
        || comment.starts_with("noqa")
        || comment.starts_with("ruff:")
        || comment.starts_with("fmt:")
}

/// Render a `from module import name1, name2` line.
fn render_from_import(
    module: &str,
    entries: &[&ImportEntry],
    width: usize,
    imports: &ImportGroup,
    indent_unit: &str,
) -> String {
    let mut names = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for entry in entries {
        let local_name = entry.alias.as_deref().unwrap_or(&entry.name);
        if seen.insert(local_name) {
            names.push(match &entry.alias {
                Some(alias) => format!("{} as {alias}", entry.name),
                None if imports
                    .request_summary(module, &entry.name)
                    .is_some_and(|summary| summary.has_same_name_alias()) =>
                {
                    format!("{} as {}", entry.name, entry.name)
                }
                None => entry.name.clone(),
            });
        }
    }
    names.sort();

    let inline = format!("from {module} import {}", names.join(", "));
    if inline.width() <= width {
        return inline;
    }

    let mut wrapped = format!("from {module} import (\n");
    for name in names {
        wrapped.push_str(indent_unit);
        wrapped.push_str(&name);
        wrapped.push_str(",\n");
    }
    wrapped.push(')');
    wrapped
}

#[cfg(test)]
#[expect(deprecated, reason = "0.6.8 compatibility assertions")]
mod tests {
    use super::*;

    #[test]
    fn test_file_extension() {
        let py = Python::new();
        assert_eq!(py.file_extension(), "py");
    }

    #[test]
    fn test_escape_reserved() {
        let py = Python::new();
        assert_eq!(py.escape_reserved("class"), "class_");
        assert_eq!(py.escape_reserved("name"), "name");
        assert_eq!(py.escape_reserved("import"), "import_");
    }

    #[test]
    fn test_render_imports_single() {
        let py = Python::new();
        let imports = ImportGroup::from(vec![ImportEntry {
            module: "json".into(),
            name: "dumps".into(),
            alias: None,
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        assert_eq!(py.render_imports(&imports), "from json import dumps");
    }

    #[test]
    fn test_render_imports_same_module_merged() {
        let py = Python::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "typing".into(),
                name: "Optional".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "typing".into(),
                name: "List".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        assert_eq!(
            py.render_imports(&imports),
            "from typing import List, Optional"
        );
    }

    #[test]
    fn test_render_imports_grouped() {
        let py = Python::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "json".into(),
                name: "dumps".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "flask".into(),
                name: "Flask".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        let output = py.render_imports(&imports);
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines[0], "from json import dumps");
        assert_eq!(lines[1], "");
        assert_eq!(lines[2], "from flask import Flask");
    }

    #[test]
    fn test_render_imports_places_future_first() {
        let py = Python::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "flask".into(),
                name: "Flask".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "os".into(),
                name: String::new(),
                alias: None,
                is_type_only: false,
                is_side_effect: true,
                is_wildcard: false,
            },
            ImportEntry {
                module: "json".into(),
                name: "dumps".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "__future__".into(),
                name: "annotations".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        assert_eq!(
            py.render_imports(&imports),
            "from __future__ import annotations\n\nimport os\n\nfrom json import dumps\n\nfrom flask import Flask"
        );

        let future_only = ImportGroup::from(vec![ImportEntry {
            module: "__future__".into(),
            name: "annotations".into(),
            alias: None,
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        assert_eq!(
            py.render_imports(&future_only),
            "from __future__ import annotations"
        );

        let wildcard_future = ImportGroup::from(vec![ImportEntry {
            module: "__future__".into(),
            name: "*".into(),
            alias: None,
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: true,
        }]);
        let error = py.validate_resolved_imports(&wildcard_future).unwrap_err();
        assert!(
            matches!(
                error,
                SigilStitchError::Import { source: crate::error::ImportError::InvalidResolvedImports { ref reason, .. } }
                    if reason.contains("__future__")
            ),
            "{error:?}"
        );

        let named_star_future = ImportGroup::from(vec![ImportEntry {
            module: "__future__".into(),
            name: "*".into(),
            alias: None,
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        let named_star_error = py
            .validate_resolved_imports(&named_star_future)
            .unwrap_err();
        assert!(
            matches!(
                named_star_error,
                SigilStitchError::Import { source: crate::error::ImportError::InvalidResolvedImports { ref reason, .. } }
                    if reason.contains("__future__")
            ),
            "{named_star_error:?}"
        );

        assert_eq!(py.render_imports(&ImportGroup::new()), "");

        let wrapped_file = crate::spec::file_spec::FileSpec::builder_with("app.py", Python::new())
            .add_import(crate::spec::import_spec::ImportSpec::side_effect("os"))
            .add_import(crate::spec::import_spec::ImportSpec::wildcard("math"))
            .add_import(crate::spec::import_spec::ImportSpec::named(
                "__future__",
                "annotations",
            ))
            .add_import(crate::spec::import_spec::ImportSpec::named(
                "__future__",
                "division",
            ))
            .add_code(
                CodeBlock::of(
                    "value: %T = %T",
                    (
                        TypeName::importable("pathlib", "Path"),
                        TypeName::importable("pydantic", "BaseModel"),
                    ),
                )
                .unwrap(),
            )
            .build()
            .unwrap();
        let rendered_narrow = wrapped_file.render(32).unwrap();
        assert_eq!(
            rendered_narrow,
            "from __future__ import (\n    annotations,\n    division,\n)\n\nimport os\nfrom math import *\n\nfrom pathlib import Path\n\nfrom pydantic import BaseModel\n\n\nvalue: Path = BaseModel\n"
        );

        let invalid_wildcard_file =
            crate::spec::file_spec::FileSpec::builder_with("bad.py", Python::new())
                .add_import(crate::spec::import_spec::ImportSpec::wildcard("__future__"))
                .add_code(CodeBlock::of("pass", ()).unwrap())
                .build()
                .unwrap();
        let file_error = invalid_wildcard_file.render(80).unwrap_err();
        assert!(
            matches!(
                file_error,
                SigilStitchError::Import { source: crate::error::ImportError::InvalidResolvedImports { ref reason, .. } }
                    if reason.contains("__future__")
            ),
            "{file_error:?}"
        );
    }

    #[test]
    fn test_doc_comment_single_line() {
        let py = Python::new();
        assert_eq!(
            py.render_doc_comment(&["A simple docstring."]),
            "\"\"\"A simple docstring.\"\"\""
        );
    }

    #[test]
    fn test_doc_comment_multi_line() {
        let py = Python::new();
        let doc = py.render_doc_comment(&["First line.", "", "Second paragraph."]);
        assert!(doc.starts_with("\"\"\""));
        assert!(doc.ends_with("\"\"\""));
        assert!(doc.contains("First line."));
        assert!(doc.contains("Second paragraph."));
    }

    #[test]
    fn test_string_literal() {
        let py = Python::new();
        assert_eq!(py.render_string_literal("hello"), "\"hello\"");
        assert_eq!(py.render_string_literal("it's"), "\"it's\"");
    }

    #[test]
    fn quote_selection_apis_are_equivalent() {
        let input = "'\"\\\n";
        let legacy_setter = Python::new().with_quote_style(QuoteStyle::Double);
        let mut legacy_field = Python::new();
        legacy_field.quote_style = QuoteStyle::Double;
        let convenience = Python::new().with_double_quotes();

        assert_eq!(
            legacy_setter.render_string_literal(input),
            legacy_field.render_string_literal(input)
        );
        assert_eq!(
            legacy_setter.render_string_literal(input),
            convenience.render_string_literal(input)
        );
        assert_eq!(
            Python::new().render_string_literal(input),
            convenience.render_string_literal(input)
        );
        assert_ne!(
            Python::new()
                .with_single_quotes()
                .render_string_literal(input),
            Python::new().render_string_literal(input)
        );
    }

    #[test]
    fn string_literals_escape_source_controls_without_rewriting_unicode() {
        let py = Python::new();
        assert_eq!(py.render_string_literal(""), "\"\"");
        assert_eq!(
            py.render_string_literal("\0\u{0001}\u{0008}\t\n\u{000B}\u{000C}\r\u{001F}\u{007F}\u{0085}\u{2028}\u{2029}雪😀"),
            "\"\\x00\\x01\\b\\t\\n\\x0B\\f\\r\\x1F\\x7F\\x85\\u2028\\u2029雪😀\""
        );
        assert_eq!(
            py.render_string_literal("\0\u{0037}\u{0001}A$#{value}"),
            "\"\\x007\\x01A$#{value}\""
        );
        assert_eq!(
            Python::new()
                .with_double_quotes()
                .render_string_literal("'\"\\\r"),
            "\"'\\\"\\\\\\r\""
        );
    }

    #[test]
    fn string_singleton_types_lower_direct_homogeneous_mixed_and_nested_unions() {
        let py = Python::new();
        let render = |type_name| {
            CodeBlock::of("%T", (type_name,))
                .unwrap()
                .render_standalone(&py, 80)
                .unwrap()
        };

        assert_eq!(
            render(TypeName::string_literal("a'\\\n")),
            "Literal[\"a'\\\\\\n\"]"
        );
        assert_eq!(
            render(TypeName::union(vec![
                TypeName::string_literal("active"),
                TypeName::string_literal("inactive"),
            ])),
            "Literal[\"active\", \"inactive\"]"
        );
        assert_eq!(
            render(TypeName::union(vec![
                TypeName::string_literal("active"),
                TypeName::primitive("int"),
            ])),
            "Literal[\"active\"] | int"
        );
        assert_eq!(
            render(TypeName::union(vec![
                TypeName::union(vec![
                    TypeName::string_literal("active"),
                    TypeName::string_literal("inactive"),
                ]),
                TypeName::primitive("int"),
            ])),
            "Literal[\"active\", \"inactive\"] | int"
        );
    }

    #[test]
    fn string_singleton_target_import_participates_in_alias_resolution() {
        let block = CodeBlock::of(
            "external: %T\nsingleton: %T",
            (
                TypeName::importable_type("example", "Literal"),
                TypeName::string_literal("active"),
            ),
        )
        .unwrap();
        let file = crate::spec::file_spec::FileSpec::builder_with("literal.py", Python::new())
            .add_code(block)
            .build()
            .unwrap();
        let output = file.render(80).unwrap();

        assert!(output.contains("from example import Literal"), "{output}");
        assert!(
            output.contains("from typing import Literal as TypingLiteral"),
            "{output}"
        );
        assert!(output.contains("external: Literal"), "{output}");
        assert!(
            output.contains("singleton: TypingLiteral[\"active\"]"),
            "{output}"
        );
    }

    #[test]
    fn test_block_delimiters() {
        let py = Python::new();
        assert_eq!(py.block_syntax().block_open, ":");
        assert_eq!(py.block_syntax().block_close, "");
    }

    #[test]
    fn test_generic_delimiters() {
        let py = Python::new();
        assert_eq!(py.generic_syntax().open, "[");
        assert_eq!(py.generic_syntax().close, "]");
    }

    #[test]
    fn test_is_stdlib() {
        assert!(is_stdlib("json"));
        assert!(is_stdlib("typing"));
        assert!(is_stdlib("collections"));
        assert!(is_stdlib("os.path"));
        assert!(!is_stdlib("flask"));
        assert!(!is_stdlib("django.db"));
        assert!(!is_stdlib("requests"));
    }

    #[test]
    fn test_doc_inside_body() {
        let py = Python::new();
        assert!(py.doc_comment_inside_body());
    }

    #[test]
    fn test_empty_body() {
        let py = Python::new();
        assert_eq!(py.function_syntax().empty_body, "...");
    }

    #[test]
    fn test_python_builder_fluent() {
        let py = Python::new()
            .with_quote_style(QuoteStyle::Double)
            .with_extension("pyi")
            .with_indent("  ");
        assert_eq!(py.file_extension(), "pyi");
        assert_eq!(py.block_syntax().indent_unit, "  ");
        assert_eq!(py.render_string_literal("hi"), "\"hi\"");
    }

    #[test]
    fn test_module_separator() {
        let py = Python::new();
        assert_eq!(py.module_separator(), Some("."));
    }

    #[test]
    fn test_block_open_intent_completes_colon_only() {
        let py = Python::new();
        assert_eq!(
            py.block_open_for_intent(BlockIntent::If, "if x > 0"),
            Some(":")
        );
        assert_eq!(
            py.block_open_for_intent(BlockIntent::If, "if x > 0:"),
            Some("")
        );
        assert_eq!(
            py.block_open_for_intent(BlockIntent::Generic, "with open(path)"),
            Some(":")
        );
    }

    #[test]
    fn import_validation_rejects_debug_nfkc_keywords_and_normalized_collisions() {
        let py = Python::new();

        for bad in [
            "__debug__",
            "__ｄebug__",
            "__debug_＿",
            "not-valid",
            "import",
            "ｉｍｐｏｒｔ",
            "ｃｌａｓｓ",
            "Ｆａｌｓｅ",
            "Ｔｒｕｅ",
            "Ｎｏｎｅ",
        ] {
            let aliased = ImportGroup::from(vec![ImportEntry {
                module: "math".into(),
                name: "sin".into(),
                alias: Some(bad.into()),
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            }]);
            assert!(
                matches!(
                    py.validate_resolved_imports(&aliased),
                    Err(SigilStitchError::Import {
                        source: crate::error::ImportError::InvalidResolvedImports { .. }
                    })
                ),
                "expected alias {bad:?} to be rejected"
            );

            let unaliased = ImportGroup::from(vec![ImportEntry {
                module: "mod_a".into(),
                name: bad.into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            }]);
            assert!(
                matches!(
                    py.validate_resolved_imports(&unaliased),
                    Err(SigilStitchError::Import {
                        source: crate::error::ImportError::InvalidResolvedImports { .. }
                    })
                ),
                "expected unaliased binding {bad:?} to be rejected"
            );
        }

        // Importing __debug__ under a legal alias is valid in Python.
        let aliased_debug = ImportGroup::from(vec![ImportEntry {
            module: "mod_a".into(),
            name: "__debug__".into(),
            alias: Some("debug_flag".into()),
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        assert!(py.validate_resolved_imports(&aliased_debug).is_ok());

        // Valid Unicode identifiers and non-__debug__ names remain accepted.
        let valid_unicode = ImportGroup::from(vec![
            ImportEntry {
                module: "mod_a".into(),
                name: "alpha".into(),
                alias: Some("ｖａｌｉｄ".into()),
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "mod_b".into(),
                name: "beta".into(),
                alias: Some("__debug___".into()),
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        assert!(py.validate_resolved_imports(&valid_unicode).is_ok());

        // NFKC-equivalent bindings collide in Python and must be rejected.
        let nfkc_collision = ImportGroup::from(vec![
            ImportEntry {
                module: "mod_a".into(),
                name: "x".into(),
                alias: Some("foo".into()),
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "mod_b".into(),
                name: "y".into(),
                alias: Some("ｆｏｏ".into()),
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        assert!(matches!(
            py.validate_resolved_imports(&nfkc_collision),
            Err(SigilStitchError::Import { source: crate::error::ImportError::InvalidResolvedImports { ref reason, .. } })
                if reason.contains("normalized local binding")
        ));

        // Invalid imported names (keywords, non-identifiers, wildcard `*`) are rejected even when aliased.
        for bad_name in ["class", "True", "foo-bar", "*", "123", "ｉｍｐｏｒｔ"] {
            let aliased_bad_name = ImportGroup::from(vec![ImportEntry {
                module: "mod_a".into(),
                name: bad_name.into(),
                alias: Some("valid_alias".into()),
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            }]);
            assert!(
                matches!(
                    py.validate_resolved_imports(&aliased_bad_name),
                    Err(SigilStitchError::Import {
                        source: crate::error::ImportError::InvalidResolvedImports { .. }
                    })
                ),
                "expected invalid imported name {bad_name:?} to be rejected even with valid alias"
            );
        }

        // Incoherent direct side-effect and wildcard entries are rejected.
        for bad_entry in [
            ImportEntry {
                module: "os".into(),
                name: String::new(),
                alias: Some("o".into()),
                is_type_only: false,
                is_side_effect: true,
                is_wildcard: false,
            },
            ImportEntry {
                module: "math".into(),
                name: String::new(),
                alias: Some("m".into()),
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: true,
            },
        ] {
            assert!(matches!(
                py.validate_resolved_imports(&ImportGroup::from(vec![bad_entry])),
                Err(SigilStitchError::Import {
                    source: crate::error::ImportError::InvalidResolvedImports { .. }
                })
            ));
        }
    }
}
