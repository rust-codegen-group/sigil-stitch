//! Scala-owned delimiter, operator, colon, brace, control-flow, and attached
//! RHS classification for `sigil_quote!(Scala { ... })`.
//!
//! Operates strictly on proc-macro token trees so Scala 3's `scalafmt 3.11.5`
//! layout policies (`+1x` callSite `(...)`/`[...]` and `+2x` defnSite
//! `(...)`/`[...]` with zero trailing commas, tight `private[pkg]` /
//! `protected[pkg]`, trailing-underscore `name_ : Type`, spaced `::` / `:::` /
//! `:+` / `+:` / `=:=` / `<:<` / `<:` / `>:` / `=>>` / `list @ head :: tail`,
//! tight vararg `_*` and Scala 3 `xs*`, single-line inline lambda brace
//! padding `{ x => x + 1 }`, multiline block lambda header splitting
//! `list.map { x => ... }`, `for { ... } yield ...` / `for { ... } yield { ... }`
//! and `try`/`catch`/`finally` chaining, `match`/`catch` `case ... =>` tabular
//! arrow alignment, 4-tier attached `= rhs` / `<- rhs`, and 2-tier `=> rhs`) stay
//! target-owned without leaking Scala rules into the shared renderer or
//! generic macro walker.

use proc_macro2::{Delimiter, Group, Spacing, TokenTree};

use super::annotate::TokenAnnotation;
use super::brace_classifier::{BraceKind, has_statement_marker, should_be_block_or_multiline};
use super::recovery::combine;
use super::spacing::{ColonSpacing, MacroSpacingPolicy};
use super::util::{
    consume_ident_or_name_interp_backwards, contains_explicit_soft_break, ends_with_fat_arrow,
    ends_with_sigil_directive, group_has_explicit_newline, is_comma, is_fat_arrow_at, is_ident,
    is_single_equals, is_spans_adjacent, push_trailing_inline_comments, skip_inline_comments,
    skip_inline_comments_same_line, strip_trailing_inline_comments,
};
use crate::ir::{
    DelimitedLayout, DelimitedLoopLayout, FormattedCode, LayoutEdgesPlan, LayoutForceBreak,
    LayoutPlan, LoopTrailingCommaCap, QuoteArg, SingleItemTrailingComma, SingletonCommaPolicy,
    TabColumnKindPlan, TabRowModePlan, TrailingCommaPolicy,
};

/// Active Scala syntactic context threaded through `MacroSpacingPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ScalaContext {
    role: ScalaGroupRole,
    layout: bool,
    in_control_header: bool,
}

/// Syntactic role of a Scala delimited token region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScalaGroupRole {
    Statement,
    CallArguments,
    TypeArguments,
    AnnotationArguments,
    AccessQualifier,
    FunctionParameters,
    TypeParameters,
    ControlHeader,
    ForHeader,
    Tuple,
    TupleType,
    TypeAliasRhs,
    ImportSelector,
    Parenthesized,
    UnstructuredBrace,
}

/// Opening-line lambda signature and remaining body tokens for a multiline
/// Scala block lambda such as `list.map { x =>\n  val y = x + 1\n  y * 2\n}`.
pub(super) struct ScalaMultilineLambda<'a> {
    pub(super) header_tokens: &'a [TokenTree],
    pub(super) body_tokens: &'a [TokenTree],
}

struct AttachedOperatorMatch {
    operator: &'static str,
    op_start: usize,
    rhs_start: usize,
    rhs_end: usize,
    rhs_role: ScalaGroupRole,
}

struct MatchCaseClause {
    arrow_pos: usize,
    rhs_end: usize,
    attach_rhs: bool,
}

const SCALA_MODIFIER_KEYWORDS: &[&str] = &[
    "private",
    "protected",
    "override",
    "final",
    "sealed",
    "abstract",
    "lazy",
    "implicit",
    "inline",
    "opaque",
    "transparent",
    "given",
    "open",
    "infix",
    "erased",
];

const SCALA_CONTROL_HEADER_KEYWORDS: &[&str] = &["if", "while"];

impl ScalaContext {
    pub(super) const fn statement() -> Self {
        Self {
            role: ScalaGroupRole::Statement,
            layout: false,
            in_control_header: false,
        }
    }

