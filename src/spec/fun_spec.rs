//! Function/method specification.

use crate::code_block::CodeBlock;
use crate::error::{FunctionLoweringError, SigilStitchError};
use crate::lang::CodeLang;
use crate::lang::capability::{
    FunctionBodyPolicy, FunctionCapability, FunctionContext, FunctionForm,
};
use crate::spec::annotation_spec::AnnotationSpec;
use crate::spec::modifiers::{DeclarationContext, Modifiers, Visibility};
use crate::spec::parameter_spec::ParameterSpec;
#[expect(
    deprecated,
    reason = "re-export or import released compatibility inputs"
)]
use crate::spec::where_spec::{
    GenericParamEntry, GenericParamIter, GenericParamSpec, TypeParamSpec, WhereConstraint,
};
use crate::type_name::TypeName;

/// How function parameter lists are formatted.
#[deprecated(note = "legacy 0.6.8 function grammar; implement CodeLang::lower_function instead")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamListStyle {
    /// All params in a single `(name: T, name: T)` list (most languages).
    Tupled,
    /// Each param gets its own wrapper: `(name : T) (name : T)` (OCaml).
    Curried,
}

/// How function signatures are rendered.
#[deprecated(note = "legacy 0.6.8 function grammar; implement CodeLang::lower_function instead")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FunctionSignatureStyle {
    /// Single line: `fn add(x: Int, y: Int) -> Int {` (most languages).
    Merged,
    /// Separate type signature + definition (Haskell):
    /// ```text
    /// add :: Int -> Int -> Int
    /// add x y =
    /// ```
    Split,
}

/// A function or method specification.
///
/// `FunSpec` models a function declaration with parameters, ordered return slots,
/// declared exception types, body, modifiers (visibility, async, static, abstract,
/// constructor), type parameters, annotations, and doc comments. It emits a
/// language-appropriate `CodeBlock` via
/// [`FunSpec::emit()`].
///
/// Use [`FunSpec::builder()`] to construct. Add to a [`FileSpec`](crate::spec::file_spec::FileSpec)
/// with `add_function()` or to a [`TypeSpec`](crate::spec::type_spec::TypeSpec)
/// with `add_method()`.
///
/// # Examples
///
/// ```
/// use sigil_stitch::prelude::*;
/// use sigil_stitch::lang::typescript::TypeScript;
///
/// let body = CodeBlock::of("return this.name", ()).unwrap();
///
/// let fun = FunSpec::builder("getName")
///     .returns(vec![TypeName::primitive("string")])
///     .body(body)
///     .build().unwrap();
/// ```
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FunSpec {
    pub(crate) name: String,
    pub(crate) params: Vec<ParameterSpec>,
    pub(crate) returns: Option<Vec<TypeName>>,
    pub(crate) body: Option<CodeBlock>,
    pub(crate) modifiers: Modifiers,
    pub(crate) doc: Vec<String>,
    #[serde(default)]
    pub(crate) generic_entries: Vec<GenericParamEntry>,
    pub(crate) annotations: Vec<CodeBlock>,
    pub(crate) annotation_specs: Vec<AnnotationSpec>,
    /// Receiver parameter (e.g., Go: `func (s *Server) Handle()`).
    pub(crate) receiver: Option<ParameterSpec>,
    /// Suffixes appended after the parameter list (e.g., C++: `const`, `override`, `= 0`).
    pub(crate) suffixes: Vec<String>,
    /// Exception types declared by the target language's function grammar.
    #[serde(default)]
    pub(crate) throws: Vec<TypeName>,
    /// Constructor delegation call (e.g., `super(arg1, arg2)` or `this(arg1)`).
    ///
    /// For body-style languages (TS, Java, Swift): emitted as the first
    /// statement in the constructor body.
    /// For signature-style languages (Kotlin, Dart, C++): emitted after the parameter list
    /// as ` : super(...)` / ` : this(...)`.
    pub(crate) delegation: Option<CodeBlock>,
    /// Where-clause constraints (e.g., Rust `where T: Clone + Send`).
    #[serde(default)]
    pub(crate) where_constraints: Vec<WhereConstraint>,
}

/// Read-only semantic function intent passed to a language for validation.
///
/// Values of this type can only be constructed by `FunSpec` after declaration
/// context and form classification. Language adapters validate whether the
/// complete intent is representable without requiring generic specs to inspect
/// target syntax.
#[derive(Debug, Clone, Copy)]
pub struct FunctionIntent<'a> {
    pub(crate) spec: &'a FunSpec,
    declaration_context: DeclarationContext,
    function_context: FunctionContext,
    form: FunctionForm,
    owner_name: Option<&'a str>,
}

