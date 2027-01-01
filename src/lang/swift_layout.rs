//! Swift-owned structured layout construction.
//!
//! This module owns Swift delimiter, protocol-composition (`&`), header,
//! heritage (`: Super, Proto`), `where`-clause, function/initializer
//! signature, field/property annotation, and enum-case payload wrapping
//! policies while returning the shared [`CodeBlock`] carrier.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::{
    CandidateEdgeWrap, CodeNode, CoupledEdgeShape, FallbackTemplate, GroupBinding, LayoutBlock,
    LayoutBreakMode, LayoutForceBreak, LeadingCandidateFit, LeadingCandidateTemplate,
    TrailingCommaPolicy,
};
use crate::lang::layout::{
    AttachedRhsPrefix, ChoiceSuffixBreak, LayoutDelimiters, attached_rhs, comma_separated,
    coupled_with_shape, delimited_coupled, ordered_choice,
};
use crate::spec::where_spec::{GenericParamView, WhereConstraint};
use crate::type_name::TypeName;

/// Whether a Swift declaration body contains members or is empty (`{}`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BodyEmptiness {
    Empty,
    NonEmpty,
}

/// Whether a Swift return type uses hanging-continuation `&` composition layout
/// (`A & B`, `some A & B`, `any A & B`) that should align under `-> `.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReturnComposition {
    Standard,
    HangingComposition,
}

impl ReturnComposition {
    pub(crate) fn for_type(ty: &TypeName) -> Self {
        match ty {
            TypeName::Intersection(members) if members.len() > 1 => Self::HangingComposition,
            TypeName::ImplTrait { bounds } | TypeName::DynTrait { bounds } if bounds.len() > 1 => {
                Self::HangingComposition
            }
            _ => Self::Standard,
        }
    }

    pub(crate) fn for_returns(returns: &[TypeName]) -> Self {
        match returns {
            [return_type] => Self::for_type(return_type),
            _ => Self::Standard,
        }
    }
}

/// Whether breaking a `: Type` annotation cascades extra indentation into a
/// trailing `= initializer` (stored properties cascade; parameter defaults do not).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InitializerCascade {
    CascadeOnColonBreak,
    AlignWithDeclaration,
}

/// Structured inputs for [`function_signature`].
pub(crate) struct FunctionSignatureParts<'a> {
    pub(crate) prefix: String,
    pub(crate) type_params: &'a [GenericParamView<'a>],
    pub(crate) params: Vec<CodeBlock>,
    pub(crate) is_async: bool,
    pub(crate) suffixes: &'a [String],
    pub(crate) return_type: Option<TypeName>,
    pub(crate) body: Option<BodyEmptiness>,
}

/// Build a Swift generic type-argument list (`<K, V>`) with no trailing commas.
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

/// Build a Swift `&`-separated protocol composition (`A & B & C`).
///
/// When broken standalone, the first protocol stays on the current line and
/// each subsequent `& Bound` indents by one level; when adopted by an
/// `IndentedOpen` return arrow (`-> `), subsequent `& Bound` lines align with
/// `->`, matching `swift format`.
pub(crate) fn protocol_composition(items: Vec<CodeBlock>) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock { nodes: Vec::new() };
    }
    if items.len() == 1 {
        return items.into_iter().next().expect("single item exists");
    }
    let mut iter = items.into_iter();
    let first = iter.next().expect("at least two items");
    let mut nodes = vec![CodeNode::Nested(first)];
    for item in iter {
        nodes.push(CodeNode::SoftBreak);
        nodes.push(CodeNode::Literal("& ".to_owned()));
        nodes.extend(item.nodes);
    }
    coupled_with_shape(
        LayoutDelimiters::EMPTY,
        LayoutBreakMode::Space,
        CoupledEdgeShape::HangingContinuation,
        nodes,
    )
}

/// Build a Swift `some A & B` or `any A & B` existential/opaque composition.
pub(crate) fn prefixed_protocol_composition(keyword: &str, items: Vec<CodeBlock>) -> CodeBlock {
    let mut iter = items.into_iter();
    let Some(first) = iter.next() else {
        return CodeBlock { nodes: Vec::new() };
    };
    let mut prefixed_first = Vec::with_capacity(first.nodes.len() + 1);
    prefixed_first.push(CodeNode::Literal(keyword.to_owned()));
    prefixed_first.extend(first.nodes);
    let mut prefixed = vec![CodeBlock {
        nodes: prefixed_first,
    }];
    prefixed.extend(iter);
    protocol_composition(prefixed)
}

