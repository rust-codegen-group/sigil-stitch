#[cfg(not(test))]
mod engine;
#[cfg(test)]
pub(super) mod engine;
#[cfg(not(test))]
mod ir;
#[cfg(test)]
pub(super) mod ir;

use super::{LayoutGroup, RenderAdapter, ResolvedSuffixWidth, text_display_width};
use crate::code_node::{
    CandidateEdgeWrap, ChoiceRecipe, CoupledEdgeShape, GroupEdgeMode, GroupRecipe, LayoutBlock,
    LayoutBreakMode, LayoutGroupMode, LayoutRecipe, LeadingCandidateFit, SuffixBreakPolicy,
    TabColumnKind, TabRowMode, TrailingCommaPolicy,
};
use crate::error::{LayoutInvariantViolation, RenderError, RenderPath, SigilStitchError};
use crate::lang::CommentLayout;
use ir::{CallScope, Candidate, CandidateFit, GroupId, LayoutProgram, Mode, Op, OpRange, StrSlice};

#[derive(Clone, Copy, PartialEq, Eq)]
enum IndentationPolicy {
    Structured,
    OpaqueContinuation,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WidthPolicy {
    Display,
    Ignored,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FrameKind {
    Group,
    LayoutGroup,
    AdoptedTail {
        group_id: GroupId,
        force_break: bool,
    },
    Choice {
        cascade_from: Option<GroupId>,
    },
    LineSuffix {
        width_mode: ResolvedSuffixWidth,
        break_policy: SuffixBreakPolicy,
        leading_tab_column: bool,
    },
    CascadeIndentTail,
}

struct Frame {
    ops: Vec<Op>,
    layout: LayoutGroup,
    break_mode: LayoutBreakMode,
    custom_flat_break: Option<(StrSlice, usize)>,
    kind: FrameKind,
    force_break: bool,
    propagates_break: bool,
    has_direct_break_parent: bool,
    wrapper_conditional_indent: usize,
    body_conditional_indent: usize,
    last_trailing_break_index: Option<usize>,
    reserved_group_id: Option<GroupId>,
}

impl Frame {
    fn is_layout_indent_scope(&self) -> bool {
        matches!(
            self.kind,
            FrameKind::LayoutGroup | FrameKind::AdoptedTail { .. } | FrameKind::Choice { .. }
        )
    }

    fn tracks_conditional_indent(&self) -> bool {
        matches!(
            self.kind,
            FrameKind::LayoutGroup | FrameKind::AdoptedTail { .. }
        )
    }
}

struct CandidateRangeSpec<'a> {
    prefix: &'a str,
    suffix: &'a str,
    edge_wrap: CandidateEdgeWrap,
    trailing_separator: Option<&'a str>,
    cascade_guard: Option<(GroupId, Option<&'a str>)>,
}

pub(super) struct LayoutAdapter {
    indent_unit: String,
    indent_unit_width: usize,
    width: usize,
    indent_depth: usize,
    non_choice_conditional_indent: u128,
    enable_group_inlining: bool,
    pending_cascade_group: Option<GroupId>,
    capture_next_choice_group: bool,
    cascade_indent_tails: Vec<(Vec<GroupId>, usize)>,
    program: LayoutProgram,
    frames: Vec<Frame>,
}

impl LayoutAdapter {
    pub(super) fn new(indent_unit: &str, width: usize) -> Self {
        Self {
            indent_unit: indent_unit.to_owned(),
            indent_unit_width: text_display_width(indent_unit),
            width,
            indent_depth: 0,
            non_choice_conditional_indent: 0,
            enable_group_inlining: true,
            pending_cascade_group: None,
            capture_next_choice_group: false,
            cascade_indent_tails: Vec::new(),
            program: LayoutProgram::new(),
            frames: vec![Frame {
                ops: Vec::new(),
                layout: LayoutGroup::IndependentBreaks,
                break_mode: LayoutBreakMode::Space,
                custom_flat_break: None,
                kind: FrameKind::Group,
                force_break: false,
                propagates_break: false,
                has_direct_break_parent: false,
                wrapper_conditional_indent: 0,
                body_conditional_indent: 0,
                last_trailing_break_index: None,
                reserved_group_id: None,
            }],
        }
    }

    #[cfg(test)]
    pub(super) fn with_group_inlining(mut self, enabled: bool) -> Self {
        self.enable_group_inlining = enabled;
        self
    }

    #[cfg(test)]
    pub(super) fn set_indent_depth_for_test(&mut self, depth: usize) {
        self.indent_depth = depth;
    }

    #[cfg(test)]
    pub(super) fn set_layout_indent_for_test(&mut self, depth: usize) {
        if let Some(frame) = self.frames.last_mut() {
            if frame.tracks_conditional_indent() {
                self.non_choice_conditional_indent = self
                    .non_choice_conditional_indent
                    .checked_sub(frame.body_conditional_indent as u128)
                    .expect("non-choice conditional indent matches open layout frames")
                    + depth as u128;
            }
            frame.body_conditional_indent = depth;
        }
    }

    #[cfg(test)]
    pub(super) fn compile_program(mut self) -> Result<LayoutProgram, SigilStitchError> {
        if self.frames.len() != 1 {
            return Err(RenderError::UnclosedGroup { path: Self::PATH }.into());
        }
        let root_frame = self.frames.pop().expect("root frame checked");
        self.program.root = self.program.push_ops(root_frame.ops);
        Ok(self.program)
    }

    pub(super) fn finish(self) -> Result<String, SigilStitchError> {
        if self.frames.len() != 1 {
            return Err(RenderError::UnclosedGroup { path: Self::PATH }.into());
        }
        let indent_unit = self.indent_unit;
        let indent_unit_width = self.indent_unit_width;
        let width = self.width;
        let mut program = self.program;
        let mut frames = self.frames;
        let root_frame = frames.pop().expect("root frame checked");
        program.root = program.push_ops(root_frame.ops);
        engine::render(&program, &indent_unit, indent_unit_width, width)
    }

    fn emit_op(&mut self, op: Op, clears_trailing_break: bool) {
        if let Some(frame) = self.frames.last_mut() {
            frame.ops.push(op);
            if clears_trailing_break {
                frame.last_trailing_break_index = None;
            }
        }
    }

    fn clear_trailing_break(&mut self) {
        if let Some(frame) = self.frames.last_mut() {
            frame.last_trailing_break_index = None;
        }
    }

    fn push_split_text(
        &mut self,
        text: &str,
        indentation: IndentationPolicy,
        width_policy: WidthPolicy,
    ) {
        if text.is_empty() {
            return;
        }
        let Some(frame) = self.frames.last_mut() else {
            return;
        };
        push_split_text_into(
            &mut self.program,
            &mut frame.ops,
            text,
            indentation,
            width_policy,
        );
        frame.last_trailing_break_index = None;
    }

    fn push_structured_ops_into(&mut self, target: &mut Vec<Op>, text: &str) {
        push_split_text_into(
            &mut self.program,
            target,
            text,
            IndentationPolicy::Structured,
            WidthPolicy::Display,
        );
    }

    fn check_continuation_depth(
        &self,
        extra_conditional: usize,
    ) -> Result<usize, SigilStitchError> {
        let total = self.non_choice_conditional_indent + extra_conditional as u128;
        usize::try_from(total)
            .ok()
            .and_then(|conditional| self.indent_depth.checked_add(conditional))
            .ok_or_else(|| RenderError::ContinuationIndentOverflow.into())
    }

    fn continuation_depth(&self) -> Result<usize, SigilStitchError> {
        self.check_continuation_depth(0)
    }

    fn emit_soft_break_with_slice(
        &mut self,
        flat_text: StrSlice,
        flat_width: usize,
        record_trailing_break: bool,
    ) -> Result<(), SigilStitchError> {
        let _ = self.continuation_depth()?;
        let Some(frame) = self.frames.last() else {
            return Ok(());
        };
        let soft = Op::SoftLine {
            flat_text,
            flat_width,
        };
        let op = match frame.layout {
            LayoutGroup::IndependentBreaks => {
                let force_break = frame.force_break;
                let id = self.program.reserve_group();
                let body = self.program.push_ops([soft]);
                self.program.finalize_group(id, body, force_break);
                Op::Group {
                    id,
                    body,
                    force_break,
                }
            }
            LayoutGroup::ConsistentBreaks => soft,
        };
        if let Some(frame) = self.frames.last_mut() {
            let index = frame.ops.len();
            frame.ops.push(op);
            if record_trailing_break {
                frame.last_trailing_break_index = Some(index);
            }
        }
        Ok(())
    }

    fn build_branch_ops(
        &mut self,
        group_id: Option<GroupId>,
        force_break: bool,
        flat_text: &str,
        broken_text: &str,
    ) -> Vec<Op> {
        if force_break {
            let mut ops = Vec::new();
            self.push_structured_ops_into(&mut ops, broken_text);
            return ops;
        }
        if flat_text == broken_text {
            let mut ops = Vec::new();
            self.push_structured_ops_into(&mut ops, flat_text);
            return ops;
        }
        let group = group_id.expect("asymmetric delimiters require a group id");
        let mut flat_ops = Vec::new();
        self.push_structured_ops_into(&mut flat_ops, flat_text);
        let flat_range = self.program.push_ops(flat_ops);

        let mut broken_ops = Vec::new();
        self.push_structured_ops_into(&mut broken_ops, broken_text);
        let broken_range = self.program.push_ops(broken_ops);

        vec![Op::IfBreak {
            group,
            broken: broken_range,
            flat: flat_range,
        }]
    }

    fn trailing_separator_op(
        &mut self,
        group_id: Option<GroupId>,
        force_break: bool,
        policy: TrailingCommaPolicy,
        separator: &str,
    ) -> Option<Op> {
        if policy == TrailingCommaPolicy::Never || separator.is_empty() {
            return None;
        }
        let mut sep_ops = Vec::new();
        self.push_structured_ops_into(&mut sep_ops, separator);
        if force_break {
            if sep_ops.len() == 1 {
                return sep_ops.pop();
            }
            let range = self.program.push_ops(sep_ops);
            return Some(Op::Call {
                range,
                scope: CallScope::Plain,
            });
        }
        let group = group_id.expect("conditional trailing separator requires a group id");
        let broken_range = self.program.push_ops(sep_ops);
        Some(Op::IfBreak {
            group,
            broken: broken_range,
            flat: OpRange::EMPTY,
        })
    }

    /// Build a body reference with an optional trailing separator placed before
    /// any direct trailing soft break (`last_trailing_break_index`) without
    /// duplicating body operations.
    fn build_body_call_with_separator(
        &mut self,
        body_range: OpRange,
        last_trailing_break_index: Option<usize>,
        trailing_separator: Option<&str>,
    ) -> Option<OpRange> {
        let Some(separator) = trailing_separator.filter(|s| !s.is_empty()) else {
            return (!body_range.is_empty()).then_some(body_range);
        };
        let mut wrapped_body = Vec::new();
        if let Some(insert_at) = last_trailing_break_index {
            let (prefix_body, suffix_body) = body_range.split_at(insert_at);
            if !prefix_body.is_empty() {
                wrapped_body.push(Op::Call {
                    range: prefix_body,
                    scope: CallScope::Plain,
                });
            }
            self.push_structured_ops_into(&mut wrapped_body, separator);
            if !suffix_body.is_empty() {
                wrapped_body.push(Op::Call {
                    range: suffix_body,
                    scope: CallScope::Plain,
                });
            }
        } else {
            if !body_range.is_empty() {
                wrapped_body.push(Op::Call {
                    range: body_range,
                    scope: CallScope::Plain,
                });
            }
            self.push_structured_ops_into(&mut wrapped_body, separator);
        }
        Some(self.program.push_ops(wrapped_body))
    }

    fn compile_candidate_range(
        &mut self,
        body_range: OpRange,
        last_trailing_break_index: Option<usize>,
        spec: CandidateRangeSpec<'_>,
    ) -> Result<OpRange, SigilStitchError> {
        let leading_guard_op = match spec.cascade_guard {
            Some((group, None)) => {
                let broken = self.program.push_ops([Op::BreakParent]);
                Some(Op::IfBreak {
                    group,
                    broken,
                    flat: OpRange::EMPTY,
                })
            }
            _ => None,
        };
        let suffix_ops = match spec.cascade_guard {
            Some((group, Some(broken_suffix))) => {
                self.build_branch_ops(Some(group), false, spec.suffix, broken_suffix)
            }
            _ => {
                let mut ops = Vec::new();
                self.push_structured_ops_into(&mut ops, spec.suffix);
                ops
            }
        };

        match spec.edge_wrap {
            CandidateEdgeWrap::None => {
                let mut ops = Vec::new();
                if let Some(guard) = leading_guard_op {
                    ops.push(guard);
                }
                self.push_structured_ops_into(&mut ops, spec.prefix);
                if let Some(range) = self.build_body_call_with_separator(
                    body_range,
                    last_trailing_break_index,
                    spec.trailing_separator,
                ) {
                    ops.push(Op::Call {
                        range,
                        scope: CallScope::Plain,
                    });
                }
                ops.extend(suffix_ops);
                Ok(self.program.push_ops(ops))
            }
            CandidateEdgeWrap::HardLineIndented {
                extra_indent,
                break_before_suffix,
            } => {
                let _ = self
                    .indent_depth
                    .checked_add(extra_indent)
                    .ok_or(RenderError::ContinuationIndentOverflow)?;
                let mut wrapped_ops = Vec::new();
                if let Some(guard) = leading_guard_op {
                    wrapped_ops.push(guard);
                }
                self.push_structured_ops_into(&mut wrapped_ops, spec.prefix);
                wrapped_ops.push(Op::HardLine);
                if let Some(range) = self.build_body_call_with_separator(
                    body_range,
                    last_trailing_break_index,
                    spec.trailing_separator,
                ) {
                    wrapped_ops.push(Op::Call {
                        range,
                        scope: CallScope::Indented {
                            extra_base_indent: extra_indent,
                            promote_continuation: false,
                        },
                    });
                }
                if break_before_suffix {
                    wrapped_ops.push(Op::HardLine);
                }
                wrapped_ops.extend(suffix_ops);
                let wrapped_inner = self.program.push_ops(wrapped_ops);
                Ok(self.program.push_ops([Op::Call {
                    range: wrapped_inner,
                    scope: CallScope::Indented {
                        extra_base_indent: 0,
                        promote_continuation: true,
                    },
                }]))
            }
        }
    }

    fn finish_choice_layout(
        &mut self,
        choice: &ChoiceRecipe,
        cascade_from: Option<GroupId>,
        frame: Frame,
    ) -> Result<(), SigilStitchError> {
        let choice_group_id = frame.reserved_group_id;
        let body_range = self.program.push_ops(frame.ops);
        let fallback_range = self.compile_candidate_range(
            body_range,
            frame.last_trailing_break_index,
            CandidateRangeSpec {
                prefix: &choice.fallback.prefix,
                suffix: &choice.fallback.suffix,
                edge_wrap: choice.fallback.edge_wrap,
                trailing_separator: choice.fallback.trailing_separator.as_deref(),
                cascade_guard: None,
            },
        )?;

        // Choices stop upward `propagates_break` propagation (so an inner broken
        // group with a trailing comment still allows an enclosing hugging choice
        // to keep its outer delimiters compact if it fits).
        if choice.force_fallback {
            let id = choice_group_id.unwrap_or_else(|| self.program.reserve_group());
            match choice.fallback.edge_wrap {
                CandidateEdgeWrap::HardLineIndented { .. } => {
                    self.program.finalize_forced_multiline_group(id);
                }
                CandidateEdgeWrap::None => {
                    self.program.finalize_group(id, fallback_range, true);
                }
            }
            self.emit_op(
                Op::Group {
                    id,
                    body: fallback_range,
                    force_break: true,
                },
                true,
            );
            return Ok(());
        }

        let mut candidates = Vec::with_capacity(choice.leading.len() + 1);
        for (index, candidate) in choice.leading.iter().enumerate() {
            let cascade_guard = if index == 0 {
                cascade_from.map(|group| (group, choice.cascade_broken_suffix.as_deref()))
            } else {
                None
            };
            let raw_range = self.compile_candidate_range(
                body_range,
                frame.last_trailing_break_index,
                CandidateRangeSpec {
                    prefix: &candidate.prefix,
                    suffix: &candidate.suffix,
                    edge_wrap: candidate.edge_wrap,
                    trailing_separator: candidate.trailing_separator.as_deref(),
                    cascade_guard,
                },
            )?;
            let fit = match candidate.fit {
                LeadingCandidateFit::Flat => CandidateFit::Flat,
                LeadingCandidateFit::AllLines => CandidateFit::AllLines,
                LeadingCandidateFit::AllLinesFlat => CandidateFit::AllLinesFlat,
                LeadingCandidateFit::Adaptive {
                    flat_body_soft_breaks,
                } => CandidateFit::Adaptive {
                    initial_mode: if flat_body_soft_breaks {
                        Mode::Flat
                    } else {
                        Mode::Expanded
                    },
                },
                LeadingCandidateFit::AdaptiveFirstLine {
                    flat_body_soft_breaks,
                } => CandidateFit::AdaptiveFirstLine {
                    initial_mode: if flat_body_soft_breaks {
                        Mode::Flat
                    } else {
                        Mode::Expanded
                    },
                },
            };
            let range = if let Some(id) = choice_group_id {
                let force_break = matches!(
                    candidate.fit,
                    LeadingCandidateFit::AllLines
                        | LeadingCandidateFit::Adaptive {
                            flat_body_soft_breaks: false
                        }
                        | LeadingCandidateFit::AdaptiveFirstLine {
                            flat_body_soft_breaks: false
                        }
                );
                self.program.push_ops([Op::Group {
                    id,
                    body: raw_range,
                    force_break,
                }])
            } else {
                raw_range
            };
            candidates.push(Candidate { range, fit });
        }
        let fallback_range = if let Some(id) = choice_group_id {
            self.program.push_ops([Op::Group {
                id,
                body: fallback_range,
                force_break: true,
            }])
        } else {
            fallback_range
        };
        candidates.push(Candidate {
            range: fallback_range,
            fit: CandidateFit::Fallback,
        });

        let (start, len) = self.program.push_candidates(&candidates)?;
        self.emit_op(Op::Choice { start, len }, true);
        Ok(())
    }

    fn intern_custom_flat_break(
        &mut self,
        custom: Option<&str>,
    ) -> Result<Option<(StrSlice, usize)>, SigilStitchError> {
        let Some(text) = custom else {
            return Ok(None);
        };
        if text.contains(['\r', '\n', '\0']) {
            return Err(RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::MultilineFlatBreak,
            }
            .into());
        }
        let slice = self.program.intern_str(text);
        Ok(Some((slice, text_display_width(text))))
    }

    fn insert_trailing_separator(
        &mut self,
        frame: &mut Frame,
        group_id: Option<GroupId>,
        force_break: bool,
        policy: TrailingCommaPolicy,
        separator: &str,
    ) {
        if let Some(sep_op) = self.trailing_separator_op(group_id, force_break, policy, separator) {
            if let Some(insert_at) = frame.last_trailing_break_index {
                frame.ops.insert(insert_at, sep_op);
            } else {
                frame.ops.push(sep_op);
            }
        }
    }

    fn take_pending_cascade_ops(&mut self) -> Vec<Op> {
        let Some(group) = self.pending_cascade_group.take() else {
            return Vec::new();
        };
        let broken = self.program.push_ops([Op::BreakParent]);
        vec![Op::IfBreak {
            group,
            broken,
            flat: OpRange::EMPTY,
        }]
    }

    fn collect_trailing_group_spine(&self, source_start: usize) -> Vec<GroupId> {
        let mut ids = Vec::new();
        let Some(slice) = self
            .frames
            .last()
            .and_then(|frame| frame.ops.get(source_start..))
        else {
            return ids;
        };
        let Some((id, mut body)) = slice
            .iter()
            .rev()
            .find(|op| !matches!(op, Op::IndentDelta { .. }))
            .and_then(|op| match op {
                Op::Group { id, body, .. } => Some((*id, *body)),
                _ => None,
            })
        else {
            return ids;
        };
        ids.push(id);
        while let Some((child_id, child_body)) = self.program.ops[body.start()..body.end()]
            .iter()
            .rev()
            .find(|op| !matches!(op, Op::IndentDelta { .. }))
            .and_then(|op| match op {
                Op::Group { id, body, .. } => Some((*id, *body)),
                _ => None,
            })
        {
            ids.push(child_id);
            body = child_body;
        }
        ids
    }

    fn push_open_conditional_edge(ops: &mut Vec<Op>) {
        ops.push(Op::IndentDelta {
            delta: 1,
            conditional: true,
        });
        ops.push(Op::SoftLine {
            flat_text: StrSlice::EMPTY,
            flat_width: 0,
        });
    }

    fn push_close_conditional_edge(ops: &mut Vec<Op>, dedent_body: bool, break_before_close: bool) {
        if dedent_body {
            ops.push(Op::IndentDelta {
                delta: -1,
                conditional: true,
            });
        }
        if break_before_close {
            ops.push(Op::SoftLine {
                flat_text: StrSlice::EMPTY,
                flat_width: 0,
            });
        }
    }

    fn assemble_coupled_group_ops(
        &mut self,
        group: &GroupRecipe,
        shape: Option<&CoupledEdgeShape>,
        mut frame: Frame,
        group_id: Option<GroupId>,
        force_break: bool,
    ) -> Result<Vec<Op>, SigilStitchError> {
        self.insert_trailing_separator(
            &mut frame,
            group_id,
            force_break,
            group.trailing_comma,
            group.trailing_separator(),
        );
        let leading_prefix = shape.map_or("", CoupledEdgeShape::broken_leading_prefix);
        let prefix_ops = self.build_branch_ops(
            group_id,
            force_break,
            &group.flat_prefix,
            &group.broken_prefix,
        );
        let leading_ops = if leading_prefix.is_empty() {
            Vec::new()
        } else {
            self.build_branch_ops(group_id, force_break, "", leading_prefix)
        };
        let suffix_ops = self.build_branch_ops(
            group_id,
            force_break,
            &group.flat_suffix,
            &group.broken_suffix,
        );

        let _ = self.continuation_depth()?;
        let mut combined = Vec::with_capacity(
            prefix_ops.len() + leading_ops.len() + frame.ops.len() + suffix_ops.len() + 4,
        );
        combined.extend(prefix_ops);
        if shape.is_some_and(CoupledEdgeShape::indents_body) {
            Self::push_open_conditional_edge(&mut combined);
        }
        combined.extend(leading_ops);
        combined.extend(frame.ops);
        Self::push_close_conditional_edge(
            &mut combined,
            shape.is_some_and(CoupledEdgeShape::indents_body),
            shape.is_some_and(CoupledEdgeShape::breaks_before_close),
        );
        combined.extend(suffix_ops);
        Ok(combined)
    }

    fn emit_finalized_group(
        &mut self,
        reserved_group_id: Option<GroupId>,
        ops: Vec<Op>,
        force_break: bool,
        propagates_break: bool,
    ) {
        let group_id = reserved_group_id.unwrap_or_else(|| self.program.reserve_group());
        let body = self.program.push_ops(ops);
        self.program.finalize_group(group_id, body, force_break);
        self.emit_op(
            Op::Group {
                id: group_id,
                body,
                force_break,
            },
            true,
        );
        if propagates_break && let Some(parent) = self.frames.last_mut() {
            parent.propagates_break = true;
        }
    }

    fn pop_layout_frame(&mut self, require_layout_group: bool) -> Result<Frame, SigilStitchError> {
        let valid_top = self.frames.last().is_some_and(|frame| {
            if require_layout_group {
                frame.kind == FrameKind::LayoutGroup
            } else {
                matches!(
                    frame.kind,
                    FrameKind::LayoutGroup | FrameKind::Choice { .. }
                )
            }
        });
        if self.frames.len() <= 1 || !valid_top {
            return Err(RenderError::UnmatchedLayoutEnd { path: Self::PATH }.into());
        }
        let top = self.frames.last().expect("layout frame checked");
        if top.body_conditional_indent != 0 {
            return Err(RenderError::UnbalancedLayoutIndent { path: Self::PATH }.into());
        }
        if top.wrapper_conditional_indent > 0 {
            let _ = self.continuation_depth()?;
        }
        let frame = self.frames.pop().expect("layout frame checked");
        if frame.wrapper_conditional_indent > 0 {
            self.non_choice_conditional_indent = self
                .non_choice_conditional_indent
                .checked_sub(frame.wrapper_conditional_indent as u128)
                .expect("wrapper conditional indent matches open layout frames");
        }
        Ok(frame)
    }

    fn finish_group_layout(
        &mut self,
        group: &GroupRecipe,
        mut frame: Frame,
    ) -> Result<(), SigilStitchError> {
        let propagates_break = frame.propagates_break;
        match &group.edge_mode {
            GroupEdgeMode::SeparateInner => {
                // Inner item group owns `group.group_mode`, `group.break_mode`,
                // `group.trailing_comma/separator`.
                let inner_force_break = group.force_break() || propagates_break;
                let inner_needs_if_break = !inner_force_break
                    && group.trailing_comma == TrailingCommaPolicy::IfBroken
                    && !group.trailing_separator().is_empty();
                let inner_reserved_id = frame
                    .reserved_group_id
                    .or_else(|| inner_needs_if_break.then(|| self.program.reserve_group()));
                self.insert_trailing_separator(
                    &mut frame,
                    inner_reserved_id,
                    inner_force_break,
                    group.trailing_comma,
                    group.trailing_separator(),
                );

                let inner_ops = if inner_reserved_id.is_none()
                    && self.enable_group_inlining
                    && !inner_force_break
                    && frame.ops.iter().copied().all(is_inlineable_op)
                {
                    frame.ops
                } else {
                    let inner_id =
                        inner_reserved_id.unwrap_or_else(|| self.program.reserve_group());
                    let inner_body = self.program.push_ops(frame.ops);
                    self.program
                        .finalize_group(inner_id, inner_body, inner_force_break);
                    vec![Op::Group {
                        id: inner_id,
                        body: inner_body,
                        force_break: inner_force_break,
                    }]
                };

                // Outer edge group owns `flat/broken prefix/suffix` and opening/closing
                // `Empty` continuation breaks.
                let outer_force_break = inner_force_break;
                let outer_needs_if_break = !outer_force_break
                    && (group.flat_prefix != group.broken_prefix
                        || group.flat_suffix != group.broken_suffix);
                let outer_reserved_id = outer_needs_if_break.then(|| self.program.reserve_group());

                let prefix_ops = self.build_branch_ops(
                    outer_reserved_id,
                    outer_force_break,
                    &group.flat_prefix,
                    &group.broken_prefix,
                );
                let suffix_ops = self.build_branch_ops(
                    outer_reserved_id,
                    outer_force_break,
                    &group.flat_suffix,
                    &group.broken_suffix,
                );

                let _ = self.continuation_depth()?;
                let mut outer_ops =
                    Vec::with_capacity(prefix_ops.len() + inner_ops.len() + suffix_ops.len() + 4);
                outer_ops.extend(prefix_ops);
                Self::push_open_conditional_edge(&mut outer_ops);
                outer_ops.extend(inner_ops);
                Self::push_close_conditional_edge(&mut outer_ops, true, true);
                outer_ops.extend(suffix_ops);

                self.emit_finalized_group(
                    outer_reserved_id,
                    outer_ops,
                    outer_force_break,
                    propagates_break,
                );
                Ok(())
            }
            GroupEdgeMode::Coupled(shape) => {
                let force_break = group.force_break() || propagates_break;
                let leading_prefix = shape.broken_leading_prefix();
                let needs_if_break = !force_break
                    && (group.flat_prefix != group.broken_prefix
                        || group.flat_suffix != group.broken_suffix
                        || !leading_prefix.is_empty()
                        || (group.trailing_comma == TrailingCommaPolicy::IfBroken
                            && !group.trailing_separator().is_empty()));
                let reserved_group_id = frame
                    .reserved_group_id
                    .or_else(|| needs_if_break.then(|| self.program.reserve_group()));
                let combined = self.assemble_coupled_group_ops(
                    group,
                    Some(shape),
                    frame,
                    reserved_group_id,
                    force_break,
                )?;
                self.emit_finalized_group(
                    reserved_group_id,
                    combined,
                    force_break,
                    propagates_break,
                );
                Ok(())
            }
            GroupEdgeMode::None => {
                let force_break = group.force_break() || propagates_break;
                let needs_if_break = !force_break
                    && (group.flat_prefix != group.broken_prefix
                        || group.flat_suffix != group.broken_suffix
                        || (group.trailing_comma == TrailingCommaPolicy::IfBroken
                            && !group.trailing_separator().is_empty()));
                let reserved_group_id = frame
                    .reserved_group_id
                    .or_else(|| needs_if_break.then(|| self.program.reserve_group()));
                self.insert_trailing_separator(
                    &mut frame,
                    reserved_group_id,
                    force_break,
                    group.trailing_comma,
                    group.trailing_separator(),
                );

                let prefix_ops = self.build_branch_ops(
                    reserved_group_id,
                    force_break,
                    &group.flat_prefix,
                    &group.broken_prefix,
                );
                let suffix_ops = self.build_branch_ops(
                    reserved_group_id,
                    force_break,
                    &group.flat_suffix,
                    &group.broken_suffix,
                );

                let combined = if prefix_ops.is_empty() && suffix_ops.is_empty() {
                    frame.ops
                } else {
                    let mut combined =
                        Vec::with_capacity(prefix_ops.len() + frame.ops.len() + suffix_ops.len());
                    combined.extend(prefix_ops);
                    combined.extend(frame.ops);
                    combined.extend(suffix_ops);
                    combined
                };

                if reserved_group_id.is_none()
                    && !force_break
                    && self.enable_group_inlining
                    && combined.iter().copied().all(is_inlineable_op)
                {
                    if let Some(parent) = self.frames.last_mut() {
                        parent.ops.extend(combined);
                        parent.last_trailing_break_index = None;
                    }
                    return Ok(());
                }

                self.emit_finalized_group(
                    reserved_group_id,
                    combined,
                    force_break,
                    propagates_break,
                );
                Ok(())
            }
        }
    }
}

fn push_split_text_into(
    program: &mut LayoutProgram,
    target: &mut Vec<Op>,
    text: &str,
    indentation: IndentationPolicy,
    width_policy: WidthPolicy,
) {
    if text.is_empty() {
        return;
    }
    for (line_index, line) in text.split('\n').enumerate() {
        if line_index > 0 {
            target.push(Op::HardLine);
        }
        if !line.is_empty() {
            let slice = program.intern_str(line);
            let width = match width_policy {
                WidthPolicy::Display => text_display_width(line),
                WidthPolicy::Ignored => 0,
            };
            let indent_at_line_start = match indentation {
                IndentationPolicy::Structured => true,
                IndentationPolicy::OpaqueContinuation => line_index == 0,
            };
            target.push(Op::Text {
                text: slice,
                width,
                indent_at_line_start,
            });
        }
    }
}

fn wrapper_indent(edge_mode: &GroupEdgeMode) -> usize {
    match edge_mode {
        GroupEdgeMode::None => 0,
        GroupEdgeMode::Coupled(shape) => usize::from(shape.indents_body()),
        GroupEdgeMode::SeparateInner => 1,
    }
}

fn is_inlineable_op(op: Op) -> bool {
    matches!(
        op,
        Op::Text { .. }
            | Op::EnsureIndent
            | Op::HardLine
            | Op::ColumnBreak { .. }
            | Op::TabRowBegin { .. }
            | Op::TabRowEnd
            | Op::IndentDelta {
                conditional: false,
                ..
            }
    )
}

impl RenderAdapter for LayoutAdapter {
    const PATH: RenderPath = RenderPath::Layout;

