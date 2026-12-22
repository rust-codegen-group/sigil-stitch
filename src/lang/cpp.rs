//! C++ language implementation.

use crate::code_block::CodeBlock;
use crate::code_node::{BlockIntent, CodeNode};
use crate::error::{FunctionLoweringError, SigilStitchError};
use crate::import::{ImportEntry, ImportGroup};
use crate::lang::capability::{
    FunctionCapability, FunctionCapabilityProfile, FunctionContext, FunctionForm,
    LanguageCapabilities, TypeCapability, TypeDeclarationCapability, TypeKindCapabilityProfile,
    VariantCapability, VariantCapabilityProfile,
};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};

/// C++ language implementation.
///
/// Field declarations reject known predefined macros (such as `__cplusplus`)
/// and selected compiler built-ins. This does not model every toolchain, user
/// macro, or included header. Ordinary name references still allow macro use.
///
/// C++-specific behaviors:
/// - Type-before-name declarations (`int count`, not `count: int`)
/// - Return type as prefix (`int add(int a, int b)`)
/// - `#include` directives (system `<>` vs local `""`)
/// - Semicolons after statements and after struct/class/enum closing braces
/// - No function keyword (no `fn`/`func`/`def`)
/// - `class` keyword with `: public` inheritance
/// - `enum class` for scoped enums
/// - `virtual` instead of `abstract` for polymorphic methods
/// - `///` Doxygen-style doc comments
/// - Access specifiers (`public:`, `private:`, `protected:`) via `extra_member`
/// - Templates via `annotation` (e.g., `template<typename T>`)
/// - Method suffixes (`const`, `override`, `noexcept`, `= 0`) via `suffix()`
///
/// # Import conventions
///
/// Same as C — use [`crate::type_name::TypeName::importable`] with the header path as the module:
/// ```text
/// TypeName::importable("iostream", "std::cout")  // #include <iostream>
/// TypeName::importable("vector", "std::vector")   // #include <vector>
/// TypeName::importable("./myclass.hpp", "MyClass") // #include "myclass.hpp"
/// ```
///
/// # Access specifiers
///
/// C++ uses section-header access specifiers. Add them as `extra_member`:
/// ```text
/// let mut access = CodeBlock::builder();
/// access.add("%<", ());          // dedent
/// access.add("public:", ());
/// access.add_line();
/// access.add("%>", ());          // re-indent
/// tb.extra_member(access.build().unwrap());
/// ```
///
/// # Templates
///
/// Use annotations for `template<typename T>`:
/// ```text
/// fb.annotation(CodeBlock::of("template<typename T>", ()).unwrap());
/// ```
///
/// # Virtual / pure virtual
///
/// Use `is_abstract()` for `virtual` and an explicit suffix for pure virtual:
/// ```text
/// fb.is_abstract();        // emits "virtual"
/// fb.suffix("= 0");       // emits "= 0" after params
/// ```
#[derive(Debug, Clone)]
pub struct Cpp {
    /// Indent with this string (default: "    " — 4 spaces).
    pub indent: String,
    /// File extension (default: "cpp"). Set to "hpp" or "h" for header files.
    pub extension: String,
}

impl Default for Cpp {
    fn default() -> Self {
        Self {
            indent: "    ".to_string(),
            extension: "cpp".to_string(),
        }
    }
}

impl Cpp {
    /// Create a new C++ language instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Create a Cpp configured for header files (.hpp extension).
    pub fn header() -> Self {
        Self {
            indent: "    ".to_string(),
            extension: "hpp".to_string(),
        }
    }

