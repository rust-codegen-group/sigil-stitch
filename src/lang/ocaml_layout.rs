//! OCaml-owned structured layout construction.
//!
//! This module owns OCaml's structured layout matching `ocamlformat 0.30.0`
//! (`--profile=default`):
//! - record type declarations (`type person = { name : string; age : int }`
//!   flat vs `type person = {\n  name : string;\n  age : int;\n}` broken,
//!   with OCamldoc attached after `;` on fields and after the declaration for
//!   records and type aliases);
//! - variant and `ClosedSum` declarations (`type color = Red | Green | Blue`
//!   flat vs leading `| ` on every constructor including the first when broken,
//!   width-aware inline record payloads, and post-constructor OCamldoc);
//! - coupled type parameter lists (`type ('a, 'b) box = ...`) with zero
//!   trailing commas and 3-tier attached `= rhs` aliases;
//! - structured type expressions (`a * b` tuples with leading `* `,
//!   `a -> b -> c` callables with trailing ` ->`, single-argument postfix
//!   applications, and adopted multi-argument `( a,\n  b )\nconstr` /
//!   `( k,\n  v )\nHashtbl.t` applications);
//! - greedy `+2x`-indented curried function signatures (`break-fun-decl=wrap`,
//!   `break-colon=after`) cascading header breaks into the body;
//! - macro-quoted lists (`[ ... ]`), arrays (`[| ... |]`), record literals and
//!   updates (`{ ... }`), tuples (`(a, b)`), pipe chains (`|>`), and attached
//!   `let ... = rhs [in]` expressions.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::{
    CandidateEdgeWrap, CodeNode, CoupledEdgeShape, FallbackTemplate, LayoutBlock, LayoutBreakMode,
    LayoutForceBreak, LeadingCandidateFit, LeadingCandidateTemplate, TrailingCommaPolicy,
};
use crate::error::SigilStitchError;
use crate::lang::RendererLang;
use crate::lang::layout::{
    LayoutDelimiters, cascade_break_to_tail, comma_separated, coupled_with_shape,
    delimited_coupled, ordered_choice,
};
use crate::lang::ocaml::{OCaml, OcamlAttachedRhsKind, OcamlCollectionKind};
use crate::type_name::TypeName;

/// One validated OCaml record field ready for layout lowering.
pub(crate) struct RecordFieldParts {
    pub(crate) escaped_name: String,
    pub(crate) field_type: TypeName,
    pub(crate) doc: Option<String>,
}

/// Structured inputs for [`function_declaration`].
pub(crate) struct FunctionParts<'a> {
    pub(crate) name: &'a str,
    pub(crate) params: Vec<CodeBlock>,
    pub(crate) suffixes: &'a [String],
    pub(crate) return_type: Option<TypeName>,
    pub(crate) body: CodeBlock,
}

/// Return whether an OCaml compound type (`a * b` tuple or `a -> b` callable)
/// must be parenthesized when nested inside a single-argument type application,
/// tuple element, or variant positional payload.
pub(crate) fn needs_compound_parens(type_name: &TypeName) -> bool {
    matches!(type_name, TypeName::Tuple(elements) if elements.len() > 1)
        || matches!(type_name, TypeName::Callable { .. })
}

struct ThreeTierDelimiters<'a> {
    flat_prefix: &'a str,
    flat_suffix: &'a str,
    broken_prefix: &'a str,
    broken_suffix: &'a str,
    extra_indent: usize,
    break_before_suffix: bool,
    broken_trailing_separator: Option<&'a str>,
}

fn three_tier_choice(delimiters: ThreeTierDelimiters<'_>, nodes: Vec<CodeNode>) -> CodeBlock {
    let edge_wrap = CandidateEdgeWrap::HardLineIndented {
        extra_indent: delimiters.extra_indent,
        break_before_suffix: delimiters.break_before_suffix,
    };
    let trailing_separator = delimiters.broken_trailing_separator.map(str::to_owned);
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Flat,
                prefix: delimiters.flat_prefix.to_owned(),
                suffix: delimiters.flat_suffix.to_owned(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: delimiters.broken_prefix.to_owned(),
                suffix: delimiters.broken_suffix.to_owned(),
                edge_wrap,
                trailing_separator: trailing_separator.clone(),
            },
        ],
        FallbackTemplate {
            prefix: delimiters.broken_prefix.to_owned(),
            suffix: delimiters.broken_suffix.to_owned(),
            edge_wrap,
            trailing_separator,
        },
        nodes,
    )
}