    pub(super) const fn control_header() -> Self {
        Self {
            role: ScalaGroupRole::Statement,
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
        matches!(self.role, ScalaGroupRole::Statement) && !self.layout && !self.in_control_header
    }

    pub(super) const fn break_after_comma(self) -> bool {
        self.layout && self.role.has_comma_items()
    }

    pub(super) fn annotate_group(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
    ) -> TokenAnnotation {
        if group.delimiter() == Delimiter::Bracket
            && is_access_modifier_before(tokens, pos)
            && is_spans_adjacent(&tokens[pos - 1], &tokens[pos])
        {
            return TokenAnnotation::CallOpen;
        }
        annotation
    }

    pub(super) fn enter_group(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
        inner: &[TokenTree],
    ) -> Self {
        let role = classify_group_role(self.role, tokens, pos, group, annotation, inner);
        Self {
            role,
            layout: self.layout,
            in_control_header: false,
        }
    }

    /// Return whether a non-layout Scala inline `{ ... }` brace group
    /// (such as `{ x => x + 1 }` or `list.map { x => x + 1 }`) should receive
    /// single-line inner padding spaces while keeping empty `{}`, import
    /// selector blocks (`import pkg.{A, B}`), and manual multiline/`$W` braces
    /// tight.
    pub(super) fn pads_inline_braces(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        inner: &[TokenTree],
    ) -> bool {
        group.delimiter() == Delimiter::Brace
            && !inner.is_empty()
            && !is_import_selector_brace(tokens, pos)
            && !group_has_explicit_newline(group, inner)
            && !contains_explicit_soft_break(inner)
    }

    pub(super) fn annotate_punctuation(
        self,
        tokens: &[TokenTree],
        _annotations: &[TokenAnnotation],
        pos: usize,
        annotation: TokenAnnotation,
    ) -> TokenAnnotation {
        let Some(TokenTree::Punct(p)) = tokens.get(pos) else {
            return annotation;
        };
        match p.as_char() {
            // Scala uses `.` for paths; `::` (cons) and `:::` (concat) are
            // always spaced binary operators, never tight path separators.
            ':' if is_part_of_colon_run(tokens, pos) => {
                if is_start_of_colon_run(tokens, pos) {
                    TokenAnnotation::DoubleColonOp
                } else {
                    TokenAnnotation::Normal
                }
            }
            // Pattern binder `@` (`case list @ head :: tail =>`) has space
            // after `@`, whereas annotations (`@tailrec`, `@JsonCodec(...)`)
            // have `@` span-adjacent to the following token.
            '@' if pos > 0
                && tokens
                    .get(pos + 1)
                    .is_some_and(|next| !is_spans_adjacent(&tokens[pos], next)) =>
            {
                TokenAnnotation::SpacedBinaryPunct
            }
            // Vararg splice: Scala 2 `foo(xs: _*)` and Scala 3 `foo(xs*)`.
            '*' if is_scala_vararg_star(tokens, pos, p) => TokenAnnotation::PostfixStar,
            // Unary `-` after Scala 3 `then` or `do`.
            '-' if pos > 0
                && (is_ident(&tokens[pos - 1], "then") || is_ident(&tokens[pos - 1], "do"))
                && tokens
                    .get(pos + 1)
                    .is_some_and(|next| is_spans_adjacent(&tokens[pos], next)) =>
            {
                TokenAnnotation::PrefixOp
            }
            _ => annotation,
        }
    }

    /// Return an explicit single-token spacing override for `:` in Scala:
    /// - `name_ : Type` (preceding identifier ends with `_`) -> `SpaceBefore`
    /// - symbolic operators starting with `:` (`:+`, `:+=`, etc.) -> `SpaceBefore`
    /// - `for (x: Int <- xs)` (`ForHeader`) -> `Suppress` (avoiding `ForRange` ` : `)
    pub(super) fn colon_spacing(
        self,
        tokens: &[TokenTree],
        annotations: &[TokenAnnotation],
        pos: usize,
    ) -> Option<ColonSpacing> {
        if matches!(
            annotations.get(pos),
            Some(
                TokenAnnotation::MethodCallColon
                    | TokenAnnotation::PathSepComplete
                    | TokenAnnotation::DoubleColonOp
            )
        ) {
            return None;
        }
        let Some(TokenTree::Punct(p)) = tokens.get(pos) else {
            return None;
        };
        if p.as_char() != ':' {
            return None;
        }
        // Symbolic operator starting with `:` such as `:+` (`init :+ last`).
        if p.spacing() == Spacing::Joint
            && let Some(TokenTree::Punct(next)) = tokens.get(pos + 1)
            && is_scala_operator_char(next.as_char())
        {
            return Some(ColonSpacing::SpaceBefore);
        }
        // Scala lexes `name_:` as one identifier, so keep `name_ : Type`,
        // while standalone `_` wildcard uses compact `_: Type` (`case _: String =>`,
        // `(_: Int) + 1`, `for (_: Int <- xs)`).
        if pos > 0
            && let TokenTree::Ident(id) = &tokens[pos - 1]
        {
            let name = id.to_string();
            if name.len() > 1 && name.ends_with('_') {
                return Some(ColonSpacing::SpaceBefore);
            }
        }
        if self.role == ScalaGroupRole::ForHeader {
            return Some(ColonSpacing::Suppress);
        }
        None
    }

    pub(super) fn layout_spec(
        self,
        group: &Group,
        inner: &[TokenTree],
        open: &str,
        close: &str,
    ) -> Option<LayoutPlan> {
        if group.delimiter() == Delimiter::None
            || inner.is_empty()
            || group_has_explicit_newline(group, inner)
            || contains_explicit_soft_break(inner)
        {
            return None;
        }

        match self.role {
            ScalaGroupRole::FunctionParameters | ScalaGroupRole::TupleType => {
                Some(LayoutPlan::ScalaDefnDelimited {
                    open: "(",
                    close: ")",
                })
            }
            ScalaGroupRole::TypeParameters => Some(LayoutPlan::ScalaDefnDelimited {
                open: "[",
                close: "]",
            }),
            ScalaGroupRole::ControlHeader | ScalaGroupRole::ForHeader => {
                Some(LayoutPlan::Delimited(DelimitedLayout {
                    edges: LayoutEdgesPlan::Coupled,
                    trailing_comma: TrailingCommaPolicy::Never,
                    force_break: LayoutForceBreak::Automatic,
                    delimited_loop: None,
                    flat_prefix: open.to_owned(),
                    flat_suffix: close.to_owned(),
                    broken_prefix: open.to_owned(),
                    broken_suffix: close.to_owned(),
                }))
            }
            ScalaGroupRole::CallArguments
            | ScalaGroupRole::TypeArguments
            | ScalaGroupRole::AnnotationArguments
            | ScalaGroupRole::Tuple
            | ScalaGroupRole::ImportSelector => Some(call_site_comma_layout(open, close)),
            ScalaGroupRole::Statement
            | ScalaGroupRole::AccessQualifier
            | ScalaGroupRole::TypeAliasRhs
            | ScalaGroupRole::Parenthesized
            | ScalaGroupRole::UnstructuredBrace => None,
        }
    }

    fn match_attached_equals(self, tokens: &[TokenTree]) -> Option<AttachedOperatorMatch> {
        if !self.is_statement_root() || tokens.len() < 3 {
            return None;
        }

        let decl_start = skip_annotations_and_modifiers(tokens);
        let decl_kw = match tokens.get(decl_start) {
            Some(TokenTree::Ident(id)) => id.to_string(),
            _ => return None,
        };
        if !matches!(decl_kw.as_str(), "val" | "var" | "type" | "def") {
            return None;
        }
        let is_type_alias = decl_kw == "type";

        let eq_pos = find_top_level_scala_equals(tokens, decl_start + 1)?;
        let raw_rhs = &tokens[eq_pos + 1..];
        let rhs = strip_trailing_inline_comments(raw_rhs);
        if rhs.is_empty() || contains_explicit_soft_break(rhs) {
            return None;
        }

        // Preserve explicit multiline RHS expressions.
        let eq_line = tokens[eq_pos].span().end().line;
        let first_line = rhs.first()?.span().start().line;
        let last_line = rhs.last()?.span().end().line;
        if first_line != eq_line || last_line != first_line {
            return None;
        }

        // Exclude control-flow, bare `{ ... }`, and `$C(...)`/`$L(...)` RHS expressions.
        if is_scala_control_flow_rhs(rhs)
            || matches!(rhs, [TokenTree::Group(g)] if g.delimiter() == Delimiter::Brace)
            || has_top_level_code_or_literal_splice(rhs)
        {
            return None;
        }

        Some(AttachedOperatorMatch {
            operator: "=",
            op_start: eq_pos,
            rhs_start: eq_pos + 1,
            rhs_end: eq_pos + 1 + rhs.len(),
            rhs_role: if is_type_alias {
                ScalaGroupRole::TypeAliasRhs
            } else {
                ScalaGroupRole::Parenthesized
            },
        })
    }

    fn match_for_generator(self, tokens: &[TokenTree]) -> Option<AttachedOperatorMatch> {
        if !self.is_statement_root() || tokens.len() < 4 {
            return None;
        }
        if matches!(
            tokens.first(),
            Some(TokenTree::Ident(id))
                if matches!(
                    id.to_string().as_str(),
                    "val"
                        | "var"
                        | "def"
                        | "type"
                        | "class"
                        | "trait"
                        | "enum"
                        | "object"
                        | "case"
                        | "import"
                        | "package"
                )
        ) {
            return None;
        }

        let arrow_pos = find_top_level_left_arrow(tokens)?;
        if find_top_level_scala_equals(&tokens[..arrow_pos], 0).is_some() {
            return None;
        }

        let raw_rhs = &tokens[arrow_pos + 2..];
        let rhs = strip_trailing_inline_comments(raw_rhs);
        if rhs.is_empty() || contains_explicit_soft_break(rhs) {
            return None;
        }

        let arrow_line = tokens[arrow_pos + 1].span().end().line;
        let first_line = rhs.first()?.span().start().line;
        let last_line = rhs.last()?.span().end().line;
        if first_line != arrow_line || last_line != first_line {
            return None;
        }

        if is_scala_control_flow_rhs(rhs)
            || matches!(rhs, [TokenTree::Group(g)] if g.delimiter() == Delimiter::Brace)
            || has_top_level_code_or_literal_splice(rhs)
        {
            return None;
        }

        Some(AttachedOperatorMatch {
            operator: "<-",
            op_start: arrow_pos,
            rhs_start: arrow_pos + 2,
            rhs_end: arrow_pos + 2 + rhs.len(),
            rhs_role: ScalaGroupRole::Parenthesized,
        })
    }

    fn match_case_clause(self, tokens: &[TokenTree]) -> Option<MatchCaseClause> {
        if !self.is_statement_root() || tokens.len() < 4 || !is_ident(&tokens[0], "case") {
            return None;
        }
        // Exclude `case class ...` and `case object ...`.
        if tokens
            .get(1)
            .is_some_and(|t| is_ident(t, "class") || is_ident(t, "object"))
        {
            return None;
        }
        let arrow_pos = find_top_level_fat_arrow(tokens, 1)?;
        let raw_rhs = &tokens[arrow_pos + 2..];
        let rhs = strip_trailing_inline_comments(raw_rhs);
        let rhs_end = arrow_pos + 2 + rhs.len();
        let attach_rhs = if rhs.is_empty() || contains_explicit_soft_break(rhs) {
            false
        } else {
            let arrow_line = tokens[arrow_pos + 1].span().end().line;
            let first_line = rhs[0].span().start().line;
            let last_line = rhs[rhs.len() - 1].span().end().line;
            first_line == arrow_line
                && last_line == first_line
                && !is_scala_control_flow_rhs(rhs)
                && !matches!(rhs, [TokenTree::Group(g)] if g.delimiter() == Delimiter::Brace)
                && !has_top_level_code_or_literal_splice(rhs)
        };
        Some(MatchCaseClause {
            arrow_pos,
            rhs_end,
            attach_rhs,
        })
    }
}

fn call_site_comma_layout(open: &str, close: &str) -> LayoutPlan {
    LayoutPlan::Delimited(DelimitedLayout {
        edges: LayoutEdgesPlan::Coupled,
        trailing_comma: TrailingCommaPolicy::Never,
        force_break: LayoutForceBreak::Automatic,
        delimited_loop: Some(DelimitedLoopLayout {
            edges: LayoutEdgesPlan::Coupled,
            singleton_comma: SingletonCommaPolicy::ForceBroken,
            trailing_comma_cap: LoopTrailingCommaCap::Forbidden,
            single_item_trailing: SingleItemTrailingComma::Never,
        }),
        flat_prefix: open.to_owned(),
        flat_suffix: close.to_owned(),
        broken_prefix: open.to_owned(),
        broken_suffix: close.to_owned(),
    })
}

/// Format special top-level Scala statements:
/// - `case <pat> => [<rhs>]` with `TabRow(FlushAfterMultiline)` + `TabColumn`
///   aligning `=>` across consecutive `match`/`catch` cases (matching
///   `scalafmt 3.11.5`'s default `align.preset = some`), plus 2-tier `=> rhs`
///   wrapping;
/// - `<pat> <- <rhs>` `for`-comprehension generators with 4-tier `<- rhs`;
/// - `val`/`var`/`type`/`def ... = <rhs>` with 4-tier `= rhs`.
pub(super) fn format_special_statement(
    tokens: &[TokenTree],
    context: ScalaContext,
    mut format_fragment: impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> Option<syn::Result<FormattedCode>> {
    if let Some(clause) = context.match_case_clause(tokens) {
        return Some(format_case_clause(tokens, clause, &mut format_fragment));
    }
    let matched = context
        .match_for_generator(tokens)
        .or_else(|| context.match_attached_equals(tokens))?;
    Some(format_attached_operator_statement(
        tokens,
        matched,
        context,
        &mut format_fragment,
    ))
}

fn format_attached_operator_statement(
    tokens: &[TokenTree],
    matched: AttachedOperatorMatch,
    context: ScalaContext,
    format_fragment: &mut impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> syn::Result<FormattedCode> {
    let mut errors = None;
    let lhs = match format_fragment(
        &tokens[..matched.op_start],
        MacroSpacingPolicy::Scala(context),
    ) {
        Ok(out) => Some(out),
        Err(error) => {
            combine(&mut errors, error);
            None
        }
    };
    let rhs_policy = MacroSpacingPolicy::Scala(ScalaContext {
        role: matched.rhs_role,
        layout: false,
        in_control_header: false,
    });
    let rhs = match format_fragment(&tokens[matched.rhs_start..matched.rhs_end], rhs_policy) {
        Ok(rhs) => Some(rhs),
        Err(error) => {
            combine(&mut errors, error);
            None
        }
    };
    let mut out = match (lhs, rhs) {
        (Some(mut lhs), Some(rhs)) => {
            lhs.format_mut().push(' ');
            lhs.push_layout(
                rhs,
                LayoutPlan::ScalaAttachedOperatorRhs {
                    operator: matched.operator,
                },
            );
            lhs
        }
        (Some(lhs), None) => lhs,
        (None, _) => FormattedCode::new(),
    };
    push_trailing_inline_comments(tokens, matched.rhs_end, &mut out, &mut errors);
    match errors {
        Some(error) => Err(error),
        None => Ok(out),
    }
}

fn format_case_clause(
    tokens: &[TokenTree],
    clause: MatchCaseClause,
    format_fragment: &mut impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> syn::Result<FormattedCode> {
    let mut errors = None;
    let inner_policy = MacroSpacingPolicy::Scala(ScalaContext {
        role: ScalaGroupRole::Parenthesized,
        layout: false,
        in_control_header: false,
    });
    let lhs = match format_fragment(&tokens[..clause.arrow_pos], inner_policy) {
        Ok(out) => Some(out),
        Err(error) => {
            combine(&mut errors, error);
            None
        }
    };
    let rhs_slice = &tokens[clause.arrow_pos + 2..clause.rhs_end];
    let rhs = if rhs_slice.is_empty() {
        None
    } else {
        match format_fragment(rhs_slice, inner_policy) {
            Ok(rhs) => Some(rhs),
            Err(error) => {
                combine(&mut errors, error);
                None
            }
        }
    };
    let mut row = match (lhs, rhs) {
        (Some(mut lhs), Some(rhs)) if clause.attach_rhs => {
            lhs.push_argument(QuoteArg::TabColumn {
                kind: TabColumnKindPlan::Space,
            });
            lhs.push_layout(rhs, LayoutPlan::ScalaAttachedOperatorRhs { operator: "=>" });
            lhs
        }
        (Some(mut lhs), Some(rhs)) => {
            lhs.push_argument(QuoteArg::TabColumn {
                kind: TabColumnKindPlan::Space,
            });
            lhs.format_mut().push_str("=> ");
            lhs.append(rhs);
            lhs
        }
        (Some(mut lhs), None) => {
            lhs.push_argument(QuoteArg::TabColumn {
                kind: TabColumnKindPlan::Space,
            });
            lhs.format_mut().push_str("=>");
            lhs
        }
        (None, _) => FormattedCode::new(),
    };
    push_trailing_inline_comments(tokens, clause.rhs_end, &mut row, &mut errors);
    match errors {
        Some(error) => Err(error),
        None => {
            let mut wrapped = FormattedCode::new();
            wrapped.push_layout(
                row,
                LayoutPlan::TabRow {
                    mode: TabRowModePlan::FlushAfterMultiline,
                },
            );
            Ok(wrapped)
        }
    }
}

/// Split a multiline Scala brace group whose opening line carries a block
/// lambda parameter header ending in `=>` (such as
/// `list.map { x =>\n  val y = x + 1\n  y * 2\n}` or
/// `val f = { x: Int =>\n  x + 1\n}`), excluding `match`/`catch`/`case` blocks.
pub(super) fn split_scala_multiline_lambda<'a>(
    prefix_tokens: &[TokenTree],
    group: &Group,
    inner: &'a [TokenTree],
) -> Option<ScalaMultilineLambda<'a>> {
    if group.delimiter() != Delimiter::Brace
        || inner.is_empty()
        || group.span().end().line <= group.span().start().line
        || ends_with_sigil_directive(prefix_tokens)
    {
        return None;
    }
    if is_scala_non_lambda_block_header(prefix_tokens) {
        return None;
    }
    let open_line = group.span().start().line;
    let first_line_end = inner
        .iter()
        .position(|t| t.span().start().line > open_line)
        .unwrap_or(inner.len());
    if first_line_end == 0 {
        return None;
    }
    let first_line = &inner[..first_line_end];
    let header_core = strip_trailing_inline_comments(first_line);
    if header_core.first().is_some_and(|t| is_ident(t, "case")) || !ends_with_fat_arrow(header_core)
    {
        return None;
    }
    let header_end = skip_inline_comments_same_line(inner, header_core.len(), open_line);
    Some(ScalaMultilineLambda {
        header_tokens: &inner[..header_end],
        body_tokens: &inner[header_end..],
    })
}

/// Return whether `group` in `sigil_quote!(Scala { ... })` is a multiline
/// or semicolon-bearing block (rather than an inline single-line brace).
pub(super) fn is_scala_multiline_block(prefix_tokens: &[TokenTree], group: &Group) -> bool {
    if ends_with_sigil_directive(prefix_tokens) {
        return false;
    }
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    should_be_block_or_multiline(group) || group_has_explicit_newline(group, &inner)
}

/// Return whether a normalized Scala control-flow header introduces a `for`
/// comprehension (`for`, `val result = for`, `return for`, `def pairs = for`,
/// etc.) eligible for `yield` chaining.
pub(super) fn is_scala_for_header(tokens: &[TokenTree]) -> bool {
    let core = strip_trailing_inline_comments(tokens);
    core.last().is_some_and(|t| is_ident(t, "for"))
}

/// Classify a brace group in `sigil_quote!(Scala { ... })`.
///
/// - Multiline, semicolon-bearing, or statement-marker braces (including
///   `val x = { ... }`, parameterless `def foo: Int = { ... }`, `for { ... }`,
///   `match { ... }`, `try { ... }`, and multiline block lambdas) are
///   control-flow blocks.
/// - Empty single-line `{}` stays inline (`class Empty {}`, `trait Empty {}`,
///   `def noop(): Unit = {}`, `list.map {}`) unless followed by `else`,
///   `catch`, `finally`, or `yield`.
/// - Non-empty single-line inline lambdas (`list.map { x => x + 1 }`,
///   `val f = { x: Int => x + 1 }`, chained `.filter { ... }.map { ... }`)
///   stay inline with brace padding, while control-flow/declaration headers
///   become blocks.
pub(super) fn classify_scala_brace(
    prefix_tokens: &[TokenTree],
    group: &Group,
    after_tokens: &[TokenTree],
) -> BraceKind {
    if ends_with_sigil_directive(prefix_tokens) {
        return BraceKind::Literal;
    }
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    if should_be_block_or_multiline(group)
        || group_has_explicit_newline(group, &inner)
        || has_statement_marker(group)
    {
        return BraceKind::ControlFlow;
    }

    let followed_by_chain = after_tokens.first().is_some_and(|next| {
        is_ident(next, "else")
            || is_ident(next, "catch")
            || is_ident(next, "finally")
            || is_ident(next, "yield")
    });
    if group.stream().is_empty() {
        return if followed_by_chain {
            BraceKind::ControlFlow
        } else {
            BraceKind::Literal
        };
    }

    if followed_by_chain {
        return BraceKind::ControlFlow;
    }

    if matches!(after_tokens.first(), Some(TokenTree::Punct(p)) if p.as_char() == '.') {
        return BraceKind::Literal;
    }

    if is_scala_non_lambda_block_header(prefix_tokens) {
        BraceKind::ControlFlow
    } else {
        BraceKind::Literal
    }
}

impl ScalaGroupRole {
    const fn has_comma_items(self) -> bool {
        matches!(
            self,
            Self::CallArguments
                | Self::TypeArguments
                | Self::AnnotationArguments
                | Self::FunctionParameters
                | Self::TypeParameters
                | Self::Tuple
                | Self::TupleType
                | Self::ImportSelector
        )
    }
}

fn is_import_selector_brace(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0 && matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == '.')
}

fn is_scala_tuple_type_position(
    parent_role: ScalaGroupRole,
    tokens: &[TokenTree],
    pos: usize,
) -> bool {
    if matches!(
        parent_role,
        ScalaGroupRole::TypeAliasRhs
            | ScalaGroupRole::TypeArguments
            | ScalaGroupRole::TypeParameters
            | ScalaGroupRole::TupleType
    ) {
        return true;
    }
    // Directly after a single `:` type-ascription colon (excluding `::` cons
    // and `:+` / `:+=` symbolic operators).
    if pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Punct(p) if p.as_char() == ':' && p.spacing() == Spacing::Alone
        )
        && !is_part_of_colon_run(tokens, pos - 1)
    {
        return true;
    }
    // Directly after `=` in an unsplit `type Name = (A, B) | C` declaration.
    if pos > 0 && is_scala_single_equals(tokens, pos - 1) {
        let decl_start = skip_annotations_and_modifiers(tokens);
        return tokens.get(decl_start).is_some_and(|t| is_ident(t, "type"));
    }
    false
}

