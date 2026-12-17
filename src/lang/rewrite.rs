use crate::code_node::CodeNode;

/// Recursively apply a rewrite function to all node vectors in the tree.
///
/// Visits the given `nodes` first, then recurses into any `Nested(CodeBlock)`
/// or `Sequence(Vec<CodeNode>)` children.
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
