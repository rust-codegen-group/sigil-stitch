use std::fmt;

use snafu::Snafu;

use super::{IoError, SigilStitchError};
use crate::float_value::FloatValue;

/// The final source rendering path selected for the entire prepared tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RenderPath {
    /// Direct output without width-dependent layout.
    Direct,
    /// Width-aware document layout.
    Pretty,
}

/// Document whose bytes were being rendered or decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RenderTarget {
    /// Width-aware source output.
    PrettyOutput,
    /// Canonical, language-independent type name.
    CanonicalType,
}

impl RenderTarget {
    pub(crate) fn write_error(self, error: std::io::Error) -> RenderError {
        RenderError::OutputWrite {
            target: self,
            source: error.into(),
        }
    }

    pub(crate) fn decode(self, bytes: Vec<u8>) -> Result<String, SigilStitchError> {
        String::from_utf8(bytes).map_err(|error| {
            let invalid = error.utf8_error();
            RenderError::InvalidUtf8 {
                target: self,
                valid_up_to: invalid.valid_up_to(),
                error_len: invalid.error_len(),
            }
            .into()
        })
    }
}

/// Fallible final-render event handled by a language adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RenderEvent {
    /// Produce a statement terminator.
    StatementEnd,
    /// Open a control-flow block.
    BlockOpen,
    /// Close a control-flow block.
    BlockClose,
    /// Transition between branches of a control-flow block.
    BranchTransition,
}

/// How a legacy declaration hook failed to preserve a semantic type marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LegacyMarkerViolation {
    /// A marker prefix had no matching terminator.
    Malformed,
    /// A complete marker was not one of the markers supplied to this hook.
    Unknown,
    /// An input marker could not be recovered from the output.
    Discarded,
    /// A legacy type-parameter block could not be represented by markers and literals.
    UnsupportedStructure,
}

impl fmt::Display for LegacyMarkerViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Malformed => "contains a malformed semantic type marker",
            Self::Unknown => "contains an unknown or changed semantic type marker",
            Self::Discarded => "discarded or changed a semantic type marker",
            Self::UnsupportedStructure => {
                "could not preserve the legacy type-parameter format structurally"
            }
        })
    }
}

