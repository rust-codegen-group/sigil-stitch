use std::rc::Rc;

use ::pretty::{BoxDoc, Doc};

use super::{LayoutGroup, RenderAdapter};
use crate::code_node::{
    LayoutBlock, LayoutBreakMode, LayoutEdge, LayoutGroupMode, TrailingCommaPolicy,
};
use crate::error::SigilStitchError;
use crate::lang::CommentLayout;

struct DocumentGroup {
    doc: BoxDoc<'static, ()>,
    layout: LayoutGroup,
    break_mode: LayoutBreakMode,
    is_layout: bool,
    conditional_indent: usize,
    force_break: bool,
    saw_content: bool,
    saw_hard_break: bool,
    starts_with_newline: bool,
    preferred: Option<PreferredEdges>,
}

#[derive(Default)]
struct PreferredEdges {
    leading_indent: Option<usize>,
    open: Option<(BoxDoc<'static, ()>, usize)>,
    close: Option<BoxDoc<'static, ()>>,
}

struct PendingBreak {
    depth: usize,
    layout: LayoutGroup,
    mode: LayoutBreakMode,
    force_break: bool,
    line_start_indent: Option<usize>,
}

pub(super) struct PrettyAdapter {
    indent_unit: Rc<str>,
    width: usize,
    docs: Vec<DocumentGroup>,
    indent_depth: usize,
    at_line_start: bool,
    pending_soft_break: Option<PendingBreak>,
}

impl PrettyAdapter {
    pub(super) fn new(indent_unit: &str, width: usize) -> Self {
        Self {
            indent_unit: Rc::from(indent_unit),
            width,
            docs: vec![DocumentGroup {
                doc: BoxDoc::nil(),
                layout: LayoutGroup::IndependentBreaks,
                break_mode: LayoutBreakMode::Space,
                is_layout: false,
                conditional_indent: 0,
                force_break: false,
                saw_content: false,
                saw_hard_break: false,
                starts_with_newline: false,
                preferred: None,
            }],
            indent_depth: 0,
            at_line_start: true,
            pending_soft_break: None,
        }
    }

    fn append_doc(&mut self, doc: BoxDoc<'static, ()>) -> Result<(), SigilStitchError> {
        let current = self
            .docs
            .last_mut()
            .ok_or_else(|| SigilStitchError::Render {
                context: "CodeRenderer pretty groups".to_string(),
                message: "missing document group".to_string(),
            })?;
        current.doc = std::mem::replace(&mut current.doc, BoxDoc::nil()).append(doc);
        Ok(())
    }

    fn flush_soft_break(&mut self, indent_if_broken: bool) -> Result<(), SigilStitchError> {
        self.flush_soft_break_with(indent_if_broken, indent_if_broken)
    }

    fn flush_soft_break_with(
        &mut self,
        indent_if_broken: bool,
        indent_if_flat: bool,
    ) -> Result<(), SigilStitchError> {
        let Some(pending) = self.pending_soft_break.take() else {
            return Ok(());
        };
        let broken = self.line_break(
            indent_if_broken.then_some(pending.depth),
            self.in_preferred_scope(),
        );
        let flat = match pending.mode {
            LayoutBreakMode::Space => BoxDoc::space(),
            LayoutBreakMode::Empty => BoxDoc::nil(),
        };
        let flat = match (indent_if_flat, pending.line_start_indent) {
            (true, Some(indent)) => self.indentation(indent).append(flat),
            _ => flat,
        };
        let soft_break = if pending.force_break {
            self.propagate_group_flags(false, true, true);
            broken
        } else {
            broken.flat_alt(flat)
        };
        match pending.layout {
            LayoutGroup::IndependentBreaks => self.append_doc(soft_break.group()),
            LayoutGroup::ConsistentBreaks => self.append_doc(soft_break),
        }
    }

    fn in_preferred_scope(&self) -> bool {
        self.docs.iter().any(|group| group.preferred.is_some())
    }