    fn raw_text(&mut self, text: &str) -> Result<(), SigilStitchError> {
        debug_assert!(!text.contains('\n'));
        if !text.is_empty() {
            let slice = self.program.intern_str(text);
            let width = text_display_width(text);
            self.emit_op(
                Op::Text {
                    text: slice,
                    width,
                    indent_at_line_start: true,
                },
                true,
            );
        }
        Ok(())
    }

    fn structured_text(&mut self, text: &str) -> Result<(), SigilStitchError> {
        self.push_split_text(text, IndentationPolicy::Structured, WidthPolicy::Display);
        Ok(())
    }

    fn opaque_text(&mut self, text: &str) -> Result<(), SigilStitchError> {
        self.push_split_text(
            text,
            IndentationPolicy::OpaqueContinuation,
            WidthPolicy::Display,
        );
        Ok(())
    }

    fn comment_text(&mut self, text: &str, layout: CommentLayout) -> Result<(), SigilStitchError> {
        // Inside a LineSuffix frame, `Op::LineSuffix.width_mode` is the sole
        // source of truth for suffix width accounting (matching DirectAdapter).
        let in_line_suffix = matches!(
            self.frames.last().map(|frame| frame.kind),
            Some(FrameKind::LineSuffix { .. })
        );
        let width_policy = if in_line_suffix {
            WidthPolicy::Display
        } else {
            match layout {
                CommentLayout::WidthOpaque => WidthPolicy::Ignored,
                CommentLayout::WidthAware => WidthPolicy::Display,
            }
        };
        self.push_split_text(text, IndentationPolicy::Structured, width_policy);
        Ok(())
    }

