use std::fmt;

use snafu::Snafu;

use super::ModulePathViolation;
use crate::float_value::FloatValue;

/// Structural defect found after rewriting source or lowering an expression.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum StructureViolation {
    /// The complete tree dedented below zero or finished at nonzero depth.
    UnbalancedIndent {
        /// Depth at the first underflow or at the end of the tree.
        depth: i32,
    },
    /// An indentation marker survived as literal text.
    UnresolvedIndentMarker {
        /// The marker found in the text (`%>` or `%<`).
        marker: String,
        /// The kind of literal or layout delimiter containing the marker.
        context: String,
    },
    /// Rewriting damaged a layout's continuation scope.
    MalformedLayoutEdges,
}

impl fmt::Display for StructureViolation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnbalancedIndent { depth } => write!(
                formatter,
                "unbalanced structural indentation: depth is {depth} (expected 0)"
            ),
            Self::UnresolvedIndentMarker { marker, context } => {
                write!(
                    formatter,
                    "unresolved indentation marker '{marker}' in {context}"
                )
            }
            Self::MalformedLayoutEdges => {
                formatter.write_str("layout continuation edge scope is malformed")
            }
        }
    }
}

/// Failures during source rewriting, type names, and floating values.
#[derive(Debug, Clone, PartialEq, Eq, Snafu)]
#[snafu(visibility(pub(crate)))]
#[non_exhaustive]
pub enum SourcePreparationError {
    /// A semantic type reference is intrinsically malformed.
    #[snafu(display("invalid type reference at {context}: {reason}"))]
    InvalidTypeName {
        /// Stable source occurrence and structural path.
        context: String,
        /// Target-independent reason for rejection.
        reason: String,
    },

    /// An importable type reference contains an invalid module path.
    #[snafu(display("invalid type reference at {context}: invalid module path: {violation}"))]
    InvalidTypeModulePath {
        /// Stable source occurrence and structural path.
        context: String,
        /// The supplied module path.
        path: String,
        /// The specific path rule that failed.
        violation: ModulePathViolation,
    },

    /// A language adapter cannot represent a semantic type reference.
    #[snafu(display("language {language:?} cannot lower type reference at {context}: {reason}"))]
    UnsupportedTypeName {
        /// Language file extension.
        language: String,
        /// Stable source occurrence and structural path.
        context: String,
        /// Target-local reason for rejection.
        reason: String,
    },

    /// A language adapter rejected source rewriting before structural validation.
    #[snafu(display("language {language:?} rejected source rewriting: {reason}"))]
    RewriteRejected {
        /// Language file extension.
        language: String,
        /// Adapter-provided diagnostic.
        reason: String,
    },

    /// A rewritten source tree is structurally invalid.
    #[snafu(display("invalid rewritten source at {context}: {violation}"))]
    InvalidRewrittenSource {
        /// Stable source occurrence and structural path.
        context: String,
        /// The structural defect in the rewritten tree.
        violation: StructureViolation,
    },

    /// A lowered type expression has invalid indentation or literal markers.
    #[snafu(display(
        "language {language:?} returned invalid type-expression output at {context}: {violation}"
    ))]
    InvalidTypeNameStructure {
        /// Language file extension.
        language: String,
        /// Stable source occurrence and structural path.
        context: String,
        /// The structural defect in the lowered expression.
        violation: StructureViolation,
    },

    /// A language adapter returned an invalid type-expression block.
    #[snafu(display(
        "language {language:?} returned invalid type-expression output at {context}: {reason}"
    ))]
    InvalidTypeNameLowering {
        /// Language file extension.
        language: String,
        /// Stable source occurrence and structural path.
        context: String,
        /// Reason the adapter output was rejected.
        reason: String,
    },

    /// A language adapter cannot construct an exact floating value.
    #[snafu(display(
        "language {language:?} cannot construct floating value {value:?} exactly: {reason}"
    ))]
    UnsupportedFloatValue {
        /// Language file extension.
        language: String,
        /// Original format and bit pattern that could not be represented.
        value: FloatValue,
        /// Target-local reason for rejection.
        reason: String,
    },

    /// A lowered floating expression has invalid indentation or literal markers.
    #[snafu(display(
        "language {language:?} returned invalid floating-value output for {value:?}: {violation}"
    ))]
    InvalidFloatValueStructure {
        /// Language file extension.
        language: String,
        /// The original format and bit pattern requested.
        value: FloatValue,
        /// The structural defect in the lowered expression.
        violation: StructureViolation,
    },

    /// A language adapter returned empty or still-deferred floating-value output.
    #[snafu(display("language {language:?} returned invalid floating-value output: {reason}"))]
    InvalidFloatValueLowering {
        /// Language file extension.
        language: String,
        /// Reason the adapter output was rejected.
        reason: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structure_identity_includes_the_marker_location_and_preparation_context() {
        let marker = |context: &str| StructureViolation::UnresolvedIndentMarker {
            marker: "%>".to_owned(),
            context: context.to_owned(),
        };
        let violation = marker("format literal");
        assert_eq!(violation.clone(), violation);
        assert_ne!(violation, marker("%L literal"));

        let rewritten = |context: &str| SourcePreparationError::InvalidRewrittenSource {
            context: context.to_owned(),
            violation: violation.clone(),
        };
        let error = rewritten("standalone");
        assert_eq!(error.clone(), error);
        assert_ne!(error, rewritten("header"));
    }
}
