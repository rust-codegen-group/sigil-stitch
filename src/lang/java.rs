//! Java language implementation.

use crate::code_block::CodeBlock;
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
use crate::spec::where_spec::WhereConstraint;
use crate::type_name::TypeName;

/// Java language implementation.
///
/// Java-specific behaviors:
/// - Type-before-name declarations (`int count`, not `count: int`)
/// - Return type as prefix (`int add(int a, int b)`)
/// - `import pkg.Class;` with java/javax/third-party grouping
/// - Semicolons after statements
/// - No function keyword (no `fn`/`func`/`def`)
/// - `class`, `interface`, and `enum` keywords
/// - `extends` for class inheritance, `implements` for interfaces
/// - Generic bounds via `extends` and `&` (`<T extends Comparable & Serializable>`)
/// - `/** ... */` Javadoc comments
/// - `final` instead of `const` for readonly fields
/// - Annotations (`@Override`, `@Nullable`) via `annotation()`
///
/// # Import conventions
///
/// Use [`crate::type_name::TypeName::importable`] with the package as module and class name as name:
/// ```text
/// TypeName::importable("java.util", "List")            // import java.util.List;
/// TypeName::importable("java.util", "Map")             // import java.util.Map;
/// TypeName::importable("com.example.model", "User")    // import com.example.model.User;
/// ```
///
/// # Annotations
///
/// Use `annotation()` on builders for Java annotations:
/// ```text
/// fb.annotation(CodeBlock::of("@Override", ()).unwrap());
/// fb.annotation(CodeBlock::of("@Nullable", ()).unwrap());
/// ```
///
/// # Constructors
///
/// Omit `.returns()` — with `return_type_is_prefix()`, no return type means
/// the signature starts with modifiers then name: `public ClassName(...)`.
#[derive(Debug, Clone)]
pub struct Java {
    /// Indent with this string (default: "    " — 4 spaces).
    pub indent: String,
    /// File extension (default: "java").
    pub extension: String,
}

impl Default for Java {
    fn default() -> Self {
        Self {
            indent: "    ".to_string(),
            extension: "java".to_string(),
        }
    }
}

impl Java {
    /// Create a new Java language instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the indent string (e.g., `"    "` for 4-space, `"\t"` for tabs).
    pub fn with_indent(mut self, s: &str) -> Self {
        self.indent = s.to_string();
        self
    }

    /// Set the file extension (default: `"java"`).
    pub fn with_extension(mut self, s: &str) -> Self {
        self.extension = s.to_string();
        self
    }
}

#[derive(PartialEq, Eq)]
enum JavaErasureIdentity {
    Imported { module: String, name: String },
    Named(String),
    Associated { base: Box<Self>, member: String },
}

#[expect(
    deprecated,
    reason = "retain released compatibility metadata and hooks"
)]
fn java_erasure_identity(type_name: &TypeName) -> Option<JavaErasureIdentity> {
    Some(match type_name {
        TypeName::Importable { module, name, .. } => JavaErasureIdentity::Imported {
            module: module.clone(),
            name: name.clone(),
        },
        TypeName::Primitive(name) | TypeName::Raw(name) => JavaErasureIdentity::Named(name.clone()),
        TypeName::Parameter(name) => JavaErasureIdentity::Named(name.clone()),
        TypeName::Array(_) => JavaErasureIdentity::Imported {
            module: "java.util".to_string(),
            name: "List".to_string(),
        },
        TypeName::Generic { base, .. } | TypeName::Application { base, .. } => {
            java_erasure_identity(base)?
        }
        TypeName::Map { .. } => JavaErasureIdentity::Imported {
            module: "java.util".to_string(),
            name: "Map".to_string(),
        },
        TypeName::Optional(_) => JavaErasureIdentity::Imported {
            module: "java.util".to_string(),
            name: "Optional".to_string(),
        },
        TypeName::AssociatedType {
            base,
            qualifier: None,
            member,
        } => JavaErasureIdentity::Associated {
            base: Box::new(java_erasure_identity(base)?),
            member: member.clone(),
        },
        TypeName::ReadonlyArray(_)
        | TypeName::Union(_)
        | TypeName::Intersection(_)
        | TypeName::Pointer(_)
        | TypeName::Slice(_)
        | TypeName::Tuple(_)
        | TypeName::Reference { .. }
        | TypeName::Function { .. }
        | TypeName::AssociatedType {
            qualifier: Some(_), ..
        }
        | TypeName::ImplTrait { .. }
        | TypeName::DynTrait { .. }
        | TypeName::Wildcard { .. }
        | TypeName::StringLiteral(_)
        | TypeName::IntegerLiteral(_) => return None,
        TypeName::Callable { .. } => return None,
    })
}