    fn ensure_indent(&mut self) -> Result<(), SigilStitchError> {
        self.emit_op(Op::EnsureIndent, true);
        Ok(())
    }

    fn hard_break(&mut self) -> Result<(), SigilStitchError> {
        self.emit_op(Op::HardLine, true);
        Ok(())
    }

    fn soft_break(&mut self) -> Result<(), SigilStitchError> {
        let (flat_text, flat_width) = match self.frames.last() {
            Some(frame) => {
                if let Some(custom) = frame.custom_flat_break {
                    custom
                } else {
                    match frame.break_mode {
                        LayoutBreakMode::Space => (StrSlice::SPACE, 1),
                        LayoutBreakMode::Empty => (StrSlice::EMPTY, 0),
                    }
                }
            }
            None => (StrSlice::SPACE, 1),
        };
        self.emit_soft_break_with_slice(flat_text, flat_width, true)
    }

    fn indent(&mut self) -> Result<(), SigilStitchError> {
        if let Some(frame) = self
            .frames
            .last_mut()
            .filter(|frame| frame.is_layout_indent_scope())
        {
            frame.body_conditional_indent = frame
                .body_conditional_indent
                .checked_add(1)
                .ok_or(RenderError::LayoutIndentOverflow { path: Self::PATH })?;
            if frame.tracks_conditional_indent() {
                self.non_choice_conditional_indent += 1;
            }
            frame.ops.push(Op::IndentDelta {
                delta: 1,
                conditional: true,
            });
        } else {
            self.indent_depth = self
                .indent_depth
                .checked_add(1)
                .ok_or(RenderError::IndentOverflow { path: Self::PATH })?;
            self.emit_op(
                Op::IndentDelta {
                    delta: 1,
                    conditional: false,
                },
                false,
            );
        }
        Ok(())
    }

