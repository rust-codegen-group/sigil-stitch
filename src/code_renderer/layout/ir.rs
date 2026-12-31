use std::collections::HashMap;

use super::super::ResolvedSuffixWidth;
use crate::code_node::TabRowMode;
use crate::error::{
    LayoutInvariantViolation, RenderCapacityOverflow, RenderError, RenderPath, SigilStitchError,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::code_renderer) enum Mode {
    Flat,
    Expanded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::code_renderer) struct StrSlice {
    start: usize,
    len: usize,
}

impl StrSlice {
    pub(in crate::code_renderer) const EMPTY: Self = Self { start: 0, len: 0 };
    pub(in crate::code_renderer) const SPACE: Self = Self { start: 0, len: 1 };

    pub(super) fn is_empty(self) -> bool {
        self.len == 0
    }
}

/// Validated slice into [`LayoutProgram::ops`].
///
/// Fields stay private so every `OpRange` is constructed through
/// [`LayoutProgram::push_ops`] or [`OpRange::split_at`] and cannot reference
/// out-of-bounds operations or overflow `start + len`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::code_renderer) struct OpRange {
    start: usize,
    len: usize,
}

impl OpRange {
    pub(in crate::code_renderer) const EMPTY: Self = Self { start: 0, len: 0 };

    pub(super) fn start(self) -> usize {
        self.start
    }

    pub(super) fn is_empty(self) -> bool {
        self.len == 0
    }

    pub(super) fn end(self) -> usize {
        self.start + self.len
    }

