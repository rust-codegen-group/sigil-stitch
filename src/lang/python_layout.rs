//! Python-owned structured layout construction.
//!
//! This module owns Python list/delimiter policy while returning the shared
//! `CodeBlock` carrier. The renderer only interprets the resulting layout
//! capsule; it does not infer Python grammar from text.

use crate::code_block::CodeBlock;
use crate::code_node::{CodeNode, LayoutBlock, LayoutBreakMode, TrailingCommaPolicy};

/// Build a Python delimiter group with Ruff-compatible edge and item breaks.
///
/// The inner group owns comma/item breaks while the outer group owns the
/// opening/closing edge breaks. Keeping those decisions in separate layout
/// groups lets an outer call break before a fitting nested generic.
pub(crate) fn delimited(
    open: &str,
    items: Vec<CodeBlock>,
    close: &str,
    flat_break: LayoutBreakMode,
) -> CodeBlock {
    if items.is_empty() {
        let mut nodes = Vec::new();
        if !open.is_empty() {
            nodes.push(CodeNode::Literal(open.to_string()));
        }
        if !close.is_empty() {
            nodes.push(CodeNode::Literal(close.to_string()));
        }
        return CodeBlock { nodes };
    }

    let item_count = items.len();
    if item_count == 1 {
        let item = items.into_iter().next().expect("singleton item exists");
        let mut inner_nodes = Vec::new();
        inner_nodes.extend(item.nodes);
        return edge_group(
            open,
            close,
            flat_break,
            TrailingCommaPolicy::Never,
            inner_nodes,
        );
    }

    let mut inner_nodes = Vec::new();
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            inner_nodes.push(CodeNode::SoftBreak);
        }
        inner_nodes.extend(item.nodes);
        if index + 1 < item_count {
            inner_nodes.push(CodeNode::Literal(",".to_string()));
        }
    }

    edge_group(
        open,
        close,
        flat_break,
        TrailingCommaPolicy::IfBroken,
        inner_nodes,
    )
}

/// Build a Python type or expression infix list. A root broken list receives
/// parentheses so a physical line break remains legal Python syntax.
pub(crate) fn infix(items: Vec<CodeBlock>, separator: &str) -> CodeBlock {
    let item_count = items.len();
    let mut nodes = Vec::new();
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            nodes.push(CodeNode::SoftBreak);
            nodes.push(CodeNode::Literal(separator.trim_start().to_string()));
        }
        nodes.extend(item.nodes);
    }

    if item_count == 0 {
        return CodeBlock { nodes: Vec::new() };
    }

    edge_group_with_prefixes(
        "",
        "",
        "(",
        ")",
        LayoutBreakMode::Space,
        TrailingCommaPolicy::Never,
        nodes,
    )
}

fn edge_group(
    open: &str,
    close: &str,
    inner_break: LayoutBreakMode,
    trailing_comma: TrailingCommaPolicy,
    inner_nodes: Vec<CodeNode>,
) -> CodeBlock {
    edge_group_with_prefixes(
        open,
        close,
        open,
        close,
        inner_break,
        trailing_comma,
        inner_nodes,
    )
}

