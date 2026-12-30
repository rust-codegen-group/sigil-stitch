mod direct;
mod layout;
#[cfg(test)]
mod tests;

use crate::code_block::CodeBlock;
use crate::code_node::{
    CodeNode, CoupledEdgeShape, GroupBinding, GroupEdgeMode, LayoutBlock, LayoutGroupMode,
    LayoutRecipe, SuffixBreakPolicy, SuffixWidthMode, TrailingCommaPolicy,
};
use crate::error::{RenderError, RenderPath, SigilStitchError};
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
                        adapter.begin_line_suffix(width_mode, recipe.break_policy)?;
                        self.walk_nodes(layout.nodes(), adapter)?;
                        adapter.end_line_suffix()?;
                    }
                    LayoutRecipe::LineSuffixBoundary => {
                        adapter.line_suffix_boundary()?;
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
                        if group.group_binding == GroupBinding::CascadeBreakToTail
                            && LayoutBlock::is_plain_cascade_container(group) =>
                    {
                        match layout.nodes() {
                            [
                                first @ CodeNode::Layout(_),
                                second @ CodeNode::Layout(_),
                                rest @ ..,
                            ] => {
                                let source_start = adapter.begin_cascade_source();
                                self.walk_nodes(std::slice::from_ref(first), adapter)?;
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
    fn arm_cascade_for_next_group(&mut self, source_start: usize) -> Option<usize>;
    fn restore_cascade(&mut self, saved: Option<usize>);
    fn begin_line_suffix(
        &mut self,
        width_mode: ResolvedSuffixWidth,
        break_policy: SuffixBreakPolicy,
    ) -> Result<(), SigilStitchError>;
    fn end_line_suffix(&mut self) -> Result<(), SigilStitchError>;
    fn line_suffix_boundary(&mut self) -> Result<(), SigilStitchError>;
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
        | LayoutRecipe::LineSuffixBoundary => true,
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
