//! C#-owned structured layout construction.
//!
//! This module owns C#'s Allman-brace `+1x` continuation layout matching
//! `CSharpier 1.4.3` in both 4-space (`CSharp::new()`) and 2-space
//! (`CSharp::new().with_indent("  ")`) styles: coupled `(...)` and `<...>`
//! delimited lists with zero trailing commas, single-argument generic
//! flat-retention rules, 2-tier `: Base, IFoo` base lists (`+1x` first base,
//! `+2x` subsequent bases), mandatory `+1x` `where T : ...` clauses with
//! hanging continuation bounds, 4-tier `= rhs` and 3-tier `=> rhs` attachment,
//! single-collection hugging calls, collapsed empty `{ }` bodies, and
//! structured type/function signatures while returning the shared
//! [`CodeBlock`] carrier.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::{
    CandidateEdgeWrap, CodeNode, FallbackTemplate, LayoutBlock, LayoutBreakMode, LayoutForceBreak,
    LayoutRecipe, LeadingCandidateFit, LeadingCandidateTemplate, TrailingCommaPolicy,
};
use crate::lang::layout::{
    ChoiceSuffixBreak, LayoutDelimiters, cascade_break_to_tail as shared_cascade_break_to_tail,
    comma_separated, delimited_coupled, ordered_choice, prefer_inner_choice,
};
use crate::type_name::TypeName;

/// Whether a C# type declaration body contains members or is empty (` { }`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BodyEmptiness {
    Empty,
    NonEmpty,
}

/// Whether a single generic type argument may break inside `<...>` when it
/// overflows width.
///
/// `CSharpier 1.4.3` keeps single simple arguments (`List<VeryLongType>`) flat
/// while allowing a single nested generic (`List<Dictionary<K, V>>`,
/// `Task<IReadOnlyList<T>>`) to break onto indented lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SingleTypeArgBreak {
    KeepFlat,
    AllowBreak,
}

/// How a C# function or constructor signature terminates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FunctionBodyShape {
    /// Bodyless interface or abstract signature terminated with `;`.
    SignatureOnly,
    /// Empty body collapsed onto the signature tail as ` { }`.
    EmptyBody,
    /// Non-empty body opened on an Allman line (`\n{`).
    NonEmptyBody,
}

/// Whether an attached `= rhs` expression may keep its first line attached
/// while breaking inside a compound RHS (`AdaptiveFirstLine`), or must break
/// directly after `=` before wrapping the RHS (`new Generic<A, B>()`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EqualsInlineBreak {
    AllowFirstLine,
    BreakAfterEqualsFirst,
}

/// Structured inputs for [`type_declaration_header`].
pub(crate) struct TypeHeaderParts<'a> {
    pub(crate) prefix: String,
    pub(crate) type_params: &'a [&'a str],
    pub(crate) bases: Vec<CodeBlock>,
    pub(crate) where_constraints: Vec<(String, Vec<TypeName>)>,
    pub(crate) emptiness: BodyEmptiness,
}

/// Structured inputs for [`function_signature`].
pub(crate) struct FunctionSignatureParts<'a> {
    pub(crate) prefix: String,
    pub(crate) return_type: Option<TypeName>,
    pub(crate) name: &'a str,
    pub(crate) type_params: &'a [&'a str],
    pub(crate) params: Vec<CodeBlock>,
    pub(crate) suffixes: &'a [String],
    pub(crate) where_constraints: Vec<(String, Vec<TypeName>)>,
    pub(crate) body: FunctionBodyShape,
}

/// Return whether a single generic argument type triggers outer `<...>`
/// breaking in `CSharpier 1.4.3`.
pub(crate) fn single_type_arg_break(type_name: &TypeName) -> SingleTypeArgBreak {
    match type_name {
        TypeName::Array(_) | TypeName::ReadonlyArray(_) | TypeName::Application { .. } => {
            SingleTypeArgBreak::AllowBreak
        }
        _ => SingleTypeArgBreak::KeepFlat,
    }
}

