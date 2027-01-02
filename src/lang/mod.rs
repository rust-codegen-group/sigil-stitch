/// Bash shell language support.
pub mod bash;
/// C language support.
pub mod c;
/// Language capability declarations for spec emission.
pub mod capability;
/// C++ language support.
pub mod cpp;
/// C# language support.
pub mod csharp;
/// Dart language support.
pub mod dart;
#[cfg(test)]
mod generic_binding_tests;
/// Go language support.
pub mod go;
/// Haskell language support.
pub mod haskell;
/// Java language support.
pub mod java;
/// JavaScript language support.
pub mod javascript;
/// Kotlin language support.
pub mod kotlin;
/// Lua language support.
pub mod lua;
/// OCaml language support.
pub mod ocaml;
/// PHP language support.
pub mod php;
/// Python language support.
pub mod python;
/// Ruby language support.
pub mod ruby;
/// Rust language support.
pub mod rust;
/// Scala language support.
pub mod scala;
/// Swift language support.
pub mod swift;
/// TypeScript language support.
pub mod typescript;
/// Zsh shell language support.
pub mod zsh;

/// Helpers for implementing language-specific node rewrite passes.
pub mod rewrite;

mod bash_function_lowering;
mod c_function_lowering;
mod c_layout;
pub(crate) mod closed_sum_lowering;
mod cpp_function_lowering;
mod cpp_layout;
mod csharp_constraints;
mod csharp_function_lowering;
mod csharp_layout;
mod dart_function_lowering;
mod dart_layout;
pub(crate) mod field_lowering;
mod function_lowering;
mod go_function_lowering;
mod go_layout;
mod haskell_function_lowering;
mod import_validation;
mod java_function_lowering;
mod java_layout;
mod javascript_function_lowering;
mod javascript_layout;
mod kotlin_function_lowering;
mod kotlin_layout;
pub(crate) mod layout;
mod lua_function_lowering;
mod lua_layout;
mod ocaml_function_lowering;
mod ocaml_layout;
mod php_function_lowering;
mod php_layout;
pub(crate) mod property_lowering;
mod python_function_lowering;
mod python_layout;
mod ruby_function_lowering;
mod ruby_layout;
mod rust_function_lowering;
mod rust_layout;
mod scala_function_lowering;
mod scala_layout;
mod shell_layout;
mod swift_function_lowering;
mod swift_layout;
pub(crate) mod type_lowering;
pub(crate) mod type_members_validation;
pub(crate) mod type_name_lowering;
mod typescript_function_lowering;
mod typescript_layout;
pub(crate) mod validation;
pub(crate) mod variant_lowering;
mod zsh_function_lowering;

use crate::code_block::CodeBlock;
use crate::code_node::BlockIntent;
use crate::error::SigilStitchError;
use crate::import::ImportGroup;
use crate::lang::capability::{
    FunctionBodyPolicy, FunctionCapability, FunctionContext, FunctionForm, LanguageCapabilities,
};
pub use crate::spec::closed_sum_spec::{
    ClosedSumCaseIntent, ClosedSumIntent, ValidatedClosedSum, ValidatedClosedSumCase,
};
pub use crate::spec::enum_variant_spec::{ValidatedVariants, VariantIntent};
pub use crate::spec::field_spec::{FieldSequenceIntent, ValidatedFields};
pub use crate::spec::fun_spec::{FunctionIntent, ValidatedFunction};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};
use crate::spec::parameter_spec::ParameterSpec;
pub use crate::spec::property_spec::{PropertyIntent, ValidatedProperty};
pub use crate::spec::type_members_intent::TypeMembersIntent;
pub use crate::spec::type_spec::{TypeIntent, ValidatedType};
use crate::spec::where_spec::WhereConstraint;
use crate::type_name::TypeName;

/// Width behavior for a rendered comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CommentLayout {
    /// The comment participates in normal width-aware rendering.
    WidthAware,
    /// Preserve the comment line without using its text to trigger wrapping.
    WidthOpaque,
}

