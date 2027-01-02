//! OCaml-owned delimiter, collection, tuple, record-update, pipe-chain,
//! assignment-RHS, brace-classification, and operator-spacing policy for
//! `sigil_quote!(OCaml { ... })`.
//!
//! Operates strictly on proc-macro token trees so OCaml syntax rules
//! (`[ ... ]` lists, `[| ... |]` arrays with tight empty `[||]`, `{ ... }`
//! record literals and `{ base with ... }` updates with `IfBroken` trailing
//! `;`, `(a, b)` tuples with zero trailing commas, `( * )` / `( + )` padded
//! operator sections preventing `(*)` comment hazards, `|>` pipe chains,
//! 3-tier attached `let ... = rhs [in]` expressions, float operators `+.`/
//! `-.`/`*.`/`/.`, spaced `@`/`@@` vs tight `[@attr]`/`[@@attr]`/`[@@@attr]`,
//! tight `obj#method`, tight labeled `~lbl:val` / `?lbl:val` / `lbl:'a` vs
//! spaced ` : ` / ` := ` / ` :> `, `val name : a -> b` signature wrapping,
//! `Constructor { ... }` record application wrapping, unary `-` after OCaml
//! keywords, binary `-`/`*` after `{ ... }`, and DSL control-flow vs
//! record-literal brace disambiguation) stay target-owned without leaking
//! OCaml grammar into the shared renderer or generic macro walker.

use proc_macro2::{Delimiter, Group, Spacing, TokenTree};

use super::annotate::TokenAnnotation;
use super::brace_classifier::{BraceKind, has_statement_marker};
use super::recovery::combine;
use super::spacing::{ColonSpacing, MacroSpacingPolicy, trailing_space_comment_suffix};
use super::util::{
    consume_ident_or_name_interp_backwards, contains_explicit_soft_break,
    ends_with_sigil_directive, has_blank_line_or_multiline_inline_meta, is_comma, is_ident,
    is_semicolon, is_single_comma_for_loop, is_single_equals, is_spans_adjacent,
    push_trailing_inline_comments, push_trailing_inline_comments_with_plan, starts_inline_comment,
    strip_trailing_inline_comments,
};
use crate::ir::{
    FormattedCode, LayoutPlan, NoArgMarker, OcamlAttachedRhsKindPlan, OcamlCollectionKindPlan,
    QuoteArg,
};

/// Active OCaml syntactic context threaded through `MacroSpacingPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct OcamlContext {
    role: OcamlGroupRole,
    layout: bool,
    in_control_header: bool,
}

/// Syntactic role of an OCaml delimited token region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OcamlGroupRole {
    Statement,
    List,
    Array,
    Record,
    Tuple,
    Attribute,
    OperatorSection,
    Other,
}

const OCAML_PREFIX_OP_KEYWORDS: &[&str] = &[
    "and", "assert", "begin", "downto", "else", "fun", "in", "lazy", "of", "or", "then", "to",
    "when",
];

const OCAML_NON_CALLABLE_KEYWORDS: &[&str] = &[
    "and", "as", "assert", "begin", "do", "downto", "else", "fun", "function", "if", "in", "lazy",
    "let", "match", "not", "of", "or", "rec", "then", "to", "try", "when", "while", "with",
];

impl OcamlContext {
    pub(super) const fn statement() -> Self {
        Self {
            role: OcamlGroupRole::Statement,
            layout: false,
            in_control_header: false,
        }
    }

    pub(super) const fn control_header() -> Self {
        Self {
            role: OcamlGroupRole::Statement,
            layout: false,
            in_control_header: true,
        }
    }

    pub(super) const fn with_layout(mut self) -> Self {
        self.layout = true;
        self
    }

    pub(super) const fn in_layout(self) -> bool {
        self.layout
    }

    const fn is_statement_root(self) -> bool {
        matches!(self.role, OcamlGroupRole::Statement) && !self.layout && !self.in_control_header
    }

    pub(super) const fn break_after_comma(self) -> bool {
        self.layout && matches!(self.role, OcamlGroupRole::Tuple)
    }

    pub(super) const fn break_after_semicolon(self) -> bool {
        self.layout
            && matches!(
                self.role,
                OcamlGroupRole::List | OcamlGroupRole::Array | OcamlGroupRole::Record
            )
    }

    pub(super) fn annotate_group(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
    ) -> TokenAnnotation {
        if group.delimiter() == Delimiter::Parenthesis
            && pos > 0
            && matches!(
                &tokens[pos - 1],
                TokenTree::Ident(id)
                    if OCAML_NON_CALLABLE_KEYWORDS.contains(&id.to_string().as_str())
            )
        {
            return TokenAnnotation::Normal;
        }
        annotation
    }

    pub(super) fn enter_group(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        _annotation: TokenAnnotation,
        inner: &[TokenTree],
    ) -> Self {
        let role = classify_group_role(tokens, pos, group, inner);
        Self {
            role,
            layout: self.layout,
            in_control_header: false,
        }
    }

