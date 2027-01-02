//! PHP-owned structured layout construction.
//!
//! This module owns PHP's PER-CS 2.0 / `mago 1.74.1` layout in both 4-space
//! (`Php::new()`) and 2-space (`Php::new().with_indent("  ")`) styles:
//! Allman opening braces (`\n{`) on classes, interfaces, traits, enums, and
//! single-line functions/methods; K&R opening braces (` {`) on functions and
//! methods whose parameter list breaks across lines; collapsed empty `{}`
//! declaration bodies; forced multiline promoted-property constructor lists;
//! coupled `(...)` and `[...]` lists with `IfBroken` trailing commas;
//! independent `extends` and `implements` wrapping clauses; structured
//! `#[Attr(...)]` attributes; single-argument compound hugging calls; and
//! width-aware `= rhs` / `match` `=> rhs` attachment while returning the
//! shared [`CodeBlock`] carrier.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::code_node::{
    CandidateEdgeWrap, ChoiceRecipe, CodeNode, CoupledEdgeShape, FallbackTemplate, GroupBinding,
    LayoutBlock, LayoutBreakMode, LayoutForceBreak, LayoutRecipe, LeadingCandidateFit,
    LeadingCandidateTemplate, TrailingCommaPolicy,
};
use crate::lang::layout::{
    ChoiceSuffixBreak, LayoutDelimiters, comma_separated, delimited_coupled, ordered_choice,
    prefer_inner_choice_first_line,
};
use crate::spec::annotation_spec::{AnnotationNameRef, AnnotationSpec};
use crate::type_name::TypeName;

/// Whether a PHP type declaration body contains members or is empty (` {}`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BodyEmptiness {
    Empty,
    NonEmpty,
}

/// How a PHP function, method, or constructor signature terminates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FunctionBodyShape {
    /// Bodyless interface or abstract signature terminated with `;`.
    SignatureOnly,
    /// Empty body collapsed onto the signature tail as ` {}`.
    EmptyBody,
    /// Non-empty body using Allman `\n{` when parameters fit on one line and
    /// K&R ` {` when parameters break across multiple lines.
    NonEmptyBody,
}

/// Whether a PHP parameter list breaks automatically on overflow or is forced
/// multiline (as `mago 1.74.1` enforces for promoted constructor properties).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ParameterListBreak {
    Automatic,
    Forced,
}

/// Wrapping strategy for a PHP `= rhs` initializer or assignment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RhsWrapStyle {
    /// Keep `= ` inline on line 1 (scalar literals, arrays, non-`new` calls
    /// with arguments, and opaque multiline values).
    KeepAttached,
    /// 4-tier `Flat` -> `AdaptiveFirstLine` -> `AllLinesFlat(+1x)` ->
    /// `Fallback(+1x)` wrapping (`$var`, constants, `new`, `??`, zero-arg
    /// calls, arrow functions, unary expressions).
    Standard,
    /// 3-tier `Flat` -> `AllLinesFlat(+1x)` -> `Fallback(+1x)` wrapping for
    /// binary expressions containing calls (`$a - veryLongCall(...)`), where
    /// `mago 1.74.1` breaks after `=` before breaking inside the call.
    BreakAfterEquals,
}

/// Structured inputs for [`type_declaration_header`].
pub(crate) struct TypeHeaderParts {
    pub(crate) prefix: String,
    pub(crate) extends: Vec<TypeName>,
    pub(crate) implements: Vec<TypeName>,
    pub(crate) emptiness: BodyEmptiness,
}

/// Structured inputs for [`function_signature`].
pub(crate) struct FunctionSignatureParts<'a> {
    pub(crate) prefix: String,
    pub(crate) name: &'a str,
    pub(crate) params: Vec<CodeBlock>,
    pub(crate) suffixes: &'a [String],
    pub(crate) return_type: Option<TypeName>,
    pub(crate) param_break: ParameterListBreak,
    pub(crate) body: FunctionBodyShape,
}

/// Build one PHP `extends` or `implements` clause group matching `mago 1.74.1`.
///
/// The clause stays flat when `<leading_keyword> <items><trailing_text>` fits
/// on the current line and otherwise breaks directly after `leading_keyword`
/// with `+1x` indentation and zero trailing commas.
pub(crate) fn header_clause(
    leading_keyword: &str,
    items: CodeBlock,
    trailing_text: &str,
) -> CodeBlock {
    let mut nodes = Vec::new();
    if !leading_keyword.is_empty() {
        nodes.push(CodeNode::Literal(leading_keyword.to_owned()));
    }
    nodes.push(CodeNode::Indent);
    nodes.push(CodeNode::SoftBreak);
    nodes.extend(items.nodes);
    nodes.push(CodeNode::Dedent);
    if !trailing_text.is_empty() {
        nodes.push(CodeNode::Literal(trailing_text.to_owned()));
    }
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", nodes);
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

/// Build the opening header of a PHP `class`, `abstract class`, `interface`,
/// `trait`, or `enum` declaration with `mago 1.74.1` `extends` / `implements`
/// wrapping and collapsed ` {}` (empty) or Allman `\n{` (non-empty) braces.
pub(crate) fn type_declaration_header(parts: TypeHeaderParts) -> CodeBlock {
    let TypeHeaderParts {
        prefix,
        extends,
        implements,
        emptiness,
    } = parts;

    let empty_suffix = match emptiness {
        BodyEmptiness::Empty => " {}",
        BodyEmptiness::NonEmpty => "",
    };

    let mut nodes = vec![CodeNode::Literal(prefix)];
    let extends_items: Vec<CodeBlock> = extends
        .into_iter()
        .map(|ty| CodeBlock {
            nodes: vec![CodeNode::TypeRef(ty)],
        })
        .collect();
    let implements_items: Vec<CodeBlock> = implements
        .into_iter()
        .map(|ty| CodeBlock {
            nodes: vec![CodeNode::TypeRef(ty)],
        })
        .collect();

    match (extends_items.is_empty(), implements_items.is_empty()) {
        (true, true) => {
            if !empty_suffix.is_empty() {
                nodes.push(CodeNode::Literal(empty_suffix.to_owned()));
            }
        }
        (false, true) => {
            let items = CodeBlock {
                nodes: comma_separated(extends_items),
            };
            nodes.extend(header_clause(" extends", items, empty_suffix).nodes);
        }
        (true, false) => {
            let items = CodeBlock {
                nodes: comma_separated(implements_items),
            };
            nodes.extend(header_clause(" implements", items, empty_suffix).nodes);
        }
        (false, false) => {
            // `mago 1.74.1` measures `extends <Base> implements` as one flat
            // unit so `extends` breaks whenever `implements` cannot fit on the
            // same line, while `implements` independently decides whether its
            // interface list fits on the following line.
            let ext_items = CodeBlock {
                nodes: comma_separated(extends_items),
            };
            nodes.extend(header_clause(" extends", ext_items, " implements").nodes);
            let imp_items = CodeBlock {
                nodes: comma_separated(implements_items),
            };
            nodes.extend(header_clause("", imp_items, empty_suffix).nodes);
        }
    }

    if emptiness == BodyEmptiness::NonEmpty {
        nodes.push(CodeNode::Newline);
        nodes.push(CodeNode::Literal("{".to_owned()));
    }

    CodeBlock { nodes }
}

/// Build one PHP function or method parameter (`[Type ]$name[ = default]`).
pub(crate) fn parameter_declaration(
    param_type: Option<TypeName>,
    escaped_name: &str,
    default_value: Option<CodeBlock>,
) -> CodeBlock {
    let mut nodes = Vec::new();
    if let Some(ty) = param_type {
        nodes.push(CodeNode::TypeRef(ty));
        nodes.push(CodeNode::Literal(" ".to_owned()));
    }
    nodes.push(CodeNode::Literal(format!("${escaped_name}")));
    if let Some(default) = default_value {
        let default = default.for_inline_composition();
        nodes.push(CodeNode::Literal(" = ".to_owned()));
        nodes.extend(default.nodes);
    }
    CodeBlock { nodes }
}

/// Whether a signature-only function needs `;` appended or already carries `;`
/// inside its quoted tail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SignatureTerminator {
    AppendSemicolon,
    ProvidedByTail,
}