/// Build a C# `<...>` generic type argument list (`List<T>`, `Dictionary<K, V>`)
/// with zero trailing commas.
pub(crate) fn type_arguments(items: Vec<CodeBlock>, single_break: SingleTypeArgBreak) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal("<>".to_owned())],
        };
    }
    let items = if single_break == SingleTypeArgBreak::KeepFlat {
        match <[CodeBlock; 1]>::try_from(items) {
            Ok([item]) => {
                let mut nodes = Vec::with_capacity(item.nodes.len() + 2);
                nodes.push(CodeNode::Literal("<".to_owned()));
                nodes.extend(item.nodes);
                nodes.push(CodeNode::Literal(">".to_owned()));
                return CodeBlock { nodes };
            }
            Err(items) => items,
        }
    } else {
        items
    };
    delimited_coupled(
        LayoutDelimiters::symmetric("<", ">"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::Never,
        "",
        comma_separated(items),
    )
}

/// Build a C# value-tuple type (`(A, B)`) with zero trailing commas.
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

/// Build a C# declaration `<...>` type parameter list (`<T>`, `<T, U>`).
///
/// Single type parameters stay flat (`<T>`), matching `CSharpier 1.4.3`;
/// two or more parameters wrap in a coupled `<...>` group with zero trailing
/// commas.
fn type_parameters(names: &[&str]) -> CodeBlock {
    match names {
        [] => CodeBlock { nodes: Vec::new() },
        [single] => CodeBlock {
            nodes: vec![CodeNode::Literal(format!("<{single}>"))],
        },
        many => {
            let items = many
                .iter()
                .map(|name| CodeBlock {
                    nodes: vec![CodeNode::Literal((*name).to_owned())],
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
    }
}

/// Build a C# `(...)` parameter list with zero trailing commas.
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

/// Build one C# method or constructor parameter (`[Type ][readonly ]name[ = default]`).
pub(crate) fn parameter_declaration(
    param_type: Option<TypeName>,
    is_readonly: bool,
    escaped_name: &str,
    default_value: Option<CodeBlock>,
) -> CodeBlock {
    let mut nodes = Vec::new();
    if let Some(ty) = param_type {
        nodes.push(CodeNode::TypeRef(ty));
        nodes.push(CodeNode::Literal(" ".to_owned()));
    }
    if is_readonly {
        nodes.push(CodeNode::Literal("readonly ".to_owned()));
    }
    nodes.push(CodeNode::Literal(escaped_name.to_owned()));
    if let Some(default) = default_value {
        nodes.extend(attached_equals_rhs(default, EqualsInlineBreak::AllowFirstLine).nodes);
    }
    CodeBlock { nodes }
}

/// Rewrite a bare `[a, b, c]` collection expression passed as an initializer
/// (for example via `FieldSpec::initializer(sigil_quote!(CSharp { [...] }))`)
/// so it stays ` = [a, b, c]` when flat and breaks to ` =\n[\n    a,\n    b,\n]`
/// aligned at the declaration's indentation level, matching `CSharpier 1.4.3`.
fn rewrite_bare_collection_after_equals(nodes: &[CodeNode]) -> Option<CodeBlock> {
    match nodes {
        [CodeNode::Layout(layout)] => {
            if let LayoutRecipe::Group(group) = layout.recipe()
                && group.flat_prefix == "["
                && group.flat_suffix == "]"
                && group.broken_prefix == "["
                && group.broken_suffix == "]"
            {
                return Some(delimited_coupled(
                    LayoutDelimiters::asymmetric(" = [", "]", " =\n[", "]"),
                    group.break_mode,
                    group.trailing_comma,
                    group.trailing_separator(),
                    layout.nodes().to_vec(),
                ));
            }
            None
        }
        [CodeNode::Nested(inner)] => rewrite_bare_collection_after_equals(&inner.nodes),
        _ => None,
    }
}

/// Build a C# `= rhs` initializer, assignment, enum discriminant, or parameter
/// default expression matching `CSharpier 1.4.3`.
///
/// With [`EqualsInlineBreak::AllowFirstLine`], the 4-tier candidate order is:
/// 1. `Flat`: `lhs = rhs`
/// 2. `AdaptiveFirstLine`: `lhs = Call(\n    a,\n    b\n)` or `lhs = new Foo\n{\n    ...\n}`
/// 3. `AllLinesFlat`: `lhs =\n    rhs`
/// 4. `Fallback`: `lhs =\n    WrappedRhs`
///
/// With [`EqualsInlineBreak::BreakAfterEqualsFirst`] (used for generic
/// `new Dict<K, V>()` calls with empty arguments), tier 2 is omitted so `=`
/// breaks onto a `+1x` line before `<...>` wraps.
pub(crate) fn attached_equals_rhs(rhs: CodeBlock, inline_break: EqualsInlineBreak) -> CodeBlock {
    let rhs = rhs.for_inline_composition();
    if rhs.contains_opaque_multiline() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal(" = ".to_owned()), CodeNode::Nested(rhs)],
        };
    }
    if let Some(collection) = rewrite_bare_collection_after_equals(&rhs.nodes) {
        return collection;
    }
    let broken_wrap = CandidateEdgeWrap::HardLineIndented {
        extra_indent: 1,
        break_before_suffix: false,
    };
    let mut leading = Vec::with_capacity(3);
    leading.push(LeadingCandidateTemplate {
        fit: LeadingCandidateFit::Flat,
        prefix: " = ".to_owned(),
        suffix: String::new(),
        edge_wrap: CandidateEdgeWrap::None,
        trailing_separator: None,
    });
    if inline_break == EqualsInlineBreak::AllowFirstLine {
        leading.push(LeadingCandidateTemplate {
            fit: LeadingCandidateFit::AdaptiveFirstLine {
                flat_body_soft_breaks: true,
            },
            prefix: " = ".to_owned(),
            suffix: String::new(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        });
    }
    leading.push(LeadingCandidateTemplate {
        fit: LeadingCandidateFit::AllLinesFlat,
        prefix: " =".to_owned(),
        suffix: String::new(),
        edge_wrap: broken_wrap,
        trailing_separator: None,
    });
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        leading,
        FallbackTemplate {
            prefix: " =".to_owned(),
            suffix: String::new(),
            edge_wrap: broken_wrap,
            trailing_separator: None,
        },
        rhs.nodes,
    )
}

