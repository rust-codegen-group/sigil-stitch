//! JavaScript-owned structured layout construction.
//!
//! This module owns JavaScript parameter-list and initializer wrapping policies
//! while returning the shared [`CodeBlock`] carrier. The renderer interprets
//! the resulting grammar-neutral [`LayoutBlock`] capsules without inferring
//! JavaScript syntax from text.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::{CodeNode, LayoutBreakMode, TrailingCommaPolicy};
use crate::lang::layout::{
    ChoiceSuffixBreak, LayoutDelimiters, comma_separated, delimited_coupled,
    prefer_inner_choice_first_line,
};

/// Whether a JavaScript parameter list ends with a rest parameter (`...rest`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RestParameterTail {
    None,
    TrailingRest,
}

/// Build a JavaScript function, method, constructor, or setter parameter list.
///
/// ECMAScript forbids a trailing comma after a rest parameter (`...rest`), so
/// [`RestParameterTail::TrailingRest`] forces [`TrailingCommaPolicy::Never`].
pub(crate) fn parameters(items: Vec<CodeBlock>, rest: RestParameterTail) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal("()".to_owned())],
        };
    }
    let trailing_comma = match rest {
        RestParameterTail::TrailingRest => TrailingCommaPolicy::Never,
        RestParameterTail::None => TrailingCommaPolicy::IfBroken,
    };
    delimited_coupled(
        LayoutDelimiters::symmetric("(", ")"),
        LayoutBreakMode::Space,
        trailing_comma,
        ",",
        comma_separated(items),
    )
}

/// Build a `= initializer` clause for JavaScript class fields and static enum members.
pub(crate) fn field_initializer(init_block: CodeBlock) -> CodeBlock {
    if init_block.contains_opaque_multiline() {
        CodeBlock {
            nodes: vec![
                CodeNode::Literal(" = ".to_owned()),
                CodeNode::Nested(init_block),
            ],
        }
    } else {
        prefer_inner_choice_first_line(
            LayoutDelimiters::asymmetric(" = ", "", " =", ""),
            ChoiceSuffixBreak::SameLine,
            None,
            LayoutBreakMode::Space,
            vec![CodeNode::Nested(init_block)],
        )
    }
}

#[cfg(test)]
mod tests {
    use crate::code_block::VerbatimStrArg;
    use crate::lang::javascript::JavaScript;

    use super::*;

    #[test]
    fn parameters_handle_empty_ordinary_and_rest_lists() {
        let js = JavaScript::new();

        assert_eq!(
            parameters(vec![], RestParameterTail::None)
                .render_standalone(&js, 80)
                .unwrap(),
            "()"
        );

        let ordinary = parameters(
            vec![
                CodeBlock::of("veryLongFirstParam", ()).unwrap(),
                CodeBlock::of("veryLongSecondParam", ()).unwrap(),
            ],
            RestParameterTail::None,
        );
        assert_eq!(
            ordinary.render_standalone(&js, 80).unwrap(),
            "(veryLongFirstParam, veryLongSecondParam)"
        );
        assert_eq!(
            ordinary.render_standalone(&js, 25).unwrap(),
            "(\n  veryLongFirstParam,\n  veryLongSecondParam,\n)"
        );

        let rest = parameters(
            vec![
                CodeBlock::of("veryLongFirstParam", ()).unwrap(),
                CodeBlock::of("...veryLongRestParams", ()).unwrap(),
            ],
            RestParameterTail::TrailingRest,
        );
        assert_eq!(
            rest.render_standalone(&js, 80).unwrap(),
            "(veryLongFirstParam, ...veryLongRestParams)"
        );
        assert_eq!(
            rest.render_standalone(&js, 25).unwrap(),
            "(\n  veryLongFirstParam,\n  ...veryLongRestParams\n)"
        );
    }

    #[test]
    fn field_initializer_wraps_when_narrow_and_preserves_opaque_multiline_strings() {
        let js = JavaScript::new();

        let value = field_initializer(CodeBlock::of("getVeryLongDefaultValue()", ()).unwrap());
        assert_eq!(
            value.render_standalone(&js, 80).unwrap(),
            " = getVeryLongDefaultValue()"
        );
        assert_eq!(
            value.render_standalone(&js, 15).unwrap(),
            " =\n  getVeryLongDefaultValue()"
        );

        let opaque = CodeBlock::of("%V", (VerbatimStrArg("line1\nline2".to_owned()),)).unwrap();
        assert_eq!(
            field_initializer(opaque)
                .render_standalone(&js, 12)
                .unwrap(),
            " = `line1\nline2`"
        );
    }
}
