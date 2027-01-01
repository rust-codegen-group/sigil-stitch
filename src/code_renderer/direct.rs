use super::{LayoutGroup, RenderAdapter, ResolvedSuffixWidth, TabularState, text_display_width};
use crate::code_node::{
    CandidateEdgeWrap, LayoutBlock, LayoutBreakMode, LayoutRecipe, SuffixBreakPolicy,
    TabColumnKind, TabRowMode,
};
use crate::error::{
    LayoutInvariantViolation, RenderCapacityOverflow, RenderError, RenderPath, SigilStitchError,
};
use crate::lang::CommentLayout;

struct DirectGroup {
    break_mode: LayoutBreakMode,
    custom_flat_break: Option<String>,
    is_layout: bool,
    body_conditional_indent: usize,
    choice_edge_wrap: Option<CandidateEdgeWrap>,
}

struct CapturedSuffix {
    text: String,
    width_mode: ResolvedSuffixWidth,
    leading_tab_column: bool,
}

pub(super) struct DirectAdapter<'a> {
    indent_unit: &'a str,
    indent_unit_width: usize,
    output: String,
    indent_depth: usize,
    current_column: usize,
    at_line_start: bool,
    groups: Vec<DirectGroup>,
    pending_suffixes: Vec<CapturedSuffix>,
    capturing_suffix: Option<CapturedSuffix>,
    tabular: TabularState,
}

impl<'a> DirectAdapter<'a> {
    pub(super) fn new(indent_unit: &'a str, _width: usize) -> Self {
        Self {
            indent_unit,
            indent_unit_width: text_display_width(indent_unit),
            output: String::new(),
            indent_depth: 0,
            current_column: 0,
            at_line_start: true,
            groups: vec![DirectGroup {
                break_mode: LayoutBreakMode::Space,
                custom_flat_break: None,
                is_layout: false,
                body_conditional_indent: 0,
                choice_edge_wrap: None,
            }],
            pending_suffixes: Vec::new(),
            capturing_suffix: None,
            tabular: TabularState::new(),
        }
    }

    #[cfg(test)]
    pub(super) fn set_indent_depth_for_test(&mut self, depth: usize) {
        self.indent_depth = depth;
    }

    #[cfg(test)]
    pub(super) fn set_column_for_test(&mut self, column: usize) {
        self.current_column = column;
    }

    #[cfg(test)]
    pub(super) fn current_column_for_test(&self) -> usize {
        self.current_column
    }

    #[cfg(test)]
    pub(super) fn set_layout_indent_for_test(&mut self, depth: usize) {
        if let Some(group) = self.groups.last_mut() {
            group.body_conditional_indent = depth;
        }
    }

    pub(super) fn finish(mut self) -> Result<String, SigilStitchError> {
        if self.capturing_suffix.is_some()
            || self.groups.len() != 1
            || self.tabular.has_unclosed_rows()
        {
            return Err(RenderError::UnclosedGroup { path: Self::PATH }.into());
        }
        self.flush_pending_suffixes()?;
        self.tabular
            .align(self.output, self.indent_unit, Self::PATH)
    }

    fn reserve_output(&mut self, additional: usize) -> Result<(), SigilStitchError> {
        self.output
            .try_reserve(additional)
            .map_err(|_| RenderError::OutputCapacityOverflow {
                path: Self::PATH,
                kind: RenderCapacityOverflow::OutputBuffer,
            })?;
        Ok(())
    }

    fn flush_pending_suffixes(&mut self) -> Result<(), SigilStitchError> {
        if self.pending_suffixes.is_empty() {
            return Ok(());
        }
        let suffixes = std::mem::take(&mut self.pending_suffixes);
        for suffix in suffixes {
            let layout = match suffix.width_mode {
                ResolvedSuffixWidth::IgnoreWidth => CommentLayout::WidthOpaque,
                ResolvedSuffixWidth::MeasureWidth => CommentLayout::WidthAware,
            };
            if suffix.leading_tab_column {
                self.write_column_break_direct(TabColumnKind::Space, layout)?;
            }
            self.write_comment_direct(&suffix.text, layout)?;
        }
        Ok(())
    }

    fn write_column_break_direct(
        &mut self,
        kind: TabColumnKind,
        layout: CommentLayout,
    ) -> Result<(), SigilStitchError> {
        if kind == TabColumnKind::OptionalSpacer {
            self.tabular.record_break(self.output.len(), true);
            return Ok(());
        }
        self.ensure_indent()?;
        match layout {
            CommentLayout::WidthAware => self.raw_text(" ")?,
            CommentLayout::WidthOpaque => {
                self.reserve_output(1)?;
                self.output.push(' ');
                self.at_line_start = false;
            }
        }
        if kind == TabColumnKind::Space {
            self.tabular.record_break(self.output.len() - 1, false);
        }
        Ok(())
    }

