use snafu::Snafu;

use crate::lang::capability::{PropertyCapability, PropertyContext};

/// Failures during property validation and lowering.
#[derive(Debug, Clone, PartialEq, Eq, Snafu)]
#[snafu(visibility(pub(crate)))]
#[non_exhaustive]
pub enum PropertyLoweringError {
    /// A strict language cannot lower a property in this semantic context.
    #[snafu(display(
        "language {language:?} does not support property {property_name:?} in {context:?} context for owner {owner_name:?}"
    ))]
    UnsupportedPropertyContext {
        /// The language file extension.
        language: String,
        /// The rejected semantic property context.
        context: PropertyContext,
        /// The rejected property.
        property_name: String,
        /// The owning type, when available.
        owner_name: Option<String>,
    },

    /// A property requested capabilities the selected context cannot represent.
    #[snafu(display(
        "language {language:?} does not support {capabilities:?} for property {property_name:?} in {context:?} context"
    ))]
    UnsupportedPropertyCapabilities {
        /// The language file extension.
        language: String,
        /// The rejected property.
        property_name: String,
        /// The semantic property context.
        context: PropertyContext,
        /// Unsupported semantic capabilities.
        capabilities: Vec<PropertyCapability>,
    },

    /// A property omitted capabilities required by the selected context.
    #[snafu(display(
        "language {language:?} requires {capabilities:?} for property {property_name:?} in {context:?} context"
    ))]
    MissingRequiredPropertyCapabilities {
        /// The language file extension.
        language: String,
        /// The rejected property.
        property_name: String,
        /// The semantic property context.
        context: PropertyContext,
        /// Required semantic capabilities omitted by the property.
        capabilities: Vec<PropertyCapability>,
    },

    /// A computed property has neither read nor write behavior.
    #[snafu(display(
        "property {property_name:?} in {context:?} context must define a getter or setter"
    ))]
    MissingPropertyAccessors {
        /// The rejected property.
        property_name: String,
        /// The semantic property context.
        context: PropertyContext,
    },

    /// A property operand was present but contained no semantic value.
    #[snafu(display("property {property_name:?} in {context:?} context has an empty {operand}"))]
    EmptyPropertyOperand {
        /// The rejected property.
        property_name: String,
        /// The semantic property context.
        context: PropertyContext,
        /// The empty operand.
        operand: &'static str,
    },

    /// A setter does not bind the assigned value to a name.
    #[snafu(display(
        "property {property_name:?} in {context:?} context has an empty setter parameter name"
    ))]
    EmptyPropertySetterParameter {
        /// The rejected property.
        property_name: String,
        /// The semantic property context.
        context: PropertyContext,
    },

    /// Deserialized non-property modifiers were attached to a property.
    #[snafu(display(
        "property {property_name:?} in {context:?} context cannot use modifiers {modifiers:?}"
    ))]
    InvalidPropertyModifiers {
        /// The rejected property.
        property_name: String,
        /// The semantic property context.
        context: PropertyContext,
        /// Invalid modifier names.
        modifiers: Vec<&'static str>,
    },

    /// A target-local property rule rejected otherwise representable intent.
    #[snafu(display(
        "language {language:?} cannot represent property {property_name:?} in {context:?} context: {reason}"
    ))]
    InvalidProperty {
        /// The language file extension.
        language: String,
        /// The rejected property.
        property_name: String,
        /// The semantic property context.
        context: PropertyContext,
        /// Target-local reason for rejection.
        reason: String,
    },

    /// One type repeats an exact semantic property name.
    #[snafu(display("duplicate property name {property_name:?} in type {type_name:?}"))]
    DuplicatePropertyName {
        /// The containing type.
        type_name: String,
        /// The duplicated property name.
        property_name: String,
    },
}
