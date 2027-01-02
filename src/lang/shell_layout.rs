//! Shared Bash and Zsh structured layout, block delimiters, imports, and
//! function lowering.
//!
//! This module deduplicates the shell grammar shared by [`crate::lang::bash::Bash`]
//! and [`crate::lang::zsh::Zsh`] while returning the shared [`CodeBlock`]
//! carrier. Dialect-specific differences (default extensions, reserved word
//! tables, Zsh `%` prompt escaping, and `TypeName` lowering error tags) stay
//! on their respective language adapters.

#![deny(deprecated)]

use std::collections::HashSet;

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::code_node::{
    BlockIntent, CodeNode, CoupledEdgeShape, LayoutBlock, LayoutBreakMode, LayoutForceBreak,
    SuffixBreakPolicy, SuffixWidthMode,
};
use crate::error::SigilStitchError;
use crate::import::ImportGroup;
use crate::lang::CodeLang;
use crate::lang::capability::{
    FunctionBodyPolicy, FunctionCapabilityProfile, FunctionContext, FunctionForm,
};
use crate::lang::function_lowering::SignatureBuilder;
use crate::lang::layout::{LayoutDelimiters, aligned_line_suffix, coupled_with_shape};
use crate::spec::fun_spec::ValidatedFunction;

/// Shared function capability matrix for Bash and Zsh top-level functions.
pub(crate) const SHELL_FUNCTIONS: &[FunctionCapabilityProfile] =
    &[
        FunctionCapabilityProfile::new(FunctionContext::TopLevel, FunctionForm::Function, &[])
            .with_body_policy(FunctionBodyPolicy::Required)
            .with_maximum_parameters(0),
    ];

fn strip_trailing_line_suffix_placeholders(condition: &str) -> &str {
    let mut current = condition.trim();
    while let Some(prefix) = current.strip_suffix("%L") {
        current = prefix.trim_end();
    }
    current
}

fn block_open_for_intent(intent: BlockIntent, condition: &str) -> Option<&'static str> {
    let raw = strip_trailing_line_suffix_placeholders(condition);
    let trimmed = raw.trim_end_matches(';').trim();
    match intent {
        BlockIntent::If | BlockIntent::ElseIf => {
            if trimmed.ends_with("; then") {
                Some("")
            } else if raw.ends_with(';') {
                Some(" then")
            } else {
                Some("; then")
            }
        }
        BlockIntent::For | BlockIntent::While | BlockIntent::Until => {
            if trimmed.ends_with("; do") {
                Some("")
            } else if raw.ends_with(';') {
                Some(" do")
            } else {
                Some("; do")
            }
        }
        BlockIntent::Case => {
            if trimmed.ends_with(" in") {
                Some("")
            } else {
                Some(" in")
            }
        }
        BlockIntent::Else => Some(""),
        _ => None,
    }
}

fn block_close_for_intent(intent: BlockIntent) -> Option<&'static str> {
    match intent {
        BlockIntent::If | BlockIntent::ElseIf => Some("fi"),
        BlockIntent::For | BlockIntent::While | BlockIntent::Until => Some("done"),
        BlockIntent::Case => Some("esac"),
        _ => None,
    }
}

fn block_open_from_condition_text(condition: &str) -> Option<&'static str> {
    let original = condition.trim();
    let raw = strip_trailing_line_suffix_placeholders(original);
    let trimmed = raw.trim_end_matches(';').trim();
    if trimmed.is_empty() {
        Some("{")
    } else if trimmed.ends_with("; then")
        || trimmed.ends_with("; do")
        || trimmed.ends_with(" in")
        || trimmed == "else"
        || original == "elif"
    {
        Some("")
    } else if original.starts_with("if ") || original.starts_with("elif ") {
        if raw.ends_with(';') {
            Some(" then")
        } else {
            Some("; then")
        }
    } else if original.starts_with("for ")
        || original.starts_with("while ")
        || original.starts_with("until ")
        || original.starts_with("select ")
    {
        if raw.ends_with(';') {
            Some(" do")
        } else {
            Some("; do")
        }
    } else if original.starts_with("case ") {
        Some(" in")
    } else {
        None
    }
}

