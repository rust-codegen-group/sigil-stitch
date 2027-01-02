//! Scala-owned structured layout construction.
//!
//! This module owns Scala 3's layout matching `scalafmt 3.11.5` (with
//! `indent.main = indent.callSite = n` and
//! `indent.defnSite = indent.extendSite = 2 * n`):
//! - `+1x` (`indent.callSite`) coupled `[...]` type applications and `(...)`
//!   annotation argument lists with zero trailing commas;
//! - `+2x` (`indent.defnSite`) `[...]` type parameters, `(...)` function,
//!   constructor, enum-case, tuple-type, and callable-type parameter lists
//!   with zero trailing commas;
//! - `+1x` greedy line-packed `|` union and `&` intersection types breaking
//!   after the operator (`First |\n  Second | Third`);
//! - `+2x` (`indent.extendSite`) `extends Base` / `with Trait` headers that
//!   stay attached to a broken `)`/`]` delimiter and cascade `+2x` into both
//!   generic base arguments and `with` clauses;
//! - 4-tier attached `=`/`<-` RHS (`Flat` -> `AllLinesFlat(+1x)` ->
//!   `AdaptiveFirstLine` -> `Fallback(+1x)`), 2-tier `case ... =>` RHS
//!   (`Flat` -> `Fallback(+1x)`), and 4-tier field `: Type` annotations (with
//!   trailing-underscore `name_ : Type` lexical separation);
//! - 3-tier parameterless `def` / property `: ReturnType` wrapping (`+2x`
//!   before `:` when flat and `AdaptiveFirstLine` overflow);
//! - collapsed empty `{}` bodies on types and functions.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::code_node::{
    CandidateEdgeWrap, CodeNode, CoupledEdgeShape, FallbackTemplate, GroupBinding, LayoutBlock,
    LayoutBreakMode, LayoutForceBreak, LayoutGroupMode, LeadingCandidateFit,
    LeadingCandidateTemplate, TrailingCommaPolicy,
};
use crate::lang::layout::{
    AttachedRhsPrefix, LayoutDelimiters, attached_rhs, comma_separated, coupled_with_shape,
    delimited_coupled, ordered_choice,
};
use crate::spec::annotation_spec::{AnnotationNameRef, AnnotationSpec};
use crate::type_name::TypeName;
use unicode_width::UnicodeWidthStr;

/// Whether a Scala declaration body contains members/statements or is empty (`{}`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BodyEmptiness {
    Empty,
    NonEmpty,
}

/// Whether a type declaration emits empty `()` when no primary constructor
/// parameters are present (`case class Empty()`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EmptyCtorParens {
    Omit,
    Emit,
}

/// Whether a `:` separator needs a leading space because the preceding
/// identifier ends with `_` (Scala lexes `name_:` as one identifier, whereas
/// standalone `_` uses compact `_: Type`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColonStyle {
    Compact,
    Spaced,
}

impl ColonStyle {
    fn for_name(name: &str) -> Self {
        if name.len() > 1 && name.ends_with('_') {
            Self::Spaced
        } else {
            Self::Compact
        }
    }

    const fn flat_prefix(self) -> &'static str {
        match self {
            Self::Compact => "",
            Self::Spaced => " ",
        }
    }

    const fn inline_separator(self) -> &'static str {
        match self {
            Self::Compact => ": ",
            Self::Spaced => " : ",
        }
    }
}

/// Structured inputs for [`type_declaration_header`].
pub(crate) struct TypeHeaderParts {
    pub(crate) prefix: String,
    pub(crate) type_params: Vec<CodeBlock>,
    pub(crate) primary_ctor_params: Vec<CodeBlock>,
    pub(crate) empty_ctor_parens: EmptyCtorParens,
    pub(crate) bases: Vec<TypeName>,
    pub(crate) emptiness: BodyEmptiness,
}

/// Structured inputs for [`function_signature`].
pub(crate) struct FunctionSignatureParts<'a> {
    pub(crate) prefix: String,
    pub(crate) type_params: Vec<CodeBlock>,
    pub(crate) params: Vec<CodeBlock>,
    pub(crate) suffixes: &'a [String],
    pub(crate) return_type: Option<TypeName>,
    pub(crate) terminator: &'a str,
}

fn call_site_delimited(open: &str, close: &str, items: Vec<CodeBlock>) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal(format!("{open}{close}"))],
        };
    }
    delimited_coupled(
        LayoutDelimiters::symmetric(open, close),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::Never,
        "",
        comma_separated(items),
    )
}

/// Build an indent-unit-agnostic `+2x` (`indent.defnSite`) delimited list with
/// zero trailing commas and a closing delimiter on its own line.
///
/// For `(...)` parameter clauses starting with `implicit ` or `using `, keeps
/// the clause modifier attached to the opening `(` when broken
/// (`(implicit\n    ctx: Ctx\n)`), matching `scalafmt 3.11.5`.
pub(crate) fn defn_site_delimited_nodes(
    open: &str,
    close: &str,
    mut nodes: Vec<CodeNode>,
) -> CodeBlock {
    if nodes.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal(format!("{open}{close}"))],
        };
    }
    let (flat_open, broken_open) = extract_clause_modifier_prefix(open, &mut nodes);
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::Flat,
            prefix: flat_open,
            suffix: close.to_owned(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }],
        FallbackTemplate {
            prefix: broken_open,
            suffix: close.to_owned(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 2,
                break_before_suffix: true,
            },
            trailing_separator: None,
        },
        nodes,
    )
}