    fn line_break(&self, depth: Option<usize>, projected: bool) -> BoxDoc<'static, ()> {
        if projected {
            let unit = Rc::clone(&self.indent_unit);
            BoxDoc::nesting(move |extra| {
                // The nesting parameter carries the number of active alternative
                // scopes, not a column count. A hardline otherwise borrows the
                // *next* command's nesting as space padding. Keep its next
                // command inside the reset, even when the line has no indent.
                let indent = match depth {
                    Some(depth) if !unit.is_empty() => BoxDoc::text(unit.repeat(depth + extra)),
                    _ => BoxDoc::new(Doc::BorrowedText("")),
                };
                BoxDoc::new(Doc::Append(BoxDoc::hardline(), indent)).nest(-(extra as isize))
            })
        } else {
            let line = BoxDoc::hardline();
            match depth {
                Some(depth) => line.append(BoxDoc::text(self.indent_unit.repeat(depth))),
                None => line,
            }
        }
    }

    fn indentation(&self, depth: usize) -> BoxDoc<'static, ()> {
        if self.in_preferred_scope() {
            let unit = Rc::clone(&self.indent_unit);
            BoxDoc::nesting(move |extra| BoxDoc::text(unit.repeat(depth + extra)))
        } else {
            BoxDoc::text(self.indent_unit.repeat(depth))
        }
    }

    fn continuation_depth(&self) -> Result<usize, SigilStitchError> {
        self.docs
            .iter()
            .filter(|group| group.preferred.is_none())
            .try_fold(self.indent_depth, |depth, group| {
                depth.checked_add(group.conditional_indent)
            })
            .ok_or_else(|| SigilStitchError::Render {
                context: "CodeRenderer pretty indentation".to_string(),
                message: "indent depth overflow".to_string(),
            })
    }

    fn queue_break(&mut self, mode: Option<LayoutBreakMode>) -> Result<(), SigilStitchError> {
        let was_at_line_start = self.at_line_start
            || self
                .pending_soft_break
                .as_ref()
                .is_some_and(|pending| pending.line_start_indent.is_some());
        self.flush_soft_break(false)?;
        let group = self.docs.last().ok_or_else(|| SigilStitchError::Render {
            context: "CodeRenderer pretty groups".to_string(),
            message: "missing document group".to_string(),
        })?;
        let mode = mode.unwrap_or(group.break_mode);
        let line_start_indent =
            (was_at_line_start && mode == LayoutBreakMode::Empty).then_some(self.indent_depth);
        self.pending_soft_break = Some(PendingBreak {
            depth: self.continuation_depth()?,
            layout: group.layout,
            mode,
            force_break: group.force_break,
            line_start_indent,
        });
        self.at_line_start = false;
        Ok(())
    }

    fn capture_preferred_edge(&mut self, edge: LayoutEdge) -> Result<(), SigilStitchError> {
        self.flush_soft_break(false)?;
        let (group, parents) = self
            .docs
            .split_last()
            .ok_or_else(|| SigilStitchError::Render {
                context: "CodeRenderer pretty groups".to_string(),
                message: "missing document group".to_string(),
            })?;
        let scopes = group.conditional_indent;
        let projected = parents.iter().any(|group| group.preferred.is_some());
        let depth = self
            .continuation_depth()?
            .checked_add(scopes)
            .ok_or_else(|| SigilStitchError::Render {
                context: "CodeRenderer pretty indentation".to_string(),
                message: "indent depth overflow".to_string(),
            })?;
        let doc = self.line_break(Some(depth), projected);
        let edges = self
            .docs
            .last_mut()
            .and_then(|group| group.preferred.as_mut())
            .ok_or_else(|| SigilStitchError::Render {
                context: "CodeRenderer pretty groups".to_string(),
                message: "missing preferred layout edges".to_string(),
            })?;
        match edge {
            LayoutEdge::Open => edges.open = Some((doc, scopes)),
            LayoutEdge::Close => edges.close = Some(doc),
        }
        Ok(())
    }

    fn structured_doc(&self, text: &str, depth: usize, projected: bool) -> BoxDoc<'static, ()> {
        if !text.contains('\n') {
            return BoxDoc::text(text.to_owned());
        }
        let mut doc = BoxDoc::nil();
        for (index, line) in text.split('\n').enumerate() {
            if index > 0 {
                doc = doc.append(self.line_break((!line.is_empty()).then_some(depth), projected));
            }
            if !line.is_empty() {
                doc = doc.append(BoxDoc::text(line.to_owned()));
            }
        }
        doc
    }

    fn propagate_group_flags(
        &mut self,
        saw_content: bool,
        saw_hard_break: bool,
        starts_with_newline: bool,
    ) {
        if let Some(group) = self.docs.last_mut() {
            if !group.saw_content && !group.saw_hard_break && starts_with_newline {
                group.starts_with_newline = true;
            }
            group.saw_content |= saw_content;
            group.saw_hard_break |= saw_hard_break;
        }
    }

    fn branch_delimiter_doc(
        &self,
        text: &str,
        leading_indent: Option<usize>,
        trailing_indent: Option<usize>,
        depth: usize,
        projected: bool,
    ) -> BoxDoc<'static, ()> {
        let mut doc = if text.is_empty() {
            BoxDoc::nil()
        } else {
            let structured = self.structured_doc(text, depth, projected);
            match leading_indent {
                Some(indent) if !text.starts_with('\n') => {
                    self.indentation(indent).append(structured)
                }
                _ => structured,
            }
        };
        if let Some(indent) = trailing_indent {
            doc = doc.append(self.indentation(indent));
        }
        doc
    }

    fn append_preferred_layout(
        &mut self,
        layout: &LayoutBlock,
        group: DocumentGroup,
        edges: PreferredEdges,
    ) -> Result<(), SigilStitchError> {
        let (Some((open, scopes)), Some(close)) = (edges.open, edges.close) else {
            return Err(SigilStitchError::Render {
                context: "CodeRenderer pretty groups".to_string(),
                message: "incomplete preferred layout edges".to_string(),
            });
        };
        let depth = self.indent_depth;
        let broken_depth = self.continuation_depth()?;
        let projected = self.in_preferred_scope();
        let flat_prefix_text = layout.flat_prefix();
        let flat_suffix_text = layout.flat_suffix();
        let broken_prefix_text = layout.broken_prefix();
        let broken_suffix_text = layout.broken_suffix();
        let body = group.doc;

        let wrapped_prefix = self.branch_delimiter_doc(
            broken_prefix_text,
            edges.leading_indent,
            None,
            broken_depth,
            projected,
        );
        let open = if group.starts_with_newline {
            self.line_break(None, projected)
        } else {
            open
        };
        let mut wrapped = wrapped_prefix
            .append(open)
            .append(body.clone().nest(scopes as isize));
        if layout.trailing_comma() != TrailingCommaPolicy::Never {
            if self.at_line_start {
                let comma_depth =
                    broken_depth
                        .checked_add(scopes)
                        .ok_or_else(|| SigilStitchError::Render {
                            context: "CodeRenderer pretty indentation".to_string(),
                            message: "indent depth overflow".to_string(),
                        })?;
                wrapped = wrapped.append(self.indentation(comma_depth));
            }
            wrapped = wrapped.append(BoxDoc::text(","));
        }
        let wrapped = wrapped.append(close).append(self.structured_doc(
            broken_suffix_text,
            broken_depth,
            projected,
        ));

        let flat_has_content =
            group.saw_content || !flat_prefix_text.is_empty() || !flat_suffix_text.is_empty();
        let flat_at_line_start = self.at_line_start
            || (!group.saw_content && !group.saw_hard_break && flat_prefix_text.ends_with('\n'));
        let doc = if layout.force_break() {
            wrapped
        } else {
            let flat_leading = edges.leading_indent.filter(|_| {
                !flat_prefix_text.is_empty()
                    || (!group.starts_with_newline
                        && (group.saw_content
                            || (!flat_suffix_text.is_empty()
                                && !flat_suffix_text.starts_with('\n'))))
            });
            let flat_prefix = if flat_prefix_text.is_empty() {
                match flat_leading {
                    Some(indent) => self.indentation(indent),
                    None => BoxDoc::nil(),
                }
            } else {
                let trailing_indent = (flat_prefix_text.ends_with('\n')
                    && group.saw_content
                    && !group.starts_with_newline)
                    .then_some(depth);
                self.branch_delimiter_doc(
                    flat_prefix_text,
                    flat_leading,
                    trailing_indent,
                    depth,
                    projected,
                )
            };
            let flat_suffix = self.branch_delimiter_doc(
                flat_suffix_text,
                flat_at_line_start.then_some(depth),
                None,
                depth,
                projected,
            );
            let preferred = flat_prefix.append(body).append(flat_suffix);
            preferred.union(wrapped)
        };
        if layout.force_break() {
            self.at_line_start = broken_suffix_text.ends_with('\n');
        } else if flat_suffix_text.is_empty() {
            self.at_line_start = flat_at_line_start
                || (!flat_has_content && !group.saw_hard_break && edges.leading_indent.is_some());
        } else {
            self.at_line_start =
                flat_suffix_text.ends_with('\n') && broken_suffix_text.ends_with('\n');
        }
        let starts_with_newline = if layout.force_break() {
            broken_prefix_text.starts_with('\n')
                || (broken_prefix_text.is_empty() && group.starts_with_newline)
        } else {
            flat_prefix_text.starts_with('\n')
                || (flat_prefix_text.is_empty() && group.starts_with_newline)
        };
        self.propagate_group_flags(
            flat_has_content || !broken_prefix_text.is_empty() || !broken_suffix_text.is_empty(),
            group.saw_hard_break || layout.force_break(),
            starts_with_newline,
        );
        self.append_doc(doc)
    }

    #[cfg(test)]
    pub(super) fn set_indent_depth_for_test(&mut self, depth: usize) {
        self.indent_depth = depth;
    }

    #[cfg(test)]
    pub(super) fn set_layout_indent_for_test(&mut self, depth: usize) {
        if let Some(group) = self.docs.last_mut() {
            group.conditional_indent = depth;
        }
    }

    pub(super) fn finish(mut self) -> Result<String, SigilStitchError> {
        self.flush_soft_break(false)?;
        if self.docs.len() != 1 {
            return Err(SigilStitchError::Render {
                context: "CodeRenderer pretty groups".to_string(),
                message: "unclosed document group".to_string(),
            });
        }
        let group = self.docs.pop().ok_or_else(|| SigilStitchError::Render {
            context: "CodeRenderer pretty groups".to_string(),
            message: "missing root document".to_string(),
        })?;
        let mut buf = Vec::new();
        group
            .doc
            .render(self.width, &mut buf)
            .map_err(|error| SigilStitchError::Render {
                context: "CodeRenderer pretty output".to_string(),
                message: error.to_string(),
            })?;
        String::from_utf8(buf).map_err(|error| SigilStitchError::Render {
            context: "CodeRenderer pretty output UTF-8".to_string(),
            message: error.to_string(),
        })
    }
}