fn block_close_from_condition_text(condition: &str) -> Option<&'static str> {
    let original = condition.trim();
    let trimmed = strip_trailing_line_suffix_placeholders(original)
        .trim_end_matches(';')
        .trim();
    if original.starts_with("if ") || original.starts_with("elif ") || trimmed == "else" {
        Some("fi")
    } else if original.starts_with("for ")
        || original.starts_with("while ")
        || original.starts_with("until ")
        || original.starts_with("select ")
    {
        Some("done")
    } else if original.starts_with("case ") {
        Some("esac")
    } else {
        None
    }
}

/// Resolve the shell block-opening suffix (`; then`, ` then`, `; do`, ` do`,
/// ` in`, `""`, or ` {`) while ignoring trailing deferred `%L` comment slots.
pub(crate) fn block_open(intent: BlockIntent, condition: &str) -> &'static str {
    let open = if intent == BlockIntent::Generic {
        block_open_from_condition_text(condition)
    } else {
        block_open_for_intent(intent, condition)
    };
    open.unwrap_or(" {")
}

/// Resolve the shell block-closing keyword (`fi`, `done`, `esac`, or `}`).
pub(crate) fn block_close(intent: BlockIntent, condition: &str) -> &'static str {
    let close = if intent == BlockIntent::Generic {
        block_close_from_condition_text(condition)
    } else {
        block_close_for_intent(intent)
    };
    close.unwrap_or("}")
}