    fn dedent(&mut self) -> Result<(), SigilStitchError> {
        if let Some(frame) = self
            .frames
            .last_mut()
            .filter(|frame| frame.is_layout_indent_scope())
        {
            frame.body_conditional_indent = frame
                .body_conditional_indent
                .checked_sub(1)
                .ok_or(RenderError::LayoutDedentUnderflow { path: Self::PATH })?;
            if frame.tracks_conditional_indent() {
                self.non_choice_conditional_indent = self
                    .non_choice_conditional_indent
                    .checked_sub(1)
                    .expect("non-choice conditional indent matches open layout frames");
            }
            frame.ops.push(Op::IndentDelta {
                delta: -1,
                conditional: true,
            });
        } else {
            self.indent_depth = self
                .indent_depth
                .checked_sub(1)
                .ok_or(RenderError::DedentUnderflow { path: Self::PATH })?;
            self.emit_op(
                Op::IndentDelta {
                    delta: -1,
                    conditional: false,
                },
                false,
            );
        }
        Ok(())
    }

    fn begin_group(&mut self, layout: LayoutGroup) -> Result<(), SigilStitchError> {
        self.clear_trailing_break();
        self.frames.push(Frame {
            ops: Vec::new(),
            layout,
            break_mode: LayoutBreakMode::Space,
            custom_flat_break: None,
            kind: FrameKind::Group,
            force_break: false,
            propagates_break: false,
            has_direct_break_parent: false,
            wrapper_conditional_indent: 0,
            body_conditional_indent: 0,
            last_trailing_break_index: None,
            reserved_group_id: None,
        });
        Ok(())
    }