    pub(super) fn annotate_punctuation(
        self,
        tokens: &[TokenTree],
        annotations: &[TokenAnnotation],
        pos: usize,
        annotation: TokenAnnotation,
    ) -> TokenAnnotation {
        let Some(TokenTree::Punct(p)) = tokens.get(pos) else {
            return annotation;
        };
        let ch = p.as_char();
        let next_is_dollar = matches!(
            tokens.get(pos + 1),
            Some(TokenTree::Punct(next)) if next.as_char() == '$'
        );

        // 1. Float arithmetic operators (`+.`, `-.`, `*.`, `/.`): keep unary
        // `-.x` / `+.x` tight in prefix position, while spacing binary
        // `a +. b` / `a -. b` and leaving `List.map` / `p.name` tight.
        if ch == '.'
            && pos > 0
            && let TokenTree::Punct(prev) = &tokens[pos - 1]
            && prev.spacing() == Spacing::Joint
            && matches!(prev.as_char(), '+' | '-' | '*' | '/')
        {
            if matches!(prev.as_char(), '+' | '-') && is_unary_sign_position(tokens, pos - 1) {
                return TokenAnnotation::Normal;
            }
            return TokenAnnotation::SpacedBinaryPunct;
        }

        // 2. `@` (list append) and `@@` (application) are spaced binary
        // operators outside attribute brackets `[@attr]`/`[@@attr]`/`[@@@attr]`,
        // even when `Joint` before a `$` interpolation (`xs@$N(ys)`, `f@@$N(y)`).
        if ch == '@' && self.role != OcamlGroupRole::Attribute {
            let next_is_at = matches!(
                tokens.get(pos + 1),
                Some(TokenTree::Punct(next)) if next.as_char() == '@'
            );
            if p.spacing() == Spacing::Alone || !next_is_at {
                return TokenAnnotation::SpacedBinaryPunct;
            }
            return TokenAnnotation::Normal;
        }

        // 3. Final char of `::`, `->`, `|>`, `:>`, and `:=` must preserve a
        // trailing space even when `Joint` because a `$` interpolation follows
        // immediately (`$N(h)::$N(t)`, `a->$T(b)`, `x:=$N(y)`).
        if ch == ':'
            && pos > 0
            && annotations.get(pos - 1) == Some(&TokenAnnotation::DoubleColonOp)
            && (p.spacing() == Spacing::Alone || next_is_dollar)
        {
            return TokenAnnotation::SpacedBinaryPunct;
        }
        if ch == '>'
            && pos > 0
            && matches!(
                &tokens[pos - 1],
                TokenTree::Punct(prev)
                    if prev.spacing() == Spacing::Joint
                        && matches!(prev.as_char(), '-' | '|' | ':')
            )
            && (p.spacing() == Spacing::Alone || next_is_dollar)
        {
            return TokenAnnotation::SpacedBinaryPunct;
        }
        if ch == '='
            && pos > 0
            && matches!(
                &tokens[pos - 1],
                TokenTree::Punct(prev)
                    if prev.spacing() == Spacing::Joint && prev.as_char() == ':'
            )
            && (p.spacing() == Spacing::Alone || next_is_dollar)
        {
            return TokenAnnotation::SpacedBinaryPunct;
        }

        // 4. Object method invocation `obj#method` attaches `#` tightly before
        // and after (`#` already suppresses trailing space). Rust 2021 rejects
        // `<ident>#<ident>` as a reserved prefix, so callers write `obj #method`
        // (or `(expr)#method` / `$N(obj)#method`) and OCaml policy tightens `#`.
        if ch == '#'
            && pos > 0
            && is_method_receiver(tokens, pos)
            && (matches!(tokens.get(pos + 1), Some(TokenTree::Ident(_))) || next_is_dollar)
        {
            return TokenAnnotation::TightBefore;
        }

        // 5. Tight `~label:expr` / `?opt:expr` labeled arguments and parameters,
        // even if the caller wrote a space after `:` (`~label: 10` -> `~label:10`).
        if ch == ':'
            && annotation == TokenAnnotation::Normal
            && !is_compound_colon_at(tokens, pos)
            && is_prefixed_label_colon(tokens, pos)
        {
            return TokenAnnotation::MethodCallColon;
        }

        // 6. Unary `-` after OCaml keywords absent from `CONTROL_FLOW_KEYWORDS`
        // (`then`, `of`, `to`, `downto`, `fun`, `when`, `and`, `or`, `begin`,
        // `assert`, `lazy`), e.g. `if cond then -(a + b) else -x`.
        if ch == '-'
            && !matches!(
                tokens.get(pos + 1),
                Some(TokenTree::Punct(np))
                    if p.spacing() == Spacing::Joint && matches!(np.as_char(), '-' | '>' | '=')
            )
            && pos > 0
            && matches!(
                &tokens[pos - 1],
                TokenTree::Ident(id)
                    if OCAML_PREFIX_OP_KEYWORDS.contains(&id.to_string().as_str())
            )
        {
            return TokenAnnotation::PrefixOp;
        }

        // 7. Binary `-`/`*` after a record literal `{ ... }` is never a prefix
        // operator.
        if matches!(ch, '-' | '*')
            && matches!(
                annotation,
                TokenAnnotation::PrefixOp | TokenAnnotation::DashFlag
            )
            && pos > 0
            && matches!(
                &tokens[pos - 1],
                TokenTree::Group(g) if g.delimiter() == Delimiter::Brace
            )
        {
            return TokenAnnotation::Normal;
        }

        annotation
    }

