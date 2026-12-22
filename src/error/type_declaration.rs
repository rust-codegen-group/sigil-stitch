use snafu::Snafu;

use super::TypeMemberNameOrigin;
use crate::lang::capability::{TypeCapability, TypeDeclarationCapability};
use crate::spec::modifiers::TypeKind;

/// Failures during type declaration validation and lowering.
#[derive(Debug, Clone, PartialEq, Eq, Snafu)]
#[snafu(visibility(pub(crate)))]
#[non_exhaustive]
pub enum TypeDeclarationError {
    /// Duplicate field name in a type specification.
    #[snafu(display("duplicate field name {field_name:?} in type {type_name:?}"))]
    DuplicateFieldName {
        /// The name of the type that contains the duplicate.
        type_name: String,
        /// The duplicated field name.
        field_name: String,
    },

    /// Invalid TypeAlias or Newtype declaration.
    #[snafu(display("invalid {kind} {type_name:?}: {reason}"))]
    InvalidTypeAlias {
        /// The kind of declaration ("TypeAlias" or "Newtype").
        kind: &'static str,
        /// The type name.
        type_name: String,
        /// The reason the declaration is invalid.
        reason: String,
    },

    /// Invalid enum declaration.
    #[snafu(display("invalid enum {type_name:?}: {reason}"))]
    InvalidEnum {
        /// The type name.
        type_name: String,
        /// The reason the declaration is invalid.
        reason: String,
    },

    /// A language does not support the requested type declaration kind.
    #[snafu(display("language {language:?} does not support {kind:?} declaration {type_name:?}"))]
    UnsupportedTypeKind {
        /// The language file extension.
        language: String,
        /// The unsupported declaration kind.
        kind: TypeKind,
        /// The type being emitted.
        type_name: String,
    },

    /// A language does not support one or more semantic type capabilities.
    #[snafu(display(
        "language {language:?} does not support {capabilities:?} for type {type_name:?}"
    ))]
    UnsupportedTypeCapabilities {
        /// The language file extension.
        language: String,
        /// The type being emitted.
        type_name: String,
        /// The unsupported semantic capabilities.
        capabilities: Vec<TypeCapability>,
    },

    /// A language does not support one or more declaration-wide capabilities.
    #[snafu(display(
        "language {language:?} does not support declaration capabilities {capabilities:?} for type {type_name:?}"
    ))]
    UnsupportedTypeDeclarationCapabilities {
        /// The language file extension.
        language: String,
        /// The type being emitted.
        type_name: String,
        /// The unsupported declaration-wide capabilities.
        capabilities: Vec<TypeDeclarationCapability>,
    },

    /// A strict adapter declared type support but omitted complete type lowering.
    #[snafu(display(
        "language {language:?} has no complete lowerer for {kind:?} type {type_name:?}"
    ))]
    MissingTypeLowerer {
        /// The language file extension.
        language: String,
        /// The declaration kind.
        kind: TypeKind,
        /// The type being emitted.
        type_name: String,
    },

    /// A complete type lowerer returned no declaration output.
    #[snafu(display(
        "language {language:?} returned empty output for {kind:?} type {type_name:?}"
    ))]
    EmptyTypeLowering {
        /// The language file extension.
        language: String,
        /// The declaration kind.
        kind: TypeKind,
        /// The type being emitted.
        type_name: String,
    },

    /// A type declaration used modifiers that have no type-level meaning.
    #[snafu(display("type {type_name:?} cannot use modifiers {modifiers:?}"))]
    InvalidTypeModifiers {
        /// The type being validated.
        type_name: String,
        /// Rejected modifier names.
        modifiers: Vec<&'static str>,
    },

    /// A type declaration contains malformed semantic input.
    #[snafu(display("invalid type {type_name:?}: {reason}"))]
    InvalidTypeDeclaration {
        /// The type being validated.
        type_name: String,
        /// Why the declaration is invalid.
        reason: String,
    },

    /// A type parameter name was declared more than once.
    #[snafu(display("duplicate type parameter name {parameter_name:?} in type {type_name:?}"))]
    DuplicateTypeParameterName {
        /// The owning type.
        type_name: String,
        /// The duplicated parameter name.
        parameter_name: String,
    },

    /// A type parameter or constraint is malformed.
    #[snafu(display("invalid type parameter {parameter_name:?} on type {type_name:?}: {reason}"))]
    InvalidTypeParameter {
        /// The owning type.
        type_name: String,
        /// The parameter or constraint subject.
        parameter_name: String,
        /// Why the declaration is invalid.
        reason: String,
    },

    /// A type kind used an abstract modifier that its language does not permit.
    #[snafu(display(
        "language {language:?} does not allow an abstract modifier on {kind:?} type {type_name:?}"
    ))]
    InvalidAbstractType {
        /// The language file extension.
        language: String,
        /// The rejected type kind.
        kind: TypeKind,
        /// The type being emitted.
        type_name: String,
    },

    /// Target lowering maps two semantic members to one target member name.
    #[snafu(display(
        "language {language:?} maps {first_member} and {second_member} to the same member name {member_name:?} in type {type_name:?}"
    ))]
    TypeMemberNameCollision {
        /// The language file extension.
        language: String,
        /// The containing type.
        type_name: String,
        /// The conflicting target-emitted name.
        member_name: String,
        /// Structured origin of the first semantic member.
        first_member: Box<TypeMemberNameOrigin>,
        /// Structured origin of the second semantic member.
        second_member: Box<TypeMemberNameOrigin>,
    },
}