/// Build a Swift shorthand array type (`[T]`).
///
/// `swift format` keeps brackets hugging the inner type (`[Dictionary<\n...\n>]`)
/// rather than introducing outer breaks inside `[` and `]`.
pub(crate) fn array_type(inner: CodeBlock) -> CodeBlock {
    let mut nodes = Vec::with_capacity(inner.nodes.len() + 2);
    nodes.push(CodeNode::Literal("[".to_owned()));
    nodes.extend(inner.nodes);
    nodes.push(CodeNode::Literal("]".to_owned()));
    CodeBlock { nodes }
}

/// Build a Swift shorthand dictionary type (`[K: V]`), breaking after `:`
/// without adding outer breaks inside `[` and `]`.
pub(crate) fn map_type(key: CodeBlock, value: CodeBlock) -> CodeBlock {
    let mut nodes = Vec::with_capacity(key.nodes.len() + 3);
    nodes.push(CodeNode::Literal("[".to_owned()));
    nodes.extend(key.nodes);
    nodes.extend(colon_type_annotation(value).nodes);
    nodes.push(CodeNode::Literal("]".to_owned()));
    CodeBlock { nodes }
}

/// Build a Swift tuple type (`()` or `(A, B)`) with no trailing commas.
pub(crate) fn tuple_type(items: Vec<CodeBlock>) -> CodeBlock {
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

/// Build a parenthesized Swift type (`(A & B)` or `((A) -> B)`) used when
/// wrapping lower-precedence types inside `?` or `&`.
pub(crate) fn parenthesized_type(inner: CodeBlock) -> CodeBlock {
    delimited_coupled(
        LayoutDelimiters::symmetric("(", ")"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::Never,
        "",
        inner.nodes,
    )
}

/// Build a Swift function type (`(A, B) -> R`).
///
/// When parameters are non-empty, the parameter group adopts the trailing
/// `-> R` so parameters break before the return arrow wraps. Multi-bound
/// `&` / `some` / `any` return compositions adopt directly under `-> ` so
/// `& Bound` aligns with `->` rather than double-indenting.
pub(crate) fn callable_type(
    params: Vec<CodeBlock>,
    return_block: CodeBlock,
    return_composition: ReturnComposition,
) -> CodeBlock {
    let return_tail = arrow_return_tail(return_block.nodes, return_composition, "");

    if params.is_empty() {
        let mut nodes = vec![CodeNode::Literal("()".to_owned())];
        nodes.extend(return_tail.nodes);
        return CodeBlock { nodes };
    }

    let params_group = delimited_coupled(
        LayoutDelimiters::symmetric("(", ")"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::Never,
        "",
        comma_separated(params),
    );
    adopt_direct_child(params_group, return_tail.nodes)
}

/// Build a 3-tier `: Type` annotation (`Flat` -> `AllLinesFlat(+1)` -> `Fallback(+1)`).
///
/// `swift format` requires a break after `:` whenever the annotated type spans
/// multiple lines, so there is intentionally no `AdaptiveFirstLine` tier.
fn colon_type_annotation(type_block: CodeBlock) -> CodeBlock {
    colon_type_with_suffix(type_block, "", ChoiceSuffixBreak::SameLine)
}

fn colon_type_with_suffix(
    type_block: CodeBlock,
    suffix: &str,
    suffix_break: ChoiceSuffixBreak,
) -> CodeBlock {
    let break_before_suffix = suffix_break.breaks_before_suffix();
    let flat_suffix = if break_before_suffix && !suffix.is_empty() {
        format!(" {suffix}")
    } else {
        suffix.to_owned()
    };
    let broken_wrap = CandidateEdgeWrap::HardLineIndented {
        extra_indent: 1,
        break_before_suffix,
    };
    let mut leading = vec![LeadingCandidateTemplate {
        fit: LeadingCandidateFit::Flat,
        prefix: ": ".to_owned(),
        suffix: flat_suffix,
        edge_wrap: CandidateEdgeWrap::None,
        trailing_separator: None,
    }];
    if break_before_suffix && !suffix.is_empty() {
        leading.push(LeadingCandidateTemplate {
            fit: LeadingCandidateFit::AllLinesFlat,
            prefix: ": ".to_owned(),
            suffix: format!("\n{suffix}"),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        });
    }
    leading.push(LeadingCandidateTemplate {
        fit: LeadingCandidateFit::AllLinesFlat,
        prefix: ":".to_owned(),
        suffix: suffix.to_owned(),
        edge_wrap: broken_wrap,
        trailing_separator: None,
    });
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        leading,
        FallbackTemplate {
            prefix: ":".to_owned(),
            suffix: suffix.to_owned(),
            edge_wrap: broken_wrap,
            trailing_separator: None,
        },
        type_block.nodes,
    )
}

/// Build a Swift `= rhs` initializer/assignment expression, preserving opaque
/// multiline string literals without breaking after `=`.
fn attached_equals_rhs(initializer: CodeBlock) -> CodeBlock {
    let initializer = initializer.for_inline_composition();
    if initializer.contains_opaque_multiline() {
        return CodeBlock {
            nodes: vec![
                CodeNode::Literal(" = ".to_owned()),
                CodeNode::Nested(initializer),
            ],
        };
    }
    attached_rhs(AttachedRhsPrefix::Equals, initializer)
}

/// Build a Swift stored-property `name[: Type][ = initializer]` body.
///
/// When both `: Type` and `= initializer` are present, breaking after `:`
/// cascades `+1` continuation indent into `= initializer` (`+2` total),
/// matching `swift format`.
pub(crate) fn field_declaration(
    escaped_name: &str,
    field_type: Option<TypeName>,
    initializer: Option<CodeBlock>,
) -> CodeBlock {
    name_type_and_initializer(
        escaped_name,
        field_type,
        initializer,
        InitializerCascade::CascadeOnColonBreak,
    )
}

/// Build a Swift function/initializer parameter `name[: Type][ = default]` body.
///
/// Unlike stored properties, `swift format` aligns wrapped parameter default
/// values at `+1` relative to the parameter line even when `: Type` wraps.
pub(crate) fn parameter_declaration(
    escaped_name: &str,
    param_type: Option<TypeName>,
    default_value: Option<CodeBlock>,
) -> CodeBlock {
    name_type_and_initializer(
        escaped_name,
        param_type,
        default_value,
        InitializerCascade::AlignWithDeclaration,
    )
}

fn name_type_and_initializer(
    escaped_name: &str,
    ty: Option<TypeName>,
    initializer: Option<CodeBlock>,
    cascade: InitializerCascade,
) -> CodeBlock {
    let mut nodes = vec![CodeNode::Literal(escaped_name.to_owned())];
    match (ty, initializer) {
        (None, None) => {}
        (Some(ty), None) => {
            nodes.extend(
                colon_type_annotation(CodeBlock {
                    nodes: vec![CodeNode::TypeRef(ty)],
                })
                .nodes,
            );
        }
        (None, Some(init)) => {
            nodes.extend(attached_equals_rhs(init).nodes);
        }
        (Some(ty), Some(init)) => {
            let init = init.for_inline_composition();
            let type_block = CodeBlock {
                nodes: vec![CodeNode::TypeRef(ty)],
            };
            if init.contains_opaque_multiline() {
                nodes.extend(colon_type_annotation(type_block).nodes);
                nodes.push(CodeNode::Literal(" = ".to_owned()));
                nodes.push(CodeNode::Nested(init));
            } else {
                let type_and_eq =
                    colon_type_with_suffix(type_block, " =", ChoiceSuffixBreak::SameLine);
                let rhs = attached_rhs(AttachedRhsPrefix::Space, init);
                match cascade {
                    InitializerCascade::CascadeOnColonBreak => {
                        nodes.extend(
                            cascade_indent_to_tail(group_for_cascade(type_and_eq), rhs, 1).nodes,
                        );
                    }
                    InitializerCascade::AlignWithDeclaration => {
                        nodes.extend(type_and_eq.nodes);
                        nodes.extend(rhs.nodes);
                    }
                }
            }
        }
    }
    CodeBlock { nodes }
}

/// Build the `: Type {` tail of a Swift computed property declaration, moving
/// `{` onto its own line when `: Type` wraps.
pub(crate) fn property_type_and_open_brace(property_type: TypeName) -> CodeBlock {
    colon_type_with_suffix(
        CodeBlock {
            nodes: vec![CodeNode::TypeRef(property_type)],
        },
        "{",
        ChoiceSuffixBreak::NewLine,
    )
}

/// Build a Swift enum-case payload list (`(T, U)` or `(a: T, b: U)`).
pub(crate) fn case_payload_list(items: Vec<CodeBlock>) -> CodeBlock {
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

/// Build a Swift generic parameter list (`<T: Comparable & Hashable, U>`).
fn generic_parameters(type_params: &[GenericParamView<'_>]) -> CodeBlock {
    if type_params.is_empty() {
        return CodeBlock { nodes: Vec::new() };
    }
    let items: Vec<CodeBlock> = type_params
        .iter()
        .map(|parameter| {
            let mut nodes = vec![CodeNode::Literal(parameter.name().to_owned())];
            if !parameter.bounds().is_empty() {
                nodes.push(CodeNode::Literal(": ".to_owned()));
                let bounds = parameter
                    .bounds()
                    .iter()
                    .map(|bound| CodeBlock {
                        nodes: vec![CodeNode::TypeRef(bound.clone())],
                    })
                    .collect();
                nodes.extend(protocol_composition(bounds).nodes);
            }
            CodeBlock { nodes }
        })
        .collect();
    delimited_coupled(
        LayoutDelimiters::symmetric("<", ">"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::Never,
        "",
        comma_separated(items),
    )
}

/// Build the opening header of a Swift `class`, `struct`, `protocol`, or `enum`
/// declaration, including generic parameters, heritage (`: Super, Proto`),
/// `where` constraints, and `{` (or `{}` for an empty body).
pub(crate) fn type_declaration_header(
    prefix: String,
    type_params: &[GenericParamView<'_>],
    bases: Vec<TypeName>,
    where_constraints: &[WhereConstraint],
    emptiness: BodyEmptiness,
) -> CodeBlock {
    let open_brace = match emptiness {
        BodyEmptiness::Empty => "{}",
        BodyEmptiness::NonEmpty => "{",
    };
    let flat_brace = format!(" {open_brace}");
    let generics = generic_parameters(type_params);
    let has_where = !where_constraints.is_empty();

    let heritage = (!bases.is_empty()).then(|| {
        let base_items: Vec<CodeBlock> = bases
            .into_iter()
            .map(|base| CodeBlock {
                nodes: vec![CodeNode::TypeRef(base)],
            })
            .collect();
        let (flat_suffix, broken_suffix, break_before_suffix) = if has_where {
            (String::new(), String::new(), false)
        } else {
            (flat_brace.clone(), open_brace.to_owned(), true)
        };
        let broken_wrap = CandidateEdgeWrap::HardLineIndented {
            extra_indent: 1,
            break_before_suffix,
        };
        let mut leading = vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::Flat,
            prefix: ": ".to_owned(),
            suffix: flat_suffix,
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }];
        if break_before_suffix {
            leading.push(LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: ": ".to_owned(),
                suffix: format!("\n{open_brace}"),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            });
        }
        if base_items.len() == 1 {
            leading.push(LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: ":".to_owned(),
                suffix: broken_suffix.clone(),
                edge_wrap: broken_wrap,
                trailing_separator: None,
            });
        }
        ordered_choice(
            LayoutBreakMode::Space,
            LayoutForceBreak::Automatic,
            leading,
            FallbackTemplate {
                prefix: ":".to_owned(),
                suffix: broken_suffix,
                edge_wrap: broken_wrap,
                trailing_separator: None,
            },
            comma_separated(base_items),
        )
    });

    let where_clause = has_where.then(|| where_clause_block(where_constraints, emptiness));

    let mut nodes = vec![CodeNode::Literal(prefix)];
    match (generics.is_empty(), heritage, where_clause) {
        (true, None, None) => {
            nodes.push(CodeNode::Literal(flat_brace));
        }
        (false, None, None) => {
            nodes.extend(adopt_direct_child(generics, vec![CodeNode::Literal(flat_brace)]).nodes);
        }
        (true, Some(heritage), None) => {
            nodes.extend(heritage.nodes);
        }
        (false, Some(heritage), None) => {
            nodes.extend(generics.nodes);
            nodes.extend(heritage.nodes);
        }
        (true, None, Some(where_clause)) => {
            nodes.extend(where_clause.nodes);
        }
        (false, None, Some(where_clause)) => {
            nodes.extend(generics.nodes);
            nodes.extend(where_clause.nodes);
        }
        (true, Some(heritage), Some(where_clause)) => {
            nodes.extend(cascade_break_to_sibling(group_for_cascade(heritage), where_clause).nodes);
        }
        (false, Some(heritage), Some(where_clause)) => {
            nodes.extend(generics.nodes);
            nodes.extend(cascade_break_to_sibling(group_for_cascade(heritage), where_clause).nodes);
        }
    }
    CodeBlock { nodes }
}

fn where_clause_block(constraints: &[WhereConstraint], emptiness: BodyEmptiness) -> CodeBlock {
    let open_brace = match emptiness {
        BodyEmptiness::Empty => "{}",
        BodyEmptiness::NonEmpty => "{",
    };
    let flat_brace = format!(" {open_brace}");
    let items: Vec<CodeBlock> = constraints
        .iter()
        .map(|constraint| {
            let mut nodes = vec![
                CodeNode::TypeRef(constraint.subject().clone()),
                CodeNode::Literal(": ".to_owned()),
            ];
            let bounds = constraint
                .bounds()
                .iter()
                .map(|bound| CodeBlock {
                    nodes: vec![CodeNode::TypeRef(bound.clone())],
                })
                .collect();
            nodes.extend(protocol_composition(bounds).nodes);
            CodeBlock { nodes }
        })
        .collect();

    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Flat,
                prefix: " where ".to_owned(),
                suffix: flat_brace.clone(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: "\nwhere ".to_owned(),
                suffix: flat_brace,
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: "\nwhere ".to_owned(),
                suffix: format!("\n{open_brace}"),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
        ],
        FallbackTemplate {
            prefix: "\nwhere".to_owned(),
            suffix: open_brace.to_owned(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: true,
            },
            trailing_separator: None,
        },
        comma_separated(items),
    )
}

/// Build the complete header of a Swift function, method, or initializer
/// (`[vis ][static ][override ][func ]name[<T>](params)[ async][ suffixes][ -> Ret][ {|{}]`).
pub(crate) fn function_signature(parts: FunctionSignatureParts<'_>) -> CodeBlock {
    let FunctionSignatureParts {
        prefix,
        type_params,
        params,
        is_async,
        suffixes,
        return_type,
        body,
    } = parts;

    let mut nodes = vec![CodeNode::Literal(prefix)];
    let generics = generic_parameters(type_params);
    if !generics.is_empty() {
        nodes.extend(generics.nodes);
    }

    let has_params = !params.is_empty();
    let params_block = if has_params {
        delimited_coupled(
            LayoutDelimiters::symmetric("(", ")"),
            LayoutBreakMode::Space,
            TrailingCommaPolicy::Never,
            "",
            comma_separated(params),
        )
    } else {
        CodeBlock {
            nodes: vec![CodeNode::Literal("()".to_owned())],
        }
    };

    let effects = format_effects(is_async, suffixes);
    let brace = match body {
        None => "",
        Some(BodyEmptiness::Empty) => "{}",
        Some(BodyEmptiness::NonEmpty) => "{",
    };

    let tail_nodes = match (effects.is_empty(), return_type) {
        (true, None) => {
            if brace.is_empty() {
                Vec::new()
            } else {
                vec![CodeNode::Literal(format!(" {brace}"))]
            }
        }
        (false, None) => effects_clause(&effects, brace).nodes,
        (true, Some(ret)) => return_clause(ret, brace).nodes,
        (false, Some(ret)) => {
            cascade_break_to_sibling(
                group_for_cascade(effects_clause(&effects, "")),
                return_clause(ret, brace),
            )
            .nodes
        }
    };

    if has_params && !tail_nodes.is_empty() {
        nodes.extend(adopt_direct_child(params_block, tail_nodes).nodes);
    } else {
        nodes.extend(params_block.nodes);
        nodes.extend(tail_nodes);
    }

    CodeBlock { nodes }
}

fn format_effects(is_async: bool, suffixes: &[String]) -> String {
    let mut parts = Vec::with_capacity(suffixes.len() + usize::from(is_async));
    if is_async {
        parts.push("async");
    }
    for suffix in suffixes {
        parts.push(suffix.as_str());
    }
    parts.join(" ")
}

fn effects_clause(effects: &str, brace: &str) -> CodeBlock {
    let flat_suffix = if brace.is_empty() {
        String::new()
    } else {
        format!(" {brace}")
    };
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::Flat,
            prefix: " ".to_owned(),
            suffix: flat_suffix,
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }],
        FallbackTemplate {
            prefix: String::new(),
            suffix: brace.to_owned(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: !brace.is_empty(),
            },
            trailing_separator: None,
        },
        vec![CodeNode::Literal(effects.to_owned())],
    )
}