fn extract_clause_modifier_prefix(open: &str, nodes: &mut Vec<CodeNode>) -> (String, String) {
    if open == "(" {
        let has_more = nodes.len() > 1;
        if let Some(CodeNode::Literal(first)) = nodes.first_mut() {
            for modifier in ["implicit", "using"] {
                let prefix = format!("{modifier} ");
                if let Some(rest) = first.strip_prefix(&prefix)
                    && (!rest.is_empty() || has_more)
                {
                    let rest = rest.to_owned();
                    if rest.is_empty() {
                        nodes.remove(0);
                    } else {
                        *first = rest;
                    }
                    return (format!("({modifier} "), format!("({modifier}"));
                }
            }
        }
    }
    (open.to_owned(), open.to_owned())
}

fn defn_site_delimited(open: &str, close: &str, items: Vec<CodeBlock>) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal(format!("{open}{close}"))],
        };
    }
    defn_site_delimited_nodes(open, close, comma_separated(items))
}

/// Build an adoptable `+2x` (`indent.defnSite`) delimited `Group` whose
/// opening/closing break decision can be shared with a trailing return type or
/// `extends`/`with` clause via `GroupBinding::AdoptDirectChild`.
fn defn_site_group(open: &str, close: &str, items: Vec<CodeBlock>, indent_unit: &str) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal(format!("{open}{close}"))],
        };
    }
    let mut nodes = Vec::new();
    nodes.push(CodeNode::Indent);
    nodes.extend(comma_separated(items));
    nodes.push(CodeNode::Dedent);
    coupled_with_shape(
        LayoutDelimiters::symmetric(open, close),
        LayoutBreakMode::Space,
        CoupledEdgeShape::Enclosed {
            broken_leading_prefix: indent_unit.to_owned(),
        },
        nodes,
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

fn cascade_break_to_sibling(first: CodeBlock, second: CodeBlock) -> CodeBlock {
    let mut combined = first.nodes;
    combined.extend(second.nodes);
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
        .with_group_binding(GroupBinding::CascadeBreakToTail);
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

/// Build a Scala generic type application (`Base[A, B]`) using `+1x`
/// (`indent.callSite`) coupled brackets with zero trailing commas.
pub(crate) fn type_application(base: CodeBlock, items: Vec<CodeBlock>) -> CodeBlock {
    let mut nodes = base.nodes;
    nodes.extend(call_site_delimited("[", "]", items).nodes);
    CodeBlock { nodes }
}

/// Build a Scala built-in generic wrapper type (`Array[T]`, `IArray[T]`,
/// `Map[K, V]`, `Option[T]`, `Tuple1[T]`).
pub(crate) fn type_wrapper(wrapper: &str, items: Vec<CodeBlock>) -> CodeBlock {
    type_application(
        CodeBlock {
            nodes: vec![CodeNode::Literal(wrapper.to_owned())],
        },
        items,
    )
}

/// Build a Scala tuple type (`(A, B, C)`) using `+2x` (`indent.defnSite`)
/// parentheses with zero trailing commas.
pub(crate) fn tuple_type(items: Vec<CodeBlock>) -> CodeBlock {
    defn_site_delimited("(", ")", items)
}

/// Build a parenthesized Scala union type (`(A | B)`) inside an intersection,
/// matching `scalafmt`'s `+1x` grouped type indentation.
pub(crate) fn parenthesized_union_type(inner: CodeBlock) -> CodeBlock {
    call_site_delimited("(", ")", vec![inner])
}

/// Build a parenthesized Scala callable type (`((A, B) => R)`) inside a union
/// or intersection, matching `scalafmt`'s `+2x` function-type indentation.
pub(crate) fn parenthesized_callable_type(inner: CodeBlock) -> CodeBlock {
    defn_site_delimited("(", ")", vec![inner])
}

/// Build a Scala callable type (`(A, B) => Ret`).
///
/// Non-empty parameter lists use an adoptable `+2x` group so parameters break
/// before `=> Ret` overflows.
pub(crate) fn callable_type(
    params: Vec<CodeBlock>,
    return_block: CodeBlock,
    indent_unit: &str,
) -> CodeBlock {
    if params.is_empty() {
        let mut nodes = vec![CodeNode::Literal("() => ".to_owned())];
        nodes.extend(return_block.nodes);
        return CodeBlock { nodes };
    }

    let params_group = defn_site_group("(", ")", params, indent_unit);
    let mut tail = Vec::with_capacity(return_block.nodes.len() + 1);
    tail.push(CodeNode::Literal(" => ".to_owned()));
    tail.extend(return_block.nodes);
    adopt_direct_child(params_group, tail)
}

/// Build a Scala infix union (`A | B`) or intersection (`A & B`) type using
/// greedy line packing after each operator with `+1x` continuation indent
/// (`First |\n  Second | Third`), matching `scalafmt`'s default infix wrapping.
pub(crate) fn infix_type(items: Vec<CodeBlock>, operator: &str) -> CodeBlock {
    let mut iter = items.into_iter();
    let Some(first) = iter.next() else {
        return CodeBlock { nodes: Vec::new() };
    };
    let Some(second) = iter.next() else {
        return first;
    };
    let mut nodes = first.nodes;
    nodes.push(CodeNode::Literal(format!(" {operator}")));
    nodes.push(CodeNode::Indent);
    let mut current = second;
    for next in iter {
        nodes.push(CodeNode::SoftBreak);
        nodes.extend(current.nodes);
        nodes.push(CodeNode::Literal(format!(" {operator}")));
        current = next;
    }
    nodes.push(CodeNode::SoftBreak);
    nodes.extend(current.nodes);
    nodes.push(CodeNode::Dedent);
    CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::new(
            LayoutGroupMode::Independent,
            LayoutBreakMode::Space,
            "",
            "",
            "",
            "",
            nodes,
        ))],
    }
}