    /// Create a Cpp configured for .h header files.
    pub fn header_h() -> Self {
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

    /// Set the file extension (e.g., `"cpp"`, `"cxx"`, `"cc"`, `"hpp"`, `"hxx"`, `"h"`).
    pub fn with_extension(mut self, s: &str) -> Self {
        self.extension = s.to_string();
        self
    }

    /// Returns true for lambda-body closes that need a trailing semicolon.
    #[expect(deprecated, reason = "0.6.8 block-node compatibility bridge")]
    fn is_lambda_block_close(node: &CodeNode) -> bool {
        match node {
            CodeNode::BlockCloseIntent {
                intent: BlockIntent::Lambda,
                ..
            } => true,
            CodeNode::BlockClose(s) => s.contains('['),
            _ => false,
        }
    }

    /// Rewrite lambda blocks: insert `;` after `}` for lambda bodies.
    fn rewrite_lambda_semicolon(nodes: &mut Vec<CodeNode>) {
        let mut i = 0;
        while i < nodes.len() {
            if !Self::is_lambda_block_close(&nodes[i]) {
                i += 1;
                continue;
            }
            // BlockClose is now followed by a Newline from end_control_flow().
            // Consume both BlockClose and the trailing Newline.
            let remove_count = if i + 1 < nodes.len() && matches!(&nodes[i + 1], CodeNode::Newline)
            {
                2
            } else {
                1
            };
            let replacement = vec![CodeNode::Literal("};".to_string()), CodeNode::Newline];
            nodes.splice(i..i + remove_count, replacement);
            i += 2;
        }
    }
}

#[rustfmt::skip]
const CPP_RESERVED: &[&str] = &[
    // C keywords (inherited)
    "auto", "break", "case", "char", "const", "continue", "default", "do",
    "double", "else", "enum", "extern", "float", "for", "goto", "if",
    "inline", "int", "long", "register", "return", "short", "signed",
    "sizeof", "static", "struct", "switch", "typedef", "union", "unsigned",
    "void", "volatile", "while",
    // C++ keywords
    "alignas", "alignof", "and", "and_eq", "asm", "atomic_cancel",
    "atomic_commit", "atomic_noexcept", "bitand", "bitor", "bool",
    "catch", "char8_t", "char16_t", "char32_t", "class", "co_await",
    "co_return", "co_yield", "compl", "concept", "const_cast", "consteval",
    "constexpr", "constinit", "decltype", "delete", "dynamic_cast",
    "explicit", "export", "false", "friend", "module", "mutable",
    "namespace", "new", "noexcept", "not", "not_eq", "nullptr",
    "operator", "or", "or_eq", "override", "private", "protected",
    "public", "reflexpr", "reinterpret_cast", "requires", "static_assert",
    "static_cast", "template", "this", "thread_local", "throw", "true",
    "try", "typeid", "typename", "using", "virtual", "wchar_t", "xor",
    "xor_eq",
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
impl RendererLang for Cpp {
    fn lower_type_name(
        &self,
        type_name: &crate::type_name::TypeName,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::type_name_lowering::cpp(type_name)
    }
    fn file_extension(&self) -> &str {
        &self.extension
    }

    fn reserved_words(&self) -> &[&str] {
        CPP_RESERVED
    }

    fn render_string_literal(&self, s: &str) -> String {
        crate::lang::escape_double_quoted_string(s, "\\000")
    }

    fn line_comment_prefix(&self) -> &str {
        "//"
    }

    fn render_attribute(&self, text: &str) -> String {
        format!("[[{text}]]")
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn type_presentation(&self) -> crate::lang::config::TypePresentationConfig<'_> {
        crate::lang::config::TypePresentationConfig {
            array: crate::type_name::TypePresentation::GenericWrap {
                name: "std::vector",
            },
            readonly_array: Some(crate::type_name::TypePresentation::GenericWrap {
                name: "std::vector",
            }),
            optional: crate::type_name::TypePresentation::GenericWrap {
                name: "std::optional",
            },
            map: crate::type_name::TypePresentation::GenericWrap { name: "std::map" },
            pointer: crate::type_name::TypePresentation::Postfix { suffix: "*" },
            reference: crate::type_name::TypePresentation::Surround {
                prefix: "const ",
                suffix: "&",
            },
            reference_mut: crate::type_name::TypePresentation::Postfix { suffix: "&" },
            function: crate::type_name::FunctionPresentation {
                arrow: "",
                return_first: true,
                wrapper_open: "std::function<",
                wrapper_close: ">",
                ..Default::default()
            },
            tuple: crate::type_name::TypePresentation::GenericWrap { name: "std::tuple" },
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

    fn module_separator(&self) -> Option<&str> {
        Some("::")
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

    fn rewrite_nodes(&self, nodes: &mut Vec<crate::code_node::CodeNode>) {
        crate::lang::rewrite::walk_nodes_mut(nodes, &Self::rewrite_lambda_semicolon);
    }

    fn try_rewrite_nodes(
        &self,
        nodes: &mut Vec<crate::code_node::CodeNode>,
    ) -> Result<(), crate::error::SigilStitchError> {
        crate::lang::rewrite::walk_nodes_mut(nodes, &Self::rewrite_lambda_semicolon);
        Ok(())
    }
}

const CPP_CLASS_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] = &[
    TypeDeclarationCapability::ParametricPolymorphism,
    TypeDeclarationCapability::Attributes,
];
const CPP_CLASS_CAPABILITIES: &[TypeCapability] = &[
    TypeCapability::RecordFields,
    TypeCapability::Methods,
    TypeCapability::NominalSubtyping,
];
const CPP_RECORD_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] =
    &[TypeDeclarationCapability::Attributes];
const CPP_RECORD_CAPABILITIES: &[TypeCapability] = &[TypeCapability::RecordFields];
const CPP_ENUM_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] =
    &[TypeDeclarationCapability::Attributes];
const CPP_ENUM_CAPABILITIES: &[TypeCapability] = &[TypeCapability::Variants];
const CPP_TYPES: &[TypeKindCapabilityProfile] = &[
    TypeKindCapabilityProfile::new(
        TypeKind::Class,
        CPP_CLASS_DECLARATION_CAPABILITIES,
        CPP_CLASS_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Struct,
        CPP_RECORD_DECLARATION_CAPABILITIES,
        CPP_RECORD_CAPABILITIES,
    ),
    // Interface/Trait are represented as C++ classes.
    TypeKindCapabilityProfile::new(
        TypeKind::Interface,
        CPP_CLASS_DECLARATION_CAPABILITIES,
        CPP_CLASS_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Trait,
        CPP_CLASS_DECLARATION_CAPABILITIES,
        CPP_CLASS_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Enum,
        CPP_ENUM_DECLARATION_CAPABILITIES,
        CPP_ENUM_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::TypeAlias,
        &[TypeDeclarationCapability::ParametricPolymorphism],
        &[],
    ),
];

const CPP_VARIANTS: &[VariantCapabilityProfile] = &[VariantCapabilityProfile::new(
    TypeKind::Enum,
    &[
        VariantCapability::Discriminant,
        VariantCapability::Attributes,
    ],
)];

const CPP_TOP_LEVEL_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    FunctionCapability::ParametricPolymorphism,
    // Attributes = [[...]]
    FunctionCapability::Attributes,
    // DefaultParameters = default parameter values
    FunctionCapability::DefaultParameters,
    // ExplicitReturns = function result type
    FunctionCapability::ExplicitReturns,
    // TypedParameters = parameter declarations
    FunctionCapability::TypedParameters,
    // StaticFunction = internal-linkage function
    FunctionCapability::StaticFunction,
];
const CPP_MEMBER_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    FunctionCapability::ParametricPolymorphism,
    // VirtualMethod = virtual dispatch; pure virtual remains an explicit suffix
    FunctionCapability::VirtualMethod,
    // Attributes = [[...]]
    FunctionCapability::Attributes,
    // DefaultParameters = default parameter values
    FunctionCapability::DefaultParameters,
    // ExplicitReturns = method result type
    FunctionCapability::ExplicitReturns,
    // TypedParameters = parameter declarations
    FunctionCapability::TypedParameters,
    // Override = override
    FunctionCapability::Override,
    // StaticMethod = static
    FunctionCapability::StaticMethod,
];
const CPP_CONSTRUCTOR_CAPABILITIES: &[FunctionCapability] = &[
    FunctionCapability::ParametricPolymorphism,
    FunctionCapability::Attributes,
    FunctionCapability::ConstructorDelegation,
    FunctionCapability::DefaultParameters,
    FunctionCapability::TypedParameters,
];
const CPP_INTERFACE_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    FunctionCapability::ParametricPolymorphism,
    FunctionCapability::VirtualMethod,
    FunctionCapability::Attributes,
    FunctionCapability::DefaultParameters,
    FunctionCapability::ExplicitReturns,
    FunctionCapability::TypedParameters,
    FunctionCapability::Override,
    FunctionCapability::StaticMethod,
];
const CPP_DESTRUCTOR_CAPABILITIES: &[FunctionCapability] = &[
    FunctionCapability::Attributes,
    FunctionCapability::Override,
    FunctionCapability::VirtualMethod,
];
const CPP_REQUIRED_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    FunctionCapability::ExplicitReturns,
    FunctionCapability::TypedParameters,
];
const CPP_MEMBER_INCOMPATIBILITIES: &[(FunctionCapability, FunctionCapability)] = &[
    (
        FunctionCapability::StaticMethod,
        FunctionCapability::VirtualMethod,
    ),
    (
        FunctionCapability::StaticMethod,
        FunctionCapability::Override,
    ),
];
const CPP_FUNCTIONS: &[FunctionCapabilityProfile] = &[
    FunctionCapabilityProfile::new(
        FunctionContext::TopLevel,
        FunctionForm::Function,
        CPP_TOP_LEVEL_FUNCTION_CAPABILITIES,
    )
    .with_required_capabilities(CPP_REQUIRED_FUNCTION_CAPABILITIES),
    FunctionCapabilityProfile::new(
        FunctionContext::Member,
        FunctionForm::Function,
        CPP_MEMBER_FUNCTION_CAPABILITIES,
    )
    .with_required_capabilities(CPP_REQUIRED_FUNCTION_CAPABILITIES)
    .with_incompatible_capabilities(CPP_MEMBER_INCOMPATIBILITIES),
    FunctionCapabilityProfile::new(
        FunctionContext::Member,
        FunctionForm::Constructor,
        CPP_CONSTRUCTOR_CAPABILITIES,
    )
    .with_required_capabilities(&[FunctionCapability::TypedParameters]),
    FunctionCapabilityProfile::new(
        FunctionContext::InterfaceMember,
        FunctionForm::Function,
        CPP_INTERFACE_FUNCTION_CAPABILITIES,
    )
    .with_required_capabilities(CPP_REQUIRED_FUNCTION_CAPABILITIES)
    .with_incompatible_capabilities(CPP_MEMBER_INCOMPATIBILITIES),
    FunctionCapabilityProfile::new(
        FunctionContext::InterfaceMember,
        FunctionForm::Constructor,
        CPP_CONSTRUCTOR_CAPABILITIES,
    )
    .with_required_capabilities(&[FunctionCapability::TypedParameters]),
    FunctionCapabilityProfile::new(
        FunctionContext::Member,
        FunctionForm::Destructor,
        CPP_DESTRUCTOR_CAPABILITIES,
    )
    .with_maximum_parameters(0),
    FunctionCapabilityProfile::new(
        FunctionContext::InterfaceMember,
        FunctionForm::Destructor,
        CPP_DESTRUCTOR_CAPABILITIES,
    )
    .with_maximum_parameters(0),
];