    fn begin_layout(&mut self, layout: &LayoutBlock) -> Result<(), SigilStitchError> {
        self.clear_trailing_break();
        match layout.recipe() {
            LayoutRecipe::Group(group) => {
                let group_layout = match group.group_mode {
                    LayoutGroupMode::Independent => LayoutGroup::IndependentBreaks,
                    LayoutGroupMode::Consistent => LayoutGroup::ConsistentBreaks,
                };
                let wrapper_indent = wrapper_indent(&group.edge_mode);
                if wrapper_indent > 0 {
                    let _ = self.check_continuation_depth(wrapper_indent)?;
                }
                let custom_flat_break =
                    self.intern_custom_flat_break(group.custom_flat_break.as_deref())?;
                self.non_choice_conditional_indent += wrapper_indent as u128;
                let cascade_ops = self.take_pending_cascade_ops();
                self.frames.push(Frame {
                    ops: cascade_ops,
                    layout: group_layout,
                    break_mode: group.break_mode,
                    custom_flat_break,
                    kind: FrameKind::LayoutGroup,
                    force_break: group.force_break(),
                    propagates_break: false,
                    has_direct_break_parent: false,
                    wrapper_conditional_indent: wrapper_indent,
                    body_conditional_indent: 0,
                    last_trailing_break_index: None,
                    reserved_group_id: None,
                });
                Ok(())
            }
            LayoutRecipe::Choice(choice) => {
                // Consume immediately so a cascade never leaks into descendants.
                let cascade_from = self.pending_cascade_group.take();
                let reserved_group_id = if self.capture_next_choice_group {
                    self.capture_next_choice_group = false;
                    Some(self.program.reserve_group())
                } else {
                    None
                };
                self.frames.push(Frame {
                    ops: Vec::new(),
                    layout: LayoutGroup::ConsistentBreaks,
                    break_mode: choice.body_break_mode,
                    custom_flat_break: None,
                    kind: FrameKind::Choice { cascade_from },
                    force_break: choice.force_fallback,
                    propagates_break: false,
                    has_direct_break_parent: false,
                    wrapper_conditional_indent: 0,
                    body_conditional_indent: 0,
                    last_trailing_break_index: None,
                    reserved_group_id,
                });
                Ok(())
            }
            LayoutRecipe::LineSuffix(_)
            | LayoutRecipe::LineSuffixBoundary
            | LayoutRecipe::TabColumn { .. }
            | LayoutRecipe::TabRow { .. } => {
                debug_assert!(
                    false,
                    "LineSuffix/Boundary/Tab recipes handled by dedicated methods"
                );
                Ok(())
            }
        }
    }