/// Build an OCaml tuple type (`a * b * c` flat vs `a\n* b\n* c` broken).
pub(crate) fn tuple_type(items: Vec<CodeBlock>) -> CodeBlock {
    let mut nodes = Vec::new();
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            nodes.push(CodeNode::SoftBreak);
            nodes.push(CodeNode::Literal("* ".to_owned()));
        }
        nodes.extend(item.nodes);
    }
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", nodes);
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

/// Build an OCaml curried callable type (`a -> b -> c` flat vs
/// `a ->\nb ->\nc` broken).
pub(crate) fn callable_type(items: Vec<CodeBlock>) -> CodeBlock {
    let mut nodes = Vec::new();
    let count = items.len();
    for (index, item) in items.into_iter().enumerate() {
        nodes.extend(item.nodes);
        if index + 1 < count {
            nodes.push(CodeNode::Literal(" ->".to_owned()));
            nodes.push(CodeNode::SoftBreak);
        }
    }
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", nodes);
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

/// Build a single-argument postfix type application (`arg constr` flat vs
/// `arg\nconstr` broken).
pub(crate) fn single_type_application(arg: CodeBlock, base: CodeBlock) -> CodeBlock {
    let mut nodes = arg.nodes;
    nodes.push(CodeNode::SoftBreak);
    nodes.extend(base.nodes);
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", nodes);
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

/// Build the comma-separated, `+1x`-indented node sequence shared by
/// [`multi_type_application`] and [`padded_tuple_group`].
fn padded_tuple_nodes(items: Vec<CodeBlock>) -> Vec<CodeNode> {
    let item_count = items.len();
    let mut nodes = Vec::new();
    for (index, item) in items.into_iter().enumerate() {
        if index == 1 {
            nodes.push(CodeNode::Indent);
        }
        if index > 0 {
            nodes.push(CodeNode::SoftBreak);
        }
        nodes.extend(item.nodes);
        if index + 1 < item_count {
            nodes.push(CodeNode::Literal(",".to_owned()));
        }
    }
    if item_count > 1 {
        nodes.push(CodeNode::Dedent);
    }
    nodes
}

/// Extract a single-line static constructor suffix when a multi-argument type
/// base carries no unqualified import side effect (`Literal`, `Primitive`,
/// single-line `Raw`, `Parameter`, or non-reserved qualified `NameRef`), so
/// `(a, b)` and the trailing constructor break together as one choice.
///
/// Unqualified `TypeName::Importable` stays as `CodeNode::TypeRef` so
/// `import_collector` still emits `open Module`.
fn extract_static_base_text(base: &CodeBlock) -> Option<String> {
    let text = match base.nodes.as_slice() {
        [CodeNode::Literal(text)] => text.as_str(),
        [CodeNode::NameRef(name)] if !crate::lang::ocaml::is_reserved_word(name) => name.as_str(),
        [
            CodeNode::TypeRef(
                TypeName::Primitive(text) | TypeName::Raw(text) | TypeName::Parameter(text),
            ),
        ] => text.as_str(),
        _ => return None,
    };
    (!text.contains(['\r', '\n'])).then(|| text.to_owned())
}

/// Build a multi-argument postfix type application (`(a, b) constr` flat vs
/// `( a,\n  b )\nconstr` broken) where both the argument group and the trailing
/// constructor break together as one choice without embedded line breaks in
/// delimiter text.
pub(crate) fn multi_type_application(args: Vec<CodeBlock>, base: CodeBlock) -> CodeBlock {
    if let Some(base_text) = extract_static_base_text(&base) {
        let mut nodes = padded_tuple_nodes(args);
        // Trailing `SoftBreak` lets `trailing_separator` place `)` / ` )`
        // right before the space/newline preceding `base_text` with zero
        // embedded line breaks in any delimiter string.
        nodes.push(CodeNode::SoftBreak);
        return ordered_choice(
            LayoutBreakMode::Space,
            LayoutForceBreak::Automatic,
            vec![LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Flat,
                prefix: "(".to_owned(),
                suffix: base_text.clone(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: Some(")".to_owned()),
            }],
            FallbackTemplate {
                prefix: "( ".to_owned(),
                suffix: base_text,
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: Some(" )".to_owned()),
            },
            nodes,
        );
    }
    let args_group = padded_tuple_group(args);
    let mut nodes = args_group.nodes;
    nodes.push(CodeNode::SoftBreak);
    nodes.extend(base.nodes);
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", nodes);
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

/// Build an OCaml parenthesized comma sequence (`(a, b)` flat vs
/// `( a,\n  b )` broken) with zero trailing commas.
fn padded_tuple_group(items: Vec<CodeBlock>) -> CodeBlock {
    let nodes = padded_tuple_nodes(items);
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "(", ")", "( ", " )", nodes);
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

/// Build OCaml declaration type parameters (`""`, `"'a "`, or coupled
/// `"('a, 'b) "` with zero trailing commas).
pub(crate) fn type_parameters(params: Vec<String>) -> CodeBlock {
    match params.as_slice() {
        [] => CodeBlock { nodes: Vec::new() },
        [single] => CodeBlock {
            nodes: vec![CodeNode::Literal(format!("{single} "))],
        },
        _ => {
            let items: Vec<CodeBlock> = params
                .into_iter()
                .map(|param| CodeBlock {
                    nodes: vec![CodeNode::Literal(param)],
                })
                .collect();
            let mut nodes = delimited_coupled(
                LayoutDelimiters::symmetric("(", ")"),
                LayoutBreakMode::Space,
                TrailingCommaPolicy::Never,
                "",
                comma_separated(items),
            )
            .nodes;
            nodes.push(CodeNode::Literal(" ".to_owned()));
            CodeBlock { nodes }
        }
    }
}

/// Build an ordered attached-RHS layout for OCaml `= rhs`, `= rhs in`,
/// `val ... : type`, and `Constructor { ... }` expressions.
pub(crate) fn attached_rhs(rhs: CodeBlock, kind: OcamlAttachedRhsKind) -> CodeBlock {
    match kind {
        OcamlAttachedRhsKind::Equals => three_tier_choice(
            ThreeTierDelimiters {
                flat_prefix: " = ",
                flat_suffix: "",
                broken_prefix: " =",
                broken_suffix: "",
                extra_indent: 1,
                break_before_suffix: false,
                broken_trailing_separator: None,
            },
            rhs.nodes,
        ),
        OcamlAttachedRhsKind::EqualsWithIn => three_tier_choice(
            ThreeTierDelimiters {
                flat_prefix: " = ",
                flat_suffix: " in",
                broken_prefix: " =",
                broken_suffix: "in",
                extra_indent: 1,
                break_before_suffix: true,
                broken_trailing_separator: None,
            },
            rhs.nodes,
        ),
        OcamlAttachedRhsKind::Colon => three_tier_choice(
            ThreeTierDelimiters {
                flat_prefix: " : ",
                flat_suffix: "",
                broken_prefix: " :",
                broken_suffix: "",
                extra_indent: 1,
                break_before_suffix: false,
                broken_trailing_separator: None,
            },
            rhs.nodes,
        ),
        OcamlAttachedRhsKind::ConstructorArg => ordered_choice(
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
            rhs.nodes,
        ),
    }
}

/// Build a 3-tier `name : Type[suffix]` record field declaration whose type
/// wraps at `+1x` after `:` when overflowing.
pub(crate) fn record_field(name: &str, field_type: TypeName, suffix: &str) -> CodeBlock {
    let mut nodes = vec![CodeNode::Literal(name.to_owned())];
    let rhs = three_tier_choice(
        ThreeTierDelimiters {
            flat_prefix: " : ",
            flat_suffix: suffix,
            broken_prefix: " :",
            broken_suffix: suffix,
            extra_indent: 1,
            break_before_suffix: false,
            broken_trailing_separator: None,
        },
        vec![CodeNode::TypeRef(field_type)],
    );
    nodes.extend(rhs.nodes);
    CodeBlock { nodes }
}

/// Build a post-item OCamldoc suffix (`  (** doc *)` flat vs `\n    (** doc *)`
/// at `+2x` relative to the owning field or variant constructor).
pub(crate) fn item_doc_suffix(doc: &str) -> CodeBlock {
    let multiline = doc.contains('\n');
    let force_break = if multiline {
        LayoutForceBreak::Forced
    } else {
        LayoutForceBreak::Automatic
    };
    ordered_choice(
        LayoutBreakMode::Space,
        force_break,
        vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::Flat,
            prefix: "  ".to_owned(),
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
        vec![CodeNode::Literal(doc.to_owned())],
    )
}

/// Indent every non-empty line of a multiline doc comment by `indent` so it
/// renders cleanly inside a `ChoiceRecipe` trailing separator.
fn indent_doc_for_broken_field(doc: &str, indent: &str) -> String {
    let mut out = String::with_capacity(doc.len() + indent.len() * 4);
    for (index, line) in doc.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        if !line.is_empty() {
            out.push_str(indent);
            out.push_str(line);
        }
    }
    out
}

/// Return whether a `TypeName` lowers to a single unbreakable atomic token
/// in OCaml (`string`, `int`, `'a`, `Mod.t`), so a documented last record field
/// will not break `name :\n    string` before wrapping its trailing doc comment.
fn is_atomic_ocaml_type(type_name: &TypeName) -> bool {
    matches!(
        type_name,
        TypeName::Primitive(_)
            | TypeName::Parameter(_)
            | TypeName::Raw(_)
            | TypeName::Importable { .. }
    )
}

/// Build a complete record type body (` { a : int; b : string }` flat vs
/// ` {\n  a : int;\n  b : string;\n}` broken) with `{` always on the
/// `type ... =` line.
pub(crate) fn record_type_body(
    fields: Vec<RecordFieldParts>,
    extra_members: Vec<CodeBlock>,
    indent_unit: &str,
) -> CodeBlock {
    let has_extra = !extra_members.is_empty();
    let field_count = fields.len();
    let last_doc = if !has_extra {
        fields.last().and_then(|field| field.doc.clone())
    } else {
        None
    };
    let last_field_atomic = fields
        .last()
        .is_some_and(|field| is_atomic_ocaml_type(&field.field_type));

    let mut nodes = Vec::new();
    for (index, field) in fields.into_iter().enumerate() {
        let is_last_field = index + 1 == field_count && !has_extra;
        if index > 0 {
            nodes.push(CodeNode::SoftBreak);
        }
        if is_last_field && last_doc.is_some() && is_atomic_ocaml_type(&field.field_type) {
            nodes.push(CodeNode::Literal(format!("{} : ", field.escaped_name)));
            nodes.push(CodeNode::TypeRef(field.field_type));
            continue;
        }
        let semi = if is_last_field { "" } else { ";" };
        let field_block = record_field(&field.escaped_name, field.field_type, semi);
        if !is_last_field && let Some(doc) = field.doc {
            let mut field_nodes = field_block.nodes.into_iter();
            if let Some(name_node) = field_nodes.next() {
                nodes.push(name_node);
            }
            let mut coupled: Vec<CodeNode> = field_nodes.collect();
            coupled.extend(item_doc_suffix(&doc).nodes);
            nodes.extend(cascade_break_to_tail(CodeBlock { nodes: coupled }).nodes);
        } else {
            nodes.extend(field_block.nodes);
        }
    }
    for (index, member) in extra_members.into_iter().enumerate() {
        if field_count > 0 || index > 0 {
            nodes.push(CodeNode::SoftBreak);
        }
        let trimmed = member.__sigil_trim_trailing_newline();
        nodes.extend(trimmed.nodes);
    }

    if let Some(doc) = last_doc {
        let multiline = doc.contains('\n');
        let double_indent = indent_unit.repeat(2);
        let broken_doc_sep = format!(";\n{}", indent_doc_for_broken_field(&doc, &double_indent));
        let force_break = if multiline {
            LayoutForceBreak::Forced
        } else {
            LayoutForceBreak::Automatic
        };
        let mut leading = vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::Flat,
            prefix: " { ".to_owned(),
            suffix: format!("  {doc} }}"),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }];
        if field_count == 1 {
            // Single documented field: `AllLinesFlat` keeps `name : Type;  (** doc *)`
            // on one indented line whenever it fits, before moving `(** doc *)` onto
            // its own indented line (`Fallback`) rather than breaking `Type` first.
            leading.push(LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: " {".to_owned(),
                suffix: "}".to_owned(),
                edge_wrap: CandidateEdgeWrap::HardLineIndented {
                    extra_indent: 1,
                    break_before_suffix: true,
                },
                trailing_separator: Some(format!(";  {doc}")),
            });
        } else if last_field_atomic {
            // Multi-field record whose last field is atomic: `Adaptive` safely
            // keeps `name : T;  (** doc *)` on one line without risking breaking
            // `T` across lines ahead of `(** doc *)`. For compound last fields,
            // fall directly to placing `(** doc *)` on its own indented line so
            // the field's `TypeName` never splits ahead of its doc comment.
            leading.push(LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Adaptive {
                    flat_body_soft_breaks: false,
                },
                prefix: " {".to_owned(),
                suffix: "}".to_owned(),
                edge_wrap: CandidateEdgeWrap::HardLineIndented {
                    extra_indent: 1,
                    break_before_suffix: true,
                },
                trailing_separator: Some(format!(";  {doc}")),
            });
        }
        return ordered_choice(
            LayoutBreakMode::Space,
            force_break,
            leading,
            FallbackTemplate {
                prefix: " {".to_owned(),
                suffix: "}".to_owned(),
                edge_wrap: CandidateEdgeWrap::HardLineIndented {
                    extra_indent: 1,
                    break_before_suffix: true,
                },
                trailing_separator: Some(broken_doc_sep),
            },
            nodes,
        );
    }

    let trailing_policy = if has_extra {
        TrailingCommaPolicy::Never
    } else {
        TrailingCommaPolicy::IfBroken
    };
    let mut layout = LayoutBlock::consistent(LayoutBreakMode::Space, " { ", " }", " {", "}", nodes)
        .with_coupled_edges()
        .with_trailing_separator(trailing_policy, ";");
    if has_extra {
        layout = layout.with_force_break(true);
    }
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