impl<'a> FunctionIntent<'a> {
    fn new(
        spec: &'a FunSpec,
        declaration_context: DeclarationContext,
        function_context: FunctionContext,
        form: FunctionForm,
        owner_name: Option<&'a str>,
    ) -> Self {
        Self {
            spec,
            declaration_context,
            function_context,
            form,
            owner_name,
        }
    }

    /// Declaration name.
    pub fn name(self) -> &'a str {
        &self.spec.name
    }

    /// Declared parameters, excluding an optional receiver.
    pub fn parameters(self) -> &'a [ParameterSpec] {
        &self.spec.params
    }

    /// Explicit ordered return slots, when supplied.
    ///
    /// `None` leaves return information unspecified. An empty slice explicitly
    /// requests the target's native no-payload convention. A tuple is one slot.
    pub fn returns(self) -> Option<&'a [TypeName]> {
        self.spec.returns.as_deref()
    }

    /// Function body, when present.
    pub fn body(self) -> Option<&'a CodeBlock> {
        self.spec.body.as_ref()
    }

    /// Semantic declaration modifiers.
    pub fn modifiers(self) -> &'a Modifiers {
        &self.spec.modifiers
    }

    /// Documentation lines supplied by the caller.
    pub fn doc(self) -> &'a [String] {
        &self.spec.doc
    }

    /// Declared type parameters.
    pub(crate) fn type_params(self) -> Vec<crate::spec::where_spec::GenericParamView<'a>> {
        self.generic_params().collect()
    }

    /// Ordered modern and compatibility generic-parameter view.
    pub fn generic_params(
        self,
    ) -> impl Iterator<Item = crate::spec::where_spec::GenericParamView<'a>> {
        GenericParamIter::new(&self.spec.generic_entries)
    }

    /// Opaque annotation blocks supplied through the escape hatch.
    pub fn annotations(self) -> &'a [CodeBlock] {
        &self.spec.annotations
    }

    /// Structured annotation declarations.
    pub fn annotation_specs(self) -> &'a [AnnotationSpec] {
        &self.spec.annotation_specs
    }

    /// Explicit receiver, when the declaration uses receiver-method syntax.
    pub fn receiver(self) -> Option<&'a ParameterSpec> {
        self.spec.receiver.as_ref()
    }

    /// Opaque suffix escape hatches supplied by the caller.
    pub fn suffixes(self) -> &'a [String] {
        &self.spec.suffixes
    }

    /// Declared exception types, in source order.
    pub fn throws(self) -> &'a [TypeName] {
        &self.spec.throws
    }

    /// Constructor delegation expression, when present.
    pub fn delegation(self) -> Option<&'a CodeBlock> {
        self.spec.delegation.as_ref()
    }

    /// Semantic where constraints.
    pub fn where_constraints(self) -> &'a [WhereConstraint] {
        &self.spec.where_constraints
    }

    /// Declaration location selected by the owning spec.
    pub fn declaration_context(self) -> DeclarationContext {
        self.declaration_context
    }

    /// Capability-validation context selected for this declaration.
    pub fn function_context(self) -> FunctionContext {
        self.function_context
    }

    /// Validated semantic function form.
    pub fn form(self) -> FunctionForm {
        self.form
    }

    /// Name of the owning type for a member classified by `TypeSpec`.
    pub fn owner_name(self) -> Option<&'a str> {
        self.owner_name
    }
}

/// Function intent whose intrinsic and target-specific validation succeeded.
///
/// Only sigil-stitch constructs this wrapper. Language lowerers therefore
/// receive the complete declaration through a valid-by-construction interface.
#[derive(Debug, Clone, Copy)]
pub struct ValidatedFunction<'a> {
    intent: FunctionIntent<'a>,
}

impl<'a> ValidatedFunction<'a> {
    pub(crate) fn new(intent: FunctionIntent<'a>) -> Self {
        Self { intent }
    }
}

impl<'a> std::ops::Deref for ValidatedFunction<'a> {
    type Target = FunctionIntent<'a>;

    fn deref(&self) -> &Self::Target {
        &self.intent
    }
}

impl FunSpec {
    /// Create a new builder for a function with the given name.
    pub fn builder(name: &str) -> FunSpecBuilder {
        FunSpecBuilder {
            name: name.to_string(),
            params: Vec::new(),
            returns: None,
            body: None,
            modifiers: Modifiers::default(),
            doc: Vec::new(),
            generic_entries: Vec::new(),
            annotations: Vec::new(),
            annotation_specs: Vec::new(),
            receiver: None,
            suffixes: Vec::new(),
            throws: Vec::new(),
            delegation: None,
            where_constraints: Vec::new(),
        }
    }