impl RenderAdapter for PrettyAdapter {
    fn raw_text(&mut self, text: &str) -> Result<(), SigilStitchError> {
        debug_assert!(!text.contains('\n'));
        if !text.is_empty() {
            self.flush_soft_break(true)?;
            self.append_doc(BoxDoc::text(text.to_string()))?;
            self.propagate_group_flags(true, false, false);
            self.at_line_start = false;
        }
        Ok(())
    }

    fn comment_text(&mut self, text: &str, layout: CommentLayout) -> Result<(), SigilStitchError> {
        if !matches!(layout, CommentLayout::WidthOpaque) {
            return self.structured_text(text);
        }
        for (index, line) in text.split('\n').enumerate() {
            if index > 0 {
                self.hard_break()?;
            }
            if !line.is_empty() {
                self.ensure_indent()?;
                // RenderLen must wrap a bare text node, including for Unicode.
                self.append_doc(BoxDoc::new(Doc::RenderLen(
                    0,
                    BoxDoc::new(Doc::OwnedText(line.into())),
                )))?;
                self.propagate_group_flags(true, false, false);
                self.at_line_start = false;
            }
        }
        Ok(())
    }

    fn ensure_indent(&mut self) -> Result<(), SigilStitchError> {
        self.flush_soft_break(true)?;
        if self.at_line_start {
            self.append_doc(self.indentation(self.indent_depth))?;
            self.at_line_start = false;
        }
        Ok(())
    }