pub(crate) fn deduplicated_bounds<'a>(
    bounds: impl IntoIterator<Item = &'a TypeName>,
) -> Vec<&'a TypeName> {
    let mut deduplicated: Vec<&'a TypeName> = Vec::new();
    for bound in bounds {
        if !deduplicated.contains(&bound) {
            deduplicated.push(bound);
        }
    }
    deduplicated
}

pub(crate) fn conflicting_bound_erasures<'a>(
    type_params: &'a [crate::spec::where_spec::GenericParamView<'_>],
    constraints: &'a [WhereConstraint],
) -> Option<(&'a str, &'a TypeName, &'a TypeName)> {
    for parameter in type_params {
        let explicit_bounds = constraints
            .iter()
            .filter(|constraint| constraint.parameter_subject_name() == Some(parameter.name()))
            .flat_map(WhereConstraint::bounds);
        let bounds = deduplicated_bounds(parameter.bounds().iter().chain(explicit_bounds));
        let mut erasures = Vec::new();
        for bound in bounds {
            let Some(erasure) = java_erasure_identity(bound) else {
                continue;
            };
            if let Some((_, previous)) = erasures
                .iter()
                .find(|(previous_erasure, _)| previous_erasure == &erasure)
            {
                return Some((parameter.name(), *previous, bound));
            }
            erasures.push((erasure, bound));
        }
    }
    None
}

#[rustfmt::skip]
const JAVA_RESERVED: &[&str] = &[
    "abstract", "assert", "boolean", "break", "byte", "case", "catch",
    "char", "class", "const", "continue", "default", "do", "double",
    "else", "enum", "extends", "final", "finally", "float", "for",
    "goto", "if", "implements", "import", "instanceof", "int",
    "interface", "long", "native", "new", "package", "private",
    "protected", "public", "return", "short", "static", "strictfp",
    "super", "switch", "synchronized", "this", "throw", "throws",
    "transient", "try", "var", "void", "volatile", "while", "yield",
    // Boolean and null literals are not keywords, but cannot be identifiers (JLS §3.8).
    "false", "null", "true",
];

/// Classify an import module into a group for ordering.
/// 0 = java.*, 1 = javax.*, 2 = everything else.
fn import_group_order(module: &str) -> u8 {
    if module.starts_with("java.") {
        0
    } else if module.starts_with("javax.") {
        1
    } else {
        2
    }
}

#[deny(deprecated)]
impl RendererLang for Java {
    fn lower_type_name(
        &self,
        type_name: &crate::type_name::TypeName,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::type_name_lowering::java(type_name)
    }
    fn file_extension(&self) -> &str {
        &self.extension
    }

    fn reserved_words(&self) -> &[&str] {
        JAVA_RESERVED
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
            array: crate::type_name::TypePresentation::GenericWrap { name: "List" },
            readonly_array: Some(crate::type_name::TypePresentation::GenericWrap { name: "List" }),
            optional: crate::type_name::TypePresentation::GenericWrap { name: "Optional" },
            associated_type: crate::type_name::AssociatedTypeStyle::DotAccess,
            ..Default::default()
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn generic_syntax(&self) -> crate::lang::config::GenericSyntaxConfig<'_> {
        crate::lang::config::GenericSyntaxConfig {
            constraint_keyword: " extends ",
            constraint_separator: " & ",
            context_bound_keyword: " extends ",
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
            ..Default::default()
        }
    }
}