    fn end_layout(&mut self, layout: &LayoutBlock) -> Result<(), SigilStitchError> {
        let frame = self.pop_layout_frame(false)?;
        match layout.recipe() {
            LayoutRecipe::Choice(choice) => {
                let cascade_from = match frame.kind {
                    FrameKind::Choice { cascade_from } => cascade_from,
                    _ => None,
                };
                self.finish_choice_layout(choice, cascade_from, frame)
            }
            LayoutRecipe::Group(group) => self.finish_group_layout(group, frame),
            LayoutRecipe::LineSuffix(_)
            | LayoutRecipe::LineSuffixBoundary
            | LayoutRecipe::TabColumn { .. }
            | LayoutRecipe::TabRow { .. } => Ok(()),
        }
    }

    fn begin_adopted_group(
        &mut self,
        outer: &LayoutBlock,
        inner: &LayoutBlock,
    ) -> Result<(), SigilStitchError> {
        let (LayoutRecipe::Group(outer_group), LayoutRecipe::Group(inner_group)) =
            (outer.recipe(), inner.recipe())
        else {
            return self.begin_layout(outer);
        };
        self.clear_trailing_break();
        let group_layout = match inner_group.group_mode {
            LayoutGroupMode::Independent => LayoutGroup::IndependentBreaks,
            LayoutGroupMode::Consistent => LayoutGroup::ConsistentBreaks,
        };
        let wrapper_indent =
            wrapper_indent(&outer_group.edge_mode) + wrapper_indent(&inner_group.edge_mode);
        if wrapper_indent > 0 {
            let _ = self.check_continuation_depth(wrapper_indent)?;
        }
        let custom_flat_break =
            self.intern_custom_flat_break(inner_group.custom_flat_break.as_deref())?;
        self.non_choice_conditional_indent += wrapper_indent as u128;
        let cascade_ops = self.take_pending_cascade_ops();
        self.frames.push(Frame {
            ops: cascade_ops,
            layout: group_layout,
            break_mode: inner_group.break_mode,
            custom_flat_break,
            kind: FrameKind::LayoutGroup,
            force_break: outer_group.force_break() || inner_group.force_break(),
            propagates_break: false,
            has_direct_break_parent: false,
            wrapper_conditional_indent: wrapper_indent,
            body_conditional_indent: 0,
            last_trailing_break_index: None,
            reserved_group_id: None,
        });
        Ok(())
    }

    fn end_adopted_group(
        &mut self,
        outer: &LayoutBlock,
        inner: &LayoutBlock,
    ) -> Result<(), SigilStitchError> {
        let (LayoutRecipe::Group(outer_group), LayoutRecipe::Group(inner_group)) =
            (outer.recipe(), inner.recipe())
        else {
            return self.end_layout(outer);
        };
        let mut frame = self.pop_layout_frame(true)?;

        let propagates_break = frame.propagates_break;
        let force_break =
            outer_group.force_break() || inner_group.force_break() || propagates_break;
        let inner_leading = match &inner_group.edge_mode {
            GroupEdgeMode::Coupled(shape) => shape.broken_leading_prefix(),
            GroupEdgeMode::None | GroupEdgeMode::SeparateInner => "",
        };
        let outer_shape = match &outer_group.edge_mode {
            GroupEdgeMode::Coupled(shape) => Some(shape),
            GroupEdgeMode::None | GroupEdgeMode::SeparateInner => None,
        };
        let outer_leading = outer_shape.map_or("", CoupledEdgeShape::broken_leading_prefix);

        let effective_trailing_policy = if inner_group.trailing_comma != TrailingCommaPolicy::Never
        {
            inner_group.trailing_comma
        } else {
            outer_group.trailing_comma
        };
        let effective_trailing_sep = if inner_group.trailing_comma != TrailingCommaPolicy::Never {
            inner_group.trailing_separator()
        } else {
            outer_group.trailing_separator()
        };

        let needs_if_break = !force_break
            && (outer_group.flat_prefix != outer_group.broken_prefix
                || outer_group.flat_suffix != outer_group.broken_suffix
                || inner_group.flat_prefix != inner_group.broken_prefix
                || inner_group.flat_suffix != inner_group.broken_suffix
                || !outer_leading.is_empty()
                || !inner_leading.is_empty()
                || (effective_trailing_policy == TrailingCommaPolicy::IfBroken
                    && !effective_trailing_sep.is_empty()));
        let reserved_group_id = frame
            .reserved_group_id
            .or_else(|| needs_if_break.then(|| self.program.reserve_group()));
        self.insert_trailing_separator(
            &mut frame,
            reserved_group_id,
            force_break,
            effective_trailing_policy,
            effective_trailing_sep,
        );

        let outer_prefix_ops = self.build_branch_ops(
            reserved_group_id,
            force_break,
            &outer_group.flat_prefix,
            &outer_group.broken_prefix,
        );
        let outer_leading_ops = if outer_leading.is_empty() {
            Vec::new()
        } else {
            self.build_branch_ops(reserved_group_id, force_break, "", outer_leading)
        };
        let inner_prefix_ops = self.build_branch_ops(
            reserved_group_id,
            force_break,
            &inner_group.flat_prefix,
            &inner_group.broken_prefix,
        );
        let inner_leading_ops = if inner_leading.is_empty() {
            Vec::new()
        } else {
            self.build_branch_ops(reserved_group_id, force_break, "", inner_leading)
        };
        let inner_suffix_ops = self.build_branch_ops(
            reserved_group_id,
            force_break,
            &inner_group.flat_suffix,
            &inner_group.broken_suffix,
        );
        let outer_suffix_ops = self.build_branch_ops(
            reserved_group_id,
            force_break,
            &outer_group.flat_suffix,
            &outer_group.broken_suffix,
        );

        let _ = self.continuation_depth()?;
        let mut combined = Vec::new();
        combined.extend(outer_prefix_ops);
        if outer_shape.is_some_and(CoupledEdgeShape::indents_body) {
            Self::push_open_conditional_edge(&mut combined);
        }
        combined.extend(outer_leading_ops);
        combined.extend(inner_prefix_ops);
        combined.extend(inner_leading_ops);
        combined.extend(frame.ops);
        combined.extend(inner_suffix_ops);
        Self::push_close_conditional_edge(
            &mut combined,
            outer_shape.is_some_and(CoupledEdgeShape::indents_body),
            outer_shape.is_some_and(CoupledEdgeShape::breaks_before_close),
        );
        combined.extend(outer_suffix_ops);

        self.emit_finalized_group(reserved_group_id, combined, force_break, propagates_break);
        Ok(())
    }

