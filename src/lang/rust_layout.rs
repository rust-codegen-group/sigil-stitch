//! Rust-owned structured layout construction.
//!
//! This module owns Rust delimiter, trailing-comma, trait-bound, header,
//! `where`-clause, and assignment/type-annotation wrapping policies while
//! returning the shared [`CodeBlock`] carrier. The renderer interprets the
//! resulting grammar-neutral [`LayoutBlock`] capsules without inferring Rust
//! syntax from text.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::{
    CandidateEdgeWrap, ChoiceRecipe, CodeNode, CoupledEdgeShape, FallbackTemplate, GroupBinding,
    LayoutBlock, LayoutBreakMode, LayoutForceBreak, LeadingCandidateFit, LeadingCandidateTemplate,
    TrailingCommaPolicy,
};
use crate::lang::layout::{
    LayoutDelimiters, comma_separated, coupled_with_shape, delimited_coupled, ordered_choice,
};
use crate::spec::where_spec::{GenericParamView, WhereConstraint};
use crate::type_name::TypeName;

/// How a single Rust generic type argument should be laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TypeArgumentStyle {
    /// Leaf or simple reference/slice single argument (`Option<String>`,
    /// `Vec<&'a str>`, `Option<()>`): keep `<arg>` attached so enclosing
    /// `:` / `=` breaks first.
    InlineSingle,
    /// Multi-argument or single compound argument (`HashMap<K, V>`,
    /// `Option<HashMap<K, V>>`, `Vec<Option<T>>`, `Option<*const T>`).
    Delimited,
}

/// Punctuation attaching a Rust type to a field or type alias.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AttachedRhsPrefix {
    Equals,
    Colon,
}

impl AttachedRhsPrefix {
    const fn flat(self) -> &'static str {
        match self {
            Self::Equals => " = ",
            Self::Colon => ": ",
        }
    }

    const fn broken(self) -> &'static str {
        match self {
            Self::Equals => " =",
            Self::Colon => ":",
        }
    }
}

/// Whether a Rust type declaration header belongs to a struct/enum or a trait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeclarationHeaderKind {
    StructOrEnum,
    Trait,
}

/// Whether a Rust declaration header is followed by a `where` clause.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WhereClausePresence {
    None,
    HasWhere,
}

/// Whether a Rust declaration body contains members or is empty (`{}`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BodyEmptiness {
    NonEmpty,
    Empty,
}

/// How a Rust `where` clause terminates (`{`, ` {}`, `{\n}`, or `;`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WhereTerminator {
    /// Non-empty braced block (`where\n    T: Clone,\n{`).
    OpenBrace,
    /// Empty struct/enum braced block (`where\n    T: Clone, {}`).
    EmptyBraces,
    /// Empty trait braced block (`where\n    T: Clone,\n{\n}`).
    EmptyTraitBraces,
    /// Semicolon-terminated item such as a newtype or bodiless trait method
    /// (`where\n    T: Clone;`).
    Semicolon,
}

/// Classify how a single Rust generic type argument behaves in `rustfmt`.
pub(crate) fn single_type_argument_style(argument: &TypeName) -> TypeArgumentStyle {
    match argument {
        TypeName::Importable { .. }
        | TypeName::Primitive(_)
        | TypeName::Parameter(_)
        | TypeName::Raw(_)
        | TypeName::Wildcard { .. }
        | TypeName::StringLiteral(_)
        | TypeName::IntegerLiteral(_) => TypeArgumentStyle::InlineSingle,
        TypeName::Tuple(elements) if elements.is_empty() => TypeArgumentStyle::InlineSingle,
        TypeName::Reference { inner, .. } | TypeName::Slice(inner) => {
            single_type_argument_style(inner)
        }
        TypeName::AssociatedType {
            base,
            qualifier: None,
            ..
        } => single_type_argument_style(base),
        TypeName::Pointer(_)
        | TypeName::AssociatedType {
            qualifier: Some(_), ..
        }
        | TypeName::Application { .. }
        | TypeName::Map { .. }
        | TypeName::Array(_)
        | TypeName::ReadonlyArray(_)
        | TypeName::Optional(_)
        | TypeName::Tuple(_)
        | TypeName::Callable { .. }
        | TypeName::ImplTrait { .. }
        | TypeName::DynTrait { .. }
        | TypeName::Union(_)
        | TypeName::Intersection(_)
        | TypeName::StructuralObject(_) => TypeArgumentStyle::Delimited,
    }
}

