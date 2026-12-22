//! Kotlin language implementation.

use crate::code_block::{Arg, CodeBlock};
use crate::error::{FunctionLoweringError, ImportError, SigilStitchError};
use crate::import::ImportGroup;
use crate::lang::capability::{
    ClosedSumCapabilityProfile, ClosedSumCaseForm, FunctionBodyPolicy, FunctionCapability,
    FunctionCapabilityProfile, FunctionContext, FunctionForm, LanguageCapabilities, TypeCapability,
    TypeDeclarationCapability, TypeKindCapabilityProfile, VariantCapability,
    VariantCapabilityProfile,
};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};
#[expect(
    deprecated,
    reason = "re-export or import released compatibility inputs"
)]
use crate::spec::where_spec::{TypeParamSpec, render_type_params_for};
use crate::type_name::TypeName;

/// Kotlin language implementation.
///
/// Kotlin-specific behaviors:
/// - Name-before-type declarations (`count: Int`, not `Int count`)
/// - `fun` function keyword, `suspend` for coroutines
/// - `import pkg.Class` with kotlin/java/third-party grouping (no semicolons)
/// - No semicolons
/// - `class`, `data class`, `enum class`, `interface` keywords
/// - Single `:` for both extends and implements
/// - Generic bounds via `:` and `,` (`<T : Comparable<T>>`)
/// - `/** ... */` KDoc comments
/// - `val`/`var` for readonly/mutable properties
/// - Backtick escaping for reserved words
/// - Annotations (`@JvmStatic`, `@Override`) via `annotation()`
///
/// # Import conventions
///
/// Use [`crate::type_name::TypeName::importable`] with the package as module and class name as name:
/// ```text
/// TypeName::importable("kotlin.collections", "List")       // import kotlin.collections.List
/// TypeName::importable("java.util", "UUID")                // import java.util.UUID
/// TypeName::importable("com.example.model", "User")        // import com.example.model.User
/// ```
///
/// # Inheritance
///
/// Kotlin uses one `:`-delimited supertype list, but the semantic inputs remain
/// distinct: use `extends()` for the optional superclass and `implements()`
/// for interfaces:
/// ```text
/// let tb = TypeSpec::builder("Foo", TypeKind::Class)
///     .extends(TypeName::primitive("Base"))
///     .implements(TypeName::primitive("Serializable"));
/// // Emits: class Foo : Base, Serializable {
/// ```
///
/// # `sealed class` / `object`
///
/// Use annotations for modifier-like keywords:
/// ```text
/// tb.annotation(CodeBlock::of("sealed", ()).unwrap());
/// // Combined with TypeKind::Class → "sealed\nclass Foo {"
/// ```
///
/// # Primary constructors
///
/// Use `add_primary_constructor_param()` on `TypeSpecBuilder`:
/// ```text
/// let mut tb = TypeSpec::builder("Person", TypeKind::Class);
/// tb.add_primary_constructor_param(
///     ParameterSpec::builder("name", TypeName::primitive("String")).is_property().build()?
/// );
/// tb.add_primary_constructor_param(
///     ParameterSpec::builder("age", TypeName::primitive("Int")).is_property().build()?
/// );
/// // Emits: class Person(val name: String, val age: Int) {
/// ```
///
/// # Secondary constructor delegation
///
/// Use `delegation()` on `FunSpecBuilder` for `super(...)` / `this(...)` calls.
/// Kotlin places delegation in the signature (after params, before body):
/// ```text
/// let mut ctor = FunSpec::builder("constructor");
/// ctor.is_constructor();
/// ctor.add_param(ParameterSpec::new("name", TypeName::primitive("String")));
/// ctor.delegation(CodeBlock::of("this(name, 0)", ()).unwrap());
/// ctor.body(CodeBlock::of("// secondary", ()).unwrap());
/// // Emits: constructor(name: String) : this(name, 0) { ... }
/// ```
#[derive(Debug, Clone)]
pub struct Kotlin {
    /// Indent with this string (default: "    " — 4 spaces).
    pub indent: String,
    /// File extension (default: "kt"). Set to "kts" for Kotlin script files.
    pub extension: String,
}

impl Default for Kotlin {
    fn default() -> Self {
        Self {
            indent: "    ".to_string(),
            extension: "kt".to_string(),
        }
    }
}

impl Kotlin {
    pub(super) fn inherited_enum_property(name: &str) -> bool {
        matches!(name, "name" | "ordinal")
    }