/// Decomposed trailing coupled compound expression (`[...]` or `(...)`) at the
/// end of a single PHP parameter (`array $opts = ["alpha", "beta"]`).
struct SingleCompoundParam {
    prefix_nodes: Vec<CodeNode>,
    open: String,
    close: String,
    inner_nodes: Vec<CodeNode>,
    trailing_separator: Option<String>,
    force_break: bool,
}

fn has_top_level_comma_or_soft_break(nodes: &[CodeNode]) -> bool {
    nodes.iter().any(|node| match node {
        CodeNode::Literal(text) => text.contains(','),
        CodeNode::SoftBreak => true,
        CodeNode::Nested(inner) => has_top_level_comma_or_soft_break(&inner.nodes),
        CodeNode::Sequence(items) => has_top_level_comma_or_soft_break(items),
        _ => false,
    })
}

fn extract_trailing_compound_layout(nodes: &[CodeNode]) -> Option<SingleCompoundParam> {
    let (last, prefix) = nodes.split_last()?;
    match last {
        CodeNode::Layout(layout) => {
            if layout.nodes().is_empty() {
                return None;
            }
            let LayoutRecipe::Group(group) = layout.recipe() else {
                return None;
            };
            if !matches!(
                (group.flat_prefix.as_str(), group.flat_suffix.as_str()),
                ("[", "]") | ("(", ")")
            ) {
                return None;
            }
            let trailing_separator = match group.trailing_comma {
                TrailingCommaPolicy::Never => None,
                TrailingCommaPolicy::IfBroken | TrailingCommaPolicy::Always => Some(
                    group
                        .trailing_separator
                        .as_deref()
                        .unwrap_or(",")
                        .to_owned(),
                ),
            };
            Some(SingleCompoundParam {
                prefix_nodes: prefix.to_vec(),
                open: group.flat_prefix.clone(),
                close: group.flat_suffix.clone(),
                inner_nodes: layout.nodes().to_vec(),
                trailing_separator,
                force_break: group.force_break,
            })
        }
        CodeNode::Nested(inner) => {
            let mut found = extract_trailing_compound_layout(&inner.nodes)?;
            let mut combined = prefix.to_vec();
            combined.extend(found.prefix_nodes);
            found.prefix_nodes = combined;
            Some(found)
        }
        CodeNode::Sequence(items) => {
            let mut found = extract_trailing_compound_layout(items)?;
            let mut combined = prefix.to_vec();
            combined.extend(found.prefix_nodes);
            found.prefix_nodes = combined;
            Some(found)
        }
        _ => None,
    }
}

fn try_decompose_single_compound_param(nodes: &[CodeNode]) -> Option<SingleCompoundParam> {
    let found = extract_trailing_compound_layout(nodes)?;
    if has_top_level_comma_or_soft_break(&found.prefix_nodes) {
        return None;
    }
    Some(found)
}