/// Build a variant or closed-sum body (` A | B` flat vs `\n  | A\n  | B`
/// broken with leading `| ` on every constructor including the first).
pub(crate) fn variant_body(cases: Vec<CodeBlock>) -> CodeBlock {
    let mut nodes = Vec::new();
    for (index, case) in cases.into_iter().enumerate() {
        if index > 0 {
            nodes.push(CodeNode::SoftBreak);
            nodes.push(CodeNode::Literal("| ".to_owned()));
        }
        nodes.extend(case.nodes);
    }
    coupled_with_shape(
        LayoutDelimiters::asymmetric(" ", "", "", ""),
        LayoutBreakMode::Space,
        CoupledEdgeShape::IndentedOpen {
            broken_leading_prefix: "| ".to_owned(),
        },
        nodes,
    )
}

/// Build a variant constructor positional payload (` of T1 * T2` flat vs
/// ` of\n      T1\n      * T2` broken at `+2x` relative to `| Case`).
pub(crate) fn variant_positional_payload(payloads: Vec<CodeBlock>) -> CodeBlock {
    let inner = if payloads.len() == 1 {
        payloads
            .into_iter()
            .next()
            .unwrap_or(CodeBlock { nodes: Vec::new() })
    } else {
        tuple_type(payloads)
    };
    three_tier_choice(
        ThreeTierDelimiters {
            flat_prefix: " of ",
            flat_suffix: "",
            broken_prefix: " of",
            broken_suffix: "",
            extra_indent: 2,
            break_before_suffix: false,
            broken_trailing_separator: None,
        },
        inner.nodes,
    )
}