    fn write_comment_direct(
        &mut self,
        text: &str,
        layout: CommentLayout,
    ) -> Result<(), SigilStitchError> {
        match layout {
            CommentLayout::WidthAware => {
                for (index, line) in text.split('\n').enumerate() {
                    if index > 0 {
                        self.flush_pending_suffixes()?;
                        self.emit_hard_break_now()?;
                    }
                    if !line.is_empty() {
                        self.ensure_indent()?;
                        self.raw_text(line)?;
                    }
                }
                Ok(())
            }
            CommentLayout::WidthOpaque => {
                for (index, line) in text.split('\n').enumerate() {
                    if index > 0 {
                        self.flush_pending_suffixes()?;
                        self.emit_hard_break_now()?;
                    }
                    if !line.is_empty() {
                        self.ensure_indent()?;
                        self.reserve_output(line.len())?;
                        self.output.push_str(line);
                        self.at_line_start = false;
                    }
                }
                Ok(())
            }
        }
    }

    fn emit_hard_break_now(&mut self) -> Result<(), SigilStitchError> {
        self.reserve_output(1)?;
        self.output.push('\n');
        self.current_column = 0;
        self.at_line_start = true;
        self.tabular.on_newline();
        Ok(())
    }

    fn pop_layout_group(&mut self) -> Result<DirectGroup, SigilStitchError> {
        if self.capturing_suffix.is_some()
            || self.groups.len() <= 1
            || !self.groups.last().is_some_and(|group| group.is_layout)
        {
            return Err(RenderError::UnmatchedLayoutEnd { path: Self::PATH }.into());
        }
        let group = self.groups.last().expect("layout group checked");
        if group.body_conditional_indent != 0 {
            return Err(RenderError::UnbalancedLayoutIndent { path: Self::PATH }.into());
        }
        Ok(self.groups.pop().expect("layout group checked"))
    }
}