fn return_clause(return_type: TypeName, brace: &str) -> CodeBlock {
    let composition = ReturnComposition::for_type(&return_type);
    arrow_return_tail(vec![CodeNode::TypeRef(return_type)], composition, brace)
}

fn arrow_return_tail(
    return_nodes: Vec<CodeNode>,
    composition: ReturnComposition,
    brace: &str,
) -> CodeBlock {
    let flat_suffix = if brace.is_empty() {
        String::new()
    } else {
        format!(" {brace}")
    };
    let broken_suffix = if brace.is_empty() {
        String::new()
    } else {
        format!("\n{brace}")
    };

    if composition == ReturnComposition::HangingComposition {
        let layout = LayoutBlock::consistent(
            LayoutBreakMode::Space,
            " -> ",
            &flat_suffix,
            "",
            &broken_suffix,
            return_nodes,
        )
        .with_coupled_shape(CoupledEdgeShape::IndentedOpen {
            broken_leading_prefix: "-> ".to_owned(),
        })
        .with_group_binding(GroupBinding::AdoptDirectChild);
        return CodeBlock {
            nodes: vec![CodeNode::Layout(layout)],
        };
    }

    let broken_wrap = CandidateEdgeWrap::HardLineIndented {
        extra_indent: 1,
        break_before_suffix: !brace.is_empty(),
    };
    let mut arrow_nodes = Vec::with_capacity(return_nodes.len() + 1);
    arrow_nodes.push(CodeNode::Literal("-> ".to_owned()));
    arrow_nodes.extend(return_nodes);
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Flat,
                prefix: " ".to_owned(),
                suffix: flat_suffix,
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: String::new(),
                suffix: brace.to_owned(),
                edge_wrap: broken_wrap,
                trailing_separator: None,
            },
        ],
        FallbackTemplate {
            prefix: String::new(),
            suffix: brace.to_owned(),
            edge_wrap: broken_wrap,
            trailing_separator: None,
        },
        arrow_nodes,
    )
}