/// Build one Scala declaration type parameter (`T`, `F[_]`,
/// `T <: Bound1 with Bound2`, `T: Ordering: Numeric`).
pub(crate) fn type_parameter(
    name: &str,
    kind_suffix: &str,
    upper_bounds: &[TypeName],
    context_bounds: &[TypeName],
) -> CodeBlock {
    let mut nodes = vec![CodeNode::Literal(format!("{name}{kind_suffix}"))];
    if !upper_bounds.is_empty() {
        nodes.push(CodeNode::Literal(" <: ".to_owned()));
        for (index, bound) in upper_bounds.iter().enumerate() {
            if index > 0 {
                nodes.push(CodeNode::Literal(" with ".to_owned()));
            }
            nodes.push(CodeNode::TypeRef(bound.clone()));
        }
    }
    for (index, bound) in context_bounds.iter().enumerate() {
        let separator = if index == 0
            && kind_suffix.is_empty()
            && upper_bounds.is_empty()
            && name.ends_with('_')
        {
            " : "
        } else {
            ": "
        };
        nodes.push(CodeNode::Literal(separator.to_owned()));
        nodes.push(CodeNode::TypeRef(bound.clone()));
    }
    CodeBlock { nodes }
}

/// Build a Scala structured annotation (`@Name` or `@Name(arg1, arg2)`) whose
/// argument list wraps at `+1x` (`indent.callSite`) with zero trailing commas.
fn annotation(spec: &AnnotationSpec) -> CodeBlock {
    let mut nodes = vec![CodeNode::Literal("@".to_owned())];
    match spec.name() {
        AnnotationNameRef::Simple(name) => nodes.push(CodeNode::Literal(name.to_owned())),
        AnnotationNameRef::Importable(ty) => nodes.push(CodeNode::TypeRef(ty.clone())),
    }
    if !spec.arguments().is_empty() {
        let args = spec
            .arguments()
            .iter()
            .map(|arg| CodeBlock {
                nodes: vec![CodeNode::Literal(arg.clone())],
            })
            .collect();
        nodes.extend(call_site_delimited("(", ")", args).nodes);
    }
    CodeBlock { nodes }
}

/// Emit each structured Scala annotation followed by a newline.
pub(crate) fn emit_annotations(block: &mut CodeBlockBuilder, specs: &[AnnotationSpec]) {
    for spec in specs {
        block.push_nodes(annotation(spec).nodes);
        block.add_line();
    }
}

/// Build a Scala `name: Type` (or `name_ : Type` for trailing underscores)
/// inline parameter/payload item.
pub(crate) fn typed_name(escaped_name: String, ty: &TypeName) -> CodeBlock {
    if ty.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal(escaped_name)],
        };
    }
    let sep = ColonStyle::for_name(&escaped_name).inline_separator();
    CodeBlock {
        nodes: vec![
            CodeNode::Literal(format!("{escaped_name}{sep}")),
            CodeNode::TypeRef(ty.clone()),
        ],
    }
}

/// Build one Scala function or primary-constructor parameter
/// (`[vis ][val |var ]name: Type[ = default]`).
pub(crate) fn parameter_item(
    prefix: &str,
    escaped_name: String,
    ty: &TypeName,
    default_value: Option<CodeBlock>,
) -> CodeBlock {
    let mut nodes = Vec::new();
    if !prefix.is_empty() {
        nodes.push(CodeNode::Literal(prefix.to_owned()));
    }
    nodes.extend(typed_name(escaped_name, ty).nodes);
    if let Some(default) = default_value {
        nodes.extend(attached_equals_rhs(default).nodes);
    }
    CodeBlock { nodes }
}

/// Build a 4-tier Scala `= rhs` right-hand side (`Flat` -> `AllLinesFlat(+1x)`
/// -> `AdaptiveFirstLine` -> `Fallback(+1x)`), preserving opaque multiline
/// literals verbatim.
fn attached_equals_rhs(rhs: CodeBlock) -> CodeBlock {
    let rhs = rhs.for_inline_composition();
    if rhs.contains_opaque_multiline() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal(" = ".to_owned()), CodeNode::Nested(rhs)],
        };
    }
    attached_rhs(AttachedRhsPrefix::Equals, rhs)
}