fn classify_group_role(
    parent_role: ScalaGroupRole,
    tokens: &[TokenTree],
    pos: usize,
    group: &Group,
    annotation: TokenAnnotation,
    inner: &[TokenTree],
) -> ScalaGroupRole {
    match group.delimiter() {
        Delimiter::None => ScalaGroupRole::Parenthesized,
        Delimiter::Brace => {
            if is_import_selector_brace(tokens, pos) {
                ScalaGroupRole::ImportSelector
            } else {
                ScalaGroupRole::UnstructuredBrace
            }
        }
        Delimiter::Bracket => {
            if is_access_modifier_before(tokens, pos) {
                ScalaGroupRole::AccessQualifier
            } else if is_scala_declaration_type_params(tokens, pos)
                || is_type_lambda_arrow_at(tokens, pos + 1)
            {
                ScalaGroupRole::TypeParameters
            } else {
                ScalaGroupRole::TypeArguments
            }
        }
        Delimiter::Parenthesis => {
            if is_for_header_before(tokens, pos) {
                ScalaGroupRole::ForHeader
            } else if is_control_header_before(tokens, pos) {
                ScalaGroupRole::ControlHeader
            } else if is_annotation_before(tokens, pos) {
                ScalaGroupRole::AnnotationArguments
            } else if is_fat_arrow_at(tokens, pos + 1)
                || is_scala_declaration_parameter_group(tokens, pos, inner)
            {
                ScalaGroupRole::FunctionParameters
            } else if annotation == TokenAnnotation::CallOpen {
                ScalaGroupRole::CallArguments
            } else if inner.iter().any(is_comma) || super::util::is_single_comma_for_loop(inner) {
                if is_scala_tuple_type_position(parent_role, tokens, pos) {
                    ScalaGroupRole::TupleType
                } else {
                    ScalaGroupRole::Tuple
                }
            } else {
                ScalaGroupRole::Parenthesized
            }
        }
    }
}

