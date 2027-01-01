//! C-owned structured layout construction.
//!
//! This module owns C parameter-list and signature-tail wrapping policies while
//! returning the shared [`CodeBlock`] carrier. The renderer interprets the
//! resulting grammar-neutral [`LayoutBlock`] capsules without inferring C syntax
//! from text or baking indent units during lowering.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::{
    CodeNode, CoupledEdgeShape, GroupBinding, LayoutBlock, LayoutBreakMode, TrailingCommaPolicy,
};
use crate::lang::layout::{
    LayoutDelimiters, comma_separated, coupled_with_shape, delimited_coupled,
};

/// Whether a C parameter-list signature tail opens a body block or ends with a semicolon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CSignatureTail {
    /// Emit ` {` after any trailing suffixes (function definitions).
    OpenBrace,
    /// Emit `;` after any trailing suffixes (forward declarations and function-pointer typedefs).
    Semicolon,
}

impl CSignatureTail {
    const fn as_str(self) -> &'static str {
        match self {
            Self::OpenBrace => " {",
            Self::Semicolon => ";",
        }
    }
}

/// Build a C parameter list (`()` when empty, or coupled one-per-line without
/// trailing commas when wrapped).
fn parameters(items: Vec<CodeBlock>) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal("()".to_owned())],
        };
    }
    delimited_coupled(
        LayoutDelimiters::symmetric("(", ")"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::Never,
        "",
        comma_separated(items),
    )
}

/// Build a C parameter list coupled with its suffixes and opening brace or
/// semicolon so the signature matches `clang-format`'s parameter and attribute
/// wrapping order:
///
/// - Without suffixes, the parameter list adopts the trailing ` {` or `;` and
///   breaks one-per-line when the signature overflows.
/// - With suffixes (such as `__attribute__((noreturn))`), emits the parameter
///   list followed by a structural indented-open suffix group so indentation is
///   resolved by the renderer at render time: everything stays flat when it
///   fits, the suffix wraps onto an indented continuation line when parameters
///   fit on line 1, and parameters wrap one-per-line with the suffix after `)`
///   when line 1 overflows.
pub(crate) fn parameters_with_tail(
    params: Vec<CodeBlock>,
    suffixes: &[String],
    tail: CSignatureTail,
) -> CodeBlock {
    let tail_str = tail.as_str();
    if suffixes.is_empty() {
        if params.is_empty() {
            return CodeBlock {
                nodes: vec![CodeNode::Literal(format!("(){tail_str}"))],
            };
        }
        let mut combined = parameters(params).nodes;
        combined.push(CodeNode::Literal(tail_str.to_owned()));
        let coupled = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
            .with_group_binding(GroupBinding::AdoptDirectChild);
        return CodeBlock {
            nodes: vec![CodeNode::Layout(coupled)],
        };
    }

    let suffix_with_tail = format!("{}{tail_str}", suffixes.join(" "));
    let mut nodes = parameters(params).nodes;
    nodes.extend(
        coupled_with_shape(
            LayoutDelimiters::asymmetric(" ", "", "", ""),
            LayoutBreakMode::Space,
            CoupledEdgeShape::IndentedOpen {
                broken_leading_prefix: String::new(),
            },
            vec![CodeNode::Literal(suffix_with_tail)],
        )
        .nodes,
    );
    CodeBlock { nodes }
}

#[cfg(test)]
mod tests {
    use crate::lang::c::C;

    use super::*;

    #[test]
    fn parameters_handle_empty_flat_and_wrapped_lists() {
        let c = C::new();
        let c_two = C::new().with_indent("  ");
        let c_tab = C::new().with_indent("\t");

        assert_eq!(
            parameters(Vec::new()).render_standalone(&c, 80).unwrap(),
            "()"
        );
        assert_eq!(
            parameters_with_tail(Vec::new(), &[], CSignatureTail::OpenBrace)
                .render_standalone(&c, 80)
                .unwrap(),
            "() {"
        );
        assert_eq!(
            parameters_with_tail(Vec::new(), &[], CSignatureTail::Semicolon)
                .render_standalone(&c, 80)
                .unwrap(),
            "();"
        );
        let empty_with_suffix = parameters_with_tail(
            Vec::new(),
            &["__attribute__((noreturn))".to_owned()],
            CSignatureTail::Semicolon,
        );
        assert_eq!(
            empty_with_suffix.render_standalone(&c, 20).unwrap(),
            "()\n    __attribute__((noreturn));"
        );
        assert_eq!(
            empty_with_suffix.render_standalone(&c_two, 20).unwrap(),
            "()\n  __attribute__((noreturn));"
        );
        assert_eq!(
            empty_with_suffix.render_standalone(&c_tab, 20).unwrap(),
            "()\n\t__attribute__((noreturn));"
        );
        assert_eq!(
            empty_with_suffix.render_standalone(&c, 80).unwrap(),
            "() __attribute__((noreturn));"
        );

        let params = vec![
            CodeBlock::of("const char* source_path", ()).unwrap(),
            CodeBlock::of("size_t byte_length", ()).unwrap(),
        ];
        let bare = parameters(params.clone());
        assert_eq!(
            bare.render_standalone(&c, 80).unwrap(),
            "(const char* source_path, size_t byte_length)"
        );
        assert_eq!(
            bare.render_standalone(&c, 30).unwrap(),
            "(\n    const char* source_path,\n    size_t byte_length\n)"
        );

        let with_brace = parameters_with_tail(params.clone(), &[], CSignatureTail::OpenBrace);
        assert_eq!(
            with_brace.render_standalone(&c, 46).unwrap(),
            "(\n    const char* source_path,\n    size_t byte_length\n) {"
        );
        assert_eq!(
            with_brace.render_standalone(&c, 47).unwrap(),
            "(const char* source_path, size_t byte_length) {"
        );

        let with_suffix = parameters_with_tail(
            params.clone(),
            &["__attribute__((noreturn))".to_owned()],
            CSignatureTail::Semicolon,
        );
        assert_eq!(
            with_suffix.render_standalone(&c, 80).unwrap(),
            "(const char* source_path, size_t byte_length) __attribute__((noreturn));"
        );
        assert_eq!(
            with_suffix.render_standalone(&c, 50).unwrap(),
            "(const char* source_path, size_t byte_length)\n    __attribute__((noreturn));"
        );
        assert_eq!(
            with_suffix.render_standalone(&c_two, 50).unwrap(),
            "(const char* source_path, size_t byte_length)\n  __attribute__((noreturn));"
        );
        assert_eq!(
            with_suffix.render_standalone(&c_tab, 50).unwrap(),
            "(const char* source_path, size_t byte_length)\n\t__attribute__((noreturn));"
        );
        assert_eq!(
            with_suffix.render_standalone(&c, 35).unwrap(),
            "(\n    const char* source_path,\n    size_t byte_length\n) __attribute__((noreturn));"
        );

        let def_with_suffix = parameters_with_tail(
            params,
            &["__attribute__((noreturn))".to_owned()],
            CSignatureTail::OpenBrace,
        );
        assert_eq!(
            def_with_suffix.render_standalone(&c_two, 50).unwrap(),
            "(const char* source_path, size_t byte_length)\n  __attribute__((noreturn)) {"
        );
    }
}
