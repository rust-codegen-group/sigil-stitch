//! Dart-owned structured layout construction.
//!
//! This module owns Dart's tall-style layout matching `dart format` (Dart SDK
//! `3.14.5`, `dart_style 3.1.14`): coupled `(...)`, `[...]`, and `{...}` lists
//! with `IfBroken` trailing commas, coupled `<...>` type argument and type
//! parameter lists with zero trailing commas, single-line and multiline
//! `enum` bodies, `+2x` continuation indents for `extends`/`implements`/
//! `= rhs`/`=> rhs`/type-parameter bounds, `+0x` type-to-name breaks on
//! fields, functions, and callables, `+1x` cascade and constructor-delegation
//! layouts, mixed positional + named/optional parameter lists, and empty `{}`
//! bodies while returning the shared [`CodeBlock`] carrier.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::{
    CandidateEdgeWrap, CodeNode, FallbackTemplate, GroupBinding, LayoutBlock, LayoutBreakMode,
    LayoutForceBreak, LayoutRecipe, LeadingCandidateFit, LeadingCandidateTemplate,
    TrailingCommaPolicy,
};
use crate::lang::layout::{LayoutDelimiters, comma_separated, delimited_coupled, ordered_choice};
use crate::type_name::TypeName;

/// Whether a Dart declaration body contains members/statements or is empty (`{}`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BodyEmptiness {
    Empty,
    NonEmpty,
}

/// Operator introducing an attached Dart right-hand side (`=` or `=>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AttachedRhsOp {
    Equals,
    Arrow,
}

impl AttachedRhsOp {
    const fn flat_prefix(self) -> &'static str {
        match self {
            Self::Equals => " = ",
            Self::Arrow => " => ",
        }
    }

    const fn broken_prefix(self) -> &'static str {
        match self {
            Self::Equals => " =",
            Self::Arrow => " =>",
        }
    }
}

/// Whether an attached Dart RHS prefers keeping its opening delimiter on line 1
/// (`BlockLike`: calls/collections/records on `=`, collections on `=>`) before
/// breaking after the operator, or prefers breaking after the operator first
/// (`Standard`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RhsWrapStyle {
    Standard,
    BlockLike,
}

/// Structured inputs for [`type_declaration_header`].
pub(crate) struct TypeHeaderParts {
    pub(crate) prefix: String,
    pub(crate) type_params: Vec<CodeBlock>,
    pub(crate) extends: Option<TypeName>,
    pub(crate) implements: Vec<TypeName>,
    pub(crate) emptiness: BodyEmptiness,
}

/// Structured inputs for [`function_signature`].
pub(crate) struct FunctionSignatureParts<'a> {
    pub(crate) is_static: bool,
    pub(crate) return_type: Option<TypeName>,
    pub(crate) name: &'a str,
    pub(crate) type_params: Vec<CodeBlock>,
    pub(crate) params: Vec<CodeBlock>,
    pub(crate) suffixes: &'a [String],
    pub(crate) delegation: Option<CodeBlock>,
    pub(crate) is_async: bool,
    pub(crate) terminator: &'a str,
}

fn group_for_cascade(block: CodeBlock) -> CodeBlock {
    CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::consistent(
            LayoutBreakMode::Space,
            "",
            "",
            "",
            "",
            block.nodes,
        ))],
    }
}

fn cascade_break_to_sibling(first: CodeBlock, second: CodeBlock) -> CodeBlock {
    let mut combined = first.nodes;
    combined.extend(second.nodes);
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
        .with_group_binding(GroupBinding::CascadeBreakToTail);
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

fn cascade_indent_to_tail(first: CodeBlock, tail: Vec<CodeNode>, extra_indent: usize) -> CodeBlock {
    let mut combined = first.nodes;
    combined.extend(tail);
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
        .with_group_binding(GroupBinding::CascadeIndentToTail { extra_indent });
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

fn three_tier_prefixed(
    flat_prefix: &str,
    broken_prefix: &str,
    flat_suffix: &str,
    broken_suffix: &str,
    extra_indent: usize,
    nodes: Vec<CodeNode>,
) -> CodeBlock {
    let broken_wrap = CandidateEdgeWrap::HardLineIndented {
        extra_indent,
        break_before_suffix: false,
    };
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Flat,
                prefix: flat_prefix.to_owned(),
                suffix: flat_suffix.to_owned(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: broken_prefix.to_owned(),
                suffix: broken_suffix.to_owned(),
                edge_wrap: broken_wrap,
                trailing_separator: None,
            },
        ],
        FallbackTemplate {
            prefix: broken_prefix.to_owned(),
            suffix: broken_suffix.to_owned(),
            edge_wrap: broken_wrap,
            trailing_separator: None,
        },
        nodes,
    )
}