    /// Create a new Kotlin language instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the indent string (e.g., `"    "` for 4-space default, `"\t"` for tabs).
    pub fn with_indent(mut self, s: &str) -> Self {
        self.indent = s.to_string();
        self
    }

    /// Set the file extension (e.g., `"kt"` or `"kts"` for scripts).
    pub fn with_extension(mut self, s: &str) -> Self {
        self.extension = s.to_string();
        self
    }
}

#[rustfmt::skip]
const KOTLIN_RESERVED: &[&str] = &[
    // Hard keywords
    "as", "break", "class", "continue", "do", "else", "false", "for",
    "fun", "if", "in", "interface", "is", "null", "object", "package",
    "return", "super", "this", "throw", "true", "try", "typealias",
    "typeof", "val", "var", "when", "while",
    // Soft keywords (contextually reserved)
    "by", "catch", "constructor", "delegate", "dynamic", "field",
    "file", "finally", "get", "import", "init", "param", "property",
    "receiver", "set", "setparam", "where",
    // Modifier keywords
    "abstract", "actual", "annotation", "companion", "const",
    "crossinline", "data", "enum", "expect", "external", "final",
    "infix", "inline", "inner", "internal", "lateinit", "noinline",
    "open", "operator", "out", "override", "private", "protected",
    "public", "reified", "sealed", "suspend", "tailrec", "vararg",
];

/// Classify an import module into a group for ordering.
/// 0 = kotlin.*, 1 = kotlinx.*, 2 = java.*, 3 = javax.*, 4 = everything else.
fn import_group_order(module: &str) -> u8 {
    if module.starts_with("kotlin.") || module == "kotlin" {
        0
    } else if module.starts_with("kotlinx.") || module == "kotlinx" {
        1
    } else if module.starts_with("java.") {
        2
    } else if module.starts_with("javax.") {
        3
    } else {
        4
    }
}

#[deny(deprecated)]
impl RendererLang for Kotlin {
    fn lower_type_name(
        &self,
        type_name: &crate::type_name::TypeName,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::type_name_lowering::kotlin(type_name)
    }
    fn file_extension(&self) -> &str {
        &self.extension
    }

    fn reserved_words(&self) -> &[&str] {
        KOTLIN_RESERVED
    }

    fn escape_reserved(&self, name: &str) -> String {
        // A single `_` can discard a value, but longer runs require backticks.
        let repeated_underscores = name.len() > 1 && name.bytes().all(|b| b == b'_');
        // The accepted XID alphabet also includes combining marks and
        // joiners, which Kotlin only accepts inside a delimited identifier.
        let needs_quotes = !name.is_ascii()
            && crate::lang::field_lowering::kotlin::is_valid_identifier(name)
            && name.chars().any(|c| {
                use unicode_general_category::{GeneralCategory::*, get_general_category};
                c != '_'
                    && !matches!(
                        get_general_category(c),
                        UppercaseLetter
                            | LowercaseLetter
                            | TitlecaseLetter
                            | ModifierLetter
                            | OtherLetter
                            | DecimalNumber
                    )
            });
        if needs_quotes || repeated_underscores || self.reserved_words().contains(&name) {
            format!("`{name}`")
        } else {
            name.to_string()
        }
    }

    fn render_string_literal(&self, s: &str) -> String {
        format!(
            "\"{}\"",
            s.replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n")
                .replace('\t', "\\t")
                .replace('\r', "\\r")
                .replace('\0', "\\u0000")
                .replace('$', "\\$")
        )
    }

    fn render_verbatim_string(&self, s: &str) -> String {
        let escaped = s.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    }