    pub(super) fn colon_spacing(
        self,
        tokens: &[TokenTree],
        annotations: &[TokenAnnotation],
        pos: usize,
    ) -> Option<ColonSpacing> {
        let Some(TokenTree::Punct(p)) = tokens.get(pos) else {
            return None;
        };
        if p.as_char() != ':' {
            return None;
        }
        // Coercion `:>` is always spaced before `:` and tight between `:` and `>`.
        if p.spacing() == Spacing::Joint
            && matches!(
                tokens.get(pos + 1),
                Some(TokenTree::Punct(next)) if next.as_char() == '>'
            )
        {
            return Some(ColonSpacing::SpaceBefore);
        }
        if annotations.get(pos) == Some(&TokenAnnotation::MethodCallColon)
            || is_prefixed_label_colon(tokens, pos)
        {
            return Some(ColonSpacing::Suppress);
        }
        None
    }
}

/// Classify a statement-level `{ ... }` brace group in `sigil_quote!(OCaml { ... })`.
///
/// OCaml DSL control-flow and module blocks (`module`, `module type`, `if`,
/// `else if`, `else`, `for`, `while`, `match ... with`, `try`, and `let ... =
/// match/try/if ...`) return [`BraceKind::ControlFlow`]. Record literals,
/// field-punned records, record updates, and record type definitions return
/// [`BraceKind::Literal`] even when multiline or semicolon-separated, unless
/// they contain statement-level sigil markers (`$C_each`, `$let`).
pub(super) fn classify_ocaml_brace(
    prefix_tokens: &[TokenTree],
    group: &Group,
    _after_tokens: &[TokenTree],
) -> BraceKind {
    if ends_with_sigil_directive(prefix_tokens) {
        return BraceKind::Literal;
    }
    if has_statement_marker(group) || is_ocaml_control_flow_header(prefix_tokens) {
        BraceKind::ControlFlow
    } else {
        BraceKind::Literal
    }
}

/// Return whether `prefix_tokens` opens an OCaml DSL control-flow or module
/// block (`module`, `module type`, `if`, `else`, `for`, `while`, `match`,
/// `try`, or `let ... = match/try/if ...`).
pub(super) fn is_ocaml_control_flow_header(prefix_tokens: &[TokenTree]) -> bool {
    let effective = strip_trailing_inline_comments(prefix_tokens);
    let Some(first) = effective.first() else {
        return false;
    };
    if matches!(
        first,
        TokenTree::Ident(id)
            if matches!(
                id.to_string().as_str(),
                "module" | "if" | "else" | "for" | "while" | "match" | "try"
            )
    ) {
        return true;
    }
    if is_ident(first, "let") || is_ident(first, "and") {
        let Some(eq_pos) = find_first_top_level_equals(effective) else {
            return false;
        };
        let rhs = &effective[eq_pos + 1..];
        if let Some(rhs_first) = rhs.first()
            && matches!(
                rhs_first,
                TokenTree::Ident(id) if matches!(id.to_string().as_str(), "match" | "try" | "if")
            )
        {
            return true;
        }
    }
    false
}

/// Return whether a control-flow header starts directly with `match` or `try`
/// (not `let ... = match ...`), so `| ` arms dedent to `+0x` relative to the
/// `match` / `try` column (`ocamlformat` `match-indent = 0`).
pub(super) fn is_ocaml_standalone_match_or_try_header(tokens: &[TokenTree]) -> bool {
    tokens
        .first()
        .is_some_and(|token| is_ident(token, "match") || is_ident(token, "try"))
}

/// Return whether `tokens[pos..]` begins a `|>` pipe continuation on a new line.
pub(super) fn starts_with_ocaml_pipe(tokens: &[TokenTree], pos: usize) -> bool {
    is_pipe_gt_at(tokens, pos)
}

