use unicode_width::UnicodeWidthStr;

use super::{LayoutGroup, RenderAdapter};
use crate::code_node::{LayoutBlock, LayoutBreakMode};
use crate::error::SigilStitchError;

struct DirectGroup {
    break_mode: LayoutBreakMode,
    is_layout: bool,
    conditional_indent: usize,
}

pub(super) struct DirectAdapter<'a> {
    indent_unit: &'a str,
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
            output: String::new(),
            indent_depth: 0,
            current_column: 0,
            at_line_start: true,
            groups: vec![DirectGroup {
                break_mode: LayoutBreakMode::Space,
                is_layout: false,
                conditional_indent: 0,
            }],
        }
    }

    #[cfg(test)]
    pub(super) fn set_indent_depth_for_test(&mut self, depth: usize) {
        self.indent_depth = depth;
    }

    #[cfg(test)]
    pub(super) fn set_layout_indent_for_test(&mut self, depth: usize) {
        if let Some(group) = self.groups.last_mut() {
            group.conditional_indent = depth;
        }
    }

    pub(super) fn finish(self) -> Result<String, SigilStitchError> {
        if self.groups.len() != 1 {
            return Err(SigilStitchError::Render {
                context: "CodeRenderer direct groups".to_string(),
                message: "unclosed document group".to_string(),
            });
        }
        Ok(self.output)
    }
}

impl RenderAdapter for DirectAdapter<'_> {
    fn raw_text(&mut self, text: &str) -> Result<(), SigilStitchError> {
        debug_assert!(!text.contains('\n'));
        self.output.push_str(text);
        self.current_column += UnicodeWidthStr::width(text);
        if !text.is_empty() {
            self.at_line_start = false;
        }
        Ok(())
    }

    fn ensure_indent(&mut self) -> Result<(), SigilStitchError> {
        if self.at_line_start {
            let indent = self.indent_unit.repeat(self.indent_depth);
            self.output.push_str(&indent);
            self.current_column += UnicodeWidthStr::width(indent.as_str());
            self.at_line_start = false;
        }
        Ok(())
    }

    fn hard_break(&mut self) -> Result<(), SigilStitchError> {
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
            self.raw_text(" ")
        }
    }

    fn begin_layout(&mut self, layout: &LayoutBlock) -> Result<(), SigilStitchError> {
        self.structured_text(layout.flat_prefix())?;
        self.groups.push(DirectGroup {
            break_mode: layout.break_mode(),
            is_layout: true,
            conditional_indent: 0,
        });
        Ok(())
    }

    fn end_layout(&mut self, layout: &LayoutBlock) -> Result<(), SigilStitchError> {
        if self.groups.len() <= 1 || !self.groups.last().is_some_and(|group| group.is_layout) {
            return Err(SigilStitchError::Render {
                context: "CodeRenderer direct layout".to_string(),
                message: "layout end without layout begin".to_string(),
            });
        }
        if self
            .groups
            .last()
            .is_some_and(|group| group.conditional_indent != 0)
        {
            return Err(SigilStitchError::Render {
                context: "CodeRenderer direct indentation".to_string(),
                message: "unbalanced layout indentation scope".to_string(),
            });
        }
        self.groups.pop();
        self.structured_text(layout.flat_suffix())
    }

    fn indent(&mut self) -> Result<(), SigilStitchError> {
        if let Some(group) = self.groups.last_mut().filter(|group| group.is_layout) {
            group.conditional_indent =
                group.conditional_indent.checked_add(1).ok_or_else(|| {
                    SigilStitchError::Render {
                        context: "CodeRenderer direct indentation".to_string(),
                        message: "indent depth overflow".to_string(),
                    }
                })?;
        } else {
            self.indent_depth =
                self.indent_depth
                    .checked_add(1)
                    .ok_or_else(|| SigilStitchError::Render {
                        context: "CodeRenderer direct indentation".to_string(),
                        message: "indent depth overflow".to_string(),
                    })?;
        }
        Ok(())
    }

    fn dedent(&mut self) -> Result<(), SigilStitchError> {
        if let Some(group) = self.groups.last_mut().filter(|group| group.is_layout) {
            group.conditional_indent =
                group.conditional_indent.checked_sub(1).ok_or_else(|| {
                    SigilStitchError::Render {
                        context: "CodeRenderer direct indentation".to_string(),
                        message: "dedent below zero".to_string(),
                    }
                })?;
        } else {
            self.indent_depth =
                self.indent_depth
                    .checked_sub(1)
                    .ok_or_else(|| SigilStitchError::Render {
                        context: "CodeRenderer direct indentation".to_string(),
                        message: "dedent below zero".to_string(),
                    })?;
        }
        Ok(())
    }

    fn begin_group(&mut self, _group: LayoutGroup) -> Result<(), SigilStitchError> {
        self.groups.push(DirectGroup {
            break_mode: LayoutBreakMode::Space,
            is_layout: false,
            conditional_indent: 0,
        });
        Ok(())
    }

    fn end_group(&mut self) -> Result<(), SigilStitchError> {
        if self.groups.len() <= 1 || self.groups.last().is_some_and(|group| group.is_layout) {
            return Err(SigilStitchError::Render {
                context: "CodeRenderer direct groups".to_string(),
                message: "group end without group begin".to_string(),
            });
        }
        self.groups.pop();
        Ok(())
    }
}