/// Build a Dart `<...>` generic type argument list (`List<T>`, `Map<K, V>`,
/// `Base<A, B>`) with zero trailing commas.
pub(crate) fn type_arguments(items: Vec<CodeBlock>) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal("<>".to_owned())],
        };
    }
    delimited_coupled(
        LayoutDelimiters::symmetric("<", ">"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::Never,
        "",
        comma_separated(items),
    )
}

/// Build a single-element Dart record/tuple type (`(T,)`), retaining its
/// required trailing comma on both flat and broken paths.
fn single_tuple(inner: CodeBlock) -> CodeBlock {
    let mut nodes = inner.nodes;
    nodes.push(CodeNode::Literal(",".to_owned()));
    delimited_coupled(
        LayoutDelimiters::symmetric("(", ")"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::Never,
        "",
        nodes,
    )
}

/// Build a Dart record/tuple type (`()`, `(T,)`, `(A, B)`).
pub(crate) fn tuple(items: Vec<CodeBlock>) -> CodeBlock {
    match <[CodeBlock; 1]>::try_from(items) {
        Ok([single]) => single_tuple(single),
        Err(items) if items.is_empty() => CodeBlock {
            nodes: vec![CodeNode::Literal("()".to_owned())],
        },
        Err(items) => delimited_coupled(
            LayoutDelimiters::symmetric("(", ")"),
            LayoutBreakMode::Space,
            TrailingCommaPolicy::IfBroken,
            ",",
            comma_separated(items),
        ),
    }
}

/// Build a Dart `Ret Function(A, B)` callable type, keeping `Ret Function(` on
/// one line when possible while breaking at `+0x` before `Function` whenever
/// `Ret` itself wraps or `Ret Function(` overflows.
pub(crate) fn callable(return_block: CodeBlock, params: Vec<CodeBlock>) -> CodeBlock {
    let mut fn_nodes = vec![CodeNode::Literal("Function".to_owned())];
    fn_nodes.extend(parameters(params).nodes);
    type_and_tail(return_block, CodeBlock { nodes: fn_nodes })
}

/// Build one Dart declaration type parameter (`T` or `T extends Bound`),
/// wrapping `extends Bound` at `+2x` indent when `name` is long enough for the
/// break to save horizontal columns (matching `dart format` 3.14.5).
pub(crate) fn type_parameter(name: &str, bound: Option<&TypeName>) -> CodeBlock {
    let Some(bound) = bound else {
        return CodeBlock {
            nodes: vec![CodeNode::Literal(name.to_owned())],
        };
    };
    // With Dart's 2-space indent, breaking before `extends` at `+2x` (+4 cols)
    // only reduces line length when `name` is at least 4 columns wide; shorter
    // names such as `T` or `Key` stay attached and let `bound` wrap internally.
    if name.len() < 4 {
        return CodeBlock {
            nodes: vec![
                CodeNode::Literal(format!("{name} extends ")),
                CodeNode::TypeRef(bound.clone()),
            ],
        };
    }
    let broken_wrap = CandidateEdgeWrap::HardLineIndented {
        extra_indent: 2,
        break_before_suffix: false,
    };
    let bound_choice = ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Flat,
                prefix: " ".to_owned(),
                suffix: String::new(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AdaptiveFirstLine {
                    flat_body_soft_breaks: false,
                },
                prefix: " ".to_owned(),
                suffix: String::new(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: String::new(),
                suffix: String::new(),
                edge_wrap: broken_wrap,
                trailing_separator: None,
            },
        ],
        FallbackTemplate {
            prefix: String::new(),
            suffix: String::new(),
            edge_wrap: broken_wrap,
            trailing_separator: None,
        },
        vec![
            CodeNode::Literal("extends ".to_owned()),
            CodeNode::TypeRef(bound.clone()),
        ],
    );
    let mut nodes = vec![CodeNode::Literal(name.to_owned())];
    nodes.extend(bound_choice.nodes);
    CodeBlock { nodes }
}