/// Build a 3-tier C# `=> rhs` expression body (`Flat` -> `AllLinesFlat(+1x)` ->
/// `Fallback(+1x)`), matching `CSharpier 1.4.3`.
pub(crate) fn attached_arrow_rhs(rhs: CodeBlock) -> CodeBlock {
    let rhs = rhs.for_inline_composition();
    if rhs.contains_opaque_multiline() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal(" => ".to_owned()), CodeNode::Nested(rhs)],
        };
    }
    let broken_wrap = CandidateEdgeWrap::HardLineIndented {
        extra_indent: 1,
        break_before_suffix: false,
    };
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Flat,
                prefix: " => ".to_owned(),
                suffix: String::new(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: " =>".to_owned(),
                suffix: String::new(),
                edge_wrap: broken_wrap,
                trailing_separator: None,
            },
        ],
        FallbackTemplate {
            prefix: " =>".to_owned(),
            suffix: String::new(),
            edge_wrap: broken_wrap,
            trailing_separator: None,
        },
        rhs.nodes,
    )
}

/// Build a C# single-collection hugging call (`Process([\n    a,\n    b,\n])`),
/// keeping `(` attached to `[` when the opening line fits and falling back to
/// an indented broken call otherwise.
pub(crate) fn hugging_call(children: CodeBlock) -> CodeBlock {
    prefer_inner_choice(
        LayoutDelimiters::symmetric("(", ")"),
        ChoiceSuffixBreak::NewLine,
        None,
        LayoutBreakMode::Space,
        children.nodes,
    )
}

/// Build a C# `catch (...) when (...)` filter clause (` when (cond)` when it
/// fits on the `catch` line, or `\n    when (cond)` at `+1x` when it wraps).
pub(crate) fn catch_when_clause(clause: CodeBlock) -> CodeBlock {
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
                extra_indent: 1,
                break_before_suffix: false,
            },
            trailing_separator: None,
        },
        clause.nodes,
    )
}

