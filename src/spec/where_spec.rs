//! Semantic type-parameter and where-constraint values.
//!
//! Shared by [`FunSpec`](crate::spec::fun_spec::FunSpec),
//! [`TypeSpec`](crate::spec::type_spec::TypeSpec), and
//! [`ClosedSumSpec`](crate::spec::closed_sum_spec::ClosedSumSpec).
//! Language lowerers own the target grammar.

use std::borrow::Cow;

use crate::error::{SigilStitchError, SourcePreparationError, TypeDeclarationError};
use crate::type_name::TypeName;

/// The semantic domain of a declaration binding.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum GenericParamDomain {
    /// One type-level binding, optionally annotated with a kind.
    Single {
        /// Optional kind annotation.
        kind: Option<KindExpr>,
    },
    /// A type-level pack whose elements have an optional kind annotation.
    Pack {
        /// Optional kind annotation for each element.
        element_kind: Option<KindExpr>,
    },
    /// A lifetime binding.
    Lifetime,
}

/// A structural kind annotation for a generic binding.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum KindExpr {
    /// The ordinary type kind.
    Type,
    /// A named/importable kind leaf.
    Named(TypeName),
    /// A constructor kind with parameter and result kinds.
    Constructor {
        /// Constructor parameter kinds.
        parameters: Vec<KindExpr>,
        /// Constructor result kind.
        result: Box<KindExpr>,
    },
}

/// One argument in a type application.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum TypeArgument {
    /// One ordinary type argument.
    Single(TypeName),
    /// An argument-list expansion of a complete type pattern.
    Expansion {
        /// Complete type pattern to expand.
        pattern: TypeName,
    },
}

/// Whether one callable slot is required or may be omitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum CallableParamPresence {
    /// The caller must supply the slot.
    Required,
    /// The caller may omit the slot.
    Optional,
}

/// One structural parameter or segment in a callable type.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum CallableParam {
    /// One scalar callable slot.
    Single {
        /// Optional source label requested for this slot.
        name: Option<String>,
        /// Slot type.
        type_name: TypeName,
        /// Whether the slot may be omitted.
        presence: CallableParamPresence,
    },
    /// A homogeneous repeated segment.
    Repeated {
        /// Optional source label for the segment.
        name: Option<String>,
        /// Type of each repeated element.
        element_type: TypeName,
    },
    /// An expansion of a previously declared pack pattern.
    Expansion {
        /// Optional source label for the segment.
        name: Option<String>,
        /// Complete expansion pattern.
        pattern: TypeName,
    },
}

/// A single constraint in a where clause.
///
/// Represents `Subject: Bound1 + Bound2` in Rust's `where` block.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct WhereConstraint {
    pub(crate) subject: TypeName,
    pub(crate) bounds: Vec<TypeName>,
}

impl WhereConstraint {
    /// Return the constrained type or type parameter.
    pub fn subject(&self) -> &TypeName {
        &self.subject
    }

    /// Return the declared bounds.
    pub fn bounds(&self) -> &[TypeName] {
        &self.bounds
    }

    pub(crate) fn parameter_subject_name(&self) -> Option<&str> {
        match &self.subject {
            TypeName::Primitive(name) | TypeName::Parameter(name) => Some(name),
            _ => None,
        }
    }
}

/// A declaration binding with an explicit semantic domain.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct GenericParamSpec {
    name: String,
    domain: GenericParamDomain,
    bounds: Vec<TypeName>,
    context_bounds: Vec<TypeName>,
}

impl GenericParamSpec {
    /// Start a generic binding with an explicit semantic domain.
    pub fn builder(name: impl Into<String>, domain: GenericParamDomain) -> GenericParamSpecBuilder {
        GenericParamSpecBuilder {
            spec: Self {
                name: name.into(),
                domain,
                bounds: Vec::new(),
                context_bounds: Vec::new(),
            },
        }
    }
    /// Construct and intrinsically validate one binding.
    pub fn new(
        name: impl Into<String>,
        domain: GenericParamDomain,
    ) -> Result<Self, SigilStitchError> {
        let spec = Self {
            name: name.into(),
            domain,
            bounds: Vec::new(),
            context_bounds: Vec::new(),
        };
        spec.validate()?;
        Ok(spec)
    }