/// Build a Dart declaration `<...>` type parameter list with zero trailing
/// commas.
fn type_parameters(items: Vec<CodeBlock>) -> CodeBlock {
    type_parameters_with_suffix(items, ">")
}

fn type_parameters_with_suffix(items: Vec<CodeBlock>, close: &str) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock { nodes: Vec::new() };
    }
    delimited_coupled(
        LayoutDelimiters::symmetric("<", close),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::Never,
        "",
        comma_separated(items),
    )
}

/// Build a Dart `(...)` parameter list with `IfBroken` trailing commas.
fn parameters(items: Vec<CodeBlock>) -> CodeBlock {
    parameters_with_prefix(items, "(")
}

fn parameters_with_prefix(items: Vec<CodeBlock>, open: &str) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal(format!("{open})"))],
        };
    }
    delimited_coupled(
        LayoutDelimiters::symmetric(open, ")"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        comma_separated(items),
    )
}

/// Join a type-bearing prefix with its following name/signature tail, breaking
/// at `+0x` indent between them whenever the type itself wraps or line 1
/// overflows.
pub(crate) fn type_and_tail(type_prefix: CodeBlock, tail: CodeBlock) -> CodeBlock {
    let tail_choice = ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::AdaptiveFirstLine {
                flat_body_soft_breaks: true,
            },
            prefix: " ".to_owned(),
            suffix: String::new(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }],
        FallbackTemplate {
            prefix: String::new(),
            suffix: String::new(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 0,
                break_before_suffix: false,
            },
            trailing_separator: None,
        },
        tail.nodes,
    );
    cascade_break_to_sibling(group_for_cascade(type_prefix), tail_choice)
}