/// Build a single-compound-parameter PHP function/method tail whose outer `(`
/// hugs `[` / `(` when line 1 fits (keeping Allman `\n{` for non-empty bodies
/// and omitting the outer trailing comma) and breaks outer `(` at `+1x` when
/// line 1 overflows (adding the outer trailing comma and switching non-empty
/// bodies to K&R ` {`).
fn single_compound_param_tail(
    param: SingleCompoundParam,
    tail_nodes: Vec<CodeNode>,
    body: FunctionBodyShape,
    terminator: SignatureTerminator,
) -> CodeNode {
    let mut head_nodes = param.prefix_nodes;
    head_nodes.push(CodeNode::Literal(param.open));
    let head = CodeNode::Layout(
        LayoutBlock::consistent(LayoutBreakMode::Empty, "(", "", "(", "", head_nodes)
            .with_coupled_shape(CoupledEdgeShape::IndentedOpen {
                broken_leading_prefix: String::new(),
            }),
    );

    let compound_body = CodeNode::Layout(LayoutBlock::choice(
        ChoiceRecipe::new(
            LayoutBreakMode::Space,
            param.force_break,
            vec![LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Flat,
                prefix: String::new(),
                suffix: param.close.clone(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            }],
            FallbackTemplate {
                prefix: String::new(),
                suffix: param.close,
                edge_wrap: CandidateEdgeWrap::HardLineIndented {
                    extra_indent: 1,
                    break_before_suffix: true,
                },
                trailing_separator: param.trailing_separator,
            },
        ),
        param.inner_nodes,
    ));

    // When `head` stays flat, candidate 0 keeps `compound_body` at `+0x` with
    // no outer trailing comma and no newline before `)`. When `head` breaks,
    // `CascadeBreakToTail` fires `BreakParent` on candidate 0 and falls back to
    // `+1x` indent on `compound_body`, inserting `,` before the trailing
    // `SoftBreak` via `last_trailing_break_index`.
    let compound_and_close = CodeNode::Layout(LayoutBlock::choice(
        ChoiceRecipe::new(
            LayoutBreakMode::Empty,
            false,
            vec![LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AdaptiveFirstLine {
                    flat_body_soft_breaks: true,
                },
                prefix: String::new(),
                suffix: String::new(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            }],
            FallbackTemplate {
                prefix: String::new(),
                suffix: String::new(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: Some(",".to_owned()),
            },
        ),
        vec![
            CodeNode::Indent,
            compound_body,
            CodeNode::Dedent,
            CodeNode::SoftBreak,
        ],
    ));

    let mut inner_cascade_nodes = vec![head, compound_and_close, CodeNode::Literal(")".to_owned())];
    inner_cascade_nodes.extend(tail_nodes);
    match body {
        FunctionBodyShape::SignatureOnly => {
            if terminator == SignatureTerminator::AppendSemicolon {
                inner_cascade_nodes.push(CodeNode::Literal(";".to_owned()));
            }
            CodeNode::Layout(
                LayoutBlock::consistent(
                    LayoutBreakMode::Space,
                    "",
                    "",
                    "",
                    "",
                    inner_cascade_nodes,
                )
                .with_group_binding(GroupBinding::CascadeBreakToTail),
            )
        }
        FunctionBodyShape::EmptyBody => {
            inner_cascade_nodes.push(CodeNode::Literal(" {}".to_owned()));
            CodeNode::Layout(
                LayoutBlock::consistent(
                    LayoutBreakMode::Space,
                    "",
                    "",
                    "",
                    "",
                    inner_cascade_nodes,
                )
                .with_group_binding(GroupBinding::CascadeBreakToTail),
            )
        }
        FunctionBodyShape::NonEmptyBody => {
            // Because `inner_cascade` has non-empty `rest` (`)` + `tail_nodes`),
            // `walk_cascade_source` does not mark `compound_and_close` as the
            // cascade source, so the outer `CascadeBreakToTail` observes
            // `head`'s `GroupId` directly: flat `head` -> Allman `\n{`, broken
            // `head` -> K&R ` {`.
            let inner_cascade = CodeNode::Layout(
                LayoutBlock::consistent(
                    LayoutBreakMode::Space,
                    "",
                    "",
                    "",
                    "",
                    inner_cascade_nodes,
                )
                .with_group_binding(GroupBinding::CascadeBreakToTail),
            );
            let brace_choice = CodeNode::Layout(LayoutBlock::choice(
                ChoiceRecipe::new(
                    LayoutBreakMode::Space,
                    false,
                    vec![LeadingCandidateTemplate {
                        fit: LeadingCandidateFit::AllLinesFlat,
                        prefix: String::new(),
                        suffix: "\n{".to_owned(),
                        edge_wrap: CandidateEdgeWrap::None,
                        trailing_separator: None,
                    }],
                    FallbackTemplate {
                        prefix: String::new(),
                        suffix: " {".to_owned(),
                        edge_wrap: CandidateEdgeWrap::None,
                        trailing_separator: None,
                    },
                ),
                Vec::new(),
            ));
            CodeNode::Layout(
                LayoutBlock::consistent(
                    LayoutBreakMode::Space,
                    "",
                    "",
                    "",
                    "",
                    vec![inner_cascade, brace_choice],
                )
                .with_group_binding(GroupBinding::CascadeBreakToTail),
            )
        }
    }
}

/// Shared parameter + return-type tail + opening-brace layout used by both
/// `FunSpec` ([`function_signature`]) and `sigil_quote!(Php { ... })`
/// ([`quoted_function_tail`]).
fn attach_function_tail(
    params_inner_nodes: Vec<CodeNode>,
    tail_nodes: Vec<CodeNode>,
    param_break: ParameterListBreak,
    trailing_comma: TrailingCommaPolicy,
    body: FunctionBodyShape,
    terminator: SignatureTerminator,
) -> Vec<CodeNode> {
    if params_inner_nodes.is_empty() {
        let mut nodes = vec![CodeNode::Literal("()".to_owned())];
        nodes.extend(tail_nodes);
        match body {
            FunctionBodyShape::SignatureOnly => {
                if terminator == SignatureTerminator::AppendSemicolon {
                    nodes.push(CodeNode::Literal(";".to_owned()));
                }
            }
            FunctionBodyShape::EmptyBody => nodes.push(CodeNode::Literal(" {}".to_owned())),
            FunctionBodyShape::NonEmptyBody => {
                nodes.push(CodeNode::Newline);
                nodes.push(CodeNode::Literal("{".to_owned()));
            }
        }
        return nodes;
    }

    if param_break == ParameterListBreak::Automatic
        && trailing_comma == TrailingCommaPolicy::IfBroken
        && let Some(compound) = try_decompose_single_compound_param(&params_inner_nodes)
    {
        return vec![single_compound_param_tail(
            compound, tail_nodes, body, terminator,
        )];
    }

    let force_break =
        param_break == ParameterListBreak::Forced || trailing_comma == TrailingCommaPolicy::Always;
    let params_layout = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "(",
        ")",
        "(",
        ")",
        params_inner_nodes,
    )
    .with_coupled_edges()
    .with_trailing_separator(trailing_comma, ",")
    .with_force_break(force_break);

    match body {
        FunctionBodyShape::SignatureOnly => {
            let mut combined = vec![CodeNode::Layout(params_layout)];
            combined.extend(tail_nodes);
            if terminator == SignatureTerminator::AppendSemicolon {
                combined.push(CodeNode::Literal(";".to_owned()));
            }
            vec![CodeNode::Layout(
                LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
                    .with_group_binding(GroupBinding::AdoptDirectChild),
            )]
        }
        FunctionBodyShape::EmptyBody => {
            let mut combined = vec![CodeNode::Layout(params_layout)];
            combined.extend(tail_nodes);
            combined.push(CodeNode::Literal(" {}".to_owned()));
            vec![CodeNode::Layout(
                LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
                    .with_group_binding(GroupBinding::AdoptDirectChild),
            )]
        }
        FunctionBodyShape::NonEmptyBody => {
            if force_break {
                let mut nodes = vec![CodeNode::Layout(params_layout)];
                nodes.extend(tail_nodes);
                nodes.push(CodeNode::Literal(" {".to_owned()));
                nodes
            } else {
                let mut combined = vec![CodeNode::Layout(params_layout)];
                combined.extend(tail_nodes);
                let adopted = CodeNode::Layout(
                    LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
                        .with_group_binding(GroupBinding::AdoptDirectChild),
                );
                vec![wrap_non_empty_function_brace(adopted)]
            }
        }
    }
}