const JAVA_CLASS_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] = &[
    TypeDeclarationCapability::ParametricPolymorphism,
    TypeDeclarationCapability::BoundedPolymorphism,
    TypeDeclarationCapability::Attributes,
];
const JAVA_CLASS_CAPABILITIES: &[TypeCapability] = &[
    TypeCapability::RecordFields,
    TypeCapability::Methods,
    TypeCapability::NominalSubtyping,
    TypeCapability::InterfaceImplementation,
];
const JAVA_CONTRACT_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] = &[
    TypeDeclarationCapability::ParametricPolymorphism,
    TypeDeclarationCapability::BoundedPolymorphism,
    TypeDeclarationCapability::Attributes,
];
const JAVA_CONTRACT_CAPABILITIES: &[TypeCapability] =
    &[TypeCapability::Methods, TypeCapability::NominalSubtyping];
const JAVA_TYPES: &[TypeKindCapabilityProfile] = &[
    TypeKindCapabilityProfile::new(
        TypeKind::Class,
        JAVA_CLASS_DECLARATION_CAPABILITIES,
        JAVA_CLASS_CAPABILITIES,
    ),
    // Struct is represented as a Java class.
    TypeKindCapabilityProfile::new(
        TypeKind::Struct,
        JAVA_CLASS_DECLARATION_CAPABILITIES,
        JAVA_CLASS_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Interface,
        JAVA_CONTRACT_DECLARATION_CAPABILITIES,
        JAVA_CONTRACT_CAPABILITIES,
    ),
    // Trait is represented as a Java interface.
    TypeKindCapabilityProfile::new(
        TypeKind::Trait,
        JAVA_CONTRACT_DECLARATION_CAPABILITIES,
        JAVA_CONTRACT_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Enum,
        &[TypeDeclarationCapability::Attributes],
        &[
            TypeCapability::RecordFields,
            TypeCapability::Methods,
            TypeCapability::InterfaceImplementation,
            TypeCapability::Variants,
        ],
    ),
];

const JAVA_VARIANTS: &[VariantCapabilityProfile] = &[VariantCapabilityProfile::new(
    TypeKind::Enum,
    &[
        VariantCapability::ConstructorArguments,
        VariantCapability::Attributes,
    ],
)];
const JAVA_CLOSED_SUM_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] =
    &[TypeDeclarationCapability::Attributes];
const JAVA_CLOSED_SUM_FORMS: &[ClosedSumCaseForm] = &[
    ClosedSumCaseForm::Unit,
    ClosedSumCaseForm::PositionalPayload,
    ClosedSumCaseForm::RecordPayload,
];
const JAVA_CLOSED_SUM: ClosedSumCapabilityProfile<'static> = ClosedSumCapabilityProfile::new(
    JAVA_CLOSED_SUM_DECLARATION_CAPABILITIES,
    JAVA_CLOSED_SUM_FORMS,
    false,
)
.with_record_fields(
    crate::lang::capability::FieldCapabilityProfile::new(
        crate::lang::capability::FieldContext::ClosedSumRecordPayload,
        crate::lang::field_lowering::java::PAYLOAD_CAPABILITIES,
    )
    .with_required_capabilities(crate::lang::field_lowering::java::REQUIRED),
);