    fn hard_break(&mut self) -> Result<(), SigilStitchError> {
        self.flush_soft_break(false)?;
        self.append_doc(self.line_break(None, self.in_preferred_scope()))?;
        self.propagate_group_flags(false, true, true);
        self.at_line_start = true;
        Ok(())
    }

    fn soft_break(&mut self) -> Result<(), SigilStitchError> {
        self.queue_break(None)
    }

    fn layout_edge(&mut self, edge: LayoutEdge) -> Result<(), SigilStitchError> {
        if self
            .docs
            .last()
            .is_some_and(|group| group.preferred.is_some())
        {
            self.capture_preferred_edge(edge)
        } else {
            self.queue_break(Some(LayoutBreakMode::Empty))
        }
    }

    fn indent(&mut self) -> Result<(), SigilStitchError> {
        if let Some(group) = self.docs.last_mut().filter(|group| group.is_layout) {
            group.conditional_indent =
                group.conditional_indent.checked_add(1).ok_or_else(|| {
                    SigilStitchError::Render {
                        context: "CodeRenderer pretty indentation".to_string(),
                        message: "indent depth overflow".to_string(),
                    }
                })?;
        } else {
            self.indent_depth =
                self.indent_depth
                    .checked_add(1)
                    .ok_or_else(|| SigilStitchError::Render {
                        context: "CodeRenderer pretty indentation".to_string(),
                        message: "indent depth overflow".to_string(),
                    })?;
        }
        Ok(())
    }

