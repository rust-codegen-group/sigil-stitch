#[cfg(not(test))]
mod engine;
#[cfg(test)]
pub(super) mod engine;
#[cfg(not(test))]
mod ir;
#[cfg(test)]
pub(super) mod ir;

use super::{LayoutGroup, RenderAdapter, text_display_width};
use crate::code_node::{
    LayoutBlock, LayoutBreakMode, LayoutEdge, LayoutGroupMode, TrailingCommaPolicy,
};
use crate::error::{
    LayoutInvariantViolation, PreferredEdgeSide, RenderError, RenderPath, SigilStitchError,
};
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
enum EdgePhase {
    BeforeOpenIndent,
    AfterOpenIndent,
    InBody,
    AfterCloseDedent,
    Closed,
}

struct Frame {
    ops: Vec<Op>,
    layout: LayoutGroup,
    break_mode: LayoutBreakMode,
    is_layout: bool,
    force_break: bool,
    wrapper_indent: usize,
    body_conditional_indent: usize,
    edge_phase: Option<EdgePhase>,
    preferred: Option<PreferredFrame>,
    last_trailing_break_index: Option<usize>,
}

#[derive(Default)]
struct PreferredFrame {
    open_scopes: Option<usize>,
    body_start: Option<usize>,
    body_end: Option<usize>,
}

pub(super) struct PrettyAdapter {
    indent_unit: String,
    indent_unit_width: usize,
    width: usize,
    indent_depth: usize,
    non_preferred_conditional_indent: u128,
    enable_group_inlining: bool,
    program: LayoutProgram,
    frames: Vec<Frame>,
}