const JAVA_MEMBER_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    // AbstractMethod = abstract
    FunctionCapability::AbstractMethod,
    // Attributes = annotations
    FunctionCapability::Attributes,
    // BoundedPolymorphism = bounded type parameters
    FunctionCapability::BoundedPolymorphism,
    // ExplicitReturns = method result type
    FunctionCapability::ExplicitReturns,
    // DeclaredExceptions = checked exception clause
    FunctionCapability::DeclaredExceptions,
    // TypedParameters = parameter declarations
    FunctionCapability::TypedParameters,
    // Override = @Override
    FunctionCapability::Override,
    // ParametricPolymorphism = generic type parameters
    FunctionCapability::ParametricPolymorphism,
    // StaticMethod = static
    FunctionCapability::StaticMethod,
];
const JAVA_INTERFACE_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    FunctionCapability::AbstractMethod,
    FunctionCapability::Attributes,
    FunctionCapability::BoundedPolymorphism,
    FunctionCapability::ExplicitReturns,
    FunctionCapability::DeclaredExceptions,
    FunctionCapability::TypedParameters,
    FunctionCapability::Override,
    FunctionCapability::ParametricPolymorphism,
    FunctionCapability::StaticMethod,
];
const JAVA_CONSTRUCTOR_CAPABILITIES: &[FunctionCapability] = &[
    FunctionCapability::Attributes,
    FunctionCapability::BoundedPolymorphism,
    FunctionCapability::ConstructorDelegation,
    FunctionCapability::DeclaredExceptions,
    FunctionCapability::ParametricPolymorphism,
    FunctionCapability::TypedParameters,
];
const JAVA_REQUIRED_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    FunctionCapability::ExplicitReturns,
    FunctionCapability::TypedParameters,
];
const JAVA_MEMBER_INCOMPATIBILITIES: &[(FunctionCapability, FunctionCapability)] = &[
    (
        FunctionCapability::AbstractMethod,
        FunctionCapability::StaticMethod,
    ),
    (
        FunctionCapability::StaticMethod,
        FunctionCapability::Override,
    ),
];
const JAVA_FUNCTIONS: &[FunctionCapabilityProfile] = &[
    FunctionCapabilityProfile::new(
        FunctionContext::Member,
        FunctionForm::Function,
        JAVA_MEMBER_FUNCTION_CAPABILITIES,
    )
    .with_required_capabilities(JAVA_REQUIRED_FUNCTION_CAPABILITIES)
    .with_body_policy(FunctionBodyPolicy::Required)
    .with_incompatible_capabilities(JAVA_MEMBER_INCOMPATIBILITIES),
    FunctionCapabilityProfile::new(
        FunctionContext::Member,
        FunctionForm::Constructor,
        JAVA_CONSTRUCTOR_CAPABILITIES,
    )
    .with_required_capabilities(&[FunctionCapability::TypedParameters])
    .with_body_policy(FunctionBodyPolicy::Required),
    FunctionCapabilityProfile::new(
        FunctionContext::InterfaceMember,
        FunctionForm::Function,
        JAVA_INTERFACE_FUNCTION_CAPABILITIES,
    )
    .with_required_capabilities(JAVA_REQUIRED_FUNCTION_CAPABILITIES)
    .with_incompatible_capabilities(JAVA_MEMBER_INCOMPATIBILITIES),
];