/// Build a variant constructor inline record payload (` of { a : int; b : string }`
/// flat vs ` of {\n      a : int;\n      b : string;\n    }` broken).
pub(crate) fn variant_record_payload(
    fields: Vec<RecordFieldParts>,
    indent_unit: &str,
) -> CodeBlock {
    let field_count = fields.len();
    let mut nodes = Vec::new();
    for (index, field) in fields.into_iter().enumerate() {
        let is_last = index + 1 == field_count;
        if index > 0 {
            nodes.push(CodeNode::SoftBreak);
        }
        let semi = if is_last { "" } else { ";" };
        nodes.extend(record_field(&field.escaped_name, field.field_type, semi).nodes);
    }
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::Flat,
            prefix: " of { ".to_owned(),
            suffix: " }".to_owned(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }],
        FallbackTemplate {
            prefix: " of {".to_owned(),
            suffix: format!("{indent_unit}}}"),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 2,
                break_before_suffix: true,
            },
            trailing_separator: Some(";".to_owned()),
        },
        nodes,
    )
}

/// Wrap one fill atom (`SoftBreak` + `item`) in its own consistent group so
/// function parameters, suffixes, `:`, and `=` pack greedily on each line.
fn fill_atom(item: Vec<CodeNode>) -> CodeNode {
    let mut nodes = Vec::with_capacity(item.len() + 1);
    nodes.push(CodeNode::SoftBreak);
    nodes.extend(item);
    CodeNode::Layout(LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        "",
        "",
        "",
        nodes,
    ))
}