fn is_for_header_before(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0 && is_ident(&tokens[pos - 1], "for")
}

fn is_control_header_before(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Ident(id)
                if SCALA_CONTROL_HEADER_KEYWORDS.contains(&id.to_string().as_str())
        )
}

fn is_access_modifier_before(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0 && (is_ident(&tokens[pos - 1], "private") || is_ident(&tokens[pos - 1], "protected"))
}

fn is_type_lambda_arrow_at(tokens: &[TokenTree], pos: usize) -> bool {
    matches!(
        (tokens.get(pos), tokens.get(pos + 1), tokens.get(pos + 2)),
        (
            Some(TokenTree::Punct(eq)),
            Some(TokenTree::Punct(gt1)),
            Some(TokenTree::Punct(gt2)),
        ) if eq.as_char() == '='
            && eq.spacing() == Spacing::Joint
            && gt1.as_char() == '>'
            && gt1.spacing() == Spacing::Joint
            && gt2.as_char() == '>'
    )
}

fn consume_ident_or_interp_backwards(tokens: &[TokenTree], end: usize) -> Option<usize> {
    if end > 0 && matches!(&tokens[end - 1], TokenTree::Ident(_)) {
        return Some(end - 1);
    }
    if end >= 3
        && matches!(&tokens[end - 1], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
        && (is_ident(&tokens[end - 2], "N") || is_ident(&tokens[end - 2], "T"))
        && matches!(&tokens[end - 3], TokenTree::Punct(p) if p.as_char() == '$')
    {
        return Some(end - 3);
    }
    None
}

fn is_annotation_before(tokens: &[TokenTree], pos: usize) -> bool {
    let mut cursor = pos;
    let Some(start) = consume_ident_or_interp_backwards(tokens, cursor) else {
        return false;
    };
    cursor = start;
    while cursor >= 2 && matches!(&tokens[cursor - 1], TokenTree::Punct(p) if p.as_char() == '.') {
        let Some(prev_start) = consume_ident_or_interp_backwards(tokens, cursor - 1) else {
            return false;
        };
        cursor = prev_start;
    }
    cursor > 0
        && matches!(&tokens[cursor - 1], TokenTree::Punct(p) if p.as_char() == '@')
        && !(cursor >= 2 && is_spans_adjacent(&tokens[cursor - 2], &tokens[cursor - 1]))
}

fn is_scala_declaration_type_params(tokens: &[TokenTree], pos: usize) -> bool {
    let Some(name_start) = consume_ident_or_interp_backwards(tokens, pos) else {
        return false;
    };
    if name_start == 0 {
        return false;
    }
    matches!(
        &tokens[name_start - 1],
        TokenTree::Ident(id)
            if matches!(
                id.to_string().as_str(),
                "def" | "class" | "trait" | "enum" | "type"
            )
    )
}

fn is_scala_declaration_parameter_group(
    tokens: &[TokenTree],
    pos: usize,
    inner: &[TokenTree],
) -> bool {
    let decl_start = skip_annotations_and_modifiers(tokens);
    let Some(TokenTree::Ident(first_kw)) = tokens.get(decl_start) else {
        return false;
    };
    let kw = first_kw.to_string();
    let head_start = if kw == "case" {
        if tokens
            .get(decl_start + 1)
            .is_some_and(|t| is_ident(t, "class"))
        {
            decl_start + 1
        } else {
            // Enum case with typed payload `case Completed(a: String, b: Int)`
            // (distinct from `case Some(x, y) => ...` match patterns).
            return pos > decl_start + 1
                && consume_ident_or_name_interp_backwards(tokens, pos) == Some(decl_start + 1)
                && find_top_level_fat_arrow(tokens, pos + 1).is_none()
                && inner
                    .iter()
                    .any(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == ':'));
        }
    } else if matches!(kw.as_str(), "def" | "class" | "enum") {
        decl_start
    } else {
        return false;
    };

    if pos <= head_start + 1 {
        return false;
    }

    // Must appear before any top-level `=`, `extends`, or `:` return annotation.
    for index in (head_start + 1)..pos {
        if is_scala_single_equals(tokens, index)
            || is_ident(&tokens[index], "extends")
            || matches!(&tokens[index], TokenTree::Punct(p) if p.as_char() == ':')
        {
            return false;
        }
    }

    // Immediately follows the declaration name, `[typeParams]`, or a preceding
    // curried `(...)` parameter clause.
    matches!(
        &tokens[pos - 1],
        TokenTree::Group(g) if matches!(g.delimiter(), Delimiter::Bracket | Delimiter::Parenthesis)
    ) || consume_ident_or_name_interp_backwards(tokens, pos).is_some()
}