    /// Return the function name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Ordered modern and compatibility generic-parameter view.
    pub fn generic_params(
        &self,
    ) -> impl Iterator<Item = crate::spec::where_spec::GenericParamView<'_>> {
        GenericParamIter::new(&self.generic_entries)
    }

    /// Validate this function against the language function-capability matrix.
    pub fn validate(
        &self,
        lang: &dyn CodeLang,
        declaration_context: DeclarationContext,
    ) -> Result<(), SigilStitchError> {
        self.validate_classified(lang, declaration_context, None, true)
            .map(|_| ())
    }

    pub(crate) fn validate_top_level<'a>(
        &'a self,
        lang: &dyn CodeLang,
    ) -> Result<ValidatedFunction<'a>, SigilStitchError> {
        self.validate_classified(lang, DeclarationContext::TopLevel, None, true)
    }

    pub(crate) fn validate_in_type<'a>(
        &'a self,
        lang: &dyn CodeLang,
        declaration_context: DeclarationContext,
        owner_name: &'a str,
    ) -> Result<ValidatedFunction<'a>, SigilStitchError> {
        self.validate_classified(lang, declaration_context, Some(owner_name), false)
    }

    pub(crate) fn intent_in_type<'a>(
        &'a self,
        lang: &dyn CodeLang,
        declaration_context: DeclarationContext,
        owner_name: &'a str,
    ) -> Result<FunctionIntent<'a>, SigilStitchError> {
        self.classify_intent(lang, declaration_context, Some(owner_name), false)
    }

    fn validate_classified<'a>(
        &'a self,
        lang: &dyn CodeLang,
        declaration_context: DeclarationContext,
        owner_name: Option<&'a str>,
        allow_legacy_constructor: bool,
    ) -> Result<ValidatedFunction<'a>, SigilStitchError> {
        let intent = self.classify_intent(
            lang,
            declaration_context,
            owner_name,
            allow_legacy_constructor,
        )?;
        self.validate_intent_default(lang, intent)?;
        lang.validate_function(intent)?;
        Ok(ValidatedFunction::new(intent))
    }

    fn classify_intent<'a>(
        &'a self,
        lang: &dyn CodeLang,
        declaration_context: DeclarationContext,
        owner_name: Option<&'a str>,
        allow_legacy_constructor: bool,
    ) -> Result<FunctionIntent<'a>, SigilStitchError> {
        let capabilities = lang.capabilities();
        let permissive_validation = capabilities.function_validation_is_permissive();

        let context = match (declaration_context, self.receiver.is_some()) {
            (DeclarationContext::TopLevel, false) => FunctionContext::TopLevel,
            (DeclarationContext::TopLevel, true) => FunctionContext::ReceiverMethod,
            (DeclarationContext::Member, _) if permissive_validation => FunctionContext::Member,
            (DeclarationContext::InterfaceMember, _) if permissive_validation => {
                FunctionContext::InterfaceMember
            }
            (DeclarationContext::Member, false) => FunctionContext::Member,
            (DeclarationContext::InterfaceMember, false) => FunctionContext::InterfaceMember,
            (DeclarationContext::Member | DeclarationContext::InterfaceMember, true) => {
                return Err(FunctionLoweringError::InvalidFunctionPlacement {
                    function_name: self.name.clone(),
                    context: declaration_context,
                }
                .into());
            }
        };

        let infer_owner_constructor = owner_name.is_some_and(|owner_name| {
            !permissive_validation
                && !self.modifiers.is_constructor
                && capabilities.supports_function_form(context, FunctionForm::Constructor)
                && if self.modifiers.is_static {
                    lang.static_constructor_name_matches(&self.name, None)
                        || ((self.returns.is_none()
                            || !lang.constructor_name_with_return_type_is_function())
                            && lang.static_constructor_name_matches(&self.name, Some(owner_name)))
                } else {
                    lang.constructor_name_matches(&self.name, None)
                        || ((self.returns.is_none()
                            || !lang.constructor_name_with_return_type_is_function())
                            && lang.constructor_name_matches(&self.name, Some(owner_name)))
                }
        });
        let infer_direct_constructor = owner_name.is_none()
            && allow_legacy_constructor
            && (self.is_implicit_direct_constructor(lang, declaration_context)
                || self.is_legacy_direct_constructor(lang, declaration_context));
        let form = if infer_owner_constructor || infer_direct_constructor {
            FunctionForm::Constructor
        } else {
            lang.function_form(&self.name, self.modifiers.is_constructor)
        };

        Ok(FunctionIntent::new(
            self,
            declaration_context,
            context,
            form,
            owner_name,
        ))
    }

    pub(crate) fn validate_intent_default<L: CodeLang + ?Sized>(
        &self,
        lang: &L,
        intent: FunctionIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        for entry in &self.generic_entries {
            if let GenericParamEntry::Modern(parameter) = entry {
                parameter.validate()?;
            }
        }
        for (index, exception) in self.throws.iter().enumerate() {
            crate::type_name_lowering::validation::validate_type_name(
                exception,
                &crate::type_name_lowering::DiagnosticPath::root(&format!(
                    "function.{}.throws[{index}]",
                    self.name
                )),
            )?;
        }
        let capabilities = lang.capabilities();
        let permissive_validation = capabilities.function_validation_is_permissive();
        let language = lang.file_extension().to_string();
        if let Some(parameter) = self
            .receiver
            .iter()
            .chain(self.params.iter())
            .find(|parameter| {
                parameter.has_storage_annotations() || parameter.has_storage_visibility()
            })
        {
            return Err(FunctionLoweringError::InvalidFunctionTypeParameter {
                language,
                function_name: self.name.clone(),
                parameter_name: parameter.name.clone(),
                reason:
                    "storage metadata and visibility are valid only on promoted primary-constructor properties"
                        .to_string(),
            }.into());
        }
        let context = intent.function_context();
        let form = intent.form();
        if !permissive_validation
            && context == FunctionContext::ReceiverMethod
            && let Some(receiver) = &self.receiver
        {
            let mut invalid = Vec::new();
            if receiver.param_type.is_empty() {
                invalid.push(FunctionCapability::TypedParameters);
            }
            if receiver.default_value.is_some() {
                invalid.push(FunctionCapability::DefaultParameters);
            }
            if receiver.is_variadic {
                invalid.push(FunctionCapability::VariadicParameters);
            }
            if receiver.is_property || receiver.is_mutable_property {
                invalid.push(FunctionCapability::ConstructorProperties);
            }
            if !invalid.is_empty() {
                return Err(FunctionLoweringError::InvalidReceiverCapabilities {
                    function_name: self.name.clone(),
                    receiver_name: receiver.name.clone(),
                    capabilities: invalid,
                }
                .into());
            }
        }
        let mut type_parameter_names = std::collections::HashSet::new();
        for parameter in self.generic_params() {
            if !type_parameter_names.insert(parameter.name()) {
                return Err(FunctionLoweringError::DuplicateFunctionTypeParameterName {
                    function_name: self.name.clone(),
                    parameter_name: parameter.name().to_string(),
                }
                .into());
            }
        }

        if !permissive_validation {
            for constraint in &self.where_constraints {
                if constraint.subject().is_empty() || constraint.bounds().is_empty() {
                    return Err(FunctionLoweringError::InvalidFunctionTypeParameter {
                        language: language.clone(),
                        function_name: self.name.clone(),
                        parameter_name: format!("{:?}", constraint.subject()),
                        reason:
                            "where constraints require a non-empty subject and at least one bound"
                                .to_string(),
                    }
                    .into());
                }
                if constraint.bounds().iter().any(TypeName::is_empty) {
                    return Err(FunctionLoweringError::InvalidFunctionTypeParameter {
                        language: language.clone(),
                        function_name: self.name.clone(),
                        parameter_name: format!("{:?}", constraint.subject()),
                        reason: "where-constraint bounds must not contain an empty type"
                            .to_string(),
                    }
                    .into());
                }
            }
        }

        if !permissive_validation
            && form == FunctionForm::Constructor
            && !lang.constructor_name_is_valid(&self.name, intent.owner_name())
        {
            return Err(FunctionLoweringError::InvalidConstructorName {
                language: language.clone(),
                type_name: intent.owner_name().map(str::to_string),
                constructor_name: self.name.clone(),
            }
            .into());
        }

        if !permissive_validation
            && form == FunctionForm::Destructor
            && let Some(owner_name) = intent.owner_name()
            && self.name != format!("~{owner_name}")
        {
            return Err(FunctionLoweringError::InvalidDestructorName {
                language: language.clone(),
                type_name: owner_name.to_string(),
                destructor_name: self.name.clone(),
            }
            .into());
        }

        if !capabilities.supports_function_context(context) {
            return Err(FunctionLoweringError::UnsupportedFunctionContext {
                language: language.clone(),
                function_name: self.name.clone(),
                context,
            }
            .into());
        }

        if !capabilities.supports_function_form(context, form) {
            return Err(FunctionLoweringError::UnsupportedFunctionForm {
                language: language.clone(),
                function_name: self.name.clone(),
                context,
                form,
            }
            .into());
        }

        if !permissive_validation
            && !lang.function_visibility_is_valid(
                context,
                form,
                self.modifiers.is_static,
                self.modifiers.visibility,
            )
        {
            return Err(FunctionLoweringError::InvalidFunctionVisibility {
                language: language.clone(),
                function_name: self.name.clone(),
                context,
                form,
                visibility: self.modifiers.visibility,
            }
            .into());
        }

        if !permissive_validation
            && let Some(maximum) =
                lang.maximum_function_parameters(context, form, self.modifiers.is_static)
            && self.params.len() > maximum
        {
            return Err(FunctionLoweringError::TooManyFunctionParameters {
                language: language.clone(),
                function_name: self.name.clone(),
                context,
                form,
                maximum,
                actual: self.params.len(),
            }
            .into());
        }

        if !permissive_validation && form != FunctionForm::Constructor {
            let mut invalid = Vec::new();
            if self.delegation.is_some() {
                invalid.push(FunctionCapability::ConstructorDelegation);
            }
            if self
                .params
                .iter()
                .any(|param| param.is_property || param.is_mutable_property)
            {
                invalid.push(FunctionCapability::ConstructorProperties);
            }
            if !invalid.is_empty() {
                return Err(FunctionLoweringError::InvalidConstructorFeaturePlacement {
                    function_name: self.name.clone(),
                    capabilities: invalid,
                }
                .into());
            }
        }

        if !permissive_validation
            && form == FunctionForm::Constructor
            && let Some(parameter) = self
                .params
                .iter()
                .find(|param| param.is_property && param.is_mutable_property)
        {
            return Err(
                FunctionLoweringError::ConflictingConstructorPropertyMutability {
                    function_name: self.name.clone(),
                    parameter_name: parameter.name.clone(),
                }
                .into(),
            );
        }

        if !permissive_validation
            && let Some(parameter) = self
                .params
                .iter()
                .find(|param| param.is_variadic && param.default_value.is_some())
        {
            return Err(FunctionLoweringError::IncompatibleParameterCapabilities {
                function_name: self.name.clone(),
                parameter_name: parameter.name.clone(),
                capabilities: vec![
                    FunctionCapability::VariadicParameters,
                    FunctionCapability::DefaultParameters,
                ],
            }
            .into());
        }

        if !permissive_validation
            && let Some(parameter) = self
                .params
                .iter()
                .find(|param| param.is_variadic && (param.is_property || param.is_mutable_property))
        {
            return Err(FunctionLoweringError::IncompatibleParameterCapabilities {
                function_name: self.name.clone(),
                parameter_name: parameter.name.clone(),
                capabilities: vec![
                    FunctionCapability::VariadicParameters,
                    FunctionCapability::ConstructorProperties,
                ],
            }
            .into());
        }

        if !permissive_validation {
            let variadic_parameters: Vec<_> = self
                .params
                .iter()
                .enumerate()
                .filter(|(_, parameter)| parameter.is_variadic)
                .collect();
            if variadic_parameters.len() > 1 {
                return Err(FunctionLoweringError::MultipleVariadicParameters {
                    function_name: self.name.clone(),
                }
                .into());
            }
            if let Some((index, parameter)) = variadic_parameters.first()
                && *index + 1 != self.params.len()
            {
                return Err(FunctionLoweringError::VariadicParameterNotLast {
                    function_name: self.name.clone(),
                    parameter_name: parameter.name.clone(),
                }
                .into());
            }
        }

        if !permissive_validation
            && lang.function_parameters_require_trailing_defaults(context, form)
        {
            let mut saw_default = false;
            for parameter in &self.params {
                if parameter.default_value.is_some() {
                    saw_default = true;
                } else if saw_default {
                    return Err(FunctionLoweringError::RequiredParameterAfterDefault {
                        function_name: self.name.clone(),
                        parameter_name: parameter.name.clone(),
                    }
                    .into());
                }
            }
        }

        let abstract_capability = lang.abstract_modifier_capability();
        if self.modifiers.is_abstract
            && abstract_capability == FunctionCapability::AbstractMethod
            && self.body.is_some()
            && !permissive_validation
        {
            return Err(FunctionLoweringError::AbstractFunctionWithBody {
                function_name: self.name.clone(),
            }
            .into());
        }

        let mut requested = Vec::new();
        let mut request = |capability: FunctionCapability, condition: bool| {
            if condition && !requested.contains(&capability) {
                requested.push(capability);
            }
        };

        request(
            FunctionCapability::ParametricPolymorphism,
            !self.generic_entries.is_empty(),
        );
        request(
            FunctionCapability::BoundedPolymorphism,
            !self.where_constraints.is_empty()
                || self
                    .generic_params()
                    .any(|param| !param.bounds().is_empty() || !param.context_bounds().is_empty()),
        );
        request(
            FunctionCapability::HigherKindedPolymorphism,
            self.generic_params()
                .any(|param| param.has_constructor_kind()),
        );
        request(
            FunctionCapability::Attributes,
            !self.annotations.is_empty() || !self.annotation_specs.is_empty(),
        );
        request(FunctionCapability::ExplicitReturns, self.returns.is_some());
        request(
            FunctionCapability::DeclaredExceptions,
            !self.throws.is_empty(),
        );
        request(
            FunctionCapability::TypedParameters,
            self.params.iter().any(|param| !param.param_type.is_empty())
                || self
                    .receiver
                    .as_ref()
                    .is_some_and(|receiver| !receiver.param_type.is_empty()),
        );
        request(FunctionCapability::AsyncEffect, self.modifiers.is_async);
        request(
            if form == FunctionForm::Constructor {
                FunctionCapability::StaticConstructor
            } else {
                match context {
                    FunctionContext::TopLevel => FunctionCapability::StaticFunction,
                    FunctionContext::ReceiverMethod
                    | FunctionContext::Member
                    | FunctionContext::InterfaceMember => FunctionCapability::StaticMethod,
                }
            },
            self.modifiers.is_static,
        );
        request(abstract_capability, self.modifiers.is_abstract);
        request(FunctionCapability::Override, self.modifiers.is_override);
        request(
            FunctionCapability::ConstructorDelegation,
            self.delegation.is_some(),
        );
        request(
            FunctionCapability::DefaultParameters,
            self.params
                .iter()
                .any(|param| param.default_value.is_some()),
        );
        request(
            FunctionCapability::VariadicParameters,
            self.params.iter().any(|param| param.is_variadic),
        );
        request(
            FunctionCapability::ConstructorProperties,
            self.params
                .iter()
                .any(|param| param.is_property || param.is_mutable_property),
        );

        let missing: Vec<_> = requested
            .iter()
            .copied()
            .filter(|capability| {
                !capabilities.supports_function_capability(context, form, *capability)
            })
            .collect();
        if !missing.is_empty() {
            return Err(FunctionLoweringError::UnsupportedFunctionCapabilities {
                language: language.clone(),
                function_name: self.name.clone(),
                context,
                form,
                capabilities: missing,
            }
            .into());
        }

        if let Some((first, second)) =
            capabilities.first_incompatible_function_capabilities(context, form, &requested)
        {
            return Err(FunctionLoweringError::IncompatibleFunctionCapabilities {
                language: language.clone(),
                function_name: self.name.clone(),
                context,
                form,
                capabilities: vec![first, second],
            }
            .into());
        }

        let mut missing_required: Vec<_> = capabilities
            .required_function_capabilities(context, form)
            .iter()
            .copied()
            .filter(|capability| match capability {
                FunctionCapability::ExplicitReturns => self.returns.is_none(),
                FunctionCapability::TypedParameters => {
                    !lang.function_parameters_are_typed(&self.params, context, form)
                }
                capability => !requested.contains(capability),
            })
            .collect();

        if !permissive_validation && lang.requires_complete_function_type_information(context, form)
        {
            let has_signature_metadata = self
                .params
                .iter()
                .any(|parameter| !parameter.param_type.is_empty())
                || !self.generic_entries.is_empty()
                || !self.where_constraints.is_empty();

            if self.returns.is_none() && has_signature_metadata {
                if !missing_required.contains(&FunctionCapability::ExplicitReturns) {
                    missing_required.push(FunctionCapability::ExplicitReturns);
                }
            } else if self.returns.is_some()
                && !lang.function_parameters_are_typed(&self.params, context, form)
                && !missing_required.contains(&FunctionCapability::TypedParameters)
            {
                missing_required.push(FunctionCapability::TypedParameters);
            }
        }

        if !missing_required.is_empty() {
            return Err(FunctionLoweringError::MissingRequiredFunctionCapabilities {
                language: language.clone(),
                function_name: self.name.clone(),
                context,
                form,
                capabilities: missing_required,
            }
            .into());
        }

        if !permissive_validation {
            lang.validate_function_type_constraints(
                &self.name,
                &self.generic_params().collect::<Vec<_>>(),
                &self.where_constraints,
            )?;
            match lang.function_body_policy(context, form, self.modifiers.is_static) {
                FunctionBodyPolicy::Optional => {}
                FunctionBodyPolicy::Required
                    if self.body.is_none() && !self.modifiers.is_abstract =>
                {
                    return Err(FunctionLoweringError::FunctionBodyRequired {
                        language: language.clone(),
                        function_name: self.name.clone(),
                        context,
                        form,
                    }
                    .into());
                }
                FunctionBodyPolicy::Forbidden if self.body.is_some() => {
                    return Err(FunctionLoweringError::FunctionBodyForbidden {
                        language: language.clone(),
                        function_name: self.name.clone(),
                        context,
                        form,
                    }
                    .into());
                }
                FunctionBodyPolicy::Required | FunctionBodyPolicy::Forbidden => {}
            }
        }
        Ok(())
    }

    fn is_legacy_direct_constructor(
        &self,
        lang: &dyn CodeLang,
        declaration_context: DeclarationContext,
    ) -> bool {
        let capabilities = lang.capabilities();
        declaration_context == DeclarationContext::Member
            && !capabilities.function_validation_is_permissive()
            && !self.modifiers.is_constructor
            && self.returns.is_none()
            && lang.function_form(&self.name, false) == FunctionForm::Function
            && capabilities
                .supports_function_form(FunctionContext::Member, FunctionForm::Constructor)
            && capabilities
                .required_function_capabilities(FunctionContext::Member, FunctionForm::Function)
                .contains(&FunctionCapability::ExplicitReturns)
            && !capabilities
                .required_function_capabilities(FunctionContext::Member, FunctionForm::Constructor)
                .contains(&FunctionCapability::ExplicitReturns)
    }

    fn is_implicit_direct_constructor(
        &self,
        lang: &dyn CodeLang,
        declaration_context: DeclarationContext,
    ) -> bool {
        let context = match declaration_context {
            DeclarationContext::Member => FunctionContext::Member,
            DeclarationContext::InterfaceMember => FunctionContext::InterfaceMember,
            DeclarationContext::TopLevel => return false,
        };
        lang.capabilities()
            .supports_function_form(context, FunctionForm::Constructor)
            && !self.modifiers.is_constructor
            && if self.modifiers.is_static {
                lang.static_constructor_name_matches(&self.name, None)
            } else {
                lang.constructor_name_matches(&self.name, None)
            }
    }

    /// Emit this function as a CodeBlock.
    pub fn emit(
        &self,
        lang: &dyn CodeLang,
        ctx: DeclarationContext,
    ) -> Result<CodeBlock, crate::error::SigilStitchError> {
        self.emit_classified(lang, ctx, None, true)
    }

    pub(crate) fn emit_validated(
        lang: &dyn CodeLang,
        function: ValidatedFunction<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        lang.lower_function(function)
    }

    fn emit_classified<'a>(
        &'a self,
        lang: &dyn CodeLang,
        declaration_context: DeclarationContext,
        owner_name: Option<&'a str>,
        allow_legacy_constructor: bool,
    ) -> Result<CodeBlock, SigilStitchError> {
        let function = self.validate_classified(
            lang,
            declaration_context,
            owner_name,
            allow_legacy_constructor,
        )?;
        Self::emit_validated(lang, function)
    }
}
/// Builder for [`FunSpec`].
#[derive(Debug)]
pub struct FunSpecBuilder {
    name: String,
    params: Vec<ParameterSpec>,
    returns: Option<Vec<TypeName>>,
    body: Option<CodeBlock>,
    modifiers: Modifiers,
    doc: Vec<String>,
    generic_entries: Vec<GenericParamEntry>,
    annotations: Vec<CodeBlock>,
    annotation_specs: Vec<AnnotationSpec>,
    receiver: Option<ParameterSpec>,
    suffixes: Vec<String>,
    throws: Vec<TypeName>,
    delegation: Option<CodeBlock>,
    where_constraints: Vec<WhereConstraint>,
}