    fn dedent(&mut self) -> Result<(), SigilStitchError> {
        if let Some(group) = self.docs.last_mut().filter(|group| group.is_layout) {
            group.conditional_indent =
                group.conditional_indent.checked_sub(1).ok_or_else(|| {
                    SigilStitchError::Render {
                        context: "CodeRenderer pretty indentation".to_string(),
                        message: "dedent below zero".to_string(),
                    }
                })?;
        } else {
            self.indent_depth =
                self.indent_depth
                    .checked_sub(1)
                    .ok_or_else(|| SigilStitchError::Render {
                        context: "CodeRenderer pretty indentation".to_string(),
                        message: "dedent below zero".to_string(),
                    })?;
        }
        Ok(())
    }

    fn begin_group(&mut self, layout: LayoutGroup) -> Result<(), SigilStitchError> {
        self.flush_soft_break(true)?;
        self.docs.push(DocumentGroup {
            doc: BoxDoc::nil(),
            layout,
            break_mode: LayoutBreakMode::Space,
            is_layout: false,
            conditional_indent: 0,
            force_break: false,
            saw_content: false,
            saw_hard_break: false,
            starts_with_newline: false,
            preferred: None,
        });
        Ok(())
    }

    fn begin_layout(&mut self, layout: &LayoutBlock) -> Result<(), SigilStitchError> {
        self.flush_soft_break(true)?;
        let group_layout = match layout.group_mode() {
            LayoutGroupMode::Independent => LayoutGroup::IndependentBreaks,
            LayoutGroupMode::Consistent => LayoutGroup::ConsistentBreaks,
        };
        let force_break = layout.force_break();
        if layout.prefers_inner_breaks() {
            let leading_indent = self.at_line_start.then_some(self.indent_depth);
            if leading_indent.is_some() {
                self.at_line_start = false;
            }
            self.docs.push(DocumentGroup {
                doc: BoxDoc::nil(),
                layout: group_layout,
                break_mode: layout.break_mode(),
                is_layout: true,
                conditional_indent: 0,
                force_break,
                saw_content: false,
                saw_hard_break: false,
                starts_with_newline: false,
                preferred: Some(PreferredEdges {
                    leading_indent,
                    open: None,
                    close: None,
                }),
            });
            return Ok(());
        }

        let flat_prefix = layout.flat_prefix();
        let broken_prefix = layout.broken_prefix();
        let leading_indent = self.at_line_start.then_some(self.indent_depth);
        let depth = self.indent_depth;
        let projected = self.in_preferred_scope();
        let flat_body_leading = leading_content(
            layout.nodes(),
            false,
            layout.group_mode(),
            layout.break_mode(),
        );
        let broken_body_leading = leading_content(
            layout.nodes(),
            true,
            layout.group_mode(),
            layout.break_mode(),
        );
        let flat_has_inline_start = match flat_body_leading {
            LeadingContent::Inline => true,
            LeadingContent::Newline => false,
            LeadingContent::Empty => {
                !layout.flat_suffix().is_empty() && !layout.flat_suffix().starts_with('\n')
            }
        };
        let broken_has_inline_start = match broken_body_leading {
            LeadingContent::Inline => true,
            LeadingContent::Newline => false,
            LeadingContent::Empty => {
                layout.trailing_comma() != TrailingCommaPolicy::Never
                    || (!layout.broken_suffix().is_empty()
                        && !layout.broken_suffix().starts_with('\n'))
            }
        };

        self.docs.push(DocumentGroup {
            doc: BoxDoc::nil(),
            layout: group_layout,
            break_mode: layout.break_mode(),
            is_layout: true,
            conditional_indent: 0,
            force_break,
            saw_content: false,
            saw_hard_break: false,
            starts_with_newline: false,
            preferred: None,
        });

        let has_prefix = if force_break {
            !broken_prefix.is_empty()
        } else {
            !flat_prefix.is_empty() || !broken_prefix.is_empty()
        };
        if has_prefix {
            let doc = if force_break {
                self.branch_delimiter_doc(broken_prefix, leading_indent, None, depth, projected)
            } else {
                let broken_trailing = (broken_prefix.ends_with('\n')
                    && !flat_prefix.ends_with('\n')
                    && broken_has_inline_start)
                    .then_some(depth);
                let broken_doc = if broken_prefix.is_empty() && broken_has_inline_start {
                    match leading_indent {
                        Some(indent) => self.indentation(indent),
                        None => BoxDoc::nil(),
                    }
                } else {
                    self.branch_delimiter_doc(
                        broken_prefix,
                        leading_indent,
                        broken_trailing,
                        depth,
                        projected,
                    )
                };
                let flat_doc = if flat_prefix.is_empty() && flat_has_inline_start {
                    match leading_indent {
                        Some(indent) => self.indentation(indent),
                        None => BoxDoc::nil(),
                    }
                } else {
                    self.branch_delimiter_doc(flat_prefix, leading_indent, None, depth, projected)
                };
                broken_doc.flat_alt(flat_doc)
            };
            self.append_doc(doc)?;
            if force_break {
                self.at_line_start = broken_prefix.ends_with('\n');
                self.propagate_group_flags(
                    true,
                    broken_prefix.contains('\n'),
                    broken_prefix.starts_with('\n'),
                );
            } else {
                let flat_emitted =
                    !flat_prefix.is_empty() || (leading_indent.is_some() && flat_has_inline_start);
                self.at_line_start = if !flat_emitted {
                    leading_indent.is_some()
                } else {
                    flat_prefix.ends_with('\n') && broken_prefix.ends_with('\n')
                };
                self.propagate_group_flags(
                    !flat_prefix.is_empty(),
                    flat_prefix.contains('\n') && broken_prefix.contains('\n'),
                    flat_prefix.starts_with('\n') && broken_prefix.starts_with('\n'),
                );
            }
        }
        Ok(())
    }