/// Build a Dart attached `= rhs` or `=> rhs` expression using `+2x`
/// continuation indentation.
pub(crate) fn attached_rhs(op: AttachedRhsOp, style: RhsWrapStyle, rhs: CodeBlock) -> CodeBlock {
    let rhs = rhs.for_inline_composition();
    let flat_prefix = op.flat_prefix();
    let broken_prefix = op.broken_prefix();
    if rhs.contains_opaque_multiline() {
        return CodeBlock {
            nodes: vec![
                CodeNode::Literal(flat_prefix.to_owned()),
                CodeNode::Nested(rhs),
            ],
        };
    }
    let broken_wrap = CandidateEdgeWrap::HardLineIndented {
        extra_indent: 2,
        break_before_suffix: false,
    };
    let leading = match (op, style) {
        (AttachedRhsOp::Equals, RhsWrapStyle::Standard) => vec![
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Flat,
                prefix: flat_prefix.to_owned(),
                suffix: String::new(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: broken_prefix.to_owned(),
                suffix: String::new(),
                edge_wrap: broken_wrap,
                trailing_separator: None,
            },
        ],
        (AttachedRhsOp::Equals | AttachedRhsOp::Arrow, RhsWrapStyle::BlockLike) => vec![
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Flat,
                prefix: flat_prefix.to_owned(),
                suffix: String::new(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AdaptiveFirstLine {
                    flat_body_soft_breaks: true,
                },
                prefix: flat_prefix.to_owned(),
                suffix: String::new(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: broken_prefix.to_owned(),
                suffix: String::new(),
                edge_wrap: broken_wrap,
                trailing_separator: None,
            },
        ],
        (AttachedRhsOp::Arrow, RhsWrapStyle::Standard) => vec![
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Flat,
                prefix: flat_prefix.to_owned(),
                suffix: String::new(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: broken_prefix.to_owned(),
                suffix: String::new(),
                edge_wrap: broken_wrap,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AdaptiveFirstLine {
                    flat_body_soft_breaks: true,
                },
                prefix: flat_prefix.to_owned(),
                suffix: String::new(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
        ],
    };
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        leading,
        FallbackTemplate {
            prefix: broken_prefix.to_owned(),
            suffix: String::new(),
            edge_wrap: broken_wrap,
            trailing_separator: None,
        },
        rhs.nodes,
    )
}

/// Detect whether a Dart initializer block ends in a block-like delimiter
/// group (`(...)`, `[...]`, or `{...}`) that `dart format` prefers wrapping in
/// place before breaking after `=`.
pub(crate) fn is_block_like_initializer(block: &CodeBlock) -> bool {
    let Some(last) = block.nodes.last() else {
        return false;
    };
    match last {
        CodeNode::Layout(layout) => match layout.recipe() {
            LayoutRecipe::Group(group) => {
                matches!(group.flat_prefix.as_str(), "(" | "[" | "{" | "({" | "([")
            }
            LayoutRecipe::Choice(choice) => choice.leading.first().is_some_and(|candidate| {
                matches!(candidate.prefix.as_str(), "(" | "[" | "{" | "({" | "([")
            }),
            _ => false,
        },
        CodeNode::Nested(nested) => is_block_like_initializer(nested),
        _ => false,
    }
}

/// Build a Dart `extends Base` clause matching `dart format` 3.14.5:
/// - Tier 1: ` extends Base<suffix>`
/// - Tier 2: `\n    extends Base<suffix>` (`+2x`)
/// - Tier 3: `\n    extends\n        Base<suffix>` (`+2x` / `+4x`)
///
/// The outer two-tier `Flat` -> `Fallback(+2x)` choice ensures any line break
/// before `extends` selects `Fallback` and cascades into a following
/// `implements` clause, while the inner consistent group breaks `extends` /
/// `Base` to `+4x` only when the `+2x` line itself overflows.
fn extends_clause(base: TypeName, suffix: &str) -> CodeBlock {
    let inner = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        suffix,
        "",
        suffix,
        vec![
            CodeNode::Literal("extends".to_owned()),
            CodeNode::Indent,
            CodeNode::Indent,
            CodeNode::SoftBreak,
            CodeNode::TypeRef(base),
            CodeNode::Dedent,
            CodeNode::Dedent,
        ],
    );
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::Flat,
            prefix: " ".to_owned(),
            suffix: String::new(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }],
        FallbackTemplate {
            prefix: String::new(),
            suffix: String::new(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 2,
                break_before_suffix: false,
            },
            trailing_separator: None,
        },
        vec![CodeNode::Layout(inner)],
    )
}

/// Build a Dart `implements A, B` clause:
/// - Tier 1: ` implements A, B<suffix>`
/// - Tier 2: `\n    implements A, B<suffix>` (`+2x`)
/// - Tier 3: `\n    implements\n        A,\n        B<suffix>` (`+2x` / `+4x`)
fn implements_clause(items: Vec<TypeName>, suffix: &str) -> CodeBlock {
    if items.is_empty() {
        return if suffix.is_empty() {
            CodeBlock { nodes: Vec::new() }
        } else {
            CodeBlock {
                nodes: vec![CodeNode::Literal(suffix.to_owned())],
            }
        };
    }
    let rendered_items: Vec<CodeBlock> = items
        .into_iter()
        .map(|ty| CodeBlock {
            nodes: vec![CodeNode::TypeRef(ty)],
        })
        .collect();
    let mut body = vec![
        CodeNode::Literal("implements".to_owned()),
        CodeNode::Indent,
        CodeNode::Indent,
        CodeNode::SoftBreak,
    ];
    body.extend(comma_separated(rendered_items));
    body.push(CodeNode::Dedent);
    body.push(CodeNode::Dedent);
    three_tier_prefixed(" ", "", suffix, suffix, 2, body)
}