impl FunSpecBuilder {
    /// Add a parameter to the function signature.
    pub fn add_param(mut self, param: ParameterSpec) -> Self {
        self.params.push(param);
        self
    }

    /// Replace the complete ordered return sequence.
    ///
    /// An empty vector explicitly requests no result payload; omitting this
    /// setter leaves return information unspecified. A tuple-valued result is
    /// one entry, not several return slots. Target syntax and supported slot
    /// counts are checked by the selected language.
    ///
    /// Scalar calls must be upgraded to a vector:
    ///
    /// ```compile_fail,E0308
    /// use sigil_stitch::prelude::*;
    /// let _ = FunSpec::builder("work").returns(TypeName::primitive("int"));
    /// ```
    pub fn returns(mut self, returns: Vec<TypeName>) -> Self {
        self.returns = Some(returns);
        self
    }

    /// Set the function body.
    pub fn body(mut self, body: CodeBlock) -> Self {
        self.body = Some(body);
        self
    }

    /// Set the visibility modifier.
    pub fn visibility(mut self, vis: Visibility) -> Self {
        self.modifiers.visibility = vis;
        self
    }

    /// Mark this function as async.
    pub fn is_async(mut self) -> Self {
        self.modifiers.is_async = true;
        self
    }

    /// Mark this function as static.
    pub fn is_static(mut self) -> Self {
        self.modifiers.is_static = true;
        self
    }