/// Build a Rust generic type argument list (`<K, V>`).
///
/// Rust allows and `rustfmt` emits trailing commas when generic argument lists
/// wrap across lines.
pub(crate) fn type_arguments(items: Vec<CodeBlock>, style: TypeArgumentStyle) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal("<>".to_owned())],
        };
    }
    if items.len() == 1 {
        let single = items.into_iter().next().expect("single item exists");
        return match style {
            TypeArgumentStyle::InlineSingle => {
                let mut nodes = Vec::with_capacity(single.nodes.len() + 2);
                nodes.push(CodeNode::Literal("<".to_owned()));
                nodes.extend(single.nodes);
                nodes.push(CodeNode::Literal(">".to_owned()));
                CodeBlock { nodes }
            }
            TypeArgumentStyle::Delimited => delimited_coupled(
                LayoutDelimiters::symmetric("<", ">"),
                LayoutBreakMode::Space,
                TrailingCommaPolicy::IfBroken,
                ",",
                single.nodes,
            ),
        };
    }
    delimited_coupled(
        LayoutDelimiters::symmetric("<", ">"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        comma_separated(items),
    )
}

/// Build a Rust tuple type (`()`, `(T,)`, or `(A, B)`).
///
/// Single-element tuples retain their required trailing comma both inline and
/// when wrapped.
pub(crate) fn tuple(items: Vec<CodeBlock>) -> CodeBlock {
    match items.len() {
        0 => CodeBlock {
            nodes: vec![CodeNode::Literal("()".to_owned())],
        },
        1 => {
            let mut nodes = items.into_iter().next().expect("single item exists").nodes;
            nodes.push(CodeNode::Literal(",".to_owned()));
            delimited_coupled(
                LayoutDelimiters::symmetric("(", ")"),
                LayoutBreakMode::Space,
                TrailingCommaPolicy::Never,
                "",
                nodes,
            )
        }
        _ => delimited_coupled(
            LayoutDelimiters::symmetric("(", ")"),
            LayoutBreakMode::Space,
            TrailingCommaPolicy::IfBroken,
            ",",
            comma_separated(items),
        ),
    }
}

/// Build a Rust parenthesized positional payload list (`(T)` or `(A, B)`) used
/// by enum tuple variants, closed-sum positional cases, and newtypes.
pub(crate) fn tuple_payload(types: &[TypeName]) -> CodeBlock {
    if types.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal("()".to_owned())],
        };
    }
    let items = types
        .iter()
        .map(|ty| CodeBlock {
            nodes: vec![CodeNode::TypeRef(ty.clone())],
        })
        .collect();
    delimited_coupled(
        LayoutDelimiters::symmetric("(", ")"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        comma_separated(items),
    )
}

/// Build a Rust `+`-separated trait/lifetime bound list (`A + B + C`).
///
/// When broken, the first bound stays on the current line and each subsequent
/// bound indents by one level with a leading `+ ` prefix, matching `rustfmt`.
pub(crate) fn trait_bounds(items: Vec<CodeBlock>) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock { nodes: Vec::new() };
    }
    if items.len() == 1 {
        return items.into_iter().next().expect("single item exists");
    }
    let mut iter = items.into_iter();
    let first = iter.next().expect("at least two items");
    // Wrap the head bound in `Nested` so `walk_hanging_continuation_standalone`'s
    // `split_first` keeps multi-node first bounds (e.g. `impl Iterator<A, B>`)
    // intact before continuation indentation begins.
    let mut nodes = vec![CodeNode::Nested(first)];
    for item in iter {
        nodes.push(CodeNode::SoftBreak);
        nodes.push(CodeNode::Literal("+ ".to_owned()));
        nodes.extend(item.nodes);
    }
    coupled_with_shape(
        LayoutDelimiters::EMPTY,
        LayoutBreakMode::Space,
        CoupledEdgeShape::HangingContinuation,
        nodes,
    )
}