/// Build a Scala `<op> rhs` right-hand side authored in `sigil_quote!`:
/// - `= rhs` and `for`-generator `<- rhs` use 4-tier wrapping
///   (`Flat` -> `AllLinesFlat(+1x)` -> `AdaptiveFirstLine` -> `Fallback(+1x)`);
/// - `match`/`catch` `case ... => rhs` uses 2-tier wrapping (`Flat` ->
///   `Fallback(+1x)`), matching `scalafmt 3.11.5`'s rule that always breaks
///   immediately after `=>` when a `case` body spans multiple lines.
pub(crate) fn attached_operator_rhs(operator: &str, rhs: CodeBlock) -> CodeBlock {
    let rhs = rhs.for_inline_composition();
    let flat_prefix = format!("{operator} ");
    if rhs.contains_opaque_multiline() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal(flat_prefix), CodeNode::Nested(rhs)],
        };
    }
    let broken_wrap = CandidateEdgeWrap::HardLineIndented {
        extra_indent: 1,
        break_before_suffix: false,
    };
    let mut leading = vec![LeadingCandidateTemplate {
        fit: LeadingCandidateFit::Flat,
        prefix: flat_prefix.clone(),
        suffix: String::new(),
        edge_wrap: CandidateEdgeWrap::None,
        trailing_separator: None,
    }];
    if operator != "=>" {
        leading.push(LeadingCandidateTemplate {
            fit: LeadingCandidateFit::AllLinesFlat,
            prefix: operator.to_owned(),
            suffix: String::new(),
            edge_wrap: broken_wrap,
            trailing_separator: None,
        });
        leading.push(LeadingCandidateTemplate {
            fit: LeadingCandidateFit::AdaptiveFirstLine {
                flat_body_soft_breaks: true,
            },
            prefix: flat_prefix,
            suffix: String::new(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        });
    }
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        leading,
        FallbackTemplate {
            prefix: operator.to_owned(),
            suffix: String::new(),
            edge_wrap: broken_wrap,
            trailing_separator: None,
        },
        rhs.nodes,
    )
}

/// Whether a `val`/`var` `: Type` fallback should break before `:` at `+2x`
/// when even `\n    : Type` overflows `maxColumn`.
///
/// Empirically verified against `scalafmt 3.11.5`: breaking before `:` beats
/// staying inline when the column savings `prefix_and_name_width - 2 * indent`
/// reaches `6` (with `= initializer`) or `12` (abstract `val`/`var`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OverflowColonFallback {
    KeepInline,
    BreakBeforeColon,
}

impl OverflowColonFallback {
    fn for_field(
        prefix: &str,
        escaped_name: &str,
        has_initializer: bool,
        indent_unit: &str,
    ) -> Self {
        let lhs_width = UnicodeWidthStr::width(prefix) + UnicodeWidthStr::width(escaped_name);
        let defn_indent_width = UnicodeWidthStr::width(indent_unit).saturating_mul(2);
        let saved_columns = lhs_width.saturating_sub(defn_indent_width);
        let threshold = if has_initializer { 6 } else { 12 };
        if saved_columns >= threshold {
            Self::BreakBeforeColon
        } else {
            Self::KeepInline
        }
    }
}

/// Build a 4-tier `: Type` annotation for Scala `val`/`var` fields:
/// 1. Flat on line 1 (`name: Type` or `name_ : Type`).
/// 2. Broken before `:` at `+2x` if the full type fits flat (`\n    : Type`).
/// 3. Inline compound type opening on line 1 (`name: Map[\n  ...\n]`).
/// 4. Overflow fallback selecting inline vs `+2x` break according to
///    [`OverflowColonFallback`], matching `scalafmt 3.11.5`.
fn field_colon_type(
    style: ColonStyle,
    ty: TypeName,
    overflow_fallback: OverflowColonFallback,
) -> CodeBlock {
    let flat_prefix = style.flat_prefix();
    let broken_wrap = CandidateEdgeWrap::HardLineIndented {
        extra_indent: 2,
        break_before_suffix: false,
    };
    let fallback = match overflow_fallback {
        OverflowColonFallback::KeepInline => FallbackTemplate {
            prefix: flat_prefix.to_owned(),
            suffix: String::new(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        },
        OverflowColonFallback::BreakBeforeColon => FallbackTemplate {
            prefix: String::new(),
            suffix: String::new(),
            edge_wrap: broken_wrap,
            trailing_separator: None,
        },
    };
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Flat,
                prefix: flat_prefix.to_owned(),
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
                prefix: flat_prefix.to_owned(),
                suffix: String::new(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
        ],
        fallback,
        vec![CodeNode::Literal(": ".to_owned()), CodeNode::TypeRef(ty)],
    )
}