    /// Mark this function as abstract.
    pub fn is_abstract(mut self) -> Self {
        self.modifiers.is_abstract = true;
        self
    }

    /// Mark this function as an override.
    pub fn is_override(mut self) -> Self {
        self.modifiers.is_override = true;
        self
    }

    /// Mark this function as a constructor.
    pub fn is_constructor(mut self) -> Self {
        self.modifiers.is_constructor = true;
        self
    }

    /// Add a documentation comment line.
    pub fn doc(mut self, line: &str) -> Self {
        self.doc.push(line.to_string());
        self
    }

    /// Add a generic type parameter.
    #[deprecated(note = "legacy declaration binding; use add_generic_param(GenericParamSpec)")]
    #[expect(
        deprecated,
        reason = "retain released compatibility metadata and hooks"
    )]
    pub fn add_type_param(mut self, tp: TypeParamSpec) -> Self {
        self.generic_entries.push(GenericParamEntry::Legacy(tp));
        self
    }

    /// Add a modern semantic generic parameter.
    pub fn add_generic_param(mut self, parameter: GenericParamSpec) -> Self {
        self.generic_entries
            .push(GenericParamEntry::Modern(parameter));
        self
    }

    /// Add a raw annotation CodeBlock.
    pub fn annotation(mut self, ann: CodeBlock) -> Self {
        self.annotations.push(ann);
        self
    }

    /// Add a structured annotation spec.
    pub fn annotate(mut self, spec: AnnotationSpec) -> Self {
        self.annotation_specs.push(spec);
        self
    }

    /// Set the receiver parameter (e.g., Go's `(s *Server)`).
    pub fn receiver(mut self, recv: ParameterSpec) -> Self {
        self.receiver = Some(recv);
        self
    }

    /// Append a suffix after the parameter list (e.g., C++ `const`, `override`).
    pub fn suffix(mut self, s: &str) -> Self {
        self.suffixes.push(s.to_string());
        self
    }

    /// Replace the complete ordered list of declared exception types.
    ///
    /// An empty vector is equivalent to omitting this setter. The declaration
    /// does not promise that the function is non-throwing.
    pub fn throws(mut self, throws: Vec<TypeName>) -> Self {
        self.throws = throws;
        self
    }

    /// Set a constructor delegation call (e.g., `super(arg1, arg2)` or `this(arg1)`).
    ///
    /// For body-style languages (TS, JS, Java, Swift), this is emitted as
    /// the first statement in the constructor body.
    /// For signature-style languages (Kotlin, Dart, C++), this appears after the parameter
    /// list: `constructor(x: Int) : this(x, 0) { ... }`.
    pub fn delegation(mut self, call: CodeBlock) -> Self {
        self.delegation = Some(call);
        self
    }

    /// Add a where-clause constraint (e.g., `T: Clone + Send`).
    pub fn add_where_constraint(mut self, subject: TypeName, bounds: Vec<TypeName>) -> Self {
        self.where_constraints
            .push(WhereConstraint { subject, bounds });
        self
    }

    /// Convenience: add a single bound to an existing or new where constraint for
    /// the named type parameter.
    pub fn where_bound(mut self, param_name: &str, bound: TypeName) -> Self {
        if let Some(wc) = self
            .where_constraints
            .iter_mut()
            .find(|wc| wc.parameter_subject_name() == Some(param_name))
        {
            wc.bounds.push(bound);
        } else {
            self.where_constraints.push(WhereConstraint {
                subject: TypeName::primitive(param_name),
                bounds: vec![bound],
            });
        }
        self
    }

    /// Consume the builder and produce a [`FunSpec`].
    ///
    /// # Errors
    ///
    /// Returns [`SigilStitchError::EmptyName`] if `name` is empty.
    pub fn build(self) -> Result<FunSpec, crate::error::SigilStitchError> {
        snafu::ensure!(
            !self.name.is_empty(),
            crate::error::EmptyNameSnafu {
                builder: "FunSpecBuilder",
            }
        );
        Ok(FunSpec {
            name: self.name,
            params: self.params,
            returns: self.returns,
            body: self.body,
            modifiers: self.modifiers,
            doc: self.doc,
            generic_entries: self.generic_entries,
            annotations: self.annotations,
            annotation_specs: self.annotation_specs,
            receiver: self.receiver,
            suffixes: self.suffixes,
            throws: self.throws,
            delegation: self.delegation,
            where_constraints: self.where_constraints,
        })
    }
}

impl crate::spec::emittable::Emittable for FunSpec {
    fn collect_validation_errors(
        &self,
        lang: &dyn CodeLang,
        errors: &mut Vec<crate::error::SigilStitchError>,
    ) {
        if let Err(error) = self.validate(lang, DeclarationContext::TopLevel) {
            errors.push(error);
        }
    }

    fn emit_members(
        &self,
        lang: &dyn CodeLang,
    ) -> Result<Vec<crate::code_block::CodeBlock>, crate::error::SigilStitchError> {
        Ok(vec![self.emit(lang, DeclarationContext::TopLevel)?])
    }
}