/// Wrap an adopted `(params): Ret` group in a 2-tier choice that emits Allman
/// `\n{` when the entire single-line signature fits within width and falls back
/// to K&R ` {` (with broken parameters) when it overflows.
fn wrap_non_empty_function_brace(adopted: CodeNode) -> CodeNode {
    CodeNode::Layout(LayoutBlock::choice(
        ChoiceRecipe::new(
            LayoutBreakMode::Space,
            false,
            vec![LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: String::new(),
                suffix: "\n{".to_owned(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            }],
            FallbackTemplate {
                prefix: String::new(),
                suffix: " {".to_owned(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
        ),
        vec![adopted],
    ))
}

/// Build a PHP function, method, or constructor signature matching `mago 1.74.1`.
pub(crate) fn function_signature(parts: FunctionSignatureParts<'_>) -> CodeBlock {
    let FunctionSignatureParts {
        prefix,
        name,
        params,
        suffixes,
        return_type,
        param_break,
        body,
    } = parts;

    let mut nodes = Vec::new();
    if !prefix.is_empty() {
        nodes.push(CodeNode::Literal(prefix));
    }
    nodes.push(CodeNode::Literal(name.to_owned()));

    let mut tail_nodes = Vec::new();
    for suffix in suffixes {
        tail_nodes.push(CodeNode::Literal(format!(" {suffix}")));
    }
    if let Some(return_type) = return_type {
        tail_nodes.push(CodeNode::Literal(": ".to_owned()));
        tail_nodes.push(CodeNode::TypeRef(return_type));
    }

    let params_inner_nodes = if params.is_empty() {
        Vec::new()
    } else if params.len() == 1 {
        params.into_iter().next().map_or_else(Vec::new, |p| p.nodes)
    } else {
        comma_separated(params)
    };
    nodes.extend(attach_function_tail(
        params_inner_nodes,
        tail_nodes,
        param_break,
        TrailingCommaPolicy::IfBroken,
        body,
        SignatureTerminator::AppendSemicolon,
    ));

    CodeBlock { nodes }
}

/// Build the parameter-list, return-type tail, and opening brace for a quoted
/// PHP function, method, or constructor authored inside `sigil_quote!(Php { ... })`.
pub(crate) fn quoted_function_tail(
    params_inner: CodeBlock,
    tail: CodeBlock,
    param_break: ParameterListBreak,
    trailing_comma: TrailingCommaPolicy,
    body: FunctionBodyShape,
) -> CodeBlock {
    let params_inner = params_inner.for_inline_composition();
    let tail = tail.for_inline_composition();
    CodeBlock {
        nodes: attach_function_tail(
            params_inner.nodes,
            tail.nodes,
            param_break,
            trailing_comma,
            body,
            SignatureTerminator::ProvidedByTail,
        ),
    }
}

/// Build a structured PHP 8 `#[Attr]` or `#[Attr(arg1, arg2)]` attribute with
/// width-aware coupled `(...)` argument wrapping and `IfBroken` trailing
/// commas matching `mago 1.74.1`.
pub(crate) fn annotation(spec: &AnnotationSpec) -> CodeBlock {
    let mut nodes = vec![CodeNode::Literal("#[".to_owned())];
    match spec.name() {
        AnnotationNameRef::Simple(name) => nodes.push(CodeNode::Literal(name.to_owned())),
        AnnotationNameRef::Importable(type_name) => {
            nodes.push(CodeNode::TypeRef(type_name.clone()))
        }
    }
    let arguments = spec.arguments();
    if arguments.is_empty() {
        nodes.push(CodeNode::Literal("]".to_owned()));
    } else {
        let items: Vec<CodeBlock> = arguments
            .iter()
            .map(|arg| CodeBlock {
                nodes: vec![CodeNode::Literal(arg.clone())],
            })
            .collect();
        // Include `]` inside the coupled suffix so `#[Attr(arg)]` breaks when
        // the closing `]` itself pushes line 1 past `print-width`.
        nodes.extend(
            delimited_coupled(
                LayoutDelimiters::symmetric("(", ")]"),
                LayoutBreakMode::Space,
                TrailingCommaPolicy::IfBroken,
                ",",
                comma_separated(items),
            )
            .nodes,
        );
    }
    CodeBlock { nodes }
}

/// Emit each structured PHP 8 `#[Attr(...)]` annotation followed by a newline.
pub(crate) fn emit_annotations(block: &mut CodeBlockBuilder, specs: &[AnnotationSpec]) {
    for spec in specs {
        block.push_nodes(annotation(spec).nodes);
        block.add_line();
    }
}

/// Normalize a `FieldSpec` initializer once, classify its wrapping policy by
/// borrow, and attach the resulting `= rhs` layout matching `mago 1.74.1`.
pub(crate) fn field_initializer_rhs(rhs: CodeBlock) -> CodeBlock {
    let rhs = rhs.for_inline_composition();
    let style = classify_normalized_field_initializer(&rhs);
    attached_equals_rhs_normalized(rhs, style)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LeadingInitializer<'a> {
    StringLiteral,
    Text(&'a str),
}

fn classify_normalized_field_initializer(rhs: &CodeBlock) -> RhsWrapStyle {
    if rhs.contains_opaque_multiline() {
        return RhsWrapStyle::KeepAttached;
    }
    match leading_initializer(&rhs.nodes) {
        Some(LeadingInitializer::StringLiteral) => return RhsWrapStyle::KeepAttached,
        Some(LeadingInitializer::Text(first_text)) => {
            let trimmed = first_text.trim();
            if is_scalar_literal_text(trimmed) || trimmed.starts_with('[') {
                return RhsWrapStyle::KeepAttached;
            }
            if trimmed.starts_with("new ") {
                return RhsWrapStyle::Standard;
            }
        }
        None => {}
    }
    if ends_with_non_empty_paren_or_bracket_layout(&rhs.nodes) {
        return RhsWrapStyle::KeepAttached;
    }
    RhsWrapStyle::Standard
}

fn leading_initializer(nodes: &[CodeNode]) -> Option<LeadingInitializer<'_>> {
    for node in nodes {
        match node {
            CodeNode::Literal(text) if !text.trim().is_empty() => {
                return Some(LeadingInitializer::Text(text));
            }
            CodeNode::StringLit(_) | CodeNode::VerbatimStr(_) => {
                return Some(LeadingInitializer::StringLiteral);
            }
            CodeNode::Nested(inner) => {
                if let Some(found) = leading_initializer(&inner.nodes) {
                    return Some(found);
                }
            }
            CodeNode::Sequence(items) => {
                if let Some(found) = leading_initializer(items) {
                    return Some(found);
                }
            }
            CodeNode::Layout(layout) => match layout.recipe() {
                LayoutRecipe::Group(group) if !group.flat_prefix.trim().is_empty() => {
                    return Some(LeadingInitializer::Text(&group.flat_prefix));
                }
                LayoutRecipe::Choice(choice)
                    if choice
                        .leading
                        .first()
                        .is_some_and(|c| !c.prefix.trim().is_empty()) =>
                {
                    return choice
                        .leading
                        .first()
                        .map(|c| LeadingInitializer::Text(c.prefix.as_str()));
                }
                _ => {
                    if let Some(found) = leading_initializer(layout.nodes()) {
                        return Some(found);
                    }
                }
            },
            _ => {}
        }
    }
    None
}

fn is_scalar_literal_text(trimmed: &str) -> bool {
    if matches!(
        trimmed,
        "true" | "false" | "null" | "TRUE" | "FALSE" | "NULL"
    ) {
        return true;
    }
    if (trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2)
        || (trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2)
    {
        return true;
    }
    let digits = trimmed.strip_prefix('-').unwrap_or(trimmed);
    digits.chars().next().is_some_and(|ch| ch.is_ascii_digit())
        && digits.chars().all(|ch| {
            ch.is_ascii_hexdigit()
                || matches!(
                    ch,
                    '_' | '.' | 'x' | 'X' | 'b' | 'B' | 'o' | 'O' | 'e' | 'E' | '+' | '-'
                )
        })
}

fn ends_with_non_empty_paren_or_bracket_layout(nodes: &[CodeNode]) -> bool {
    let Some(last) = nodes.last() else {
        return false;
    };
    match last {
        CodeNode::Layout(layout) => {
            if layout.nodes().is_empty() {
                return false;
            }
            match layout.recipe() {
                LayoutRecipe::Group(group) => matches!(group.flat_prefix.as_str(), "(" | "["),
                LayoutRecipe::Choice(choice) => choice
                    .leading
                    .first()
                    .is_some_and(|candidate| matches!(candidate.prefix.as_str(), "(" | "[")),
                _ => false,
            }
        }
        CodeNode::Nested(inner) => ends_with_non_empty_paren_or_bracket_layout(&inner.nodes),
        CodeNode::Sequence(items) => ends_with_non_empty_paren_or_bracket_layout(items),
        _ => false,
    }
}

/// Build a PHP `= rhs` initializer or assignment matching `mago 1.74.1`.
///
/// With [`RhsWrapStyle::KeepAttached`], ` = ` stays inline and lets inner
/// `[...]` / `(...)` groups break in place. With [`RhsWrapStyle::Standard`],
/// the 4-tier candidate order is:
/// 1. `Flat`: `lhs = rhs`
/// 2. `AdaptiveFirstLine`: `lhs = new Foo(\n    a,\n    b,\n)`
/// 3. `AllLinesFlat`: `lhs =\n    rhs`
/// 4. `Fallback`: `lhs =\n    WrappedRhs`
pub(crate) fn attached_equals_rhs(rhs: CodeBlock, style: RhsWrapStyle) -> CodeBlock {
    attached_equals_rhs_normalized(rhs.for_inline_composition(), style)
}

fn attached_equals_rhs_normalized(rhs: CodeBlock, style: RhsWrapStyle) -> CodeBlock {
    if style == RhsWrapStyle::KeepAttached || rhs.contains_opaque_multiline() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal(" = ".to_owned()), CodeNode::Nested(rhs)],
        };
    }
    let broken_wrap = CandidateEdgeWrap::HardLineIndented {
        extra_indent: 1,
        break_before_suffix: false,
    };
    let mut leading = vec![LeadingCandidateTemplate {
        fit: LeadingCandidateFit::Flat,
        prefix: " = ".to_owned(),
        suffix: String::new(),
        edge_wrap: CandidateEdgeWrap::None,
        trailing_separator: None,
    }];
    if style == RhsWrapStyle::Standard {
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

/// Build a PHP `match` arm `=> rhs` attachment matching `mago 1.74.1`:
/// keeps ` => rhs` on line 1 when flat or when a compound RHS (`new Foo(...)`,
/// `call(...)`, `[...]`) breaks internally, and breaks BEFORE `=>` at `+1x`
/// (`\n    => $veryLongVar`) otherwise.
pub(crate) fn attached_match_arrow_rhs(rhs: CodeBlock) -> CodeBlock {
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
    let mut body = Vec::with_capacity(rhs.nodes.len() + 1);
    body.push(CodeNode::Literal("=> ".to_owned()));
    body.extend(rhs.nodes);
    ordered_choice(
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
                    flat_body_soft_breaks: true,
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
        body,
    )
}

/// Build a PHP single-compound-argument hugging call (`process([\n    ...,\n])`,
/// `outer(inner(\n    ...,\n))`), keeping `(` attached to the inner opener
/// whenever line 1 fits and falling back to an indented broken call with
/// trailing comma otherwise.
pub(crate) fn hugging_call(children: CodeBlock) -> CodeBlock {
    prefer_inner_choice_first_line(
        LayoutDelimiters::symmetric("(", ")"),
        ChoiceSuffixBreak::NewLine,
        Some(","),
        LayoutBreakMode::Space,
        children.nodes,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code_block::VerbatimStrArg;
    use crate::lang::php::Php;

    #[test]
    fn type_header_handles_empty_extends_implements_and_two_space_indent() {
        for (lang, indent) in [(Php::new(), "    "), (Php::new().with_indent("  "), "  ")] {
            let empty = type_declaration_header(TypeHeaderParts {
                prefix: "class EmptyBox".to_owned(),
                extends: vec![],
                implements: vec![],
                emptiness: BodyEmptiness::Empty,
            });
            assert_eq!(
                empty.render_standalone(&lang, 80).unwrap(),
                "class EmptyBox {}"
            );

            let full = type_declaration_header(TypeHeaderParts {
                prefix: "class Box".to_owned(),
                extends: vec![TypeName::primitive("BaseClassName")],
                implements: vec![
                    TypeName::primitive("FirstInterface"),
                    TypeName::primitive("SecondInterface"),
                ],
                emptiness: BodyEmptiness::NonEmpty,
            });
            assert_eq!(
                full.render_standalone(&lang, 80).unwrap(),
                "class Box extends BaseClassName implements FirstInterface, SecondInterface\n{"
            );
            assert_eq!(
                full.render_standalone(&lang, 42).unwrap(),
                format!(
                    "class Box extends BaseClassName implements\n{indent}FirstInterface,\n{indent}SecondInterface\n{{"
                )
            );
            assert_eq!(
                full.render_standalone(&lang, 41).unwrap(),
                format!(
                    "class Box extends\n{indent}BaseClassName implements\n{indent}FirstInterface,\n{indent}SecondInterface\n{{"
                )
            );
        }
    }

    #[test]
    fn function_signature_switches_allman_and_knr_braces_and_empty_bodies() {
        let php = Php::new();
        let make = |body: FunctionBodyShape| {
            function_signature(FunctionSignatureParts {
                prefix: "function ".to_owned(),
                name: "alpha",
                params: vec![
                    parameter_declaration(Some(TypeName::primitive("int")), "first", None),
                    parameter_declaration(Some(TypeName::primitive("int")), "second", None),
                ],
                suffixes: &[],
                return_type: Some(TypeName::primitive("void")),
                param_break: ParameterListBreak::Automatic,
                body,
            })
        };

        assert_eq!(
            make(FunctionBodyShape::EmptyBody)
                .render_standalone(&php, 48)
                .unwrap(),
            "function alpha(int $first, int $second): void {}"
        );
        assert_eq!(
            make(FunctionBodyShape::EmptyBody)
                .render_standalone(&php, 47)
                .unwrap(),
            "function alpha(\n    int $first,\n    int $second,\n): void {}"
        );
        assert_eq!(
            make(FunctionBodyShape::NonEmptyBody)
                .render_standalone(&php, 45)
                .unwrap(),
            "function alpha(int $first, int $second): void\n{"
        );
        assert_eq!(
            make(FunctionBodyShape::NonEmptyBody)
                .render_standalone(&php, 44)
                .unwrap(),
            "function alpha(\n    int $first,\n    int $second,\n): void {"
        );
        assert_eq!(
            make(FunctionBodyShape::SignatureOnly)
                .render_standalone(&php, 45)
                .unwrap(),
            "function alpha(\n    int $first,\n    int $second,\n): void;"
        );
        assert_eq!(
            make(FunctionBodyShape::SignatureOnly)
                .render_standalone(&php, 46)
                .unwrap(),
            "function alpha(int $first, int $second): void;"
        );
    }

    #[test]
    fn zero_param_and_forced_param_signatures_render_cleanly() {
        let php = Php::new();
        let zero_non_empty = function_signature(FunctionSignatureParts {
            prefix: "public function ".to_owned(),
            name: "run",
            params: vec![],
            suffixes: &[],
            return_type: Some(TypeName::primitive("void")),
            param_break: ParameterListBreak::Automatic,
            body: FunctionBodyShape::NonEmptyBody,
        });
        assert_eq!(
            zero_non_empty.render_standalone(&php, 20).unwrap(),
            "public function run(): void\n{"
        );

        let forced_empty = function_signature(FunctionSignatureParts {
            prefix: "public function ".to_owned(),
            name: "__construct",
            params: vec![CodeBlock::of("private string $value", ()).unwrap()],
            suffixes: &[],
            return_type: None,
            param_break: ParameterListBreak::Forced,
            body: FunctionBodyShape::EmptyBody,
        });
        assert_eq!(
            forced_empty.render_standalone(&php, 80).unwrap(),
            "public function __construct(\n    private string $value,\n) {}"
        );

        let forced_non_empty = function_signature(FunctionSignatureParts {
            prefix: "public function ".to_owned(),
            name: "__construct",
            params: vec![CodeBlock::of("private string $value", ()).unwrap()],
            suffixes: &[],
            return_type: None,
            param_break: ParameterListBreak::Forced,
            body: FunctionBodyShape::NonEmptyBody,
        });
        assert_eq!(
            forced_non_empty.render_standalone(&php, 80).unwrap(),
            "public function __construct(\n    private string $value,\n) {"
        );
    }

    #[test]
    fn opaque_multiline_values_and_field_classifier_preserve_contract() {
        let php = Php::new();
        let opaque = CodeBlock::of("%V", (VerbatimStrArg("line1\nline2".to_owned()),)).unwrap();
        assert_eq!(
            attached_equals_rhs(opaque.clone(), RhsWrapStyle::Standard)
                .render_standalone(&php, 12)
                .unwrap(),
            " = \"line1\nline2\""
        );
        assert_eq!(
            attached_match_arrow_rhs(opaque)
                .render_standalone(&php, 12)
                .unwrap(),
            " => \"line1\nline2\""
        );

        assert_eq!(
            classify_normalized_field_initializer(&CodeBlock::of("\"long\"", ()).unwrap()),
            RhsWrapStyle::KeepAttached
        );
        assert_eq!(
            classify_normalized_field_initializer(&CodeBlock::of("12345", ()).unwrap()),
            RhsWrapStyle::KeepAttached
        );
        assert_eq!(
            classify_normalized_field_initializer(&CodeBlock::of("true", ()).unwrap()),
            RhsWrapStyle::KeepAttached
        );
        assert_eq!(
            classify_normalized_field_initializer(&CodeBlock::of("CONST_VAL", ()).unwrap()),
            RhsWrapStyle::Standard
        );
        assert_eq!(
            classify_normalized_field_initializer(&CodeBlock::of("new Box()", ()).unwrap()),
            RhsWrapStyle::Standard
        );
    }

    #[test]
    fn structured_annotations_wrap_arguments_with_if_broken_trailing_comma() {
        let php = Php::new();
        let simple = annotation(&AnnotationSpec::new("Override"));
        assert_eq!(simple.render_standalone(&php, 80).unwrap(), "#[Override]");

        let with_args = annotation(
            &AnnotationSpec::new("Route")
                .arg("\"/api/v1/users/profile\"")
                .arg("methods: [\"GET\", \"POST\"]")
                .arg("name: \"user_profile_route\""),
        );
        assert_eq!(
            with_args.render_standalone(&php, 100).unwrap(),
            "#[Route(\"/api/v1/users/profile\", methods: [\"GET\", \"POST\"], name: \"user_profile_route\")]"
        );
        assert_eq!(
            with_args.render_standalone(&php, 45).unwrap(),
            "#[Route(\n    \"/api/v1/users/profile\",\n    methods: [\"GET\", \"POST\"],\n    name: \"user_profile_route\",\n)]"
        );

        let importable_attr = annotation(&AnnotationSpec::importable(TypeName::importable(
            "App\\Attributes",
            "Cached",
        )));
        assert_eq!(
            importable_attr.render_standalone(&php, 80).unwrap(),
            "#[Cached]"
        );
    }

    #[test]
    fn type_headers_single_compound_params_and_quoted_tails_cover_all_shapes() {
        let php = Php::new();

        // Extends-only and implements-only headers (empty and non-empty).
        let ext_only = type_declaration_header(TypeHeaderParts {
            prefix: "class Child".to_owned(),
            extends: vec![TypeName::primitive("VeryLongBaseClassName")],
            implements: vec![],
            emptiness: BodyEmptiness::Empty,
        });
        assert_eq!(
            ext_only.render_standalone(&php, 30).unwrap(),
            "class Child extends\n    VeryLongBaseClassName {}"
        );

        let imp_only = type_declaration_header(TypeHeaderParts {
            prefix: "class Worker".to_owned(),
            extends: vec![],
            implements: vec![
                TypeName::primitive("FirstLongInterface"),
                TypeName::primitive("SecondLongInterface"),
            ],
            emptiness: BodyEmptiness::NonEmpty,
        });
        assert_eq!(
            imp_only.render_standalone(&php, 40).unwrap(),
            "class Worker implements\n    FirstLongInterface,\n    SecondLongInterface\n{"
        );

        // Zero-param empty body and suffix handling.
        let suffixes = vec!["readonly".to_owned()];
        let zero_empty = function_signature(FunctionSignatureParts {
            prefix: "public function ".to_owned(),
            name: "noop",
            params: vec![],
            suffixes: &suffixes,
            return_type: None,
            param_break: ParameterListBreak::Automatic,
            body: FunctionBodyShape::EmptyBody,
        });
        assert_eq!(
            zero_empty.render_standalone(&php, 80).unwrap(),
            "public function noop() readonly {}"
        );

        // Single compound parameter across all 4 body/tail combinations.
        let make_compound_param = || {
            let array = delimited_coupled(
                LayoutDelimiters::symmetric("[", "]"),
                LayoutBreakMode::Space,
                TrailingCommaPolicy::IfBroken,
                ",",
                comma_separated(vec![
                    CodeBlock::of("\"alpha\"", ()).unwrap(),
                    CodeBlock::of("\"beta\"", ()).unwrap(),
                    CodeBlock::of("\"gamma\"", ()).unwrap(),
                ]),
            );
            parameter_declaration(Some(TypeName::primitive("array")), "opts", Some(array))
        };

        let no_tail_non_empty = function_signature(FunctionSignatureParts {
            prefix: "public function ".to_owned(),
            name: "configureDefaultOptions",
            params: vec![make_compound_param()],
            suffixes: &[],
            return_type: None,
            param_break: ParameterListBreak::Automatic,
            body: FunctionBodyShape::NonEmptyBody,
        });
        assert_eq!(
            no_tail_non_empty.render_standalone(&php, 60).unwrap(),
            "public function configureDefaultOptions(array $opts = [\n    \"alpha\",\n    \"beta\",\n    \"gamma\",\n])\n{"
        );
        assert_eq!(
            no_tail_non_empty.render_standalone(&php, 40).unwrap(),
            "public function configureDefaultOptions(\n    array $opts = [\n        \"alpha\",\n        \"beta\",\n        \"gamma\",\n    ],\n) {"
        );

        let with_tail_non_empty = function_signature(FunctionSignatureParts {
            prefix: "public function ".to_owned(),
            name: "configureDefaultOptions",
            params: vec![make_compound_param()],
            suffixes: &[],
            return_type: Some(TypeName::primitive("void")),
            param_break: ParameterListBreak::Automatic,
            body: FunctionBodyShape::NonEmptyBody,
        });
        assert_eq!(
            with_tail_non_empty.render_standalone(&php, 60).unwrap(),
            "public function configureDefaultOptions(array $opts = [\n    \"alpha\",\n    \"beta\",\n    \"gamma\",\n]): void\n{"
        );
        assert_eq!(
            with_tail_non_empty.render_standalone(&php, 40).unwrap(),
            "public function configureDefaultOptions(\n    array $opts = [\n        \"alpha\",\n        \"beta\",\n        \"gamma\",\n    ],\n): void {"
        );

        let with_tail_empty = function_signature(FunctionSignatureParts {
            prefix: "function ".to_owned(),
            name: "withOpts",
            params: vec![make_compound_param()],
            suffixes: &[],
            return_type: Some(TypeName::primitive("void")),
            param_break: ParameterListBreak::Automatic,
            body: FunctionBodyShape::EmptyBody,
        });
        assert_eq!(
            with_tail_empty.render_standalone(&php, 45).unwrap(),
            "function withOpts(array $opts = [\n    \"alpha\",\n    \"beta\",\n    \"gamma\",\n]): void {}"
        );

        let with_tail_sig = function_signature(FunctionSignatureParts {
            prefix: "public function ".to_owned(),
            name: "withOpts",
            params: vec![make_compound_param()],
            suffixes: &[],
            return_type: Some(TypeName::primitive("void")),
            param_break: ParameterListBreak::Automatic,
            body: FunctionBodyShape::SignatureOnly,
        });
        assert_eq!(
            with_tail_sig.render_standalone(&php, 45).unwrap(),
            "public function withOpts(array $opts = [\n    \"alpha\",\n    \"beta\",\n    \"gamma\",\n]): void;"
        );

        // `try_decompose_single_compound_param` recurses through `Nested` and `Sequence`,
        // and rejects empty/non-group/non-bracket/multi-param inputs.
        assert!(
            try_decompose_single_compound_param(&[CodeNode::Sequence(vec![CodeNode::Nested(
                make_compound_param()
            ),])])
            .is_some()
        );
        let no_comma_array = delimited_coupled(
            LayoutDelimiters::symmetric("[", "]"),
            LayoutBreakMode::Space,
            TrailingCommaPolicy::Never,
            ",",
            vec![CodeNode::Literal("1".to_owned())],
        );
        assert!(
            try_decompose_single_compound_param(&no_comma_array.nodes)
                .is_some_and(|p| p.trailing_separator.is_none())
        );
        assert!(
            try_decompose_single_compound_param(&[
                CodeNode::Nested(CodeBlock {
                    nodes: vec![CodeNode::Sequence(vec![CodeNode::SoftBreak])],
                }),
                no_comma_array.nodes[0].clone(),
            ])
            .is_none()
        );
        assert!(
            try_decompose_single_compound_param(&[CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "[",
                "]",
                "[",
                "]",
                vec![],
            ))])
            .is_none()
        );
        assert!(
            try_decompose_single_compound_param(&[CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "{",
                "}",
                "{",
                "}",
                vec![CodeNode::Literal("1".to_owned())],
            ))])
            .is_none()
        );
        assert!(try_decompose_single_compound_param(&hugging_call(no_comma_array).nodes).is_none());

        // `quoted_function_tail` zero-param SignatureOnly/EmptyBody and forced NonEmptyBody.
        assert_eq!(
            quoted_function_tail(
                CodeBlock::builder().build().unwrap(),
                CodeBlock::of(": void;", ()).unwrap(),
                ParameterListBreak::Automatic,
                TrailingCommaPolicy::IfBroken,
                FunctionBodyShape::SignatureOnly,
            )
            .render_standalone(&php, 80)
            .unwrap(),
            "(): void;"
        );
        assert_eq!(
            quoted_function_tail(
                CodeBlock::builder().build().unwrap(),
                CodeBlock::of(": void", ()).unwrap(),
                ParameterListBreak::Automatic,
                TrailingCommaPolicy::IfBroken,
                FunctionBodyShape::EmptyBody,
            )
            .render_standalone(&php, 80)
            .unwrap(),
            "(): void {}"
        );
        assert_eq!(
            quoted_function_tail(
                CodeBlock::of("public int $a", ()).unwrap(),
                CodeBlock::builder().build().unwrap(),
                ParameterListBreak::Forced,
                TrailingCommaPolicy::IfBroken,
                FunctionBodyShape::NonEmptyBody,
            )
            .render_standalone(&php, 80)
            .unwrap(),
            "(\n    public int $a,\n) {"
        );
    }

    #[test]
    fn field_initializer_classifier_and_match_arrow_rhs_cover_all_branches() {
        let php = Php::new();

        // Opaque multiline, StringLit, hex/float/negative numbers, empty literal.
        let opaque = CodeBlock::of("%V", (VerbatimStrArg("a\nb".to_owned()),)).unwrap();
        assert_eq!(
            classify_normalized_field_initializer(&opaque),
            RhsWrapStyle::KeepAttached
        );
        let str_lit =
            CodeBlock::of("%S", (crate::code_block::StringLitArg("hi".to_owned()),)).unwrap();
        assert_eq!(
            classify_normalized_field_initializer(&str_lit),
            RhsWrapStyle::KeepAttached
        );
        assert_eq!(
            classify_normalized_field_initializer(&CodeBlock::of("-0xFF_0", ()).unwrap()),
            RhsWrapStyle::KeepAttached
        );
        assert_eq!(
            classify_normalized_field_initializer(&CodeBlock::of("1.5e-2", ()).unwrap()),
            RhsWrapStyle::KeepAttached
        );
        assert_eq!(
            classify_normalized_field_initializer(&CodeBlock::builder().build().unwrap()),
            RhsWrapStyle::Standard
        );

        // Nested/Sequence array, Group prefix `[`, Choice prefix `(`, empty prefix recursing,
        // and non-new call ending in Group / Choice / Nested / Sequence / empty Layout.
        let array_group = delimited_coupled(
            LayoutDelimiters::symmetric("[", "]"),
            LayoutBreakMode::Space,
            TrailingCommaPolicy::IfBroken,
            ",",
            comma_separated(vec![CodeBlock::of("1", ()).unwrap()]),
        );
        assert_eq!(
            classify_normalized_field_initializer(&CodeBlock {
                nodes: vec![CodeNode::Nested(array_group.clone())],
            }),
            RhsWrapStyle::KeepAttached
        );
        assert_eq!(
            classify_normalized_field_initializer(&CodeBlock {
                nodes: vec![CodeNode::Sequence(array_group.nodes.clone())],
            }),
            RhsWrapStyle::KeepAttached
        );
        assert_eq!(
            classify_normalized_field_initializer(&array_group),
            RhsWrapStyle::KeepAttached
        );
        let choice_array = prefer_inner_choice_first_line(
            LayoutDelimiters::symmetric("[", "]"),
            ChoiceSuffixBreak::NewLine,
            Some(","),
            LayoutBreakMode::Space,
            vec![CodeNode::Literal("1".to_owned())],
        );
        assert_eq!(
            classify_normalized_field_initializer(&choice_array),
            RhsWrapStyle::KeepAttached
        );
        let empty_prefix_layout = CodeBlock {
            nodes: vec![CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "",
                "",
                "",
                "",
                vec![CodeNode::Literal("true".to_owned())],
            ))],
        };
        assert_eq!(
            classify_normalized_field_initializer(&empty_prefix_layout),
            RhsWrapStyle::KeepAttached
        );
        let call_with_group = CodeBlock {
            nodes: vec![
                CodeNode::Literal("Foo::create".to_owned()),
                CodeNode::Nested(delimited_coupled(
                    LayoutDelimiters::symmetric("(", ")"),
                    LayoutBreakMode::Space,
                    TrailingCommaPolicy::IfBroken,
                    ",",
                    vec![CodeNode::Literal("$a".to_owned())],
                )),
            ],
        };
        assert_eq!(
            classify_normalized_field_initializer(&call_with_group),
            RhsWrapStyle::KeepAttached
        );
        let call_with_sequence = CodeBlock {
            nodes: vec![
                CodeNode::Literal("Foo::create".to_owned()),
                CodeNode::Sequence(
                    delimited_coupled(
                        LayoutDelimiters::symmetric("(", ")"),
                        LayoutBreakMode::Space,
                        TrailingCommaPolicy::IfBroken,
                        ",",
                        vec![CodeNode::Literal("$a".to_owned())],
                    )
                    .nodes,
                ),
            ],
        };
        assert_eq!(
            classify_normalized_field_initializer(&call_with_sequence),
            RhsWrapStyle::KeepAttached
        );
        let call_with_choice = CodeBlock {
            nodes: vec![
                CodeNode::Literal("dispatch".to_owned()),
                hugging_call(array_group).nodes.into_iter().next().unwrap(),
            ],
        };
        assert_eq!(
            classify_normalized_field_initializer(&call_with_choice),
            RhsWrapStyle::KeepAttached
        );
        let empty_layout_tail = CodeBlock {
            nodes: vec![
                CodeNode::Literal("noop".to_owned()),
                CodeNode::Layout(LayoutBlock::consistent(
                    LayoutBreakMode::Space,
                    "(",
                    ")",
                    "(",
                    ")",
                    vec![],
                )),
            ],
        };
        assert_eq!(
            classify_normalized_field_initializer(&empty_layout_tail),
            RhsWrapStyle::Standard
        );
        let type_ref_and_suffix = CodeBlock {
            nodes: vec![
                CodeNode::TypeRef(TypeName::primitive("Foo")),
                CodeNode::Layout(LayoutBlock::line_suffix_boundary()),
            ],
        };
        assert_eq!(
            classify_normalized_field_initializer(&type_ref_and_suffix),
            RhsWrapStyle::Standard
        );

        // `attached_match_arrow_rhs` flat and broken.
        let mut arm = CodeBlock::builder();
        arm.add("1", ());
        arm.push_nodes(
            attached_match_arrow_rhs(CodeBlock::of("$veryLongResultVariableName,", ()).unwrap())
                .nodes,
        );
        let arm_block = arm.build().unwrap();
        assert_eq!(
            arm_block.render_standalone(&php, 80).unwrap(),
            "1 => $veryLongResultVariableName,"
        );
        assert_eq!(
            arm_block.render_standalone(&php, 20).unwrap(),
            "1\n    => $veryLongResultVariableName,"
        );
    }
}