impl CodeLang for Java {
    fn validate_function(
        &self,
        function: crate::lang::FunctionIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::java_function_lowering::validate_returns(self, function)?;
        crate::lang::java_function_lowering::validate_generic_parameters(self, function)
    }
    fn validate_resolved_imports(
        &self,
        imports: &crate::import::ImportGroup,
    ) -> Result<(), crate::error::SigilStitchError> {
        crate::lang::import_validation::reject_aliases(self, imports)?;
        if imports.entries().iter().any(|entry| entry.is_side_effect) {
            return Err(ImportError::InvalidResolvedImports {
                language: self.file_extension().to_string(),
                reason: "Java has no side-effect import form".to_string(),
            }
            .into());
        }
        Ok(())
    }
    fn capabilities(&self) -> LanguageCapabilities<'_> {
        LanguageCapabilities::strict()
            .with_types(JAVA_TYPES)
            .with_functions(JAVA_FUNCTIONS)
            .with_variants(JAVA_VARIANTS)
            .with_closed_sum(JAVA_CLOSED_SUM)
            .with_fields(crate::lang::field_lowering::java::PROFILES)
    }

    fn validate_type(&self, type_: crate::lang::TypeIntent<'_>) -> Result<(), SigilStitchError> {
        crate::lang::type_lowering::java::validate(self, type_)
    }

    fn validate_closed_sum(
        &self,
        closed_sum: crate::lang::ClosedSumIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::closed_sum_lowering::java::validate(self, closed_sum)
    }

    fn lower_type(
        &self,
        type_: crate::lang::ValidatedType<'_>,
    ) -> Result<Vec<CodeBlock>, SigilStitchError> {
        crate::lang::type_lowering::java::lower(self, type_)
    }

    fn lower_closed_sum(
        &self,
        closed_sum: crate::lang::ValidatedClosedSum<'_>,
    ) -> Result<Vec<CodeBlock>, SigilStitchError> {
        crate::lang::closed_sum_lowering::java::lower(self, closed_sum)
    }

    fn lower_function(
        &self,
        function: crate::spec::fun_spec::ValidatedFunction<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::java_function_lowering::lower(self, function)
    }

    fn validate_fields(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::field_lowering::java::validate(self, fields)
    }

    fn collect_field_validation_errors(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        crate::lang::field_lowering::java::collect_validation_errors(self, fields, errors);
    }

    fn lower_fields(
        &self,
        fields: crate::lang::ValidatedFields<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::field_lowering::java::lower(self, fields)
    }

    fn validate_variants(
        &self,
        variants: crate::lang::VariantIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::variant_lowering::java::validate(self, variants)
    }

    fn collect_variant_validation_errors(
        &self,
        variants: crate::lang::VariantIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        crate::lang::variant_lowering::java::collect_validation_errors(self, variants, errors);
    }

    fn lower_variants(
        &self,
        variants: crate::lang::ValidatedVariants<'_>,
    ) -> Result<crate::code_block::CodeBlock, SigilStitchError> {
        crate::lang::variant_lowering::java::lower(self, variants)
    }

    fn validate_function_type_constraints(
        &self,
        function_name: &str,
        type_params: &[crate::spec::where_spec::GenericParamView<'_>],
        constraints: &[crate::spec::where_spec::WhereConstraint],
    ) -> Result<(), SigilStitchError> {
        if let Some(parameter) = type_params.iter().find(|parameter| {
            parameter.is_lifetime()
                || !crate::lang::type_lowering::java::is_identifier(parameter.name())
                || self.reserved_words().contains(&parameter.name())
        }) {
            return Err(FunctionLoweringError::InvalidFunctionTypeParameter {
                language: self.file_extension().to_string(),
                function_name: function_name.to_string(),
                parameter_name: parameter.name().to_string(),
                reason: "Java type parameters require an ordinary non-keyword identifier"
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
                reason: "Java function type parameters do not support context bounds".to_string(),
            }
            .into());
        }
        crate::lang::function_lowering::validate_constraints_target_declared_type_params(
            self.file_extension(),
            function_name,
            type_params,
            constraints,
        )?;
        if let Some((parameter_name, first, second)) =
            conflicting_bound_erasures(type_params, constraints)
        {
            return Err(FunctionLoweringError::InvalidFunctionTypeParameter {
                language: self.file_extension().to_string(),
                function_name: function_name.to_string(),
                parameter_name: parameter_name.to_string(),
                reason: format!(
                    "Java bounds {first:?} and {second:?} have the same erased type; distinct bounds require pairwise-distinct erasures"
                ),
            }.into());
        }
        Ok(())
    }

    fn function_visibility_is_valid(
        &self,
        context: FunctionContext,
        _form: FunctionForm,
        _is_static: bool,
        visibility: Visibility,
    ) -> bool {
        match context {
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
            FunctionContext::TopLevel | FunctionContext::ReceiverMethod => false,
        }
    }

    fn constructor_name_matches(&self, name: &str, declaring_type: Option<&str>) -> bool {
        declaring_type.is_some_and(|declaring_type| name == declaring_type)
    }

    fn constructor_name_is_valid(&self, name: &str, declaring_type: Option<&str>) -> bool {
        declaring_type.is_none_or(|declaring_type| name == declaring_type)
    }

    fn constructor_name_with_return_type_is_function(&self) -> bool {
        true
    }

    fn abstract_type_modifier_is_valid(&self, kind: TypeKind) -> bool {
        matches!(
            kind,
            TypeKind::Class | TypeKind::Struct | TypeKind::Interface | TypeKind::Trait
        )
    }

    fn function_body_policy(
        &self,
        context: FunctionContext,
        form: FunctionForm,
        is_static: bool,
    ) -> FunctionBodyPolicy {
        if context == FunctionContext::InterfaceMember && form == FunctionForm::Function {
            if is_static {
                FunctionBodyPolicy::Required
            } else {
                FunctionBodyPolicy::Forbidden
            }
        } else {
            self.capabilities().function_body_policy(context, form)
        }
    }

    fn render_imports(&self, imports: &ImportGroup) -> String {
        if imports.entries().is_empty() {
            return String::new();
        }

        // Collect unique fully-qualified imports, grouped by category.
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
                format!("import {};", fqn)
            } else if entry.is_side_effect {
                // Java has no side-effect imports; skip.
                continue;
            } else {
                let fqn = format!("{}.{}", entry.module, entry.name);
                if !seen.insert(fqn.clone()) {
                    continue;
                }
                format!("import {};", fqn)
            };

            match import_group_order(&entry.module) {
                0 => java_imports.push(line),
                1 => javax_imports.push(line),
                _ => other_imports.push(line),
            }
        }

        java_imports.sort();
        javax_imports.sort();
        other_imports.sort();

        let groups: Vec<&Vec<String>> = [&java_imports, &javax_imports, &other_imports]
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
        // Javadoc /** ... */ style.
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
                Visibility::Public => "public ",
                _ => "", // package-private
            },
            DeclarationContext::Member => match vis {
                Visibility::Public => "public ",
                Visibility::Private => "private ",
                Visibility::Protected => "protected ",
                _ => "", // package-private
            },
            // Interface members are implicitly public abstract in Java.
            DeclarationContext::InterfaceMember => "",
        }
    }

    fn function_keyword(&self, _ctx: DeclarationContext) -> &str {
        // Java has no function keyword.
        ""
    }

    fn type_keyword(&self, kind: TypeKind) -> &str {
        match kind {
            TypeKind::Class | TypeKind::Struct => "class",
            TypeKind::Interface | TypeKind::Trait => "interface",
            TypeKind::Enum => "enum",
            TypeKind::TypeAlias | TypeKind::Newtype => "class",
        }
    }

    fn methods_inside_type_body(&self, _kind: TypeKind) -> bool {
        true
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn optional_field_style(&self) -> crate::lang::config::OptionalFieldStyle {
        // Note: callers must ensure `java.util.Optional` is imported. The
        // wrapping text itself is emitted literally and does not trigger
        // automatic import tracking.
        crate::lang::config::OptionalFieldStyle::TypeWrap {
            open: "Optional<",
            close: ">",
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn function_syntax(&self) -> crate::lang::config::FunctionSyntaxConfig<'_> {
        crate::lang::config::FunctionSyntaxConfig {
            return_type_separator: " ",
            async_keyword: "",
            override_keyword: "",
            override_annotation: "@Override",
            type_params_before_return_type: true,
            ..Default::default()
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn type_decl_syntax(&self) -> crate::lang::config::TypeDeclSyntaxConfig<'_> {
        crate::lang::config::TypeDeclSyntaxConfig {
            type_before_name: true,
            return_type_is_prefix: true,
            super_type_keyword: " extends ",
            implements_keyword: " implements ",
            ..Default::default()
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn enum_and_annotation(&self) -> crate::lang::config::EnumAndAnnotationConfig<'_> {
        crate::lang::config::EnumAndAnnotationConfig {
            readonly_keyword: "final ",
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
    fn java_bound_erasure_is_unavailable_for_non_class_type_shapes() {
        let imported = || TypeName::importable("types", "Value");
        let unsupported = [
            TypeName::readonly_array(imported()),
            TypeName::union(vec![imported(), TypeName::primitive("Other")]),
            TypeName::intersection(vec![imported(), TypeName::primitive("Other")]),
            TypeName::pointer(imported()),
            TypeName::slice(imported()),
            TypeName::tuple(vec![imported()]),
            TypeName::reference(imported()),
            TypeName::function(vec![imported()], TypeName::primitive("Result")),
            TypeName::associated_type(imported(), Some(TypeName::primitive("Owner")), "Member"),
            TypeName::impl_trait(vec![imported()]),
            TypeName::dyn_trait(vec![imported()]),
            TypeName::string_literal("value"),
            TypeName::integer_literal("200"),
        ];
        for type_name in unsupported {
            assert!(java_erasure_identity(&type_name).is_none(), "{type_name:?}");
        }
    }

    #[test]
    fn java_bound_erasure_normalizes_parameterized_types() {
        let imported = TypeName::importable("types", "Container");
        let first = TypeName::generic(imported.clone(), vec![TypeName::primitive("String")]);
        let second = TypeName::generic(imported, vec![TypeName::primitive("Integer")]);
        assert!(java_erasure_identity(&first) == java_erasure_identity(&second));

        for type_name in [
            TypeName::primitive("Value"),
            TypeName::array(TypeName::primitive("Value")),
            TypeName::map(TypeName::primitive("Key"), TypeName::primitive("Value")),
            TypeName::optional(TypeName::primitive("Value")),
            TypeName::associated_type(TypeName::primitive("Owner"), None, "Member"),
        ] {
            assert!(java_erasure_identity(&type_name).is_some());
        }
    }

    #[test]
    fn test_file_extension() {
        let java = Java::new();
        assert_eq!(java.file_extension(), "java");
    }

    #[test]
    fn test_escape_reserved() {
        let java = Java::new();
        assert_eq!(java.escape_reserved("class"), "class_");
        assert_eq!(java.escape_reserved("import"), "import_");
        assert_eq!(java.escape_reserved("synchronized"), "synchronized_");
        assert_eq!(java.escape_reserved("name"), "name");
    }

    #[test]
    fn test_render_imports_single() {
        let java = Java::new();
        let imports = ImportGroup::from(vec![ImportEntry {
            module: "java.util".into(),
            name: "List".into(),
            alias: None,
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        assert_eq!(java.render_imports(&imports), "import java.util.List;");
    }

    #[test]
    fn test_render_imports_grouped() {
        let java = Java::new();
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
                module: "java.util".into(),
                name: "List".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "javax.persistence".into(),
                name: "Entity".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        let output = java.render_imports(&imports);
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines[0], "import java.util.List;");
        assert_eq!(lines[1], "");
        assert_eq!(lines[2], "import javax.persistence.Entity;");
        assert_eq!(lines[3], "");
        assert_eq!(lines[4], "import com.example.model.User;");
    }

    #[test]
    fn test_render_imports_sorted_within_group() {
        let java = Java::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "java.util".into(),
                name: "Map".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "java.io".into(),
                name: "File".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "java.util".into(),
                name: "List".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        let output = java.render_imports(&imports);
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines[0], "import java.io.File;");
        assert_eq!(lines[1], "import java.util.List;");
        assert_eq!(lines[2], "import java.util.Map;");
    }

    #[test]
    fn test_render_imports_dedup() {
        let java = Java::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "java.util".into(),
                name: "List".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "java.util".into(),
                name: "List".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        assert_eq!(java.render_imports(&imports), "import java.util.List;");
    }

    #[test]
    fn test_doc_comment_single() {
        let java = Java::new();
        assert_eq!(
            java.render_doc_comment(&["A brief description."]),
            "/**\n * A brief description.\n */"
        );
    }

    #[test]
    fn test_doc_comment_multi() {
        let java = Java::new();
        let doc = java.render_doc_comment(&["Container class.", "", "@param <T> the element type"]);
        assert_eq!(
            doc,
            "/**\n * Container class.\n *\n * @param <T> the element type\n */"
        );
    }

    #[test]
    fn test_string_literal() {
        let java = Java::new();
        assert_eq!(java.render_string_literal("hello"), "\"hello\"");
        assert_eq!(java.render_string_literal("it\"s"), "\"it\\\"s\"");
        assert_eq!(java.render_string_literal("new\nline"), "\"new\\nline\"");
        assert_eq!(
            java.render_string_literal("a\x007\r\t"),
            "\"a\\0007\\r\\t\""
        );
    }

    #[test]
    fn test_type_keyword() {
        let java = Java::new();
        assert_eq!(java.type_keyword(TypeKind::Class), "class");
        assert_eq!(java.type_keyword(TypeKind::Struct), "class");
        assert_eq!(java.type_keyword(TypeKind::Interface), "interface");
        assert_eq!(java.type_keyword(TypeKind::Trait), "interface");
        assert_eq!(java.type_keyword(TypeKind::Enum), "enum");
    }

    #[test]
    fn test_visibility_top_level() {
        let java = Java::new();
        assert_eq!(
            java.render_visibility(Visibility::Public, DeclarationContext::TopLevel),
            "public "
        );
        assert_eq!(
            java.render_visibility(Visibility::Private, DeclarationContext::TopLevel),
            ""
        );
    }

    #[test]
    fn test_visibility_member() {
        let java = Java::new();
        assert_eq!(
            java.render_visibility(Visibility::Public, DeclarationContext::Member),
            "public "
        );
        assert_eq!(
            java.render_visibility(Visibility::Private, DeclarationContext::Member),
            "private "
        );
        assert_eq!(
            java.render_visibility(Visibility::Protected, DeclarationContext::Member),
            "protected "
        );
    }

    #[test]
    fn test_type_before_name() {
        let java = Java::new();
        assert!(java.type_decl_syntax().type_before_name);
    }

    #[test]
    fn test_return_type_is_prefix() {
        let java = Java::new();
        assert!(java.type_decl_syntax().return_type_is_prefix);
    }

    #[test]
    fn test_readonly_keyword() {
        let java = Java::new();
        assert_eq!(java.enum_and_annotation().readonly_keyword, "final ");
    }

    #[test]
    fn test_no_async() {
        let java = Java::new();
        assert_eq!(java.function_syntax().async_keyword, "");
    }

    #[test]
    fn test_import_group_order() {
        assert_eq!(import_group_order("java.util"), 0);
        assert_eq!(import_group_order("java.io"), 0);
        assert_eq!(import_group_order("javax.persistence"), 1);
        assert_eq!(import_group_order("com.example.model"), 2);
        assert_eq!(import_group_order("org.springframework"), 2);
    }

    #[test]
    fn test_java_builder_fluent() {
        let java = Java::new().with_indent("\t").with_extension("jav");
        assert_eq!(java.file_extension(), "jav");
        assert_eq!(java.block_syntax().indent_unit, "\t");
    }

    #[test]
    fn test_module_separator() {
        let java = Java::new();
        assert_eq!(java.module_separator(), Some("."));
    }

    #[test]
    fn test_enum_and_annotation_config() {
        let java = Java::new();
        let ea = java.enum_and_annotation();
        assert_eq!(
            ea.variant_value_format,
            crate::lang::config::VariantValueFormat::ConstructorArg
        );
        assert!(ea.variants_before_fields);
        assert_eq!(ea.variant_section_terminator, ";");
    }
}
