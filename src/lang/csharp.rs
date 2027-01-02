use crate::code_block::CodeBlock;
use crate::error::{FunctionLoweringError, ImportError, SigilStitchError};
use crate::import::ImportGroup;
use crate::lang::capability::{
    FunctionBodyPolicy, FunctionCapability, FunctionCapabilityProfile, FunctionContext,
    FunctionForm, LanguageCapabilities, TypeCapability, TypeDeclarationCapability,
    TypeKindCapabilityProfile, VariantCapability, VariantCapabilityProfile,
};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};

/// C# language implementation.
///
/// Field names use Roslyn's UTF-16 identifier characters. Formatting characters
/// and the verbatim `@` prefix are ignored when comparing names, not when
/// emitting them. Pass the original field name (`class`, not `@class`).
///
/// C#-specific behaviors:
/// - Type-before-name declarations (`int count`, not `count: int`)
/// - Return type as prefix (`int Add(int a, int b)`)
/// - `using Namespace;` sorted with `System` / `System.*` first, then other
///   namespaces alphabetically in one contiguous block
/// - Allman opening braces (`\n{`) and collapsed empty bodies (`{ }`)
/// - Semicolons after statements
/// - No function keyword
/// - `class`, `struct`, `interface`, `enum`, `record` keywords
/// - Single `:` for both inheritance and interfaces
/// - Generic bounds via `where T : Constraint` clause
/// - `/// ...` XML doc comments
/// - `readonly` for immutable fields, `async` for coroutines
/// - `?` nullable suffix for optional types
/// - `@` prefix escaping for reserved words
///
/// # Import conventions
///
/// Use [`crate::type_name::TypeName::importable`] with the namespace as module and type name as name:
/// ```text
/// TypeName::importable("System.Collections.Generic", "List")   // using System.Collections.Generic;
/// TypeName::importable("System.Threading.Tasks", "Task")       // using System.Threading.Tasks;
/// TypeName::importable("MyApp.Models", "User")                 // using MyApp.Models;
/// ```
///
/// # Inheritance
///
/// C# uses one `:`-delimited base list, but the semantic inputs remain
/// distinct: use `extends()` for the optional base class and `implements()`
/// for interfaces:
/// ```text
/// let tb = TypeSpec::builder("Foo", TypeKind::Class)
///     .extends(TypeName::primitive("BaseClass"))
///     .implements(TypeName::primitive("ISerializable"));
/// // Emits: class Foo : BaseClass, ISerializable\n{
/// ```
#[derive(Debug, Clone)]
pub struct CSharp {
    /// Indent with this string (default: "    " — 4 spaces).
    pub indent: String,
    /// File extension (default: "cs").
    pub extension: String,
}

impl Default for CSharp {
    fn default() -> Self {
        Self {
            indent: "    ".to_string(),
            extension: "cs".to_string(),
        }
    }
}

impl CSharp {
    /// Create a new C# language instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the indent string (e.g., `"    "` for 4-space default, `"\t"` for tabs).
    pub fn with_indent(mut self, s: &str) -> Self {
        self.indent = s.to_string();
        self
    }

    /// Set the file extension (default: `"cs"`).
    pub fn with_extension(mut self, s: &str) -> Self {
        self.extension = s.to_string();
        self
    }
}

/// Build the structured `= rhs` layout of a C# declaration or assignment
/// authored inside `sigil_quote!(CSharp { ... })`.
#[doc(hidden)]
pub fn __sigil_attached_equals_rhs(rhs: CodeBlock) -> CodeBlock {
    crate::lang::csharp_layout::attached_equals_rhs(
        rhs,
        crate::lang::csharp_layout::EqualsInlineBreak::AllowFirstLine,
    )
}

/// Build the 3-tier `= rhs` layout for a C# generic `new T<...>()` expression
/// authored inside `sigil_quote!(CSharp { ... })` that breaks after `=` before
/// wrapping `<...>`.
#[doc(hidden)]
pub fn __sigil_attached_equals_no_inline(rhs: CodeBlock) -> CodeBlock {
    crate::lang::csharp_layout::attached_equals_rhs(
        rhs,
        crate::lang::csharp_layout::EqualsInlineBreak::BreakAfterEqualsFirst,
    )
}