    fn begin_adopted_tail(
        &mut self,
        outer: &LayoutBlock,
        inner: &LayoutBlock,
    ) -> Result<(), SigilStitchError> {
        let (LayoutRecipe::Group(outer_group), LayoutRecipe::Group(inner_group)) =
            (outer.recipe(), inner.recipe())
        else {
            return Err(RenderError::UnmatchedLayoutEnd { path: Self::PATH }.into());
        };
        let frame = self.pop_layout_frame(true)?;
        let propagates_break = frame.propagates_break;
        let has_direct_break_parent = frame.has_direct_break_parent;
        let force_break =
            outer_group.force_break() || inner_group.force_break() || propagates_break;
        let group_id = frame
            .reserved_group_id
            .unwrap_or_else(|| self.program.reserve_group());
        let inner_shape = match &inner_group.edge_mode {
            GroupEdgeMode::Coupled(shape) => Some(shape),
            GroupEdgeMode::None | GroupEdgeMode::SeparateInner => None,
        };
        let combined = self.assemble_coupled_group_ops(
            inner_group,
            inner_shape,
            frame,
            Some(group_id),
            force_break,
        )?;
        let tail_layout = match outer_group.group_mode {
            LayoutGroupMode::Independent => LayoutGroup::IndependentBreaks,
            LayoutGroupMode::Consistent => LayoutGroup::ConsistentBreaks,
        };
        let custom_flat_break =
            self.intern_custom_flat_break(outer_group.custom_flat_break.as_deref())?;

        self.frames.push(Frame {
            ops: combined,
            layout: tail_layout,
            break_mode: outer_group.break_mode,
            custom_flat_break,
            kind: FrameKind::AdoptedTail {
                group_id,
                force_break,
            },
            force_break,
            propagates_break,
            has_direct_break_parent,
            wrapper_conditional_indent: 0,
            body_conditional_indent: 0,
            last_trailing_break_index: None,
            reserved_group_id: None,
        });
        Ok(())
    }

    fn end_adopted_tail(&mut self, _outer: &LayoutBlock) -> Result<(), SigilStitchError> {
        let Some(FrameKind::AdoptedTail {
            group_id,
            force_break,
        }) = self.frames.last().map(|frame| frame.kind)
        else {
            return Err(RenderError::UnmatchedLayoutEnd { path: Self::PATH }.into());
        };
        if self
            .frames
            .last()
            .expect("tail frame checked")
            .body_conditional_indent
            != 0
        {
            return Err(RenderError::UnbalancedLayoutIndent { path: Self::PATH }.into());
        }
        let frame = self.frames.pop().expect("tail frame checked");
        let final_force_break = force_break || frame.propagates_break;
        self.emit_finalized_group(
            Some(group_id),
            frame.ops,
            final_force_break,
            frame.propagates_break,
        );
        Ok(())
    }

    fn begin_cascade_source(&mut self) -> usize {
        self.frames.last().map_or(0, |frame| frame.ops.len())
    }

    fn mark_next_choice_as_cascade_source(&mut self) {
        self.capture_next_choice_group = true;
    }

    fn arm_cascade_for_next_group(&mut self, source_start: usize) -> Option<usize> {
        let previous = self.pending_cascade_group.map(|id| id.0);
        // Inspect only ops emitted by the cascade source itself so an empty or
        // inlined source can never hijack an earlier sibling Op::Group.
        self.pending_cascade_group = self.frames.last().and_then(|frame| {
            let slice = frame.ops.get(source_start..)?;
            slice.iter().rev().find_map(|op| match op {
                Op::Group { id, .. } => Some(*id),
                Op::Choice { start, len } if *len > 0 => {
                    let fallback = self.program.candidates[*start + *len - 1];
                    if fallback.range.is_empty() {
                        return None;
                    }
                    match self.program.ops.get(fallback.range.start()) {
                        Some(Op::Group { id, .. }) => Some(*id),
                        _ => None,
                    }
                }
                _ => None,
            })
        });
        previous
    }

    fn restore_cascade(&mut self, saved: Option<usize>) {
        self.pending_cascade_group = saved.map(GroupId);
    }

    fn begin_cascade_indent_tail(
        &mut self,
        source_start: usize,
        extra_indent: usize,
    ) -> Result<(), SigilStitchError> {
        self.clear_trailing_break();
        let group_ids = self.collect_trailing_group_spine(source_start);
        if !group_ids.is_empty() && extra_indent > 0 {
            let max_added = group_ids
                .len()
                .checked_mul(extra_indent)
                .ok_or(RenderError::ContinuationIndentOverflow)?;
            let _ = self.check_continuation_depth(max_added)?;
        }
        let (layout, break_mode, custom_flat_break) = self.frames.last().map_or(
            (LayoutGroup::IndependentBreaks, LayoutBreakMode::Space, None),
            |frame| (frame.layout, frame.break_mode, frame.custom_flat_break),
        );
        self.cascade_indent_tails.push((group_ids, extra_indent));
        self.frames.push(Frame {
            ops: Vec::new(),
            layout,
            break_mode,
            custom_flat_break,
            kind: FrameKind::CascadeIndentTail,
            force_break: false,
            propagates_break: false,
            has_direct_break_parent: false,
            wrapper_conditional_indent: 0,
            body_conditional_indent: 0,
            last_trailing_break_index: None,
            reserved_group_id: None,
        });
        Ok(())
    }