impl RenderAdapter for DirectAdapter<'_> {
    const PATH: RenderPath = RenderPath::Direct;

    fn raw_text(&mut self, text: &str) -> Result<(), SigilStitchError> {
        debug_assert!(!text.contains('\n'));
        if let Some(capture) = self.capturing_suffix.as_mut() {
            capture.text.push_str(text);
            return Ok(());
        }
        let width = text_display_width(text);
        let next_column =
            self.current_column
                .checked_add(width)
                .ok_or(RenderError::OutputCapacityOverflow {
                    path: Self::PATH,
                    kind: RenderCapacityOverflow::ColumnWidth,
                })?;
        self.reserve_output(text.len())?;
        self.output.push_str(text);
        self.current_column = next_column;
        if !text.is_empty() {
            self.at_line_start = false;
        }
        Ok(())
    }

    fn ensure_indent(&mut self) -> Result<(), SigilStitchError> {
        if self.capturing_suffix.is_some() {
            return Ok(());
        }
        if self.at_line_start {
            let indent_width = self
                .indent_depth
                .checked_mul(self.indent_unit_width)
                .ok_or(RenderError::OutputCapacityOverflow {
                    path: Self::PATH,
                    kind: RenderCapacityOverflow::ColumnWidth,
                })?;
            let next_column = self.current_column.checked_add(indent_width).ok_or(
                RenderError::OutputCapacityOverflow {
                    path: Self::PATH,
                    kind: RenderCapacityOverflow::ColumnWidth,
                },
            )?;
            let total_bytes = self
                .indent_depth
                .checked_mul(self.indent_unit.len())
                .ok_or(RenderError::OutputCapacityOverflow {
                    path: Self::PATH,
                    kind: RenderCapacityOverflow::IndentBytes,
                })?;
            self.reserve_output(total_bytes)?;
            for _ in 0..self.indent_depth {
                self.output.push_str(self.indent_unit);
            }
            self.current_column = next_column;
            self.at_line_start = false;
        }
        Ok(())
    }

    fn hard_break(&mut self) -> Result<(), SigilStitchError> {
        if let Some(capture) = self.capturing_suffix.as_mut() {
            capture.text.push('\n');
            return Ok(());
        }
        self.flush_pending_suffixes()?;
        self.emit_hard_break_now()
    }

    fn soft_break(&mut self) -> Result<(), SigilStitchError> {
        if let Some(group) = self.groups.last() {
            if let Some(custom) = group.custom_flat_break.clone() {
                return self.structured_text(&custom);
            }
            if group.break_mode == LayoutBreakMode::Empty {
                return Ok(());
            }
        }
        self.ensure_indent()?;
        self.raw_text(" ")
    }

    fn comment_text(&mut self, text: &str, layout: CommentLayout) -> Result<(), SigilStitchError> {
        if let Some(capture) = self.capturing_suffix.as_mut() {
            capture.text.push_str(text);
            return Ok(());
        }
        self.write_comment_direct(text, layout)
    }

    fn begin_layout(&mut self, layout: &LayoutBlock) -> Result<(), SigilStitchError> {
        let (flat_prefix, break_mode, custom_flat_break, choice_edge_wrap) = match layout.recipe() {
            LayoutRecipe::Group(group) => (
                group.flat_prefix.as_str(),
                group.break_mode,
                group.custom_flat_break.clone(),
                None,
            ),
            LayoutRecipe::Choice(choice) => (
                choice
                    .leading
                    .first()
                    .map_or(choice.fallback.prefix.as_str(), |c| c.prefix.as_str()),
                choice.body_break_mode,
                None,
                Some(
                    choice
                        .leading
                        .first()
                        .map_or(choice.fallback.edge_wrap, |c| c.edge_wrap),
                ),
            ),
            LayoutRecipe::LineSuffix(_)
            | LayoutRecipe::LineSuffixBoundary
            | LayoutRecipe::TabColumn { .. }
            | LayoutRecipe::TabRow { .. } => ("", LayoutBreakMode::Space, None, None),
        };
        self.structured_text(flat_prefix)?;
        if let Some(CandidateEdgeWrap::HardLineIndented { extra_indent, .. }) = choice_edge_wrap {
            self.hard_break()?;
            self.indent_depth = self
                .indent_depth
                .checked_add(extra_indent)
                .ok_or(RenderError::IndentOverflow { path: Self::PATH })?;
        }
        self.groups.push(DirectGroup {
            break_mode,
            custom_flat_break,
            is_layout: true,
            body_conditional_indent: 0,
            choice_edge_wrap,
        });
        Ok(())
    }

    fn end_layout(&mut self, layout: &LayoutBlock) -> Result<(), SigilStitchError> {
        let popped = self.pop_layout_group()?;
        if let Some(CandidateEdgeWrap::HardLineIndented {
            extra_indent,
            break_before_suffix,
        }) = popped.choice_edge_wrap
        {
            self.indent_depth = self
                .indent_depth
                .checked_sub(extra_indent)
                .ok_or(RenderError::DedentUnderflow { path: Self::PATH })?;
            if break_before_suffix {
                self.hard_break()?;
            }
        }
        let flat_suffix = match layout.recipe() {
            LayoutRecipe::Group(group) => group.flat_suffix.as_str(),
            LayoutRecipe::Choice(choice) => choice
                .leading
                .first()
                .map_or(choice.fallback.suffix.as_str(), |c| c.suffix.as_str()),
            LayoutRecipe::LineSuffix(_)
            | LayoutRecipe::LineSuffixBoundary
            | LayoutRecipe::TabColumn { .. }
            | LayoutRecipe::TabRow { .. } => "",
        };
        self.structured_text(flat_suffix)
    }

    fn begin_adopted_group(
        &mut self,
        outer: &LayoutBlock,
        inner: &LayoutBlock,
    ) -> Result<(), SigilStitchError> {
        let LayoutRecipe::Group(outer_group) = outer.recipe() else {
            return self.begin_layout(outer);
        };
        let LayoutRecipe::Group(inner_group) = inner.recipe() else {
            return self.begin_layout(outer);
        };
        self.structured_text(&outer_group.flat_prefix)?;
        self.structured_text(&inner_group.flat_prefix)?;
        self.groups.push(DirectGroup {
            break_mode: inner_group.break_mode,
            custom_flat_break: inner_group.custom_flat_break.clone(),
            is_layout: true,
            body_conditional_indent: 0,
            choice_edge_wrap: None,
        });
        Ok(())
    }

    fn end_adopted_group(
        &mut self,
        outer: &LayoutBlock,
        inner: &LayoutBlock,
    ) -> Result<(), SigilStitchError> {
        self.pop_layout_group()?;
        if let LayoutRecipe::Group(inner_group) = inner.recipe() {
            self.structured_text(&inner_group.flat_suffix)?;
        }
        if let LayoutRecipe::Group(outer_group) = outer.recipe() {
            self.structured_text(&outer_group.flat_suffix)?;
        }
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
        self.pop_layout_group()?;
        self.structured_text(&inner_group.flat_suffix)?;
        self.groups.push(DirectGroup {
            break_mode: outer_group.break_mode,
            custom_flat_break: outer_group.custom_flat_break.clone(),
            is_layout: true,
            body_conditional_indent: 0,
            choice_edge_wrap: None,
        });
        Ok(())
    }

    fn end_adopted_tail(&mut self, outer: &LayoutBlock) -> Result<(), SigilStitchError> {
        let LayoutRecipe::Group(outer_group) = outer.recipe() else {
            return Err(RenderError::UnmatchedLayoutEnd { path: Self::PATH }.into());
        };
        self.pop_layout_group()?;
        self.structured_text(&outer_group.flat_suffix)
    }

    fn begin_cascade_source(&mut self) -> usize {
        0
    }

    fn mark_next_choice_as_cascade_source(&mut self) {}

    fn arm_cascade_for_next_group(&mut self, _source_start: usize) -> Option<usize> {
        None
    }

    fn restore_cascade(&mut self, _saved: Option<usize>) {}

    fn begin_cascade_indent_tail(
        &mut self,
        _source_start: usize,
        _extra_indent: usize,
    ) -> Result<(), SigilStitchError> {
        Ok(())
    }

    fn end_cascade_indent_tail(&mut self) -> Result<(), SigilStitchError> {
        Ok(())
    }

    fn begin_line_suffix(
        &mut self,
        width_mode: ResolvedSuffixWidth,
        _break_policy: SuffixBreakPolicy,
        leading_tab_column: bool,
    ) -> Result<(), SigilStitchError> {
        if self.capturing_suffix.is_some() {
            return Err(RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::DisallowedLineSuffixOp { op_index: 0 },
            }
            .into());
        }
        self.capturing_suffix = Some(CapturedSuffix {
            text: String::new(),
            width_mode,
            leading_tab_column,
        });
        Ok(())
    }

    fn end_line_suffix(&mut self) -> Result<(), SigilStitchError> {
        let Some(captured) = self.capturing_suffix.take() else {
            return Err(RenderError::UnmatchedLayoutEnd { path: Self::PATH }.into());
        };
        if !captured.text.is_empty() {
            self.pending_suffixes.push(captured);
        }
        Ok(())
    }

    fn line_suffix_boundary(&mut self) -> Result<(), SigilStitchError> {
        if !self.pending_suffixes.is_empty() {
            self.flush_pending_suffixes()?;
            self.emit_hard_break_now()?;
        }
        Ok(())
    }

    fn column_break(&mut self, kind: TabColumnKind) -> Result<(), SigilStitchError> {
        if self.capturing_suffix.is_some() {
            return Err(RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::DisallowedLineSuffixOp { op_index: 0 },
            }
            .into());
        }
        self.write_column_break_direct(kind, CommentLayout::WidthAware)
    }

    fn begin_tab_row(&mut self, mode: TabRowMode) -> Result<(), SigilStitchError> {
        if self.capturing_suffix.is_some() {
            return Err(RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::DisallowedLineSuffixOp { op_index: 0 },
            }
            .into());
        }
        self.tabular.begin_row(mode, self.output.len());
        Ok(())
    }

    fn end_tab_row(&mut self) -> Result<(), SigilStitchError> {
        if self.capturing_suffix.is_some() {
            return Err(RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::DisallowedLineSuffixOp { op_index: 0 },
            }
            .into());
        }
        self.tabular.end_row(&self.output, Self::PATH)
    }

    fn indent(&mut self) -> Result<(), SigilStitchError> {
        if let Some(group) = self.groups.last_mut().filter(|group| group.is_layout) {
            group.body_conditional_indent = group
                .body_conditional_indent
                .checked_add(1)
                .ok_or(RenderError::LayoutIndentOverflow { path: Self::PATH })?;
        } else {
            self.indent_depth = self
                .indent_depth
                .checked_add(1)
                .ok_or(RenderError::IndentOverflow { path: Self::PATH })?;
        }
        Ok(())
    }

    fn dedent(&mut self) -> Result<(), SigilStitchError> {
        if let Some(group) = self.groups.last_mut().filter(|group| group.is_layout) {
            group.body_conditional_indent = group
                .body_conditional_indent
                .checked_sub(1)
                .ok_or(RenderError::LayoutDedentUnderflow { path: Self::PATH })?;
        } else {
            self.indent_depth = self
                .indent_depth
                .checked_sub(1)
                .ok_or(RenderError::DedentUnderflow { path: Self::PATH })?;
        }
        Ok(())
    }

    fn begin_group(&mut self, _group: LayoutGroup) -> Result<(), SigilStitchError> {
        self.groups.push(DirectGroup {
            break_mode: LayoutBreakMode::Space,
            custom_flat_break: None,
            is_layout: false,
            body_conditional_indent: 0,
            choice_edge_wrap: None,
        });
        Ok(())
    }

    fn end_group(&mut self) -> Result<(), SigilStitchError> {
        if self.capturing_suffix.is_some()
            || self.groups.len() <= 1
            || self.groups.last().is_some_and(|group| group.is_layout)
        {
            return Err(RenderError::UnmatchedGroupEnd { path: Self::PATH }.into());
        }
        self.groups.pop();
        Ok(())
    }
}
