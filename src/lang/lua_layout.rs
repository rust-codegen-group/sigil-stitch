//! Lua-owned structured layout construction.
//!
//! This module owns Lua parameter-list, single-table hugging call, and
//! width-aware `require` import layout policies while returning the shared
//! [`CodeBlock`] carrier. The renderer interprets the resulting
//! grammar-neutral [`LayoutBlock`] capsules without inferring Lua syntax from
//! text.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::{
    CandidateEdgeWrap, CodeNode, FallbackTemplate, LayoutBreakMode, LayoutForceBreak,
    LeadingCandidateFit, LeadingCandidateTemplate, TrailingCommaPolicy,
};
use crate::lang::layout::{
    AttachedRhsPrefix, LayoutDelimiters, attached_rhs, comma_separated, delimited_coupled,
    ordered_choice,
};

/// Build a Lua function parameter list (`(a, b, ...)`).
///
/// Lua forbids trailing commas in parameter lists, so broken lists emit
/// [`TrailingCommaPolicy::Never`].
pub(crate) fn parameters(items: Vec<CodeBlock>) -> CodeBlock {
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

/// Build a single-table Lua call layout (`create_client({ ... })`).
///
/// Keeps `(` and `)` hugged directly to the inner table — matching StyLua's
/// unconditional single-table hugging — so overflowing calls expand the inner
/// table inside `({ ... })` without ever dropping `{` to a new line or adding
/// a call trailing comma.
pub(crate) fn hugging_call(children: CodeBlock) -> CodeBlock {
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::Flat,
            prefix: "(".to_owned(),
            suffix: ")".to_owned(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }],
        FallbackTemplate {
            prefix: "(".to_owned(),
            suffix: ")".to_owned(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        },
        children.nodes,
    )
}

/// Build a structured Lua `require("module")` or `local alias = require("module")`
/// import statement matching StyLua's four-tier assignment and call wrapping.
pub(crate) fn import_statement(alias: Option<&str>, module: &str) -> CodeBlock {
    let require_args = delimited_coupled(
        LayoutDelimiters::symmetric("(", ")"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::Never,
        "",
        vec![CodeNode::StringLit(module.to_owned())],
    );
    let mut require_nodes = Vec::with_capacity(require_args.nodes.len() + 1);
    require_nodes.push(CodeNode::Literal("require".to_owned()));
    require_nodes.extend(require_args.nodes);
    let require_call = CodeBlock {
        nodes: require_nodes,
    };

    match alias {
        Some(name) => {
            let rhs = attached_rhs(AttachedRhsPrefix::Equals, require_call);
            let mut nodes = Vec::with_capacity(rhs.nodes.len() + 1);
            nodes.push(CodeNode::Literal(format!("local {name}")));
            nodes.extend(rhs.nodes);
            CodeBlock { nodes }
        }
        None => require_call,
    }
}

#[cfg(test)]
mod tests {
    use crate::lang::lua::Lua;

    use super::*;

    #[test]
    fn parameters_handle_empty_flat_and_broken_without_trailing_commas() {
        let lua = Lua::new();

        assert_eq!(
            parameters(Vec::new()).render_standalone(&lua, 80).unwrap(),
            "()"
        );

        let params = parameters(vec![
            CodeBlock::of("very_long_first_param", ()).unwrap(),
            CodeBlock::of("very_long_second_param", ()).unwrap(),
        ]);
        assert_eq!(
            params.render_standalone(&lua, 80).unwrap(),
            "(very_long_first_param, very_long_second_param)"
        );
        assert_eq!(
            params.render_standalone(&lua, 28).unwrap(),
            "(\n  very_long_first_param,\n  very_long_second_param\n)"
        );

        let four_spaces = Lua {
            indent: "    ".to_owned(),
            ..Lua::default()
        };
        assert_eq!(
            params.render_standalone(&four_spaces, 28).unwrap(),
            "(\n    very_long_first_param,\n    very_long_second_param\n)"
        );
    }

    #[test]
    fn hugging_call_always_hugs_inner_table_even_when_callee_exceeds_width() {
        let lua = Lua::new();
        let table = delimited_coupled(
            LayoutDelimiters::asymmetric("{ ", " }", "{", "}"),
            LayoutBreakMode::Space,
            TrailingCommaPolicy::IfBroken,
            ",",
            comma_separated(vec![
                CodeBlock::of("host = \"localhost\"", ()).unwrap(),
                CodeBlock::of("port = 8080", ()).unwrap(),
            ]),
        );

        let short_callee =
            CodeBlock::of("create_client%L", (hugging_call(table.clone()),)).unwrap();
        assert_eq!(
            short_callee.render_standalone(&lua, 80).unwrap(),
            "create_client({ host = \"localhost\", port = 8080 })"
        );
        assert_eq!(
            short_callee.render_standalone(&lua, 49).unwrap(),
            "create_client({\n  host = \"localhost\",\n  port = 8080,\n})"
        );
        assert_eq!(
            short_callee.render_standalone(&lua, 40).unwrap(),
            "create_client({\n  host = \"localhost\",\n  port = 8080,\n})"
        );

        let long_callee = CodeBlock::of(
            "very_long_function_name_exceeding_forty_cols%L",
            (hugging_call(table),),
        )
        .unwrap();
        assert_eq!(
            long_callee.render_standalone(&lua, 40).unwrap(),
            "very_long_function_name_exceeding_forty_cols({\n  host = \"localhost\",\n  port = 8080,\n})"
        );
    }

    #[test]
    fn import_statement_wraps_and_escapes_module_strings() {
        let lua = Lua::new();

        assert_eq!(
            import_statement(Some("json"), "dkjson")
                .render_standalone(&lua, 40)
                .unwrap(),
            "local json = require(\"dkjson\")"
        );
        assert_eq!(
            import_statement(Some("escaped"), "a\"b\\c")
                .render_standalone(&lua, 80)
                .unwrap(),
            "local escaped = require(\"a\\\"b\\\\c\")"
        );
        assert_eq!(
            import_statement(Some("config"), "very/long/config/path")
                .render_standalone(&lua, 40)
                .unwrap(),
            "local config =\n  require(\"very/long/config/path\")"
        );
        assert_eq!(
            import_statement(Some("very_long_config"), "very/long/config/module/path")
                .render_standalone(&lua, 40)
                .unwrap(),
            "local very_long_config = require(\n  \"very/long/config/module/path\"\n)"
        );
        assert_eq!(
            import_statement(
                Some("very_long_alias_that_exceeds_forty"),
                "very/long/config/module/path",
            )
            .render_standalone(&lua, 40)
            .unwrap(),
            "local very_long_alias_that_exceeds_forty =\n  require(\n    \"very/long/config/module/path\"\n  )"
        );
        assert_eq!(
            import_statement(None, "very/long/side/effect/module/path")
                .render_standalone(&lua, 40)
                .unwrap(),
            "require(\n  \"very/long/side/effect/module/path\"\n)"
        );
    }
}