/// Build the 3-tier `=> rhs` layout of a C# expression-bodied member or lambda
/// authored inside `sigil_quote!(CSharp { ... })`.
#[doc(hidden)]
pub fn __sigil_attached_arrow_rhs(rhs: CodeBlock) -> CodeBlock {
    crate::lang::csharp_layout::attached_arrow_rhs(rhs)
}

/// Build a single-collection C# hugging call (`Process([...])`) authored inside
/// `sigil_quote!(CSharp { ... })`.
#[doc(hidden)]
pub fn __sigil_hugging_call(children: CodeBlock) -> CodeBlock {
    crate::lang::csharp_layout::hugging_call(children)
}

/// Build a C# `catch (...) when (...)` filter clause authored inside
/// `sigil_quote!(CSharp { ... })`.
#[doc(hidden)]
pub fn __sigil_catch_when(clause: CodeBlock) -> CodeBlock {
    crate::lang::csharp_layout::catch_when_clause(clause)
}

/// Build an attached C# object/collection/array/`with`/anonymous initializer
/// (` { ... }` flat, `\n{\n    ...,\n}` broken) authored inside
/// `sigil_quote!(CSharp { ... })`.
#[doc(hidden)]
pub fn __sigil_attached_initializer(
    children: CodeBlock,
    trailing_comma: crate::code_node::TrailingCommaPolicy,
    force_break: crate::code_node::LayoutForceBreak,
) -> CodeBlock {
    crate::lang::csharp_layout::attached_initializer(children, trailing_comma, force_break)
}

/// Couple a leading C# generic `new Type<...>` prefix with a trailing attached
/// initializer authored inside `sigil_quote!(CSharp { ... })` so breaking
/// `<...>` cascades into breaking `{ ... }`.
#[doc(hidden)]
pub fn __sigil_cascade_break_to_tail(block: CodeBlock) -> CodeBlock {
    crate::lang::csharp_layout::cascade_break_to_tail(block)
}

#[rustfmt::skip]
const CSHARP_RESERVED: &[&str] = &[
    // Keywords
    "abstract", "as", "base", "bool", "break", "byte", "case", "catch",
    "char", "checked", "class", "const", "continue", "decimal", "default",
    "delegate", "do", "double", "else", "enum", "event", "explicit",
    "extern", "false", "finally", "fixed", "float", "for", "foreach",
    "goto", "if", "implicit", "in", "int", "interface", "internal", "is",
    "lock", "long", "namespace", "new", "null", "object", "operator",
    "out", "override", "params", "private", "protected", "public",
    "readonly", "ref", "return", "sbyte", "sealed", "short", "sizeof",
    "stackalloc", "static", "string", "struct", "switch", "this", "throw",
    "true", "try", "typeof", "uint", "ulong", "unchecked", "unsafe",
    "ushort", "using", "virtual", "void", "volatile", "while",
    // Roslyn intrinsic keywords
    "__arglist", "__makeref", "__reftype", "__refvalue",
    // Contextual keywords
    "add", "and", "alias", "ascending", "args", "async", "await", "by",
    "descending", "dynamic", "equals", "file", "from", "get", "global",
    "group", "init", "into", "join", "let", "managed", "nameof", "not",
    "notnull", "on", "or", "orderby", "partial", "record", "remove",
    "required", "scoped", "select", "set", "unmanaged", "value", "var",
    "when", "where", "with", "yield",
];

// C# §6.4.3: neither the verbatim prefix nor formatting characters are
// significant for identity. Do not use this comparison key for rendering.
pub(super) fn identifier_key(name: &str) -> String {
    use unicode_general_category::{GeneralCategory, get_general_category};

    name.strip_prefix('@')
        .unwrap_or(name)
        .chars()
        .filter(|&ch| get_general_category(ch) != GeneralCategory::Format)
        .collect()
}