/// Build a 3-tier `: ReturnType<terminator>` tail for Scala zero-parameter
/// `def f()` methods and parameterless property getters `def prop`.
///
/// Always breaks before `:` at `+2x` (`indent.defnSite`) when flat and
/// `AdaptiveFirstLine` overflow, matching `scalafmt 3.11.5`.
fn def_colon_return(style: ColonStyle, ty: TypeName, terminator: &str) -> CodeBlock {
    let flat_prefix = style.flat_prefix();
    let broken_wrap = CandidateEdgeWrap::HardLineIndented {
        extra_indent: 2,
        break_before_suffix: false,
    };
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Flat,
                prefix: flat_prefix.to_owned(),
                suffix: terminator.to_owned(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AdaptiveFirstLine {
                    flat_body_soft_breaks: true,
                },
                prefix: flat_prefix.to_owned(),
                suffix: terminator.to_owned(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
        ],
        FallbackTemplate {
            prefix: String::new(),
            suffix: terminator.to_owned(),
            edge_wrap: broken_wrap,
            trailing_separator: None,
        },
        vec![CodeNode::Literal(": ".to_owned()), CodeNode::TypeRef(ty)],
    )
}

/// Build a Scala `val` or `var` member field declaration
/// (`[vis ](val |var )name[: Type][ = initializer]`).
pub(crate) fn field_declaration(
    prefix: String,
    escaped_name: String,
    field_type: &TypeName,
    initializer: Option<CodeBlock>,
    indent_unit: &str,
) -> CodeBlock {
    let overflow_fallback = OverflowColonFallback::for_field(
        &prefix,
        &escaped_name,
        initializer.is_some(),
        indent_unit,
    );
    let mut nodes = vec![CodeNode::Literal(format!("{prefix}{escaped_name}"))];
    if !field_type.is_empty() {
        nodes.extend(
            field_colon_type(
                ColonStyle::for_name(&escaped_name),
                field_type.clone(),
                overflow_fallback,
            )
            .nodes,
        );
    }
    if let Some(init) = initializer {
        nodes.extend(attached_equals_rhs(init).nodes);
    }
    CodeBlock { nodes }
}

/// Build a Scala standalone `extends Base [with Trait]*<brace_suffix>` clause
/// (when not immediately preceded by a breakable `[...]` or `(...)` group).
fn standalone_extends_clause(bases: Vec<TypeName>, brace_suffix: &str) -> CodeBlock {
    let mut iter = bases.into_iter();
    let Some(first_base) = iter.next() else {
        return CodeBlock {
            nodes: vec![CodeNode::Literal(brace_suffix.to_owned())],
        };
    };
    let mut body = vec![
        CodeNode::Literal("extends ".to_owned()),
        CodeNode::TypeRef(first_base),
    ];
    for trait_ty in iter {
        body.push(CodeNode::SoftBreak);
        body.push(CodeNode::Literal("with ".to_owned()));
        body.push(CodeNode::TypeRef(trait_ty));
    }
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::Flat,
            prefix: " ".to_owned(),
            suffix: brace_suffix.to_owned(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }],
        FallbackTemplate {
            prefix: String::new(),
            suffix: brace_suffix.to_owned(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 2,
                break_before_suffix: false,
            },
            trailing_separator: None,
        },
        body,
    )
}

/// Build the ` extends Base [with Trait]*<brace_suffix>` tail adopted onto a
/// preceding `defn_site_group` (`(...)` or `[...]`).
///
/// When the adopted group stays flat, everything renders on one line; when it
/// breaks, `extends Base` stays on the `)`/`]` line while `+2x` conditional
/// indentation applies to `Base[...]` continuations and every `\n    with Trait`.
fn adopted_extends_tail(bases: Vec<TypeName>, brace_suffix: &str) -> Vec<CodeNode> {
    let mut iter = bases.into_iter();
    let Some(first_base) = iter.next() else {
        return vec![CodeNode::Literal(brace_suffix.to_owned())];
    };
    let mut tail = vec![
        CodeNode::Literal(" extends ".to_owned()),
        CodeNode::Indent,
        CodeNode::Indent,
        CodeNode::TypeRef(first_base),
    ];
    for trait_ty in iter {
        tail.push(CodeNode::SoftBreak);
        tail.push(CodeNode::Literal("with ".to_owned()));
        tail.push(CodeNode::TypeRef(trait_ty));
    }
    tail.push(CodeNode::Dedent);
    tail.push(CodeNode::Dedent);
    if !brace_suffix.is_empty() {
        tail.push(CodeNode::Literal(brace_suffix.to_owned()));
    }
    tail
}