fn edge_group_with_prefixes(
    flat_prefix: &str,
    flat_suffix: &str,
    broken_prefix: &str,
    broken_suffix: &str,
    inner_break: LayoutBreakMode,
    trailing_comma: TrailingCommaPolicy,
    inner_nodes: Vec<CodeNode>,
) -> CodeBlock {
    let child_layout = CodeNode::Layout(
        LayoutBlock::consistent(inner_break, "", "", "", "", inner_nodes)
            .with_trailing_comma(trailing_comma),
    );
    let edge_nodes = vec![
        CodeNode::Indent,
        CodeNode::SoftBreak,
        child_layout,
        CodeNode::Dedent,
        CodeNode::SoftBreak,
    ];
    let layout = LayoutBlock::consistent(
        LayoutBreakMode::Empty,
        flat_prefix,
        flat_suffix,
        broken_prefix,
        broken_suffix,
        edge_nodes,
    );
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

/// Normalize structural blank lines in a function suite. Python's closing
/// block markers render no token, so a close that already ends its line would
/// otherwise contribute a redundant blank line. Only that closer break is
/// dropped, and only once: explicit blank lines after a close and closers that
/// still own the line's only break are preserved. Opaque source and the
/// interiors of layouts are left alone.
pub(crate) fn function_body(body: &CodeBlock) -> CodeBlock {
    if body.contains_opaque_multiline() {
        return body.clone();
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum TailScan {
        Found,
        NotFound,
        Transparent,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum CloseTail {
        None,
        PendingSkip,
        ContainerTerminatedClose,
        UnterminatedClose { newlines: usize },
    }

    #[allow(deprecated)]
    fn is_block_close(node: &CodeNode) -> bool {
        matches!(
            node,
            CodeNode::BlockCloseIntent { .. } | CodeNode::BlockClose(_)
        )
    }

    fn scan_line_break_precedes_close(nodes: &[CodeNode]) -> TailScan {
        for node in nodes.iter().rev() {
            match node {
                CodeNode::Indent
                | CodeNode::Dedent
                | CodeNode::StatementBegin
                | CodeNode::StatementEnd => {}
                CodeNode::Newline => return TailScan::Found,
                CodeNode::Nested(block) => match scan_line_break_precedes_close(&block.nodes) {
                    TailScan::Transparent => {}
                    result => return result,
                },
                CodeNode::Sequence(children) => match scan_line_break_precedes_close(children) {
                    TailScan::Transparent => {}
                    result => return result,
                },
                node if is_block_close(node) => {}
                _ => return TailScan::NotFound,
            }
        }
        TailScan::Transparent
    }

    fn line_break_precedes_close(nodes: &[CodeNode]) -> bool {
        scan_line_break_precedes_close(nodes) == TailScan::Found
    }

    fn pure_newlines_count(nodes: &[CodeNode]) -> Option<usize> {
        let mut count = 0usize;
        for node in nodes {
            match node {
                CodeNode::Newline => count = count.saturating_add(1),
                CodeNode::StatementEnd => {}
                CodeNode::Nested(block) => {
                    count = count.saturating_add(pure_newlines_count(&block.nodes)?);
                }
                CodeNode::Sequence(children) => {
                    count = count.saturating_add(pure_newlines_count(children)?);
                }
                _ => return None,
            }
        }
        Some(count)
    }

    fn apply_container_tail(
        tail: CloseTail,
        child_nodes: &[CodeNode],
        child_tail: CloseTail,
    ) -> CloseTail {
        if let Some(newlines) = pure_newlines_count(child_nodes) {
            if newlines == 0 {
                return tail;
            }
            return match tail {
                CloseTail::UnterminatedClose { newlines: existing } => {
                    CloseTail::UnterminatedClose {
                        newlines: existing.saturating_add(newlines),
                    }
                }
                _ => CloseTail::None,
            };
        }
        match child_tail {
            CloseTail::UnterminatedClose { newlines: 1 } | CloseTail::ContainerTerminatedClose => {
                CloseTail::ContainerTerminatedClose
            }
            CloseTail::UnterminatedClose { newlines: 0 } => {
                CloseTail::UnterminatedClose { newlines: 0 }
            }
            _ => CloseTail::None,
        }
    }

    fn normalize(nodes: &mut Vec<CodeNode>) -> CloseTail {
        let mut normalized = Vec::with_capacity(nodes.len());
        let mut tail = CloseTail::None;
        for mut node in std::mem::take(nodes) {
            match &mut node {
                CodeNode::Nested(block) => {
                    let child_tail = normalize(&mut block.nodes);
                    tail = apply_container_tail(tail, &block.nodes, child_tail);
                }
                CodeNode::Sequence(children) => {
                    let child_tail = normalize(children);
                    tail = apply_container_tail(tail, children, child_tail);
                }
                CodeNode::Newline => match tail {
                    CloseTail::PendingSkip | CloseTail::ContainerTerminatedClose => {
                        tail = CloseTail::None;
                        continue;
                    }
                    CloseTail::UnterminatedClose { newlines } => {
                        tail = CloseTail::UnterminatedClose {
                            newlines: newlines.saturating_add(1),
                        };
                    }
                    CloseTail::None => {}
                },
                CodeNode::StatementEnd => {}
                node if is_block_close(node) => {
                    tail = if line_break_precedes_close(&normalized) {
                        CloseTail::PendingSkip
                    } else {
                        CloseTail::UnterminatedClose { newlines: 0 }
                    };
                }
                _ => {
                    tail = CloseTail::None;
                }
            }
            normalized.push(node);
        }
        *nodes = normalized;
        tail
    }

    fn trim_terminal_breaks(nodes: &mut Vec<CodeNode>) -> bool {
        let mut index = nodes.len();
        while index > 0 {
            index -= 1;
            match &mut nodes[index] {
                CodeNode::Newline => {
                    nodes.remove(index);
                }
                CodeNode::Nested(block) => {
                    if !trim_terminal_breaks(&mut block.nodes) {
                        return false;
                    }
                }
                CodeNode::Sequence(children) => {
                    if !trim_terminal_breaks(children) {
                        return false;
                    }
                }
                node if invisible(node) => {}
                _ => return false,
            }
        }
        true
    }

    fn invisible(node: &CodeNode) -> bool {
        matches!(
            node,
            CodeNode::Indent | CodeNode::Dedent | CodeNode::StatementBegin | CodeNode::StatementEnd
        ) || is_block_close(node)
    }

    let mut body = body.clone();
    let _ = normalize(&mut body.nodes);
    trim_terminal_breaks(&mut body.nodes);
    body.nodes.push(CodeNode::Newline);
    body
}

/// Build a standalone Python keyword argument fragment. The caller owns the
/// outer call group; this fragment carries no statement semantics and therefore
/// cannot be mistaken for an assignment by the outer renderer.
pub(crate) fn keyword_argument(label: CodeBlock, value: CodeBlock) -> CodeBlock {
    let label = label.for_inline_composition();
    let value = value.for_inline_composition();
    let mut nodes = label.nodes;
    nodes.push(CodeNode::Literal("=".to_string()));
    nodes.extend(value.nodes);
    CodeBlock { nodes }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code_block::StringLitArg;
    use crate::code_node::BlockIntent;
    use crate::lang::python::Python;
    use crate::spec::file_spec::FileSpec;
    use crate::spec::fun_spec::FunSpec;

    fn render_fn_body(body: CodeBlock) -> String {
        let function = FunSpec::builder("check").body(body).build().unwrap();
        FileSpec::builder_with("check.py", Python::new())
            .add_function(function)
            .build()
            .unwrap()
            .render(88)
            .unwrap()
    }

    #[test]
    fn function_body_preserves_explicit_blank_line_after_nested_and_sequenced_closes() {
        let mut guard_builder = CodeBlock::builder();
        guard_builder.begin_control_flow("if present", ());
        guard_builder.add("pass", ());
        guard_builder.end_control_flow();
        let guard = guard_builder.build().unwrap();

        let mut nested_blank = CodeBlock::builder();
        nested_blank.add_code(guard.clone());
        nested_blank.add_line();
        nested_blank.add_line();
        nested_blank.add_statement("return value", ());
        assert_eq!(
            render_fn_body(nested_blank.build().unwrap()),
            "def check():\n    if present:\n        pass\n\n    return value\n"
        );

        let sequence_single = CodeBlock {
            nodes: vec![
                CodeNode::Sequence(guard.nodes.clone()),
                CodeNode::Newline,
                CodeNode::StatementBegin,
                CodeNode::Literal("return value".to_string()),
                CodeNode::StatementEnd,
                CodeNode::Newline,
            ],
        };
        assert_eq!(
            render_fn_body(sequence_single),
            "def check():\n    if present:\n        pass\n    return value\n"
        );

        let sequence_blank = CodeBlock {
            nodes: vec![
                CodeNode::Sequence(guard.nodes),
                CodeNode::Newline,
                CodeNode::Newline,
                CodeNode::StatementBegin,
                CodeNode::Literal("return value".to_string()),
                CodeNode::StatementEnd,
                CodeNode::Newline,
            ],
        };
        assert_eq!(
            render_fn_body(sequence_blank),
            "def check():\n    if present:\n        pass\n\n    return value\n"
        );
    }

    #[test]
    fn function_body_drops_redundant_closer_break_after_nested_or_sequenced_suite_content() {
        let mut inner = CodeBlock::builder();
        inner.add_statement("return 1", ());
        let inner = inner.build().unwrap();

        let mut nested_body = CodeBlock::builder();
        nested_body.begin_control_flow("if ready", ());
        nested_body.add_code(inner.clone());
        nested_body.end_control_flow();
        nested_body.add_statement("return 2", ());
        assert_eq!(
            render_fn_body(nested_body.build().unwrap()),
            "def check():\n    if ready:\n        return 1\n    return 2\n"
        );

        let sequenced_body = CodeBlock {
            nodes: vec![
                CodeNode::Literal("if ready".to_string()),
                CodeNode::BlockOpenIntent {
                    condition: "if ready".to_string(),
                    intent: BlockIntent::If,
                },
                CodeNode::Newline,
                CodeNode::Indent,
                CodeNode::Sequence(inner.nodes),
                CodeNode::Nested(CodeBlock { nodes: Vec::new() }),
                CodeNode::Sequence(Vec::new()),
                CodeNode::Dedent,
                CodeNode::BlockCloseIntent {
                    condition: "if ready".to_string(),
                    intent: BlockIntent::If,
                },
                CodeNode::Newline,
                CodeNode::StatementBegin,
                CodeNode::Literal("return 2".to_string()),
                CodeNode::StatementEnd,
                CodeNode::Newline,
            ],
        };
        assert_eq!(
            render_fn_body(sequenced_body),
            "def check():\n    if ready:\n        return 1\n    return 2\n"
        );

        let mut inner_if = CodeBlock::builder();
        inner_if.begin_control_flow("if nested", ());
        inner_if.add_statement("return 1", ());
        inner_if.end_control_flow();
        let inner_if = inner_if.build().unwrap();

        let mut outer_if = CodeBlock::builder();
        outer_if.begin_control_flow("if ready", ());
        outer_if.add_code(inner_if);
        outer_if.end_control_flow();
        outer_if.add_statement("return 2", ());
        assert_eq!(
            render_fn_body(outer_if.build().unwrap()),
            "def check():\n    if ready:\n        if nested:\n            return 1\n    return 2\n"
        );
    }

    #[test]
    fn function_body_preserves_line_break_before_bare_block_close() {
        let bare_close = CodeBlock {
            nodes: vec![
                CodeNode::Literal("pass".to_string()),
                CodeNode::Newline,
                CodeNode::BlockCloseIntent {
                    condition: "if ready".to_string(),
                    intent: BlockIntent::If,
                },
                CodeNode::Literal("return 1".to_string()),
            ],
        };
        assert_eq!(
            render_fn_body(bare_close),
            "def check():\n    pass\n    return 1\n"
        );

        let explicit_blank_before_close = CodeBlock {
            nodes: vec![
                CodeNode::Literal("pass".to_string()),
                CodeNode::Newline,
                CodeNode::Newline,
                CodeNode::BlockCloseIntent {
                    condition: "if ready".to_string(),
                    intent: BlockIntent::If,
                },
                CodeNode::Newline,
                CodeNode::Literal("return 1".to_string()),
            ],
        };
        assert_eq!(
            render_fn_body(explicit_blank_before_close),
            "def check():\n    pass\n\n    return 1\n"
        );
    }

    #[test]
    fn function_body_handles_semicolon_closes_and_transparent_containers() {
        let mut semicolon_close = CodeBlock::builder();
        semicolon_close.begin_control_flow("if ready", ());
        semicolon_close.add_statement("return 1", ());
        semicolon_close.end_control_flow_with_semicolon();
        semicolon_close.add_statement("return 2", ());
        assert_eq!(
            render_fn_body(semicolon_close.build().unwrap()),
            "def check():\n    if ready:\n        return 1\n    return 2\n"
        );

        let mut nested_semi_guard = CodeBlock::builder();
        nested_semi_guard.begin_control_flow("if ready", ());
        nested_semi_guard.add("pass", ());
        nested_semi_guard.end_control_flow_with_semicolon();
        let nested_semi_guard = nested_semi_guard.build().unwrap();

        let body_with_empty_containers = CodeBlock {
            nodes: vec![
                CodeNode::Nested(CodeBlock {
                    nodes: vec![
                        CodeNode::Nested(nested_semi_guard),
                        CodeNode::Nested(CodeBlock { nodes: Vec::new() }),
                        CodeNode::Sequence(Vec::new()),
                    ],
                }),
                CodeNode::Nested(CodeBlock { nodes: Vec::new() }),
                CodeNode::Sequence(Vec::new()),
                CodeNode::Newline,
                CodeNode::StatementBegin,
                CodeNode::Literal("return 2".to_string()),
                CodeNode::StatementEnd,
                CodeNode::Newline,
            ],
        };
        assert_eq!(
            render_fn_body(body_with_empty_containers),
            "def check():\n    if ready:\n        pass\n    return 2\n"
        );

        let nested_plain_terminated = CodeBlock {
            nodes: vec![
                CodeNode::Nested(CodeBlock {
                    nodes: vec![CodeNode::Literal("pass".to_string()), CodeNode::Newline],
                }),
                CodeNode::Newline,
                CodeNode::Literal("return 2".to_string()),
            ],
        };
        assert_eq!(
            render_fn_body(nested_plain_terminated),
            "def check():\n    pass\n\n    return 2\n"
        );

        let nested_unterminated_in_close = CodeBlock {
            nodes: vec![
                CodeNode::Literal("if ready".to_string()),
                CodeNode::BlockOpenIntent {
                    condition: "if ready".to_string(),
                    intent: BlockIntent::If,
                },
                CodeNode::Newline,
                CodeNode::Indent,
                CodeNode::Nested(CodeBlock::of("pass", ()).unwrap()),
                CodeNode::Dedent,
                CodeNode::BlockCloseIntent {
                    condition: "if ready".to_string(),
                    intent: BlockIntent::If,
                },
                CodeNode::Newline,
                CodeNode::Literal("return 2".to_string()),
            ],
        };
        assert_eq!(
            render_fn_body(nested_unterminated_in_close),
            "def check():\n    if ready:\n        pass\n    return 2\n"
        );

        let opaque = CodeBlock::of("return %S\n", (StringLitArg("line1\nline2".into()),)).unwrap();
        let rendered_opaque = function_body(&opaque);
        assert_eq!(rendered_opaque.nodes.len(), opaque.nodes.len());

        let split_close_and_newline = CodeBlock {
            nodes: vec![
                CodeNode::Nested(CodeBlock {
                    nodes: vec![
                        CodeNode::Nested(CodeBlock {
                            nodes: vec![
                                CodeNode::Literal("if ready".to_string()),
                                CodeNode::BlockOpenIntent {
                                    condition: "if ready".to_string(),
                                    intent: BlockIntent::If,
                                },
                                CodeNode::Newline,
                                CodeNode::Indent,
                                CodeNode::Literal("pass".to_string()),
                                CodeNode::Dedent,
                                CodeNode::BlockCloseIntent {
                                    condition: "if ready".to_string(),
                                    intent: BlockIntent::If,
                                },
                            ],
                        }),
                        CodeNode::Sequence(vec![CodeNode::Newline]),
                    ],
                }),
                CodeNode::Nested(CodeBlock {
                    nodes: vec![CodeNode::Nested(CodeBlock { nodes: Vec::new() })],
                }),
                CodeNode::Sequence(vec![CodeNode::StatementEnd]),
                CodeNode::Newline,
                CodeNode::StatementBegin,
                CodeNode::Literal("return 2".to_string()),
                CodeNode::StatementEnd,
                CodeNode::Newline,
            ],
        };
        assert_eq!(
            render_fn_body(split_close_and_newline),
            "def check():\n    if ready:\n        pass\n    return 2\n"
        );

        let nested_sequence_and_pure_newline_after_literal = CodeBlock {
            nodes: vec![
                CodeNode::Nested(CodeBlock {
                    nodes: vec![CodeNode::Sequence(vec![CodeNode::Literal(
                        "pass".to_string(),
                    )])],
                }),
                CodeNode::Nested(CodeBlock {
                    nodes: vec![CodeNode::Sequence(Vec::new())],
                }),
                CodeNode::Nested(CodeBlock {
                    nodes: vec![CodeNode::Newline],
                }),
                CodeNode::Literal("return 2".to_string()),
            ],
        };
        assert_eq!(
            render_fn_body(nested_sequence_and_pure_newline_after_literal),
            "def check():\n    pass\n    return 2\n"
        );
    }

    #[test]
    fn function_body_preserves_explicit_blank_lines_across_nested_closes() {
        let mut inner_blank_guard = CodeBlock::builder();
        inner_blank_guard.begin_control_flow("if ready", ());
        inner_blank_guard.add_statement("pass", ());
        inner_blank_guard.add_line();
        inner_blank_guard.end_control_flow();
        let inner_blank_guard = inner_blank_guard.build().unwrap();

        let mut body_after_inner_blank = CodeBlock::builder();
        body_after_inner_blank.add_code(inner_blank_guard);
        body_after_inner_blank.add_line();
        body_after_inner_blank.add_statement("return 2", ());
        assert_eq!(
            render_fn_body(body_after_inner_blank.build().unwrap()),
            "def check():\n    if ready:\n        pass\n\n\n    return 2\n"
        );

        let mut trailing_blank_guard = CodeBlock::builder();
        trailing_blank_guard.begin_control_flow("if ready", ());
        trailing_blank_guard.add_statement("pass", ());
        trailing_blank_guard.end_control_flow();
        trailing_blank_guard.add_line();
        let trailing_blank_guard = trailing_blank_guard.build().unwrap();

        let mut body_after_trailing_blank = CodeBlock::builder();
        body_after_trailing_blank.add_code(trailing_blank_guard);
        body_after_trailing_blank.add_line();
        body_after_trailing_blank.add_statement("return 2", ());
        assert_eq!(
            render_fn_body(body_after_trailing_blank.build().unwrap()),
            "def check():\n    if ready:\n        pass\n\n\n    return 2\n"
        );

        let mut unterminated_blank_guard = CodeBlock::builder();
        unterminated_blank_guard.begin_control_flow("if ready", ());
        unterminated_blank_guard.add("pass", ());
        unterminated_blank_guard.end_control_flow();
        unterminated_blank_guard.add_line();
        let unterminated_blank_guard = unterminated_blank_guard.build().unwrap();

        let mut body_after_unterminated_blank = CodeBlock::builder();
        body_after_unterminated_blank.add_code(unterminated_blank_guard);
        body_after_unterminated_blank.add_line();
        body_after_unterminated_blank.add_statement("return 2", ());
        assert_eq!(
            render_fn_body(body_after_unterminated_blank.build().unwrap()),
            "def check():\n    if ready:\n        pass\n\n\n    return 2\n"
        );
    }
}