/// Return whether an import namespace belongs to the leading `System` group
/// prioritized by `CSharpier 1.4.3`.
fn is_system_namespace(module: &str) -> bool {
    module == "System" || module.starts_with("System.")
}

#[deny(deprecated)]
impl RendererLang for CSharp {
    fn lower_type_name(
        &self,
        type_name: &crate::type_name::TypeName,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::type_name_lowering::csharp(type_name)
    }
    fn file_extension(&self) -> &str {
        &self.extension
    }

    fn reserved_words(&self) -> &[&str] {
        CSHARP_RESERVED
    }

    fn escape_reserved(&self, name: &str) -> String {
        if self.reserved_words().contains(&name) {
            format!("@{name}")
        } else {
            name.to_string()
        }
    }

    fn render_attribute(&self, text: &str) -> String {
        format!("[{text}]")
    }

    fn render_verbatim_string(&self, s: &str) -> String {
        let escaped = s.replace('\\', "\\\\").replace('"', "\\\"");
        format!("$\"{escaped}\"")
    }

    fn line_comment_prefix(&self) -> &str {
        "//"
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
        Ok("\n{")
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
        Ok("}\n".to_string())
    }
}

const CS_CLASS_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] = &[
    TypeDeclarationCapability::ParametricPolymorphism,
    TypeDeclarationCapability::BoundedPolymorphism,
    TypeDeclarationCapability::Attributes,
];
const CS_CLASS_CAPABILITIES: &[TypeCapability] = &[
    TypeCapability::RecordFields,
    TypeCapability::Methods,
    TypeCapability::NominalSubtyping,
    TypeCapability::InterfaceImplementation,
];
const CS_STRUCT_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] = &[
    TypeDeclarationCapability::ParametricPolymorphism,
    TypeDeclarationCapability::BoundedPolymorphism,
    TypeDeclarationCapability::Attributes,
];
const CS_STRUCT_CAPABILITIES: &[TypeCapability] = &[
    TypeCapability::RecordFields,
    TypeCapability::Methods,
    TypeCapability::InterfaceImplementation,
];
const CS_CONTRACT_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] = &[
    TypeDeclarationCapability::ParametricPolymorphism,
    TypeDeclarationCapability::BoundedPolymorphism,
    TypeDeclarationCapability::Attributes,
];
const CS_CONTRACT_CAPABILITIES: &[TypeCapability] =
    &[TypeCapability::Methods, TypeCapability::NominalSubtyping];
const CS_TYPES: &[TypeKindCapabilityProfile] = &[
    TypeKindCapabilityProfile::new(
        TypeKind::Class,
        CS_CLASS_DECLARATION_CAPABILITIES,
        CS_CLASS_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Struct,
        CS_STRUCT_DECLARATION_CAPABILITIES,
        CS_STRUCT_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Interface,
        CS_CONTRACT_DECLARATION_CAPABILITIES,
        CS_CONTRACT_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Trait,
        CS_CONTRACT_DECLARATION_CAPABILITIES,
        CS_CONTRACT_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Enum,
        &[TypeDeclarationCapability::Attributes],
        &[TypeCapability::Variants],
    ),
];

const CS_VARIANTS: &[VariantCapabilityProfile] = &[VariantCapabilityProfile::new(
    TypeKind::Enum,
    &[
        VariantCapability::Discriminant,
        VariantCapability::Attributes,
    ],
)];