/// Build the opening header of a Scala `class`, `case class`, `trait`, or
/// `enum` declaration, including `[T]`, primary constructor `(...)`,
/// `extends Base with Trait`, and `{` / `{}`.
pub(crate) fn type_declaration_header(parts: TypeHeaderParts, indent_unit: &str) -> CodeBlock {
    let TypeHeaderParts {
        prefix,
        type_params,
        primary_ctor_params,
        empty_ctor_parens,
        bases,
        emptiness,
    } = parts;
    let brace_suffix = match emptiness {
        BodyEmptiness::Empty => " {}",
        BodyEmptiness::NonEmpty => " {",
    };

    let mut nodes = vec![CodeNode::Literal(prefix)];

    if bases.is_empty() {
        if !primary_ctor_params.is_empty() {
            if !type_params.is_empty() {
                nodes.extend(defn_site_delimited("[", "]", type_params).nodes);
            }
            nodes.extend(
                adopt_direct_child(
                    defn_site_group("(", ")", primary_ctor_params, indent_unit),
                    vec![CodeNode::Literal(brace_suffix.to_owned())],
                )
                .nodes,
            );
        } else if !type_params.is_empty() {
            let mut tail = Vec::new();
            if empty_ctor_parens == EmptyCtorParens::Emit {
                tail.push(CodeNode::Literal("()".to_owned()));
            }
            tail.push(CodeNode::Literal(brace_suffix.to_owned()));
            nodes.extend(
                adopt_direct_child(defn_site_group("[", "]", type_params, indent_unit), tail).nodes,
            );
        } else {
            if empty_ctor_parens == EmptyCtorParens::Emit {
                nodes.push(CodeNode::Literal("()".to_owned()));
            }
            nodes.push(CodeNode::Literal(brace_suffix.to_owned()));
        }
        return CodeBlock { nodes };
    }

    if !primary_ctor_params.is_empty() {
        let ctor_and_extends = adopt_direct_child(
            defn_site_group("(", ")", primary_ctor_params, indent_unit),
            adopted_extends_tail(bases, brace_suffix),
        );
        if type_params.is_empty() {
            nodes.extend(ctor_and_extends.nodes);
        } else {
            nodes.extend(
                cascade_break_to_sibling(
                    defn_site_delimited("[", "]", type_params),
                    ctor_and_extends,
                )
                .nodes,
            );
        }
        return CodeBlock { nodes };
    }

    if !type_params.is_empty() {
        let mut tail = Vec::new();
        if empty_ctor_parens == EmptyCtorParens::Emit {
            tail.push(CodeNode::Literal("()".to_owned()));
        }
        tail.extend(adopted_extends_tail(bases, brace_suffix));
        nodes.extend(
            adopt_direct_child(defn_site_group("[", "]", type_params, indent_unit), tail).nodes,
        );
        return CodeBlock { nodes };
    }

    if empty_ctor_parens == EmptyCtorParens::Emit {
        nodes.push(CodeNode::Literal("()".to_owned()));
    }
    nodes.extend(standalone_extends_clause(bases, brace_suffix).nodes);
    CodeBlock { nodes }
}

/// Build a Scala `type Name[T] = Target` declaration.
pub(crate) fn type_alias_declaration(
    prefix: String,
    type_params: Vec<CodeBlock>,
    target: TypeName,
) -> CodeBlock {
    let mut nodes = vec![CodeNode::Literal(prefix)];
    if !type_params.is_empty() {
        nodes.extend(defn_site_delimited("[", "]", type_params).nodes);
    }
    nodes.extend(
        attached_equals_rhs(CodeBlock {
            nodes: vec![CodeNode::TypeRef(target)],
        })
        .nodes,
    );
    CodeBlock { nodes }
}

/// Build a Scala `class Name[T](val value: Target)` newtype declaration.
pub(crate) fn newtype_declaration(
    prefix: String,
    type_params: Vec<CodeBlock>,
    target: TypeName,
) -> CodeBlock {
    let mut nodes = vec![CodeNode::Literal(prefix)];
    if !type_params.is_empty() {
        nodes.extend(defn_site_delimited("[", "]", type_params).nodes);
    }
    let param = parameter_item("val ", "value".to_owned(), &target, None);
    nodes.extend(defn_site_delimited("(", ")", vec![param]).nodes);
    CodeBlock { nodes }
}

/// Build a Scala function, method, or auxiliary constructor signature.
pub(crate) fn function_signature(
    parts: FunctionSignatureParts<'_>,
    indent_unit: &str,
) -> CodeBlock {
    let FunctionSignatureParts {
        prefix,
        type_params,
        params,
        suffixes,
        return_type,
        terminator,
    } = parts;

    let mut nodes = vec![CodeNode::Literal(prefix)];

    if params.is_empty() {
        let mut tail = vec![CodeNode::Literal("()".to_owned())];
        for suffix in suffixes {
            tail.push(CodeNode::Literal(format!(" {suffix}")));
        }
        if !type_params.is_empty() {
            if let Some(return_type) = return_type {
                tail.push(CodeNode::Literal(": ".to_owned()));
                tail.push(CodeNode::TypeRef(return_type));
            }
            if !terminator.is_empty() {
                tail.push(CodeNode::Literal(terminator.to_owned()));
            }
            nodes.extend(
                adopt_direct_child(defn_site_group("[", "]", type_params, indent_unit), tail).nodes,
            );
        } else {
            nodes.extend(tail);
            if let Some(return_type) = return_type {
                nodes.extend(def_colon_return(ColonStyle::Compact, return_type, terminator).nodes);
            } else if !terminator.is_empty() {
                nodes.push(CodeNode::Literal(terminator.to_owned()));
            }
        }
    } else {
        if !type_params.is_empty() {
            nodes.extend(defn_site_delimited("[", "]", type_params).nodes);
        }
        let params_group = defn_site_group("(", ")", params, indent_unit);
        let mut tail = Vec::new();
        for suffix in suffixes {
            tail.push(CodeNode::Literal(format!(" {suffix}")));
        }
        if let Some(return_type) = return_type {
            tail.push(CodeNode::Literal(": ".to_owned()));
            tail.push(CodeNode::TypeRef(return_type));
        }
        if !terminator.is_empty() {
            tail.push(CodeNode::Literal(terminator.to_owned()));
        }
        if tail.is_empty() {
            nodes.extend(params_group.nodes);
        } else {
            nodes.extend(adopt_direct_child(params_group, tail).nodes);
        }
    }

    CodeBlock { nodes }
}