    fn end_cascade_indent_tail(&mut self) -> Result<(), SigilStitchError> {
        if self.frames.len() <= 1
            || !self
                .frames
                .last()
                .is_some_and(|frame| frame.kind == FrameKind::CascadeIndentTail)
        {
            return Err(RenderError::UnmatchedLayoutEnd { path: Self::PATH }.into());
        }
        let frame = self
            .frames
            .pop()
            .expect("cascade indent tail frame checked");
        let (group_ids, extra_indent) = self
            .cascade_indent_tails
            .pop()
            .expect("cascade indent tail stack matches frame");
        if group_ids.is_empty() || extra_indent == 0 || frame.ops.is_empty() {
            let parent = self
                .frames
                .last_mut()
                .expect("root frame remains after popping cascade tail");
            parent.ops.extend(frame.ops);
            parent.propagates_break |= frame.propagates_break;
            parent.has_direct_break_parent |= frame.has_direct_break_parent;
            parent.last_trailing_break_index = None;
            return Ok(());
        }
        let mut range = self.program.push_ops(frame.ops);
        let mut iter = group_ids.iter().rev().peekable();
        while let Some(&group) = iter.next() {
            let indented = self.program.push_ops([Op::Call {
                range,
                scope: CallScope::Indented {
                    extra_base_indent: extra_indent,
                    promote_continuation: false,
                },
            }]);
            let if_break = Op::IfBreak {
                group,
                broken: indented,
                flat: range,
            };
            if iter.peek().is_none() {
                self.emit_op(if_break, true);
            } else {
                range = self.program.push_ops([if_break]);
            }
        }
        let parent = self
            .frames
            .last_mut()
            .expect("root frame remains after popping cascade tail");
        parent.propagates_break |= frame.propagates_break;
        parent.has_direct_break_parent |= frame.has_direct_break_parent;
        Ok(())
    }

    fn begin_line_suffix(
        &mut self,
        width_mode: ResolvedSuffixWidth,
        break_policy: SuffixBreakPolicy,
        leading_tab_column: bool,
    ) -> Result<(), SigilStitchError> {
        self.clear_trailing_break();
        self.frames.push(Frame {
            ops: Vec::new(),
            layout: LayoutGroup::ConsistentBreaks,
            break_mode: LayoutBreakMode::Space,
            custom_flat_break: None,
            kind: FrameKind::LineSuffix {
                width_mode,
                break_policy,
                leading_tab_column,
            },
            force_break: false,
            propagates_break: false,
            has_direct_break_parent: false,
            wrapper_conditional_indent: 0,
            body_conditional_indent: 0,
            last_trailing_break_index: None,
            reserved_group_id: None,
        });
        Ok(())
    }

    fn end_line_suffix(&mut self) -> Result<(), SigilStitchError> {
        let Some(FrameKind::LineSuffix {
            width_mode,
            break_policy,
            leading_tab_column,
        }) = self.frames.last().map(|frame| frame.kind)
        else {
            return Err(RenderError::UnmatchedLayoutEnd { path: Self::PATH }.into());
        };
        let mut frame = self.frames.pop().expect("line suffix frame checked");
        let has_content = frame.ops.iter().any(|op| !matches!(op, Op::EnsureIndent));
        if has_content {
            if leading_tab_column {
                frame.ops.insert(
                    0,
                    Op::ColumnBreak {
                        optional_spacer: false,
                    },
                );
            }
            let range = self.program.push_ops(frame.ops);
            self.emit_op(Op::LineSuffix { range, width_mode }, true);
        }
        if break_policy.breaks_parent() {
            self.emit_op(Op::BreakParent, true);
            if let Some(parent) = self.frames.last_mut() {
                parent.propagates_break = true;
                parent.has_direct_break_parent = true;
            }
        }
        Ok(())
    }

    fn line_suffix_boundary(&mut self) -> Result<(), SigilStitchError> {
        self.emit_op(Op::LineSuffixBoundary, true);
        Ok(())
    }

    fn column_break(&mut self, kind: TabColumnKind) -> Result<(), SigilStitchError> {
        if matches!(
            self.frames.last().map(|frame| frame.kind),
            Some(FrameKind::LineSuffix { .. })
        ) {
            return Err(RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::DisallowedLineSuffixOp { op_index: 0 },
            }
            .into());
        }
        match kind {
            TabColumnKind::Space => {
                self.emit_op(
                    Op::ColumnBreak {
                        optional_spacer: false,
                    },
                    true,
                );
                return Ok(());
            }
            TabColumnKind::OptionalSpacer => {
                self.emit_op(
                    Op::ColumnBreak {
                        optional_spacer: true,
                    },
                    true,
                );
                return Ok(());
            }
            TabColumnKind::SpaceWhenExpanded => {}
        }
        // Bind `SpaceWhenExpanded` to the nearest enclosing layout container
        // (`LayoutGroup`, `AdoptedTail`, or `Choice`) via `Op::IfBreak` so
        // items wrapped in `CodeNode::Nested` align consistently regardless of
        // group inlining and never skip across a `Choice` into an unrelated outer group.
        let enclosing_group = self
            .frames
            .iter_mut()
            .rev()
            .find_map(|frame| match frame.kind {
                FrameKind::LayoutGroup | FrameKind::Choice { .. } => {
                    let id = *frame
                        .reserved_group_id
                        .get_or_insert_with(|| self.program.reserve_group());
                    Some(id)
                }
                FrameKind::AdoptedTail { group_id, .. } => Some(group_id),
                FrameKind::Group | FrameKind::LineSuffix { .. } | FrameKind::CascadeIndentTail => {
                    None
                }
            });
        let Some(group) = enclosing_group else {
            self.emit_op(
                Op::Text {
                    text: StrSlice::SPACE,
                    width: 1,
                    indent_at_line_start: true,
                },
                true,
            );
            return Ok(());
        };
        let broken = self.program.push_ops([Op::ColumnBreak {
            optional_spacer: false,
        }]);
        let flat = self.program.push_ops([Op::Text {
            text: StrSlice::SPACE,
            width: 1,
            indent_at_line_start: true,
        }]);
        self.emit_op(
            Op::IfBreak {
                group,
                broken,
                flat,
            },
            true,
        );
        Ok(())
    }

    fn begin_tab_row(&mut self, mode: TabRowMode) -> Result<(), SigilStitchError> {
        if matches!(
            self.frames.last().map(|frame| frame.kind),
            Some(FrameKind::LineSuffix { .. })
        ) {
            return Err(RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::DisallowedLineSuffixOp { op_index: 0 },
            }
            .into());
        }
        self.emit_op(Op::TabRowBegin { mode }, true);
        Ok(())
    }

    fn end_tab_row(&mut self) -> Result<(), SigilStitchError> {
        if matches!(
            self.frames.last().map(|frame| frame.kind),
            Some(FrameKind::LineSuffix { .. })
        ) {
            return Err(RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::DisallowedLineSuffixOp { op_index: 0 },
            }
            .into());
        }
        self.emit_op(Op::TabRowEnd, true);
        Ok(())
    }

    fn end_group(&mut self) -> Result<(), SigilStitchError> {
        if self.frames.len() <= 1
            || !self
                .frames
                .last()
                .is_some_and(|frame| frame.kind == FrameKind::Group)
        {
            return Err(RenderError::UnmatchedGroupEnd { path: Self::PATH }.into());
        }
        let frame = self.frames.pop().expect("group frame checked");
        let propagates_break = frame.propagates_break;
        let has_direct_break_parent = frame.has_direct_break_parent;
        if !propagates_break
            && self.enable_group_inlining
            && frame.ops.iter().copied().all(is_inlineable_op)
        {
            if let Some(parent) = self.frames.last_mut() {
                parent.ops.extend(frame.ops);
                parent.last_trailing_break_index = None;
            }
            return Ok(());
        }
        let id = self.program.reserve_group();
        let body = self.program.push_ops(frame.ops);
        self.program.finalize_group(id, body, propagates_break);
        self.emit_op(
            Op::Group {
                id,
                body,
                force_break: propagates_break,
            },
            true,
        );
        if has_direct_break_parent {
            self.emit_op(Op::BreakParent, true);
        }
        if let Some(parent) = self.frames.last_mut() {
            parent.propagates_break |= propagates_break;
            parent.has_direct_break_parent |= has_direct_break_parent;
        }
        Ok(())
    }
}