/// Return whether a function body already contains an unconditional line break
/// or imperative indentation scope outside nested [`CodeNode::Layout`]
/// capsules (`if`, `match`, `for`, `let ... =`, or multi-statement sequences).
/// Such bodies always begin on a new `+1x`-indented line after `=` and stay
/// outside `Choice` so their own `Indent`/`Dedent` scopes stay unconditional.
fn body_has_imperative_lines(nodes: &[CodeNode]) -> bool {
    nodes.iter().any(|node| match node {
        CodeNode::Newline
        | CodeNode::Indent
        | CodeNode::Dedent
        | CodeNode::BlockOpenIntent { .. }
        | CodeNode::BlockCloseIntent { .. } => true,
        CodeNode::Literal(text) => text.contains('\n'),
        CodeNode::Nested(block) => body_has_imperative_lines(&block.nodes),
        CodeNode::Sequence(children) => body_has_imperative_lines(children),
        _ => false,
    })
}

/// Build a width-aware OCaml function declaration matching `ocamlformat 0.30.0`
/// (`break-fun-decl=wrap`, `break-colon=after`, `+2x` header continuation, and
/// cascading header break into the `+1x` body).
pub(crate) fn function_declaration(parts: FunctionParts<'_>) -> CodeBlock {
    let FunctionParts {
        name,
        params,
        suffixes,
        return_type,
        body,
    } = parts;

    let mut header_nodes = vec![
        CodeNode::Literal(format!("let {name}")),
        CodeNode::Indent,
        CodeNode::Indent,
    ];
    for param in params {
        header_nodes.push(fill_atom(param.nodes));
    }
    for suffix in suffixes {
        header_nodes.push(fill_atom(vec![CodeNode::Literal(suffix.clone())]));
    }
    if let Some(return_type) = return_type {
        header_nodes.push(fill_atom(vec![CodeNode::Literal(":".to_owned())]));
        // Inside the +2x header scope, try keeping `: ret` on the current line,
        // then placing flat `ret` at +2x on the next line, then breaking `ret`
        // at +2x.
        let ret_choice = three_tier_choice(
            ThreeTierDelimiters {
                flat_prefix: " ",
                flat_suffix: "",
                broken_prefix: "",
                broken_suffix: "",
                extra_indent: 0,
                break_before_suffix: false,
                broken_trailing_separator: None,
            },
            vec![CodeNode::TypeRef(return_type)],
        );
        header_nodes.extend(ret_choice.nodes);
    }
    header_nodes.push(fill_atom(vec![CodeNode::Literal("=".to_owned())]));
    header_nodes.push(CodeNode::Dedent);
    header_nodes.push(CodeNode::Dedent);

    let header_choice = ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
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
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        },
        header_nodes,
    );

    let body_trimmed = body.__sigil_trim_trailing_newline();
    if body_has_imperative_lines(&body_trimmed.nodes) {
        let mut nodes = header_choice.nodes;
        nodes.push(CodeNode::Newline);
        nodes.push(CodeNode::Indent);
        nodes.extend(body_trimmed.nodes);
        nodes.push(CodeNode::Dedent);
        nodes.push(CodeNode::Newline);
        return CodeBlock { nodes };
    }

    let body_choice = ordered_choice(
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
        body_trimmed.nodes,
    );

    let mut combined = header_choice.nodes;
    combined.extend(body_choice.nodes);
    let mut result = cascade_break_to_tail(CodeBlock { nodes: combined });
    result.nodes.push(CodeNode::Newline);
    result
}

