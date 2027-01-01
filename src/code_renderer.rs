mod direct;
mod layout;
#[cfg(test)]
mod tests;

use crate::code_block::CodeBlock;
use crate::code_node::{
    CodeNode, CoupledEdgeShape, GroupBinding, GroupEdgeMode, LayoutBlock, LayoutGroupMode,
    LayoutRecipe, SuffixBreakPolicy, SuffixWidthMode, TabColumnKind, TabRowMode,
    TrailingCommaPolicy,
};
use crate::error::{RenderCapacityOverflow, RenderError, RenderPath, SigilStitchError};
use crate::import::ImportGroup;
use crate::lang::{CommentLayout, RendererLang};
use crate::source_preparation::SourcePreparer;
use crate::type_name::TypeName;
use crate::type_name_lowering::DiagnosticPath;
use direct::DirectAdapter;
use layout::LayoutAdapter;

/// Terminal renderer for fully prepared structured source.
///
/// The renderer owns only stable configuration. Each render call creates one
/// call-local output adapter and interprets every node through the same
/// semantic walker.
pub struct CodeRenderer<'a> {
    lang: &'a dyn RendererLang,
    imports: &'a ImportGroup,
    width: usize,
}

impl<'a> CodeRenderer<'a> {
    /// Create a new renderer with the given language, imports, and target width.
    pub fn new(lang: &'a dyn RendererLang, imports: &'a ImportGroup, width: usize) -> Self {
        Self {
            lang,
            imports,
            width,
        }
    }

    /// Render a CodeBlock to string.
    pub fn render(&self, block: &CodeBlock) -> Result<String, SigilStitchError> {
        let preparer = SourcePreparer::new(self.lang);
        let prepared = preparer.prepare_source_block(block, DiagnosticPath::root("standalone"))?;
        self.render_prepared(&prepared)
    }

    pub(crate) fn render_prepared(&self, block: &CodeBlock) -> Result<String, SigilStitchError> {
        let indent_unit = validate_indent_unit(self.lang)?;
        let nodes = &block.nodes;
        if requires_layout_adapter(nodes) {
            let mut adapter = LayoutAdapter::new(indent_unit, self.width);
            adapter.begin_group(LayoutGroup::IndependentBreaks)?;
            self.walk_nodes(nodes, &mut adapter)?;
            adapter.end_group()?;
            adapter.finish()
        } else {
            let mut adapter = DirectAdapter::new(indent_unit, self.width);
            adapter.begin_group(LayoutGroup::IndependentBreaks)?;
            self.walk_nodes(nodes, &mut adapter)?;
            adapter.end_group()?;
            adapter.finish()
        }
    }

    fn resolve_terminal_type(
        &self,
        type_name: &TypeName,
        path: RenderPath,
    ) -> Result<String, SigilStitchError> {
        match type_name {
            TypeName::Primitive(name) | TypeName::Raw(name) => Ok(name.clone()),
            TypeName::Importable {
                module,
                name,
                qualified: false,
                ..
            } => {
                let resolved = self
                    .imports
                    .resolved_name(module, name)
                    .unwrap_or(name)
                    .to_string();
                Ok(self.lang.qualify_import_reference(module, name, &resolved))
            }
            _ => Err(RenderError::UnexpectedTypeReference { path }.into()),
        }
    }