    fn end_layout(&mut self, layout: &LayoutBlock) -> Result<(), SigilStitchError> {
        if self.docs.len() <= 1 || !self.docs.last().is_some_and(|group| group.is_layout) {
            return Err(SigilStitchError::Render {
                context: "CodeRenderer pretty groups".to_string(),
                message: "layout end without layout begin".to_string(),
            });
        }
        if self
            .docs
            .last()
            .is_some_and(|group| group.conditional_indent != 0)
        {
            return Err(SigilStitchError::Render {
                context: "CodeRenderer pretty indentation".to_string(),
                message: "unbalanced layout indentation scope".to_string(),
            });
        }
        let force_break = layout.force_break();
        let flat_suffix = layout.flat_suffix();
        let broken_suffix = layout.broken_suffix();
        let depth = self.indent_depth;
        let projected = self.in_preferred_scope();

        if !layout.prefers_inner_breaks() {
            let has_pending_break = self.pending_soft_break.is_some();
            if has_pending_break {
                match layout.trailing_comma() {
                    TrailingCommaPolicy::Never => {}
                    TrailingCommaPolicy::IfBroken if !force_break => {
                        self.append_doc(BoxDoc::text(",").flat_alt(BoxDoc::nil()))?;
                    }
                    TrailingCommaPolicy::IfBroken | TrailingCommaPolicy::Always => {
                        self.append_doc(BoxDoc::text(","))?;
                    }
                }
                let indent_if_broken = !broken_suffix.starts_with('\n');
                let indent_if_flat = !flat_suffix.is_empty() && !flat_suffix.starts_with('\n');
                self.flush_soft_break_with(indent_if_broken, indent_if_flat)?;
                let has_suffix = if force_break {
                    !broken_suffix.is_empty()
                } else {
                    !flat_suffix.is_empty() || !broken_suffix.is_empty()
                };
                if has_suffix {
                    let broken_doc =
                        self.branch_delimiter_doc(broken_suffix, None, None, depth, projected);
                    let doc = if force_break {
                        broken_doc
                    } else {
                        let flat_doc =
                            self.branch_delimiter_doc(flat_suffix, None, None, depth, projected);
                        broken_doc.flat_alt(flat_doc)
                    };
                    self.append_doc(doc)?;
                    self.at_line_start = if force_break {
                        broken_suffix.ends_with('\n')
                    } else {
                        flat_suffix.ends_with('\n') && broken_suffix.ends_with('\n')
                    };
                    let saw_hard_break = if force_break {
                        broken_suffix.contains('\n')
                    } else {
                        flat_suffix.contains('\n') && broken_suffix.contains('\n')
                    };
                    let starts_with_nl = if force_break {
                        broken_suffix.starts_with('\n')
                    } else {
                        flat_suffix.starts_with('\n') && broken_suffix.starts_with('\n')
                    };
                    self.propagate_group_flags(
                        force_break || !flat_suffix.is_empty(),
                        saw_hard_break,
                        starts_with_nl,
                    );
                }
            } else {
                let broken_has_comma = layout.trailing_comma() != TrailingCommaPolicy::Never;
                let has_broken_tail = broken_has_comma || !broken_suffix.is_empty();
                let has_flat_tail = !force_break && !flat_suffix.is_empty();
                if has_broken_tail || has_flat_tail {
                    let leading_indent = self.at_line_start.then_some(depth);
                    let broken_tail_text;
                    let broken_text = if broken_has_comma {
                        broken_tail_text = format!(",{broken_suffix}");
                        broken_tail_text.as_str()
                    } else {
                        broken_suffix
                    };
                    let broken_doc = self.branch_delimiter_doc(
                        broken_text,
                        leading_indent,
                        None,
                        depth,
                        projected,
                    );
                    let doc = if force_break {
                        broken_doc
                    } else {
                        let flat_doc = self.branch_delimiter_doc(
                            flat_suffix,
                            leading_indent,
                            None,
                            depth,
                            projected,
                        );
                        broken_doc.flat_alt(flat_doc)
                    };
                    self.append_doc(doc)?;
                    let definitely_broken =
                        force_break || self.docs.last().is_some_and(|group| group.saw_hard_break);
                    if definitely_broken {
                        self.at_line_start = broken_text.ends_with('\n');
                    } else if flat_suffix.is_empty() {
                        self.at_line_start = leading_indent.is_some();
                    } else {
                        self.at_line_start =
                            flat_suffix.ends_with('\n') && broken_text.ends_with('\n');
                    }
                    let saw_hard_break = if force_break {
                        broken_text.contains('\n')
                    } else {
                        flat_suffix.contains('\n') && broken_text.contains('\n')
                    };
                    let starts_with_nl = if force_break {
                        broken_text.starts_with('\n')
                    } else {
                        flat_suffix.starts_with('\n') && broken_text.starts_with('\n')
                    };
                    self.propagate_group_flags(
                        has_flat_tail || definitely_broken,
                        saw_hard_break,
                        starts_with_nl,
                    );
                }
            }
        } else {
            self.flush_soft_break(true)?;
        }

        let mut group = self.docs.pop().ok_or_else(|| SigilStitchError::Render {
            context: "CodeRenderer pretty groups".to_string(),
            message: "missing completed layout group".to_string(),
        })?;
        if let Some(edges) = group.preferred.take() {
            return self.append_preferred_layout(layout, group, edges);
        }
        self.propagate_group_flags(
            group.saw_content,
            group.saw_hard_break,
            group.starts_with_newline,
        );
        let doc = if force_break {
            group.doc
        } else {
            group.doc.group()
        };
        self.append_doc(doc)
    }