/// Lower a macro-quoted OCaml list (`[ ... ]`), array (`[| ... |]`), or record
/// literal/update (`{ ... }`) into a semicolon-terminated layout block.
///
/// Lists and arrays match `ocamlformat`'s `break-collection-expressions =
/// fit-or-vertical` 3-tier choice (`[ a; b ]` -> `[\n  a; b;\n]` ->
/// `[\n  a;\n  b;\n]`), while record literals and updates break directly to
/// vertical field-per-line layout.
fn fit_or_vertical_collection(
    body: CodeBlock,
    empty: &str,
    delimiters: LayoutDelimiters<'_>,
) -> CodeBlock {
    if body.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal(empty.to_owned())],
        };
    }
    three_tier_choice(
        ThreeTierDelimiters {
            flat_prefix: delimiters.flat_prefix,
            flat_suffix: delimiters.flat_suffix,
            broken_prefix: delimiters.broken_prefix,
            broken_suffix: delimiters.broken_suffix,
            extra_indent: 1,
            break_before_suffix: true,
            broken_trailing_separator: Some(";"),
        },
        body.nodes,
    )
}

pub(crate) fn collection(body: CodeBlock, kind: OcamlCollectionKind) -> CodeBlock {
    match kind {
        OcamlCollectionKind::List => fit_or_vertical_collection(
            body,
            "[]",
            LayoutDelimiters::asymmetric("[ ", " ]", "[", "]"),
        ),
        OcamlCollectionKind::Array => fit_or_vertical_collection(
            body,
            "[||]",
            LayoutDelimiters::asymmetric("[| ", " |]", "[|", "|]"),
        ),
        OcamlCollectionKind::Record => {
            if body.is_empty() {
                return CodeBlock {
                    nodes: vec![CodeNode::Literal("{}".to_owned())],
                };
            }
            delimited_coupled(
                LayoutDelimiters::asymmetric("{ ", " }", "{", "}"),
                LayoutBreakMode::Space,
                TrailingCommaPolicy::IfBroken,
                ";",
                body.nodes,
            )
        }
    }
}

