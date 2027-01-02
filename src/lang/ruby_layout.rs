//! Ruby-owned structured layout construction.
//!
//! This module owns Ruby method parameter-list layout policy while returning
//! the shared [`CodeBlock`] carrier. The renderer interprets the resulting
//! grammar-neutral [`LayoutBlock`] capsules without inferring Ruby syntax from
//! text.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::{LayoutBreakMode, TrailingCommaPolicy};
use crate::lang::layout::{LayoutDelimiters, comma_separated, delimited_coupled};

/// Build a Ruby method parameter list (`""` when empty, or `(a, b = 1, ...)`).
///
/// Matches `rubyfmt 0.14.1`: zero-parameter methods omit empty parentheses
/// (`def work`), and broken parameter lists never emit trailing commas.
pub(crate) fn parameters(items: Vec<CodeBlock>) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock { nodes: Vec::new() };
    }
    delimited_coupled(
        LayoutDelimiters::symmetric("(", ")"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::Never,
        "",
        comma_separated(items),
    )
}

#[cfg(test)]
mod tests {
    use crate::lang::ruby::Ruby;

    use super::*;

    #[test]
    fn parameters_omit_empty_parens_and_wrap_without_trailing_commas() {
        let ruby = Ruby::new();

        assert_eq!(
            parameters(Vec::new()).render_standalone(&ruby, 80).unwrap(),
            ""
        );

        let params = parameters(vec![
            CodeBlock::of("very_long_first_param", ()).unwrap(),
            CodeBlock::of("very_long_second_param = default_value", ()).unwrap(),
        ]);
        assert_eq!(
            params.render_standalone(&ruby, 80).unwrap(),
            "(very_long_first_param, very_long_second_param = default_value)"
        );
        assert_eq!(
            params.render_standalone(&ruby, 40).unwrap(),
            "(\n  very_long_first_param,\n  very_long_second_param = default_value\n)"
        );

        let four_spaces = Ruby::new().with_indent("    ");
        assert_eq!(
            params.render_standalone(&four_spaces, 40).unwrap(),
            "(\n    very_long_first_param,\n    very_long_second_param = default_value\n)"
        );
    }
}