const CS_MEMBER_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    // AbstractMethod = abstract
    FunctionCapability::AbstractMethod,
    // AsyncEffect = async
    FunctionCapability::AsyncEffect,
    // Attributes = [...]
    FunctionCapability::Attributes,
    // BoundedPolymorphism = type parameter constraints
    FunctionCapability::BoundedPolymorphism,
    // DefaultParameters = default parameter values
    FunctionCapability::DefaultParameters,
    // ExplicitReturns = method result type
    FunctionCapability::ExplicitReturns,
    // TypedParameters = parameter declarations
    FunctionCapability::TypedParameters,
    // Override = override
    FunctionCapability::Override,
    // ParametricPolymorphism = generic type parameters
    FunctionCapability::ParametricPolymorphism,
    // StaticMethod = static
    FunctionCapability::StaticMethod,
];
const CS_INTERFACE_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    FunctionCapability::AbstractMethod,
    FunctionCapability::Attributes,
    FunctionCapability::BoundedPolymorphism,
    FunctionCapability::DefaultParameters,
    FunctionCapability::ExplicitReturns,
    FunctionCapability::TypedParameters,
    FunctionCapability::ParametricPolymorphism,
    FunctionCapability::StaticMethod,
];
const CS_CONSTRUCTOR_CAPABILITIES: &[FunctionCapability] = &[
    FunctionCapability::Attributes,
    FunctionCapability::DefaultParameters,
    FunctionCapability::StaticConstructor,
    FunctionCapability::TypedParameters,
];
const CS_REQUIRED_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    FunctionCapability::ExplicitReturns,
    FunctionCapability::TypedParameters,
];
const CS_MEMBER_INCOMPATIBILITIES: &[(FunctionCapability, FunctionCapability)] = &[
    (
        FunctionCapability::AbstractMethod,
        FunctionCapability::AsyncEffect,
    ),
    (
        FunctionCapability::AbstractMethod,
        FunctionCapability::StaticMethod,
    ),
    (
        FunctionCapability::StaticMethod,
        FunctionCapability::Override,
    ),
];
const CS_FUNCTIONS: &[FunctionCapabilityProfile] = &[
    FunctionCapabilityProfile::new(
        FunctionContext::Member,
        FunctionForm::Function,
        CS_MEMBER_FUNCTION_CAPABILITIES,
    )
    .with_required_capabilities(CS_REQUIRED_FUNCTION_CAPABILITIES)
    .with_body_policy(FunctionBodyPolicy::Required)
    .with_incompatible_capabilities(CS_MEMBER_INCOMPATIBILITIES),
    FunctionCapabilityProfile::new(
        FunctionContext::Member,
        FunctionForm::Constructor,
        CS_CONSTRUCTOR_CAPABILITIES,
    )
    .with_required_capabilities(&[FunctionCapability::TypedParameters])
    .with_body_policy(FunctionBodyPolicy::Required),
    FunctionCapabilityProfile::new(
        FunctionContext::InterfaceMember,
        FunctionForm::Function,
        CS_INTERFACE_FUNCTION_CAPABILITIES,
    )
    .with_required_capabilities(CS_REQUIRED_FUNCTION_CAPABILITIES),
];