    pub(super) fn split_at(self, offset: usize) -> (Self, Self) {
        debug_assert!(offset <= self.len, "OpRange::split_at offset out of bounds");
        let split = offset.min(self.len);
        (
            Self {
                start: self.start,
                len: split,
            },
            Self {
                start: self.start + split,
                len: self.len - split,
            },
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::code_renderer) struct GroupId(pub(in crate::code_renderer) usize);

/// Sound static summary used only for conservative lower-bound pruning on
/// ordinary groups. `Impossible` strictly means every allowed path deterministically
/// emits at least one line break without crossing an `Unknown` branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FlatSummary {
    Impossible,
    LowerBound(usize),
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct GroupMeta {
    /// Summary of this group under `(Mode::Flat, single_line: true)`.
    pub(super) flat_summary: FlatSummary,
    /// Summary of this group under `(Mode::Expanded, single_line: true)` for
    /// O(1) parent lookup when this group has `force_break == true`.
    pub(super) expanded_inline_summary: FlatSummary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::code_renderer) enum CallScope {
    /// Pure shared-slice call with no indentation scope change.
    Plain,
    /// Wrapper indentation scope whose local adjustments are undone by delta
    /// on exit so legal cross-container `base_indent` changes inside the body
    /// survive.
    Indented {
        extra_base_indent: usize,
        promote_continuation: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::code_renderer) enum CandidateFit {
    /// Non-emitting probe in `(Mode::Flat, single_line: true)` including
    /// same-line suffix.
    Flat,
    /// Non-emitting probe in deterministic multi-line mode checking every line
    /// plus same-line suffix on the final line.
    AllLines,
    /// Non-emitting probe in `(Mode::Flat, single_line: true)` that allows
    /// explicit hard breaks to advance to subsequent lines and checks every
    /// line plus the final line's same-line suffix.
    AllLinesFlat,
    /// Speculative in-place rendering with fail-fast overflow rollback.
    Adaptive { initial_mode: Mode },
    /// Speculative in-place rendering that commits on the first line break
    /// within width so over-width interior lines do not roll back the outer
    /// choice.
    AdaptiveFirstLine { initial_mode: Mode },
    /// Guaranteed-legal final candidate emitted in `(Mode::Expanded, false)`
    /// without overflow failure.
    Fallback,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::code_renderer) struct Candidate {
    pub(in crate::code_renderer) range: OpRange,
    pub(in crate::code_renderer) fit: CandidateFit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::code_renderer) enum Op {
    Text {
        text: StrSlice,
        width: usize,
        indent_at_line_start: bool,
    },
    EnsureIndent,
    HardLine,
    SoftLine {
        flat_text: StrSlice,
        flat_width: usize,
    },
    IndentDelta {
        delta: isize,
        conditional: bool,
    },
    Group {
        id: GroupId,
        body: OpRange,
        force_break: bool,
    },
    IfBreak {
        group: GroupId,
        broken: OpRange,
        flat: OpRange,
    },
    Choice {
        start: usize,
        len: usize,
    },
    Call {
        range: OpRange,
        scope: CallScope,
    },
    /// Buffer `range` to flush FIFO immediately before the next real line
    /// break, `LineSuffixBoundary`, or end of program.
    LineSuffix {
        range: OpRange,
        width_mode: ResolvedSuffixWidth,
    },
    /// Flush any pending `LineSuffix` entries right here and emit a hard line
    /// break when the queue was non-empty.
    LineSuffixBoundary,
    /// Explicitly forbid flat single-line evaluation for enclosing groups and
    /// flat adaptive candidates.
    BreakParent,
    /// Tabular column break (1-space mandatory or 0-byte optional spacer).
    ColumnBreak {
        optional_spacer: bool,
    },
    /// Open a scoped tabular alignment row.
    TabRowBegin {
        mode: TabRowMode,
    },
    /// Close the innermost tabular alignment row.
    TabRowEnd,
}

#[derive(Debug)]
pub(in crate::code_renderer) struct LayoutProgram {
    strings: String,
    pub(super) ops: Vec<Op>,
    pub(super) candidates: Vec<Candidate>,
    pub(super) groups: Vec<GroupMeta>,
    pub(in crate::code_renderer) root: OpRange,
}

impl Default for LayoutProgram {
    fn default() -> Self {
        Self::new()
    }
}

impl LayoutProgram {
    pub(in crate::code_renderer) fn new() -> Self {
        Self {
            // Reserve index 0 as `" "` for `StrSlice::SPACE`.
            strings: String::from(" "),
            ops: Vec::new(),
            candidates: Vec::new(),
            groups: Vec::new(),
            root: OpRange::EMPTY,
        }
    }

    pub(in crate::code_renderer) fn intern_str(&mut self, text: &str) -> StrSlice {
        debug_assert!(
            !text.contains('\n'),
            "layout IR text slices must be single-line"
        );
        if text.is_empty() {
            return StrSlice::EMPTY;
        }
        if text == " " {
            return StrSlice::SPACE;
        }
        let start = self.strings.len();
        let len = text.len();
        self.strings.push_str(text);
        StrSlice { start, len }
    }

    pub(super) fn str(&self, slice: StrSlice) -> &str {
        &self.strings[slice.start..slice.start + slice.len]
    }

    pub(in crate::code_renderer) fn push_ops(
        &mut self,
        ops: impl IntoIterator<Item = Op>,
    ) -> OpRange {
        let start = self.ops.len();
        self.ops.extend(ops);
        let len = self.ops.len() - start;
        OpRange { start, len }
    }

    #[cfg(test)]
    pub(in crate::code_renderer) fn push_cyclic_call_pair_for_test(
        &mut self,
    ) -> (OpRange, OpRange) {
        let start = self.ops.len();
        let range_a = OpRange { start, len: 1 };
        let range_b = OpRange {
            start: start + 1,
            len: 1,
        };
        self.ops.push(Op::Call {
            range: range_b,
            scope: CallScope::Plain,
        });
        self.ops.push(Op::Call {
            range: range_a,
            scope: CallScope::Plain,
        });
        (range_a, range_b)
    }

    pub(in crate::code_renderer) fn push_candidates(
        &mut self,
        candidates: &[Candidate],
    ) -> Result<(usize, usize), SigilStitchError> {
        let start = self.candidates.len();
        let len = candidates.len();
        let valid_shape = !candidates.is_empty()
            && matches!(
                candidates.last().map(|c| c.fit),
                Some(CandidateFit::Fallback)
            )
            && candidates[..len - 1]
                .iter()
                .all(|c| !matches!(c.fit, CandidateFit::Fallback));
        if !valid_shape {
            return Err(RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::MalformedChoice { start, len },
            }
            .into());
        }
        self.candidates.extend_from_slice(candidates);
        for offset in 0..len {
            let candidate_index = start + offset;
            let candidate = self.candidates[candidate_index];
            if matches!(candidate.fit, CandidateFit::AllLines) {
                self.validate_all_lines_candidate(candidate_index, candidate.range)?;
            }
        }
        Ok((start, len))
    }

    pub(in crate::code_renderer) fn reserve_group(&mut self) -> GroupId {
        let id = self.groups.len();
        self.groups.push(GroupMeta {
            flat_summary: FlatSummary::Unknown,
            expanded_inline_summary: FlatSummary::Unknown,
        });
        GroupId(id)
    }

    pub(in crate::code_renderer) fn finalize_group(
        &mut self,
        id: GroupId,
        body: OpRange,
        force_break: bool,
    ) {
        let flat_summary = if force_break {
            FlatSummary::Impossible
        } else {
            compute_group_summary(self, body, id, false)
        };
        let expanded_inline_summary = compute_group_summary(self, body, id, true);
        self.groups[id.0] = GroupMeta {
            flat_summary,
            expanded_inline_summary,
        };
    }

    /// Finalize a forced group known by construction to emit an unconditional
    /// `Op::HardLine` (such as a forced wrapped fallback candidate).
    pub(super) fn finalize_forced_multiline_group(&mut self, id: GroupId) {
        self.groups[id.0] = GroupMeta {
            flat_summary: FlatSummary::Impossible,
            expanded_inline_summary: FlatSummary::Impossible,
        };
    }

    /// Validate all structural invariants that must hold before evaluation:
    /// - every `Op::Choice` references a non-empty, in-bounds candidate slice
    ///   terminated by a single `Fallback` candidate;
    /// - every `AllLines` candidate is deterministic and acyclic;
    /// - every `Op::LineSuffix` body contains only whitelisted flat ops
    ///   (`Text`, `HardLine`, `EnsureIndent`, `Call(Plain)`) and no nested
    ///   suffixes or boundaries;
    /// - whenever the program contains `Op::Call`, the entire reachable call
    ///   graph is acyclic.
    pub(super) fn validate_program(&self) -> Result<(), SigilStitchError> {
        debug_assert!(self.root.end() <= self.ops.len());
        self.validate_choices()?;
        let has_calls = self.ops.iter().any(|op| matches!(op, Op::Call { .. }));
        let has_suffixes = self
            .ops
            .iter()
            .any(|op| matches!(op, Op::LineSuffix { .. }));
        let has_tab_rows = self
            .ops
            .iter()
            .any(|op| matches!(op, Op::TabRowBegin { .. } | Op::TabRowEnd));
        if has_calls || has_suffixes || has_tab_rows {
            self.validate_graph_and_suffixes()?;
        }
        self.validate_all_lines_candidates()?;
        Ok(())
    }

    fn validate_choices(&self) -> Result<(), SigilStitchError> {
        for op in &self.ops {
            if let Op::Choice { start, len } = *op {
                let end = start.checked_add(len);
                let valid = len > 0
                    && end.is_some_and(|e| e <= self.candidates.len())
                    && matches!(self.candidates[start + len - 1].fit, CandidateFit::Fallback)
                    && self.candidates[start..start + len - 1]
                        .iter()
                        .all(|c| !matches!(c.fit, CandidateFit::Fallback));
                if !valid {
                    return Err(RenderError::InternalLayoutInvariant {
                        violation: LayoutInvariantViolation::MalformedChoice { start, len },
                    }
                    .into());
                }
            }
        }
        Ok(())
    }

    fn validate_all_lines_candidates(&self) -> Result<(), SigilStitchError> {
        for (candidate_index, candidate) in self.candidates.iter().enumerate() {
            if matches!(candidate.fit, CandidateFit::AllLines) {
                self.validate_all_lines_candidate(candidate_index, candidate.range)?;
            }
        }
        Ok(())
    }

    /// Single iterative 3-color DFS validating both call-graph acyclicity and
    /// `Op::LineSuffix` body restrictions. Visit keys include `in_suffix` so a
    /// range shared via `Op::Call` both inside and outside a suffix is checked
    /// in both contexts without false positives or missed rejections.
    fn validate_graph_and_suffixes(&self) -> Result<(), SigilStitchError> {
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum VisitState {
            Visiting,
            Validated,
        }

        enum Frame {
            Enter {
                range: OpRange,
                trigger_op: usize,
                in_suffix: bool,
            },
            Exit {
                range: OpRange,
                in_suffix: bool,
            },
        }

        let mut states: HashMap<(usize, usize, bool), VisitState> = HashMap::new();
        let mut stack = vec![Frame::Enter {
            range: self.root,
            trigger_op: self.root.start,
            in_suffix: false,
        }];

        while let Some(frame) = stack.pop() {
            match frame {
                Frame::Exit { range, in_suffix } => {
                    states.insert((range.start, range.len, in_suffix), VisitState::Validated);
                }
                Frame::Enter {
                    range,
                    trigger_op,
                    in_suffix,
                } => {
                    let key = (range.start, range.len, in_suffix);
                    match states.get(&key) {
                        Some(VisitState::Validated) => continue,
                        Some(VisitState::Visiting) => {
                            return Err(RenderError::InternalLayoutInvariant {
                                violation: LayoutInvariantViolation::CyclicCallGraph {
                                    op_index: trigger_op,
                                },
                            }
                            .into());
                        }
                        None => {}
                    }
                    states.insert(key, VisitState::Visiting);
                    stack.push(Frame::Exit { range, in_suffix });

                    debug_assert!(range.end() <= self.ops.len());
                    let mut tab_row_depth: usize = 0;
                    for (offset, op) in self.ops[range.start..range.end()].iter().enumerate() {
                        let op_index = range.start + offset;
                        if in_suffix {
                            match *op {
                                Op::Text { .. }
                                | Op::EnsureIndent
                                | Op::HardLine
                                | Op::ColumnBreak { .. } => {}
                                Op::Call {
                                    range: target,
                                    scope: CallScope::Plain,
                                } => {
                                    stack.push(Frame::Enter {
                                        range: target,
                                        trigger_op: op_index,
                                        in_suffix: true,
                                    });
                                }
                                Op::SoftLine { .. }
                                | Op::IndentDelta { .. }
                                | Op::Group { .. }
                                | Op::IfBreak { .. }
                                | Op::Choice { .. }
                                | Op::Call {
                                    scope: CallScope::Indented { .. },
                                    ..
                                }
                                | Op::LineSuffix { .. }
                                | Op::LineSuffixBoundary
                                | Op::BreakParent
                                | Op::TabRowBegin { .. }
                                | Op::TabRowEnd => {
                                    return Err(RenderError::InternalLayoutInvariant {
                                        violation:
                                            LayoutInvariantViolation::DisallowedLineSuffixOp {
                                                op_index,
                                            },
                                    }
                                    .into());
                                }
                            }
                            continue;
                        }

                        match *op {
                            Op::Group { body, .. } => {
                                stack.push(Frame::Enter {
                                    range: body,
                                    trigger_op: op_index,
                                    in_suffix: false,
                                });
                            }
                            Op::Call { range: target, .. } => {
                                stack.push(Frame::Enter {
                                    range: target,
                                    trigger_op: op_index,
                                    in_suffix: false,
                                });
                            }
                            Op::IfBreak { broken, flat, .. } => {
                                stack.push(Frame::Enter {
                                    range: flat,
                                    trigger_op: op_index,
                                    in_suffix: false,
                                });
                                stack.push(Frame::Enter {
                                    range: broken,
                                    trigger_op: op_index,
                                    in_suffix: false,
                                });
                            }
                            Op::Choice { start, len } => {
                                debug_assert!(start + len <= self.candidates.len());
                                for candidate in &self.candidates[start..start + len] {
                                    stack.push(Frame::Enter {
                                        range: candidate.range,
                                        trigger_op: op_index,
                                        in_suffix: false,
                                    });
                                }
                            }
                            Op::LineSuffix { range: target, .. } => {
                                stack.push(Frame::Enter {
                                    range: target,
                                    trigger_op: op_index,
                                    in_suffix: true,
                                });
                            }
                            Op::TabRowBegin { .. } => {
                                tab_row_depth = tab_row_depth.checked_add(1).ok_or(
                                    RenderError::OutputCapacityOverflow {
                                        path: RenderPath::Layout,
                                        kind: RenderCapacityOverflow::OutputBuffer,
                                    },
                                )?;
                            }
                            Op::TabRowEnd => {
                                let Some(next) = tab_row_depth.checked_sub(1) else {
                                    return Err(RenderError::UnmatchedLayoutEnd {
                                        path: RenderPath::Layout,
                                    }
                                    .into());
                                };
                                tab_row_depth = next;
                            }
                            Op::Text { .. }
                            | Op::EnsureIndent
                            | Op::HardLine
                            | Op::SoftLine { .. }
                            | Op::IndentDelta { .. }
                            | Op::LineSuffixBoundary
                            | Op::BreakParent
                            | Op::ColumnBreak { .. } => {}
                        }
                    }
                    if tab_row_depth != 0 {
                        return Err(RenderError::UnclosedGroup {
                            path: RenderPath::Layout,
                        }
                        .into());
                    }
                }
            }
        }
        Ok(())
    }

    /// Return `true` when `root_range` contains only mode-independent ops
    /// (`Text`, `EnsureIndent`, `HardLine`, `IndentDelta { conditional: false }`,
    /// `Call(Plain)`, and nested trivially-deterministic `Group`s), meaning an
    /// `Op::Group { force_break: false }` wrapping it behaves identically under
    /// `Flat` and `Expanded` regardless of optional group inlining.
    fn is_trivially_deterministic_group_body(&self, root_range: OpRange) -> bool {
        let mut visited: HashMap<(usize, usize), bool> = HashMap::new();
        let mut stack = vec![root_range];
        while let Some(range) = stack.pop() {
            let key = (range.start, range.len);
            if visited.contains_key(&key) {
                continue;
            }
            visited.insert(key, true);
            debug_assert!(range.end() <= self.ops.len());
            for op in &self.ops[range.start..range.end()] {
                match *op {
                    Op::Text { .. }
                    | Op::EnsureIndent
                    | Op::HardLine
                    | Op::LineSuffix { .. }
                    | Op::ColumnBreak { .. }
                    | Op::TabRowBegin { .. }
                    | Op::TabRowEnd
                    | Op::IndentDelta {
                        conditional: false, ..
                    } => {}
                    Op::Group { body, .. } => stack.push(body),
                    Op::Call {
                        range: target,
                        scope: CallScope::Plain,
                    } => stack.push(target),
                    Op::SoftLine { .. }
                    | Op::IndentDelta {
                        conditional: true, ..
                    }
                    | Op::IfBreak { .. }
                    | Op::Choice { .. }
                    | Op::Call {
                        scope: CallScope::Indented { .. },
                        ..
                    }
                    | Op::LineSuffixBoundary
                    | Op::BreakParent => return false,
                }
            }
        }
        true
    }

    /// Validate a single `AllLines` candidate with an iterative 3-color DFS so
    /// shared DAGs run in linear time while cycles and nested dynamic choices
    /// (including inside `force_break: true` groups) are rejected.
    ///
    /// Trivially-deterministic groups (such as un-inlined `Nested` wrappers
    /// around terminal lowered `TypeRef`s) are accepted so enabling or
    /// disabling group inlining never changes `AllLines` validity.
    pub(in crate::code_renderer) fn validate_all_lines_candidate(
        &self,
        candidate_index: usize,
        root_range: OpRange,
    ) -> Result<(), SigilStitchError> {
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum VisitState {
            Visiting,
            Validated,
        }

        enum Frame {
            Enter { range: OpRange, trigger_op: usize },
            Exit(OpRange),
        }

        let mut states: HashMap<(usize, usize), VisitState> = HashMap::new();
        let mut stack = vec![Frame::Enter {
            range: root_range,
            trigger_op: root_range.start,
        }];

        while let Some(frame) = stack.pop() {
            match frame {
                Frame::Exit(range) => {
                    states.insert((range.start, range.len), VisitState::Validated);
                }
                Frame::Enter { range, trigger_op } => {
                    let key = (range.start, range.len);
                    match states.get(&key) {
                        Some(VisitState::Validated) => continue,
                        Some(VisitState::Visiting) => {
                            return Err(RenderError::InternalLayoutInvariant {
                                violation: LayoutInvariantViolation::CyclicCallGraph {
                                    op_index: trigger_op,
                                },
                            }
                            .into());
                        }
                        None => {}
                    }
                    states.insert(key, VisitState::Visiting);
                    stack.push(Frame::Exit(range));

                    debug_assert!(range.end() <= self.ops.len());
                    for (offset, op) in self.ops[range.start..range.end()].iter().enumerate() {
                        let op_index = range.start + offset;
                        match *op {
                            Op::Choice { .. } => {
                                return Err(RenderError::InternalLayoutInvariant {
                                    violation: LayoutInvariantViolation::DynamicAllLinesCandidate {
                                        candidate_index,
                                        op_index,
                                    },
                                }
                                .into());
                            }
                            Op::Group {
                                id,
                                force_break: false,
                                body,
                            } => {
                                if !self.is_trivially_deterministic_group_body(body)
                                    || self.ops.iter().any(|candidate_op| {
                                        matches!(candidate_op, Op::IfBreak { group, .. } if *group == id)
                                    })
                                {
                                    return Err(RenderError::InternalLayoutInvariant {
                                        violation:
                                            LayoutInvariantViolation::DynamicAllLinesCandidate {
                                                candidate_index,
                                                op_index,
                                            },
                                    }
                                    .into());
                                }
                                stack.push(Frame::Enter {
                                    range: body,
                                    trigger_op: op_index,
                                });
                            }
                            Op::Group {
                                force_break: true,
                                body,
                                ..
                            } => {
                                stack.push(Frame::Enter {
                                    range: body,
                                    trigger_op: op_index,
                                });
                            }
                            Op::Call { range: target, .. } => {
                                stack.push(Frame::Enter {
                                    range: target,
                                    trigger_op: op_index,
                                });
                            }
                            Op::IfBreak { broken, flat, .. } => {
                                stack.push(Frame::Enter {
                                    range: flat,
                                    trigger_op: op_index,
                                });
                                stack.push(Frame::Enter {
                                    range: broken,
                                    trigger_op: op_index,
                                });
                            }
                            Op::LineSuffix { range: target, .. } => {
                                stack.push(Frame::Enter {
                                    range: target,
                                    trigger_op: op_index,
                                });
                            }
                            Op::Text { .. }
                            | Op::EnsureIndent
                            | Op::HardLine
                            | Op::SoftLine { .. }
                            | Op::IndentDelta { .. }
                            | Op::LineSuffixBoundary
                            | Op::BreakParent
                            | Op::ColumnBreak { .. }
                            | Op::TabRowBegin { .. }
                            | Op::TabRowEnd => {}
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/// Non-recursive O(ops) summary for one finalized group body.
///
/// Child `Op::Group` nodes are resolved in O(1) from their finalized `GroupMeta`.
/// Only `Op::IfBreak` referencing `own_group` is scanned inline; non-self
/// `IfBreak`, `Op::Call`, `Op::Choice`, and `Op::LineSuffix` immediately stop
/// summary computation with `FlatSummary::Unknown` so neither outputs nor errors
/// can diverge from exact probing.
fn compute_group_summary(
    program: &LayoutProgram,
    body: OpRange,
    own_group: GroupId,
    expanded_self: bool,
) -> FlatSummary {
    debug_assert!(body.end() <= program.ops.len());
    let mut total: usize = 0;
    let mut stack = vec![(body.start, body.end())];
    let step_limit = program.ops.len().saturating_add(1);
    let mut steps: usize = 0;

    while let Some((mut start, end)) = stack.pop() {
        while start < end {
            steps += 1;
            if steps > step_limit {
                return FlatSummary::Unknown;
            }
            let op = program.ops[start];
            start += 1;

            match op {
                Op::Text { width, .. } => {
                    total = total.saturating_add(width);
                }
                Op::ColumnBreak { optional_spacer } => {
                    if !optional_spacer {
                        total = total.saturating_add(1);
                    }
                }
                Op::EnsureIndent
                | Op::IndentDelta { .. }
                | Op::LineSuffixBoundary
                | Op::TabRowBegin { .. }
                | Op::TabRowEnd => {}
                Op::HardLine | Op::BreakParent => return FlatSummary::Impossible,
                Op::SoftLine { flat_width, .. } => {
                    if expanded_self {
                        return FlatSummary::Impossible;
                    }
                    total = total.saturating_add(flat_width);
                }
                Op::Group {
                    id, force_break, ..
                } => {
                    let Some(meta) = program.groups.get(id.0) else {
                        return FlatSummary::Unknown;
                    };
                    let child = if force_break {
                        meta.expanded_inline_summary
                    } else {
                        meta.flat_summary
                    };
                    match child {
                        FlatSummary::Impossible => return FlatSummary::Impossible,
                        FlatSummary::Unknown => return FlatSummary::Unknown,
                        FlatSummary::LowerBound(width) => {
                            total = total.saturating_add(width);
                        }
                    }
                }
                Op::IfBreak {
                    group,
                    broken,
                    flat,
                } => {
                    if group == own_group {
                        if start < end {
                            stack.push((start, end));
                        }
                        let selected = if expanded_self { broken } else { flat };
                        if !selected.is_empty() {
                            debug_assert!(selected.end() <= program.ops.len());
                            stack.push((selected.start, selected.end()));
                        }
                        break;
                    }
                    return FlatSummary::Unknown;
                }
                Op::Call { .. } | Op::Choice { .. } | Op::LineSuffix { .. } => {
                    return FlatSummary::Unknown;
                }
            }
        }
    }

    FlatSummary::LowerBound(total)
}