fn is_part_of_colon_run(tokens: &[TokenTree], pos: usize) -> bool {
    let prev_colon = pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Punct(prev) if prev.as_char() == ':' && prev.spacing() == Spacing::Joint
        );
    let next_colon = matches!(
        &tokens[pos],
        TokenTree::Punct(cur) if cur.as_char() == ':' && cur.spacing() == Spacing::Joint
    ) && matches!(
        tokens.get(pos + 1),
        Some(TokenTree::Punct(next)) if next.as_char() == ':'
    );
    prev_colon || next_colon
}

fn is_start_of_colon_run(tokens: &[TokenTree], pos: usize) -> bool {
    !(pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Punct(prev) if prev.as_char() == ':' && prev.spacing() == Spacing::Joint
        ))
}

fn is_scala_operator_char(ch: char) -> bool {
    matches!(
        ch,
        '+' | '-'
            | '*'
            | '/'
            | '%'
            | '<'
            | '>'
            | '='
            | '!'
            | '?'
            | '|'
            | '&'
            | '^'
            | '~'
            | '@'
            | '#'
            | ':'
    )
}

fn is_scala_vararg_star(tokens: &[TokenTree], pos: usize, star: &proc_macro2::Punct) -> bool {
    if pos == 0 {
        return false;
    }
    if !is_spans_adjacent(&tokens[pos - 1], &tokens[pos]) {
        return false;
    }
    // Must end the argument item (followed by end-of-group or `,`, ignoring
    // inline `$comment(...)` directives such as `foo(xs* $comment("spread"))`).
    // In `foo(xs*, y)`, Rust's tokenizer marks `*` as `Spacing::Joint` with `,`,
    // whereas multi-character operators like `**` or `*=` have a non-comma next token.
    let next_pos = skip_inline_comments(tokens, pos + 1);
    let ends_item = match tokens.get(next_pos) {
        None => star.spacing() == Spacing::Alone,
        Some(next) => is_comma(next),
    };
    if !ends_item {
        return false;
    }
    // Either `xs: _*` or Scala 3 `xs*` / `get()*` / `$N(xs)*`.
    matches!(&tokens[pos - 1], TokenTree::Ident(_) | TokenTree::Group(_))
}