/// Build the opening header of a Dart `class` or `abstract class` declaration,
/// cascading broken `<...>` type parameters into `extends` / `implements` and
/// collapsing empty bodies to `{}`.
pub(crate) fn type_declaration_header(parts: TypeHeaderParts) -> CodeBlock {
    let TypeHeaderParts {
        prefix,
        type_params,
        extends,
        implements,
        emptiness,
    } = parts;
    let brace_suffix = match emptiness {
        BodyEmptiness::Empty => " {}",
        BodyEmptiness::NonEmpty => " {",
    };

    let mut nodes = vec![CodeNode::Literal(prefix)];
    let has_tparams = !type_params.is_empty();
    let has_implements = !implements.is_empty();

    match (extends, has_implements) {
        (None, false) => {
            if has_tparams {
                nodes.extend(type_parameters(type_params).nodes);
            }
            nodes.push(CodeNode::Literal(brace_suffix.to_owned()));
        }
        (Some(base), false) => {
            let ext = extends_clause(base, brace_suffix);
            if has_tparams {
                nodes.extend(cascade_break_to_sibling(type_parameters(type_params), ext).nodes);
            } else {
                nodes.extend(ext.nodes);
            }
        }
        (None, true) => {
            let imp = implements_clause(implements, brace_suffix);
            if has_tparams {
                nodes.extend(cascade_break_to_sibling(type_parameters(type_params), imp).nodes);
            } else {
                nodes.extend(imp.nodes);
            }
        }
        (Some(base), true) => {
            let ext = extends_clause(base, "");
            let imp = implements_clause(implements, brace_suffix);
            let chained = if has_tparams {
                cascade_break_to_sibling(
                    cascade_break_to_sibling(type_parameters(type_params), ext),
                    imp,
                )
            } else {
                cascade_break_to_sibling(ext, imp)
            };
            nodes.extend(chained.nodes);
        }
    }

    CodeBlock { nodes }
}

/// Build a Dart `typedef Name<...> = Target;` declaration.
pub(crate) fn typedef_declaration(
    name: &str,
    type_params: Vec<CodeBlock>,
    target: TypeName,
) -> CodeBlock {
    let mut nodes = vec![CodeNode::Literal(format!("typedef {name}"))];
    if !type_params.is_empty() {
        nodes.extend(type_parameters(type_params).nodes);
    }
    let style = if matches!(&target, TypeName::Callable { .. })
        || matches!(&target, TypeName::Tuple(elems) if !elems.is_empty())
    {
        RhsWrapStyle::BlockLike
    } else {
        RhsWrapStyle::Standard
    };
    let target_block = CodeBlock {
        nodes: vec![CodeNode::TypeRef(target), CodeNode::Literal(";".to_owned())],
    };
    nodes.extend(attached_rhs(AttachedRhsOp::Equals, style, target_block).nodes);
    CodeBlock { nodes }
}