impl PrettyAdapter {
    pub(super) fn new(indent_unit: &str, width: usize) -> Self {
        Self {
            indent_unit: indent_unit.to_owned(),
            indent_unit_width: text_display_width(indent_unit),
            width,
            indent_depth: 0,
            non_preferred_conditional_indent: 0,
            enable_group_inlining: true,
            program: LayoutProgram::new(),
            frames: vec![Frame {
                ops: Vec::new(),
                layout: LayoutGroup::IndependentBreaks,
                break_mode: LayoutBreakMode::Space,
                is_layout: false,
                force_break: false,
                wrapper_indent: 0,
                body_conditional_indent: 0,
                edge_phase: None,
                preferred: None,
                last_trailing_break_index: None,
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
            if frame.preferred.is_none() {
                self.non_preferred_conditional_indent = self
                    .non_preferred_conditional_indent
                    .checked_sub(frame.body_conditional_indent as u128)
                    .expect("non-preferred conditional indent matches open layout frames")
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

    fn continuation_depth(&self) -> Result<usize, SigilStitchError> {
        usize::try_from(self.non_preferred_conditional_indent)
            .ok()
            .and_then(|conditional| self.indent_depth.checked_add(conditional))
            .ok_or_else(|| RenderError::ContinuationIndentOverflow.into())
    }

    fn emit_soft_break(
        &mut self,
        mode: Option<LayoutBreakMode>,
        record_trailing_break: bool,
    ) -> Result<(), SigilStitchError> {
        let _ = self.continuation_depth()?;
        let Some(frame) = self.frames.last() else {
            return Ok(());
        };
        let resolved_mode = mode.unwrap_or(frame.break_mode);
        let (flat_text, flat_width) = match resolved_mode {
            LayoutBreakMode::Space => (StrSlice::SPACE, 1),
            LayoutBreakMode::Empty => (StrSlice::EMPTY, 0),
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

    fn malformed_edges(is_preferred: bool) -> SigilStitchError {
        if is_preferred {
            RenderError::IncompletePreferredEdges.into()
        } else {
            RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::MalformedCoupledEdges { path: Self::PATH },
            }
            .into()
        }
    }

    fn finish_preferred_layout(
        &mut self,
        layout: &LayoutBlock,
        frame: Frame,
        edges: PreferredFrame,
    ) -> Result<(), SigilStitchError> {
        let (Some(scopes), Some(body_start), Some(body_end)) =
            (edges.open_scopes, edges.body_start, edges.body_end)
        else {
            return Err(RenderError::IncompletePreferredEdges.into());
        };
        if body_start > 0 {
            return Err(RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::SourceOutsidePreferredEdges {
                    op_index: 0,
                    side: PreferredEdgeSide::BeforeOpen,
                },
            }
            .into());
        }
        if frame.ops.len() > body_end {
            return Err(RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::SourceOutsidePreferredEdges {
                    op_index: body_end,
                    side: PreferredEdgeSide::AfterClose,
                },
            }
            .into());
        }

        let _ = self
            .indent_depth
            .checked_add(scopes)
            .ok_or(RenderError::ContinuationIndentOverflow)?;

        let body_ops = &frame.ops[body_start..body_end];
        let body_range = self.program.push_ops(body_ops.iter().copied());

        let mut wrapped_ops = Vec::new();
        self.push_structured_ops_into(&mut wrapped_ops, layout.broken_prefix());
        wrapped_ops.push(Op::HardLine);
        if layout.trailing_comma() != TrailingCommaPolicy::Never
            && !layout.trailing_separator().is_empty()
        {
            let mut wrapped_body = Vec::new();
            if let Some(insert_at) = frame
                .last_trailing_break_index
                .filter(|&idx| idx >= body_start && idx <= body_end)
            {
                let (prefix_body, suffix_body) = body_range.split_at(insert_at - body_start);
                if !prefix_body.is_empty() {
                    wrapped_body.push(Op::Call {
                        range: prefix_body,
                        scope: CallScope::Plain,
                    });
                }
                self.push_structured_ops_into(&mut wrapped_body, layout.trailing_separator());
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
                self.push_structured_ops_into(&mut wrapped_body, layout.trailing_separator());
            }
            let wrapped_body_range = self.program.push_ops(wrapped_body);
            wrapped_ops.push(Op::Call {
                range: wrapped_body_range,
                scope: CallScope::Indented {
                    extra_base_indent: scopes,
                    promote_continuation: false,
                },
            });
        } else if !body_range.is_empty() {
            wrapped_ops.push(Op::Call {
                range: body_range,
                scope: CallScope::Indented {
                    extra_base_indent: scopes,
                    promote_continuation: false,
                },
            });
        }
        wrapped_ops.push(Op::HardLine);
        self.push_structured_ops_into(&mut wrapped_ops, layout.broken_suffix());

        let wrapped_inner = self.program.push_ops(wrapped_ops);
        let wrapped_outer = self.program.push_ops([Op::Call {
            range: wrapped_inner,
            scope: CallScope::Indented {
                extra_base_indent: 0,
                promote_continuation: true,
            },
        }]);

        if layout.force_break() {
            // Wrap forced preferred layout in a `force_break` group so it always
            // runs in `Mode::Expanded` even when nested inside `(Mode::Flat, false)`
            // and reports `FlatSummary::Impossible` to enclosing groups in O(1).
            let id = self.program.reserve_group();
            self.program.finalize_forced_multiline_group(id);
            self.emit_op(
                Op::Group {
                    id,
                    body: wrapped_outer,
                    force_break: true,
                },
                true,
            );
            return Ok(());
        }

        let mut preferred_ops = Vec::new();
        self.push_structured_ops_into(&mut preferred_ops, layout.flat_prefix());
        if !body_range.is_empty() {
            preferred_ops.push(Op::Call {
                range: body_range,
                scope: CallScope::Plain,
            });
        }
        self.push_structured_ops_into(&mut preferred_ops, layout.flat_suffix());
        let preferred_range = self.program.push_ops(preferred_ops);

        let candidates = [
            Candidate {
                range: preferred_range,
                fit: CandidateFit::Adaptive {
                    initial_mode: Mode::Flat,
                },
            },
            Candidate {
                range: wrapped_outer,
                fit: CandidateFit::Fallback,
            },
        ];
        let (start, len) = self.program.push_candidates(&candidates)?;
        self.emit_op(Op::Choice { start, len }, true);
        Ok(())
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

fn is_inlineable_op(op: Op) -> bool {
    matches!(
        op,
        Op::Text { .. }
            | Op::EnsureIndent
            | Op::HardLine
            | Op::IndentDelta {
                conditional: false,
                ..
            }
    )
}

impl RenderAdapter for PrettyAdapter {
    const PATH: RenderPath = RenderPath::Pretty;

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
        let width_policy = match layout {
            CommentLayout::WidthOpaque => WidthPolicy::Ignored,
            CommentLayout::WidthAware => WidthPolicy::Display,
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
        self.emit_soft_break(None, true)
    }

    fn layout_edge(&mut self, edge: LayoutEdge) -> Result<(), SigilStitchError> {
        let Some(frame) = self.frames.last_mut().filter(|frame| frame.is_layout) else {
            return Err(Self::malformed_edges(false));
        };
        let is_preferred = frame.preferred.is_some();
        let Some(phase) = frame.edge_phase.as_mut() else {
            return Err(Self::malformed_edges(is_preferred));
        };

        match (edge, *phase) {
            (LayoutEdge::OpenIndent, EdgePhase::BeforeOpenIndent) => {
                frame.wrapper_indent = frame
                    .wrapper_indent
                    .checked_add(1)
                    .ok_or(RenderError::LayoutIndentOverflow { path: Self::PATH })?;
                *phase = EdgePhase::AfterOpenIndent;
                if !is_preferred {
                    self.non_preferred_conditional_indent += 1;
                    frame.ops.push(Op::IndentDelta {
                        delta: 1,
                        conditional: true,
                    });
                }
                Ok(())
            }
            (LayoutEdge::Open, EdgePhase::AfterOpenIndent) => {
                *phase = EdgePhase::InBody;
                if let Some(edges) = frame.preferred.as_mut() {
                    if !frame.ops.is_empty() {
                        return Err(RenderError::InternalLayoutInvariant {
                            violation: LayoutInvariantViolation::SourceOutsidePreferredEdges {
                                op_index: 0,
                                side: PreferredEdgeSide::BeforeOpen,
                            },
                        }
                        .into());
                    }
                    edges.open_scopes = Some(frame.wrapper_indent);
                    edges.body_start = Some(frame.ops.len());
                    Ok(())
                } else {
                    self.emit_soft_break(Some(LayoutBreakMode::Empty), false)
                }
            }
            (LayoutEdge::CloseDedent, EdgePhase::InBody) => {
                if frame.body_conditional_indent != 0 {
                    return Err(RenderError::UnbalancedLayoutIndent { path: Self::PATH }.into());
                }
                frame.wrapper_indent = frame
                    .wrapper_indent
                    .checked_sub(1)
                    .ok_or(RenderError::LayoutDedentUnderflow { path: Self::PATH })?;
                *phase = EdgePhase::AfterCloseDedent;
                if let Some(edges) = frame.preferred.as_mut() {
                    edges.body_end = Some(frame.ops.len());
                } else {
                    self.non_preferred_conditional_indent = self
                        .non_preferred_conditional_indent
                        .checked_sub(1)
                        .expect("non-preferred conditional indent matches open layout frames");
                    frame.ops.push(Op::IndentDelta {
                        delta: -1,
                        conditional: true,
                    });
                }
                Ok(())
            }
            (LayoutEdge::Close, EdgePhase::AfterCloseDedent) => {
                *phase = EdgePhase::Closed;
                if let Some(edges) = frame.preferred.as_ref() {
                    let body_end = edges.body_end.unwrap_or(0);
                    if frame.ops.len() > body_end {
                        return Err(RenderError::InternalLayoutInvariant {
                            violation: LayoutInvariantViolation::SourceOutsidePreferredEdges {
                                op_index: body_end,
                                side: PreferredEdgeSide::AfterClose,
                            },
                        }
                        .into());
                    }
                    Ok(())
                } else {
                    self.emit_soft_break(Some(LayoutBreakMode::Empty), true)
                }
            }
            _ => Err(Self::malformed_edges(is_preferred)),
        }
    }

    fn indent(&mut self) -> Result<(), SigilStitchError> {
        if let Some(frame) = self.frames.last_mut().filter(|frame| frame.is_layout) {
            let is_preferred = frame.preferred.is_some();
            if let Some(phase) = frame.edge_phase
                && phase != EdgePhase::InBody
            {
                return Err(Self::malformed_edges(is_preferred));
            }
            frame.body_conditional_indent = frame
                .body_conditional_indent
                .checked_add(1)
                .ok_or(RenderError::LayoutIndentOverflow { path: Self::PATH })?;
            if !is_preferred {
                self.non_preferred_conditional_indent += 1;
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
        if let Some(frame) = self.frames.last_mut().filter(|frame| frame.is_layout) {
            let is_preferred = frame.preferred.is_some();
            if let Some(phase) = frame.edge_phase
                && phase != EdgePhase::InBody
            {
                return Err(Self::malformed_edges(is_preferred));
            }
            frame.body_conditional_indent = frame
                .body_conditional_indent
                .checked_sub(1)
                .ok_or(RenderError::LayoutDedentUnderflow { path: Self::PATH })?;
            if !is_preferred {
                self.non_preferred_conditional_indent = self
                    .non_preferred_conditional_indent
                    .checked_sub(1)
                    .expect("non-preferred conditional indent matches open layout frames");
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
            is_layout: false,
            force_break: false,
            wrapper_indent: 0,
            body_conditional_indent: 0,
            edge_phase: None,
            preferred: None,
            last_trailing_break_index: None,
        });
        Ok(())
    }

    fn begin_layout(&mut self, layout: &LayoutBlock) -> Result<(), SigilStitchError> {
        self.clear_trailing_break();
        let group_layout = match layout.group_mode() {
            LayoutGroupMode::Independent => LayoutGroup::IndependentBreaks,
            LayoutGroupMode::Consistent => LayoutGroup::ConsistentBreaks,
        };
        let preferred = layout.prefers_inner_breaks().then(PreferredFrame::default);
        let edge_phase = layout
            .has_synthetic_edges()
            .then_some(EdgePhase::BeforeOpenIndent);
        self.frames.push(Frame {
            ops: Vec::new(),
            layout: group_layout,
            break_mode: layout.break_mode(),
            is_layout: true,
            force_break: layout.force_break(),
            wrapper_indent: 0,
            body_conditional_indent: 0,
            edge_phase,
            preferred,
            last_trailing_break_index: None,
        });
        Ok(())
    }

    fn end_layout(&mut self, layout: &LayoutBlock) -> Result<(), SigilStitchError> {
        if self.frames.len() <= 1 || !self.frames.last().is_some_and(|frame| frame.is_layout) {
            return Err(RenderError::UnmatchedLayoutEnd { path: Self::PATH }.into());
        }
        let top = self.frames.last().expect("layout frame checked");
        let is_preferred = top.preferred.is_some();
        if let Some(phase) = top.edge_phase
            && phase != EdgePhase::Closed
        {
            return Err(Self::malformed_edges(is_preferred));
        }
        if top.wrapper_indent != 0 || top.body_conditional_indent != 0 {
            return Err(RenderError::UnbalancedLayoutIndent { path: Self::PATH }.into());
        }

        let mut frame = self.frames.pop().expect("layout frame checked");
        if let Some(edges) = frame.preferred.take() {
            return self.finish_preferred_layout(layout, frame, edges);
        }

        let force_break = layout.force_break();
        let needs_if_break = !force_break
            && (layout.flat_prefix() != layout.broken_prefix()
                || layout.flat_suffix() != layout.broken_suffix()
                || (layout.trailing_comma() == TrailingCommaPolicy::IfBroken
                    && !layout.trailing_separator().is_empty()));
        let reserved_group_id = needs_if_break.then(|| self.program.reserve_group());

        if let Some(sep_op) = self.trailing_separator_op(
            reserved_group_id,
            force_break,
            layout.trailing_comma(),
            layout.trailing_separator(),
        ) {
            if let Some(insert_at) = frame.last_trailing_break_index {
                frame.ops.insert(insert_at, sep_op);
            } else {
                frame.ops.push(sep_op);
            }
        }

        let prefix_ops = self.build_branch_ops(
            reserved_group_id,
            force_break,
            layout.flat_prefix(),
            layout.broken_prefix(),
        );
        let suffix_ops = self.build_branch_ops(
            reserved_group_id,
            force_break,
            layout.flat_suffix(),
            layout.broken_suffix(),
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
            && self.enable_group_inlining
            && combined.iter().copied().all(is_inlineable_op)
        {
            if let Some(parent) = self.frames.last_mut() {
                parent.ops.extend(combined);
                parent.last_trailing_break_index = None;
            }
            return Ok(());
        }

        let group_id = reserved_group_id.unwrap_or_else(|| self.program.reserve_group());
        let body = self.program.push_ops(combined);
        self.program.finalize_group(group_id, body, force_break);
        self.emit_op(
            Op::Group {
                id: group_id,
                body,
                force_break,
            },
            true,
        );
        Ok(())
    }

    fn end_group(&mut self) -> Result<(), SigilStitchError> {
        if self.frames.len() <= 1 || self.frames.last().is_some_and(|frame| frame.is_layout) {
            return Err(RenderError::UnmatchedGroupEnd { path: Self::PATH }.into());
        }
        let frame = self.frames.pop().expect("group frame checked");
        if self.enable_group_inlining && frame.ops.iter().copied().all(is_inlineable_op) {
            if let Some(parent) = self.frames.last_mut() {
                parent.ops.extend(frame.ops);
                parent.last_trailing_break_index = None;
            }
            return Ok(());
        }
        let id = self.program.reserve_group();
        let body = self.program.push_ops(frame.ops);
        self.program.finalize_group(id, body, false);
        self.emit_op(
            Op::Group {
                id,
                body,
                force_break: false,
            },
            true,
        );
        Ok(())
    }
}