fn ordered_param_views<'a>(params: &'a [GenericParamView<'a>]) -> Vec<&'a GenericParamView<'a>> {
    params
        .iter()
        .filter(|parameter| parameter.is_lifetime())
        .chain(params.iter().filter(|parameter| !parameter.is_lifetime()))
        .collect()
}

/// Order Rust generic parameters with lifetimes before type parameters and
/// lower each parameter with hanging `+ ` bounds.
pub(crate) fn ordered_generic_params(params: &[GenericParamView<'_>]) -> Vec<CodeBlock> {
    ordered_param_views(params)
        .into_iter()
        .map(|parameter| {
            let mut nodes = vec![CodeNode::Literal(parameter.name().to_owned())];
            if !parameter.bounds().is_empty() {
                nodes.push(CodeNode::Literal(": ".to_owned()));
                let bound_blocks = parameter
                    .bounds()
                    .iter()
                    .map(|bound| CodeBlock {
                        nodes: vec![CodeNode::TypeRef(bound.clone())],
                    })
                    .collect();
                nodes.extend(trait_bounds(bound_blocks).nodes);
            }
            CodeBlock { nodes }
        })
        .collect()
}

/// Build a Rust generic parameter list (`<'a, T: Clone + Send, U>`).
pub(crate) fn generic_parameters(items: Vec<CodeBlock>) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock { nodes: Vec::new() };
    }
    delimited_coupled(
        LayoutDelimiters::symmetric("<", ">"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        comma_separated(items),
    )
}

