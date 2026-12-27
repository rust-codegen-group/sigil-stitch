use super::{LayoutGroup, RenderAdapter, text_display_width};
use crate::code_node::{LayoutBlock, LayoutBreakMode, LayoutEdge};
use crate::error::{
    LayoutInvariantViolation, RenderCapacityOverflow, RenderError, RenderPath, SigilStitchError,
};
use crate::lang::CommentLayout;

#[derive(Clone, Copy, PartialEq, Eq)]
enum DirectEdgePhase {
    BeforeOpenIndent,
    AfterOpenIndent,
    InBody,
    AfterCloseDedent,
    Closed,
}

struct DirectGroup {
    break_mode: LayoutBreakMode,
    is_layout: bool,
    prefers_inner: bool,
    wrapper_indent: usize,
    body_conditional_indent: usize,
    edge_phase: Option<DirectEdgePhase>,
}

pub(super) struct DirectAdapter<'a> {
    indent_unit: &'a str,
    indent_unit_width: usize,
    output: String,
    indent_depth: usize,
    current_column: usize,
    at_line_start: bool,
    groups: Vec<DirectGroup>,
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
                is_layout: false,
                prefers_inner: false,
                wrapper_indent: 0,
                body_conditional_indent: 0,
                edge_phase: None,
            }],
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

    pub(super) fn finish(self) -> Result<String, SigilStitchError> {
        if self.groups.len() != 1 {
            return Err(RenderError::UnclosedGroup { path: Self::PATH }.into());
        }
        Ok(self.output)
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

    fn malformed_edges(prefers_inner: bool) -> SigilStitchError {
        if prefers_inner {
            RenderError::IncompletePreferredEdges.into()
        } else {
            RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::MalformedCoupledEdges { path: Self::PATH },
            }
            .into()
        }
    }
}

impl RenderAdapter for DirectAdapter<'_> {
    const PATH: RenderPath = RenderPath::Direct;

    fn raw_text(&mut self, text: &str) -> Result<(), SigilStitchError> {
        debug_assert!(!text.contains('\n'));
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
        self.reserve_output(1)?;
        self.output.push('\n');
        self.current_column = 0;
        self.at_line_start = true;
        Ok(())
    }

    fn soft_break(&mut self) -> Result<(), SigilStitchError> {
        if matches!(
            self.groups.last().map(|group| group.break_mode),
            Some(LayoutBreakMode::Empty)
        ) {
            Ok(())
        } else {
            self.ensure_indent()?;
            self.raw_text(" ")
        }
    }

    fn comment_text(&mut self, text: &str, layout: CommentLayout) -> Result<(), SigilStitchError> {
        match layout {
            CommentLayout::WidthAware => self.structured_text(text),
            CommentLayout::WidthOpaque => {
                for (index, line) in text.split('\n').enumerate() {
                    if index > 0 {
                        self.hard_break()?;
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

    fn layout_edge(&mut self, edge: LayoutEdge) -> Result<(), SigilStitchError> {
        let Some(group) = self.groups.last_mut().filter(|group| group.is_layout) else {
            return Err(Self::malformed_edges(false));
        };
        let prefers_inner = group.prefers_inner;
        let Some(phase) = group.edge_phase.as_mut() else {
            return Err(Self::malformed_edges(prefers_inner));
        };
        match (edge, *phase) {
            (LayoutEdge::OpenIndent, DirectEdgePhase::BeforeOpenIndent) => {
                group.wrapper_indent = group
                    .wrapper_indent
                    .checked_add(1)
                    .ok_or(RenderError::LayoutIndentOverflow { path: Self::PATH })?;
                *phase = DirectEdgePhase::AfterOpenIndent;
                Ok(())
            }
            (LayoutEdge::Open, DirectEdgePhase::AfterOpenIndent) => {
                *phase = DirectEdgePhase::InBody;
                Ok(())
            }
            (LayoutEdge::CloseDedent, DirectEdgePhase::InBody) => {
                if group.body_conditional_indent != 0 {
                    return Err(RenderError::UnbalancedLayoutIndent { path: Self::PATH }.into());
                }
                group.wrapper_indent = group
                    .wrapper_indent
                    .checked_sub(1)
                    .ok_or(RenderError::LayoutDedentUnderflow { path: Self::PATH })?;
                *phase = DirectEdgePhase::AfterCloseDedent;
                Ok(())
            }
            (LayoutEdge::Close, DirectEdgePhase::AfterCloseDedent) => {
                *phase = DirectEdgePhase::Closed;
                Ok(())
            }
            _ => Err(Self::malformed_edges(prefers_inner)),
        }
    }

    fn begin_layout(&mut self, layout: &LayoutBlock) -> Result<(), SigilStitchError> {
        self.structured_text(layout.flat_prefix())?;
        self.groups.push(DirectGroup {
            break_mode: layout.break_mode(),
            is_layout: true,
            prefers_inner: layout.prefers_inner_breaks(),
            wrapper_indent: 0,
            body_conditional_indent: 0,
            edge_phase: layout
                .has_synthetic_edges()
                .then_some(DirectEdgePhase::BeforeOpenIndent),
        });
        Ok(())
    }

    fn end_layout(&mut self, layout: &LayoutBlock) -> Result<(), SigilStitchError> {
        if self.groups.len() <= 1 || !self.groups.last().is_some_and(|group| group.is_layout) {
            return Err(RenderError::UnmatchedLayoutEnd { path: Self::PATH }.into());
        }
        let group = self.groups.last().expect("layout group checked");
        if let Some(phase) = group.edge_phase
            && phase != DirectEdgePhase::Closed
        {
            return Err(Self::malformed_edges(group.prefers_inner));
        }
        if group.wrapper_indent != 0 || group.body_conditional_indent != 0 {
            return Err(RenderError::UnbalancedLayoutIndent { path: Self::PATH }.into());
        }
        self.groups.pop();
        self.structured_text(layout.flat_suffix())
    }

    fn indent(&mut self) -> Result<(), SigilStitchError> {
        if let Some(group) = self.groups.last_mut().filter(|group| group.is_layout) {
            if let Some(phase) = group.edge_phase
                && phase != DirectEdgePhase::InBody
            {
                return Err(Self::malformed_edges(group.prefers_inner));
            }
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
            if let Some(phase) = group.edge_phase
                && phase != DirectEdgePhase::InBody
            {
                return Err(Self::malformed_edges(group.prefers_inner));
            }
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
            is_layout: false,
            prefers_inner: false,
            wrapper_indent: 0,
            body_conditional_indent: 0,
            edge_phase: None,
        });
        Ok(())
    }

    fn end_group(&mut self) -> Result<(), SigilStitchError> {
        if self.groups.len() <= 1 || self.groups.last().is_some_and(|group| group.is_layout) {
            return Err(RenderError::UnmatchedGroupEnd { path: Self::PATH }.into());
        }
        self.groups.pop();
        Ok(())
    }
}