/// Return whether `tokens[pos]` is a standalone `in` line closing a preceding
/// `let ... = <rhs>` / `and ... = <rhs>` binding so the parser keeps `in` on
/// the same attached-RHS statement.
pub(super) fn continues_ocaml_let_with_in(
    collected: &[TokenTree],
    tokens: &[TokenTree],
    pos: usize,
) -> bool {
    let Some(token) = tokens.get(pos) else {
        return false;
    };
    if !is_ident(token, "in") {
        return false;
    }
    let in_line = token.span().end().line;
    if let Some(next) = tokens.get(pos + 1)
        && next.span().start().line == in_line
        && !is_semicolon(next)
        && !starts_inline_comment(tokens, pos + 1)
    {
        return false;
    }
    let effective = strip_trailing_inline_comments(collected);
    let Some(first) = effective.first() else {
        return false;
    };
    if !is_ident(first, "let") && !is_ident(first, "and") {
        return false;
    }
    let Some(eq_pos) = find_first_top_level_equals(effective) else {
        return false;
    };
    eq_pos + 1 < effective.len() && !effective.last().is_some_and(|tt| is_ident(tt, "in"))
}

/// Format OCaml statement-level special constructs:
/// - attached `let ... = rhs [in]` and non-record `type ... = rhs` bindings;
/// - interface `val name : type` declarations (including arrow chains);
/// - top-level `|>` pipe chains (`a |> b |> c`);
/// - uppercase constructor applications to a record literal/update (`Some { ... }`).
pub(super) fn format_special<F>(
    tokens: &[TokenTree],
    context: OcamlContext,
    mut format_regular: F,
) -> Option<syn::Result<FormattedCode>>
where
    F: FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
{
    if context.is_statement_root() {
        if let Some(result) = format_attached_equals(tokens, &mut format_regular) {
            return Some(result);
        }
        if let Some(result) = format_val_declaration(tokens, &mut format_regular) {
            return Some(result);
        }
    }
    if matches!(
        context.role,
        OcamlGroupRole::Statement | OcamlGroupRole::Other
    ) && !context.in_control_header
    {
        if let Some(result) = format_pipe_chain(tokens, context, &mut format_regular) {
            return Some(result);
        }
        if let Some(result) = format_constructor_record(tokens, context, &mut format_regular) {
            return Some(result);
        }
    }
    None
}

/// Format OCaml special delimited groups (`[| ... |]` arrays, `[@...]`
/// attributes, `[ ... ]` lists, `{ ... }` record literals/updates, `( * )` /
/// `( + )` operator sections, and `(a, b)` tuples).
pub(super) fn format_special_group<F>(
    context: OcamlContext,
    _group: &Group,
    inner: &[TokenTree],
    mut format_regular: F,
) -> Option<syn::Result<QuoteArg>>
where
    F: FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
{
    match context.role {
        OcamlGroupRole::Array => Some(format_array_group(inner, &mut format_regular)),
        OcamlGroupRole::List => Some(format_collection_group(
            inner,
            OcamlGroupRole::List,
            OcamlCollectionKindPlan::List,
            &mut format_regular,
        )),
        OcamlGroupRole::Record => Some(format_record_group(inner, &mut format_regular)),
        OcamlGroupRole::Tuple => Some(format_tuple_group(inner, &mut format_regular)),
        OcamlGroupRole::OperatorSection => Some(format_operator_section(inner)),
        OcamlGroupRole::Attribute | OcamlGroupRole::Statement | OcamlGroupRole::Other => None,
    }
}

fn classify_group_role(
    tokens: &[TokenTree],
    pos: usize,
    group: &Group,
    inner: &[TokenTree],
) -> OcamlGroupRole {
    match group.delimiter() {
        Delimiter::Bracket => {
            // String indexing `s.[i]` attaches `[` directly after `.` — do not
            // classify as a space-padded list literal.
            if pos > 0
                && matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == '.')
                && is_spans_adjacent(&tokens[pos - 1], &tokens[pos])
            {
                return OcamlGroupRole::Other;
            }
            if is_array_inner(inner) {
                OcamlGroupRole::Array
            } else if matches!(inner.first(), Some(TokenTree::Punct(p)) if p.as_char() == '@') {
                OcamlGroupRole::Attribute
            } else {
                OcamlGroupRole::List
            }
        }
        Delimiter::Brace => {
            if has_blank_line_or_multiline_inline_meta(inner) || contains_explicit_soft_break(inner)
            {
                OcamlGroupRole::Other
            } else {
                OcamlGroupRole::Record
            }
        }
        Delimiter::Parenthesis => {
            if is_operator_section_inner(inner) {
                OcamlGroupRole::OperatorSection
            } else if is_tuple_inner(inner)
                && !has_blank_line_or_multiline_inline_meta(inner)
                && !contains_explicit_soft_break(inner)
            {
                OcamlGroupRole::Tuple
            } else {
                OcamlGroupRole::Other
            }
        }
        Delimiter::None => OcamlGroupRole::Other,
    }
}

fn is_array_inner(inner: &[TokenTree]) -> bool {
    inner.len() >= 2
        && matches!(inner.first(), Some(TokenTree::Punct(p)) if p.as_char() == '|')
        && matches!(inner.last(), Some(TokenTree::Punct(p)) if p.as_char() == '|')
}