/// Build a Scala parameterless getter signature (`[vis ]def name[: Type] = {`).
pub(crate) fn property_getter_signature(
    prefix: String,
    escaped_name: String,
    property_type: &TypeName,
) -> CodeBlock {
    const TERMINATOR: &str = " = {";
    let mut nodes = vec![CodeNode::Literal(format!("{prefix}def {escaped_name}"))];
    if property_type.is_empty() {
        nodes.push(CodeNode::Literal(TERMINATOR.to_owned()));
    } else {
        nodes.extend(
            def_colon_return(
                ColonStyle::for_name(&escaped_name),
                property_type.clone(),
                TERMINATOR,
            )
            .nodes,
        );
    }
    CodeBlock { nodes }
}

/// Build a Scala setter signature (`[vis ]def name_=(param: Type): Unit = {`).
pub(crate) fn property_setter_signature(
    prefix: String,
    raw_name: &str,
    escaped_param: String,
    property_type: TypeName,
    indent_unit: &str,
) -> CodeBlock {
    function_signature(
        FunctionSignatureParts {
            prefix: format!("{prefix}def {raw_name}_="),
            type_params: Vec::new(),
            params: vec![typed_name(escaped_param, &property_type)],
            suffixes: &[],
            return_type: Some(TypeName::primitive("Unit")),
            terminator: " = {",
        },
        indent_unit,
    )
}

