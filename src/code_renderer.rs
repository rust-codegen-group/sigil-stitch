mod direct;
mod pretty;
#[cfg(test)]
mod tests;

use crate::code_block::CodeBlock;
use crate::code_node::{BlockIntent, CodeNode, LayoutBlock, LayoutEdge, TrailingCommaPolicy};
use crate::error::{RenderError, RenderPath, SigilStitchError};
use crate::import::ImportGroup;
use crate::lang::{CommentLayout, RendererLang};
use crate::source_preparation::SourcePreparer;
use crate::type_name::TypeName;
use crate::type_name_lowering::DiagnosticPath;
use direct::DirectAdapter;
use pretty::PrettyAdapter;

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
        let nodes = &block.nodes;
        let indent_unit = self.lang.indent_unit();
        if requires_pretty_adapter(nodes) {
            let mut adapter = PrettyAdapter::new(indent_unit, self.width);
            adapter.begin_group(LayoutGroup::IndependentBreaks)?;
            self.walk_nodes(nodes, None, &mut adapter)?;
            adapter.end_group()?;
            adapter.finish()
        } else {
            let mut adapter = DirectAdapter::new(indent_unit, self.width);
            adapter.begin_group(LayoutGroup::IndependentBreaks)?;
            self.walk_nodes(nodes, None, &mut adapter)?;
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

    #[expect(deprecated, reason = "legacy block node compatibility bridge")]
    fn walk_nodes<A: RenderAdapter>(
        &self,
        nodes: &[CodeNode],
        layout: Option<&LayoutBlock>,
        adapter: &mut A,
    ) -> Result<(), SigilStitchError> {
        for (index, node) in nodes.iter().enumerate() {
            match node {
                CodeNode::Literal(text) => adapter.structured_text(text)?,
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
                CodeNode::InlineLiteral(text) => adapter.structured_text(text)?,
                CodeNode::Nested(block) => {
                    adapter.begin_group(LayoutGroup::IndependentBreaks)?;
                    self.walk_nodes(&block.nodes, None, adapter)?;
                    adapter.end_group()?;
                }
                CodeNode::Layout(layout) => {
                    adapter.begin_layout(layout)?;
                    self.walk_nodes(layout.nodes(), Some(layout), adapter)?;
                    adapter.end_layout(layout)?;
                }
                CodeNode::Comment(text) => {
                    let rendered = Self::resolve_comment(self.lang, text);
                    adapter.comment_text(&rendered, self.lang.comment_layout(text))?;
                }
                CodeNode::Attribute(text) => {
                    adapter.structured_text(&self.lang.render_attribute(text))?;
                }
                CodeNode::SoftBreak => match layout.and_then(|layout| layout.edge_at(index)) {
                    Some(edge) => adapter.layout_edge(edge)?,
                    None => adapter.soft_break()?,
                },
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
                CodeNode::BlockOpen(condition) => {
                    let open = self
                        .lang
                        .render_block_open(BlockIntent::Generic, condition)?;
                    if !open.is_empty() {
                        adapter.structured_text(open)?;
                    }
                }
                CodeNode::BlockClose(condition) => {
                    let close = self
                        .lang
                        .render_block_close(BlockIntent::Generic, condition)?;
                    if !close.is_empty() {
                        adapter.structured_text(close)?;
                    }
                }
                CodeNode::BranchClose(condition) => {
                    let transition = self
                        .lang
                        .render_branch_transition(BlockIntent::Generic, condition)?;
                    if !transition.is_empty() {
                        adapter.structured_text(&transition)?;
                    }
                }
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
                    self.walk_nodes(children, None, adapter)?;
                    adapter.end_group()?;
                }
            }
        }
        Ok(())
    }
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
    fn layout_edge(&mut self, _edge: LayoutEdge) -> Result<(), SigilStitchError> {
        Ok(())
    }
    fn begin_layout(&mut self, layout: &LayoutBlock) -> Result<(), SigilStitchError>;
    fn end_layout(&mut self, layout: &LayoutBlock) -> Result<(), SigilStitchError>;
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

fn requires_pretty_adapter(nodes: &[CodeNode]) -> bool {
    nodes.iter().any(|node| match node {
        CodeNode::SoftBreak => true,
        CodeNode::Nested(block) => requires_pretty_adapter(&block.nodes),
        CodeNode::Layout(layout) => layout_requires_pretty_adapter(layout),
        CodeNode::Sequence(children) => requires_pretty_adapter(children),
        _ => false,
    })
}

fn layout_requires_pretty_adapter(layout: &LayoutBlock) -> bool {
    layout.force_break()
        || layout.prefers_inner_breaks()
        || layout.trailing_comma() != TrailingCommaPolicy::Never
        || layout.flat_prefix() != layout.broken_prefix()
        || layout.flat_suffix() != layout.broken_suffix()
        || requires_pretty_adapter(layout.nodes())
}