/// Build an attached C# object, collection, array, `with`, or anonymous
/// initializer (` { A = 1, B = 2 }` when flat, `\n{\n    A = 1,\n    B = 2,\n}`
/// when broken).
///
/// Modeling this as a 2-tier `Choice` allows preceding generic type arguments
/// (`new Dictionary<K, V> { ... }`) to probe flat up to `\n{` so `{ ... }`
/// breaks before `<K, V>` whenever `new Dictionary<K, V>` fits on line 1.
pub(crate) fn attached_initializer(
    children: CodeBlock,
    trailing_comma: TrailingCommaPolicy,
    force_break: LayoutForceBreak,
) -> CodeBlock {
    if children.nodes.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal(" { }".to_owned())],
        };
    }
    let trailing_separator = (trailing_comma != TrailingCommaPolicy::Never).then(|| ",".to_owned());
    ordered_choice(
        LayoutBreakMode::Space,
        force_break,
        vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::Flat,
            prefix: " { ".to_owned(),
            suffix: " }".to_owned(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }],
        FallbackTemplate {
            prefix: "\n{".to_owned(),
            suffix: "}".to_owned(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: true,
            },
            trailing_separator,
        },
        children.nodes,
    )
}

/// Couple a leading generic `new Type<...>` prefix with a trailing attached
/// initializer so breaking `<...>` cascades into breaking `{ ... }`.
pub(crate) fn cascade_break_to_tail(block: CodeBlock) -> CodeBlock {
    shared_cascade_break_to_tail(block)
}

/// Build a C# base list (`: Base, IFoo, IBar`), staying flat on the header line
/// when it fits and breaking `: First` to `+1x` with subsequent bases at `+2x`
/// when it overflows.
fn base_list(bases: Vec<CodeBlock>, suffix: &str) -> CodeBlock {
    let mut iter = bases.into_iter();
    let Some(first) = iter.next() else {
        return if suffix.is_empty() {
            CodeBlock { nodes: Vec::new() }
        } else {
            CodeBlock {
                nodes: vec![CodeNode::Literal(suffix.to_owned())],
            }
        };
    };
    let rest: Vec<CodeBlock> = iter.collect();

    let mut nodes = vec![CodeNode::Literal(": ".to_owned())];
    nodes.extend(first.nodes);
    if !rest.is_empty() {
        nodes.push(CodeNode::Literal(",".to_owned()));
        nodes.push(CodeNode::Indent);
        nodes.push(CodeNode::SoftBreak);
        nodes.extend(comma_separated(rest));
        nodes.push(CodeNode::Dedent);
    }

    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::Flat,
            prefix: " ".to_owned(),
            suffix: suffix.to_owned(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }],
        FallbackTemplate {
            prefix: String::new(),
            suffix: suffix.to_owned(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: false,
            },
            trailing_separator: None,
        },
        nodes,
    )
}

/// Build one or more C# `where T : Bound1, Bound2` clauses.
///
/// `CSharpier 1.4.3` places every `where` clause on its own `+1x` indented line
/// and indents both wrapped sibling bounds and overflowing generic bounds at
/// `+2x` (`+3x` for nested generic arguments), attaching `final_suffix`
/// (`" { }"` or `";"`) to the last clause.
fn where_clauses(constraints: Vec<(String, Vec<TypeName>)>, final_suffix: &str) -> Vec<CodeNode> {
    let clause_count = constraints.len();
    if clause_count == 0 {
        return Vec::new();
    }

    let mut nodes = vec![CodeNode::Indent];
    for (clause_index, (subject, bounds)) in constraints.into_iter().enumerate() {
        let suffix = if clause_index + 1 == clause_count {
            final_suffix
        } else {
            ""
        };
        if bounds.is_empty() {
            continue;
        }

        nodes.push(CodeNode::Newline);
        nodes.push(CodeNode::Literal(format!("where {subject} : ")));
        nodes.push(CodeNode::Indent);
        match <[TypeName; 1]>::try_from(bounds) {
            Ok([single]) => {
                nodes.push(CodeNode::TypeRef(single));
                if !suffix.is_empty() {
                    nodes.push(CodeNode::Literal(suffix.to_owned()));
                }
            }
            Err(many) => {
                let mut group_nodes = comma_separated(
                    many.into_iter()
                        .map(|bound| CodeBlock {
                            nodes: vec![CodeNode::TypeRef(bound)],
                        })
                        .collect(),
                );
                if !suffix.is_empty() {
                    group_nodes.push(CodeNode::Literal(suffix.to_owned()));
                }
                nodes.push(CodeNode::Layout(LayoutBlock::consistent(
                    LayoutBreakMode::Space,
                    "",
                    "",
                    "",
                    "",
                    group_nodes,
                )));
            }
        }
        nodes.push(CodeNode::Dedent);
    }
    nodes.push(CodeNode::Dedent);
    nodes
}

