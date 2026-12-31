use super::super::{ResolvedSuffixWidth, TabularCheckpoint, TabularState};
use super::ir::{
    CallScope, CandidateFit, FlatSummary, GroupId, LayoutProgram, Mode, Op, OpRange, StrSlice,
};
use crate::error::{
    LayoutInvariantViolation, RenderCapacityOverflow, RenderError, RenderPath, SigilStitchError,
};

pub(in crate::code_renderer) const DEFAULT_ROLLBACK_BUDGET: usize = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::code_renderer) struct EngineOptions {
    pub(in crate::code_renderer) rollback_budget: usize,
    pub(in crate::code_renderer) enable_pruning: bool,
    #[cfg(test)]
    pub(in crate::code_renderer) trace_limit: usize,
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self {
            rollback_budget: DEFAULT_ROLLBACK_BUDGET,
            enable_pruning: true,
            #[cfg(test)]
            trace_limit: 0,
        }
    }
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::code_renderer) struct LayoutStats {
    pub(in crate::code_renderer) compiled_ops: usize,
    pub(in crate::code_renderer) executed_ops: usize,
    pub(in crate::code_renderer) probe_ops: usize,
    pub(in crate::code_renderer) fits_probes: usize,
    pub(in crate::code_renderer) group_decisions: usize,
    pub(in crate::code_renderer) adaptive_attempts: usize,
    pub(in crate::code_renderer) rollbacks: usize,
    pub(in crate::code_renderer) budget_exhaustions: usize,
    pub(in crate::code_renderer) max_command_depth: usize,
    pub(in crate::code_renderer) max_checkpoint_depth: usize,
}