/// Build an inline-capable Dart enum body (` { red, green, blue }` when flat,
/// multiline with trailing comma when broken).
pub(crate) fn enum_inline_body(variants: Vec<CodeBlock>) -> CodeBlock {
    delimited_coupled(
        LayoutDelimiters::asymmetric(" { ", " }", " {", "}"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        comma_separated(variants),
    )
}

/// Build a Dart function, method, or constructor signature.
pub(crate) fn function_signature(parts: FunctionSignatureParts<'_>) -> CodeBlock {
    let FunctionSignatureParts {
        is_static,
        return_type,
        name,
        type_params,
        params,
        suffixes,
        delegation,
        is_async,
        terminator,
    } = parts;

    let mut post_tail = Vec::new();
    for suffix in suffixes {
        post_tail.push(CodeNode::Literal(format!(" {suffix}")));
    }
    if is_async {
        post_tail.push(CodeNode::Literal(" async".to_owned()));
    }
    if !terminator.is_empty() {
        post_tail.push(CodeNode::Literal(terminator.to_owned()));
    }

    let has_params = !params.is_empty();
    let has_tparams = !type_params.is_empty();
    let couple_open_paren =
        has_tparams && has_params && return_type.is_some() && delegation.is_none();
    let params_open = if couple_open_paren { "" } else { "(" };
    let params_and_tail = match delegation {
        Some(del) => {
            let del = del.for_inline_composition();
            if del.contains_opaque_multiline() {
                let mut nodes = parameters(params).nodes;
                nodes.push(CodeNode::Literal(" : ".to_owned()));
                nodes.push(CodeNode::Nested(del));
                nodes.extend(post_tail);
                CodeBlock { nodes }
            } else {
                let mut del_body = vec![CodeNode::Literal(": ".to_owned()), CodeNode::Indent];
                del_body.extend(del.nodes);
                del_body.push(CodeNode::Dedent);
                del_body.extend(post_tail);

                let broken_wrap = CandidateEdgeWrap::HardLineIndented {
                    extra_indent: 1,
                    break_before_suffix: false,
                };
                if !has_params {
                    let del_choice = three_tier_prefixed(" ", "", "", "", 1, del_body);
                    let mut nodes = vec![CodeNode::Literal("()".to_owned())];
                    nodes.extend(del_choice.nodes);
                    CodeBlock { nodes }
                } else {
                    let del_choice = ordered_choice(
                        LayoutBreakMode::Space,
                        LayoutForceBreak::Automatic,
                        vec![
                            LeadingCandidateTemplate {
                                fit: LeadingCandidateFit::Flat,
                                prefix: " ".to_owned(),
                                suffix: String::new(),
                                edge_wrap: CandidateEdgeWrap::None,
                                trailing_separator: None,
                            },
                            LeadingCandidateTemplate {
                                fit: LeadingCandidateFit::AllLinesFlat,
                                prefix: String::new(),
                                suffix: String::new(),
                                edge_wrap: broken_wrap,
                                trailing_separator: None,
                            },
                            LeadingCandidateTemplate {
                                fit: LeadingCandidateFit::AdaptiveFirstLine {
                                    flat_body_soft_breaks: true,
                                },
                                prefix: " ".to_owned(),
                                suffix: String::new(),
                                edge_wrap: CandidateEdgeWrap::None,
                                trailing_separator: None,
                            },
                        ],
                        FallbackTemplate {
                            prefix: String::new(),
                            suffix: String::new(),
                            edge_wrap: broken_wrap,
                            trailing_separator: None,
                        },
                        del_body,
                    );
                    cascade_indent_to_tail(parameters(params), del_choice.nodes, 2)
                }
            }
        }
        None => {
            if !has_params {
                let mut nodes = vec![CodeNode::Literal("()".to_owned())];
                nodes.extend(post_tail);
                CodeBlock { nodes }
            } else if post_tail.is_empty() {
                parameters_with_prefix(params, params_open)
            } else {
                let mut combined = parameters_with_prefix(params, params_open).nodes;
                combined.extend(post_tail);
                let coupled =
                    LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
                        .with_group_binding(GroupBinding::AdoptDirectChild);
                CodeBlock {
                    nodes: vec![CodeNode::Layout(coupled)],
                }
            }
        }
    };

    let Some(ret_ty) = return_type else {
        let mut nodes = Vec::new();
        if is_static {
            nodes.push(CodeNode::Literal("static ".to_owned()));
        }
        nodes.push(CodeNode::Literal(name.to_owned()));
        if has_tparams {
            nodes.extend(type_parameters(type_params).nodes);
        }
        nodes.extend(params_and_tail.nodes);
        return CodeBlock { nodes };
    };

    let mut ret_nodes = Vec::new();
    if is_static {
        ret_nodes.push(CodeNode::Literal("static ".to_owned()));
    }
    ret_nodes.push(CodeNode::TypeRef(ret_ty));
    let ret_block = CodeBlock { nodes: ret_nodes };

    let mut tail_nodes = vec![CodeNode::Literal(name.to_owned())];
    if has_tparams {
        let tparam_close = if couple_open_paren { ">(" } else { ">" };
        tail_nodes.extend(type_parameters_with_suffix(type_params, tparam_close).nodes);
    }
    tail_nodes.extend(params_and_tail.nodes);
    type_and_tail(ret_block, CodeBlock { nodes: tail_nodes })
}

/// Build a Dart cascade section (`..write('a')` or `?..write('a')`), keeping
/// a single cascade inline when it fits and breaking at `+1x` indent on
/// overflow or when forced by multi-cascade chains.
pub(crate) fn cascade_section(section: CodeBlock, force_break: LayoutForceBreak) -> CodeBlock {
    ordered_choice(
        LayoutBreakMode::Space,
        force_break,
        vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::Flat,
            prefix: String::new(),
            suffix: String::new(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }],
        FallbackTemplate {
            prefix: String::new(),
            suffix: String::new(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: false,
            },
            trailing_separator: None,
        },
        section.nodes,
    )
}