/// Build a Scala enum or closed-sum `case Name(...)` payload list at `+2x`
/// (`indent.defnSite`) with zero trailing commas.
pub(crate) fn case_payload(items: Vec<CodeBlock>) -> CodeBlock {
    defn_site_delimited("(", ")", items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code_block::VerbatimStrArg;
    use crate::lang::scala::Scala;

    #[test]
    fn degenerate_containers_render_cleanly_without_panicking() {
        let sc = Scala::new();
        assert_eq!(
            call_site_delimited("[", "]", vec![])
                .render_standalone(&sc, 80)
                .unwrap(),
            "[]"
        );
        assert_eq!(
            defn_site_delimited_nodes("(", ")", vec![])
                .render_standalone(&sc, 80)
                .unwrap(),
            "()"
        );
        assert_eq!(
            defn_site_delimited("(", ")", vec![])
                .render_standalone(&sc, 80)
                .unwrap(),
            "()"
        );
        assert_eq!(
            defn_site_group("(", ")", vec![], "  ")
                .render_standalone(&sc, 80)
                .unwrap(),
            "()"
        );
        assert_eq!(
            standalone_extends_clause(vec![], " {}")
                .render_standalone(&sc, 80)
                .unwrap(),
            " {}"
        );
        assert_eq!(
            CodeBlock {
                nodes: adopted_extends_tail(vec![], " {}")
            }
            .render_standalone(&sc, 80)
            .unwrap(),
            " {}"
        );
        assert_eq!(
            typed_name("inferred".to_owned(), &TypeName::primitive(""))
                .render_standalone(&sc, 80)
                .unwrap(),
            "inferred"
        );
    }

    #[test]
    fn opaque_multiline_rhs_stays_verbatim() {
        let sc = Scala::new();
        let opaque = CodeBlock::of("%V", (VerbatimStrArg("line1\nline2".to_owned()),)).unwrap();
        assert_eq!(
            attached_equals_rhs(opaque.clone())
                .render_standalone(&sc, 12)
                .unwrap(),
            " = s\"line1\nline2\""
        );
        assert_eq!(
            attached_operator_rhs("<-", opaque)
                .render_standalone(&sc, 12)
                .unwrap(),
            "<- s\"line1\nline2\""
        );
    }

    #[test]
    fn type_parameter_handles_trailing_underscore_context_bound() {
        let sc = Scala::new();
        let block = type_parameter(
            "T_",
            "",
            &[],
            &[
                TypeName::primitive("Ordering"),
                TypeName::primitive("Numeric"),
            ],
        );
        assert_eq!(
            block.render_standalone(&sc, 80).unwrap(),
            "T_ : Ordering: Numeric"
        );
    }

    #[test]
    fn function_signature_with_suffixes_and_empty_terminator() {
        let sc = Scala::new();
        let suffixes = vec!["/* note */".to_owned()];
        let empty_params = function_signature(
            FunctionSignatureParts {
                prefix: "def work".to_owned(),
                type_params: vec![],
                params: vec![],
                suffixes: &suffixes,
                return_type: None,
                terminator: "",
            },
            "  ",
        );
        assert_eq!(
            empty_params.render_standalone(&sc, 80).unwrap(),
            "def work() /* note */"
        );

        let no_tail = function_signature(
            FunctionSignatureParts {
                prefix: "def work".to_owned(),
                type_params: vec![],
                params: vec![typed_name("x".to_owned(), &TypeName::primitive("Int"))],
                suffixes: &[],
                return_type: None,
                terminator: "",
            },
            "  ",
        );
        assert_eq!(
            no_tail.render_standalone(&sc, 80).unwrap(),
            "def work(x: Int)"
        );

        let with_suffix = function_signature(
            FunctionSignatureParts {
                prefix: "def work".to_owned(),
                type_params: vec![],
                params: vec![typed_name("x".to_owned(), &TypeName::primitive("Int"))],
                suffixes: &suffixes,
                return_type: Some(TypeName::primitive("Unit")),
                terminator: " = {}",
            },
            "  ",
        );
        assert_eq!(
            with_suffix.render_standalone(&sc, 80).unwrap(),
            "def work(x: Int) /* note */: Unit = {}"
        );
    }

    #[test]
    fn property_getter_handles_untyped() {
        let sc = Scala::new();
        let untyped =
            property_getter_signature(String::new(), "value".to_owned(), &TypeName::primitive(""));
        assert_eq!(untyped.render_standalone(&sc, 80).unwrap(), "def value = {");
    }

    #[test]
    fn type_declaration_header_handles_empty_ctor_parens_with_type_params_and_extends() {
        let sc = Scala::new();
        let header = type_declaration_header(
            TypeHeaderParts {
                prefix: "case class Box".to_owned(),
                type_params: vec![type_parameter("T", "", &[], &[])],
                primary_ctor_params: vec![],
                empty_ctor_parens: EmptyCtorParens::Emit,
                bases: vec![TypeName::primitive("Base")],
                emptiness: BodyEmptiness::Empty,
            },
            "  ",
        );
        assert_eq!(
            header.render_standalone(&sc, 80).unwrap(),
            "case class Box[T]() extends Base {}"
        );
    }

    #[test]
    fn defn_site_delimited_keeps_implicit_and_using_attached_when_broken() {
        let sc = Scala::new();
        let implicit_clause = defn_site_delimited(
            "(",
            ")",
            vec![CodeBlock {
                nodes: vec![CodeNode::Literal(
                    "implicit ctx: ExecutionContext".to_owned(),
                )],
            }],
        );
        assert_eq!(
            implicit_clause.render_standalone(&sc, 80).unwrap(),
            "(implicit ctx: ExecutionContext)"
        );
        assert_eq!(
            implicit_clause.render_standalone(&sc, 20).unwrap(),
            "(implicit\n    ctx: ExecutionContext\n)"
        );

        let using_split_nodes = defn_site_delimited(
            "(",
            ")",
            vec![CodeBlock {
                nodes: vec![
                    CodeNode::Literal("using ".to_owned()),
                    CodeNode::Literal("ord: Ordering[String]".to_owned()),
                ],
            }],
        );
        assert_eq!(
            using_split_nodes.render_standalone(&sc, 80).unwrap(),
            "(using ord: Ordering[String])"
        );
        assert_eq!(
            using_split_nodes.render_standalone(&sc, 20).unwrap(),
            "(using\n    ord: Ordering[String]\n)"
        );

        let plain_param = defn_site_delimited(
            "(",
            ")",
            vec![CodeBlock {
                nodes: vec![CodeNode::Literal("using: ExecutionContext".to_owned())],
            }],
        );
        assert_eq!(
            plain_param.render_standalone(&sc, 20).unwrap(),
            "(\n    using: ExecutionContext\n)"
        );
    }

    #[test]
    fn infix_type_packs_greedily_and_handles_degenerate_counts() {
        let sc = Scala::new();
        assert_eq!(
            infix_type(vec![], "|").render_standalone(&sc, 80).unwrap(),
            ""
        );
        assert_eq!(
            infix_type(
                vec![CodeBlock {
                    nodes: vec![CodeNode::Literal("Only".to_owned())],
                }],
                "|"
            )
            .render_standalone(&sc, 80)
            .unwrap(),
            "Only"
        );

        let three = infix_type(
            vec![
                CodeBlock {
                    nodes: vec![CodeNode::Literal("FirstMember".to_owned())],
                },
                CodeBlock {
                    nodes: vec![CodeNode::Literal("SecondMember".to_owned())],
                },
                CodeBlock {
                    nodes: vec![CodeNode::Literal("ThirdMember".to_owned())],
                },
            ],
            "|",
        );
        assert_eq!(
            three.render_standalone(&sc, 80).unwrap(),
            "FirstMember | SecondMember | ThirdMember"
        );
        assert_eq!(
            three.render_standalone(&sc, 32).unwrap(),
            "FirstMember | SecondMember |\n  ThirdMember"
        );
        assert_eq!(
            three.render_standalone(&sc, 20).unwrap(),
            "FirstMember |\n  SecondMember |\n  ThirdMember"
        );
    }
}
