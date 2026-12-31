//! Go-owned structured layout construction.
//!
//! This module owns Go delimiter, trailing-comma, type-parameter, signature,
//! callable, and tabular struct-field policies while returning the shared
//! [`CodeBlock`] carrier. The renderer interprets the resulting grammar-neutral
//! [`LayoutBlock`] capsules without inferring Go syntax from text.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::{
    CodeNode, GroupBinding, LayoutBlock, LayoutBreakMode, TabColumnKind, TabRowMode,
    TrailingCommaPolicy,
};
use crate::lang::layout::{
    LayoutDelimiters, comma_separated, delimited_coupled, tab_column, tab_row,
};
use crate::spec::where_spec::{GenericParamView, WhereConstraint};
use crate::type_name::TypeName;

/// Declaration position of a Go generic type parameter list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GoTypeParamContext {
    /// `type Box[T ...]` (struct, newtype): a single pointer constraint
    /// requires a trailing comma both inline and wrapped so Go 1.18+ does not
    /// parse `[T *int]` as an array-length expression.
    TypeDecl,
    /// `func F[T ...]`: a single pointer constraint takes no inline trailing comma.
    FuncDecl,
}

/// Whether a Go parameter/return signature tail opens a body block (` {`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GoSignatureTail {
    /// Emit ` {` after any return list (concrete functions and methods).
    OpenBrace,
    /// Emit no trailing brace (interface methods and callable function types).
    None,
}

/// Return whether `bound` lowers to a leading-`*` pointer constraint.
fn is_pointer_constraint(bound: &TypeName) -> bool {
    matches!(bound, TypeName::Pointer(_) | TypeName::Optional(_))
        || matches!(bound, TypeName::Raw(raw) if raw.trim_start().starts_with('*'))
}

/// Build a Go generic type argument list (`[T]` or `[K, V]`).
///
/// Single-argument instantiations stay attached to `[` and `]` because `gofmt`
/// collapses `Box[\n\tT,\n]` back to `Box[T]` (including compound inner types
/// like `Box[Map[...]]`). Multi-argument instantiations break coupled with an
/// `IfBroken` trailing comma.
pub(crate) fn type_arguments(items: Vec<CodeBlock>) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal("[]".to_owned())],
        };
    }
    if items.len() == 1 {
        let single = items.into_iter().next().expect("single item exists");
        let mut nodes = Vec::with_capacity(single.nodes.len() + 2);
        nodes.push(CodeNode::Literal("[".to_owned()));
        nodes.extend(single.nodes);
        nodes.push(CodeNode::Literal("]".to_owned()));
        return CodeBlock { nodes };
    }
    delimited_coupled(
        LayoutDelimiters::symmetric("[", "]"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        comma_separated(items),
    )
}

/// Build a single Go type parameter (`T any`, `T Bound`, or multi-bound
/// `T interface {\n\tFirst\n\tSecond\n}`).
///
/// Multiple bounds always break onto separate lines inside `interface { ... }`
/// using coupled conditional indentation, matching `gofmt`.
fn type_parameter(name: CodeBlock, bounds: Vec<CodeBlock>) -> CodeBlock {
    let mut nodes = name.nodes;
    match bounds.len() {
        0 => {
            nodes.push(CodeNode::Literal(" any".to_owned()));
        }
        1 => {
            nodes.push(CodeNode::Literal(" ".to_owned()));
            nodes.extend(
                bounds
                    .into_iter()
                    .next()
                    .expect("single bound exists")
                    .nodes,
            );
        }
        _ => {
            nodes.push(CodeNode::Literal(" ".to_owned()));
            let mut body = Vec::new();
            for (index, bound) in bounds.into_iter().enumerate() {
                if index > 0 {
                    body.push(CodeNode::SoftBreak);
                }
                body.extend(bound.nodes);
            }
            let interface_block = LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "interface {",
                "}",
                "interface {",
                "}",
                body,
            )
            .with_coupled_edges()
            .with_force_break(true);
            nodes.push(CodeNode::Layout(interface_block));
        }
    }
    CodeBlock { nodes }
}