/// Cascade a break in the leading sibling layout group into the immediately
/// following sibling layout group or choice (for example `fn f<\n    T,\n>(\n    x: T,\n)`
/// or `impl<\n    T,\n> Target<T>\n{`).
pub(crate) fn cascade_break_to_sibling(first: CodeBlock, second: CodeBlock) -> CodeBlock {
    let mut combined = first.nodes;
    combined.extend(second.nodes);
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
        .with_group_binding(GroupBinding::CascadeBreakToTail);
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

/// Build the 4-tier `rustfmt` RHS layout for `pub type Alias = Target;` and
/// `pub field: Type,`:
///
/// 1. Single-line `Flat` (`lhs = Target;`).
/// 2. Break after `=`/`:` with flat RHS (`lhs =\n    Target;`) via `AllLinesFlat`.
/// 3. Keep line 1 attached and let compound RHS break (`lhs = Target<\n    ...,\n>;`)
///    via `AdaptiveFirstLine`.
/// 4. Break after `=`/`:` and break compound RHS (`lhs =\n    Target<\n        ...,\n    >;`).
pub(crate) fn attached_rhs(prefix: AttachedRhsPrefix, rhs: CodeBlock) -> CodeBlock {
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Flat,
                prefix: prefix.flat().to_owned(),
                suffix: String::new(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: prefix.broken().to_owned(),
                suffix: String::new(),
                edge_wrap: CandidateEdgeWrap::HardLineIndented {
                    extra_indent: 1,
                    break_before_suffix: false,
                },
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AdaptiveFirstLine {
                    flat_body_soft_breaks: true,
                },
                prefix: prefix.flat().to_owned(),
                suffix: String::new(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
        ],
        FallbackTemplate {
            prefix: prefix.broken().to_owned(),
            suffix: String::new(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: false,
            },
            trailing_separator: None,
        },
        rhs.nodes,
    )
}

/// Build a Rust function-pointer callable type (`fn(A, B) -> R`).
pub(crate) fn callable(params: Vec<CodeBlock>, return_block: CodeBlock) -> CodeBlock {
    let mut nodes = vec![CodeNode::Literal("fn".to_owned())];
    if params.is_empty() {
        nodes.push(CodeNode::Literal("() -> ".to_owned()));
        nodes.extend(return_block.nodes);
        return CodeBlock { nodes };
    }

    let params_group = delimited_coupled(
        LayoutDelimiters::symmetric("(", ")"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        comma_separated(params),
    );
    let mut tail_nodes = vec![CodeNode::Literal(" -> ".to_owned())];
    tail_nodes.extend(return_block.nodes);

    let mut combined = params_group.nodes;
    combined.extend(tail_nodes);
    let coupled = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
        .with_group_binding(GroupBinding::AdoptDirectChild);
    nodes.push(CodeNode::Layout(coupled));
    CodeBlock { nodes }
}

/// Build a Rust function parameter list coupled with its suffixes, return type,
/// and opening brace, `where` transition, or trailing semicolon.
///
/// - When `where_presence == WhereClausePresence::HasWhere`, `return_type.is_none()`,
///   and `!params.is_empty()`, emits the `where` keyword directly inside the
///   parameter choice so flat parameters emit `)\nwhere` while wrapped parameters
///   emit `) where` (matching `rustfmt`).
/// - Otherwise, when parameters are non-empty, the parameter group adopts the
///   trailing return clause so parameters break before the return type wraps.
/// - When parameters are empty and a return type is present, uses Rust 2024's
///   `AllLinesFlat` return break (`fn f()\n-> ReturnType`) before breaking
///   inside a compound return type.
pub(crate) fn function_params_and_return(
    params: Vec<CodeBlock>,
    suffixes: &[String],
    return_type: Option<TypeName>,
    where_presence: WhereClausePresence,
    tail: CodeBlock,
) -> (CodeBlock, bool) {
    let mut suffix_text = String::new();
    for suffix in suffixes {
        suffix_text.push(' ');
        suffix_text.push_str(suffix);
    }

    if params.is_empty() {
        let mut nodes = Vec::new();
        if let Some(return_type) = return_type {
            let flat_prefix = format!("(){suffix_text} -> ");
            let broken_prefix = format!("(){suffix_text}\n-> ");
            let choice = ordered_choice(
                LayoutBreakMode::Space,
                LayoutForceBreak::Automatic,
                vec![
                    LeadingCandidateTemplate {
                        fit: LeadingCandidateFit::Flat,
                        prefix: flat_prefix.clone(),
                        suffix: String::new(),
                        edge_wrap: CandidateEdgeWrap::None,
                        trailing_separator: None,
                    },
                    LeadingCandidateTemplate {
                        fit: LeadingCandidateFit::AllLinesFlat,
                        prefix: broken_prefix.clone(),
                        suffix: String::new(),
                        edge_wrap: CandidateEdgeWrap::None,
                        trailing_separator: None,
                    },
                    LeadingCandidateTemplate {
                        fit: LeadingCandidateFit::AdaptiveFirstLine {
                            flat_body_soft_breaks: true,
                        },
                        prefix: flat_prefix,
                        suffix: String::new(),
                        edge_wrap: CandidateEdgeWrap::None,
                        trailing_separator: None,
                    },
                ],
                FallbackTemplate {
                    prefix: broken_prefix,
                    suffix: String::new(),
                    edge_wrap: CandidateEdgeWrap::None,
                    trailing_separator: None,
                },
                vec![CodeNode::TypeRef(return_type)],
            );
            nodes.extend(choice.nodes);
            nodes.extend(tail.nodes);
            return (CodeBlock { nodes }, false);
        }
        nodes.push(CodeNode::Literal(format!("(){suffix_text}")));
        nodes.extend(tail.nodes);
        return (CodeBlock { nodes }, false);
    }

    if where_presence == WhereClausePresence::HasWhere && return_type.is_none() {
        let choice = ordered_choice(
            LayoutBreakMode::Space,
            LayoutForceBreak::Automatic,
            vec![LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: "(".to_owned(),
                suffix: format!("){suffix_text}\nwhere"),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            }],
            FallbackTemplate {
                prefix: "(".to_owned(),
                suffix: format!("){suffix_text} where"),
                edge_wrap: CandidateEdgeWrap::HardLineIndented {
                    extra_indent: 1,
                    break_before_suffix: true,
                },
                trailing_separator: Some(",".to_owned()),
            },
            comma_separated(params),
        );
        return (choice, true);
    }

    let params_group = delimited_coupled(
        LayoutDelimiters::symmetric("(", ")"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        comma_separated(params),
    );
    let mut tail_nodes = Vec::new();
    if !suffix_text.is_empty() {
        tail_nodes.push(CodeNode::Literal(suffix_text));
    }
    if let Some(return_type) = return_type {
        tail_nodes.push(CodeNode::Literal(" -> ".to_owned()));
        tail_nodes.push(CodeNode::TypeRef(return_type));
    }
    tail_nodes.extend(tail.nodes);

    if tail_nodes.is_empty() {
        return (params_group, false);
    }

    let mut combined = params_group.nodes;
    combined.extend(tail_nodes);
    let coupled = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
        .with_group_binding(GroupBinding::AdoptDirectChild);
    (
        CodeBlock {
            nodes: vec![CodeNode::Layout(coupled)],
        },
        false,
    )
}

/// Build the generic-parameter, `where`-clause, and opening brace transition
/// for a Rust `struct`, `enum`, `ClosedSum`, or `trait` declaration.
pub(crate) fn declaration_header_and_where(
    kind: DeclarationHeaderKind,
    emptiness: BodyEmptiness,
    type_params: &[GenericParamView<'_>],
    where_constraints: &[WhereConstraint],
) -> CodeBlock {
    let where_presence = if where_constraints.is_empty() {
        WhereClausePresence::None
    } else {
        WhereClausePresence::HasWhere
    };
    let params = ordered_generic_params(type_params);
    let mut nodes = declaration_header_tail(kind, where_presence, emptiness, params).nodes;

    if where_constraints.is_empty() {
        nodes.push(CodeNode::Newline);
    } else {
        let terminator = match (kind, emptiness) {
            (DeclarationHeaderKind::Trait, BodyEmptiness::Empty) => {
                WhereTerminator::EmptyTraitBraces
            }
            (DeclarationHeaderKind::StructOrEnum, BodyEmptiness::Empty) => {
                WhereTerminator::EmptyBraces
            }
            (_, BodyEmptiness::NonEmpty) => WhereTerminator::OpenBrace,
        };
        nodes.extend(where_clause_predicates(where_constraints, terminator).nodes);
    }

    CodeBlock { nodes }
}

/// Build the generic-parameter and `where`/brace transition for a Rust
/// `struct`, `enum`, or `trait` header.
///
/// - With `where`: flat generics emit `>\nwhere`; wrapped generics emit `> where`.
/// - Without `where`, `struct`/`enum`: `{` (or `{}`) stays on the `>` line.
/// - Without `where`, `trait`: flat generics emit `> {` (or `> {}`); wrapped
///   traits move `{` (or `{\n}`) to its own line.
fn declaration_header_tail(
    kind: DeclarationHeaderKind,
    where_presence: WhereClausePresence,
    emptiness: BodyEmptiness,
    params: Vec<CodeBlock>,
) -> CodeBlock {
    let open_brace = match emptiness {
        BodyEmptiness::NonEmpty => "{",
        BodyEmptiness::Empty => "{}",
    };

    if params.is_empty() {
        return match where_presence {
            WhereClausePresence::HasWhere => CodeBlock {
                nodes: vec![CodeNode::Newline, CodeNode::Literal("where".to_owned())],
            },
            WhereClausePresence::None => CodeBlock {
                nodes: vec![CodeNode::Literal(format!(" {open_brace}"))],
            },
        };
    }

    match where_presence {
        WhereClausePresence::HasWhere => ordered_choice(
            LayoutBreakMode::Space,
            LayoutForceBreak::Automatic,
            vec![LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: "<".to_owned(),
                suffix: ">\nwhere".to_owned(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            }],
            FallbackTemplate {
                prefix: "<".to_owned(),
                suffix: "> where".to_owned(),
                edge_wrap: CandidateEdgeWrap::HardLineIndented {
                    extra_indent: 1,
                    break_before_suffix: true,
                },
                trailing_separator: Some(",".to_owned()),
            },
            comma_separated(params),
        ),
        WhereClausePresence::None => match kind {
            DeclarationHeaderKind::Trait => {
                let (flat_suffix, broken_suffix) = match emptiness {
                    BodyEmptiness::NonEmpty => ("> {", ">\n{"),
                    BodyEmptiness::Empty => ("> {}", ">\n{\n}"),
                };
                ordered_choice(
                    LayoutBreakMode::Space,
                    LayoutForceBreak::Automatic,
                    vec![LeadingCandidateTemplate {
                        fit: LeadingCandidateFit::Flat,
                        prefix: "<".to_owned(),
                        suffix: flat_suffix.to_owned(),
                        edge_wrap: CandidateEdgeWrap::None,
                        trailing_separator: None,
                    }],
                    FallbackTemplate {
                        prefix: "<".to_owned(),
                        suffix: broken_suffix.to_owned(),
                        edge_wrap: CandidateEdgeWrap::HardLineIndented {
                            extra_indent: 1,
                            break_before_suffix: true,
                        },
                        trailing_separator: Some(",".to_owned()),
                    },
                    comma_separated(params),
                )
            }
            DeclarationHeaderKind::StructOrEnum => {
                let mut nodes = generic_parameters(params).nodes;
                nodes.push(CodeNode::Literal(format!(" {open_brace}")));
                CodeBlock { nodes }
            }
        },
    }
}

/// Build the structured `rustfmt` header for `impl<...> Target<...> {` or
/// `impl<...> Target<...>\nwhere` using structural renderer indentation and
/// wrappable target type arguments.
pub(crate) fn impl_header(
    type_params: &[GenericParamView<'_>],
    target_name: &str,
    where_presence: WhereClausePresence,
) -> CodeBlock {
    if type_params.is_empty() {
        return match where_presence {
            WhereClausePresence::HasWhere => CodeBlock {
                nodes: vec![
                    CodeNode::Literal(format!("impl {target_name}")),
                    CodeNode::Newline,
                    CodeNode::Literal("where".to_owned()),
                ],
            },
            WhereClausePresence::None => ordered_choice(
                LayoutBreakMode::Space,
                LayoutForceBreak::Automatic,
                vec![
                    LeadingCandidateTemplate {
                        fit: LeadingCandidateFit::Flat,
                        prefix: "impl ".to_owned(),
                        suffix: " {".to_owned(),
                        edge_wrap: CandidateEdgeWrap::None,
                        trailing_separator: None,
                    },
                    LeadingCandidateTemplate {
                        fit: LeadingCandidateFit::AllLinesFlat,
                        prefix: "impl".to_owned(),
                        suffix: "\n{".to_owned(),
                        edge_wrap: CandidateEdgeWrap::HardLineIndented {
                            extra_indent: 1,
                            break_before_suffix: false,
                        },
                        trailing_separator: None,
                    },
                ],
                FallbackTemplate {
                    prefix: "impl ".to_owned(),
                    suffix: " {".to_owned(),
                    edge_wrap: CandidateEdgeWrap::None,
                    trailing_separator: None,
                },
                vec![CodeNode::Literal(target_name.to_owned())],
            ),
        };
    }

    let generic_params = ordered_generic_params(type_params);
    let impl_generics = delimited_coupled(
        LayoutDelimiters::symmetric("impl<", ">"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        comma_separated(generic_params),
    );

    let bare_args: Vec<CodeBlock> = ordered_param_views(type_params)
        .into_iter()
        .map(|parameter| CodeBlock {
            nodes: vec![CodeNode::Literal(parameter.name().to_owned())],
        })
        .collect();
    let mut target_nodes = vec![CodeNode::Literal(target_name.to_owned())];
    target_nodes.extend(type_arguments(bare_args, TypeArgumentStyle::Delimited).nodes);

    match where_presence {
        WhereClausePresence::None => {
            let recipe = ChoiceRecipe::new(
                LayoutBreakMode::Space,
                false,
                vec![
                    LeadingCandidateTemplate {
                        fit: LeadingCandidateFit::AllLinesFlat,
                        prefix: " ".to_owned(),
                        suffix: " {".to_owned(),
                        edge_wrap: CandidateEdgeWrap::None,
                        trailing_separator: None,
                    },
                    LeadingCandidateTemplate {
                        fit: LeadingCandidateFit::AllLinesFlat,
                        prefix: String::new(),
                        suffix: "\n{".to_owned(),
                        edge_wrap: CandidateEdgeWrap::HardLineIndented {
                            extra_indent: 1,
                            break_before_suffix: false,
                        },
                        trailing_separator: None,
                    },
                ],
                FallbackTemplate {
                    prefix: String::new(),
                    suffix: "\n{".to_owned(),
                    edge_wrap: CandidateEdgeWrap::HardLineIndented {
                        extra_indent: 1,
                        break_before_suffix: false,
                    },
                    trailing_separator: None,
                },
            )
            .with_cascade_broken_suffix("\n{");
            let target_choice = CodeBlock {
                nodes: vec![CodeNode::Layout(LayoutBlock::choice(recipe, target_nodes))],
            };
            cascade_break_to_sibling(impl_generics, target_choice)
        }
        WhereClausePresence::HasWhere => {
            let target_choice = ordered_choice(
                LayoutBreakMode::Space,
                LayoutForceBreak::Automatic,
                vec![
                    LeadingCandidateTemplate {
                        fit: LeadingCandidateFit::AllLinesFlat,
                        prefix: " ".to_owned(),
                        suffix: "\nwhere".to_owned(),
                        edge_wrap: CandidateEdgeWrap::None,
                        trailing_separator: None,
                    },
                    LeadingCandidateTemplate {
                        fit: LeadingCandidateFit::AllLinesFlat,
                        prefix: String::new(),
                        suffix: "\nwhere".to_owned(),
                        edge_wrap: CandidateEdgeWrap::HardLineIndented {
                            extra_indent: 1,
                            break_before_suffix: false,
                        },
                        trailing_separator: None,
                    },
                ],
                FallbackTemplate {
                    prefix: String::new(),
                    suffix: "\nwhere".to_owned(),
                    edge_wrap: CandidateEdgeWrap::HardLineIndented {
                        extra_indent: 1,
                        break_before_suffix: false,
                    },
                    trailing_separator: None,
                },
                target_nodes,
            );
            let mut nodes = impl_generics.nodes;
            nodes.extend(target_choice.nodes);
            CodeBlock { nodes }
        }
    }
}

/// Emit the indented predicates and closing transition following a `where`
/// keyword (`\n    T: A + B,\n{`, `\n    T: A + B, {}`, `\n    T: A + B,\n{\n}`,
/// or `\n    T: A + B;`).
pub(crate) fn where_clause_predicates(
    constraints: &[WhereConstraint],
    terminator: WhereTerminator,
) -> CodeBlock {
    let mut nodes = vec![CodeNode::Newline, CodeNode::Indent];
    let last_index = constraints.len().saturating_sub(1);

    for (index, constraint) in constraints.iter().enumerate() {
        nodes.push(CodeNode::TypeRef(constraint.subject().clone()));
        nodes.push(CodeNode::Literal(": ".to_owned()));
        let bound_blocks = constraint
            .bounds()
            .iter()
            .map(|bound| CodeBlock {
                nodes: vec![CodeNode::TypeRef(bound.clone())],
            })
            .collect();
        nodes.extend(trait_bounds(bound_blocks).nodes);

        if index == last_index {
            match terminator {
                WhereTerminator::OpenBrace | WhereTerminator::EmptyTraitBraces => {
                    nodes.push(CodeNode::Literal(",".to_owned()));
                    nodes.push(CodeNode::Newline);
                }
                WhereTerminator::EmptyBraces => {
                    nodes.push(CodeNode::Literal(", {}".to_owned()));
                    nodes.push(CodeNode::Newline);
                }
                WhereTerminator::Semicolon => {
                    nodes.push(CodeNode::Literal(";".to_owned()));
                    nodes.push(CodeNode::Newline);
                }
            }
        } else {
            nodes.push(CodeNode::Literal(",".to_owned()));
            nodes.push(CodeNode::Newline);
        }
    }

    nodes.push(CodeNode::Dedent);
    match terminator {
        WhereTerminator::OpenBrace => {
            nodes.push(CodeNode::Literal("{".to_owned()));
            nodes.push(CodeNode::Newline);
        }
        WhereTerminator::EmptyTraitBraces => {
            nodes.push(CodeNode::Literal("{".to_owned()));
            nodes.push(CodeNode::Newline);
            nodes.push(CodeNode::Literal("}".to_owned()));
            nodes.push(CodeNode::Newline);
        }
        WhereTerminator::EmptyBraces | WhereTerminator::Semicolon => {}
    }
    CodeBlock { nodes }
}