/// Render deduplicated, lexicographically sorted `source "..."` imports.
pub(crate) fn render_imports(imports: &ImportGroup) -> String {
    if imports.entries().is_empty() {
        return String::new();
    }

    let mut paths: Vec<&str> = Vec::new();
    let mut seen = HashSet::new();
    for entry in imports.entries() {
        if seen.insert(entry.module.as_str()) {
            paths.push(&entry.module);
        }
    }
    paths.sort();

    paths
        .iter()
        .map(|path| format!("source \"{path}\""))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Render shell `#` doc comment lines.
pub(crate) fn render_doc_comment(lines: &[&str]) -> String {
    lines
        .iter()
        .map(|line| {
            if line.is_empty() {
                "#".to_owned()
            } else {
                format!("# {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Lower a validated shell function declaration with optional `#` doc comments
/// and deferred trailing comment suffixes.
pub(crate) fn lower_function(
    lang: &dyn CodeLang,
    function: ValidatedFunction<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    emit_preamble(&mut block, lang, function);

    let mut signature = SignatureBuilder::new();
    signature.push_literal("function ");
    signature.push_literal(function.name());
    signature.push_literal("() {");
    append_suffixes(&mut signature, function);
    signature.append_to(&mut block);
    block.add_line();
    block.add("%>", ());
    if let Some(body) = function.body() {
        block.add_code(body.clone());
        if !body.ends_with_newline_or_block_close() {
            block.add_line();
        }
    }
    block.add("%<}", ());
    block.add_line();
    block.build()
}

fn append_suffixes(signature: &mut SignatureBuilder, function: ValidatedFunction<'_>) {
    for suffix in function.suffixes() {
        let trimmed = suffix.trim_start();
        if trimmed.starts_with('#') {
            signature.push_nodes(
                aligned_line_suffix(
                    SuffixWidthMode::IgnoreWidth,
                    SuffixBreakPolicy::KeepParent,
                    vec![CodeNode::Literal(trimmed.to_owned())],
                )
                .nodes,
            );
        } else {
            signature.push_literal(" ");
            signature.push_literal(suffix);
        }
    }
}

fn emit_preamble(
    block: &mut CodeBlockBuilder,
    lang: &dyn CodeLang,
    function: ValidatedFunction<'_>,
) {
    if !function.doc().is_empty() {
        let lines: Vec<&str> = function.doc().iter().map(String::as_str).collect();
        block.add("%L", lang.render_doc_comment(&lines));
        block.add_line();
    }
}

/// Wrap pre-separated shell array elements (joined by [`CodeNode::SoftBreak`])
/// in a coupled `(...)` layout with zero commas.
pub(crate) fn array_nodes(children: CodeBlock, force_break: LayoutForceBreak) -> CodeBlock {
    if children.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal("()".to_owned())],
        };
    }
    let layout =
        LayoutBlock::consistent(LayoutBreakMode::Space, "(", ")", "(", ")", children.nodes)
            .with_coupled_edges()
            .with_force_break(force_break == LayoutForceBreak::Forced);
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

/// Wrap macro-lowered pipeline or logical-chain nodes (separated by top-level
/// [`CodeNode::SoftBreak`]s) in a [`CoupledEdgeShape::HangingContinuation`]
/// group so line 1 keeps the leading command and operator while continuation
/// commands indent by one indent unit.
pub(crate) fn command_chain_nodes(children: CodeBlock) -> CodeBlock {
    let Some(first_break) = children
        .nodes
        .iter()
        .position(|node| matches!(node, CodeNode::SoftBreak))
    else {
        return children;
    };
    let mut head = children.nodes;
    let tail = head.split_off(first_break);
    let mut nodes = Vec::with_capacity(tail.len() + 1);
    nodes.push(CodeNode::Nested(CodeBlock { nodes: head }));
    nodes.extend(tail);
    coupled_with_shape(
        LayoutDelimiters::EMPTY,
        LayoutBreakMode::Space,
        CoupledEdgeShape::HangingContinuation,
        nodes,
    )
}

#[cfg(test)]
mod tests {
    use crate::lang::bash::Bash;
    use crate::lang::zsh::Zsh;

    use super::*;

    #[test]
    fn array_nodes_renders_empty_flat_wrapped_and_forced_across_indents() {
        let bash4 = Bash::new();
        let bash2 = Bash::new().with_indent("  ");
        let zsh_tabs = Zsh::new().with_indent("\t");

        assert_eq!(
            array_nodes(CodeBlock::of("", ()).unwrap(), LayoutForceBreak::Automatic)
                .render_standalone(&bash4, 80)
                .unwrap(),
            "()"
        );
        assert_eq!(
            array_nodes(CodeBlock::of("", ()).unwrap(), LayoutForceBreak::Forced)
                .render_standalone(&bash4, 80)
                .unwrap(),
            "()"
        );

        let items = array_nodes(
            CodeBlock::of(
                "first_service_name%Wsecond_service_name%Wthird_service_name",
                (),
            )
            .unwrap(),
            LayoutForceBreak::Automatic,
        );
        let stmt = CodeBlock::of("ITEMS=%L", (items,)).unwrap();
        assert_eq!(
            stmt.render_standalone(&bash4, 80).unwrap(),
            "ITEMS=(first_service_name second_service_name third_service_name)"
        );
        assert_eq!(
            stmt.render_standalone(&bash4, 40).unwrap(),
            "ITEMS=(\n    first_service_name\n    second_service_name\n    third_service_name\n)"
        );
        assert_eq!(
            stmt.render_standalone(&bash2, 40).unwrap(),
            "ITEMS=(\n  first_service_name\n  second_service_name\n  third_service_name\n)"
        );
        assert_eq!(
            stmt.render_standalone(&zsh_tabs, 40).unwrap(),
            "ITEMS=(\n\tfirst_service_name\n\tsecond_service_name\n\tthird_service_name\n)"
        );

        let forced = array_nodes(
            CodeBlock::of("alpha%Wbeta", ()).unwrap(),
            LayoutForceBreak::Forced,
        );
        assert_eq!(
            CodeBlock::of("ITEMS=%L", (forced,))
                .unwrap()
                .render_standalone(&bash4, 100)
                .unwrap(),
            "ITEMS=(\n    alpha\n    beta\n)"
        );
    }

    #[test]
    fn command_chain_nodes_renders_flat_and_hanging_across_operators_and_indents() {
        let bash4 = Bash::new();
        let bash2 = Bash::new().with_indent("  ");
        let zsh_tabs = Zsh::new().with_indent("\t");

        let no_break = command_chain_nodes(CodeBlock::of("echo ok", ()).unwrap());
        assert_eq!(no_break.render_standalone(&bash4, 80).unwrap(), "echo ok");

        let pipe = command_chain_nodes(
            CodeBlock::of("cat /etc/hosts |%Wgrep localhost |%Wwc -l", ()).unwrap(),
        );
        assert_eq!(
            pipe.render_standalone(&bash4, 80).unwrap(),
            "cat /etc/hosts | grep localhost | wc -l"
        );
        assert_eq!(
            pipe.render_standalone(&bash4, 30).unwrap(),
            "cat /etc/hosts |\n    grep localhost |\n    wc -l"
        );
        assert_eq!(
            pipe.render_standalone(&bash2, 30).unwrap(),
            "cat /etc/hosts |\n  grep localhost |\n  wc -l"
        );
        assert_eq!(
            pipe.render_standalone(&zsh_tabs, 30).unwrap(),
            "cat /etc/hosts |\n\tgrep localhost |\n\twc -l"
        );

        let mixed = command_chain_nodes(
            CodeBlock::of(
                "run_primary |&%Wtee run.log &&%Wecho succeeded ||%Wecho failed",
                (),
            )
            .unwrap(),
        );
        assert_eq!(
            mixed.render_standalone(&bash4, 30).unwrap(),
            "run_primary |&\n    tee run.log &&\n    echo succeeded ||\n    echo failed"
        );
    }

    #[test]
    fn block_delimiters_cover_select_placeholder_headers_and_standalone_groups() {
        assert_eq!(block_open(BlockIntent::If, "if [[ -f x ]]%L"), "; then");
        assert_eq!(block_open(BlockIntent::If, "if [[ -f x ]];%L"), " then");
        assert_eq!(block_open(BlockIntent::If, "if [[ -f x ]]; then%L"), "");
        assert_eq!(block_open(BlockIntent::For, "for x in a b%L"), "; do");
        assert_eq!(block_open(BlockIntent::For, "for x in a b;%L"), " do");
        assert_eq!(block_open(BlockIntent::For, "for x in a b; do%L"), "");
        assert_eq!(block_open(BlockIntent::Case, "case \"$1\" in%L"), "");
        assert_eq!(block_open(BlockIntent::Case, "case \"$1\"%L"), " in");
        assert_eq!(
            block_open(BlockIntent::Generic, "select opt in a b"),
            "; do"
        );
        assert_eq!(
            block_open(BlockIntent::Generic, "select opt in a b;"),
            " do"
        );
        assert_eq!(
            block_open(BlockIntent::Generic, "select opt in a b; do%L"),
            ""
        );
        assert_eq!(
            block_close(BlockIntent::Generic, "select opt in a b%L"),
            "done"
        );
        assert_eq!(block_open(BlockIntent::Generic, "function greet()%L"), " {");
        assert_eq!(block_close(BlockIntent::Generic, "function greet()%L"), "}");
        assert_eq!(block_open(BlockIntent::Generic, "else%L"), "");
        assert_eq!(block_close(BlockIntent::Generic, "else%L"), "fi");
        assert_eq!(block_open(BlockIntent::Generic, "if [ -f x ]%L"), "; then");
        assert_eq!(block_open(BlockIntent::Generic, "if [ -f x ];%L"), " then");
        assert_eq!(block_open(BlockIntent::Generic, "case \"$1\"%L"), " in");
        assert_eq!(block_close(BlockIntent::Generic, "case \"$1\"%L"), "esac");

        // Bare placeholder conditions (`begin_control_flow("if %L", ...)`).
        assert_eq!(block_open(BlockIntent::Generic, "if %L"), "; then");
        assert_eq!(block_close(BlockIntent::Generic, "if %L"), "fi");
        assert_eq!(block_open(BlockIntent::Generic, "elif %L"), "; then");
        assert_eq!(block_close(BlockIntent::Generic, "elif %L"), "fi");
        assert_eq!(block_open(BlockIntent::Generic, "for %L"), "; do");
        assert_eq!(block_close(BlockIntent::Generic, "for %L"), "done");
        assert_eq!(block_open(BlockIntent::Generic, "while %L"), "; do");
        assert_eq!(block_close(BlockIntent::Generic, "while %L"), "done");
        assert_eq!(block_open(BlockIntent::Generic, "until %L"), "; do");
        assert_eq!(block_close(BlockIntent::Generic, "until %L"), "done");
        assert_eq!(block_open(BlockIntent::Generic, "select %L"), "; do");
        assert_eq!(block_close(BlockIntent::Generic, "select %L"), "done");
        assert_eq!(block_open(BlockIntent::Generic, "case %L"), " in");
        assert_eq!(block_close(BlockIntent::Generic, "case %L"), "esac");
        assert_eq!(block_open(BlockIntent::Generic, "if cond %L"), "; then");
        assert_eq!(
            block_open(BlockIntent::Generic, "select x in a b %L"),
            "; do"
        );

        // Standalone `{ ... }` command group emits `{` without a leading space.
        assert_eq!(block_open(BlockIntent::Generic, ""), "{");
        assert_eq!(block_open(BlockIntent::Generic, "%L"), "{");
        assert_eq!(block_close(BlockIntent::Generic, ""), "}");
    }
}