    /// Construct one ordinary type binding.
    pub fn single(name: impl Into<String>) -> Result<Self, SigilStitchError> {
        Self::new(name, GenericParamDomain::Single { kind: None })
    }

    /// Construct one type-pack binding.
    pub fn pack(name: impl Into<String>) -> Result<Self, SigilStitchError> {
        Self::new(name, GenericParamDomain::Pack { element_kind: None })
    }

    /// Construct one lifetime binding.
    pub fn lifetime(name: impl Into<String>) -> Result<Self, SigilStitchError> {
        Self::new(name, GenericParamDomain::Lifetime)
    }

    /// Add a declaration bound.
    pub fn with_bound(mut self, bound: TypeName) -> Result<Self, SigilStitchError> {
        self.bounds.push(bound);
        self.validate()?;
        Ok(self)
    }

    /// Add a context bound.
    pub fn with_context_bound(mut self, bound: TypeName) -> Result<Self, SigilStitchError> {
        self.context_bounds.push(bound);
        self.validate()?;
        Ok(self)
    }

    /// Binding name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Binding domain.
    pub fn domain(&self) -> &GenericParamDomain {
        &self.domain
    }

    /// Direct bounds.
    pub fn bounds(&self) -> &[TypeName] {
        &self.bounds
    }

    /// Context bounds.
    pub fn context_bounds(&self) -> &[TypeName] {
        &self.context_bounds
    }

    /// Validate the binding's own structure.
    pub fn validate(&self) -> Result<(), SigilStitchError> {
        self.validate_for("")
    }

    pub(super) fn collect_validation_errors(
        parameters: &[Self],
        owner: &str,
        errors: &mut Vec<SigilStitchError>,
    ) {
        errors.extend(
            parameters
                .iter()
                .filter_map(|parameter| parameter.validate_for(owner).err()),
        );
    }

    fn validate_for(&self, owner: &str) -> Result<(), SigilStitchError> {
        if self.name.trim().is_empty() {
            return Err(TypeDeclarationError::InvalidTypeParameter {
                parameter_name: self.name.clone(),
                type_name: owner.to_owned(),
                reason: "binding name must not be blank".to_string(),
            }
            .into());
        }
        if self
            .name
            .chars()
            .any(|character| character.is_control() || matches!(character, '\u{2028}' | '\u{2029}'))
        {
            return Err(TypeDeclarationError::InvalidTypeParameter {
                parameter_name: self.name.clone(),
                type_name: owner.to_owned(),
                reason: "binding name must not contain control characters".to_string(),
            }
            .into());
        }
        match &self.domain {
            GenericParamDomain::Single { kind: Some(kind) }
            | GenericParamDomain::Pack {
                element_kind: Some(kind),
            } => validate_kind(kind)?,
            _ => {}
        }
        for (index, bound) in self
            .bounds
            .iter()
            .chain(self.context_bounds.iter())
            .enumerate()
        {
            crate::type_name_lowering::validation::validate_type_name(
                bound,
                &crate::type_name_lowering::DiagnosticPath::root(&format!(
                    "generic_param.bound[{index}]"
                )),
            )?;
        }
        Ok(())
    }
}

/// Builder whose completion checks one binding's intrinsic structure.
#[derive(Debug, Clone)]
pub struct GenericParamSpecBuilder {
    spec: GenericParamSpec,
}

impl GenericParamSpecBuilder {
    /// Add a direct bound without selecting its target grammar.
    pub fn with_bound(mut self, bound: TypeName) -> Self {
        self.spec.bounds.push(bound);
        self
    }

    /// Add a context bound without selecting its target grammar.
    pub fn with_context_bound(mut self, bound: TypeName) -> Self {
        self.spec.context_bounds.push(bound);
        self
    }