/// Build the opening header of a C# `class`, `struct`, `interface`, or `enum`
/// declaration, including `<T, U>`, `: Base, IFoo`, `where` clauses, and
/// ` { }` (empty) or `\n{` (non-empty Allman opening brace).
pub(crate) fn type_declaration_header(parts: TypeHeaderParts<'_>) -> CodeBlock {
    let TypeHeaderParts {
        prefix,
        type_params,
        bases,
        where_constraints,
        emptiness,
    } = parts;

    let mut nodes = vec![CodeNode::Literal(prefix)];
    if !type_params.is_empty() {
        nodes.extend(type_parameters(type_params).nodes);
    }

    let empty_suffix = match emptiness {
        BodyEmptiness::Empty => " { }",
        BodyEmptiness::NonEmpty => "",
    };
    let has_where = !where_constraints.is_empty();

    if !bases.is_empty() {
        let base_suffix = if has_where { "" } else { empty_suffix };
        nodes.extend(base_list(bases, base_suffix).nodes);
    } else if !has_where && !empty_suffix.is_empty() {
        nodes.push(CodeNode::Literal(empty_suffix.to_owned()));
    }

    if has_where {
        nodes.extend(where_clauses(where_constraints, empty_suffix));
    }

    if emptiness == BodyEmptiness::NonEmpty {
        nodes.push(CodeNode::Newline);
        nodes.push(CodeNode::Literal("{".to_owned()));
    }

    CodeBlock { nodes }
}