/// Lower a macro-quoted OCaml tuple expression (`(a, b, c)` flat vs
/// `( a,\n  b,\n  c )` broken) with zero trailing commas.
pub(crate) fn tuple_expr(body: CodeBlock) -> CodeBlock {
    if body.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal("()".to_owned())],
        };
    }
    let mut nodes = body.nodes;
    if let Some(first_break) = nodes
        .iter()
        .position(|node| matches!(node, CodeNode::SoftBreak))
    {
        nodes.insert(first_break, CodeNode::Indent);
        nodes.push(CodeNode::Dedent);
        let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "(", ")", "( ", " )", nodes);
        CodeBlock {
            nodes: vec![CodeNode::Layout(layout)],
        }
    } else {
        let mut wrapped = Vec::with_capacity(nodes.len() + 2);
        wrapped.push(CodeNode::Literal("(".to_owned()));
        wrapped.extend(nodes);
        wrapped.push(CodeNode::Literal(")".to_owned()));
        CodeBlock { nodes: wrapped }
    }
}

/// Lower a macro-quoted OCaml consistent space-breaking chain (such as a `|>`
/// pipe chain or `a -> b -> c` arrow type) into one consistent layout group.
pub(crate) fn consistent_space_group(body: CodeBlock) -> CodeBlock {
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", body.nodes);
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

/// Strip the single redundant [`CodeNode::Newline`] emitted immediately after
/// an empty OCaml [`CodeNode::BlockCloseIntent`] (`if`/`else`/`match`/`try`)
/// when a line break already precedes the close. Recurses into `Nested`,
/// `Sequence`, and `Layout` containers while keeping `skip_next_newline`
/// scoped so `end_control_flow_no_newline()` never swallows an unrelated
/// newline across a container or statement boundary. Explicit blank lines and
/// non-empty closers (`done`, `end`) remain untouched.
pub(crate) fn strip_empty_block_close_newlines(
    lang: &OCaml,
    nodes: &mut Vec<CodeNode>,
) -> Result<(), SigilStitchError> {
    struct RewriteState {
        preceded_by_newline: bool,
        skip_next_newline: bool,
    }

    fn rewrite_slice(
        lang: &OCaml,
        nodes: &mut Vec<CodeNode>,
        state: &mut RewriteState,
    ) -> Result<(), SigilStitchError> {
        let mut out = Vec::with_capacity(nodes.len());
        for node in std::mem::take(nodes) {
            match node {
                CodeNode::Newline => {
                    if state.skip_next_newline {
                        state.skip_next_newline = false;
                        state.preceded_by_newline = true;
                        continue;
                    }
                    state.preceded_by_newline = true;
                    out.push(CodeNode::Newline);
                }
                CodeNode::BlockCloseIntent { condition, intent } => {
                    let close = lang.render_block_close(intent, &condition)?;
                    if close.is_empty() && state.preceded_by_newline {
                        state.skip_next_newline = true;
                    } else if !close.is_empty() {
                        state.preceded_by_newline = false;
                        state.skip_next_newline = false;
                    }
                    out.push(CodeNode::BlockCloseIntent { condition, intent });
                }
                // `end_control_flow_with_semicolon` places `StatementEnd`
                // (empty in OCaml) between `BlockCloseIntent` and its own
                // `Newline`; preserve `skip_next_newline` across it.
                CodeNode::StatementEnd => {
                    out.push(node);
                }
                // `Indent`, `Dedent`, and `StatementBegin` never sit between
                // `BlockCloseIntent` and its own `Newline`, so clear any
                // pending skip from `end_control_flow_no_newline()` while
                // keeping `preceded_by_newline` intact for nested closers.
                CodeNode::Indent | CodeNode::Dedent | CodeNode::StatementBegin => {
                    state.skip_next_newline = false;
                    out.push(node);
                }
                CodeNode::Nested(mut block) => {
                    let mut inner_state = RewriteState {
                        preceded_by_newline: state.preceded_by_newline,
                        skip_next_newline: false,
                    };
                    rewrite_slice(lang, &mut block.nodes, &mut inner_state)?;
                    state.preceded_by_newline = inner_state.preceded_by_newline;
                    state.skip_next_newline = false;
                    out.push(CodeNode::Nested(block));
                }
                CodeNode::Sequence(mut children) => {
                    let mut inner_state = RewriteState {
                        preceded_by_newline: state.preceded_by_newline,
                        skip_next_newline: false,
                    };
                    rewrite_slice(lang, &mut children, &mut inner_state)?;
                    state.preceded_by_newline = inner_state.preceded_by_newline;
                    state.skip_next_newline = false;
                    out.push(CodeNode::Sequence(children));
                }
                CodeNode::Layout(mut layout) => {
                    let mut inner_state = RewriteState {
                        preceded_by_newline: false,
                        skip_next_newline: false,
                    };
                    rewrite_slice(lang, layout.nodes_mut(), &mut inner_state)?;
                    state.preceded_by_newline = false;
                    state.skip_next_newline = false;
                    out.push(CodeNode::Layout(layout));
                }
                CodeNode::Literal(text) => {
                    state.preceded_by_newline = text.ends_with('\n');
                    state.skip_next_newline = false;
                    out.push(CodeNode::Literal(text));
                }
                other => {
                    state.preceded_by_newline = false;
                    state.skip_next_newline = false;
                    out.push(other);
                }
            }
        }
        *nodes = out;
        Ok(())
    }

    let mut state = RewriteState {
        preceded_by_newline: false,
        skip_next_newline: false,
    };
    rewrite_slice(lang, nodes, &mut state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code_node::BlockIntent;
    use crate::code_renderer::CodeRenderer;
    use crate::import::ImportGroup;

    #[test]
    fn empty_helpers_and_sequence_close_rewriting() {
        let ml = OCaml::new();
        let imports = ImportGroup::new();
        let render = |block: CodeBlock| {
            CodeRenderer::new(&ml, &imports, 80)
                .render(&block)
                .expect("render OCaml layout block")
        };

        assert!(type_parameters(Vec::new()).nodes.is_empty());
        assert_eq!(
            render(collection(
                CodeBlock { nodes: Vec::new() },
                OcamlCollectionKind::List
            )),
            "[]"
        );
        assert_eq!(
            render(collection(
                CodeBlock { nodes: Vec::new() },
                OcamlCollectionKind::Array
            )),
            "[||]"
        );
        assert_eq!(
            render(collection(
                CodeBlock { nodes: Vec::new() },
                OcamlCollectionKind::Record
            )),
            "{}"
        );
        assert_eq!(render(tuple_expr(CodeBlock { nodes: Vec::new() })), "()");

        let block = CodeBlock {
            nodes: vec![CodeNode::Sequence(vec![
                CodeNode::Literal("x".to_owned()),
                CodeNode::BlockCloseIntent {
                    condition: "if c".to_owned(),
                    intent: BlockIntent::If,
                },
                CodeNode::Newline,
                CodeNode::BlockCloseIntent {
                    condition: "if c".to_owned(),
                    intent: BlockIntent::If,
                },
                CodeNode::Newline,
                CodeNode::Literal("y".to_owned()),
                CodeNode::Newline,
                CodeNode::BlockCloseIntent {
                    condition: "for i = 0 to 1".to_owned(),
                    intent: BlockIntent::For,
                },
                CodeNode::Newline,
            ])],
        };
        assert_eq!(render(block), "x\ny\ndone\n");

        assert!(body_has_imperative_lines(&[CodeNode::Nested(CodeBlock {
            nodes: vec![CodeNode::Sequence(vec![CodeNode::Newline])],
        })]));
        assert!(!body_has_imperative_lines(&[
            CodeNode::StatementBegin,
            CodeNode::Literal("x + 1".to_owned()),
        ]));

        let extra_only = record_type_body(
            Vec::new(),
            vec![
                CodeBlock::of("(* a *)", ()).unwrap(),
                CodeBlock::of("(* b *)", ()).unwrap(),
            ],
            "  ",
        );
        assert_eq!(render(extra_only), " {\n  (* a *)\n  (* b *)\n}");
    }
}
