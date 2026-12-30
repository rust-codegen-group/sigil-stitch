use std::fmt;

use snafu::Snafu;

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

/// Capacity or arithmetic limit exceeded while rendering output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RenderCapacityOverflow {
    /// Tracking the current line's display column overflowed `usize`.
    ColumnWidth,
    /// Computing the byte length of materialized indentation overflowed `usize`.
    IndentBytes,
    /// Reserving space in the output string buffer failed due to capacity overflow or allocation failure.
    OutputBuffer,
}

impl fmt::Display for RenderCapacityOverflow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ColumnWidth => f.write_str("column display width overflow"),
            Self::IndentBytes => f.write_str("indentation byte length overflow"),
            Self::OutputBuffer => f.write_str("output buffer reservation failed"),
        }
    }
}

/// Structured internal layout invariant violation detected during rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LayoutInvariantViolation {
    /// A conditional branch referenced a group identifier outside the program table.
    InvalidGroupId {
        /// Out-of-bounds group identifier.
        group_id: usize,
        /// Number of groups in the layout program.
        group_count: usize,
    },
    /// A conditional branch read a group whose layout mode had not been decided yet.
    UndecidedGroup {
        /// Group identifier whose mode was missing.
        group_id: usize,
        /// Operation index that attempted to read the group mode.
        op_index: usize,
    },
    /// A deterministic multi-line candidate contained a dynamic group or choice.
    DynamicAllLinesCandidate {
        /// Candidate index within the layout program.
        candidate_index: usize,
        /// Operation index of the disallowed dynamic instruction.
        op_index: usize,
    },
    /// Layout call references formed a cycle.
    CyclicCallGraph {
        /// Operation index where the cycle was detected.
        op_index: usize,
    },
    /// A line suffix body contained a nested line suffix, boundary, or unsupported control op.
    DisallowedLineSuffixOp {
        /// Operation index of the disallowed instruction inside a line suffix body.
        op_index: usize,
    },
    /// A choice instruction had an empty, out-of-bounds, or improperly terminated candidate list.
    MalformedChoice {
        /// Starting candidate index of the malformed choice.
        start: usize,
        /// Number of candidates referenced by the malformed choice.
        len: usize,
    },
    /// A flat soft-break replacement text contained a line break.
    MultilineFlatBreak,
}

impl fmt::Display for LayoutInvariantViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidGroupId {
                group_id,
                group_count,
            } => write!(
                f,
                "group id {group_id} out of bounds for {group_count} groups"
            ),
            Self::UndecidedGroup { group_id, op_index } => {
                write!(f, "group {group_id} was not decided before op {op_index}")
            }
            Self::DynamicAllLinesCandidate {
                candidate_index,
                op_index,
            } => write!(
                f,
                "all-lines candidate {candidate_index} contains dynamic layout op at index {op_index}"
            ),
            Self::CyclicCallGraph { op_index } => {
                write!(f, "cyclic layout call graph detected at op {op_index}")
            }
            Self::DisallowedLineSuffixOp { op_index } => {
                write!(
                    f,
                    "disallowed nested or structured layout op inside line suffix at op {op_index}"
                )
            }
            Self::MalformedChoice { start, len } => {
                write!(
                    f,
                    "malformed layout choice candidate slice start={start} len={len}"
                )
            }
            Self::MultilineFlatBreak => {
                f.write_str("flat soft-break replacement must not contain a line break")
            }
        }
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
    /// A language adapter supplied a multiline indentation unit.
    #[snafu(display("language {language:?} supplied an indent unit containing a line break"))]
    InvalidIndentUnit {
        /// Language file extension.
        language: String,
    },
    /// Rendering exceeded an arithmetic or output buffer capacity limit.
    #[snafu(display("{path:?} rendering: {kind}"))]
    OutputCapacityOverflow {
        /// Rendering path that detected the overflow.
        path: RenderPath,
        /// Specific capacity limit that was exceeded.
        kind: RenderCapacityOverflow,
    },
    /// An internal layout invariant failed during compilation or evaluation.
    #[snafu(display("layout invariant violated: {violation}"))]
    InternalLayoutInvariant {
        /// Structured invariant diagnostic.
        violation: LayoutInvariantViolation,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::SigilStitchError;

    fn assert_distinct<T: Clone + std::fmt::Debug + Eq>(a: T, b: T) {
        assert_eq!(a.clone(), a);
        assert_ne!(a, b);
    }

    #[test]
    fn render_failures_distinguish_origins() {
        assert_distinct(RenderPath::Direct, RenderPath::Pretty);
        assert_distinct(RenderEvent::BlockOpen, RenderEvent::BlockClose);
        assert_distinct(
            RenderCapacityOverflow::ColumnWidth,
            RenderCapacityOverflow::IndentBytes,
        );
        assert_distinct(
            RenderCapacityOverflow::IndentBytes,
            RenderCapacityOverflow::OutputBuffer,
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

        let capacity_direct = RenderError::OutputCapacityOverflow {
            path: RenderPath::Direct,
            kind: RenderCapacityOverflow::ColumnWidth,
        };
        let capacity_pretty = RenderError::OutputCapacityOverflow {
            path: RenderPath::Pretty,
            kind: RenderCapacityOverflow::OutputBuffer,
        };
        assert_distinct(capacity_direct.clone(), capacity_pretty.clone());
        assert!(capacity_direct.to_string().contains("column display width"));
        assert!(capacity_pretty.to_string().contains("output buffer"));

        let invalid_indent = RenderError::InvalidIndentUnit {
            language: "py".into(),
        };
        assert!(invalid_indent.to_string().contains("indent unit"));

        let violations = [
            LayoutInvariantViolation::InvalidGroupId {
                group_id: 2,
                group_count: 1,
            },
            LayoutInvariantViolation::UndecidedGroup {
                group_id: 0,
                op_index: 3,
            },
            LayoutInvariantViolation::DynamicAllLinesCandidate {
                candidate_index: 0,
                op_index: 1,
            },
            LayoutInvariantViolation::CyclicCallGraph { op_index: 5 },
            LayoutInvariantViolation::DisallowedLineSuffixOp { op_index: 6 },
            LayoutInvariantViolation::MalformedChoice { start: 0, len: 0 },
            LayoutInvariantViolation::MultilineFlatBreak,
        ];
        for (i, left) in violations.iter().enumerate() {
            assert!(!left.to_string().is_empty());
            for (j, right) in violations.iter().enumerate() {
                if i == j {
                    assert_eq!(left, right);
                } else {
                    assert_ne!(left, right);
                }
            }
        }
    }
}