/// Build a C# method, interface method, or constructor signature including
/// return type, name, `<T, U>`, `(...)`, suffixes, `where` clauses, and
/// `;` / ` { }` / `\n{`.
pub(crate) fn function_signature(parts: FunctionSignatureParts<'_>) -> CodeBlock {
    let FunctionSignatureParts {
        prefix,
        return_type,
        name,
        type_params,
        params,
        suffixes,
        where_constraints,
        body,
    } = parts;

    let mut nodes = Vec::new();
    if !prefix.is_empty() {
        nodes.push(CodeNode::Literal(prefix));
    }
    if let Some(return_type) = return_type {
        nodes.push(CodeNode::TypeRef(return_type));
        nodes.push(CodeNode::Literal(" ".to_owned()));
    }
    nodes.push(CodeNode::Literal(name.to_owned()));
    if !type_params.is_empty() {
        nodes.extend(type_parameters(type_params).nodes);
    }
    nodes.extend(parameters(params).nodes);
    for suffix in suffixes {
        nodes.push(CodeNode::Literal(format!(" {suffix}")));
    }

    let inline_terminator = match body {
        FunctionBodyShape::SignatureOnly => ";",
        FunctionBodyShape::EmptyBody => " { }",
        FunctionBodyShape::NonEmptyBody => "",
    };
    if where_constraints.is_empty() {
        if !inline_terminator.is_empty() {
            nodes.push(CodeNode::Literal(inline_terminator.to_owned()));
        }
    } else {
        nodes.extend(where_clauses(where_constraints, inline_terminator));
    }

    if body == FunctionBodyShape::NonEmptyBody {
        nodes.push(CodeNode::Newline);
        nodes.push(CodeNode::Literal("{".to_owned()));
    }

    CodeBlock { nodes }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code_block::VerbatimStrArg;
    use crate::lang::csharp::CSharp;

    #[test]
    fn degenerate_containers_render_cleanly() {
        let cs = CSharp::new();
        assert_eq!(
            type_arguments(vec![], SingleTypeArgBreak::KeepFlat)
                .render_standalone(&cs, 80)
                .unwrap(),
            "<>"
        );
        assert_eq!(tuple_type(vec![]).render_standalone(&cs, 80).unwrap(), "()");
        assert_eq!(type_parameters(&[]).render_standalone(&cs, 80).unwrap(), "");
        assert_eq!(
            type_parameters(&["T"]).render_standalone(&cs, 12).unwrap(),
            "<T>"
        );
        assert_eq!(
            type_parameters(&["T", "U"])
                .render_standalone(&cs, 5)
                .unwrap(),
            "<\n    T,\n    U\n>"
        );
        assert_eq!(parameters(vec![]).render_standalone(&cs, 80).unwrap(), "()");
        assert_eq!(
            base_list(vec![], "").render_standalone(&cs, 80).unwrap(),
            ""
        );
        assert_eq!(
            base_list(vec![], " { }")
                .render_standalone(&cs, 80)
                .unwrap(),
            " { }"
        );
        assert!(where_clauses(vec![], "").is_empty());
        assert_eq!(
            CodeBlock {
                nodes: where_clauses(vec![("T".to_owned(), vec![])], ";"),
            }
            .render_standalone(&cs, 80)
            .unwrap(),
            ""
        );
    }

    #[test]
    fn opaque_multiline_values_are_preserved_verbatim() {
        let cs = CSharp::new();
        let opaque = CodeBlock::of("%V", (VerbatimStrArg("line1\nline2".to_owned()),)).unwrap();
        assert_eq!(
            attached_equals_rhs(opaque.clone(), EqualsInlineBreak::AllowFirstLine)
                .render_standalone(&cs, 12)
                .unwrap(),
            " = $\"line1\nline2\""
        );
        assert_eq!(
            attached_arrow_rhs(opaque)
                .render_standalone(&cs, 12)
                .unwrap(),
            " => $\"line1\nline2\""
        );
    }

    #[test]
    fn equals_rhs_tiers_match_csharpier_order() {
        let cs = CSharp::new();
        let call = CodeBlock {
            nodes: vec![
                CodeNode::Literal("CallFoo".to_owned()),
                CodeNode::Nested(parameters(vec![
                    CodeBlock::of("firstArg", ()).unwrap(),
                    CodeBlock::of("secondArg", ()).unwrap(),
                ])),
            ],
        };
        let mut stmt = CodeBlock::builder();
        stmt.add("int x", ());
        stmt.push_nodes(attached_equals_rhs(call.clone(), EqualsInlineBreak::AllowFirstLine).nodes);
        stmt.add(";", ());
        let built = stmt.build().unwrap();

        assert_eq!(
            built.render_standalone(&cs, 80).unwrap(),
            "int x = CallFoo(firstArg, secondArg);"
        );
        assert_eq!(
            built.render_standalone(&cs, 24).unwrap(),
            "int x = CallFoo(\n    firstArg,\n    secondArg\n);"
        );

        let mut no_inline = CodeBlock::builder();
        no_inline.add("var d", ());
        no_inline
            .push_nodes(attached_equals_rhs(call, EqualsInlineBreak::BreakAfterEqualsFirst).nodes);
        no_inline.add(";", ());
        let no_inline = no_inline.build().unwrap();
        assert_eq!(
            no_inline.render_standalone(&cs, 34).unwrap(),
            "var d =\n    CallFoo(firstArg, secondArg);"
        );
    }

    #[test]
    fn parameter_declaration_covers_optional_parts() {
        let cs = CSharp::new();
        let bare = parameter_declaration(None, true, "count", None);
        assert_eq!(bare.render_standalone(&cs, 80).unwrap(), "readonly count");

        let full = parameter_declaration(
            Some(TypeName::primitive("string")),
            false,
            "@class",
            Some(CodeBlock::of("\"ok\"", ()).unwrap()),
        );
        assert_eq!(
            full.render_standalone(&cs, 80).unwrap(),
            "string @class = \"ok\""
        );
    }

    #[test]
    fn function_signature_handles_suffixes_and_two_space_indent() {
        let cs = CSharp::new().with_indent("  ");
        let sig = function_signature(FunctionSignatureParts {
            prefix: String::new(),
            return_type: Some(TypeName::primitive("void")),
            name: "Run",
            type_params: &["T"],
            params: vec![],
            suffixes: &["unsafe".to_owned()],
            where_constraints: vec![(
                "T".to_owned(),
                vec![
                    TypeName::primitive("IComparable"),
                    TypeName::primitive("IEquatable"),
                ],
            )],
            body: FunctionBodyShape::SignatureOnly,
        });
        assert_eq!(
            sig.render_standalone(&cs, 25).unwrap(),
            "void Run<T>() unsafe\n  where T : IComparable,\n    IEquatable;"
        );
    }

    #[test]
    fn catch_when_clause_wraps_at_one_indent() {
        let cs = CSharp::new().with_indent("  ");
        let mut block = CodeBlock::builder();
        block.add("catch (Exception ex)", ());
        block.push_nodes(
            catch_when_clause(CodeBlock::of("when (ex.Message.Length > 0)", ()).unwrap()).nodes,
        );
        let built = block.build().unwrap();
        assert_eq!(
            built.render_standalone(&cs, 80).unwrap(),
            "catch (Exception ex) when (ex.Message.Length > 0)"
        );
        assert_eq!(
            built.render_standalone(&cs, 35).unwrap(),
            "catch (Exception ex)\n  when (ex.Message.Length > 0)"
        );
    }

    #[test]
    fn hugging_call_keeps_collection_attached_when_head_fits() {
        let cs = CSharp::new();
        let inner_col = delimited_coupled(
            LayoutDelimiters::symmetric("[", "]"),
            LayoutBreakMode::Space,
            TrailingCommaPolicy::IfBroken,
            ",",
            comma_separated(vec![
                CodeBlock::of("firstItem", ()).unwrap(),
                CodeBlock::of("secondItem", ()).unwrap(),
            ]),
        );
        let mut call = CodeBlock::builder();
        call.add("Process", ());
        call.push_nodes(hugging_call(inner_col).nodes);
        let built = call.build().unwrap();
        assert_eq!(
            built.render_standalone(&cs, 80).unwrap(),
            "Process([firstItem, secondItem])"
        );
        assert_eq!(
            built.render_standalone(&cs, 20).unwrap(),
            "Process([\n    firstItem,\n    secondItem,\n])"
        );
    }

    #[test]
    fn bare_collection_after_equals_breaks_without_extra_indent() {
        let cs = CSharp::new();
        let inner_col = delimited_coupled(
            LayoutDelimiters::symmetric("[", "]"),
            LayoutBreakMode::Space,
            TrailingCommaPolicy::IfBroken,
            ",",
            comma_separated(vec![
                CodeBlock::of("firstItem", ()).unwrap(),
                CodeBlock::of("secondItem", ()).unwrap(),
            ]),
        );
        let nested_col = CodeBlock {
            nodes: vec![CodeNode::Nested(inner_col)],
        };
        let mut field = CodeBlock::builder();
        field.add("private readonly int[] _arr", ());
        field.push_nodes(attached_equals_rhs(nested_col, EqualsInlineBreak::AllowFirstLine).nodes);
        field.add(";", ());
        let built = field.build().unwrap();
        assert_eq!(
            built.render_standalone(&cs, 80).unwrap(),
            "private readonly int[] _arr = [firstItem, secondItem];"
        );
        assert_eq!(
            built.render_standalone(&cs, 40).unwrap(),
            "private readonly int[] _arr =\n[\n    firstItem,\n    secondItem,\n];"
        );
    }

    #[test]
    fn cascade_break_to_tail_preserves_plain_nodes_and_multi_base_headers() {
        let cs = CSharp::new();
        let plain = cascade_break_to_tail(CodeBlock {
            nodes: vec![
                CodeNode::Literal("head".to_owned()),
                CodeNode::Literal(" tail".to_owned()),
            ],
        });
        assert_eq!(plain.render_standalone(&cs, 80).unwrap(), "head tail");

        let header = type_declaration_header(TypeHeaderParts {
            prefix: "public class Service".to_owned(),
            type_params: &[],
            bases: vec![
                CodeBlock::of("BaseService", ()).unwrap(),
                CodeBlock::of("IFirst", ()).unwrap(),
                CodeBlock::of("ISecond", ()).unwrap(),
            ],
            where_constraints: Vec::new(),
            emptiness: BodyEmptiness::Empty,
        });
        assert_eq!(
            header.render_standalone(&cs, 25).unwrap(),
            "public class Service\n    : BaseService,\n        IFirst,\n        ISecond { }"
        );
    }
}