    fn line_comment_prefix(&self) -> &str {
        "//"
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn type_presentation(&self) -> crate::lang::config::TypePresentationConfig<'_> {
        crate::lang::config::TypePresentationConfig {
            array: crate::type_name::TypePresentation::GenericWrap { name: "List" },
            readonly_array: Some(crate::type_name::TypePresentation::GenericWrap { name: "List" }),
            optional: crate::type_name::TypePresentation::Postfix { suffix: "?" },
            function: crate::type_name::FunctionPresentation {
                keyword: "",
                params_open: "(",
                params_sep: ", ",
                params_close: ")",
                arrow: " -> ",
                return_first: false,
                curried: false,
                wrapper_open: "",
                wrapper_close: "",
            },
            associated_type: crate::type_name::AssociatedTypeStyle::DotAccess,
            wildcard: crate::type_name::WildcardPresentation {
                unbounded: "*",
                upper_keyword: "out ",
                lower_keyword: "in ",
            },
            ..Default::default()
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn generic_syntax(&self) -> crate::lang::config::GenericSyntaxConfig<'_> {
        crate::lang::config::GenericSyntaxConfig {
            constraint_keyword: " : ",
            constraint_separator: ", ",
            context_bound_keyword: " : ",
            ..Default::default()
        }
    }

    fn module_separator(&self) -> Option<&str> {
        Some(".")
    }

    fn indent_unit(&self) -> &str {
        &self.indent
    }

    fn render_statement_end(&self) -> Result<&str, crate::error::SigilStitchError> {
        Ok("")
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
            uses_semicolons: false,
            field_terminator: "",
            ..Default::default()
        }
    }
}

const KOTLIN_CLASS_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] = &[
    TypeDeclarationCapability::ParametricPolymorphism,
    TypeDeclarationCapability::BoundedPolymorphism,
    TypeDeclarationCapability::Attributes,
];
const KOTLIN_CLASS_CAPABILITIES: &[TypeCapability] = &[
    TypeCapability::RecordFields,
    TypeCapability::AccessorMethods,
    TypeCapability::Methods,
    TypeCapability::NominalSubtyping,
    TypeCapability::InterfaceImplementation,
    TypeCapability::PrimaryConstructorParameters,
    TypeCapability::PrimaryConstructorStorageAttributes,
    TypeCapability::PrimaryConstructorStorageVisibility,
];
const KOTLIN_CONTRACT_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] = &[
    TypeDeclarationCapability::ParametricPolymorphism,
    TypeDeclarationCapability::BoundedPolymorphism,
    TypeDeclarationCapability::Attributes,
];
const KOTLIN_CONTRACT_CAPABILITIES: &[TypeCapability] = &[
    TypeCapability::AccessorMethods,
    TypeCapability::Methods,
    TypeCapability::NominalSubtyping,
];
const KOTLIN_TYPES: &[TypeKindCapabilityProfile] = &[
    TypeKindCapabilityProfile::new(
        TypeKind::Class,
        KOTLIN_CLASS_DECLARATION_CAPABILITIES,
        KOTLIN_CLASS_CAPABILITIES,
    ),
    // Struct is represented as a Kotlin data class.
    TypeKindCapabilityProfile::new(
        TypeKind::Struct,
        KOTLIN_CLASS_DECLARATION_CAPABILITIES,
        KOTLIN_CLASS_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Interface,
        KOTLIN_CONTRACT_DECLARATION_CAPABILITIES,
        KOTLIN_CONTRACT_CAPABILITIES,
    ),
    // Trait is represented as a Kotlin interface.
    TypeKindCapabilityProfile::new(
        TypeKind::Trait,
        KOTLIN_CONTRACT_DECLARATION_CAPABILITIES,
        KOTLIN_CONTRACT_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Enum,
        &[TypeDeclarationCapability::Attributes],
        &[
            TypeCapability::RecordFields,
            TypeCapability::AccessorMethods,
            TypeCapability::Methods,
            TypeCapability::InterfaceImplementation,
            TypeCapability::PrimaryConstructorParameters,
            TypeCapability::PrimaryConstructorStorageAttributes,
            TypeCapability::PrimaryConstructorStorageVisibility,
            TypeCapability::Variants,
        ],
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::TypeAlias,
        &[TypeDeclarationCapability::ParametricPolymorphism],
        &[],
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Newtype,
        &[
            TypeDeclarationCapability::ParametricPolymorphism,
            TypeDeclarationCapability::BoundedPolymorphism,
            TypeDeclarationCapability::Attributes,
        ],
        &[],
    ),
];

const KOTLIN_VARIANTS: &[VariantCapabilityProfile] = &[VariantCapabilityProfile::new(
    TypeKind::Enum,
    &[
        VariantCapability::ConstructorArguments,
        VariantCapability::Attributes,
    ],
)];
const KOTLIN_CLOSED_SUM_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] =
    &[TypeDeclarationCapability::Attributes];
