use crate::code_node::CodeNode;

/// Recursively apply a rewrite function to all node vectors in the tree.
///
/// Visits the given `nodes` first, then recurses in preorder into any
/// `Nested(CodeBlock)`, `Layout`, or `Sequence(Vec<CodeNode>)` children.
pub fn walk_nodes_mut(nodes: &mut Vec<CodeNode>, f: &dyn Fn(&mut Vec<CodeNode>)) {
    f(nodes);
    for node in nodes.iter_mut() {
        match node {
            CodeNode::Nested(block) => walk_nodes_mut(&mut block.nodes, f),
            CodeNode::Layout(layout) => walk_nodes_mut(layout.nodes_mut(), f),
            CodeNode::Sequence(children) => walk_nodes_mut(children, f),
            _ => {}
        }
    }
}

/// Recursively apply a fallible rewrite function to all node vectors in the
/// tree.
///
/// Visits the given `nodes` first, then recurses in preorder into any
/// `Nested(CodeBlock)`, `Layout`, or `Sequence(Vec<CodeNode>)` children,
/// short-circuiting on the first error.
pub fn try_walk_nodes_mut<E, F>(nodes: &mut Vec<CodeNode>, mut f: F) -> Result<(), E>
where
    F: FnMut(&mut Vec<CodeNode>) -> Result<(), E>,
{
    try_walk_nodes_mut_inner(nodes, &mut f)
}

fn try_walk_nodes_mut_inner<E, F>(nodes: &mut Vec<CodeNode>, f: &mut F) -> Result<(), E>
where
    F: FnMut(&mut Vec<CodeNode>) -> Result<(), E>,
{
    f(nodes)?;
    for node in nodes.iter_mut() {
        match node {
            CodeNode::Nested(block) => try_walk_nodes_mut_inner(&mut block.nodes, f)?,
            CodeNode::Layout(layout) => try_walk_nodes_mut_inner(layout.nodes_mut(), f)?,
            CodeNode::Sequence(children) => try_walk_nodes_mut_inner(children, f)?,
            _ => {}
        }
    }
    Ok(())
}