fn is_operator_section_inner(inner: &[TokenTree]) -> bool {
    if inner.is_empty() {
        return false;
    }
    if inner.len() == 1 && matches!(&inner[0], TokenTree::Punct(p) if p.as_char() == '~') {
        return false;
    }
    inner.iter().all(|tt| {
        matches!(
            tt,
            TokenTree::Punct(p) if !matches!(p.as_char(), ',' | ';' | '$' | '\'' | '?')
        )
    })
}

fn is_tuple_inner(inner: &[TokenTree]) -> bool {
    let effective = strip_trailing_inline_comments(inner);
    effective.iter().any(is_comma) || is_single_comma_for_loop(effective)
}

fn format_operator_section(inner: &[TokenTree]) -> syn::Result<QuoteArg> {
    let mut text = String::from("( ");
    for tt in inner {
        if let TokenTree::Punct(p) = tt {
            text.push(p.as_char());
        }
    }
    text.push_str(" )");
    Ok(QuoteArg::Literal(crate::ir::StringValue::Literal(text)))
}

fn format_array_group<F>(inner: &[TokenTree], format_regular: &mut F) -> syn::Result<QuoteArg>
where
    F: FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
{
    let elements = &inner[1..inner.len() - 1];
    format_collection_group(
        elements,
        OcamlGroupRole::Array,
        OcamlCollectionKindPlan::Array,
        format_regular,
    )
}

fn format_record_group<F>(inner: &[TokenTree], format_regular: &mut F) -> syn::Result<QuoteArg>
where
    F: FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
{
    if let Some(with_pos) = inner.iter().position(|tt| is_ident(tt, "with"))
        && with_pos > 0
        && with_pos + 1 < inner.len()
    {
        let base_policy = MacroSpacingPolicy::OCaml(OcamlContext {
            role: OcamlGroupRole::Other,
            layout: true,
            in_control_header: false,
        });
        let fields_policy = MacroSpacingPolicy::OCaml(OcamlContext {
            role: OcamlGroupRole::Record,
            layout: true,
            in_control_header: false,
        });
        let base_res = format_regular(&inner[..with_pos], base_policy);
        let fields_slice =
            strip_trailing_punct_before_comments(&inner[with_pos + 1..], is_semicolon);
        let fields_res = format_regular(&fields_slice, fields_policy);
        return match (base_res, fields_res) {
            (Ok(mut combined), Ok(fields)) => {
                combined.format_mut().push_str(" with");
                combined.push_marker(NoArgMarker::SoftBreak);
                combined.append(fields);
                Ok(QuoteArg::Layout {
                    code: Box::new(combined),
                    spec: LayoutPlan::OcamlCollection(OcamlCollectionKindPlan::Record),
                })
            }
            (Err(mut base_err), Err(fields_err)) => {
                base_err.combine(fields_err);
                Err(base_err)
            }
            (Err(error), Ok(_)) | (Ok(_), Err(error)) => Err(error),
        };
    }
    format_collection_group(
        inner,
        OcamlGroupRole::Record,
        OcamlCollectionKindPlan::Record,
        format_regular,
    )
}

fn format_collection_group<F>(
    inner: &[TokenTree],
    role: OcamlGroupRole,
    kind: OcamlCollectionKindPlan,
    format_regular: &mut F,
) -> syn::Result<QuoteArg>
where
    F: FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
{
    if inner.is_empty() {
        let empty = match kind {
            OcamlCollectionKindPlan::List => "[]",
            OcamlCollectionKindPlan::Array => "[||]",
            OcamlCollectionKindPlan::Record => "{}",
        };
        return Ok(QuoteArg::Literal(crate::ir::StringValue::Literal(
            empty.to_owned(),
        )));
    }
    let normalized = strip_trailing_punct_before_comments(inner, is_semicolon);
    let child_policy = MacroSpacingPolicy::OCaml(OcamlContext {
        role,
        layout: true,
        in_control_header: false,
    });
    let code = format_regular(&normalized, child_policy)?;
    Ok(QuoteArg::Layout {
        code: Box::new(code),
        spec: LayoutPlan::OcamlCollection(kind),
    })
}

fn format_tuple_group<F>(inner: &[TokenTree], format_regular: &mut F) -> syn::Result<QuoteArg>
where
    F: FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
{
    let normalized = strip_trailing_punct_before_comments(inner, is_comma);
    let child_policy = MacroSpacingPolicy::OCaml(OcamlContext {
        role: OcamlGroupRole::Tuple,
        layout: true,
        in_control_header: false,
    });
    let code = format_regular(&normalized, child_policy)?;
    Ok(QuoteArg::Layout {
        code: Box::new(code),
        spec: LayoutPlan::OcamlTuple,
    })
}

fn strip_trailing_punct_before_comments(
    tokens: &[TokenTree],
    is_punct: fn(&TokenTree) -> bool,
) -> Vec<TokenTree> {
    let effective = strip_trailing_inline_comments(tokens);
    if effective.last().is_some_and(is_punct) {
        let mut out = Vec::with_capacity(tokens.len() - 1);
        out.extend_from_slice(&effective[..effective.len() - 1]);
        out.extend_from_slice(&tokens[effective.len()..]);
        out
    } else {
        tokens.to_vec()
    }
}