/// Build a non-empty Go generic type parameter list (`[T any, U comparable]`).
fn type_parameters(
    params: Vec<CodeBlock>,
    context: GoTypeParamContext,
    single_pointer_bound: bool,
) -> CodeBlock {
    if context == GoTypeParamContext::TypeDecl && params.len() == 1 && single_pointer_bound {
        let mut nodes = params
            .into_iter()
            .next()
            .expect("single param exists")
            .nodes;
        nodes.push(CodeNode::Literal(",".to_owned()));
        return delimited_coupled(
            LayoutDelimiters::symmetric("[", "]"),
            LayoutBreakMode::Space,
            TrailingCommaPolicy::Never,
            "",
            nodes,
        );
    }
    delimited_coupled(
        LayoutDelimiters::symmetric("[", "]"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        comma_separated(params),
    )
}

/// Lower declared Go generic parameters and attached `where` constraints into a
/// structured `[...]` type parameter list.
pub(crate) fn lower_type_parameters(
    params: &[GenericParamView<'_>],
    where_constraints: &[WhereConstraint],
    context: GoTypeParamContext,
) -> CodeBlock {
    if params.is_empty() {
        return CodeBlock { nodes: Vec::new() };
    }
    let mut single_pointer_bound = false;
    let mut param_blocks = Vec::with_capacity(params.len());
    for (index, parameter) in params.iter().enumerate() {
        let mut bounds: Vec<&TypeName> = parameter.bounds().iter().collect();
        for bound in where_constraints
            .iter()
            .filter(|constraint| constraint.parameter_subject_name() == Some(parameter.name()))
            .flat_map(WhereConstraint::bounds)
        {
            if !bounds.contains(&bound) {
                bounds.push(bound);
            }
        }
        if index == 0 && params.len() == 1 && bounds.len() == 1 {
            single_pointer_bound = is_pointer_constraint(bounds[0]);
        }
        let name = CodeBlock {
            nodes: vec![CodeNode::Literal(parameter.name().to_owned())],
        };
        let bound_blocks = bounds
            .into_iter()
            .map(|bound| CodeBlock {
                nodes: vec![CodeNode::TypeRef(bound.clone())],
            })
            .collect();
        param_blocks.push(type_parameter(name, bound_blocks));
    }
    type_parameters(param_blocks, context, single_pointer_bound)
}

/// Build a non-empty Go parameter list (`(a int, b string)`).
fn parameters(items: Vec<CodeBlock>) -> CodeBlock {
    delimited_coupled(
        LayoutDelimiters::symmetric("(", ")"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        comma_separated(items),
    )
}

/// Build a Go return-type list (`""`, `" T"`, or `" (T, error)"`).
fn return_list(returns: Vec<CodeBlock>) -> CodeBlock {
    match returns.len() {
        0 => CodeBlock { nodes: Vec::new() },
        1 => {
            let single = returns.into_iter().next().expect("single return exists");
            let mut nodes = Vec::with_capacity(single.nodes.len() + 1);
            nodes.push(CodeNode::Literal(" ".to_owned()));
            nodes.extend(single.nodes);
            CodeBlock { nodes }
        }
        _ => {
            let mut nodes = vec![CodeNode::Literal(" ".to_owned())];
            nodes.extend(
                delimited_coupled(
                    LayoutDelimiters::symmetric("(", ")"),
                    LayoutBreakMode::Space,
                    TrailingCommaPolicy::IfBroken,
                    ",",
                    comma_separated(returns),
                )
                .nodes,
            );
            CodeBlock { nodes }
        }
    }
}

/// Build a Go parameter list coupled with its suffixes, return list, and
/// optional opening brace so the parameter list wraps first when the full
/// signature line overflows.
pub(crate) fn parameters_with_tail(
    params: Vec<CodeBlock>,
    suffixes: &[String],
    returns: Vec<CodeBlock>,
    tail: GoSignatureTail,
) -> CodeBlock {
    let mut tail_nodes = Vec::new();
    for suffix in suffixes {
        tail_nodes.push(CodeNode::Literal(format!(" {suffix}")));
    }
    tail_nodes.extend(return_list(returns).nodes);
    if tail == GoSignatureTail::OpenBrace {
        tail_nodes.push(CodeNode::Literal(" {".to_owned()));
    }

    if params.is_empty() {
        let mut nodes = Vec::with_capacity(tail_nodes.len() + 1);
        nodes.push(CodeNode::Literal("()".to_owned()));
        nodes.extend(tail_nodes);
        return CodeBlock { nodes };
    }

    let params_group = parameters(params);
    if tail_nodes.is_empty() {
        return params_group;
    }

    let mut combined = params_group.nodes;
    combined.extend(tail_nodes);
    let coupled = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
        .with_group_binding(GroupBinding::AdoptDirectChild);
    CodeBlock {
        nodes: vec![CodeNode::Layout(coupled)],
    }
}

/// Build a Go callable function type (`func(A, B) (R, error)`).
pub(crate) fn callable(params: Vec<CodeBlock>, returns: Vec<CodeBlock>) -> CodeBlock {
    let mut nodes = vec![CodeNode::Literal("func".to_owned())];
    nodes.extend(parameters_with_tail(params, &[], returns, GoSignatureTail::None).nodes);
    CodeBlock { nodes }
}

/// Build a Go struct field with `FlushAfterMultiline` tabular alignment across
/// field name, type, and optional struct tag.
pub(crate) fn struct_field(name: String, field_type: TypeName, tag: Option<&str>) -> CodeBlock {
    let mut row_nodes = Vec::with_capacity(if tag.is_some() { 5 } else { 3 });
    row_nodes.push(CodeNode::Literal(name));
    row_nodes.extend(tab_column(TabColumnKind::Space).nodes);
    row_nodes.push(CodeNode::TypeRef(field_type));
    if let Some(tag) = tag {
        row_nodes.extend(tab_column(TabColumnKind::Space).nodes);
        row_nodes.push(CodeNode::Literal(format!("`{tag}`")));
    }

    let mut nodes = tab_row(TabRowMode::FlushAfterMultiline, row_nodes).nodes;
    nodes.push(CodeNode::Newline);
    CodeBlock { nodes }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_type_arguments_renders_empty_brackets() {
        let block = type_arguments(Vec::new());
        assert!(matches!(
            block.nodes.as_slice(),
            [CodeNode::Literal(text)] if text == "[]"
        ));
    }
}