fn consume_ident_or_interp_forward(tokens: &[TokenTree], start: usize) -> Option<usize> {
    if matches!(tokens.get(start), Some(TokenTree::Ident(_))) {
        return Some(start + 1);
    }
    if start + 2 < tokens.len()
        && matches!(&tokens[start], TokenTree::Punct(p) if p.as_char() == '$')
        && (is_ident(&tokens[start + 1], "N") || is_ident(&tokens[start + 1], "T"))
        && matches!(&tokens[start + 2], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
    {
        return Some(start + 3);
    }
    None
}

fn skip_annotations_and_modifiers(tokens: &[TokenTree]) -> usize {
    let mut index = 0;
    while index < tokens.len() {
        if matches!(&tokens[index], TokenTree::Punct(p) if p.as_char() == '@') {
            index += 1;
            if let Some(after_name) = consume_ident_or_interp_forward(tokens, index) {
                index = after_name;
            }
            while matches!(tokens.get(index), Some(TokenTree::Punct(p)) if p.as_char() == '.') {
                let Some(after_seg) = consume_ident_or_interp_forward(tokens, index + 1) else {
                    break;
                };
                index = after_seg;
            }
            if matches!(
                tokens.get(index),
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
            ) {
                index += 1;
            }
            continue;
        }
        if let TokenTree::Ident(id) = &tokens[index]
            && SCALA_MODIFIER_KEYWORDS.contains(&id.to_string().as_str())
        {
            index += 1;
            if matches!(
                tokens.get(index),
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Bracket
            ) {
                index += 1;
            }
            continue;
        }
        break;
    }
    index
}

fn is_scala_single_equals(tokens: &[TokenTree], pos: usize) -> bool {
    if !is_single_equals(tokens, pos) {
        return false;
    }
    // Also exclude `=:=` (`=` Joint followed by `:`) and any symbolic operator
    // starting with `=`.
    if let Some(TokenTree::Punct(eq)) = tokens.get(pos)
        && eq.spacing() == Spacing::Joint
        && matches!(tokens.get(pos + 1), Some(TokenTree::Punct(next)) if is_scala_operator_char(next.as_char()))
    {
        return false;
    }
    true
}

fn find_top_level_scala_equals(tokens: &[TokenTree], start: usize) -> Option<usize> {
    (start..tokens.len()).find(|&index| is_scala_single_equals(tokens, index))
}

fn find_top_level_left_arrow(tokens: &[TokenTree]) -> Option<usize> {
    for index in 0..tokens.len().saturating_sub(1) {
        if matches!(
            (&tokens[index], &tokens[index + 1]),
            (TokenTree::Punct(lt), TokenTree::Punct(dash))
                if lt.as_char() == '<'
                    && lt.spacing() == Spacing::Joint
                    && dash.as_char() == '-'
                    && dash.spacing() == Spacing::Alone
        ) {
            return Some(index);
        }
    }
    None
}

fn find_top_level_fat_arrow(tokens: &[TokenTree], start: usize) -> Option<usize> {
    for index in start..tokens.len().saturating_sub(1) {
        if is_fat_arrow_at(tokens, index) {
            // Exclude `=>>` type lambda arrows.
            if matches!(
                &tokens[index + 1],
                TokenTree::Punct(gt) if gt.spacing() == Spacing::Joint
            ) {
                continue;
            }
            return Some(index);
        }
    }
    None
}

fn is_scala_control_flow_rhs(rhs: &[TokenTree]) -> bool {
    matches!(
        rhs.first(),
        Some(TokenTree::Ident(id))
            if matches!(id.to_string().as_str(), "if" | "try" | "for" | "while")
    ) || rhs.iter().any(|t| is_ident(t, "match"))
}

fn has_top_level_code_or_literal_splice(rhs: &[TokenTree]) -> bool {
    (0..rhs.len().saturating_sub(1)).any(|index| {
        matches!(&rhs[index], TokenTree::Punct(p) if p.as_char() == '$')
            && (is_ident(&rhs[index + 1], "C") || is_ident(&rhs[index + 1], "L"))
    })
}

fn is_scala_non_lambda_block_header(prefix_tokens: &[TokenTree]) -> bool {
    let core = strip_trailing_inline_comments(prefix_tokens);
    if core.is_empty() {
        return false;
    }
    if core.last().is_some_and(|last| {
        is_ident(last, "match")
            || is_ident(last, "try")
            || is_ident(last, "catch")
            || is_ident(last, "finally")
            || is_ident(last, "else")
            || is_ident(last, "for")
            || is_ident(last, "yield")
    }) {
        return true;
    }
    let start = skip_annotations_and_modifiers(core);
    let Some(first) = core.get(start) else {
        return false;
    };
    if is_ident(first, "if")
        || is_ident(first, "while")
        || is_ident(first, "for")
        || is_ident(first, "try")
        || is_ident(first, "class")
        || is_ident(first, "trait")
        || is_ident(first, "object")
        || is_ident(first, "enum")
        || (is_ident(first, "case")
            && core
                .get(start + 1)
                .is_some_and(|next| is_ident(next, "class") || is_ident(next, "object")))
    {
        return true;
    }
    // `def ... = { ... }` is a function body block, whereas `val f = { x => ... }`
    // is a lambda literal when single-line.
    if is_ident(first, "def")
        && core
            .last()
            .is_some_and(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == '='))
    {
        return true;
    }
    false
}