/// Failures during final source rendering.
#[derive(Debug, Clone, PartialEq, Eq, Snafu)]
#[snafu(visibility(pub(crate)))]
#[non_exhaustive]
pub enum RenderError {
    /// A non-terminal semantic type reached final rendering.
    #[snafu(display("{path:?} rendering: non-terminal type reference in prepared renderer tree"))]
    UnexpectedTypeReference {
        /// Rendering path that encountered the type.
        path: RenderPath,
    },
    /// A deferred floating value reached final rendering without preparation.
    #[snafu(display("{path:?} rendering: unresolved floating value {value:?} for {language:?}"))]
    UnexpectedFloatValue {
        /// Rendering path that encountered the value.
        path: RenderPath,
        /// Language file extension.
        language: String,
        /// Format and bit pattern of the unresolved value.
        value: FloatValue,
    },
    /// A language adapter declined to emit a final-render event.
    #[snafu(display("language {language:?} rejected renderer event {event:?}: {reason}"))]
    EventRejected {
        /// Language file extension.
        language: String,
        /// Operation rejected by the adapter.
        event: RenderEvent,
        /// Adapter-provided explanation.
        reason: String,
    },
    /// Rendering finished with an open group.
    #[snafu(display("{path:?} rendering: unclosed document group"))]
    UnclosedGroup {
        /// Rendering path that detected the open group.
        path: RenderPath,
    },
    /// A group end did not match an open document group.
    #[snafu(display("{path:?} rendering: group end without group begin"))]
    UnmatchedGroupEnd {
        /// Rendering path that detected the mismatch.
        path: RenderPath,
    },
    /// A layout end did not match an open layout.
    #[snafu(display("{path:?} rendering: layout end without layout begin"))]
    UnmatchedLayoutEnd {
        /// Rendering path that detected the mismatch.
        path: RenderPath,
    },
    /// A layout closed before its local indentation returned to zero.
    #[snafu(display("{path:?} rendering: unbalanced layout indentation scope"))]
    UnbalancedLayoutIndent {
        /// Rendering path that detected the unbalanced scope.
        path: RenderPath,
    },
    /// Increasing the block indentation exceeded the maximum depth.
    #[snafu(display("{path:?} rendering: indent depth overflow"))]
    IndentOverflow {
        /// Rendering path that attempted the increment.
        path: RenderPath,
    },
    /// Decreasing the block indentation would take it below zero.
    #[snafu(display("{path:?} rendering: dedent below zero"))]
    DedentUnderflow {
        /// Rendering path that attempted the decrement.
        path: RenderPath,
    },
    /// Increasing a layout's local indentation exceeded the maximum depth.
    #[snafu(display("{path:?} rendering: layout indent depth overflow"))]
    LayoutIndentOverflow {
        /// Rendering path that attempted the increment.
        path: RenderPath,
    },
    /// Decreasing a layout's local indentation would take it below zero.
    #[snafu(display("{path:?} rendering: layout dedent below zero"))]
    LayoutDedentUnderflow {
        /// Rendering path that attempted the decrement.
        path: RenderPath,
    },
    /// The combined block and continuation indentation would overflow.
    #[snafu(display("pretty rendering: continuation indent depth overflow"))]
    ContinuationIndentOverflow,
    /// The pretty renderer had no active document to receive output.
    #[snafu(display("pretty rendering: missing document group"))]
    MissingDocumentGroup,
    /// The pretty renderer could not retrieve its final document.
    #[snafu(display("pretty rendering: missing root document"))]
    MissingRootDocument,
    /// The pretty renderer could not retrieve the just-closed layout.
    #[snafu(display("pretty rendering: missing completed layout group"))]
    MissingCompletedLayout,
    /// The pretty renderer could not retrieve the just-closed group.
    #[snafu(display("pretty rendering: missing completed document group"))]
    MissingCompletedGroup,
    /// An edge was received outside a layout that prefers inner breaks.
    #[snafu(display("pretty rendering: missing preferred layout edges"))]
    MissingPreferredEdges,
    /// A layout that prefers inner breaks closed without a complete edge pair.
    #[snafu(display("pretty rendering: incomplete preferred layout edges"))]
    IncompletePreferredEdges,
    /// Rendering a document to its byte buffer failed.
    #[snafu(display("failed to write {target:?}: {source}"))]
    OutputWrite {
        /// Document being written.
        target: RenderTarget,
        /// Value captured from the writer failure.
        source: IoError,
    },
    /// The completed document contained invalid UTF-8.
    #[snafu(display("invalid UTF-8 in {target:?} at byte {valid_up_to} (length: {error_len:?})"))]
    InvalidUtf8 {
        /// Document being decoded.
        target: RenderTarget,
        /// Byte length of the valid prefix.
        valid_up_to: usize,
        /// Invalid sequence length, or `None` for incomplete input.
        error_len: Option<usize>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_distinct<T: Clone + fmt::Debug + Eq>(a: T, b: T) {
        assert_eq!(a.clone(), a);
        assert_ne!(a, b);
    }

    #[test]
    fn render_failures_distinguish_origins_and_violations() {
        assert_distinct(RenderPath::Direct, RenderPath::Pretty);
        assert_distinct(RenderTarget::PrettyOutput, RenderTarget::CanonicalType);
        assert_distinct(RenderEvent::BlockOpen, RenderEvent::BlockClose);
        assert_distinct(
            LegacyMarkerViolation::Unknown,
            LegacyMarkerViolation::Discarded,
        );
        let direct = RenderError::IndentOverflow {
            path: RenderPath::Direct,
        };
        let pretty = RenderError::IndentOverflow {
            path: RenderPath::Pretty,
        };
        let error = SigilStitchError::from(direct.clone());
        assert_eq!(error.render(), Some(&direct));
        assert_eq!(error.to_string(), direct.to_string());
        assert_distinct(direct, pretty);
    }

    #[test]
    fn output_failures_preserve_target_and_foreign_error_details() {
        for target in [RenderTarget::PrettyOutput, RenderTarget::CanonicalType] {
            let io = std::io::Error::from_raw_os_error(5);
            let kind = io.kind();
            let message = io.to_string();
            let write = target.write_error(io);
            assert!(
                matches!(&write, RenderError::OutputWrite { target: actual, source }
                if *actual == target && source.kind == kind && source.os_code == Some(5)
                    && source.message == message)
            );
            for (bytes, error_len) in [(vec![b'a', 0xff], Some(1)), (vec![b'a', 0xc2], None)] {
                let error = target.decode(bytes).unwrap_err();
                assert_eq!(
                    error.render(),
                    Some(&RenderError::InvalidUtf8 {
                        target,
                        valid_up_to: 1,
                        error_len,
                    })
                );
                assert_ne!(error, write.clone().into());
            }
        }
    }
}