const KOTLIN_CLOSED_SUM_FORMS: &[ClosedSumCaseForm] = &[
    ClosedSumCaseForm::Unit,
    ClosedSumCaseForm::PositionalPayload,
    ClosedSumCaseForm::RecordPayload,
];
const KOTLIN_CLOSED_SUM: ClosedSumCapabilityProfile<'static> = ClosedSumCapabilityProfile::new(
    KOTLIN_CLOSED_SUM_DECLARATION_CAPABILITIES,
    KOTLIN_CLOSED_SUM_FORMS,
    true,
)
.with_record_fields(
    crate::lang::capability::FieldCapabilityProfile::new(
        crate::lang::capability::FieldContext::ClosedSumRecordPayload,
        crate::lang::field_lowering::kotlin::PAYLOAD_CAPABILITIES,
    )
    .with_required_capabilities(crate::lang::field_lowering::kotlin::PAYLOAD_REQUIRED),
);

const KOTLIN_TOP_LEVEL_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    // AsyncEffect = suspend
    FunctionCapability::AsyncEffect,
    // Attributes = annotations
    FunctionCapability::Attributes,
    // BoundedPolymorphism = type parameter constraints
    FunctionCapability::BoundedPolymorphism,
    // default parameter values
    FunctionCapability::DefaultParameters,
    // ExplicitReturns = function result type
    FunctionCapability::ExplicitReturns,
    FunctionCapability::TypedParameters,
    // ParametricPolymorphism = generic type parameters
    FunctionCapability::ParametricPolymorphism,
];
const KOTLIN_MEMBER_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    // AbstractMethod = abstract
    FunctionCapability::AbstractMethod,
    // AsyncEffect = suspend
    FunctionCapability::AsyncEffect,
    // Attributes = annotations
    FunctionCapability::Attributes,
    // BoundedPolymorphism = type parameter constraints
    FunctionCapability::BoundedPolymorphism,
    // default parameter values
    FunctionCapability::DefaultParameters,
    // ExplicitReturns = method result type
    FunctionCapability::ExplicitReturns,
    FunctionCapability::TypedParameters,
    // Override = override
    FunctionCapability::Override,
    // ParametricPolymorphism = generic type parameters
    FunctionCapability::ParametricPolymorphism,
];
const KOTLIN_INTERFACE_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    FunctionCapability::AbstractMethod,
    FunctionCapability::AsyncEffect,
    FunctionCapability::Attributes,
    FunctionCapability::BoundedPolymorphism,
    FunctionCapability::DefaultParameters,
    FunctionCapability::ExplicitReturns,
    FunctionCapability::TypedParameters,
    FunctionCapability::Override,
    FunctionCapability::ParametricPolymorphism,
];
const KOTLIN_CONSTRUCTOR_CAPABILITIES: &[FunctionCapability] = &[
    FunctionCapability::Attributes,
    FunctionCapability::ConstructorDelegation,
    FunctionCapability::DefaultParameters,
    FunctionCapability::TypedParameters,
];
const KOTLIN_FUNCTIONS: &[FunctionCapabilityProfile] = &[
    FunctionCapabilityProfile::new(
        FunctionContext::TopLevel,
        FunctionForm::Function,
        KOTLIN_TOP_LEVEL_FUNCTION_CAPABILITIES,
    )
    .with_required_capabilities(&[FunctionCapability::TypedParameters])
    .with_body_policy(FunctionBodyPolicy::Required),
    FunctionCapabilityProfile::new(
        FunctionContext::Member,
        FunctionForm::Function,
        KOTLIN_MEMBER_FUNCTION_CAPABILITIES,
    )
    .with_required_capabilities(&[FunctionCapability::TypedParameters])
    .with_body_policy(FunctionBodyPolicy::Required),
    FunctionCapabilityProfile::new(
        FunctionContext::Member,
        FunctionForm::Constructor,
        KOTLIN_CONSTRUCTOR_CAPABILITIES,
    )
    .with_required_capabilities(&[FunctionCapability::TypedParameters])
    .with_body_policy(FunctionBodyPolicy::Required),
    FunctionCapabilityProfile::new(
        FunctionContext::InterfaceMember,
        FunctionForm::Function,
        KOTLIN_INTERFACE_FUNCTION_CAPABILITIES,
    )
    .with_required_capabilities(&[FunctionCapability::TypedParameters]),
];