impl CodeLang for Cpp {
    fn validate_function(
        &self,
        function: crate::lang::FunctionIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::cpp_function_lowering::validate_returns(self, function)?;
        use crate::spec::where_spec::{GenericParamDomain, KindExpr};
        for parameter in function.generic_params() {
            if !matches!(
                parameter.domain().as_ref(),
                GenericParamDomain::Single {
                    kind: None | Some(KindExpr::Type)
                } | GenericParamDomain::Pack {
                    element_kind: None | Some(KindExpr::Type)
                }
            ) || parameter.kind().is_some()
                || !parameter.bounds().is_empty()
                || !parameter.context_bounds().is_empty()
                || !crate::lang::type_lowering::is_identifier(parameter.name())
                || self.reserved_words().contains(&parameter.name())
            {
                return Err(FunctionLoweringError::InvalidFunctionTypeParameter {
                    language: self.file_extension().into(), function_name: function.name().into(),
                    parameter_name: parameter.name().into(),
                    reason: "C++ function templates require identifier-named type or type-pack binders without kind or bound annotations".into(),
                }.into());
            }
        }
        if let Some(parameter) = function.generic_params().next()
            && (function.modifiers().is_abstract || function.modifiers().is_override)
        {
            return Err(FunctionLoweringError::InvalidFunctionTypeParameter {
                language: self.file_extension().into(),
                function_name: function.name().into(),
                parameter_name: parameter.name().into(),
                reason: "C++ member function templates cannot be virtual or overriding".into(),
            }
            .into());
        }
        if !function.where_constraints().is_empty() {
            return Err(FunctionLoweringError::InvalidFunctionConstraintSubject {
                language: self.file_extension().into(),
                function_name: function.name().into(),
                subject: "C++ function template constraints require target-specific source".into(),
            }
            .into());
        }
        Ok(())
    }
    fn validate_resolved_imports(
        &self,
        imports: &crate::import::ImportGroup,
    ) -> Result<(), crate::error::SigilStitchError> {
        crate::lang::import_validation::reject_aliases(self, imports)
    }
    fn capabilities(&self) -> LanguageCapabilities<'_> {
        LanguageCapabilities::strict()
            .with_types(CPP_TYPES)
            .with_functions(CPP_FUNCTIONS)
            .with_variants(CPP_VARIANTS)
            .with_fields(crate::lang::field_lowering::cpp::PROFILES)
    }

    fn validate_type(&self, type_: crate::lang::TypeIntent<'_>) -> Result<(), SigilStitchError> {
        crate::lang::type_lowering::cpp::validate(self, type_)
    }

    fn lower_type(
        &self,
        type_: crate::lang::ValidatedType<'_>,
    ) -> Result<Vec<CodeBlock>, SigilStitchError> {
        crate::lang::type_lowering::cpp::lower(self, type_)
    }

    fn validate_fields(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::field_lowering::cpp::validate(self, fields)
    }

    fn collect_field_validation_errors(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        crate::lang::field_lowering::cpp::collect_validation_errors(self, fields, errors);
    }

    fn lower_fields(
        &self,
        fields: crate::lang::ValidatedFields<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::field_lowering::cpp::lower(self, fields)
    }

    fn lower_variants(
        &self,
        variants: crate::lang::ValidatedVariants<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::variant_lowering::cpp::lower(self, variants)
    }

    fn constructor_name_matches(&self, name: &str, declaring_type: Option<&str>) -> bool {
        declaring_type.is_some_and(|declaring_type| name == declaring_type)
    }

    fn constructor_name_is_valid(&self, name: &str, declaring_type: Option<&str>) -> bool {
        declaring_type.is_none_or(|declaring_type| name == declaring_type)
    }

    fn function_visibility_is_valid(
        &self,
        context: FunctionContext,
        _form: FunctionForm,
        is_static: bool,
        visibility: Visibility,
    ) -> bool {
        match context {
            FunctionContext::TopLevel => match visibility {
                Visibility::Inherited => true,
                Visibility::Public => !is_static,
                Visibility::Private => is_static,
                Visibility::Protected | Visibility::PublicCrate | Visibility::PublicSuper => false,
            },
            FunctionContext::Member | FunctionContext::InterfaceMember => {
                visibility == Visibility::Inherited
            }
            FunctionContext::ReceiverMethod => false,
        }
    }

    fn function_parameters_require_trailing_defaults(
        &self,
        _context: FunctionContext,
        _form: FunctionForm,
    ) -> bool {
        true
    }

    fn abstract_modifier_capability(&self) -> FunctionCapability {
        FunctionCapability::VirtualMethod
    }

    fn function_form(&self, name: &str, is_constructor: bool) -> FunctionForm {
        if name.starts_with('~') {
            FunctionForm::Destructor
        } else if is_constructor {
            FunctionForm::Constructor
        } else {
            FunctionForm::Function
        }
    }

    fn render_imports(&self, imports: &ImportGroup) -> String {
        if imports.entries().is_empty() {
            return String::new();
        }

        // Deduplicate to header-level: C++ includes entire headers, not symbols.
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
        // Doxygen-style /// comments.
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

    fn render_visibility(&self, _vis: Visibility, _ctx: DeclarationContext) -> &str {
        // C++ uses section-header access specifiers, not per-member keywords.
        // Users add `public:` / `private:` / `protected:` via extra_member.
        ""
    }

    fn function_keyword(&self, _ctx: DeclarationContext) -> &str {
        // C++ has no function keyword.
        ""
    }

    fn type_keyword(&self, kind: TypeKind) -> &str {
        match kind {
            TypeKind::Class => "class",
            TypeKind::Struct => "struct",
            TypeKind::Enum => "enum class",
            TypeKind::Interface | TypeKind::Trait => "class",
            TypeKind::TypeAlias => "using",
            TypeKind::Newtype => "struct",
        }
    }

    fn methods_inside_type_body(&self, kind: TypeKind) -> bool {
        match kind {
            TypeKind::Class | TypeKind::Interface | TypeKind::Trait => true,
            TypeKind::Struct | TypeKind::Enum | TypeKind::TypeAlias | TypeKind::Newtype => false,
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn optional_field_style(&self) -> crate::lang::config::OptionalFieldStyle {
        // Note: callers must `#include <optional>` to use `std::optional<T>`.
        crate::lang::config::OptionalFieldStyle::TypeWrap {
            open: "std::optional<",
            close: ">",
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn function_syntax(&self) -> crate::lang::config::FunctionSyntaxConfig<'_> {
        crate::lang::config::FunctionSyntaxConfig {
            return_type_separator: " ",
            abstract_keyword: "virtual ",
            override_keyword: "",
            constructor_delegation_style:
                crate::spec::modifiers::ConstructorDelegationStyle::Signature,
            ..Default::default()
        }
    }

    fn lower_function(
        &self,
        function: crate::spec::fun_spec::ValidatedFunction<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::cpp_function_lowering::lower(self, function)
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn type_decl_syntax(&self) -> crate::lang::config::TypeDeclSyntaxConfig<'_> {
        crate::lang::config::TypeDeclSyntaxConfig {
            type_before_name: true,
            return_type_is_prefix: true,
            super_type_keyword: " : public ",
            super_type_separator: ", public ",
            ..Default::default()
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn enum_and_annotation(&self) -> crate::lang::config::EnumAndAnnotationConfig<'_> {
        crate::lang::config::EnumAndAnnotationConfig {
            annotation_prefix: "[[",
            annotation_suffix: "]]",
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
        let cpp = Cpp::new();
        assert_eq!(cpp.file_extension(), "cpp");
    }

    #[test]
    fn test_header_extension() {
        let cpp = Cpp::header();
        assert_eq!(cpp.file_extension(), "hpp");
    }

    #[test]
    fn test_header_h_extension() {
        let cpp = Cpp::header_h();
        assert_eq!(cpp.file_extension(), "h");
    }

    #[test]
    fn test_escape_reserved() {
        let cpp = Cpp::new();
        assert_eq!(cpp.escape_reserved("class"), "class_");
        assert_eq!(cpp.escape_reserved("virtual"), "virtual_");
        assert_eq!(cpp.escape_reserved("template"), "template_");
        assert_eq!(cpp.escape_reserved("name"), "name");
    }

    #[test]
    fn test_render_imports_system() {
        let cpp = Cpp::new();
        let imports = ImportGroup::from(vec![ImportEntry {
            module: "iostream".into(),
            name: "std::cout".into(),
            alias: None,
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        assert_eq!(cpp.render_imports(&imports), "#include <iostream>");
    }

    #[test]
    fn test_render_imports_local() {
        let cpp = Cpp::new();
        let imports = ImportGroup::from(vec![ImportEntry {
            module: "./myclass.hpp".into(),
            name: "MyClass".into(),
            alias: None,
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        assert_eq!(cpp.render_imports(&imports), "#include \"myclass.hpp\"");
    }

    #[test]
    fn test_render_imports_grouped() {
        let cpp = Cpp::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "iostream".into(),
                name: "std::cout".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "vector".into(),
                name: "std::vector".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "./myclass.hpp".into(),
                name: "MyClass".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        let output = cpp.render_imports(&imports);
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines[0], "#include <iostream>");
        assert_eq!(lines[1], "#include <vector>");
        assert_eq!(lines[2], "");
        assert_eq!(lines[3], "#include \"myclass.hpp\"");
    }

    #[test]
    fn test_render_imports_dedup() {
        let cpp = Cpp::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "vector".into(),
                name: "std::vector".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "vector".into(),
                name: "std::vector".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        assert_eq!(cpp.render_imports(&imports), "#include <vector>");
    }

    #[test]
    fn test_doc_comment_single() {
        let cpp = Cpp::new();
        assert_eq!(
            cpp.render_doc_comment(&["A brief description."]),
            "/// A brief description."
        );
    }

    #[test]
    fn test_doc_comment_multi() {
        let cpp = Cpp::new();
        let doc = cpp.render_doc_comment(&["Container class.", "", "Thread-safe."]);
        assert_eq!(doc, "/// Container class.\n///\n/// Thread-safe.");
    }

    #[test]
    fn test_string_literal() {
        let cpp = Cpp::new();
        assert_eq!(cpp.render_string_literal("hello"), "\"hello\"");
        assert_eq!(cpp.render_string_literal("it\"s"), "\"it\\\"s\"");
        assert_eq!(cpp.render_string_literal("new\nline"), "\"new\\nline\"");
        assert_eq!(cpp.render_string_literal("a\x007\r\t"), "\"a\\0007\\r\\t\"");
    }

    #[test]
    fn test_type_before_name() {
        let cpp = Cpp::new();
        assert!(cpp.type_decl_syntax().type_before_name);
    }

    #[test]
    fn test_return_type_is_prefix() {
        let cpp = Cpp::new();
        assert!(cpp.type_decl_syntax().return_type_is_prefix);
    }

    #[test]
    fn test_type_close_terminator() {
        let cpp = Cpp::new();
        assert_eq!(cpp.block_syntax().type_close_terminator, ";");
    }

    #[test]
    fn test_type_keyword() {
        let cpp = Cpp::new();
        assert_eq!(cpp.type_keyword(TypeKind::Class), "class");
        assert_eq!(cpp.type_keyword(TypeKind::Struct), "struct");
        assert_eq!(cpp.type_keyword(TypeKind::Enum), "enum class");
        assert_eq!(cpp.type_keyword(TypeKind::Interface), "class");
    }

    #[test]
    fn test_abstract_keyword() {
        let cpp = Cpp::new();
        assert_eq!(cpp.function_syntax().abstract_keyword, "virtual ");
    }

    #[test]
    fn test_super_type_keyword() {
        let cpp = Cpp::new();
        assert_eq!(cpp.type_decl_syntax().super_type_keyword, " : public ");
    }

    #[test]
    fn test_super_type_separator() {
        let cpp = Cpp::new();
        assert_eq!(cpp.type_decl_syntax().super_type_separator, ", public ");
    }

    #[test]
    fn test_methods_inside_type_body() {
        let cpp = Cpp::new();
        assert!(cpp.methods_inside_type_body(TypeKind::Class));
        assert!(cpp.methods_inside_type_body(TypeKind::Interface));
        assert!(!cpp.methods_inside_type_body(TypeKind::Struct));
        assert!(!cpp.methods_inside_type_body(TypeKind::Enum));
    }

    #[test]
    fn test_is_system_header() {
        assert!(is_system_header("iostream"));
        assert!(is_system_header("vector"));
        assert!(is_system_header("string"));
        assert!(!is_system_header("./myclass.hpp"));
        assert!(!is_system_header("../utils/helper.h"));
    }

    #[test]
    fn test_cpp_builder_fluent() {
        let cpp = Cpp::new().with_indent("  ").with_extension("cxx");
        assert_eq!(cpp.file_extension(), "cxx");
        assert_eq!(cpp.block_syntax().indent_unit, "  ");
    }

    #[test]
    fn test_module_separator() {
        let cpp = Cpp::new();
        assert_eq!(cpp.module_separator(), Some("::"));
    }
}