    /// Validate and complete the binding.
    pub fn build(self) -> Result<GenericParamSpec, SigilStitchError> {
        self.spec.validate()?;
        Ok(self.spec)
    }
}

fn validate_kind(kind: &KindExpr) -> Result<(), SigilStitchError> {
    match kind {
        KindExpr::Type => Ok(()),
        KindExpr::Named(value) => {
            if !matches!(
                value,
                TypeName::Primitive(_) | TypeName::Importable { .. } | TypeName::Parameter(_)
            ) {
                return Err(SourcePreparationError::InvalidTypeName {
                    context: "generic_param.kind".into(),
                    reason: "a named kind requires a named leaf, not raw or compound source".into(),
                }
                .into());
            }
            crate::type_name_lowering::validation::validate_type_name(
                value,
                &crate::type_name_lowering::DiagnosticPath::root("generic_param.kind"),
            )
        }
        KindExpr::Constructor { parameters, result } => {
            for parameter in parameters {
                validate_kind(parameter)?;
            }
            validate_kind(result)
        }
    }
}

/// Borrowed declaration binding with adapter-local bounds.
#[derive(Debug, Clone)]
pub struct GenericParamView<'a> {
    parameter: &'a GenericParamSpec,
    pub(crate) bounds: Cow<'a, [TypeName]>,
}

impl<'a> GenericParamView<'a> {
    pub(crate) fn new(parameter: &'a GenericParamSpec) -> Self {
        Self {
            parameter,
            bounds: Cow::Borrowed(parameter.bounds()),
        }
    }

    /// Binding name.
    pub fn name(&self) -> &'a str {
        self.parameter.name()
    }
    /// Structural domain.
    pub fn domain(&self) -> Cow<'a, GenericParamDomain> {
        Cow::Borrowed(self.parameter.domain())
    }
    /// Direct bounds.
    pub fn bounds(&self) -> &[TypeName] {
        &self.bounds
    }
    /// Context bounds.
    pub fn context_bounds(&self) -> &'a [TypeName] {
        self.parameter.context_bounds()
    }

    pub(crate) fn has_kind_or_pack_domain(&self) -> bool {
        matches!(
            self.parameter.domain(),
            GenericParamDomain::Pack { .. } | GenericParamDomain::Single { kind: Some(_) }
        )
    }

    pub(crate) fn is_lifetime(&self) -> bool {
        matches!(self.parameter.domain(), GenericParamDomain::Lifetime)
    }

    pub(crate) fn has_constructor_kind(&self) -> bool {
        matches!(
            self.parameter.domain(),
            GenericParamDomain::Single {
                kind: Some(KindExpr::Constructor { .. })
            } | GenericParamDomain::Pack {
                element_kind: Some(KindExpr::Constructor { .. })
            }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generic_parameter_domains_validate_and_preserve_bounds() {
        let parameter = GenericParamSpec::pack("Ts")
            .unwrap()
            .with_bound(TypeName::primitive("Clone"))
            .unwrap();
        assert_eq!(parameter.name(), "Ts");
        assert!(matches!(
            parameter.domain(),
            GenericParamDomain::Pack { .. }
        ));
        assert_eq!(parameter.bounds(), &[TypeName::primitive("Clone")]);
    }

    #[test]
    fn generic_parameter_rejects_blank_names() {
        let error = GenericParamSpec::single(" ").unwrap_err();
        assert!(error.to_string().contains("binding name must not be blank"));
    }

    #[test]
    fn generic_parameter_serde_round_trip_preserves_domain() {
        let parameter = GenericParamSpec::new(
            "F",
            GenericParamDomain::Single {
                kind: Some(KindExpr::Constructor {
                    parameters: vec![KindExpr::Type],
                    result: Box::new(KindExpr::Type),
                }),
            },
        )
        .unwrap();
        let encoded = serde_json::to_string(&parameter).unwrap();
        let decoded: GenericParamSpec = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, parameter);
    }
}