fn format_attached_equals<F>(
    tokens: &[TokenTree],
    format_regular: &mut F,
) -> Option<syn::Result<FormattedCode>>
where
    F: FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
{
    let effective = strip_trailing_inline_comments(tokens);
    let first = effective.first()?;
    let is_let_like = is_ident(first, "let") || is_ident(first, "and");
    let is_type = is_ident(first, "type");
    if !is_let_like && !is_type {
        return None;
    }

    let eq_pos = find_first_top_level_equals(effective)?;
    let raw_rhs = &effective[eq_pos + 1..];
    if raw_rhs.is_empty() || is_opaque_code_or_literal_only(raw_rhs) {
        return None;
    }

    // Record types (`type t = { a : int; b : string }`) keep `{` on the
    // `type ... =` line instead of breaking after `=`.
    if is_type
        && matches!(
            raw_rhs,
            [TokenTree::Group(g)] if g.delimiter() == Delimiter::Brace
        )
    {
        return None;
    }

    let (rhs_tokens, kind) =
        if is_let_like && raw_rhs.len() >= 2 && raw_rhs.last().is_some_and(|tt| is_ident(tt, "in"))
        {
            (
                &raw_rhs[..raw_rhs.len() - 1],
                OcamlAttachedRhsKindPlan::EqualsWithIn,
            )
        } else {
            (raw_rhs, OcamlAttachedRhsKindPlan::Equals)
        };

    if rhs_tokens.is_empty() || is_opaque_code_or_literal_only(rhs_tokens) {
        return None;
    }

    let lhs_policy = MacroSpacingPolicy::OCaml(OcamlContext {
        role: OcamlGroupRole::Other,
        layout: false,
        in_control_header: false,
    });
    let rhs_context = OcamlContext {
        role: OcamlGroupRole::Other,
        layout: true,
        in_control_header: false,
    };
    let rhs_policy = MacroSpacingPolicy::OCaml(rhs_context);

    let lhs_res = format_regular(&effective[..eq_pos], lhs_policy);
    let rhs_res = format_pipe_chain(rhs_tokens, rhs_context, format_regular)
        .or_else(|| format_constructor_record(rhs_tokens, rhs_context, format_regular))
        .unwrap_or_else(|| format_regular(rhs_tokens, rhs_policy));

    let mut errors = None;
    let mut out = match lhs_res {
        Ok(lhs) => lhs,
        Err(error) => {
            combine(&mut errors, error);
            FormattedCode::new()
        }
    };
    match rhs_res {
        Ok(rhs) => out.push_layout(rhs, LayoutPlan::OcamlAttachedRhs(kind)),
        Err(error) => combine(&mut errors, error),
    }
    push_trailing_inline_comments(tokens, effective.len(), &mut out, &mut errors);

    Some(match errors {
        Some(error) => Err(error),
        None => Ok(out),
    })
}

fn format_val_declaration<F>(
    tokens: &[TokenTree],
    format_regular: &mut F,
) -> Option<syn::Result<FormattedCode>>
where
    F: FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
{
    let effective = strip_trailing_inline_comments(tokens);
    if !effective.first().is_some_and(|tt| is_ident(tt, "val")) {
        return None;
    }
    let colon_pos = find_first_top_level_colon(effective)?;
    if colon_pos < 2 {
        return None;
    }
    let rhs_tokens = &effective[colon_pos + 1..];
    if rhs_tokens.is_empty() || is_opaque_code_or_literal_only(rhs_tokens) {
        return None;
    }

    let lhs_policy = MacroSpacingPolicy::OCaml(OcamlContext {
        role: OcamlGroupRole::Other,
        layout: false,
        in_control_header: false,
    });
    let rhs_policy = MacroSpacingPolicy::OCaml(OcamlContext {
        role: OcamlGroupRole::Other,
        layout: true,
        in_control_header: false,
    });

    let lhs_res = format_regular(&effective[..colon_pos], lhs_policy);
    let rhs_res = format_arrow_type(rhs_tokens, format_regular)
        .unwrap_or_else(|| format_regular(rhs_tokens, rhs_policy));

    let mut errors = None;
    let mut out = match lhs_res {
        Ok(lhs) => lhs,
        Err(error) => {
            combine(&mut errors, error);
            FormattedCode::new()
        }
    };
    match rhs_res {
        Ok(rhs) => out.push_layout(
            rhs,
            LayoutPlan::OcamlAttachedRhs(OcamlAttachedRhsKindPlan::Colon),
        ),
        Err(error) => combine(&mut errors, error),
    }
    push_trailing_inline_comments(tokens, effective.len(), &mut out, &mut errors);

    Some(match errors {
        Some(error) => Err(error),
        None => Ok(out),
    })
}