fn adopt_direct_child(first: CodeBlock, tail: Vec<CodeNode>) -> CodeBlock {
    let mut combined = first.nodes;
    combined.extend(tail);
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
        .with_group_binding(GroupBinding::AdoptDirectChild);
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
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

fn cascade_indent_to_tail(first: CodeBlock, tail: CodeBlock, extra_indent: usize) -> CodeBlock {
    let mut combined = first.nodes;
    combined.extend(tail.nodes);
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
        .with_group_binding(GroupBinding::CascadeIndentToTail { extra_indent });
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::swift::Swift;

    #[test]
    fn degenerate_containers_stay_valid_without_panicking() {
        let swift = Swift::new();
        assert_eq!(
            type_arguments(vec![])
                .render_standalone(&swift, 80)
                .unwrap(),
            "<>"
        );
        assert_eq!(
            protocol_composition(vec![])
                .render_standalone(&swift, 80)
                .unwrap(),
            ""
        );
        assert_eq!(
            protocol_composition(vec![CodeBlock::of("Sendable", ()).unwrap()])
                .render_standalone(&swift, 80)
                .unwrap(),
            "Sendable"
        );
        assert_eq!(
            prefixed_protocol_composition("some ", vec![])
                .render_standalone(&swift, 80)
                .unwrap(),
            ""
        );
        assert_eq!(
            tuple_type(vec![]).render_standalone(&swift, 80).unwrap(),
            "()"
        );
        assert_eq!(
            case_payload_list(vec![])
                .render_standalone(&swift, 80)
                .unwrap(),
            "()"
        );
        assert_eq!(
            generic_parameters(&[])
                .render_standalone(&swift, 80)
                .unwrap(),
            ""
        );
        assert_eq!(
            field_declaration("x", None, None)
                .render_standalone(&swift, 80)
                .unwrap(),
            "x"
        );
    }

    #[test]
    fn opaque_multiline_initializers_stay_attached_without_breaking_equals() {
        let swift = Swift::new();
        let opaque = CodeBlock::of(
            "%V",
            (crate::code_block::VerbatimStrArg("line1\nline2".to_owned()),),
        )
        .unwrap();
        assert_eq!(
            attached_equals_rhs(opaque.clone())
                .render_standalone(&swift, 12)
                .unwrap(),
            " = \"line1\nline2\""
        );
        assert_eq!(
            field_declaration("text", Some(TypeName::primitive("String")), Some(opaque))
                .render_standalone(&swift, 12)
                .unwrap(),
            "text:\n    String = \"line1\nline2\""
        );
    }

    #[test]
    fn parameter_declaration_aligns_wrapped_default_at_single_indent() {
        let swift = Swift::new();
        let param = parameter_declaration(
            "endpoint",
            Some(TypeName::primitive("VeryLongEndpointType")),
            Some(CodeBlock::of("veryLongDefaultValue", ()).unwrap()),
        );
        assert_eq!(
            param.render_standalone(&swift, 30).unwrap(),
            "endpoint:\n    VeryLongEndpointType =\n    veryLongDefaultValue"
        );
    }

    #[test]
    fn field_declaration_cascades_colon_break_into_equals_indent() {
        let swift = Swift::new();
        let field = field_declaration(
            "endpoint",
            Some(TypeName::primitive("VeryLongEndpointType")),
            Some(CodeBlock::of("veryLongDefaultValue", ()).unwrap()),
        );
        assert_eq!(
            field.render_standalone(&swift, 30).unwrap(),
            "endpoint:\n    VeryLongEndpointType =\n        veryLongDefaultValue"
        );
    }

    #[test]
    fn type_declaration_header_covers_where_and_heritage_combinations() {
        let swift = Swift::new();
        let constraint = WhereConstraint {
            subject: TypeName::parameter("T"),
            bounds: vec![TypeName::primitive("Comparable")],
        };
        let where_only = type_declaration_header(
            "struct Box".to_owned(),
            &[],
            Vec::new(),
            std::slice::from_ref(&constraint),
            BodyEmptiness::Empty,
        );
        assert_eq!(
            where_only.render_standalone(&swift, 80).unwrap(),
            "struct Box where T: Comparable {}"
        );
        let heritage_and_where = type_declaration_header(
            "class Service".to_owned(),
            &[],
            vec![
                TypeName::primitive("BaseService"),
                TypeName::primitive("FirstProtocol"),
            ],
            std::slice::from_ref(&constraint),
            BodyEmptiness::Empty,
        );
        assert_eq!(
            heritage_and_where.render_standalone(&swift, 30).unwrap(),
            "class Service:\n    BaseService,\n    FirstProtocol\nwhere T: Comparable {}"
        );
    }

    #[test]
    fn callable_type_aligns_wrapped_hanging_composition_return_under_arrow() {
        let swift = Swift::new();
        let zero_arg = callable_type(
            Vec::new(),
            protocol_composition(vec![
                CodeBlock::of("AlphaProtocol", ()).unwrap(),
                CodeBlock::of("BetaProtocol", ()).unwrap(),
            ]),
            ReturnComposition::HangingComposition,
        );
        assert_eq!(
            zero_arg.render_standalone(&swift, 24).unwrap(),
            "()\n    -> AlphaProtocol\n    & BetaProtocol"
        );

        let one_arg = callable_type(
            vec![CodeBlock::of("AlphaInput", ()).unwrap()],
            prefixed_protocol_composition(
                "some ",
                vec![
                    CodeBlock::of("AlphaProtocol", ()).unwrap(),
                    CodeBlock::of("BetaProtocol", ()).unwrap(),
                ],
            ),
            ReturnComposition::HangingComposition,
        );
        assert_eq!(
            one_arg.render_standalone(&swift, 28).unwrap(),
            "(\n    AlphaInput\n)\n    -> some AlphaProtocol\n    & BetaProtocol"
        );
    }
}