#[deny(deprecated)]
impl CodeLang for CSharp {
    fn validate_resolved_imports(
        &self,
        imports: &crate::import::ImportGroup,
    ) -> Result<(), crate::error::SigilStitchError> {
        crate::lang::import_validation::reject_aliases(self, imports)?;
        if imports.entries().iter().any(|entry| entry.is_side_effect) {
            return Err(ImportError::InvalidResolvedImports {
                language: self.file_extension().to_string(),
                reason: "C# has no side-effect import form".to_string(),
            }
            .into());
        }
        Ok(())
    }
    fn capabilities(&self) -> LanguageCapabilities<'_> {
        LanguageCapabilities::strict()
            .with_types(CS_TYPES)
            .with_functions(CS_FUNCTIONS)
            .with_variants(CS_VARIANTS)
            .with_fields(crate::lang::field_lowering::csharp::PROFILES)
    }

    fn validate_type(&self, type_: crate::lang::TypeIntent<'_>) -> Result<(), SigilStitchError> {
        crate::lang::validation::first_error(|errors| {
            self.collect_type_validation_errors(type_, errors)
        })
    }

    fn collect_type_validation_errors(
        &self,
        type_: crate::lang::TypeIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        if let Err(error) = crate::lang::type_lowering::csharp::validate(self, type_) {
            errors.push(error);
        }
        crate::lang::type_members_validation::collect_field_parameter_collisions(
            self.file_extension(),
            type_,
            type_.generic_params().map(|p| identifier_key(p.name())),
            identifier_key,
            errors,
        );
    }

    fn lower_type(
        &self,
        type_: crate::lang::ValidatedType<'_>,
    ) -> Result<Vec<CodeBlock>, SigilStitchError> {
        crate::lang::type_lowering::csharp::lower(self, type_)
    }

    fn validate_fields(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::field_lowering::csharp::validate(self, fields)
    }

    fn collect_field_validation_errors(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        crate::lang::field_lowering::csharp::collect_validation_errors(self, fields, errors);
    }

    fn lower_fields(
        &self,
        fields: crate::lang::ValidatedFields<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::field_lowering::csharp::lower(self, fields)
    }

    fn validate_type_members(
        &self,
        members: crate::lang::TypeMembersIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::validation::first_error(|errors| {
            self.collect_type_members_validation_errors(members, errors)
        })
    }

    fn collect_type_members_validation_errors(
        &self,
        members: crate::lang::TypeMembersIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        crate::lang::type_members_validation::collect_field_method_collisions(
            self.file_extension(),
            members,
            identifier_key,
            identifier_key,
            errors,
        );
    }

    fn lower_variants(
        &self,
        variants: crate::lang::ValidatedVariants<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::variant_lowering::csharp::lower(self, variants)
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
                reason: "C# type parameters require an ordinary non-keyword identifier".to_string(),
            }
            .into());
        }
        crate::lang::function_lowering::validate_constraints_target_declared_type_params(
            self.file_extension(),
            function_name,
            type_params,
            constraints,
        )?;
        for parameter in type_params {
            crate::lang::csharp_constraints::validate_function_constraint_bounds(
                self.file_extension(),
                function_name,
                parameter,
                constraints,
            )?;
        }
        Ok(())
    }

    fn validate_function(
        &self,
        function: crate::lang::FunctionIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::csharp_function_lowering::validate_returns(self, function)?;
        crate::lang::csharp_function_lowering::validate_generic_parameters(self, function)?;
        for parameter in function.type_params() {
            crate::lang::csharp_constraints::validate_function_constraint_context(
                self.file_extension(),
                function,
                &parameter,
            )?;
        }
        Ok(())
    }

    fn constructor_name_matches(&self, name: &str, declaring_type: Option<&str>) -> bool {
        declaring_type.is_some_and(|declaring_type| name == declaring_type)
    }

    fn constructor_name_is_valid(&self, name: &str, declaring_type: Option<&str>) -> bool {
        declaring_type.is_none_or(|declaring_type| name == declaring_type)
    }

    fn function_body_policy(
        &self,
        context: FunctionContext,
        form: FunctionForm,
        is_static: bool,
    ) -> FunctionBodyPolicy {
        if context == FunctionContext::InterfaceMember
            && form == FunctionForm::Function
            && is_static
        {
            FunctionBodyPolicy::Required
        } else {
            self.capabilities().function_body_policy(context, form)
        }
    }

    fn maximum_function_parameters(
        &self,
        context: FunctionContext,
        form: FunctionForm,
        is_static: bool,
    ) -> Option<usize> {
        if context == FunctionContext::Member && form == FunctionForm::Constructor && is_static {
            Some(0)
        } else {
            self.capabilities()
                .maximum_function_parameters(context, form)
        }
    }

    fn function_visibility_is_valid(
        &self,
        context: FunctionContext,
        form: FunctionForm,
        is_static: bool,
        visibility: Visibility,
    ) -> bool {
        if context == FunctionContext::InterfaceMember {
            return matches!(visibility, Visibility::Inherited | Visibility::Public);
        }
        if matches!(
            visibility,
            Visibility::PublicCrate | Visibility::PublicSuper
        ) {
            return false;
        }
        context != FunctionContext::Member
            || form != FunctionForm::Constructor
            || !is_static
            || visibility == Visibility::Inherited
    }

    fn lower_function(
        &self,
        function: crate::spec::fun_spec::ValidatedFunction<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::csharp_function_lowering::lower(self, function)
    }

    fn function_parameters_require_trailing_defaults(
        &self,
        _context: FunctionContext,
        _form: FunctionForm,
    ) -> bool {
        true
    }

    fn render_imports(&self, imports: &ImportGroup) -> String {
        if imports.entries().is_empty() {
            return String::new();
        }

        // CSharpier sorts `System` / `System.*` namespaces first and all other
        // namespaces second (case-insensitive alphabetical) in one contiguous
        // block with no blank lines between directives.
        let mut system_namespaces: Vec<&str> = Vec::new();
        let mut other_namespaces: Vec<&str> = Vec::new();
        let mut seen = std::collections::BTreeSet::new();

        for entry in imports.entries() {
            if entry.is_side_effect {
                continue;
            }
            let ns = entry.module.as_str();
            if !seen.insert(ns) {
                continue;
            }
            if is_system_namespace(ns) {
                system_namespaces.push(ns);
            } else {
                other_namespaces.push(ns);
            }
        }

        // Match `CSharpier 1.4.3` (.NET invariant-culture case-insensitive sort),
        // which places `_` before `.` before digits and letters (`Foo_Bar` before
        // `Foo.Bar` before `FooBar`), with deterministic ordinal tie-breaking.
        let namespace_sort_byte = |b: u8| match b {
            b'_' => (0u8, b'_'),
            b'.' => (1u8, b'.'),
            _ => (2u8, b.to_ascii_lowercase()),
        };
        let cmp_namespace = |left: &&str, right: &&str| {
            left.bytes()
                .map(namespace_sort_byte)
                .cmp(right.bytes().map(namespace_sort_byte))
                .then_with(|| left.cmp(right))
        };
        system_namespaces.sort_by(cmp_namespace);
        other_namespaces.sort_by(cmp_namespace);

        system_namespaces
            .into_iter()
            .chain(other_namespaces)
            .map(|ns| format!("using {ns};"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn render_doc_comment(&self, lines: &[&str]) -> String {
        let mut result = String::new();
        for (i, line) in lines.iter().enumerate() {
            if i > 0 {
                result.push('\n');
            }
            if line.is_empty() {
                result.push_str("///");
            } else {
                result.push_str("/// ");
                result.push_str(line);
            }
        }
        result
    }

    fn render_visibility(&self, vis: Visibility, ctx: DeclarationContext) -> &str {
        match ctx {
            // Interface members are implicitly public in C#; no visibility keyword.
            DeclarationContext::InterfaceMember => "",
            _ => match vis {
                Visibility::Public => "public ",
                Visibility::Private => "private ",
                Visibility::Protected => "protected ",
                _ => "internal ",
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
        let cs = CSharp::new();
        assert_eq!(cs.file_extension(), "cs");
    }

    #[test]
    fn test_escape_reserved_at_prefix() {
        let cs = CSharp::new();
        assert_eq!(cs.escape_reserved("class"), "@class");
        assert_eq!(cs.escape_reserved("namespace"), "@namespace");
        assert_eq!(cs.escape_reserved("event"), "@event");
        assert_eq!(cs.escape_reserved("name"), "name");
        assert_eq!(cs.escape_reserved("user"), "user");
    }

    #[test]
    fn test_render_imports_single() {
        let cs = CSharp::new();
        let imports = ImportGroup::from(vec![ImportEntry {
            module: "System.Collections.Generic".into(),
            name: "List".into(),
            alias: None,
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        assert_eq!(
            cs.render_imports(&imports),
            "using System.Collections.Generic;"
        );
    }

    #[test]
    fn test_render_imports_grouped() {
        let cs = CSharp::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "MyApp.Models".into(),
                name: "User".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "System.Collections.Generic".into(),
                name: "List".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "System".into(),
                name: "IDisposable".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "Microsoft.Extensions.Logging".into(),
                name: "ILogger".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "Alpha.Core".into(),
                name: "Item".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        let output = cs.render_imports(&imports);
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(
            lines,
            vec![
                "using System;",
                "using System.Collections.Generic;",
                "using Alpha.Core;",
                "using Microsoft.Extensions.Logging;",
                "using MyApp.Models;",
            ]
        );
    }

    #[test]
    fn test_render_imports_sorted_within_group() {
        let cs = CSharp::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "System.Threading.Tasks".into(),
                name: "Task".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "System.Collections.Generic".into(),
                name: "List".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "System.Linq".into(),
                name: "Enumerable".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        let output = cs.render_imports(&imports);
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines[0], "using System.Collections.Generic;");
        assert_eq!(lines[1], "using System.Linq;");
        assert_eq!(lines[2], "using System.Threading.Tasks;");
    }

    #[test]
    fn test_render_imports_dedup() {
        let cs = CSharp::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "System.Linq".into(),
                name: "Enumerable".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "System.Linq".into(),
                name: "Queryable".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        assert_eq!(cs.render_imports(&imports), "using System.Linq;");
    }

    #[test]
    fn test_doc_comment_single() {
        let cs = CSharp::new();
        assert_eq!(
            cs.render_doc_comment(&["A brief description."]),
            "/// A brief description."
        );
    }

    #[test]
    fn test_doc_comment_multi() {
        let cs = CSharp::new();
        let doc = cs.render_doc_comment(&[
            "<summary>",
            "Container class.",
            "</summary>",
            "",
            "<typeparam name=\"T\">The element type.</typeparam>",
        ]);
        assert_eq!(
            doc,
            "/// <summary>\n/// Container class.\n/// </summary>\n///\n/// <typeparam name=\"T\">The element type.</typeparam>"
        );
    }

    #[test]
    fn test_string_literal() {
        let cs = CSharp::new();
        assert_eq!(cs.render_string_literal("hello"), "\"hello\"");
        assert_eq!(cs.render_string_literal("it\"s"), "\"it\\\"s\"");
        assert_eq!(cs.render_string_literal("new\nline"), "\"new\\nline\"");
    }

    #[test]
    fn test_visibility() {
        let cs = CSharp::new();
        assert_eq!(
            cs.render_visibility(Visibility::Public, DeclarationContext::TopLevel),
            "public "
        );
        assert_eq!(
            cs.render_visibility(Visibility::Private, DeclarationContext::Member),
            "private "
        );
        assert_eq!(
            cs.render_visibility(Visibility::Protected, DeclarationContext::Member),
            "protected "
        );
    }

    #[test]
    fn test_is_system_namespace() {
        assert!(is_system_namespace("System.Collections.Generic"));
        assert!(is_system_namespace("System.Linq"));
        assert!(is_system_namespace("System"));
        assert!(!is_system_namespace("SystemX"));
        assert!(!is_system_namespace("Microsoft.Extensions.Logging"));
        assert!(!is_system_namespace("MyApp.Models"));
        assert!(!is_system_namespace("Newtonsoft.Json"));
    }

    #[test]
    fn test_allman_block_events() {
        let cs = CSharp::new();
        assert_eq!(
            cs.render_block_open(crate::code_node::BlockIntent::If, "if (ok)")
                .unwrap(),
            "\n{"
        );
        assert_eq!(
            cs.render_block_close(crate::code_node::BlockIntent::If, "if (ok)")
                .unwrap(),
            "}"
        );
        assert_eq!(
            cs.render_branch_transition(crate::code_node::BlockIntent::If, "if (ok)")
                .unwrap(),
            "}\n"
        );
    }

    #[test]
    fn test_csharp_builder_fluent() {
        let cs = CSharp::new().with_indent("\t").with_extension("csx");
        assert_eq!(cs.file_extension(), "csx");
        assert_eq!(cs.indent_unit(), "\t");
    }
}