fn format_arrow_type<F>(
    tokens: &[TokenTree],
    format_regular: &mut F,
) -> Option<syn::Result<FormattedCode>>
where
    F: FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
{
    let split_positions = find_top_level_two_char_op_positions(tokens, '-', '>');
    if split_positions.is_empty() {
        return None;
    }
    let seg_policy = MacroSpacingPolicy::OCaml(OcamlContext {
        role: OcamlGroupRole::Other,
        layout: true,
        in_control_header: false,
    });
    let mut errors = None;
    let mut chain = FormattedCode::new();
    let mut start = 0usize;

    for &arrow_pos in &split_positions {
        let segment = &tokens[start..arrow_pos];
        if segment.is_empty() {
            return None;
        }
        match format_regular(segment, seg_policy) {
            Ok(formatted) => chain.append(formatted),
            Err(error) => combine(&mut errors, error),
        }
        chain.format_mut().push_str(" ->");
        chain.push_marker(NoArgMarker::SoftBreak);
        start = arrow_pos + 2;
    }

    let last_segment = &tokens[start..];
    if last_segment.is_empty() {
        return None;
    }
    match format_regular(last_segment, seg_policy) {
        Ok(formatted) => chain.append(formatted),
        Err(error) => combine(&mut errors, error),
    }

    let mut out = FormattedCode::new();
    out.push_layout(chain, LayoutPlan::OcamlConsistentGroup);
    Some(match errors {
        Some(error) => Err(error),
        None => Ok(out),
    })
}

fn format_constructor_record<F>(
    tokens: &[TokenTree],
    context: OcamlContext,
    format_regular: &mut F,
) -> Option<syn::Result<FormattedCode>>
where
    F: FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
{
    let effective = strip_trailing_inline_comments(tokens);
    let [TokenTree::Ident(ctor), TokenTree::Group(group)] = effective else {
        return None;
    };
    if group.delimiter() != Delimiter::Brace
        || !ctor
            .to_string()
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_uppercase())
    {
        return None;
    }
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    if inner.is_empty()
        || has_blank_line_or_multiline_inline_meta(&inner)
        || contains_explicit_soft_break(&inner)
    {
        return None;
    }

    let rhs_policy = MacroSpacingPolicy::OCaml(OcamlContext {
        role: OcamlGroupRole::Other,
        layout: true,
        in_control_header: false,
    });
    let mut errors = None;
    let mut out = FormattedCode::new();
    out.format_mut().push_str(&ctor.to_string());
    match format_regular(&effective[1..], rhs_policy) {
        Ok(rhs) => out.push_layout(
            rhs,
            LayoutPlan::OcamlAttachedRhs(OcamlAttachedRhsKindPlan::ConstructorArg),
        ),
        Err(error) => combine(&mut errors, error),
    }
    push_trailing_inline_comments_with_plan(
        tokens,
        effective.len(),
        trailing_space_comment_suffix(context.in_layout()),
        &mut out,
        &mut errors,
    );
    Some(match errors {
        Some(error) => Err(error),
        None => Ok(out),
    })
}

fn format_pipe_chain<F>(
    tokens: &[TokenTree],
    context: OcamlContext,
    format_regular: &mut F,
) -> Option<syn::Result<FormattedCode>>
where
    F: FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
{
    let effective = strip_trailing_inline_comments(tokens);
    let split_positions = find_top_level_two_char_op_positions(effective, '|', '>');
    if split_positions.is_empty() {
        return None;
    }

    let seg_policy = MacroSpacingPolicy::OCaml(OcamlContext {
        role: OcamlGroupRole::Other,
        layout: true,
        in_control_header: false,
    });
    let mut errors = None;
    let mut chain = FormattedCode::new();
    let mut start = 0usize;

    for (index, &pipe_pos) in split_positions.iter().enumerate() {
        let segment = &effective[start..pipe_pos];
        if segment.is_empty() {
            return None;
        }
        if index > 0 {
            chain.push_marker(NoArgMarker::SoftBreak);
            chain.format_mut().push_str("|> ");
        }
        match format_regular(segment, seg_policy) {
            Ok(formatted) => chain.append(formatted),
            Err(error) => combine(&mut errors, error),
        }
        start = pipe_pos + 2;
    }

    let last_segment = &effective[start..];
    if last_segment.is_empty() {
        return None;
    }
    chain.push_marker(NoArgMarker::SoftBreak);
    chain.format_mut().push_str("|> ");
    match format_regular(last_segment, seg_policy) {
        Ok(formatted) => chain.append(formatted),
        Err(error) => combine(&mut errors, error),
    }

    let mut out = FormattedCode::new();
    out.push_layout(chain, LayoutPlan::OcamlConsistentGroup);
    push_trailing_inline_comments_with_plan(
        tokens,
        effective.len(),
        trailing_space_comment_suffix(context.in_layout()),
        &mut out,
        &mut errors,
    );

    Some(match errors {
        Some(error) => Err(error),
        None => Ok(out),
    })
}