/// Returns true for structural statement or block delimiters that reset
/// cross-node literal lexer state in source-text rewriters.
#[expect(deprecated, reason = "0.6.8 block-node compatibility bridge")]
pub(crate) fn is_statement_or_block_boundary(node: &CodeNode) -> bool {
    matches!(
        node,
        CodeNode::StatementBegin
            | CodeNode::StatementEnd
            | CodeNode::BlockOpen(_)
            | CodeNode::BlockOpenIntent { .. }
            | CodeNode::BlockClose(_)
            | CodeNode::BlockCloseIntent { .. }
            | CodeNode::BranchClose(_)
            | CodeNode::BranchCloseIntent { .. }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code_block::CodeBlock;
    use crate::code_node::BlockIntent;
    use crate::lang::CodeLang;
    use crate::lang::cpp::Cpp;
    use crate::lang::go::Go;
    use crate::lang::haskell::Haskell;
    use crate::lang::lua::Lua;

    fn sample_tree() -> Vec<CodeNode> {
        let nested_in_sequence = CodeNode::Nested(CodeBlock {
            nodes: vec![CodeNode::Literal("layout_seq_nested".to_string())],
        });
        let layout_block = CodeBlock::__sigil_layout(
            CodeBlock {
                nodes: vec![
                    CodeNode::Literal("layout".to_string()),
                    CodeNode::Sequence(vec![
                        CodeNode::Literal("layout_seq".to_string()),
                        nested_in_sequence,
                    ]),
                ],
            },
            true,
            false,
            "(",
            ")",
            "(",
            ")",
        );
        let mut nodes = vec![
            CodeNode::Literal("root".to_string()),
            CodeNode::Nested(CodeBlock {
                nodes: vec![
                    CodeNode::Literal("nested".to_string()),
                    CodeNode::Nested(CodeBlock {
                        nodes: vec![CodeNode::Literal("deep".to_string())],
                    }),
                ],
            }),
        ];
        nodes.extend(layout_block.nodes);
        nodes.push(CodeNode::Sequence(vec![CodeNode::Literal(
            "sequence".to_string(),
        )]));
        nodes.push(CodeNode::Nested(CodeBlock {
            nodes: vec![CodeNode::Literal("after".to_string())],
        }));
        nodes
    }

    fn first_literal(nodes: &[CodeNode]) -> String {
        nodes
            .iter()
            .find_map(|node| match node {
                CodeNode::Literal(text) => Some(text.clone()),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn try_walk_nodes_mut_visits_all_container_kinds_in_preorder() {
        let mut nodes = sample_tree();
        let mut visited = Vec::new();

        try_walk_nodes_mut::<(), _>(&mut nodes, |slice| {
            visited.push(first_literal(slice));
            for node in slice {
                if let CodeNode::Literal(text) = node {
                    text.push('!');
                }
            }
            Ok(())
        })
        .unwrap();

        assert_eq!(
            visited,
            [
                "root",
                "nested",
                "deep",
                "layout",
                "layout_seq",
                "layout_seq_nested",
                "sequence",
                "after"
            ]
        );

        let mut after_mutation = Vec::new();
        try_walk_nodes_mut::<(), _>(&mut nodes, |slice| {
            after_mutation.push(first_literal(slice));
            Ok(())
        })
        .unwrap();
        assert_eq!(
            after_mutation,
            [
                "root!",
                "nested!",
                "deep!",
                "layout!",
                "layout_seq!",
                "layout_seq_nested!",
                "sequence!",
                "after!"
            ]
        );
    }

    #[test]
    fn try_walk_nodes_mut_matches_walk_nodes_mut_including_preorder_child_insertion() {
        let mut infallible_nodes = sample_tree();
        let mut fallible_nodes = sample_tree();
        let infallible_visits = std::cell::RefCell::new(Vec::new());
        let mut fallible_visits = Vec::new();

        walk_nodes_mut(&mut infallible_nodes, &|slice| {
            let label = first_literal(slice);
            infallible_visits.borrow_mut().push(label.clone());
            if label == "layout_seq" {
                slice.push(CodeNode::Nested(CodeBlock {
                    nodes: vec![CodeNode::Literal("inserted".to_string())],
                }));
            }
            for node in slice {
                if let CodeNode::Literal(text) = node {
                    text.push('*');
                }
            }
        });

        try_walk_nodes_mut::<(), _>(&mut fallible_nodes, |slice| {
            let label = first_literal(slice);
            fallible_visits.push(label.clone());
            if label == "layout_seq" {
                slice.push(CodeNode::Nested(CodeBlock {
                    nodes: vec![CodeNode::Literal("inserted".to_string())],
                }));
            }
            for node in slice {
                if let CodeNode::Literal(text) = node {
                    text.push('*');
                }
            }
            Ok(())
        })
        .unwrap();

        assert_eq!(fallible_visits, *infallible_visits.borrow());
        assert!(fallible_visits.iter().any(|label| label == "inserted"));
        assert_eq!(
            serde_json::to_value(&fallible_nodes).unwrap(),
            serde_json::to_value(&infallible_nodes).unwrap()
        );
    }

    #[test]
    fn try_walk_nodes_mut_short_circuits_on_first_error() {
        for (target, expected_visited) in [
            ("root", vec!["root"]),
            ("nested", vec!["root", "nested"]),
            ("deep", vec!["root", "nested", "deep"]),
            ("layout", vec!["root", "nested", "deep", "layout"]),
            (
                "layout_seq",
                vec!["root", "nested", "deep", "layout", "layout_seq"],
            ),
            (
                "layout_seq_nested",
                vec![
                    "root",
                    "nested",
                    "deep",
                    "layout",
                    "layout_seq",
                    "layout_seq_nested",
                ],
            ),
            (
                "sequence",
                vec![
                    "root",
                    "nested",
                    "deep",
                    "layout",
                    "layout_seq",
                    "layout_seq_nested",
                    "sequence",
                ],
            ),
        ] {
            let mut nodes = sample_tree();
            let mut visited = Vec::new();

            let err = try_walk_nodes_mut(&mut nodes, |slice| {
                let label = first_literal(slice);
                visited.push(label.clone());
                if label == target { Err(label) } else { Ok(()) }
            })
            .unwrap_err();

            assert_eq!(err, target);
            assert_eq!(visited, expected_visited);
        }
    }

    #[test]
    fn builtin_adapters_apply_same_rewrites_via_try_and_legacy_hooks() {
        let assert_same_render = |lang: &dyn CodeLang, input: CodeBlock, expected: &str| {
            let before = serde_json::to_value(&input).unwrap();

            let mut checked_block = input.clone();
            lang.try_rewrite_nodes(&mut checked_block.nodes).unwrap();
            let after_checked = serde_json::to_value(&checked_block).unwrap();

            let mut legacy_block = input.clone();
            #[expect(deprecated, reason = "verify 0.6.8 direct rewrite_nodes shim")]
            lang.rewrite_nodes(&mut legacy_block.nodes);
            let after_legacy = serde_json::to_value(&legacy_block).unwrap();

            assert_ne!(after_checked, before, "try_rewrite_nodes must mutate input");
            assert_eq!(
                after_legacy, after_checked,
                "legacy rewrite_nodes shim must match try_rewrite_nodes"
            );
            assert_eq!(input.render_standalone(lang, 80).unwrap(), expected);
        };

        // Go: IIFE close fusion + channel receive operator.
        let mut go_builder = CodeBlock::builder();
        go_builder.begin_control_flow_with_intent(BlockIntent::Function, "func()", ());
        go_builder.add_statement("v := <- ch", ());
        go_builder.end_control_flow();
        go_builder.add_statement("()", ());
        assert_same_render(
            &Go::new(),
            go_builder.build().unwrap(),
            "func() {\n\tv := <-ch\n}()\n",
        );

        // C++: lambda body close appends semicolon.
        let mut cpp_builder = CodeBlock::builder();
        cpp_builder.begin_control_flow_with_intent(BlockIntent::Lambda, "auto f = []()", ());
        cpp_builder.add_statement("return 1", ());
        cpp_builder.end_control_flow();
        assert_same_render(
            &Cpp::new(),
            cpp_builder.build().unwrap(),
            "auto f = []() {\n    return 1;\n};\n",
        );

        // Haskell: `$` application spacing.
        let haskell_block = CodeBlock::of("f $x", ()).unwrap();
        assert_same_render(&Haskell::new(), haskell_block, "f $ x");

        // Lua: method call colon spacing.
        let lua_block = CodeBlock::of("obj: foo()", ()).unwrap();
        assert_same_render(&Lua::new(), lua_block, "obj:foo()");
    }
}