/// Narrow trait for `CodeRenderer` and `TypeName` rendering.
///
/// Implementors must provide only:
/// - [`file_extension`](Self::file_extension)
/// - [`line_comment_prefix`](Self::line_comment_prefix)
///
/// Override renderer events for target-specific punctuation and indentation.
/// Implement [`Self::lower_type_name`] to support non-terminal type expressions.
pub trait RendererLang: std::fmt::Debug + 'static {
    /// File extension for this language (e.g., "ts", "go", "rs").
    fn file_extension(&self) -> &str;

    /// Render a string literal with language-appropriate quoting and escaping.
    ///
    /// Default: double-quote escaping (`\\`, `\"`, `\n`, `\t`, `\r`, `\0`).
    /// Built-in adapters override this whenever the target language has
    /// different quoting, interpolation, or escape rules.
    fn render_string_literal(&self, s: &str) -> String {
        escape_double_quoted_string(s, "\\0")
    }

    /// Render a verbatim string literal with minimal escaping.
    ///
    /// Only escapes characters that would structurally break the string delimiter,
    /// preserving interpolation sigils (`$`, `` ` ``, `{`, etc.) as-is.
    /// For languages without string interpolation, falls back to full escaping.
    ///
    /// Default: delegates to [`render_string_literal`](Self::render_string_literal).
    fn render_verbatim_string(&self, s: &str) -> String {
        self.render_string_literal(s)
    }

    /// Single-line comment prefix (e.g., "//", "#").
    fn line_comment_prefix(&self) -> &str;

    /// Suffix appended after a single-line comment.
    ///
    /// Default: `""` (no suffix — most languages use line comments like `//`).
    /// OCaml overrides to `" *)"` to close `(* comment *)` block comments.
    fn line_comment_suffix(&self) -> &str {
        ""
    }

    /// Select whether a comment participates in width-aware rendering.
    ///
    /// The default treats comment text as ordinary structured output. Target
    /// adapters may classify grammar-specific directives without exposing that
    /// classification to the shared renderer.
    fn comment_layout(&self, _text: &str) -> CommentLayout {
        CommentLayout::WidthAware
    }

    /// Render an attribute / annotation with language-specific syntax.
    ///
    /// Default: `"@{text}"` (Java/Python/Kotlin/TypeScript decorator style).
    /// Override for Rust (`#[text]`), C++ (`[[text]]`), C# (`[text]`), etc.
    fn render_attribute(&self, text: &str) -> String {
        format!("@{text}")
    }

    /// Reserved words that need escaping.
    fn reserved_words(&self) -> &[&str] {
        &[]
    }

    /// Escape a name if it collides with a reserved word.
    /// Default: append underscore.
    fn escape_reserved(&self, name: &str) -> String {
        if self.reserved_words().contains(&name) {
            format!("{name}_")
        } else {
            name.to_string()
        }
    }

    /// Exact single-line indentation bytes used by the final renderer.
    ///
    /// Defaults to two spaces. Values containing `\n` are rejected with
    /// [`crate::error::RenderError::InvalidIndentUnit`] at file and block
    /// rendering entry points.
    fn indent_unit(&self) -> &str {
        "  "
    }

    /// Render the complete suffix for a statement boundary.
    fn render_statement_end(&self) -> Result<&str, SigilStitchError> {
        Ok(";")
    }

    /// Render the complete block-opening suffix after the condition.
    fn render_block_open(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<&str, SigilStitchError> {
        Ok(" {")
    }

    /// Render the complete block closer.
    fn render_block_close(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<&str, SigilStitchError> {
        Ok("}")
    }

    /// Render the outgoing closer and connector whitespace for a branch.
    /// The incoming branch source and opener remain separate renderer events.
    fn render_branch_transition(
        &self,
        intent: BlockIntent,
        condition: &str,
    ) -> Result<String, SigilStitchError> {
        let close = self.render_block_close(intent, condition)?;
        if close.is_empty() {
            Ok(String::new())
        } else {
            Ok(format!("{close} "))
        }
    }

    /// Rewrite one source tree before floating-value lowering, type-name
    /// lowering, and rendering, failing closed if normalization cannot
    /// complete.
    ///
    /// Source preparation calls this hook once on a copy of each owned source
    /// block. The default is a no-op. Use
    /// [`rewrite::try_walk_nodes_mut`] (or [`rewrite::walk_nodes_mut`]) to
    /// recurse through nested blocks, layout capsules, and sequences when
    /// needed; the core does not call this hook again for those children.
    ///
    /// Returning `Err(...)` stops preparation immediately before post-rewrite
    /// structural validation, floating-value lowering, type-name lowering,
    /// import collection, and rendering, leaving the caller's original
    /// [`CodeBlock`] untouched. On `Ok(())`, the complete rewritten tree is
    /// validated before continuing. Floating-value-lowering output,
    /// type-name-lowering output, and raw import metadata are not rewritten.
    fn try_rewrite_nodes(
        &self,
        _nodes: &mut Vec<crate::code_node::CodeNode>,
    ) -> Result<(), SigilStitchError> {
        Ok(())
    }

    /// Lower one complete semantic type reference into target-associated
    /// structured source before import collection and final rendering.
    ///
    /// The default accepts only terminal references. Adapters must supply
    /// their own grammar for qualified names and compound expressions.
    fn lower_type_name(&self, type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
        if crate::type_name_lowering::validation::is_terminal_type(type_name) {
            return Ok(crate::type_name_lowering::structure::terminal(type_name));
        }
        Err(crate::error::SourcePreparationError::UnsupportedTypeName {
            language: self.file_extension().to_owned(),
            context: "root".to_owned(),
            reason: "the default type lowerer accepts only terminal references".to_owned(),
        }
        .into())
    }

    /// Construct one bit-exact machine floating value as structured source.
    ///
    /// The result belongs to this target and must preserve the requested format
    /// and every bit, including signed zeros and NaN encodings. Keep type
    /// references structured and propagate construction errors. This operation
    /// does not select a byte-array fallback, quantize, or perform arithmetic.
    /// The provided default rejects the request, including for unchanged external
    /// adapters. Source preparation calls this hook for a structured
    /// [`crate::code_node::CodeNode::FloatValue`]. Introduced type references
    /// follow ordinary lowering before import collection. The result must contain
    /// source content, not only layout, and must not contain another unresolved
    /// floating value; callers interpolate values directly through `%L` or macro `$L`.
    fn lower_float_value(
        &self,
        value: &crate::float_value::FloatValue,
    ) -> Result<CodeBlock, SigilStitchError> {
        Err(SigilStitchError::SourcePreparation {
            source: crate::error::SourcePreparationError::UnsupportedFloatValue {
                language: self.file_extension().to_string(),
                value: *value,
                reason: "bit-exact floating-value construction is not implemented by this adapter"
                    .to_string(),
            },
        })
    }

    /// Qualify a resolved import reference while retaining its original name.
    ///
    /// The default uses the name selected by import resolution as-is.
    fn qualify_import_reference(
        &self,
        _module: &str,
        _original_name: &str,
        resolved_name: &str,
    ) -> String {
        resolved_name.to_string()
    }
}

/// Full language trait for spec-level code generation.
///
/// Extends [`RendererLang`] with the additional methods needed by the spec
/// layer (`FunSpec`, `TypeSpec`, `FieldSpec`, etc.) and `FileSpec` (imports).
///
/// Implement this when you need full `FileSpec`-level generation including
/// functions, types, fields, and imports. For basic `CodeBlock` rendering,
/// only [`RendererLang`] is required.
///
/// # Implementing complete type lowering
///
/// ```
/// use sigil_stitch::code_block::CodeBlock;
/// use sigil_stitch::error::SigilStitchError;
/// use sigil_stitch::lang::capability::{
///     LanguageCapabilities, TypeKindCapabilityProfile,
/// };
/// use sigil_stitch::lang::{CodeLang, RendererLang, ValidatedType};
/// use sigil_stitch::spec::file_spec::FileSpec;
/// use sigil_stitch::spec::modifiers::TypeKind;
/// use sigil_stitch::spec::type_spec::TypeSpec;
/// use sigil_stitch::type_name::TypeName;
///
/// #[derive(Debug)]
/// struct ExampleLang;
///
/// impl RendererLang for ExampleLang {
///     fn file_extension(&self) -> &str { "example" }
///     fn line_comment_prefix(&self) -> &str { "//" }
/// }
///
/// const TYPES: &[TypeKindCapabilityProfile<'_>] =
///     &[TypeKindCapabilityProfile::new(TypeKind::TypeAlias, &[], &[])];
///
/// impl CodeLang for ExampleLang {
///     fn capabilities(&self) -> LanguageCapabilities<'_> {
///         LanguageCapabilities::strict().with_types(TYPES)
///     }
///
///     fn lower_type(
///         &self,
///         type_: ValidatedType<'_>,
///     ) -> Result<Vec<CodeBlock>, SigilStitchError> {
///         let target = type_.target_type().expect("validated alias target").clone();
///         Ok(vec![CodeBlock::of(
///             &format!("type {} = %T", type_.name()),
///             target,
///         )?])
///     }
/// }
///
/// let wrapped = TypeSpec::builder("Wrapped", TypeKind::TypeAlias)
///     .extends(TypeName::primitive("String"))
///     .build()?;
/// let output = FileSpec::builder_with("wrapped.example", ExampleLang)
///     .add_type(wrapped)
///     .build()?
///     .render(80)?;
/// assert!(output.contains("type Wrapped = String"));
/// # Ok::<(), SigilStitchError>(())
/// ```
pub trait CodeLang: RendererLang {
    /// Default alias-conflict policy selected by this language.
    ///
    /// An explicit caller resolver takes precedence over this borrowed policy.
    fn default_import_alias_resolver(&self) -> &dyn crate::import::ImportAliasConflictResolver {
        &crate::import::ModulePrefixImportAliasResolver
    }

    // ── Capability contract ───────────────────────────────────────────

    /// Declare which spec constructs this language supports.
    ///
    /// Built-ins return strict local matrices. The permissive default does
    /// not supply any declaration grammar.
    fn capabilities(&self) -> LanguageCapabilities<'_> {
        LanguageCapabilities::permissive()
    }

    /// Validate a complete resolved import group against target-local alias
    /// grammar and supported import forms before any source text is emitted.
    fn validate_resolved_imports(&self, imports: &ImportGroup) -> Result<(), SigilStitchError> {
        for entry in imports.entries() {
            if entry.is_side_effect || entry.is_wildcard {
                continue;
            }
            let binding = entry.resolved_name();
            if binding.trim().is_empty() || binding.chars().any(char::is_control) {
                return Err(crate::error::ImportError::InvalidResolvedImports {
                    language: self.file_extension().to_string(),
                    reason: "a local import binding is blank or contains a control character"
                        .to_string(),
                }
                .into());
            }
        }
        Ok(())
    }

    /// Apply target-specific validation to one complete type declaration.
    ///
    /// Intrinsic shape and capability validation run before this hook. An
    /// override adds identifier, visibility, inheritance, constructor, kind,
    /// constraint, annotation, empty-body, and opaque-member rules owned by
    /// the target grammar.
    fn validate_type(&self, _type_: TypeIntent<'_>) -> Result<(), SigilStitchError> {
        Ok(())
    }

    /// Collect target-specific type-declaration failures.
    fn collect_type_validation_errors(
        &self,
        type_: TypeIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        if let Err(error) = self.validate_type(type_) {
            errors.push(error);
        }
    }

    /// Apply target-specific validation to one complete ClosedSum declaration.
    fn validate_closed_sum(
        &self,
        _closed_sum: ClosedSumIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        Ok(())
    }

    /// Collect target-specific ClosedSum validation failures.
    fn collect_closed_sum_validation_errors(
        &self,
        closed_sum: ClosedSumIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        if let Err(error) = self.validate_closed_sum(closed_sum) {
            errors.push(error);
        }
    }

    /// Lower one fully validated type declaration into structured output.
    ///
    /// Implementations must return one or more non-empty blocks. The default
    /// rejects the declaration even when capability validation is permissive.
    fn lower_type(&self, type_: ValidatedType<'_>) -> Result<Vec<CodeBlock>, SigilStitchError> {
        Err(crate::error::TypeDeclarationError::MissingTypeLowerer {
            language: self.file_extension().to_string(),
            kind: type_.kind(),
            type_name: type_.name().to_string(),
        }
        .into())
    }

    /// Lower one fully validated ClosedSum declaration into structured output.
    ///
    /// The default fails closed. A language must override this seam when it
    /// advertises ClosedSum support; its grammar remains language-owned.
    fn lower_closed_sum(
        &self,
        closed_sum: ValidatedClosedSum<'_>,
    ) -> Result<Vec<CodeBlock>, SigilStitchError> {
        Err(SigilStitchError::ClosedSum {
            source: crate::error::ClosedSumError::MissingClosedSumLowerer {
                language: self.file_extension().to_string(),
                type_name: closed_sum.name().to_string(),
            },
        })
    }

    /// Semantic capability represented by the legacy `is_abstract` modifier.
    ///
    /// Most languages use [`FunctionCapability::AbstractMethod`]. C++ uses
    /// [`FunctionCapability::VirtualMethod`] to preserve the established
    /// virtual-only behavior of `is_abstract`.
    fn abstract_modifier_capability(&self) -> FunctionCapability {
        FunctionCapability::AbstractMethod
    }

    /// Classify the declaration form used for capability validation.
    ///
    /// The default distinguishes ordinary functions from declarations marked
    /// as constructors. `FunSpec` and `TypeSpec` apply implicit naming rules in
    /// member context before calling this classifier. C++ additionally
    /// recognizes its established `~Type` destructor naming convention.
    fn function_form(&self, _name: &str, is_constructor: bool) -> FunctionForm {
        if is_constructor {
            FunctionForm::Constructor
        } else {
            FunctionForm::Function
        }
    }

    /// Whether a name identifies a constructor without an explicit marker.
    ///
    /// `declaring_type` is available for declarations owned by a
    /// [`TypeSpec`](crate::spec::type_spec::TypeSpec) and absent for direct
    /// [`FunSpec`](crate::spec::fun_spec::FunSpec) emission. Languages with
    /// fixed names such as `constructor` or `init` can recognize both contexts;
    /// languages whose constructors repeat the declaring type require the owner.
    fn constructor_name_matches(&self, _name: &str, _declaring_type: Option<&str>) -> bool {
        false
    }

    /// Whether a static member with a constructor-shaped name is still a
    /// constructor declaration.
    ///
    /// This defaults to the ordinary constructor naming rule because most
    /// languages reject static constructors through the capability matrix.
    /// Languages where the same spelling is a valid ordinary static method
    /// override this hook.
    fn static_constructor_name_matches(&self, name: &str, declaring_type: Option<&str>) -> bool {
        self.constructor_name_matches(name, declaring_type)
    }

    /// Whether an owner-named declaration with an explicit return type is an
    /// ordinary function instead of a malformed constructor.
    ///
    /// Most languages reserve the owner name for constructors. Java overrides
    /// this because a return type disambiguates a same-named method.
    fn constructor_name_with_return_type_is_function(&self) -> bool {
        false
    }

    /// Whether an explicitly marked constructor has a valid name in its type.
    ///
    /// `declaring_type` is present for declarations owned by a `TypeSpec` and
    /// absent for direct `FunSpec` validation. The compatibility default
    /// accepts any name. Built-in languages with fixed or owner-derived
    /// constructor names override this hook.
    fn constructor_name_is_valid(&self, _name: &str, _declaring_type: Option<&str>) -> bool {
        true
    }

    /// Declaration context used for members of one language-level type kind.
    ///
    /// Interfaces and traits are contracts by default. Languages that render a
    /// nominal kind with concrete member semantics can override this mapping;
    /// PHP traits, for example, allow bodyful and non-public methods.
    fn type_member_declaration_context(&self, kind: TypeKind) -> DeclarationContext {
        match kind {
            TypeKind::Interface | TypeKind::Trait => DeclarationContext::InterfaceMember,
            TypeKind::Class
            | TypeKind::Struct
            | TypeKind::Enum
            | TypeKind::TypeAlias
            | TypeKind::Newtype => DeclarationContext::Member,
        }
    }

    /// Whether the complete parameter list satisfies this language's typing
    /// rules when a profile requires [`FunctionCapability::TypedParameters`].
    ///
    /// The default requires every parameter to carry a type. Rust overrides
    /// this for receiver spellings such as `&self`, while Go permits a run of
    /// names to share the following parameter's type.
    fn function_parameters_are_typed(
        &self,
        parameters: &[ParameterSpec],
        _context: FunctionContext,
        _form: FunctionForm,
    ) -> bool {
        parameters
            .iter()
            .all(|parameter| !parameter.param_type().is_empty())
    }

    /// Body policy after accounting for declaration modifiers.
    ///
    /// The default uses the static capability profile. Languages whose body
    /// requirements depend on a modifier can refine it here; Java uses this
    /// for static interface methods.
    fn function_body_policy(
        &self,
        context: FunctionContext,
        form: FunctionForm,
        _is_static: bool,
    ) -> FunctionBodyPolicy {
        self.capabilities().function_body_policy(context, form)
    }

    /// Modifier-aware parameter limit for one function profile.
    ///
    /// The default uses the static capability profile. Languages with limits
    /// that depend on a modifier can refine it here; C# uses this for
    /// parameterless static constructors.
    fn maximum_function_parameters(
        &self,
        context: FunctionContext,
        form: FunctionForm,
        _is_static: bool,
    ) -> Option<usize> {
        self.capabilities()
            .maximum_function_parameters(context, form)
    }

    /// Whether a function profile accepts the selected visibility.
    ///
    /// The default accepts only inherited visibility. Languages that can
    /// preserve explicit visibility opt in to the forms and contexts they own.
    fn function_visibility_is_valid(
        &self,
        _context: FunctionContext,
        _form: FunctionForm,
        _is_static: bool,
        visibility: Visibility,
    ) -> bool {
        visibility == Visibility::Inherited
    }

    /// Whether required parameters must precede every defaulted parameter.
    fn function_parameters_require_trailing_defaults(
        &self,
        _context: FunctionContext,
        _form: FunctionForm,
    ) -> bool {
        false
    }

    /// Validate that function type constraints are representable by this
    /// language.
    ///
    /// The default is deliberately syntax-independent. Languages that lower
    /// constraints onto declared type parameters opt into the policy-free
    /// structural validator; languages with another semantic constraint model
    /// validate the complete set locally.
    fn validate_function_type_constraints(
        &self,
        _function_name: &str,
        _type_params: &[crate::spec::where_spec::GenericParamView<'_>],
        _constraints: &[WhereConstraint],
    ) -> Result<(), SigilStitchError> {
        Ok(())
    }

    /// Whether any explicit function type information must form a complete
    /// typed declaration.
    ///
    /// Haskell uses this to reject partial type signatures assembled from a
    /// return type, parameter types, type parameters, or constraints.
    fn requires_complete_function_type_information(
        &self,
        _context: FunctionContext,
        _form: FunctionForm,
    ) -> bool {
        false
    }

    /// Apply additional target-specific validation to one classified function.
    ///
    /// `FunSpec` always applies the semantic capability matrix and shared
    /// validation hooks against this same adapter before calling this method.
    /// An override can only add target-local checks; sigil-stitch constructs
    /// the `ValidatedFunction` wrapper after both phases succeed.
    fn validate_function(&self, _function: FunctionIntent<'_>) -> Result<(), SigilStitchError> {
        Ok(())
    }

    /// Lower one fully validated function declaration into structured output.
    ///
    /// Every adapter must override this complete seam or receives
    /// [`crate::error::FunctionLoweringError::MissingFunctionLowerer`], including adapters with
    /// permissive validation profiles. New
    /// language-specific grammar belongs here, not in another placement or
    /// keyword hook interpreted by `FunSpec`.
    fn lower_function(
        &self,
        function: ValidatedFunction<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        Err(SigilStitchError::FunctionLowering {
            source: crate::error::FunctionLoweringError::MissingFunctionLowerer {
                language: self.file_extension().to_string(),
                function_name: function.name().to_string(),
                context: function.function_context(),
                form: function.form(),
            },
        })
    }

    /// Apply additional target-specific validation to one complete field sequence.
    ///
    /// Crate-owned modifier, duplicate-name, context, supported-capability, and
    /// required-capability checks run first. An override can only add local
    /// rules such as visibility, annotation-form, tag, or identifier checks.
    fn validate_fields(&self, _fields: FieldSequenceIntent<'_>) -> Result<(), SigilStitchError> {
        Ok(())
    }

    /// Collect target-specific failures for one complete field sequence.
    ///
    /// The default preserves adapters that implement [`CodeLang::validate_fields`]
    /// by appending its single result. Built-ins may override this to retain
    /// independent sibling failures during file validation.
    fn collect_field_validation_errors(
        &self,
        fields: FieldSequenceIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        if let Err(error) = self.validate_fields(fields) {
            errors.push(error);
        }
    }

    /// Lower one fully validated field sequence into structured output.
    ///
    /// The default rejects all field contexts.
    fn lower_fields(&self, fields: ValidatedFields<'_>) -> Result<CodeBlock, SigilStitchError> {
        Err(crate::error::FieldLoweringError::UnsupportedFieldContext {
            language: self.file_extension().to_string(),
            context: fields.context(),
            owner_name: fields.owner_name().map(str::to_owned),
        }
        .into())
    }

    /// Apply additional target-specific validation to one computed property.
    ///
    /// Intrinsic and capability validation run against this same adapter first.
    /// An override can add identifier, visibility, accessor-combination, and
    /// other target-local checks before sigil-stitch constructs the
    /// `ValidatedProperty` wrapper.
    fn validate_property(&self, _property: PropertyIntent<'_>) -> Result<(), SigilStitchError> {
        Ok(())
    }

    /// Collect target-specific failures for one computed property.
    ///
    /// The default preserves adapters that implement
    /// [`CodeLang::validate_property`] by appending its single result.
    fn collect_property_validation_errors(
        &self,
        property: PropertyIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        if let Err(error) = self.validate_property(property) {
            errors.push(error);
        }
    }

    /// Lower one fully validated property into structured output.
    ///
    /// The default rejects all property contexts.
    fn lower_property(
        &self,
        property: ValidatedProperty<'_>,
    ) -> Result<Vec<CodeBlock>, SigilStitchError> {
        Err(
            crate::error::PropertyLoweringError::UnsupportedPropertyContext {
                language: self.file_extension().to_owned(),
                context: property.context(),
                property_name: property.property().name().to_owned(),
                owner_name: property.owner_name().map(str::to_owned),
            }
            .into(),
        )
    }

    /// Apply target-specific validation to relationships among one type's members.
    ///
    /// Per-family validation has already run. This validation-only seam is for
    /// owner-wide rules such as target-derived collisions among fields,
    /// properties, and explicit methods. It does not participate in lowering.
    fn validate_type_members(
        &self,
        _members: TypeMembersIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        Ok(())
    }

    /// Collect target-specific owner-wide member failures.
    ///
    /// The default preserves adapters that implement
    /// [`CodeLang::validate_type_members`] by appending its single result.
    fn collect_type_members_validation_errors(
        &self,
        members: TypeMembersIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        if let Err(error) = self.validate_type_members(members) {
            errors.push(error);
        }
    }

    /// Apply additional target-specific validation to one owner-aware variant sequence.
    ///
    /// Intrinsic and capability validation run against this same adapter before
    /// lowering. During file-level aggregation this hook may still receive a
    /// sequence whose independent sibling produced an earlier error. Overrides
    /// must therefore inspect only the intent they understand and add
    /// target-local checks.
    fn validate_variants(&self, _variants: VariantIntent<'_>) -> Result<(), SigilStitchError> {
        Ok(())
    }

    /// Collect target-specific validation failures for one variant sequence.
    ///
    /// The default preserves adapters that implement [`CodeLang::validate_variants`]
    /// by appending its single result. Built-in adapters with independent
    /// per-variant checks override this hook so file validation can report safe
    /// sibling failures together.
    fn collect_variant_validation_errors(
        &self,
        variants: VariantIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        if let Err(error) = self.validate_variants(variants) {
            errors.push(error);
        }
    }

    /// Lower one fully validated, owner-aware variant sequence.
    ///
    /// The default rejects all variant owners.
    fn lower_variants(
        &self,
        variants: ValidatedVariants<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        Err(
            crate::error::VariantLoweringError::UnsupportedVariantOwner {
                language: self.file_extension().to_owned(),
                type_name: variants.owner_name().to_owned(),
                owner_kind: variants.owner_kind(),
            }
            .into(),
        )
    }

    // ── Spec-layer methods — used by FunSpec, TypeSpec, FieldSpec, etc. ───

    /// Render an import group to a string.
    ///
    /// Default: `""` (no import system).
    fn render_imports(&self, _imports: &ImportGroup) -> String {
        String::new()
    }

    /// Render an import group with the file's target width available.
    ///
    /// The default delegates to the existing width-independent hook so other
    /// languages keep their established import text and ordering. Languages
    /// whose import grammar has width-aware layout may override this hook.
    fn render_imports_with_width(&self, imports: &ImportGroup, _width: usize) -> String {
        self.render_imports(imports)
    }

    /// Separator inserted between complete top-level member blocks during
    /// file assembly. The default preserves the existing one-newline gap.
    fn top_level_member_separator(&self) -> &str {
        "\n"
    }

    /// Separator appended after the common newline when a file has no members.
    ///
    /// The default preserves the historical file assembly behavior. Python
    /// overrides this to append nothing, keeping one final newline to match
    /// Ruff's import-only module layout.
    fn import_only_file_suffix(&self) -> &str {
        "\n"
    }

    /// Whether file assembly should collapse trailing blank lines to one final
    /// newline. The default preserves existing file output behavior.
    fn trim_trailing_blank_lines(&self) -> bool {
        false
    }

    /// Render a doc comment block.
    ///
    /// Default: wraps each line with `line_comment_prefix()` and
    /// `line_comment_suffix()`.
    fn render_doc_comment(&self, lines: &[&str]) -> String {
        let prefix = self.line_comment_prefix();
        let suffix = self.line_comment_suffix();
        lines
            .iter()
            .map(|line| {
                if line.is_empty() {
                    format!("{prefix}{suffix}")
                } else {
                    format!("{prefix} {line}{suffix}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Render a visibility modifier for the given declaration context.
    ///
    /// Default: `""` (no visibility modifiers).
    fn render_visibility(
        &self,
        _vis: crate::spec::modifiers::Visibility,
        _ctx: crate::spec::modifiers::DeclarationContext,
    ) -> &str {
        ""
    }

    /// Escape a field/property name. Languages where property names never
    /// conflict with reserved words (e.g. TypeScript) can return the name as-is.
    fn escape_field_name(&self, name: &str) -> String {
        self.escape_reserved(name)
    }
}

pub(crate) fn escape_double_quoted_string(s: &str, nul_escape: &str) -> String {
    let mut escaped = String::with_capacity(s.len() + 2);
    escaped.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' => escaped.push_str("\\n"),
            '\t' => escaped.push_str("\\t"),
            '\r' => escaped.push_str("\\r"),
            '\0' => escaped.push_str(nul_escape),
            _ => escaped.push(ch),
        }
    }
    escaped.push('"');
    escaped
}

/// Create a default `CodeLang` implementation from a file extension.
///
/// Returns `None` if the extension is not recognized.
pub fn lang_from_extension(ext: &str) -> Option<Box<dyn CodeLang>> {
    match ext {
        "ts" | "tsx" => Some(Box::new(typescript::TypeScript::default())),
        "js" | "jsx" | "mjs" | "cjs" => Some(Box::new(javascript::JavaScript::default())),
        "rs" => Some(Box::new(rust::Rust::default())),
        "go" => Some(Box::new(go::Go::default())),
        "py" | "pyi" => Some(Box::new(python::Python::default())),
        "java" => Some(Box::new(java::Java::default())),
        "kt" | "kts" => Some(Box::new(kotlin::Kotlin::default())),
        "swift" => Some(Box::new(swift::Swift::default())),
        "dart" => Some(Box::new(dart::Dart::default())),
        "scala" | "sc" => Some(Box::new(scala::Scala::default())),
        "hs" => Some(Box::new(haskell::Haskell::default())),
        "ml" | "mli" => Some(Box::new(ocaml::OCaml::default())),
        "c" | "h" => Some(Box::new(c::C::default())),
        "cpp" | "cxx" | "cc" | "hpp" | "hxx" => Some(Box::new(cpp::Cpp::default())),
        "cs" => Some(Box::new(csharp::CSharp::default())),
        "lua" => Some(Box::new(lua::Lua::default())),
        "sh" | "bash" => Some(Box::new(bash::Bash::default())),
        "zsh" => Some(Box::new(zsh::Zsh::default())),
        "php" => Some(Box::new(php::Php::default())),
        "rb" => Some(Box::new(ruby::Ruby::default())),
        _ => None,
    }
}