    fn resolve_comment(lang: &dyn RendererLang, text: &str) -> String {
        let prefix = lang.line_comment_prefix();
        let suffix = lang.line_comment_suffix();
        text.split('\n')
            .map(|line| {
                if line.is_empty() {
                    format!("{prefix}{suffix}")
                } else {
                    format!("{prefix} {line}{suffix}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn resolve_suffix_width(
        &self,
        mode: SuffixWidthMode,
        nodes: &[CodeNode],
    ) -> ResolvedSuffixWidth {
        match mode {
            SuffixWidthMode::IgnoreWidth => ResolvedSuffixWidth::IgnoreWidth,
            SuffixWidthMode::MeasureWidth => ResolvedSuffixWidth::MeasureWidth,
            SuffixWidthMode::FromCommentLayout => {
                let is_opaque = nodes.iter().find_map(|node| match node {
                    CodeNode::Comment(comment) => {
                        Some(self.lang.comment_layout(comment) == CommentLayout::WidthOpaque)
                    }
                    _ => None,
                });
                if is_opaque.unwrap_or(false) {
                    ResolvedSuffixWidth::IgnoreWidth
                } else {
                    ResolvedSuffixWidth::MeasureWidth
                }
            }
        }
    }

    fn walk_nodes<A: RenderAdapter>(
        &self,
        nodes: &[CodeNode],
        adapter: &mut A,
    ) -> Result<(), SigilStitchError> {
        for (index, node) in nodes.iter().enumerate() {
            match node {
                CodeNode::Literal(text) | CodeNode::InlineLiteral(text) => {
                    if matches!(
                        nodes.get(index + 1),
                        Some(CodeNode::Comment(comment))
                            if self.lang.comment_layout(comment) == CommentLayout::WidthOpaque
                    ) {
                        let code_len = text.trim_end_matches([' ', '\t']).len();
                        if code_len > 0 {
                            adapter.structured_text(&text[..code_len])?;
                        }
                        if code_len < text.len() {
                            adapter.comment_text(&text[code_len..], CommentLayout::WidthOpaque)?;
                        }
                    } else {
                        adapter.structured_text(text)?;
                    }
                }
                CodeNode::TypeRef(type_name) => {
                    adapter.structured_text(&self.resolve_terminal_type(type_name, A::PATH)?)?;
                }
                CodeNode::FloatValue(value) => {
                    return Err(RenderError::UnexpectedFloatValue {
                        path: A::PATH,
                        language: self.lang.file_extension().to_string(),
                        value: *value,
                    }
                    .into());
                }
                CodeNode::NameRef(name) => {
                    adapter.structured_text(&self.lang.escape_reserved(name))?;
                }
                CodeNode::StringLit(value) => {
                    adapter.opaque_text(&self.lang.render_string_literal(value))?;
                }
                CodeNode::VerbatimStr(value) => {
                    adapter.opaque_text(&self.lang.render_verbatim_string(value))?;
                }
                CodeNode::Nested(block) => {
                    adapter.begin_group(LayoutGroup::IndependentBreaks)?;
                    self.walk_nodes(&block.nodes, adapter)?;
                    adapter.end_group()?;
                }
                CodeNode::Layout(layout) => match layout.recipe() {
                    LayoutRecipe::LineSuffix(recipe) => {
                        let width_mode =
                            self.resolve_suffix_width(recipe.width_mode, layout.nodes());
                        adapter.begin_line_suffix(
                            width_mode,
                            recipe.break_policy,
                            recipe.leading_tab_column,
                        )?;
                        self.walk_nodes(layout.nodes(), adapter)?;
                        adapter.end_line_suffix()?;
                    }
                    LayoutRecipe::LineSuffixBoundary => {
                        adapter.line_suffix_boundary()?;
                    }
                    LayoutRecipe::TabColumn { kind } => {
                        adapter.column_break(*kind)?;
                    }
                    LayoutRecipe::TabRow { mode } => {
                        adapter.begin_tab_row(*mode)?;
                        self.walk_nodes(layout.nodes(), adapter)?;
                        adapter.end_tab_row()?;
                    }
                    LayoutRecipe::Group(group)
                        if group.group_binding == GroupBinding::AdoptDirectChild
                            && !matches!(group.edge_mode, GroupEdgeMode::SeparateInner) =>
                    {
                        if let Some((inner, tail)) =
                            find_adoptable_child_group(group, layout.nodes())
                        {
                            adapter.begin_adopted_group(layout, inner)?;
                            if is_hanging_continuation(inner) {
                                self.walk_hanging_continuation_adopted(inner.nodes(), adapter)?;
                            } else {
                                self.walk_nodes(inner.nodes(), adapter)?;
                            }
                            if tail.is_empty() {
                                adapter.end_adopted_group(layout, inner)?;
                            } else {
                                adapter.begin_adopted_tail(layout, inner)?;
                                self.walk_nodes(tail, adapter)?;
                                adapter.end_adopted_tail(layout)?;
                            }
                        } else {
                            adapter.begin_layout(layout)?;
                            self.walk_nodes(layout.nodes(), adapter)?;
                            adapter.end_layout(layout)?;
                        }
                    }
                    LayoutRecipe::Group(group)
                        if LayoutBlock::is_plain_cascade_container(group)
                            && matches!(
                                group.group_binding,
                                GroupBinding::CascadeBreakToTail
                                    | GroupBinding::CascadeIndentToTail { .. }
                            ) =>
                    {
                        match group.group_binding {
                            GroupBinding::CascadeBreakToTail => match layout.nodes() {
                                [
                                    first @ CodeNode::Layout(_),
                                    second @ CodeNode::Layout(_),
                                    rest @ ..,
                                ] => {
                                    let source_start = adapter.begin_cascade_source();
                                    self.walk_cascade_source(first, adapter)?;
                                    let saved = adapter.arm_cascade_for_next_group(source_start);
                                    let second_result =
                                        self.walk_nodes(std::slice::from_ref(second), adapter);
                                    adapter.restore_cascade(saved);
                                    second_result?;
                                    if !rest.is_empty() {
                                        self.walk_nodes(rest, adapter)?;
                                    }
                                }
                                nodes => {
                                    self.walk_nodes(nodes, adapter)?;
                                }
                            },
                            GroupBinding::CascadeIndentToTail { extra_indent } => {
                                match layout.nodes() {
                                    [first @ CodeNode::Layout(_), tail @ ..]
                                        if !tail.is_empty() =>
                                    {
                                        let source_start = adapter.begin_cascade_source();
                                        self.walk_nodes(std::slice::from_ref(first), adapter)?;
                                        adapter.begin_cascade_indent_tail(
                                            source_start,
                                            extra_indent,
                                        )?;
                                        self.walk_nodes(tail, adapter)?;
                                        adapter.end_cascade_indent_tail()?;
                                    }
                                    nodes => {
                                        self.walk_nodes(nodes, adapter)?;
                                    }
                                }
                            }
                            GroupBinding::Own | GroupBinding::AdoptDirectChild => {
                                unreachable!("group_binding filtered by match guard")
                            }
                        }
                    }
                    LayoutRecipe::Group(_) | LayoutRecipe::Choice(_) => {
                        adapter.begin_layout(layout)?;
                        if is_hanging_continuation(layout) {
                            self.walk_hanging_continuation_standalone(layout.nodes(), adapter)?;
                        } else {
                            self.walk_nodes(layout.nodes(), adapter)?;
                        }
                        adapter.end_layout(layout)?;
                    }
                },
                CodeNode::Comment(text) => {
                    let rendered = Self::resolve_comment(self.lang, text);
                    adapter.comment_text(&rendered, self.lang.comment_layout(text))?;
                }
                CodeNode::Attribute(text) => {
                    adapter.structured_text(&self.lang.render_attribute(text))?;
                }
                CodeNode::SoftBreak => adapter.soft_break()?,
                CodeNode::Indent => adapter.indent()?,
                CodeNode::Dedent => adapter.dedent()?,
                CodeNode::StatementBegin => adapter.ensure_indent()?,
                CodeNode::StatementEnd => {
                    let suffix = self.lang.render_statement_end()?;
                    if !suffix.is_empty() {
                        adapter.structured_text(suffix)?;
                    }
                }
                CodeNode::Newline => adapter.hard_break()?,
                CodeNode::BlockOpenIntent { condition, intent } => {
                    let open = self.lang.render_block_open(*intent, condition)?;
                    if !open.is_empty() {
                        adapter.structured_text(open)?;
                    }
                }
                CodeNode::BlockCloseIntent { condition, intent } => {
                    let close = self.lang.render_block_close(*intent, condition)?;
                    if !close.is_empty() {
                        adapter.structured_text(close)?;
                    }
                }
                CodeNode::BranchCloseIntent { condition, intent } => {
                    let transition = self.lang.render_branch_transition(*intent, condition)?;
                    if !transition.is_empty() {
                        adapter.structured_text(&transition)?;
                    }
                }
                CodeNode::Sequence(children) => {
                    adapter.begin_group(LayoutGroup::ConsistentBreaks)?;
                    self.walk_nodes(children, adapter)?;
                    adapter.end_group()?;
                }
            }
        }
        Ok(())
    }

    fn walk_cascade_source<A: RenderAdapter>(
        &self,
        node: &CodeNode,
        adapter: &mut A,
    ) -> Result<(), SigilStitchError> {
        if let CodeNode::Layout(layout) = node {
            match layout.recipe() {
                LayoutRecipe::Choice(_) => {
                    adapter.mark_next_choice_as_cascade_source();
                }
                LayoutRecipe::Group(group)
                    if group.group_binding == GroupBinding::CascadeBreakToTail
                        && LayoutBlock::is_plain_cascade_container(group) =>
                {
                    if let [
                        first @ CodeNode::Layout(_),
                        second @ CodeNode::Layout(_),
                        rest @ ..,
                    ] = layout.nodes()
                    {
                        let source_start = adapter.begin_cascade_source();
                        self.walk_cascade_source(first, adapter)?;
                        let saved = adapter.arm_cascade_for_next_group(source_start);
                        let second_result = if rest.is_empty() {
                            self.walk_cascade_source(second, adapter)
                        } else {
                            self.walk_nodes(std::slice::from_ref(second), adapter)
                        };
                        adapter.restore_cascade(saved);
                        second_result?;
                        if !rest.is_empty() {
                            self.walk_nodes(rest, adapter)?;
                        }
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
        self.walk_nodes(std::slice::from_ref(node), adapter)
    }

    fn walk_hanging_continuation_standalone<A: RenderAdapter>(
        &self,
        nodes: &[CodeNode],
        adapter: &mut A,
    ) -> Result<(), SigilStitchError> {
        let Some((head, tail)) = nodes.split_first() else {
            return Ok(());
        };
        self.walk_nodes(std::slice::from_ref(head), adapter)?;
        if !tail.is_empty() {
            adapter.indent()?;
            self.walk_nodes(tail, adapter)?;
            adapter.dedent()?;
        }
        Ok(())
    }

    fn walk_hanging_continuation_adopted<A: RenderAdapter>(
        &self,
        nodes: &[CodeNode],
        adapter: &mut A,
    ) -> Result<(), SigilStitchError> {
        let Some((head, tail)) = nodes.split_first() else {
            return Ok(());
        };
        adapter.indent()?;
        self.walk_nodes(std::slice::from_ref(head), adapter)?;
        adapter.dedent()?;
        self.walk_nodes(tail, adapter)
    }
}

fn is_hanging_continuation(layout: &LayoutBlock) -> bool {
    matches!(
        layout.recipe(),
        LayoutRecipe::Group(group)
            if matches!(
                group.edge_mode,
                GroupEdgeMode::Coupled(CoupledEdgeShape::HangingContinuation)
            )
    )
}

fn adoptable_single_child(inner: &LayoutBlock) -> Option<(&LayoutBlock, &[CodeNode])> {
    let LayoutRecipe::Group(inner_group) = inner.recipe() else {
        return None;
    };
    let compatible_edge = matches!(
        inner_group.edge_mode,
        GroupEdgeMode::None
            | GroupEdgeMode::Coupled(
                CoupledEdgeShape::InlineLeading { .. } | CoupledEdgeShape::HangingContinuation
            )
    );
    compatible_edge.then_some((inner, &[]))
}

/// Match an adoptable direct child group for [`GroupBinding::AdoptDirectChild`].
///
/// Supports either:
/// - `[Layout(Group)]` or single-layer `[Nested([Layout(Group)])]` where the
///   inner group has `None`, `InlineLeading`, or `HangingContinuation` edges
///   (no trailing siblings), or
/// - `[Layout(Group(Coupled(Enclosed))), tail..]` when the outer consistent
///   group carries no delimiters, custom flat breaks, or edges of its own,
///   coupling the enclosed delimiter's break decision with the flat probe of
///   `tail`.
fn find_adoptable_child_group<'a>(
    outer: &crate::code_node::GroupRecipe,
    nodes: &'a [CodeNode],
) -> Option<(&'a LayoutBlock, &'a [CodeNode])> {
    match nodes {
        [CodeNode::Layout(inner)] => adoptable_single_child(inner),
        [CodeNode::Nested(nested)] => match nested.nodes.as_slice() {
            [CodeNode::Layout(inner)] => adoptable_single_child(inner),
            _ => None,
        },
        [CodeNode::Layout(inner), tail @ ..] if !tail.is_empty() => {
            if outer.group_mode != LayoutGroupMode::Consistent
                || outer.edge_mode != GroupEdgeMode::None
                || outer.custom_flat_break.is_some()
                || !outer.flat_prefix.is_empty()
                || !outer.broken_prefix.is_empty()
                || !outer.flat_suffix.is_empty()
                || !outer.broken_suffix.is_empty()
                || outer.trailing_comma != TrailingCommaPolicy::Never
            {
                return None;
            }
            let LayoutRecipe::Group(inner_group) = inner.recipe() else {
                return None;
            };
            matches!(
                inner_group.edge_mode,
                GroupEdgeMode::Coupled(CoupledEdgeShape::Enclosed { .. })
            )
            .then_some((inner, tail))
        }
        _ => None,
    }
}

/// Resolved width policy for a deferred line-suffix entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResolvedSuffixWidth {
    /// Emit exact bytes without charging width against the preceding code line.
    IgnoreWidth,
    /// Measure suffix display width on the line where it flushes.
    MeasureWidth,
}

#[derive(Clone, Copy)]
enum LayoutGroup {
    IndependentBreaks,
    ConsistentBreaks,
}

trait RenderAdapter {
    const PATH: RenderPath;

    fn raw_text(&mut self, text: &str) -> Result<(), SigilStitchError>;
    fn ensure_indent(&mut self) -> Result<(), SigilStitchError>;
    fn hard_break(&mut self) -> Result<(), SigilStitchError>;
    fn soft_break(&mut self) -> Result<(), SigilStitchError>;
    fn begin_layout(&mut self, layout: &LayoutBlock) -> Result<(), SigilStitchError>;
    fn end_layout(&mut self, layout: &LayoutBlock) -> Result<(), SigilStitchError>;
    fn begin_adopted_group(
        &mut self,
        outer: &LayoutBlock,
        inner: &LayoutBlock,
    ) -> Result<(), SigilStitchError>;
    fn end_adopted_group(
        &mut self,
        outer: &LayoutBlock,
        inner: &LayoutBlock,
    ) -> Result<(), SigilStitchError>;
    fn begin_adopted_tail(
        &mut self,
        outer: &LayoutBlock,
        inner: &LayoutBlock,
    ) -> Result<(), SigilStitchError>;
    fn end_adopted_tail(&mut self, outer: &LayoutBlock) -> Result<(), SigilStitchError>;
    fn begin_cascade_source(&mut self) -> usize;
    fn mark_next_choice_as_cascade_source(&mut self);
    fn arm_cascade_for_next_group(&mut self, source_start: usize) -> Option<usize>;
    fn restore_cascade(&mut self, saved: Option<usize>);
    fn begin_cascade_indent_tail(
        &mut self,
        source_start: usize,
        extra_indent: usize,
    ) -> Result<(), SigilStitchError>;
    fn end_cascade_indent_tail(&mut self) -> Result<(), SigilStitchError>;
    fn begin_line_suffix(
        &mut self,
        width_mode: ResolvedSuffixWidth,
        break_policy: SuffixBreakPolicy,
        leading_tab_column: bool,
    ) -> Result<(), SigilStitchError>;
    fn end_line_suffix(&mut self) -> Result<(), SigilStitchError>;
    fn line_suffix_boundary(&mut self) -> Result<(), SigilStitchError>;
    fn column_break(&mut self, kind: TabColumnKind) -> Result<(), SigilStitchError>;
    fn begin_tab_row(&mut self, mode: TabRowMode) -> Result<(), SigilStitchError>;
    fn end_tab_row(&mut self) -> Result<(), SigilStitchError>;
    fn indent(&mut self) -> Result<(), SigilStitchError>;
    fn dedent(&mut self) -> Result<(), SigilStitchError>;
    fn begin_group(&mut self, group: LayoutGroup) -> Result<(), SigilStitchError>;
    fn end_group(&mut self) -> Result<(), SigilStitchError>;

    fn comment_text(&mut self, text: &str, layout: CommentLayout) -> Result<(), SigilStitchError> {
        let _ = layout;
        self.structured_text(text)
    }

    fn structured_text(&mut self, text: &str) -> Result<(), SigilStitchError> {
        for (index, line) in text.split('\n').enumerate() {
            if index > 0 {
                self.hard_break()?;
            }
            if !line.is_empty() {
                self.ensure_indent()?;
                self.raw_text(line)?;
            }
        }
        Ok(())
    }

    fn opaque_text(&mut self, text: &str) -> Result<(), SigilStitchError> {
        for (index, line) in text.split('\n').enumerate() {
            if index > 0 {
                self.hard_break()?;
            }
            if !line.is_empty() {
                if index == 0 {
                    self.ensure_indent()?;
                }
                self.raw_text(line)?;
            }
        }
        Ok(())
    }
}

pub(crate) fn validate_indent_unit(lang: &dyn RendererLang) -> Result<&str, SigilStitchError> {
    let indent_unit = lang.indent_unit();
    if indent_unit.contains('\n') {
        return Err(RenderError::InvalidIndentUnit {
            language: lang.file_extension().to_owned(),
        }
        .into());
    }
    Ok(indent_unit)
}

pub(crate) fn text_display_width(text: &str) -> usize {
    if !text.contains('\t') {
        unicode_width::UnicodeWidthStr::width(text)
    } else {
        text.split('\t')
            .map(unicode_width::UnicodeWidthStr::width)
            .sum::<usize>()
            + text.bytes().filter(|&b| b == b'\t').count()
    }
}

pub(super) fn requires_layout_adapter(nodes: &[CodeNode]) -> bool {
    nodes.iter().any(|node| match node {
        CodeNode::SoftBreak => true,
        CodeNode::Nested(block) => requires_layout_adapter(&block.nodes),
        CodeNode::Layout(layout) => layout_requires_layout_adapter(layout),
        CodeNode::Sequence(children) => requires_layout_adapter(children),
        CodeNode::Literal(_)
        | CodeNode::TypeRef(_)
        | CodeNode::FloatValue(_)
        | CodeNode::NameRef(_)
        | CodeNode::StringLit(_)
        | CodeNode::VerbatimStr(_)
        | CodeNode::InlineLiteral(_)
        | CodeNode::Comment(_)
        | CodeNode::Attribute(_)
        | CodeNode::Indent
        | CodeNode::Dedent
        | CodeNode::StatementBegin
        | CodeNode::StatementEnd
        | CodeNode::Newline
        | CodeNode::BlockOpenIntent { .. }
        | CodeNode::BlockCloseIntent { .. }
        | CodeNode::BranchCloseIntent { .. } => false,
    })
}

fn layout_requires_layout_adapter(layout: &LayoutBlock) -> bool {
    match layout.recipe() {
        LayoutRecipe::Choice(_)
        | LayoutRecipe::LineSuffix(_)
        | LayoutRecipe::LineSuffixBoundary
        | LayoutRecipe::TabColumn { .. }
        | LayoutRecipe::TabRow { .. } => true,
        LayoutRecipe::Group(group) => {
            group.force_break()
                || group.trailing_comma != TrailingCommaPolicy::Never
                || group.edge_mode != GroupEdgeMode::None
                || group.group_binding != GroupBinding::Own
                || group.custom_flat_break.is_some()
                || group.flat_prefix != group.broken_prefix
                || group.flat_suffix != group.broken_suffix
                || requires_layout_adapter(layout.nodes())
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ColumnBreakEntry {
    byte_offset: usize,
    row_depth: usize,
    line_index: usize,
    optional_spacer: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColumnFlushEdge {
    BeforeLine(usize),
    AfterLine(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TabRowFrame {
    start_line_index: usize,
    start_byte_offset: usize,
    breaks_start_idx: usize,
    mode: TabRowMode,
}

#[derive(Clone, Copy, Debug)]
struct TabularCheckpoint {
    line_index: usize,
    breaks_len: usize,
    flushes_len: usize,
    rows_len: usize,
}

#[derive(Default)]
struct TabularState {
    line_index: usize,
    column_breaks: Vec<ColumnBreakEntry>,
    column_flushes: Vec<ColumnFlushEdge>,
    tab_row_stack: Vec<TabRowFrame>,
}

impl TabularState {
    fn new() -> Self {
        Self::default()
    }

    fn on_newline(&mut self) {
        self.line_index += 1;
    }

    fn record_break(&mut self, byte_offset: usize, optional_spacer: bool) {
        self.column_breaks.push(ColumnBreakEntry {
            byte_offset,
            row_depth: self.tab_row_stack.len(),
            line_index: self.line_index,
            optional_spacer,
        });
    }

    fn begin_row(&mut self, mode: TabRowMode, start_byte_offset: usize) {
        self.tab_row_stack.push(TabRowFrame {
            start_line_index: self.line_index,
            start_byte_offset,
            breaks_start_idx: self.column_breaks.len(),
            mode,
        });
    }

    fn end_row(&mut self, output: &str, path: RenderPath) -> Result<(), SigilStitchError> {
        let Some(frame) = self.tab_row_stack.pop() else {
            return Err(RenderError::UnmatchedLayoutEnd { path }.into());
        };
        if self.line_index > frame.start_line_index {
            let row_depth = self.tab_row_stack.len() + 1;
            let first_line_end = frame
                .start_byte_offset
                .saturating_add(output[frame.start_byte_offset..].find('\n').unwrap_or(0));

            let mut write = frame.breaks_start_idx;
            for read in frame.breaks_start_idx..self.column_breaks.len() {
                let entry = self.column_breaks[read];
                let drop_entry = match frame.mode {
                    TabRowMode::FlushAfterMultiline => {
                        entry.row_depth == row_depth && entry.line_index > frame.start_line_index
                    }
                    TabRowMode::SingleLineOnly => entry.row_depth == row_depth,
                };
                if !drop_entry {
                    self.column_breaks[write] = entry;
                    write += 1;
                }
            }
            self.column_breaks.truncate(write);

            if frame.mode == TabRowMode::SingleLineOnly {
                self.column_flushes
                    .push(ColumnFlushEdge::BeforeLine(frame.start_byte_offset));
            }
            self.column_flushes
                .push(ColumnFlushEdge::AfterLine(first_line_end));
            // When a multiline row ends immediately after `\n`, isolate it from
            // the next line via `BeforeLine` without blocking the two following
            // lines from aligning with each other.
            if output.ends_with('\n') {
                self.column_flushes
                    .push(ColumnFlushEdge::BeforeLine(output.len()));
            } else {
                self.column_flushes
                    .push(ColumnFlushEdge::AfterLine(output.len()));
            }
        }
        Ok(())
    }

    fn has_unclosed_rows(&self) -> bool {
        !self.tab_row_stack.is_empty()
    }

    fn checkpoint(&self) -> TabularCheckpoint {
        TabularCheckpoint {
            line_index: self.line_index,
            breaks_len: self.column_breaks.len(),
            flushes_len: self.column_flushes.len(),
            rows_len: self.tab_row_stack.len(),
        }
    }

    fn rollback(&mut self, checkpoint: TabularCheckpoint) {
        self.line_index = checkpoint.line_index;
        self.column_breaks.truncate(checkpoint.breaks_len);
        self.column_flushes.truncate(checkpoint.flushes_len);
        self.tab_row_stack.truncate(checkpoint.rows_len);
    }

    fn align(
        self,
        output: String,
        indent_unit: &str,
        path: RenderPath,
    ) -> Result<String, SigilStitchError> {
        if self.column_breaks.is_empty() {
            return Ok(output);
        }

        #[derive(Clone, Copy)]
        struct LineBreak {
            rel: usize,
            optional_spacer: bool,
        }

        struct LineSpan {
            start: usize,
            content_end: usize,
            end: usize,
            indent_level: usize,
            indent_bytes: usize,
            breaks: Vec<LineBreak>,
            flush_before: bool,
            flush_after: bool,
        }

        let mut lines = Vec::new();
        let mut cursor = 0usize;
        for chunk in output.split_inclusive('\n') {
            let start = cursor;
            let end = cursor + chunk.len();
            let content_end = if chunk.ends_with('\n') { end - 1 } else { end };
            lines.push(LineSpan {
                start,
                content_end,
                end,
                indent_level: 0,
                indent_bytes: 0,
                breaks: Vec::new(),
                flush_before: false,
                flush_after: false,
            });
            cursor = end;
        }
        if lines.is_empty() {
            return Ok(output);
        }

        fn find_line(lines: &[LineSpan], byte_offset: usize) -> Option<usize> {
            let idx = lines.partition_point(|line| line.start <= byte_offset);
            idx.checked_sub(1)
        }

        for entry in &self.column_breaks {
            let Some(line_idx) = find_line(&lines, entry.byte_offset) else {
                continue;
            };
            let line = &mut lines[line_idx];
            let valid_offset = if entry.optional_spacer {
                entry.byte_offset >= line.start && entry.byte_offset <= line.content_end
            } else {
                entry.byte_offset >= line.start
                    && entry.byte_offset < line.content_end
                    && output.as_bytes()[entry.byte_offset] == b' '
            };
            if valid_offset {
                let rel = entry.byte_offset - line.start;
                let min_rel = line
                    .breaks
                    .last()
                    .map_or(0, |prev| prev.rel + usize::from(!prev.optional_spacer));
                if rel >= min_rel {
                    line.breaks.push(LineBreak {
                        rel,
                        optional_spacer: entry.optional_spacer,
                    });
                }
            }
        }

        for line in &mut lines {
            let prefix_end = line
                .breaks
                .first()
                .map_or(line.content_end, |first| line.start + first.rel);
            let indent_level = leading_indent_level(&output[line.start..prefix_end], indent_unit);
            line.indent_level = indent_level;
            line.indent_bytes = indent_level * indent_unit.len();
        }

        for &flush in &self.column_flushes {
            match flush {
                ColumnFlushEdge::BeforeLine(offset) => {
                    if offset < output.len()
                        && let Some(line_idx) = find_line(&lines, offset)
                    {
                        lines[line_idx].flush_before = true;
                    }
                }
                ColumnFlushEdge::AfterLine(offset) => {
                    if offset == output.len() {
                        if !output.ends_with('\n')
                            && let Some(last) = lines.last_mut()
                        {
                            last.flush_after = true;
                        }
                    } else if let Some(line_idx) = find_line(&lines, offset) {
                        lines[line_idx].flush_after = true;
                    }
                }
            }
        }

        let mut extra_spaces: Vec<Vec<usize>> = lines
            .iter()
            .map(|line| vec![0usize; line.breaks.len()])
            .collect();
        let mut total_extra: usize = 0;

        let mut run_start = 0usize;
        while run_start < lines.len() {
            if lines[run_start].breaks.is_empty() {
                run_start += 1;
                continue;
            }
            let indent_level = lines[run_start].indent_level;
            let mut run_end = run_start + 1;
            while run_end < lines.len() {
                if lines[run_end - 1].flush_after
                    || lines[run_end].flush_before
                    || lines[run_end].breaks.is_empty()
                    || lines[run_end].indent_level != indent_level
                {
                    break;
                }
                run_end += 1;
            }

            if run_end - run_start >= 2 {
                let max_cols = lines[run_start..run_end]
                    .iter()
                    .map(|line| line.breaks.len())
                    .max()
                    .unwrap_or(0);

                for col in 0..max_cols {
                    let mut sub_start = run_start;
                    while sub_start < run_end {
                        if lines[sub_start].breaks.len() <= col {
                            sub_start += 1;
                            continue;
                        }
                        let mut sub_end = sub_start + 1;
                        while sub_end < run_end && lines[sub_end].breaks.len() > col {
                            sub_end += 1;
                        }

                        if sub_end - sub_start >= 2 {
                            let mut max_chars = 0usize;
                            let mut any_non_optional = false;
                            let mut widths = Vec::with_capacity(sub_end - sub_start);
                            for line in &lines[sub_start..sub_end] {
                                let content = &output[line.start..line.content_end];
                                let cell_start = if col == 0 {
                                    line.indent_bytes
                                } else {
                                    let prev = line.breaks[col - 1];
                                    prev.rel + usize::from(!prev.optional_spacer)
                                };
                                let brk = line.breaks[col];
                                any_non_optional |= !brk.optional_spacer;
                                let cell_end = brk.rel;
                                let cell_chars = if cell_start <= cell_end {
                                    content[cell_start..cell_end].chars().count()
                                } else {
                                    0
                                };
                                max_chars = max_chars.max(cell_chars);
                                widths.push(cell_chars);
                            }
                            let subrun_active = max_chars > 0 || any_non_optional;
                            for (offset, cell_chars) in widths.into_iter().enumerate() {
                                let brk = lines[sub_start + offset].breaks[col];
                                let pad = if brk.optional_spacer {
                                    if subrun_active {
                                        (max_chars - cell_chars).checked_add(1).ok_or(
                                            RenderError::OutputCapacityOverflow {
                                                path,
                                                kind: RenderCapacityOverflow::OutputBuffer,
                                            },
                                        )?
                                    } else {
                                        0
                                    }
                                } else {
                                    max_chars - cell_chars
                                };
                                extra_spaces[sub_start + offset][col] = pad;
                                total_extra = total_extra.checked_add(pad).ok_or(
                                    RenderError::OutputCapacityOverflow {
                                        path,
                                        kind: RenderCapacityOverflow::OutputBuffer,
                                    },
                                )?;
                            }
                        }

                        sub_start = sub_end;
                    }
                }
            }

            run_start = run_end;
        }

        if total_extra == 0 {
            return Ok(output);
        }

        let final_len =
            output
                .len()
                .checked_add(total_extra)
                .ok_or(RenderError::OutputCapacityOverflow {
                    path,
                    kind: RenderCapacityOverflow::OutputBuffer,
                })?;
        let mut aligned = String::new();
        aligned
            .try_reserve(final_len)
            .map_err(|_| RenderError::OutputCapacityOverflow {
                path,
                kind: RenderCapacityOverflow::OutputBuffer,
            })?;

        for (line_idx, line) in lines.iter().enumerate() {
            let pads = &extra_spaces[line_idx];
            if pads.iter().all(|&pad| pad == 0) {
                aligned.push_str(&output[line.start..line.end]);
                continue;
            }
            let mut pos = line.start;
            for (&brk, &pad) in line.breaks.iter().zip(pads.iter()) {
                let abs_break = line.start + brk.rel;
                if brk.optional_spacer {
                    aligned.push_str(&output[pos..abs_break]);
                    for _ in 0..pad {
                        aligned.push(' ');
                    }
                    pos = abs_break;
                } else {
                    aligned.push_str(&output[pos..=abs_break]);
                    for _ in 0..pad {
                        aligned.push(' ');
                    }
                    pos = abs_break + 1;
                }
            }
            aligned.push_str(&output[pos..line.end]);
        }

        Ok(aligned)
    }
}

fn leading_indent_level(line: &str, indent_unit: &str) -> usize {
    if indent_unit.is_empty() {
        return 0;
    }
    let mut rest = line;
    let mut count = 0usize;
    while let Some(next) = rest.strip_prefix(indent_unit) {
        count += 1;
        rest = next;
    }
    count
}