impl CodeLang for Kotlin {
    fn validate_function(
        &self,
        function: crate::lang::FunctionIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::kotlin_function_lowering::validate_returns(self, function)?;
        crate::lang::kotlin_function_lowering::validate_generic_parameters(self, function)
    }
    fn validate_resolved_imports(
        &self,
        imports: &crate::import::ImportGroup,
    ) -> Result<(), crate::error::SigilStitchError> {
        crate::lang::import_validation::reject_aliases(self, imports)?;
        if imports.entries().iter().any(|entry| entry.is_side_effect) {
            return Err(ImportError::InvalidResolvedImports {
                language: self.file_extension().to_string(),
                reason: "Kotlin has no side-effect import form".to_string(),
            }
            .into());
        }
        Ok(())
    }
    fn capabilities(&self) -> LanguageCapabilities<'_> {
        LanguageCapabilities::strict()
            .with_types(KOTLIN_TYPES)
            .with_functions(KOTLIN_FUNCTIONS)
            .with_variants(KOTLIN_VARIANTS)
            .with_closed_sum(KOTLIN_CLOSED_SUM)
            .with_fields(crate::lang::field_lowering::kotlin::PROFILES)
            .with_properties(crate::lang::property_lowering::kotlin::PROFILES)
    }

    fn validate_type(&self, type_: crate::lang::TypeIntent<'_>) -> Result<(), SigilStitchError> {
        crate::lang::type_lowering::kotlin::validate(self, type_)
    }

    fn validate_closed_sum(
        &self,
        closed_sum: crate::lang::ClosedSumIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::closed_sum_lowering::kotlin::validate(self, closed_sum)
    }

    fn lower_type(
        &self,
        type_: crate::lang::ValidatedType<'_>,
    ) -> Result<Vec<CodeBlock>, SigilStitchError> {
        crate::lang::type_lowering::kotlin::lower(self, type_)
    }

    fn lower_closed_sum(
        &self,
        closed_sum: crate::lang::ValidatedClosedSum<'_>,
    ) -> Result<Vec<CodeBlock>, SigilStitchError> {
        crate::lang::closed_sum_lowering::kotlin::lower(self, closed_sum)
    }

    fn validate_fields(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::field_lowering::kotlin::validate(self, fields)
    }

    fn collect_field_validation_errors(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        crate::lang::field_lowering::kotlin::collect_validation_errors(self, fields, errors);
    }

    fn lower_fields(
        &self,
        fields: crate::lang::ValidatedFields<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::field_lowering::kotlin::lower(self, fields)
    }

    fn validate_property(
        &self,
        property: crate::lang::PropertyIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::property_lowering::kotlin::validate(self, property)
    }

    fn collect_property_validation_errors(
        &self,
        property: crate::lang::PropertyIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        crate::lang::property_lowering::kotlin::collect_validation_errors(self, property, errors);
    }

    fn lower_property(
        &self,
        property: crate::lang::ValidatedProperty<'_>,
    ) -> Result<Vec<CodeBlock>, SigilStitchError> {
        crate::lang::property_lowering::kotlin::lower(self, property)
    }

    fn validate_type_members(
        &self,
        members: crate::lang::TypeMembersIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::type_members_validation::kotlin::validate(self, members)
    }

    fn collect_type_members_validation_errors(
        &self,
        members: crate::lang::TypeMembersIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        crate::lang::type_members_validation::kotlin::collect_validation_errors(
            self, members, errors,
        );
    }

    fn validate_variants(
        &self,
        variants: crate::lang::VariantIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::variant_lowering::kotlin::validate(self, variants)
    }

    fn collect_variant_validation_errors(
        &self,
        variants: crate::lang::VariantIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        crate::lang::variant_lowering::kotlin::collect_validation_errors(self, variants, errors);
    }

    fn lower_variants(
        &self,
        variants: crate::lang::ValidatedVariants<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::variant_lowering::kotlin::lower(self, variants)
    }

    fn validate_function_type_constraints(
        &self,
        function_name: &str,
        type_params: &[crate::spec::where_spec::GenericParamView<'_>],
        constraints: &[crate::spec::where_spec::WhereConstraint],
    ) -> Result<(), SigilStitchError> {
        if let Some(parameter) = type_params.iter().find(|parameter| {
            parameter.is_lifetime()
                || !crate::lang::type_lowering::is_identifier(parameter.name())
                || self.reserved_words().contains(&parameter.name())
        }) {
            return Err(FunctionLoweringError::InvalidFunctionTypeParameter {
                language: self.file_extension().to_string(),
                function_name: function_name.to_string(),
                parameter_name: parameter.name().to_string(),
                reason: "Kotlin type parameters require an ordinary non-keyword identifier"
                    .to_string(),
            }
            .into());
        }
        if let Some(parameter) = type_params
            .iter()
            .find(|parameter| !parameter.context_bounds().is_empty())
        {
            return Err(FunctionLoweringError::InvalidFunctionTypeParameter {
                language: self.file_extension().to_string(),
                function_name: function_name.to_string(),
                parameter_name: parameter.name().to_string(),
                reason: "Kotlin function type parameters do not support Scala-style context bounds"
                    .to_string(),
            }
            .into());
        }
        crate::lang::function_lowering::validate_constraints_target_declared_type_params(
            self.file_extension(),
            function_name,
            type_params,
            constraints,
        )
    }

    fn constructor_name_matches(&self, name: &str, _declaring_type: Option<&str>) -> bool {
        name == "constructor"
    }

    fn constructor_name_is_valid(&self, name: &str, _declaring_type: Option<&str>) -> bool {
        name == "constructor"
    }

    fn abstract_type_modifier_is_valid(&self, kind: TypeKind) -> bool {
        kind == TypeKind::Class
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

    fn lower_function(
        &self,
        function: crate::spec::fun_spec::ValidatedFunction<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::kotlin_function_lowering::lower(self, function)
    }

    fn render_imports(&self, imports: &ImportGroup) -> String {
        if imports.entries().is_empty() {
            return String::new();
        }

        // Collect unique fully-qualified imports, grouped by category.
        let mut kotlin_imports: Vec<String> = Vec::new();
        let mut kotlinx_imports: Vec<String> = Vec::new();
        let mut java_imports: Vec<String> = Vec::new();
        let mut javax_imports: Vec<String> = Vec::new();
        let mut other_imports: Vec<String> = Vec::new();

        let mut seen = std::collections::BTreeSet::new();
        for entry in imports.entries() {
            let line = if entry.is_wildcard {
                let fqn = format!("{}.*", entry.module);
                if !seen.insert(fqn.clone()) {
                    continue;
                }
                format!("import {fqn}")
            } else if entry.is_side_effect {
                // Kotlin has no side-effect imports; skip.
                continue;
            } else {
                let fqn = format!("{}.{}", entry.module, entry.name);
                if !seen.insert(fqn.clone()) {
                    continue;
                }
                format!("import {fqn}")
            };

            match import_group_order(&entry.module) {
                0 => kotlin_imports.push(line),
                1 => kotlinx_imports.push(line),
                2 => java_imports.push(line),
                3 => javax_imports.push(line),
                _ => other_imports.push(line),
            }
        }

        kotlin_imports.sort();
        kotlinx_imports.sort();
        java_imports.sort();
        javax_imports.sort();
        other_imports.sort();

        let groups: Vec<&Vec<String>> = [
            &kotlin_imports,
            &kotlinx_imports,
            &java_imports,
            &javax_imports,
            &other_imports,
        ]
        .into_iter()
        .filter(|g| !g.is_empty())
        .collect();

        let mut lines = Vec::new();
        for (i, group) in groups.iter().enumerate() {
            if i > 0 {
                lines.push(String::new());
            }
            lines.extend(group.iter().cloned());
        }

        lines.join("\n")
    }

    fn render_doc_comment(&self, lines: &[&str]) -> String {
        // KDoc uses /** ... */ style (same as Javadoc).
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
            DeclarationContext::TopLevel => match vis {
                Visibility::Public => "", // public is default in Kotlin
                Visibility::Private => "private ",
                Visibility::Protected => "protected ",
                _ => "internal ",
            },
            DeclarationContext::Member => match vis {
                Visibility::Public => "", // public is default
                Visibility::Private => "private ",
                Visibility::Protected => "protected ",
                _ => "internal ",
            },
            // Interface members are implicitly public in Kotlin — no visibility modifier.
            DeclarationContext::InterfaceMember => "",
        }
    }

    fn function_keyword(&self, _ctx: DeclarationContext) -> &str {
        "fun"
    }

    fn type_keyword(&self, kind: TypeKind) -> &str {
        match kind {
            TypeKind::Class => "class",
            TypeKind::Struct => "data class",
            TypeKind::Interface | TypeKind::Trait => "interface",
            TypeKind::Enum => "enum class",
            TypeKind::TypeAlias => "typealias",
            TypeKind::Newtype => "value class",
        }
    }

    fn methods_inside_type_body(&self, _kind: TypeKind) -> bool {
        true
    }

    fn render_newtype_line(&self, visibility: &str, name: &str, inner: &str) -> String {
        format!("{visibility}value class {name}(val value: {inner})")
    }

    #[expect(
        deprecated,
        reason = "retain released compatibility metadata and hooks"
    )]
    fn emit_newtype_decl(
        &self,
        visibility: &str,
        name: &str,
        type_params: &[TypeParamSpec],
        inner: &TypeName,
    ) -> Result<CodeBlock, SigilStitchError> {
        let mut args = Vec::new();
        let type_params = render_type_params_for(type_params, self, &mut args);
        args.push(Arg::TypeName(inner.clone()));
        CodeBlock::of(
            &format!("{visibility}value class {name}{type_params}(val value: %T)"),
            args,
        )
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn optional_field_style(&self) -> crate::lang::config::OptionalFieldStyle {
        crate::lang::config::OptionalFieldStyle::TypeSuffix("?")
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn function_syntax(&self) -> crate::lang::config::FunctionSyntaxConfig<'_> {
        crate::lang::config::FunctionSyntaxConfig {
            return_type_separator: ": ",
            async_keyword: "suspend ",
            constructor_delegation_style:
                crate::spec::modifiers::ConstructorDelegationStyle::Signature,
            ..Default::default()
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn type_decl_syntax(&self) -> crate::lang::config::TypeDeclSyntaxConfig<'_> {
        crate::lang::config::TypeDeclSyntaxConfig {
            super_type_keyword: " : ",
            supports_primary_constructor: true,
            ..Default::default()
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn enum_and_annotation(&self) -> crate::lang::config::EnumAndAnnotationConfig<'_> {
        crate::lang::config::EnumAndAnnotationConfig {
            readonly_keyword: "val ",
            mutable_field_keyword: "var ",
            variant_value_format: crate::lang::config::VariantValueFormat::ConstructorArg,
            variants_before_fields: true,
            variant_section_terminator: ";",
            ..Default::default()
        }
    }
}

#[cfg(test)]
#[expect(deprecated, reason = "0.6.8 compatibility assertions")]
mod tests {
    use super::*;
    use crate::import::ImportEntry;

    #[test]
    fn test_file_extension() {
        let kt = Kotlin::new();
        assert_eq!(kt.file_extension(), "kt");
    }

    #[test]
    fn test_escape_reserved_backticks() {
        let kt = Kotlin::new();
        assert_eq!(kt.escape_reserved("class"), "`class`");
        assert_eq!(kt.escape_reserved("when"), "`when`");
        assert_eq!(kt.escape_reserved("val"), "`val`");
        assert_eq!(kt.escape_reserved("name"), "name");
        assert_eq!(kt.escape_reserved("override"), "`override`");
        assert_eq!(kt.escape_reserved("________"), "`________`");
        assert_eq!(kt.escape_reserved("_"), "_");
        assert_eq!(kt.escape_reserved("__x"), "__x");
        assert_eq!(kt.escape_reserved("_1"), "_1");
    }

    #[test]
    fn test_render_imports_single() {
        let kt = Kotlin::new();
        let imports = ImportGroup::from(vec![ImportEntry {
            module: "kotlin.collections".into(),
            name: "List".into(),
            alias: None,
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        assert_eq!(
            kt.render_imports(&imports),
            "import kotlin.collections.List"
        );
    }

    #[test]
    fn test_render_imports_grouped() {
        let kt = Kotlin::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "com.example.model".into(),
                name: "User".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "kotlin.collections".into(),
                name: "List".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "java.util".into(),
                name: "UUID".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        let output = kt.render_imports(&imports);
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines[0], "import kotlin.collections.List");
        assert_eq!(lines[1], "");
        assert_eq!(lines[2], "import java.util.UUID");
        assert_eq!(lines[3], "");
        assert_eq!(lines[4], "import com.example.model.User");
    }

    #[test]
    fn test_render_imports_sorted_within_group() {
        let kt = Kotlin::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "kotlin.collections".into(),
                name: "Set".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "kotlin.collections".into(),
                name: "List".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "kotlin.collections".into(),
                name: "Map".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        let output = kt.render_imports(&imports);
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines[0], "import kotlin.collections.List");
        assert_eq!(lines[1], "import kotlin.collections.Map");
        assert_eq!(lines[2], "import kotlin.collections.Set");
    }

    #[test]
    fn test_render_imports_dedup() {
        let kt = Kotlin::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "kotlin.collections".into(),
                name: "List".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "kotlin.collections".into(),
                name: "List".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        assert_eq!(
            kt.render_imports(&imports),
            "import kotlin.collections.List"
        );
    }

    #[test]
    fn test_doc_comment_single() {
        let kt = Kotlin::new();
        assert_eq!(
            kt.render_doc_comment(&["A brief description."]),
            "/**\n * A brief description.\n */"
        );
    }

    #[test]
    fn test_doc_comment_multi() {
        let kt = Kotlin::new();
        let doc = kt.render_doc_comment(&["Container class.", "", "@param T the element type"]);
        assert_eq!(
            doc,
            "/**\n * Container class.\n *\n * @param T the element type\n */"
        );
    }

    #[test]
    fn test_string_literal() {
        let kt = Kotlin::new();
        assert_eq!(kt.render_string_literal("hello"), "\"hello\"");
        assert_eq!(kt.render_string_literal("it\"s"), "\"it\\\"s\"");
        assert_eq!(kt.render_string_literal("new\nline"), "\"new\\nline\"");
        // Kotlin needs $ escaping for string templates.
        assert_eq!(kt.render_string_literal("$name"), "\"\\$name\"");
        assert_eq!(kt.render_string_literal("a\0b\r\t"), "\"a\\u0000b\\r\\t\"");
    }

    #[test]
    fn test_type_keyword() {
        let kt = Kotlin::new();
        assert_eq!(kt.type_keyword(TypeKind::Class), "class");
        assert_eq!(kt.type_keyword(TypeKind::Struct), "data class");
        assert_eq!(kt.type_keyword(TypeKind::Interface), "interface");
        assert_eq!(kt.type_keyword(TypeKind::Trait), "interface");
        assert_eq!(kt.type_keyword(TypeKind::Enum), "enum class");
    }

    #[test]
    fn test_visibility_top_level() {
        let kt = Kotlin::new();
        // Public is default in Kotlin — no keyword.
        assert_eq!(
            kt.render_visibility(Visibility::Public, DeclarationContext::TopLevel),
            ""
        );
        assert_eq!(
            kt.render_visibility(Visibility::Private, DeclarationContext::TopLevel),
            "private "
        );
    }

    #[test]
    fn test_visibility_member() {
        let kt = Kotlin::new();
        assert_eq!(
            kt.render_visibility(Visibility::Public, DeclarationContext::Member),
            ""
        );
        assert_eq!(
            kt.render_visibility(Visibility::Private, DeclarationContext::Member),
            "private "
        );
        assert_eq!(
            kt.render_visibility(Visibility::Protected, DeclarationContext::Member),
            "protected "
        );
    }

    #[test]
    fn test_no_semicolons() {
        let kt = Kotlin::new();
        assert!(!kt.block_syntax().uses_semicolons);
    }

    #[test]
    fn test_async_keyword() {
        let kt = Kotlin::new();
        assert_eq!(kt.function_syntax().async_keyword, "suspend ");
    }

    #[test]
    fn test_field_keywords() {
        let kt = Kotlin::new();
        assert_eq!(kt.enum_and_annotation().readonly_keyword, "val ");
        assert_eq!(kt.enum_and_annotation().mutable_field_keyword, "var ");
    }

    #[test]
    fn test_enum_config() {
        let kt = Kotlin::new();
        let ea = kt.enum_and_annotation();
        assert_eq!(
            ea.variant_value_format,
            crate::lang::config::VariantValueFormat::ConstructorArg
        );
        assert!(ea.variants_before_fields);
        assert_eq!(ea.variant_section_terminator, ";");
    }

    #[test]
    fn test_import_group_order() {
        assert_eq!(import_group_order("kotlin.collections"), 0);
        assert_eq!(import_group_order("kotlinx.coroutines"), 1);
        assert_eq!(import_group_order("java.util"), 2);
        assert_eq!(import_group_order("javax.inject"), 3);
        assert_eq!(import_group_order("com.example.model"), 4);
        assert_eq!(import_group_order("io.ktor.server"), 4);
    }

    #[test]
    fn test_kotlin_builder_fluent() {
        let kt = Kotlin::new().with_indent("  ").with_extension("kts");
        assert_eq!(kt.file_extension(), "kts");
        assert_eq!(kt.block_syntax().indent_unit, "  ");
    }

    #[test]
    fn test_module_separator() {
        let kt = Kotlin::new();
        assert_eq!(kt.module_separator(), Some("."));
    }
}