    fn end_group(&mut self) -> Result<(), SigilStitchError> {
        if self.docs.len() <= 1 || self.docs.last().is_some_and(|group| group.is_layout) {
            return Err(SigilStitchError::Render {
                context: "CodeRenderer pretty groups".to_string(),
                message: "group end without group begin".to_string(),
            });
        }
        let keep_independent_break =
            self.docs
                .last()
                .is_some_and(|group| matches!(group.layout, LayoutGroup::IndependentBreaks))
                && self.pending_soft_break.as_ref().is_some_and(|pending| {
                    matches!(pending.layout, LayoutGroup::IndependentBreaks)
                });
        if !keep_independent_break {
            self.flush_soft_break(false)?;
        }
        let group = self.docs.pop().ok_or_else(|| SigilStitchError::Render {
            context: "CodeRenderer pretty groups".to_string(),
            message: "missing completed document group".to_string(),
        })?;
        self.propagate_group_flags(
            group.saw_content,
            group.saw_hard_break,
            group.starts_with_newline,
        );
        self.append_doc(group.doc.group())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LeadingContent {
    Inline,
    Newline,
    Empty,
}

fn leading_text(text: &str) -> Option<LeadingContent> {
    if text.is_empty() {
        None
    } else if text.starts_with('\n') {
        Some(LeadingContent::Newline)
    } else {
        Some(LeadingContent::Inline)
    }
}

fn leading_content(
    nodes: &[crate::code_node::CodeNode],
    broken: bool,
    group_mode: LayoutGroupMode,
    break_mode: LayoutBreakMode,
) -> LeadingContent {
    use crate::code_node::CodeNode;

    for node in nodes {
        match node {
            CodeNode::Indent | CodeNode::Dedent | CodeNode::StatementEnd => {}
            CodeNode::Newline => return LeadingContent::Newline,
            CodeNode::SoftBreak => {
                if broken && group_mode == LayoutGroupMode::Consistent {
                    return LeadingContent::Newline;
                }
                if !broken && break_mode == LayoutBreakMode::Space {
                    return LeadingContent::Inline;
                }
            }
            CodeNode::Literal(text) | CodeNode::InlineLiteral(text) => {
                if let Some(leading) = leading_text(text) {
                    return leading;
                }
            }
            CodeNode::Nested(block) => match leading_content(
                &block.nodes,
                false,
                LayoutGroupMode::Independent,
                LayoutBreakMode::Space,
            ) {
                LeadingContent::Empty => {}
                other => return other,
            },
            CodeNode::Sequence(children) => match leading_content(
                children,
                false,
                LayoutGroupMode::Consistent,
                LayoutBreakMode::Space,
            ) {
                LeadingContent::Empty => {}
                other => return other,
            },
            CodeNode::Layout(layout) => {
                let layout_broken = layout.force_break();
                let prefix = if layout_broken {
                    layout.broken_prefix()
                } else {
                    layout.flat_prefix()
                };
                if let Some(leading) = leading_text(prefix) {
                    return leading;
                }
                if layout_broken && layout.prefers_inner_breaks() {
                    return LeadingContent::Newline;
                }
                let child_group_mode = if layout_broken {
                    LayoutGroupMode::Consistent
                } else {
                    layout.group_mode()
                };
                match leading_content(
                    layout.nodes(),
                    layout_broken,
                    child_group_mode,
                    layout.break_mode(),
                ) {
                    LeadingContent::Empty => {}
                    other => return other,
                }
                let suffix = if layout_broken {
                    layout.broken_suffix()
                } else {
                    layout.flat_suffix()
                };
                if let Some(leading) = leading_text(suffix) {
                    return leading;
                }
            }
            _ => return LeadingContent::Inline,
        }
    }
    LeadingContent::Empty
}