fn block_ends_with_comma(block: &CodeBlock) -> bool {
    for node in block.nodes.iter().rev() {
        match node {
            CodeNode::Layout(layout) if matches!(layout.recipe(), LayoutRecipe::LineSuffix(_)) => {}
            CodeNode::Literal(text) => return text.trim_end().ends_with(','),
            CodeNode::Nested(nested) => return block_ends_with_comma(nested),
            _ => return false,
        }
    }
    false
}

/// Build a mixed Dart parameter list combining required positional parameters
/// with trailing named (`{...}`) or optional positional (`[...]`) parameters:
/// `(String url, {required String host, int port = 8080})` flat and
/// `(\n  String url, {\n  required String host,\n  int port = 8080,\n})` broken.
pub(crate) fn mixed_params(
    positional: CodeBlock,
    optional: CodeBlock,
    open: &str,
    close: &str,
) -> CodeBlock {
    let mut pos_nodes = positional.nodes;
    pos_nodes.push(CodeNode::Literal(format!(", {open}")));
    // `inner_pos`'s closing coupled edge dedents to the enclosing indent level
    // before breaking onto the first optional parameter line; its broken suffix
    // supplies Dart's canonical 2-space indent for that line while
    // `CodeNode::Indent` indents subsequent optional parameter lines.
    let inner_pos = LayoutBlock::consistent(LayoutBreakMode::Space, "(", "", "(", "  ", pos_nodes)
        .with_coupled_edges();

    let trailing_comma = if block_ends_with_comma(&optional) {
        ""
    } else {
        ","
    };
    let mut adopted_nodes = vec![CodeNode::Layout(inner_pos), CodeNode::Indent];
    adopted_nodes.extend(optional.nodes);
    adopted_nodes.push(CodeNode::Dedent);
    let first = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", adopted_nodes)
        .with_group_binding(GroupBinding::AdoptDirectChild);

    let closing = LayoutBlock::consistent(
        LayoutBreakMode::Empty,
        "",
        "",
        trailing_comma,
        "",
        vec![CodeNode::SoftBreak],
    );

    let mut nodes = cascade_break_to_sibling(
        CodeBlock {
            nodes: vec![CodeNode::Layout(first)],
        },
        CodeBlock {
            nodes: vec![CodeNode::Layout(closing)],
        },
    )
    .nodes;
    nodes.push(CodeNode::Literal(format!("{close})")));
    CodeBlock { nodes }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::dart::Dart;

    #[test]
    fn degenerate_containers_stay_valid_without_panicking() {
        let dart = Dart::new();
        assert_eq!(
            type_arguments(vec![]).render_standalone(&dart, 80).unwrap(),
            "<>"
        );
        assert_eq!(
            type_parameters(vec![])
                .render_standalone(&dart, 80)
                .unwrap(),
            ""
        );
        assert_eq!(
            parameters(vec![]).render_standalone(&dart, 80).unwrap(),
            "()"
        );
        assert_eq!(tuple(vec![]).render_standalone(&dart, 80).unwrap(), "()");
        assert_eq!(
            tuple(vec![CodeBlock::of("int", ()).unwrap()])
                .render_standalone(&dart, 80)
                .unwrap(),
            "(int,)"
        );
        assert_eq!(
            implements_clause(vec![], "")
                .render_standalone(&dart, 80)
                .unwrap(),
            ""
        );
        assert_eq!(
            implements_clause(vec![], " {}")
                .render_standalone(&dart, 80)
                .unwrap(),
            " {}"
        );
        assert_eq!(
            type_parameter("T", None)
                .render_standalone(&dart, 80)
                .unwrap(),
            "T"
        );
        assert!(!is_block_like_initializer(
            &CodeBlock::builder().build().unwrap()
        ));
    }

    #[test]
    fn opaque_multiline_values_are_preserved_verbatim() {
        let dart = Dart::new();
        let opaque = CodeBlock::of(
            "%V",
            (crate::code_block::VerbatimStrArg("line1\nline2".to_owned()),),
        )
        .unwrap();
        assert_eq!(
            attached_rhs(
                AttachedRhsOp::Equals,
                RhsWrapStyle::Standard,
                opaque.clone()
            )
            .render_standalone(&dart, 12)
            .unwrap(),
            " = 'line1\nline2'"
        );
        assert_eq!(
            attached_rhs(
                AttachedRhsOp::Arrow,
                RhsWrapStyle::BlockLike,
                opaque.clone()
            )
            .render_standalone(&dart, 12)
            .unwrap(),
            " => 'line1\nline2'"
        );

        let ctor = function_signature(FunctionSignatureParts {
            is_static: false,
            return_type: None,
            name: "Foo",
            type_params: vec![],
            params: vec![CodeBlock::of("int x", ()).unwrap()],
            suffixes: &[],
            delegation: Some(opaque),
            is_async: false,
            terminator: ";",
        });
        assert_eq!(
            ctor.render_standalone(&dart, 80).unwrap(),
            "Foo(int x) : 'line1\nline2';"
        );
    }

    #[test]
    fn empty_params_signature_without_terminator_renders_cleanly() {
        let dart = Dart::new();
        let sig = function_signature(FunctionSignatureParts {
            is_static: false,
            return_type: Some(TypeName::primitive("void")),
            name: "run",
            type_params: vec![],
            params: vec![CodeBlock::of("int x", ()).unwrap()],
            suffixes: &[],
            delegation: None,
            is_async: false,
            terminator: "",
        });
        assert_eq!(sig.render_standalone(&dart, 80).unwrap(), "void run(int x)");
    }

    #[test]
    fn mixed_params_renders_flat_and_broken() {
        let dart = Dart::new();
        let positional = CodeBlock::of("String url", ()).unwrap();
        let optional = CodeBlock::of("required String host,%Wint port = 8080", ()).unwrap();
        let block = mixed_params(positional, optional, "{", "}");
        assert_eq!(
            block.render_standalone(&dart, 80).unwrap(),
            "(String url, {required String host, int port = 8080})"
        );
        assert_eq!(
            block.render_standalone(&dart, 35).unwrap(),
            "(\n  String url, {\n  required String host,\n  int port = 8080,\n})"
        );
    }

    #[test]
    fn is_block_like_initializer_handles_nested_and_choice_nodes() {
        let choice_block = ordered_choice(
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
                edge_wrap: CandidateEdgeWrap::HardLineIndented {
                    extra_indent: 1,
                    break_before_suffix: true,
                },
                trailing_separator: None,
            },
            vec![CodeNode::Literal("a".to_owned())],
        );
        assert!(is_block_like_initializer(&choice_block));
        let nested = CodeBlock {
            nodes: vec![CodeNode::Nested(choice_block)],
        };
        assert!(is_block_like_initializer(&nested));
        let suffix_node = crate::lang::layout::line_suffix_boundary();
        assert!(!is_block_like_initializer(&suffix_node));

        assert!(!block_ends_with_comma(
            &CodeBlock::builder().build().unwrap()
        ));
        assert!(!block_ends_with_comma(&CodeBlock {
            nodes: vec![CodeNode::TypeRef(TypeName::primitive("int"))],
        }));
        assert!(block_ends_with_comma(&CodeBlock {
            nodes: vec![
                CodeNode::Nested(CodeBlock::of("int x,", ()).unwrap()),
                CodeNode::Layout(LayoutBlock::line_suffix(
                    crate::code_node::SuffixWidthMode::IgnoreWidth,
                    crate::code_node::SuffixBreakPolicy::KeepParent,
                    vec![CodeNode::Literal(" // note".to_owned())],
                )),
            ],
        }));
    }
}