fn find_first_top_level_equals(tokens: &[TokenTree]) -> Option<usize> {
    tokens
        .iter()
        .enumerate()
        .position(|(index, _)| is_single_equals(tokens, index))
}

fn find_first_top_level_colon(tokens: &[TokenTree]) -> Option<usize> {
    tokens.iter().enumerate().position(|(index, token)| {
        matches!(token, TokenTree::Punct(p) if p.as_char() == ':')
            && !is_compound_colon_at(tokens, index)
            && !is_prefixed_label_colon(tokens, index)
    })
}

fn find_top_level_two_char_op_positions(
    tokens: &[TokenTree],
    first_char: char,
    second_char: char,
) -> Vec<usize> {
    let mut positions = Vec::new();
    let mut index = 0usize;
    while index < tokens.len() {
        if starts_inline_comment(tokens, index) {
            index += 3;
            continue;
        }
        if is_two_char_op_at(tokens, index, first_char, second_char) {
            positions.push(index);
            index += 2;
            continue;
        }
        index += 1;
    }
    positions
}

fn is_two_char_op_at(
    tokens: &[TokenTree],
    pos: usize,
    first_char: char,
    second_char: char,
) -> bool {
    matches!(
        (tokens.get(pos), tokens.get(pos + 1)),
        (Some(TokenTree::Punct(first)), Some(TokenTree::Punct(second)))
            if first.as_char() == first_char
                && first.spacing() == Spacing::Joint
                && second.as_char() == second_char
    )
}

fn is_pipe_gt_at(tokens: &[TokenTree], pos: usize) -> bool {
    is_two_char_op_at(tokens, pos, '|', '>')
}

fn is_unary_sign_position(tokens: &[TokenTree], sign_pos: usize) -> bool {
    if sign_pos == 0 {
        return true;
    }
    match &tokens[sign_pos - 1] {
        TokenTree::Punct(prev) => prev.as_char() != '\'',
        TokenTree::Ident(id) => {
            let word = id.to_string();
            OCAML_PREFIX_OP_KEYWORDS.contains(&word.as_str())
                || matches!(
                    word.as_str(),
                    "do" | "if" | "match" | "try" | "while" | "with"
                )
        }
        _ => false,
    }
}

fn is_opaque_code_or_literal_only(tokens: &[TokenTree]) -> bool {
    tokens.len() == 3
        && matches!(&tokens[0], TokenTree::Punct(p) if p.as_char() == '$')
        && matches!(&tokens[1], TokenTree::Ident(id) if *id == "C" || *id == "L")
        && matches!(&tokens[2], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
}

fn is_method_receiver(tokens: &[TokenTree], hash_pos: usize) -> bool {
    match &tokens[hash_pos - 1] {
        TokenTree::Ident(id) => !matches!(
            id.to_string().as_str(),
            "and"
                | "as"
                | "assert"
                | "begin"
                | "class"
                | "constraint"
                | "do"
                | "done"
                | "downto"
                | "else"
                | "end"
                | "exception"
                | "external"
                | "for"
                | "fun"
                | "function"
                | "functor"
                | "if"
                | "in"
                | "include"
                | "inherit"
                | "initializer"
                | "land"
                | "lazy"
                | "let"
                | "lor"
                | "lsl"
                | "lsr"
                | "lxor"
                | "match"
                | "method"
                | "mod"
                | "module"
                | "mutable"
                | "new"
                | "nonrec"
                | "object"
                | "of"
                | "open"
                | "or"
                | "private"
                | "rec"
                | "sig"
                | "struct"
                | "then"
                | "to"
                | "try"
                | "type"
                | "val"
                | "virtual"
                | "when"
                | "while"
                | "with"
        ),
        TokenTree::Group(g) => matches!(g.delimiter(), Delimiter::Parenthesis | Delimiter::Bracket),
        _ => false,
    }
}

fn is_compound_colon_at(tokens: &[TokenTree], pos: usize) -> bool {
    let Some(TokenTree::Punct(p)) = tokens.get(pos) else {
        return false;
    };
    if p.as_char() != ':' {
        return false;
    }
    if p.spacing() == Spacing::Joint
        && matches!(
            tokens.get(pos + 1),
            Some(TokenTree::Punct(next)) if matches!(next.as_char(), ':' | '=' | '>')
        )
    {
        return true;
    }
    pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Punct(prev) if prev.spacing() == Spacing::Joint && prev.as_char() == ':'
        )
}

fn is_prefixed_label_colon(tokens: &[TokenTree], colon_pos: usize) -> bool {
    let Some(label_start) = consume_ident_or_name_interp_backwards(tokens, colon_pos) else {
        return false;
    };
    label_start > 0
        && matches!(
            &tokens[label_start - 1],
            TokenTree::Punct(p) if matches!(p.as_char(), '~' | '?')
        )
}