#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::code_renderer) enum TraceEvent {
    GroupDecision { id: usize, mode: Mode },
    AdaptiveStart { candidate_index: usize },
    AdaptiveCommit { candidate_index: usize },
    AdaptiveRollback { candidate_index: usize },
    BudgetExhausted { candidate_index: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FitOutcome {
    Fits,
    Overflow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinePosition {
    MidLine,
    HardBreak,
    SoftBreak { indent_depth: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LayoutState {
    column: usize,
    line_start: LinePosition,
    base_indent: usize,
    continuation_indent: usize,
}

impl LayoutState {
    fn new() -> Self {
        Self {
            column: 0,
            line_start: LinePosition::HardBreak,
            base_indent: 0,
            continuation_indent: 0,
        }
    }

    fn pending_indent_depth(&self) -> Option<usize> {
        match self.line_start {
            LinePosition::MidLine => None,
            LinePosition::HardBreak => Some(self.base_indent),
            LinePosition::SoftBreak { indent_depth } => Some(indent_depth),
        }
    }

    fn on_hard_line(&mut self) {
        self.column = 0;
        self.line_start = LinePosition::HardBreak;
    }

    fn on_expanded_soft_line(&mut self) -> Result<(), SigilStitchError> {
        let indent_depth = self
            .base_indent
            .checked_add(self.continuation_indent)
            .ok_or(RenderError::ContinuationIndentOverflow)?;
        self.column = 0;
        self.line_start = LinePosition::SoftBreak { indent_depth };
        Ok(())
    }

    fn apply_indent_delta(
        &mut self,
        delta: isize,
        conditional: bool,
        mode: Mode,
    ) -> Result<(), SigilStitchError> {
        if conditional {
            if mode == Mode::Flat {
                return Ok(());
            }
            self.continuation_indent = apply_signed_delta(
                self.continuation_indent,
                delta,
                RenderError::LayoutIndentOverflow {
                    path: RenderPath::Layout,
                },
                RenderError::LayoutDedentUnderflow {
                    path: RenderPath::Layout,
                },
            )?;
        } else {
            self.base_indent = apply_signed_delta(
                self.base_indent,
                delta,
                RenderError::IndentOverflow {
                    path: RenderPath::Layout,
                },
                RenderError::DedentUnderflow {
                    path: RenderPath::Layout,
                },
            )?;
        }
        Ok(())
    }

    fn enter_indented_scope(
        &mut self,
        extra_base_indent: usize,
        promote_continuation: bool,
    ) -> Result<(usize, usize), SigilStitchError> {
        let promoted = if promote_continuation {
            self.continuation_indent
        } else {
            0
        };
        let added_base = promoted
            .checked_add(extra_base_indent)
            .ok_or(RenderError::ContinuationIndentOverflow)?;
        self.base_indent = self
            .base_indent
            .checked_add(added_base)
            .ok_or(RenderError::ContinuationIndentOverflow)?;
        self.continuation_indent -= promoted;
        Ok((added_base, promoted))
    }

    fn exit_indented_scope(
        &mut self,
        added_base: usize,
        promoted: usize,
    ) -> Result<(), SigilStitchError> {
        self.base_indent =
            self.base_indent
                .checked_sub(added_base)
                .ok_or(RenderError::DedentUnderflow {
                    path: RenderPath::Layout,
                })?;
        self.continuation_indent = self
            .continuation_indent
            .checked_add(promoted)
            .ok_or(RenderError::ContinuationIndentOverflow)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
struct PendingSuffix {
    range: OpRange,
    width_mode: ResolvedSuffixWidth,
}

#[derive(Clone, Copy, Debug)]
enum Cmd {
    Range {
        start: usize,
        end: usize,
        mode: Mode,
        single_line: bool,
        in_suffix: bool,
        ignore_width: bool,
    },
    ExitIndentedScope {
        added_base: usize,
        promoted: usize,
    },
    EndAdaptiveCandidate {
        #[cfg(test)]
        candidate_index: usize,
    },
    EmitHardLine,
    EmitExpandedSoftLine,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProbeFlushKind {
    HardLine,
    ExpandedSoftLine,
    Boundary,
}

#[derive(Clone, Copy, Debug)]
enum ProbeCmd {
    Range {
        start: usize,
        end: usize,
        mode: Mode,
        single_line: bool,
        in_candidate: bool,
        in_suffix: bool,
        ignore_width: bool,
    },
    ExitIndentedScope {
        added_base: usize,
        promoted: usize,
    },
    AfterSuffixFlush {
        kind: ProbeFlushKind,
        in_candidate: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AdaptiveScope {
    AllLines,
    FirstLine,
}

#[derive(Clone, Copy, Debug)]
struct Checkpoint {
    output_len: usize,
    state: LayoutState,
    tabular: TabularCheckpoint,
    cmd_stack_len: usize,
    group_mode_log_len: usize,
    line_suffix_head: usize,
    line_suffix_len: usize,
    choice_start: usize,
    choice_end: usize,
    next_candidate: usize,
    scope: AdaptiveScope,
    first_line_complete: bool,
    #[cfg(test)]
    candidate_index: usize,
}

struct Engine<'a> {
    program: &'a LayoutProgram,
    indent_unit: &'a str,
    indent_unit_width: usize,
    width: usize,
    options: EngineOptions,
    output: String,
    state: LayoutState,
    tabular: TabularState,
    cmd_stack: Vec<Cmd>,
    group_modes: Vec<Option<Mode>>,
    group_mode_log: Vec<(GroupId, Option<Mode>)>,
    /// Append-only suffix queue for transaction-safe adaptive rollback.
    /// Pending entries live in `line_suffixes[line_suffix_head..]`.
    line_suffixes: Vec<PendingSuffix>,
    line_suffix_head: usize,
    checkpoints: Vec<Checkpoint>,
    completed_rollbacks: usize,
    probe_stack: Vec<ProbeCmd>,
    probe_suffixes: Vec<PendingSuffix>,
    probe_suffix_head: usize,
    probe_overlay: Vec<(u64, Mode)>,
    probe_epoch: u64,
    in_probe: bool,
    #[cfg(test)]
    stats: LayoutStats,
    #[cfg(test)]
    trace: Vec<TraceEvent>,
}

impl<'a> Engine<'a> {
    fn new(
        program: &'a LayoutProgram,
        indent_unit: &'a str,
        indent_unit_width: usize,
        width: usize,
        options: EngineOptions,
    ) -> Self {
        let group_count = program.groups.len();
        Self {
            program,
            indent_unit,
            indent_unit_width,
            width,
            options,
            output: String::new(),
            state: LayoutState::new(),
            tabular: TabularState::new(),
            cmd_stack: Vec::new(),
            group_modes: vec![None; group_count],
            group_mode_log: Vec::new(),
            line_suffixes: Vec::new(),
            line_suffix_head: 0,
            checkpoints: Vec::new(),
            completed_rollbacks: 0,
            probe_stack: Vec::new(),
            probe_suffixes: Vec::new(),
            probe_suffix_head: 0,
            probe_overlay: vec![(0, Mode::Flat); group_count],
            probe_epoch: 1,
            in_probe: false,
            #[cfg(test)]
            stats: LayoutStats {
                compiled_ops: program.ops.len(),
                ..LayoutStats::default()
            },
            #[cfg(test)]
            trace: Vec::new(),
        }
    }

    #[cfg(test)]
    fn push_trace(&mut self, event: TraceEvent) {
        if self.trace.len() < self.options.trace_limit {
            self.trace.push(event);
        }
    }

    fn has_pending_suffixes_render(&self) -> bool {
        self.line_suffix_head < self.line_suffixes.len()
    }

    fn maybe_compact_line_suffixes(&mut self) {
        if self.checkpoints.is_empty() && self.line_suffix_head == self.line_suffixes.len() {
            self.line_suffixes.clear();
            self.line_suffix_head = 0;
        }
    }

    fn push_pending_suffixes_render(&mut self) {
        let start = self.line_suffix_head;
        let end = self.line_suffixes.len();
        self.line_suffix_head = end;
        for index in (start..end).rev() {
            let suffix = self.line_suffixes[index];
            if !suffix.range.is_empty() {
                self.cmd_stack.push(Cmd::Range {
                    start: suffix.range.start(),
                    end: suffix.range.end(),
                    mode: Mode::Expanded,
                    single_line: false,
                    in_suffix: true,
                    ignore_width: suffix.width_mode == ResolvedSuffixWidth::IgnoreWidth,
                });
            }
        }
        self.record_command_depth();
    }

    fn push_pending_suffixes_probe(&mut self, in_candidate: bool) {
        let start = self.probe_suffix_head;
        let end = self.probe_suffixes.len();
        self.probe_suffix_head = end;
        for index in (start..end).rev() {
            let suffix = self.probe_suffixes[index];
            if !suffix.range.is_empty() {
                self.probe_stack.push(ProbeCmd::Range {
                    start: suffix.range.start(),
                    end: suffix.range.end(),
                    mode: Mode::Expanded,
                    single_line: false,
                    in_candidate,
                    in_suffix: true,
                    ignore_width: suffix.width_mode == ResolvedSuffixWidth::IgnoreWidth,
                });
            }
        }
    }

    fn execute(&mut self) -> Result<(), SigilStitchError> {
        self.program.validate_program()?;
        if !self.program.root.is_empty() {
            self.cmd_stack.push(Cmd::Range {
                start: self.program.root.start(),
                end: self.program.root.end(),
                mode: Mode::Expanded,
                single_line: false,
                in_suffix: false,
                ignore_width: false,
            });
            self.record_command_depth();
        }

        loop {
            while let Some(cmd) = self.cmd_stack.pop() {
                match cmd {
                    Cmd::ExitIndentedScope {
                        added_base,
                        promoted,
                    } => {
                        self.state.exit_indented_scope(added_base, promoted)?;
                    }
                    Cmd::EmitHardLine => {
                        self.reserve_output(1)?;
                        self.output.push('\n');
                        self.tabular.on_newline();
                        self.state.on_hard_line();
                        self.mark_adaptive_line_break();
                        self.maybe_compact_line_suffixes();
                    }
                    Cmd::EmitExpandedSoftLine => {
                        self.state.on_expanded_soft_line()?;
                        self.reserve_output(1)?;
                        self.output.push('\n');
                        self.tabular.on_newline();
                        self.mark_adaptive_line_break();
                        self.maybe_compact_line_suffixes();
                    }
                    Cmd::EndAdaptiveCandidate {
                        #[cfg(test)]
                        candidate_index,
                    } => {
                        let already_committed = self
                            .checkpoints
                            .last()
                            .is_some_and(|cp| cp.first_line_complete);
                        if !already_committed
                            && (self.state.column > self.width
                                || self.probe(None, false, None)? == FitOutcome::Overflow)
                        {
                            self.rollback_adaptive()?;
                        } else {
                            self.checkpoints.pop();
                            if self.checkpoints.is_empty() {
                                self.group_mode_log.clear();
                                self.maybe_compact_line_suffixes();
                            }
                            #[cfg(test)]
                            self.push_trace(TraceEvent::AdaptiveCommit { candidate_index });
                        }
                    }
                    Cmd::Range {
                        mut start,
                        end,
                        mode,
                        single_line,
                        in_suffix,
                        ignore_width,
                    } => {
                        while start < end {
                            let op_index = start;
                            let op = self.program.ops[op_index];
                            start += 1;
                            #[cfg(test)]
                            {
                                self.stats.executed_ops = self.stats.executed_ops.saturating_add(1);
                            }

                            match op {
                                Op::Text {
                                    text,
                                    width,
                                    indent_at_line_start,
                                } => {
                                    let width_mode = if ignore_width {
                                        ResolvedSuffixWidth::IgnoreWidth
                                    } else {
                                        ResolvedSuffixWidth::MeasureWidth
                                    };
                                    let overflowed = self.emit_text_render(
                                        text,
                                        width,
                                        indent_at_line_start,
                                        width_mode,
                                    )?;
                                    if !ignore_width && overflowed && self.can_rollback_adaptive() {
                                        self.rollback_adaptive()?;
                                        break;
                                    }
                                }
                                Op::EnsureIndent => {
                                    if self.state.pending_indent_depth().is_some() {
                                        self.materialize_pending_indent_render(ignore_width)?;
                                        if !ignore_width
                                            && self.state.column > self.width
                                            && self.can_rollback_adaptive()
                                        {
                                            self.rollback_adaptive()?;
                                            break;
                                        }
                                    }
                                }
                                Op::HardLine => {
                                    if !in_suffix && self.has_pending_suffixes_render() {
                                        if start < end {
                                            self.cmd_stack.push(Cmd::Range {
                                                start,
                                                end,
                                                mode,
                                                single_line,
                                                in_suffix,
                                                ignore_width,
                                            });
                                        }
                                        self.cmd_stack.push(Cmd::EmitHardLine);
                                        self.push_pending_suffixes_render();
                                        break;
                                    }
                                    self.reserve_output(1)?;
                                    self.output.push('\n');
                                    self.tabular.on_newline();
                                    self.state.on_hard_line();
                                    self.mark_adaptive_line_break();
                                }
                                Op::SoftLine {
                                    flat_text,
                                    flat_width,
                                } => match mode {
                                    Mode::Flat => {
                                        let width_mode = if ignore_width {
                                            ResolvedSuffixWidth::IgnoreWidth
                                        } else {
                                            ResolvedSuffixWidth::MeasureWidth
                                        };
                                        let overflowed = self.emit_text_render(
                                            flat_text, flat_width, true, width_mode,
                                        )?;
                                        if !ignore_width
                                            && overflowed
                                            && self.can_rollback_adaptive()
                                        {
                                            self.rollback_adaptive()?;
                                            break;
                                        }
                                    }
                                    Mode::Expanded => {
                                        if !in_suffix && self.has_pending_suffixes_render() {
                                            if start < end {
                                                self.cmd_stack.push(Cmd::Range {
                                                    start,
                                                    end,
                                                    mode,
                                                    single_line,
                                                    in_suffix,
                                                    ignore_width,
                                                });
                                            }
                                            self.cmd_stack.push(Cmd::EmitExpandedSoftLine);
                                            self.push_pending_suffixes_render();
                                            break;
                                        }
                                        self.state.on_expanded_soft_line()?;
                                        self.reserve_output(1)?;
                                        self.output.push('\n');
                                        self.tabular.on_newline();
                                        self.mark_adaptive_line_break();
                                    }
                                },
                                Op::IndentDelta { delta, conditional } => {
                                    self.state.apply_indent_delta(delta, conditional, mode)?;
                                }
                                Op::Group {
                                    id,
                                    body,
                                    force_break,
                                } => {
                                    let group_count = self.group_modes.len();
                                    if id.0 >= group_count {
                                        return Err(RenderError::InternalLayoutInvariant {
                                            violation: LayoutInvariantViolation::InvalidGroupId {
                                                group_id: id.0,
                                                group_count,
                                            },
                                        }
                                        .into());
                                    }
                                    if start < end {
                                        self.cmd_stack.push(Cmd::Range {
                                            start,
                                            end,
                                            mode,
                                            single_line,
                                            in_suffix,
                                            ignore_width,
                                        });
                                    }
                                    let (child_mode, child_single_line) =
                                        self.decide_group(id, body, force_break, single_line)?;
                                    self.record_group_mode(id, child_mode);
                                    if !body.is_empty() {
                                        self.cmd_stack.push(Cmd::Range {
                                            start: body.start(),
                                            end: body.end(),
                                            mode: child_mode,
                                            single_line: child_single_line,
                                            in_suffix,
                                            ignore_width,
                                        });
                                    }
                                    self.record_command_depth();
                                    break;
                                }
                                Op::IfBreak {
                                    group,
                                    broken,
                                    flat,
                                } => {
                                    let group_mode =
                                        self.resolve_group_mode_render(group, op_index)?;
                                    let selected = match group_mode {
                                        Mode::Expanded => broken,
                                        Mode::Flat => flat,
                                    };
                                    if !selected.is_empty() {
                                        if start < end {
                                            self.cmd_stack.push(Cmd::Range {
                                                start,
                                                end,
                                                mode,
                                                single_line,
                                                in_suffix,
                                                ignore_width,
                                            });
                                        }
                                        self.cmd_stack.push(Cmd::Range {
                                            start: selected.start(),
                                            end: selected.end(),
                                            mode,
                                            single_line,
                                            in_suffix,
                                            ignore_width,
                                        });
                                        self.record_command_depth();
                                        break;
                                    }
                                }
                                Op::Choice {
                                    start: c_start,
                                    len: c_len,
                                } => {
                                    if c_len == 0 {
                                        continue;
                                    }
                                    if start < end {
                                        self.cmd_stack.push(Cmd::Range {
                                            start,
                                            end,
                                            mode,
                                            single_line,
                                            in_suffix,
                                            ignore_width,
                                        });
                                    }
                                    if single_line {
                                        let first = self.program.candidates[c_start];
                                        if !first.range.is_empty() {
                                            self.cmd_stack.push(Cmd::Range {
                                                start: first.range.start(),
                                                end: first.range.end(),
                                                mode: Mode::Flat,
                                                single_line: true,
                                                in_suffix,
                                                ignore_width,
                                            });
                                        }
                                        self.record_command_depth();
                                    } else {
                                        self.dispatch_choice(c_start, c_start + c_len, c_start)?;
                                    }
                                    break;
                                }
                                Op::Call { range, scope } => {
                                    if start < end {
                                        self.cmd_stack.push(Cmd::Range {
                                            start,
                                            end,
                                            mode,
                                            single_line,
                                            in_suffix,
                                            ignore_width,
                                        });
                                    }
                                    if let CallScope::Indented {
                                        extra_base_indent,
                                        promote_continuation,
                                    } = scope
                                    {
                                        let (added_base, promoted) =
                                            self.state.enter_indented_scope(
                                                extra_base_indent,
                                                promote_continuation,
                                            )?;
                                        self.cmd_stack.push(Cmd::ExitIndentedScope {
                                            added_base,
                                            promoted,
                                        });
                                    }
                                    if !range.is_empty() {
                                        self.cmd_stack.push(Cmd::Range {
                                            start: range.start(),
                                            end: range.end(),
                                            mode,
                                            single_line,
                                            in_suffix,
                                            ignore_width,
                                        });
                                    }
                                    self.record_command_depth();
                                    break;
                                }
                                Op::LineSuffix { range, width_mode } => {
                                    if !range.is_empty() {
                                        self.line_suffixes
                                            .push(PendingSuffix { range, width_mode });
                                    }
                                }
                                Op::LineSuffixBoundary => {
                                    if !in_suffix && self.has_pending_suffixes_render() {
                                        if start < end {
                                            self.cmd_stack.push(Cmd::Range {
                                                start,
                                                end,
                                                mode,
                                                single_line,
                                                in_suffix,
                                                ignore_width,
                                            });
                                        }
                                        self.cmd_stack.push(Cmd::EmitHardLine);
                                        self.push_pending_suffixes_render();
                                        break;
                                    }
                                }
                                Op::BreakParent => {
                                    if mode == Mode::Flat && self.can_rollback_adaptive() {
                                        self.rollback_adaptive()?;
                                        break;
                                    }
                                }
                                Op::ColumnBreak { optional_spacer } => {
                                    if optional_spacer {
                                        self.tabular.record_break(self.output.len(), true);
                                    } else {
                                        let width_mode = if ignore_width {
                                            ResolvedSuffixWidth::IgnoreWidth
                                        } else {
                                            ResolvedSuffixWidth::MeasureWidth
                                        };
                                        let overflowed = self.emit_text_render(
                                            StrSlice::SPACE,
                                            1,
                                            true,
                                            width_mode,
                                        )?;
                                        self.tabular.record_break(self.output.len() - 1, false);
                                        if !ignore_width
                                            && overflowed
                                            && self.can_rollback_adaptive()
                                        {
                                            self.rollback_adaptive()?;
                                            break;
                                        }
                                    }
                                }
                                Op::TabRowBegin { mode: row_mode } => {
                                    self.tabular.begin_row(row_mode, self.output.len());
                                }
                                Op::TabRowEnd => {
                                    self.tabular.end_row(&self.output, RenderPath::Layout)?;
                                }
                            }
                        }
                    }
                }
            }

            if self.has_pending_suffixes_render() {
                self.push_pending_suffixes_render();
                continue;
            }
            break;
        }

        debug_assert!(
            !self.tabular.has_unclosed_rows(),
            "validate_program verifies balanced TabRow ranges"
        );
        self.maybe_compact_line_suffixes();
        Ok(())
    }

    fn record_command_depth(&mut self) {
        #[cfg(test)]
        {
            self.stats.max_command_depth = self.stats.max_command_depth.max(self.cmd_stack.len());
        }
    }

    fn reserve_output(&mut self, additional: usize) -> Result<(), SigilStitchError> {
        self.output
            .try_reserve(additional)
            .map_err(|_| RenderError::OutputCapacityOverflow {
                path: RenderPath::Layout,
                kind: RenderCapacityOverflow::OutputBuffer,
            })?;
        Ok(())
    }

    fn materialize_pending_indent_render(
        &mut self,
        ignore_width: bool,
    ) -> Result<(), SigilStitchError> {
        let Some(depth) = self.state.pending_indent_depth() else {
            return Ok(());
        };
        let next_col = if ignore_width {
            self.state.column
        } else {
            let indent_width = depth.checked_mul(self.indent_unit_width).ok_or(
                RenderError::OutputCapacityOverflow {
                    path: RenderPath::Layout,
                    kind: RenderCapacityOverflow::ColumnWidth,
                },
            )?;
            self.state.column.checked_add(indent_width).ok_or(
                RenderError::OutputCapacityOverflow {
                    path: RenderPath::Layout,
                    kind: RenderCapacityOverflow::ColumnWidth,
                },
            )?
        };
        let total_bytes = depth.checked_mul(self.indent_unit.len()).ok_or(
            RenderError::OutputCapacityOverflow {
                path: RenderPath::Layout,
                kind: RenderCapacityOverflow::IndentBytes,
            },
        )?;
        self.reserve_output(total_bytes)?;
        for _ in 0..depth {
            self.output.push_str(self.indent_unit);
        }
        self.state.column = next_col;
        self.state.line_start = LinePosition::MidLine;
        Ok(())
    }

    fn emit_text_render(
        &mut self,
        slice: StrSlice,
        width: usize,
        indent_at_line_start: bool,
        width_mode: ResolvedSuffixWidth,
    ) -> Result<bool, SigilStitchError> {
        if slice.is_empty() {
            return Ok(false);
        }
        let ignore_width = width_mode == ResolvedSuffixWidth::IgnoreWidth;
        if indent_at_line_start {
            self.materialize_pending_indent_render(ignore_width)?;
        } else {
            self.state.line_start = LinePosition::MidLine;
        }
        let effective_width = if ignore_width { 0 } else { width };
        let next_col = self.state.column.checked_add(effective_width).ok_or(
            RenderError::OutputCapacityOverflow {
                path: RenderPath::Layout,
                kind: RenderCapacityOverflow::ColumnWidth,
            },
        )?;
        let text = self.program.str(slice);
        self.reserve_output(text.len())?;
        self.output.push_str(text);
        self.state.column = next_col;
        Ok(self.state.column > self.width)
    }

    fn decide_group(
        &mut self,
        id: GroupId,
        body: OpRange,
        force_break: bool,
        single_line: bool,
    ) -> Result<(Mode, bool), SigilStitchError> {
        #[cfg(test)]
        {
            self.stats.group_decisions = self.stats.group_decisions.saturating_add(1);
        }
        if force_break {
            return Ok((Mode::Expanded, single_line));
        }
        if single_line {
            return Ok((Mode::Flat, true));
        }
        if self.options.enable_pruning {
            match self.program.groups[id.0].flat_summary {
                FlatSummary::Impossible => return Ok((Mode::Expanded, false)),
                FlatSummary::LowerBound(lb)
                    if lb > 0 && lb > self.width.saturating_sub(self.state.column) =>
                {
                    return Ok((Mode::Expanded, false));
                }
                FlatSummary::LowerBound(_) | FlatSummary::Unknown => {}
            }
        }
        match self.probe(
            Some((body, Mode::Flat, true)),
            false,
            Some((id, Mode::Flat)),
        )? {
            FitOutcome::Fits => Ok((Mode::Flat, true)),
            FitOutcome::Overflow => Ok((Mode::Expanded, false)),
        }
    }

    fn record_group_mode(&mut self, id: GroupId, mode: Mode) {
        let previous = self.group_modes[id.0];
        if !self.checkpoints.is_empty() {
            self.group_mode_log.push((id, previous));
        }
        self.group_modes[id.0] = Some(mode);
        #[cfg(test)]
        self.push_trace(TraceEvent::GroupDecision { id: id.0, mode });
    }

    fn resolve_group_mode_render(
        &self,
        group: GroupId,
        op_index: usize,
    ) -> Result<Mode, SigilStitchError> {
        let group_count = self.group_modes.len();
        let Some(&entry) = self.group_modes.get(group.0) else {
            return Err(RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::InvalidGroupId {
                    group_id: group.0,
                    group_count,
                },
            }
            .into());
        };
        entry.ok_or_else(|| {
            RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::UndecidedGroup {
                    group_id: group.0,
                    op_index,
                },
            }
            .into()
        })
    }

    fn dispatch_choice(
        &mut self,
        choice_start: usize,
        choice_end: usize,
        start_index: usize,
    ) -> Result<(), SigilStitchError> {
        for idx in start_index..choice_end {
            let candidate = self.program.candidates[idx];
            let is_last = idx + 1 == choice_end;
            if is_last || matches!(candidate.fit, CandidateFit::Fallback) {
                if !candidate.range.is_empty() {
                    self.cmd_stack.push(Cmd::Range {
                        start: candidate.range.start(),
                        end: candidate.range.end(),
                        mode: Mode::Expanded,
                        single_line: false,
                        in_suffix: false,
                        ignore_width: false,
                    });
                    self.record_command_depth();
                }
                return Ok(());
            }

            match candidate.fit {
                CandidateFit::Flat | CandidateFit::AllLines | CandidateFit::AllLinesFlat => {
                    let (mode, single_line, check_all_lines) = match candidate.fit {
                        CandidateFit::Flat => (Mode::Flat, true, false),
                        CandidateFit::AllLines => (Mode::Expanded, false, true),
                        CandidateFit::AllLinesFlat => (Mode::Flat, true, true),
                        _ => unreachable!(),
                    };
                    if self.probe(
                        Some((candidate.range, mode, single_line)),
                        check_all_lines,
                        None,
                    )? == FitOutcome::Fits
                    {
                        if !candidate.range.is_empty() {
                            self.cmd_stack.push(Cmd::Range {
                                start: candidate.range.start(),
                                end: candidate.range.end(),
                                mode,
                                single_line,
                                in_suffix: false,
                                ignore_width: false,
                            });
                            self.record_command_depth();
                        }
                        return Ok(());
                    }
                }
                CandidateFit::Adaptive { initial_mode }
                | CandidateFit::AdaptiveFirstLine { initial_mode } => {
                    let scope = if matches!(candidate.fit, CandidateFit::AdaptiveFirstLine { .. }) {
                        AdaptiveScope::FirstLine
                    } else {
                        AdaptiveScope::AllLines
                    };
                    #[cfg(test)]
                    {
                        self.stats.adaptive_attempts =
                            self.stats.adaptive_attempts.saturating_add(1);
                    }
                    // Reservation-based admission guarantees completed + active <= budget.
                    if self
                        .completed_rollbacks
                        .saturating_add(self.checkpoints.len())
                        >= self.options.rollback_budget
                    {
                        #[cfg(test)]
                        {
                            self.stats.budget_exhaustions =
                                self.stats.budget_exhaustions.saturating_add(1);
                            self.push_trace(TraceEvent::BudgetExhausted {
                                candidate_index: idx,
                            });
                        }
                        continue;
                    }
                    self.checkpoints.push(Checkpoint {
                        output_len: self.output.len(),
                        state: self.state,
                        tabular: self.tabular.checkpoint(),
                        cmd_stack_len: self.cmd_stack.len(),
                        group_mode_log_len: self.group_mode_log.len(),
                        line_suffix_head: self.line_suffix_head,
                        line_suffix_len: self.line_suffixes.len(),
                        choice_start,
                        choice_end,
                        next_candidate: idx + 1,
                        scope,
                        first_line_complete: false,
                        #[cfg(test)]
                        candidate_index: idx,
                    });
                    #[cfg(test)]
                    {
                        self.stats.max_checkpoint_depth =
                            self.stats.max_checkpoint_depth.max(self.checkpoints.len());
                        self.push_trace(TraceEvent::AdaptiveStart {
                            candidate_index: idx,
                        });
                    }
                    self.cmd_stack.push(Cmd::EndAdaptiveCandidate {
                        #[cfg(test)]
                        candidate_index: idx,
                    });
                    if !candidate.range.is_empty() {
                        self.cmd_stack.push(Cmd::Range {
                            start: candidate.range.start(),
                            end: candidate.range.end(),
                            mode: initial_mode,
                            single_line: false,
                            in_suffix: false,
                            ignore_width: false,
                        });
                    }
                    self.record_command_depth();
                    return Ok(());
                }
                CandidateFit::Fallback => unreachable!("fallback handled above"),
            }
        }
        Ok(())
    }

    fn mark_adaptive_line_break(&mut self) {
        if let Some(cp) = self.checkpoints.last_mut()
            && cp.scope == AdaptiveScope::FirstLine
        {
            cp.first_line_complete = true;
        }
    }

    fn can_rollback_adaptive(&self) -> bool {
        self.checkpoints.iter().any(|cp| !cp.first_line_complete)
    }

    fn rollback_adaptive(&mut self) -> Result<(), SigilStitchError> {
        while self
            .checkpoints
            .last()
            .is_some_and(|cp| cp.first_line_complete)
        {
            self.checkpoints.pop();
        }
        let cp = self
            .checkpoints
            .pop()
            .expect("rollback requires an active adaptive checkpoint");
        self.completed_rollbacks += 1;
        #[cfg(test)]
        {
            self.stats.rollbacks = self.stats.rollbacks.saturating_add(1);
            self.push_trace(TraceEvent::AdaptiveRollback {
                candidate_index: cp.candidate_index,
            });
        }
        self.output.truncate(cp.output_len);
        self.state = cp.state;
        self.tabular.rollback(cp.tabular);
        self.cmd_stack.truncate(cp.cmd_stack_len);
        while self.group_mode_log.len() > cp.group_mode_log_len {
            let (id, previous) = self.group_mode_log.pop().expect("log entry checked");
            self.group_modes[id.0] = previous;
        }
        self.line_suffixes.truncate(cp.line_suffix_len);
        self.line_suffix_head = cp.line_suffix_head;
        self.dispatch_choice(cp.choice_start, cp.choice_end, cp.next_candidate)
    }

    fn advance_probe_epoch(&mut self) {
        if let Some(next_epoch) = self.probe_epoch.checked_add(1) {
            self.probe_epoch = next_epoch;
        } else {
            self.probe_overlay.fill((0, Mode::Flat));
            self.probe_epoch = 1;
        }
    }

    fn probe(
        &mut self,
        candidate: Option<(OpRange, Mode, bool)>,
        check_all_lines: bool,
        seed_group: Option<(GroupId, Mode)>,
    ) -> Result<FitOutcome, SigilStitchError> {
        debug_assert!(!self.in_probe, "probe must not be re-entered");
        self.in_probe = true;
        let result = self.probe_inner(candidate, check_all_lines, seed_group);
        self.in_probe = false;
        result
    }

    fn probe_inner(
        &mut self,
        candidate: Option<(OpRange, Mode, bool)>,
        check_all_lines: bool,
        seed_group: Option<(GroupId, Mode)>,
    ) -> Result<FitOutcome, SigilStitchError> {
        #[cfg(test)]
        {
            self.stats.fits_probes = self.stats.fits_probes.saturating_add(1);
        }
        self.advance_probe_epoch();
        self.probe_stack.clear();
        self.probe_suffixes.clear();
        self.probe_suffixes
            .extend_from_slice(&self.line_suffixes[self.line_suffix_head..]);
        self.probe_suffix_head = 0;

        if let Some((id, mode)) = seed_group {
            self.set_probe_overlay(id, mode)?;
        }

        for &cmd in &self.cmd_stack {
            match cmd {
                Cmd::Range {
                    start,
                    end,
                    mode,
                    single_line,
                    in_suffix,
                    ignore_width,
                } => self.probe_stack.push(ProbeCmd::Range {
                    start,
                    end,
                    mode,
                    single_line,
                    in_candidate: false,
                    in_suffix,
                    ignore_width,
                }),
                Cmd::ExitIndentedScope {
                    added_base,
                    promoted,
                } => self.probe_stack.push(ProbeCmd::ExitIndentedScope {
                    added_base,
                    promoted,
                }),
                Cmd::EmitHardLine => self.probe_stack.push(ProbeCmd::AfterSuffixFlush {
                    kind: ProbeFlushKind::HardLine,
                    in_candidate: false,
                }),
                Cmd::EmitExpandedSoftLine => self.probe_stack.push(ProbeCmd::AfterSuffixFlush {
                    kind: ProbeFlushKind::ExpandedSoftLine,
                    in_candidate: false,
                }),
                Cmd::EndAdaptiveCandidate { .. } => {}
            }
        }

        if let Some((range, mode, single_line)) = candidate
            && !range.is_empty()
        {
            self.probe_stack.push(ProbeCmd::Range {
                start: range.start(),
                end: range.end(),
                mode,
                single_line,
                in_candidate: true,
                in_suffix: false,
                ignore_width: false,
            });
        }

        let mut state = self.state;

        loop {
            while let Some(cmd) = self.probe_stack.pop() {
                match cmd {
                    ProbeCmd::ExitIndentedScope {
                        added_base,
                        promoted,
                    } => {
                        state.exit_indented_scope(added_base, promoted)?;
                    }
                    ProbeCmd::AfterSuffixFlush { kind, in_candidate } => match kind {
                        ProbeFlushKind::HardLine | ProbeFlushKind::Boundary => {
                            if !in_candidate {
                                return Ok(FitOutcome::Fits);
                            }
                            if check_all_lines {
                                state.on_hard_line();
                            } else {
                                return Ok(FitOutcome::Overflow);
                            }
                        }
                        ProbeFlushKind::ExpandedSoftLine => {
                            if !in_candidate {
                                return Ok(FitOutcome::Fits);
                            }
                            if check_all_lines {
                                state.on_expanded_soft_line()?;
                            } else {
                                return Ok(FitOutcome::Overflow);
                            }
                        }
                    },
                    ProbeCmd::Range {
                        mut start,
                        end,
                        mode,
                        single_line,
                        in_candidate,
                        in_suffix,
                        ignore_width,
                    } => {
                        while start < end {
                            let op_index = start;
                            let op = self.program.ops[op_index];
                            start += 1;
                            #[cfg(test)]
                            {
                                self.stats.probe_ops = self.stats.probe_ops.saturating_add(1);
                            }

                            match op {
                                Op::Text {
                                    text,
                                    width,
                                    indent_at_line_start,
                                } => {
                                    if ignore_width {
                                        if !text.is_empty() {
                                            state.line_start = LinePosition::MidLine;
                                        }
                                    } else if self.probe_text(
                                        &mut state,
                                        text,
                                        width,
                                        indent_at_line_start,
                                    ) == FitOutcome::Overflow
                                    {
                                        return Ok(FitOutcome::Overflow);
                                    }
                                }
                                Op::EnsureIndent => {
                                    if state.pending_indent_depth().is_some() {
                                        if ignore_width {
                                            state.line_start = LinePosition::MidLine;
                                        } else if self.materialize_pending_indent_probe(&mut state)
                                            == FitOutcome::Overflow
                                        {
                                            return Ok(FitOutcome::Overflow);
                                        }
                                    }
                                }
                                Op::HardLine => {
                                    if in_suffix {
                                        state.on_hard_line();
                                        continue;
                                    }
                                    if self.probe_suffix_head < self.probe_suffixes.len() {
                                        if start < end {
                                            self.probe_stack.push(ProbeCmd::Range {
                                                start,
                                                end,
                                                mode,
                                                single_line,
                                                in_candidate,
                                                in_suffix,
                                                ignore_width,
                                            });
                                        }
                                        self.probe_stack.push(ProbeCmd::AfterSuffixFlush {
                                            kind: ProbeFlushKind::HardLine,
                                            in_candidate,
                                        });
                                        self.push_pending_suffixes_probe(in_candidate);
                                        break;
                                    }
                                    if !in_candidate {
                                        return Ok(FitOutcome::Fits);
                                    }
                                    if check_all_lines {
                                        state.on_hard_line();
                                    } else {
                                        return Ok(FitOutcome::Overflow);
                                    }
                                }
                                Op::SoftLine {
                                    flat_text,
                                    flat_width,
                                } => match mode {
                                    Mode::Flat => {
                                        if !ignore_width
                                            && self
                                                .probe_text(&mut state, flat_text, flat_width, true)
                                                == FitOutcome::Overflow
                                        {
                                            return Ok(FitOutcome::Overflow);
                                        }
                                    }
                                    Mode::Expanded => {
                                        if !in_suffix
                                            && self.probe_suffix_head < self.probe_suffixes.len()
                                        {
                                            if start < end {
                                                self.probe_stack.push(ProbeCmd::Range {
                                                    start,
                                                    end,
                                                    mode,
                                                    single_line,
                                                    in_candidate,
                                                    in_suffix,
                                                    ignore_width,
                                                });
                                            }
                                            self.probe_stack.push(ProbeCmd::AfterSuffixFlush {
                                                kind: ProbeFlushKind::ExpandedSoftLine,
                                                in_candidate,
                                            });
                                            self.push_pending_suffixes_probe(in_candidate);
                                            break;
                                        }
                                        if !in_candidate {
                                            return Ok(FitOutcome::Fits);
                                        }
                                        if check_all_lines {
                                            state.on_expanded_soft_line()?;
                                        } else {
                                            return Ok(FitOutcome::Overflow);
                                        }
                                    }
                                },
                                Op::IndentDelta { delta, conditional } => {
                                    state.apply_indent_delta(delta, conditional, mode)?;
                                }
                                Op::Group {
                                    id,
                                    body,
                                    force_break,
                                } => {
                                    let child_mode = if force_break || !single_line {
                                        Mode::Expanded
                                    } else {
                                        Mode::Flat
                                    };
                                    let child_single_line = single_line;
                                    self.set_probe_overlay(id, child_mode)?;
                                    if !body.is_empty() {
                                        if start < end {
                                            self.probe_stack.push(ProbeCmd::Range {
                                                start,
                                                end,
                                                mode,
                                                single_line,
                                                in_candidate,
                                                in_suffix,
                                                ignore_width,
                                            });
                                        }
                                        self.probe_stack.push(ProbeCmd::Range {
                                            start: body.start(),
                                            end: body.end(),
                                            mode: child_mode,
                                            single_line: child_single_line,
                                            in_candidate,
                                            in_suffix,
                                            ignore_width,
                                        });
                                        break;
                                    }
                                }
                                Op::IfBreak {
                                    group,
                                    broken,
                                    flat,
                                } => {
                                    let group_mode =
                                        self.resolve_group_mode_probe(group, op_index)?;
                                    let selected = match group_mode {
                                        Mode::Expanded => broken,
                                        Mode::Flat => flat,
                                    };
                                    if !selected.is_empty() {
                                        if start < end {
                                            self.probe_stack.push(ProbeCmd::Range {
                                                start,
                                                end,
                                                mode,
                                                single_line,
                                                in_candidate,
                                                in_suffix,
                                                ignore_width,
                                            });
                                        }
                                        self.probe_stack.push(ProbeCmd::Range {
                                            start: selected.start(),
                                            end: selected.end(),
                                            mode,
                                            single_line,
                                            in_candidate,
                                            in_suffix,
                                            ignore_width,
                                        });
                                        break;
                                    }
                                }
                                Op::Choice {
                                    start: c_start,
                                    len: c_len,
                                } => {
                                    if c_len == 0 {
                                        continue;
                                    }
                                    let (chosen_index, chosen_mode, chosen_single_line) =
                                        if single_line {
                                            (c_start, Mode::Flat, true)
                                        } else {
                                            (c_start + c_len - 1, Mode::Expanded, false)
                                        };
                                    let chosen = self.program.candidates[chosen_index];
                                    if !chosen.range.is_empty() {
                                        if start < end {
                                            self.probe_stack.push(ProbeCmd::Range {
                                                start,
                                                end,
                                                mode,
                                                single_line,
                                                in_candidate,
                                                in_suffix,
                                                ignore_width,
                                            });
                                        }
                                        self.probe_stack.push(ProbeCmd::Range {
                                            start: chosen.range.start(),
                                            end: chosen.range.end(),
                                            mode: chosen_mode,
                                            single_line: chosen_single_line,
                                            in_candidate,
                                            in_suffix,
                                            ignore_width,
                                        });
                                        break;
                                    }
                                }
                                Op::Call { range, scope } => {
                                    if start < end {
                                        self.probe_stack.push(ProbeCmd::Range {
                                            start,
                                            end,
                                            mode,
                                            single_line,
                                            in_candidate,
                                            in_suffix,
                                            ignore_width,
                                        });
                                    }
                                    if let CallScope::Indented {
                                        extra_base_indent,
                                        promote_continuation,
                                    } = scope
                                    {
                                        let (added_base, promoted) = state.enter_indented_scope(
                                            extra_base_indent,
                                            promote_continuation,
                                        )?;
                                        self.probe_stack.push(ProbeCmd::ExitIndentedScope {
                                            added_base,
                                            promoted,
                                        });
                                    }
                                    if !range.is_empty() {
                                        self.probe_stack.push(ProbeCmd::Range {
                                            start: range.start(),
                                            end: range.end(),
                                            mode,
                                            single_line,
                                            in_candidate,
                                            in_suffix,
                                            ignore_width,
                                        });
                                    }
                                    break;
                                }
                                Op::LineSuffix { range, width_mode } => {
                                    if !range.is_empty() {
                                        self.probe_suffixes
                                            .push(PendingSuffix { range, width_mode });
                                    }
                                }
                                Op::LineSuffixBoundary => {
                                    if !in_suffix
                                        && self.probe_suffix_head < self.probe_suffixes.len()
                                    {
                                        if !check_all_lines && (single_line || in_candidate) {
                                            return Ok(FitOutcome::Overflow);
                                        }
                                        if start < end {
                                            self.probe_stack.push(ProbeCmd::Range {
                                                start,
                                                end,
                                                mode,
                                                single_line,
                                                in_candidate,
                                                in_suffix,
                                                ignore_width,
                                            });
                                        }
                                        self.probe_stack.push(ProbeCmd::AfterSuffixFlush {
                                            kind: ProbeFlushKind::Boundary,
                                            in_candidate,
                                        });
                                        self.push_pending_suffixes_probe(in_candidate);
                                        break;
                                    }
                                }
                                Op::BreakParent => {
                                    if single_line || mode == Mode::Flat {
                                        return Ok(FitOutcome::Overflow);
                                    }
                                }
                                Op::ColumnBreak { optional_spacer } => {
                                    if !optional_spacer {
                                        if ignore_width {
                                            state.line_start = LinePosition::MidLine;
                                        } else if self.probe_text(
                                            &mut state,
                                            StrSlice::SPACE,
                                            1,
                                            true,
                                        ) == FitOutcome::Overflow
                                        {
                                            return Ok(FitOutcome::Overflow);
                                        }
                                    }
                                }
                                Op::TabRowBegin { .. } | Op::TabRowEnd => {}
                            }
                        }
                    }
                }
            }

            if self.probe_suffix_head < self.probe_suffixes.len() {
                self.push_pending_suffixes_probe(false);
                continue;
            }
            return Ok(FitOutcome::Fits);
        }
    }

    fn set_probe_overlay(&mut self, id: GroupId, mode: Mode) -> Result<(), SigilStitchError> {
        let group_count = self.probe_overlay.len();
        let Some(slot) = self.probe_overlay.get_mut(id.0) else {
            return Err(RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::InvalidGroupId {
                    group_id: id.0,
                    group_count,
                },
            }
            .into());
        };
        *slot = (self.probe_epoch, mode);
        Ok(())
    }

    fn resolve_group_mode_probe(
        &self,
        group: GroupId,
        op_index: usize,
    ) -> Result<Mode, SigilStitchError> {
        let group_count = self.probe_overlay.len();
        let Some(&(entry_epoch, entry_mode)) = self.probe_overlay.get(group.0) else {
            return Err(RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::InvalidGroupId {
                    group_id: group.0,
                    group_count,
                },
            }
            .into());
        };
        if entry_epoch == self.probe_epoch {
            return Ok(entry_mode);
        }
        self.group_modes[group.0].ok_or_else(|| {
            RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::UndecidedGroup {
                    group_id: group.0,
                    op_index,
                },
            }
            .into()
        })
    }

    /// Overflow-free remaining-width check for line-start indentation during probing.
    fn materialize_pending_indent_probe(&self, state: &mut LayoutState) -> FitOutcome {
        let Some(depth) = state.pending_indent_depth() else {
            return FitOutcome::Fits;
        };
        if let Some(max_depth) = self
            .width
            .saturating_sub(state.column)
            .checked_div(self.indent_unit_width)
        {
            if depth > max_depth {
                return FitOutcome::Overflow;
            }
            state.column += depth * self.indent_unit_width;
        }
        state.line_start = LinePosition::MidLine;
        if state.column > self.width {
            FitOutcome::Overflow
        } else {
            FitOutcome::Fits
        }
    }

    /// Overflow-free remaining-width check for text/flat-soft-line during probing.
    fn probe_text(
        &self,
        state: &mut LayoutState,
        slice: StrSlice,
        width: usize,
        indent_at_line_start: bool,
    ) -> FitOutcome {
        if slice.is_empty() {
            return FitOutcome::Fits;
        }
        if indent_at_line_start {
            if self.materialize_pending_indent_probe(state) == FitOutcome::Overflow {
                return FitOutcome::Overflow;
            }
        } else {
            state.line_start = LinePosition::MidLine;
        }
        let rem = self.width.saturating_sub(state.column);
        if width > rem {
            return FitOutcome::Overflow;
        }
        state.column += width;
        if state.column > self.width {
            FitOutcome::Overflow
        } else {
            FitOutcome::Fits
        }
    }
}

fn apply_signed_delta(
    value: usize,
    delta: isize,
    overflow: RenderError,
    underflow: RenderError,
) -> Result<usize, SigilStitchError> {
    if delta >= 0 {
        value
            .checked_add(delta.cast_unsigned())
            .ok_or_else(|| overflow.into())
    } else {
        value
            .checked_sub(delta.unsigned_abs())
            .ok_or_else(|| underflow.into())
    }
}

pub(in crate::code_renderer) fn render(
    program: &LayoutProgram,
    indent_unit: &str,
    indent_unit_width: usize,
    width: usize,
) -> Result<String, SigilStitchError> {
    let mut engine = Engine::new(
        program,
        indent_unit,
        indent_unit_width,
        width,
        EngineOptions::default(),
    );
    engine.execute()?;
    engine
        .tabular
        .align(engine.output, indent_unit, RenderPath::Layout)
}

#[cfg(test)]
pub(in crate::code_renderer) fn render_with_options(
    program: &LayoutProgram,
    indent_unit: &str,
    indent_unit_width: usize,
    width: usize,
    options: EngineOptions,
) -> Result<(String, LayoutStats, Vec<TraceEvent>), SigilStitchError> {
    let mut engine = Engine::new(program, indent_unit, indent_unit_width, width, options);
    engine.execute()?;
    let aligned = engine
        .tabular
        .align(engine.output, indent_unit, RenderPath::Layout)?;
    Ok((aligned, engine.stats, engine.trace))
}

#[cfg(test)]
pub(in crate::code_renderer) fn render_with_initial_epoch_for_test(
    program: &LayoutProgram,
    indent_unit: &str,
    indent_unit_width: usize,
    width: usize,
    initial_epoch: u64,
    preseeded_overlay: &[(GroupId, u64, Mode)],
) -> Result<(String, LayoutStats), SigilStitchError> {
    let mut engine = Engine::new(
        program,
        indent_unit,
        indent_unit_width,
        width,
        EngineOptions::default(),
    );
    engine.probe_epoch = initial_epoch;
    for &(id, epoch, mode) in preseeded_overlay {
        engine.probe_overlay[id.0] = (epoch, mode);
    }
    engine.execute()?;
    let aligned = engine
        .tabular
        .align(engine.output, indent_unit, RenderPath::Layout)?;
    Ok((aligned, engine.stats))
}
