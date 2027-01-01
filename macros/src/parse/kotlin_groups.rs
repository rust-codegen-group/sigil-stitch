//! Kotlin-owned delimiter, angle-generic, subscript, label, colon, brace, and
//! attached-equals classification for `sigil_quote!(Kotlin { ... })`.
//!
//! Operates strictly on proc-macro token trees so Kotlin's `ktfmt 0.65.1`
//! layout policies (`IfBroken` trailing commas on `(...)`/`<...>`, zero
//! trailing commas with attached `]` on `[...]` subscripts, 3-tier `= rhs` on
//! `val`/`var`/`typealias`/`fun ... = rhs`, spaced ` : ` on supertypes,
//! generic bounds, `where` clauses, and constructor delegation, tight `..<`
//! ranges, `@field:$T(...)` use-site annotations, `return@forEach` / `loop@`
//! labels, `::$N(...)` callable references, trailing lambdas, and inline brace
//! padding) stay target-owned without leaking Kotlin rules into the shared
//! renderer or generic macro walker.

use proc_macro2::{Delimiter, Group, Spacing, TokenTree};

use super::annotate::TokenAnnotation;
use super::brace_classifier::{BraceKind, has_statement_marker, should_be_block_or_multiline};
use super::recovery::combine;
use super::spacing::{ColonSpacing, MacroSpacingPolicy};
use super::util::{
    AngleGroupMatch, angle_group_has_explicit_newline, consume_ident_or_name_interp_backwards,
    contains_explicit_soft_break, contains_semicolon, ends_with_thin_arrow,
    find_matching_generic_close, find_matching_generic_open, group_has_explicit_newline, is_comma,
    is_ident, is_single_equals, is_spans_adjacent, is_thin_arrow_at, push_trailing_inline_comments,
    skip_balanced_angles, strip_trailing_inline_comments,
};
use crate::ir::{
    DelimitedLayout, DelimitedLoopLayout, FormattedCode, LayoutEdgesPlan, LayoutForceBreak,
    LayoutPlan, LoopTrailingCommaCap, SingleItemTrailingComma, SingletonCommaPolicy,
    TrailingCommaPolicy,
};

/// Active Kotlin syntactic context threaded through `MacroSpacingPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct KotlinContext {
    role: KotlinGroupRole,
    layout: bool,
    in_control_header: bool,
}

/// Syntactic role of a Kotlin delimited token region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KotlinGroupRole {
    Statement,
    CallArguments,
    FunctionParameters,
    LambdaParameters,
    AnnotationArguments,
    TypeParameters,
    TypeArguments,
    Subscript,
    ControlHeader,
    ForHeader,
    Parenthesized,
    UnstructuredBrace,
}

/// Matched top-level Kotlin `val`/`var`/`typealias`/`fun ... = rhs` statement.
struct AttachedEqualsMatch {
    eq_pos: usize,
    rhs_end: usize,
    cascade_lhs: bool,
}

const KOTLIN_MODIFIER_KEYWORDS: &[&str] = &[
    "public",
    "private",
    "protected",
    "internal",
    "open",
    "final",
    "abstract",
    "sealed",
    "data",
    "inner",
    "value",
    "enum",
    "annotation",
    "companion",
    "override",
    "suspend",
    "inline",
    "noinline",
    "crossinline",
    "reified",
    "operator",
    "infix",
    "tailrec",
    "external",
    "expect",
    "actual",
    "vararg",
    "lateinit",
    "const",
];

const KOTLIN_USE_SITE_TARGETS: &[&str] = &[
    "file", "property", "field", "get", "set", "receiver", "param", "setparam", "delegate",
];

const KOTLIN_CONTROL_HEADER_KEYWORDS: &[&str] = &["if", "while", "when", "catch"];

const KOTLIN_LABEL_REF_KEYWORDS: &[&str] = &["return", "break", "continue", "this", "super"];

impl KotlinContext {
    pub(super) const fn statement() -> Self {
        Self {
            role: KotlinGroupRole::Statement,
            layout: false,
            in_control_header: false,
        }
    }

    pub(super) const fn control_header() -> Self {
        Self {
            role: KotlinGroupRole::Statement,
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
        matches!(self.role, KotlinGroupRole::Statement) && !self.layout && !self.in_control_header
    }

    pub(super) const fn break_after_comma(self) -> bool {
        self.layout && self.role.has_comma_items()
    }

    pub(super) fn loop_trailing_comma_cap(self) -> LoopTrailingCommaCap {
        if self.role == KotlinGroupRole::Subscript {
            LoopTrailingCommaCap::Forbidden
        } else {
            LoopTrailingCommaCap::Allowed
        }
    }

    pub(super) fn enter_group(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
        _inner: &[TokenTree],
    ) -> Self {
        let role = classify_group_role(self.role, tokens, pos, group, annotation);
        Self {
            role,
            layout: self.layout,
            in_control_header: false,
        }
    }

    /// Return whether a non-layout Kotlin inline `{ ... }` brace group
    /// (such as `{ it * 2 }`, `{ x: Int -> x + 1 }`, `with(b) { append(1) }`)
    /// should receive single-line inner padding spaces while keeping empty `{}`
    /// and manual multiline/`$W` braces tight.
    pub(super) fn pads_inline_braces(self, group: &Group, inner: &[TokenTree]) -> bool {
        group.delimiter() == Delimiter::Brace
            && !inner.is_empty()
            && !group_has_explicit_newline(group, inner)
            && !contains_explicit_soft_break(inner)
    }

    pub(super) fn annotate_punctuation(
        self,
        tokens: &[TokenTree],
        annotations: &[TokenAnnotation],
        pos: usize,
        annotation: TokenAnnotation,
    ) -> TokenAnnotation {
        match annotation {
            TokenAnnotation::GenericOpen
                if !is_valid_kotlin_generic_open(tokens, annotations, pos) =>
            {
                return TokenAnnotation::Normal;
            }
            TokenAnnotation::GenericClose
                if !find_matching_generic_open(annotations, pos).is_some_and(|open| {
                    is_valid_kotlin_generic_open(tokens, annotations, open)
                }) =>
            {
                return TokenAnnotation::Normal;
            }
            _ => {}
        }

        if let Some(TokenTree::Punct(p)) = tokens.get(pos) {
            match p.as_char() {
                // Open-ended range `0..<n` / `0..<$N(limit)`: suppress space after `<`
                // so `..<` stays tight to its upper bound.
                '<' if pos >= 2
                    && matches!(
                        &tokens[pos - 1],
                        TokenTree::Punct(prev) if prev.as_char() == '.' && prev.spacing() == Spacing::Joint
                    )
                    && matches!(
                        &tokens[pos - 2],
                        TokenTree::Punct(prev2) if prev2.as_char() == '.' && prev2.spacing() == Spacing::Joint
                    ) =>
                {
                    return TokenAnnotation::PrefixOp;
                }
                // Kotlin `::` is always a callable or class reference (`::helper`,
                // `::$N(fn)`, `String::length`, `this::class`). Mark the second `:`
                // as `PathSepComplete` so unbound `::helper` stays tight.
                ':' if pos > 0
                    && matches!(
                        &tokens[pos - 1],
                        TokenTree::Punct(prev) if prev.as_char() == ':' && prev.spacing() == Spacing::Joint
                    ) =>
                {
                    return TokenAnnotation::PathSepComplete;
                }
                // Use-site annotation target (`@field:Ann`, `@field:$T(ann)`,
                // `@get:JvmName("x")`): suppress spaces on both sides of `:` even
                // when the following token is a `$T`/`$N` interpolation.
                ':' if is_use_site_annotation_colon(tokens, pos) => {
                    return TokenAnnotation::MethodCallColon;
                }
                // Kotlin labels:
                // - `return@forEach`, `break@loop`, `continue@outer`, `this@Outer`,
                //   `super@Base`, `return@$N(lbl)`: tight on both sides.
                // - `lit@{ ... }`, `$N(lbl)@{ ... }`, `lit@ { ... }`: tight on both
                //   sides so labeled lambdas match `ktfmt 0.65.1` (`lit@{`).
                // - `loop@ for (...)`, `$N(lbl)@ do`: tight before `@`, space after `@`.
                '@' if pos > 0 && is_spans_adjacent(&tokens[pos - 1], &tokens[pos]) => {
                    let next_is_adjacent = tokens
                        .get(pos + 1)
                        .is_some_and(|next| is_spans_adjacent(&tokens[pos], next));
                    let next_is_brace = matches!(
                        tokens.get(pos + 1),
                        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace
                    );
                    if next_is_brace && is_label_definition_target(tokens, pos) {
                        return TokenAnnotation::MethodCallColon;
                    }
                    if next_is_adjacent
                        && matches!(
                            &tokens[pos - 1],
                            TokenTree::Ident(id)
                                if KOTLIN_LABEL_REF_KEYWORDS.contains(&id.to_string().as_str())
                        )
                    {
                        return TokenAnnotation::MethodCallColon;
                    }
                    if !next_is_adjacent && is_label_definition_target(tokens, pos) {
                        return TokenAnnotation::MacroBang;
                    }
                }
                _ => {}
            }
        }

        annotation
    }

    /// Return an explicit single-token spacing override for `:` in Kotlin:
    /// ` : ` for supertypes, anonymous `object : ...`, generic bounds, `where`
    /// constraints, and secondary constructor delegation, while suppressing
    /// leading space for every type annotation (including typed `for` headers
    /// and destructuring bindings).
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
        if (pos > 0 && is_ident(&tokens[pos - 1], "object"))
            || self.role == KotlinGroupRole::TypeParameters
        {
            return Some(ColonSpacing::SpaceBefore);
        }
        if self.role == KotlinGroupRole::ForHeader {
            return Some(ColonSpacing::Suppress);
        }
        if matches!(
            self.role,
            KotlinGroupRole::Statement | KotlinGroupRole::UnstructuredBrace
        ) && (is_inside_declaration_angles(tokens, annotations, pos)
            || has_where_before(tokens, pos)
            || is_constructor_delegation_colon(tokens, pos)
            || is_type_or_object_decl_colon(tokens, pos))
        {
            return Some(ColonSpacing::SpaceBefore);
        }
        None
    }

    pub(super) fn spaces_before_generic_open(self, tokens: &[TokenTree], open_pos: usize) -> bool {
        open_pos > 0
            && matches!(
                &tokens[open_pos - 1],
                TokenTree::Ident(id) if matches!(id.to_string().as_str(), "fun" | "val" | "var")
            )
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

        if self.role == KotlinGroupRole::Subscript {
            return Some(LayoutPlan::KotlinSubscript);
        }

        if self.role == KotlinGroupRole::ControlHeader {
            return Some(LayoutPlan::Delimited(DelimitedLayout {
                edges: LayoutEdgesPlan::Coupled,
                trailing_comma: TrailingCommaPolicy::Never,
                force_break: LayoutForceBreak::Automatic,
                delimited_loop: None,
                flat_prefix: open.to_owned(),
                flat_suffix: close.to_owned(),
                broken_prefix: open.to_owned(),
                broken_suffix: close.to_owned(),
            }));
        }

        if !self.role.has_comma_items() {
            return None;
        }

        Some(coupled_comma_layout(inner, open, close))
    }

    pub(super) fn match_angle_group(
        self,
        tokens: &[TokenTree],
        annotations: &[TokenAnnotation],
        open_pos: usize,
    ) -> Option<AngleGroupMatch<Self>> {
        if !is_valid_kotlin_generic_open(tokens, annotations, open_pos) {
            return None;
        }
        let close_pos = find_matching_generic_close(annotations, open_pos)?;
        let inner = &tokens[open_pos + 1..close_pos];
        if inner.is_empty()
            || angle_group_has_explicit_newline(tokens, open_pos, close_pos)
            || contains_explicit_soft_break(inner)
        {
            return None;
        }

        let role = if is_kotlin_declaration_type_params(tokens, open_pos) {
            KotlinGroupRole::TypeParameters
        } else {
            KotlinGroupRole::TypeArguments
        };

        Some(AngleGroupMatch {
            close_pos,
            child_policy: Self {
                role,
                layout: self.layout,
                in_control_header: false,
            },
            layout: coupled_comma_layout(inner, "<", ">"),
        })
    }

    fn match_attached_equals(self, tokens: &[TokenTree]) -> Option<AttachedEqualsMatch> {
        if !self.is_statement_root() || tokens.len() < 3 {
            return None;
        }

        let decl_start = skip_annotations_and_modifiers(tokens);
        let decl_kw = match tokens.get(decl_start) {
            Some(TokenTree::Ident(id)) => id.to_string(),
            _ => return None,
        };
        if !matches!(decl_kw.as_str(), "val" | "var" | "typealias" | "fun") {
            return None;
        }
        let is_typealias = decl_kw == "typealias";

        let eq_pos = find_top_level_equals(tokens, decl_start + 1)?;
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

        // Exclude control-flow and anonymous-object RHS expressions.
        if matches!(
            rhs.first(),
            Some(TokenTree::Ident(id))
                if matches!(
                    id.to_string().as_str(),
                    "if" | "when" | "try" | "for" | "while" | "do" | "object"
                )
        ) {
            return None;
        }

        // Leave bare `{ ... }` lambda literals untouched so `{ x: Int -> x + 1 }`
        // and `{}` do not artificially break after `=`.
        if matches!(rhs, [TokenTree::Group(g)] if g.delimiter() == Delimiter::Brace) {
            return None;
        }

        // Leave bare `$C(...)` / `$L(...)` RHS splices untouched so caller-owned
        // multiline blocks stay intact.
        if !is_typealias
            && matches!(rhs.first(), Some(TokenTree::Punct(p)) if p.as_char() == '$')
            && rhs
                .get(1)
                .is_some_and(|t| is_ident(t, "C") || is_ident(t, "L"))
        {
            return None;
        }

        let cascade_lhs = is_typealias
            && tokens[decl_start + 1..eq_pos]
                .iter()
                .any(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == '<'));

        Some(AttachedEqualsMatch {
            eq_pos,
            rhs_end: eq_pos + 1 + rhs.len(),
            cascade_lhs,
        })
    }
}

fn coupled_comma_layout(inner: &[TokenTree], open: &str, close: &str) -> LayoutPlan {
    let effective = strip_trailing_inline_comments(inner);
    let explicit_comma = effective.last().is_some_and(is_comma);
    let auto_trailing_comma = if effective.is_empty() || explicit_comma {
        TrailingCommaPolicy::Never
    } else {
        TrailingCommaPolicy::IfBroken
    };

    LayoutPlan::Delimited(DelimitedLayout {
        edges: LayoutEdgesPlan::Coupled,
        trailing_comma: auto_trailing_comma,
        force_break: LayoutForceBreak::Automatic,
        delimited_loop: Some(DelimitedLoopLayout {
            edges: LayoutEdgesPlan::Coupled,
            singleton_comma: SingletonCommaPolicy::ForceBroken,
            trailing_comma_cap: LoopTrailingCommaCap::Allowed,
            single_item_trailing: SingleItemTrailingComma::IfBroken,
        }),
        flat_prefix: open.to_owned(),
        flat_suffix: close.to_owned(),
        broken_prefix: open.to_owned(),
        broken_suffix: close.to_owned(),
    })
}

/// Format a top-level Kotlin `val`, `var`, `typealias`, or `fun ... = rhs`
/// statement so its `= rhs` right-hand side uses `kotlin_layout::attached_equals_rhs`
/// (3-tier `Flat` -> `AllLinesFlat(+1x)` -> `Fallback(+1x)`). Generic
/// `typealias Name<A, B> = Target` statements cascade broken type parameters
/// into breaking after `=`.
pub(super) fn format_attached_equals_statement(
    tokens: &[TokenTree],
    context: KotlinContext,
    mut format_fragment: impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> Option<syn::Result<FormattedCode>> {
    let matched = context.match_attached_equals(tokens)?;
    Some({
        let mut errors = None;
        let lhs = match format_fragment(
            &tokens[..matched.eq_pos],
            MacroSpacingPolicy::Kotlin(context),
        ) {
            Ok(out) => Some(out),
            Err(error) => {
                combine(&mut errors, error);
                None
            }
        };
        let rhs_policy = MacroSpacingPolicy::Kotlin(KotlinContext {
            role: KotlinGroupRole::Parenthesized,
            layout: false,
            in_control_header: false,
        });
        let rhs = match format_fragment(&tokens[matched.eq_pos + 1..matched.rhs_end], rhs_policy) {
            Ok(rhs) => Some(rhs),
            Err(error) => {
                combine(&mut errors, error);
                None
            }
        };
        let mut out = match (lhs, rhs) {
            (Some(lhs), Some(rhs)) if matched.cascade_lhs => {
                let mut wrapped = FormattedCode::new();
                wrapped.push_layout(lhs, LayoutPlan::Inline);
                wrapped.push_layout(rhs, LayoutPlan::KotlinAttachedEqualsRhs);
                let mut cascaded = FormattedCode::new();
                cascaded.push_layout(wrapped, LayoutPlan::KotlinCascadeBreakToTail);
                cascaded
            }
            (Some(mut lhs), Some(rhs)) => {
                lhs.push_layout(rhs, LayoutPlan::KotlinAttachedEqualsRhs);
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
    })
}

/// Return whether `group` in `sigil_quote!(Kotlin { ... })` is a multiline
/// or semicolon-bearing block (rather than an inline single-line brace).
pub(super) fn is_kotlin_multiline_block(prefix_tokens: &[TokenTree], group: &Group) -> bool {
    if super::util::ends_with_sigil_directive(prefix_tokens) {
        return false;
    }
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    should_be_block_or_multiline(group) || group_has_explicit_newline(group, &inner)
}

/// Classify a brace group in `sigil_quote!(Kotlin { ... })`.
///
/// - Multiline, semicolon-bearing, or statement-marker braces (including
///   `with(b) { ... }`, `get() { ... }`, `set(v) { ... }`,
///   `constructor(x: Int) { ... }`, and multiline `val f = { ... }`) are
///   control-flow blocks (except inline `$if`/`$for` meta directives).
/// - Empty single-line `{}` not followed by `else`/`catch`/`finally`/`while`
///   stays inline (`class Empty {}`, `fun noop() {}`, `get() {}`, `val f = {}`).
/// - Non-empty single-line trailing lambdas (`items.filter { it > 0 }.map { it * 2 }`,
///   `with(b) { append(1) }`, `val f = { x: Int -> x + 1 }`) stay inline with
///   brace padding, while control-flow/declaration headers (`if`, `when`, `fun`,
///   `class`, `get()`, `set(v)`, `constructor(...)`) become blocks.
pub(super) fn classify_kotlin_brace(
    prefix_tokens: &[TokenTree],
    group: &Group,
    after_tokens: &[TokenTree],
) -> BraceKind {
    if super::util::ends_with_sigil_directive(prefix_tokens) {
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
        (is_ident(next, "else") && !is_thin_arrow_at(after_tokens, 1))
            || is_ident(next, "catch")
            || is_ident(next, "finally")
            || is_ident(next, "while")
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

    // Chained call after trailing lambda (`items.filter { it > 0 }.map { ... }`).
    if matches!(after_tokens.first(), Some(TokenTree::Punct(p)) if p.as_char() == '.') {
        return BraceKind::Literal;
    }

    if is_kotlin_block_header(prefix_tokens) {
        BraceKind::ControlFlow
    } else {
        BraceKind::Literal
    }
}

impl KotlinGroupRole {
    const fn has_comma_items(self) -> bool {
        matches!(
            self,
            Self::CallArguments
                | Self::FunctionParameters
                | Self::LambdaParameters
                | Self::AnnotationArguments
                | Self::TypeParameters
                | Self::TypeArguments
                | Self::Subscript
        )
    }
}

fn classify_group_role(
    parent_role: KotlinGroupRole,
    tokens: &[TokenTree],
    pos: usize,
    group: &Group,
    annotation: TokenAnnotation,
) -> KotlinGroupRole {
    match group.delimiter() {
        Delimiter::None => KotlinGroupRole::Parenthesized,
        Delimiter::Brace => KotlinGroupRole::UnstructuredBrace,
        Delimiter::Bracket => {
            if annotation == TokenAnnotation::CallOpen {
                KotlinGroupRole::Subscript
            } else {
                KotlinGroupRole::Parenthesized
            }
        }
        Delimiter::Parenthesis => {
            if is_for_header_before(tokens, pos) {
                KotlinGroupRole::ForHeader
            } else if is_control_header_before(tokens, pos) {
                KotlinGroupRole::ControlHeader
            } else if is_annotation_before(tokens, pos) {
                KotlinGroupRole::AnnotationArguments
            } else if is_thin_arrow_at(tokens, pos + 1) {
                KotlinGroupRole::LambdaParameters
            } else if is_function_or_class_parameter_group(tokens, pos) {
                KotlinGroupRole::FunctionParameters
            } else if annotation == TokenAnnotation::CallOpen {
                KotlinGroupRole::CallArguments
            } else if parent_role == KotlinGroupRole::ForHeader {
                KotlinGroupRole::ForHeader
            } else {
                KotlinGroupRole::Parenthesized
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
                if KOTLIN_CONTROL_HEADER_KEYWORDS.contains(&id.to_string().as_str())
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
    if cursor >= 2
        && matches!(&tokens[cursor - 1], TokenTree::Punct(p) if p.as_char() == ':')
        && matches!(
            &tokens[cursor - 2],
            TokenTree::Ident(id) if KOTLIN_USE_SITE_TARGETS.contains(&id.to_string().as_str())
        )
    {
        cursor -= 2;
    }
    cursor > 0
        && matches!(&tokens[cursor - 1], TokenTree::Punct(p) if p.as_char() == '@')
        && !(cursor >= 2 && is_spans_adjacent(&tokens[cursor - 2], &tokens[cursor - 1]))
}

fn is_use_site_annotation_colon(tokens: &[TokenTree], pos: usize) -> bool {
    if pos < 2 || pos + 1 >= tokens.len() {
        return false;
    }
    let is_target = matches!(
        &tokens[pos - 1],
        TokenTree::Ident(id) if KOTLIN_USE_SITE_TARGETS.contains(&id.to_string().as_str())
    );
    let has_at = matches!(&tokens[pos - 2], TokenTree::Punct(p) if p.as_char() == '@')
        && !(pos >= 3 && is_spans_adjacent(&tokens[pos - 3], &tokens[pos - 2]));
    is_target
        && has_at
        && is_spans_adjacent(&tokens[pos - 1], &tokens[pos])
        && is_spans_adjacent(&tokens[pos], &tokens[pos + 1])
}

fn is_label_definition_target(tokens: &[TokenTree], pos: usize) -> bool {
    consume_ident_or_name_interp_backwards(tokens, pos).is_some()
}

fn is_function_or_class_parameter_group(tokens: &[TokenTree], pos: usize) -> bool {
    if pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Ident(id) if matches!(id.to_string().as_str(), "constructor" | "set" | "get")
        )
    {
        return true;
    }
    let decl_start = skip_annotations_and_modifiers(tokens);
    let Some(TokenTree::Ident(decl_kw)) = tokens.get(decl_start) else {
        return false;
    };
    let kw = decl_kw.to_string();
    if (kw == "fun" || kw == "class") && pos > decl_start + 1 {
        // Ensure `(` occurs before any `=` or `:` supertype colon so calls
        // inside a `fun f() = call(...)` RHS or `: Base(...)` supertype stay
        // `CallArguments`.
        let before_equals_or_supertype =
            !tokens[decl_start + 1..pos]
                .iter()
                .enumerate()
                .any(|(i, t)| {
                    is_single_equals(tokens, decl_start + 1 + i)
                        || (kw == "class" && matches!(t, TokenTree::Punct(p) if p.as_char() == ':'))
                });
        if before_equals_or_supertype {
            // Confirm `(` directly follows the declaration name (or `<...>` / `$N(...)`).
            return matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == '>')
                || consume_ident_or_name_interp_backwards(tokens, pos).is_some();
        }
    }
    false
}

fn is_kotlin_declaration_type_params(tokens: &[TokenTree], open_pos: usize) -> bool {
    if open_pos == 0 {
        return false;
    }
    if matches!(
        &tokens[open_pos - 1],
        TokenTree::Ident(id) if matches!(id.to_string().as_str(), "fun" | "val" | "var")
    ) {
        return true;
    }
    if let Some(name_start) = consume_ident_or_interp_backwards(tokens, open_pos)
        && name_start > 0
        && matches!(
            &tokens[name_start - 1],
            TokenTree::Ident(id)
                if matches!(id.to_string().as_str(), "class" | "interface" | "typealias")
        )
    {
        return true;
    }
    false
}

fn skip_annotations_and_modifiers(tokens: &[TokenTree]) -> usize {
    let mut index = 0;
    while index < tokens.len() {
        match &tokens[index] {
            TokenTree::Punct(p) if p.as_char() == '@' => {
                index += 1;
                if index + 1 < tokens.len()
                    && matches!(
                        &tokens[index],
                        TokenTree::Ident(id)
                            if KOTLIN_USE_SITE_TARGETS.contains(&id.to_string().as_str())
                    )
                    && matches!(&tokens[index + 1], TokenTree::Punct(c) if c.as_char() == ':')
                {
                    index += 2;
                }
                if matches!(tokens.get(index), Some(TokenTree::Ident(_))) {
                    index += 1;
                } else if matches!(tokens.get(index), Some(TokenTree::Punct(d)) if d.as_char() == '$')
                    && tokens
                        .get(index + 1)
                        .is_some_and(|t| is_ident(t, "T") || is_ident(t, "N"))
                    && matches!(
                        tokens.get(index + 2),
                        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
                    )
                {
                    index += 3;
                } else {
                    break;
                }
                while index + 1 < tokens.len()
                    && matches!(&tokens[index], TokenTree::Punct(dot) if dot.as_char() == '.')
                {
                    index += 1;
                    if matches!(tokens.get(index), Some(TokenTree::Ident(_))) {
                        index += 1;
                    } else {
                        break;
                    }
                }
                if matches!(
                    tokens.get(index),
                    Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
                ) {
                    index += 1;
                }
            }
            TokenTree::Ident(id) if KOTLIN_MODIFIER_KEYWORDS.contains(&id.to_string().as_str()) => {
                index += 1;
            }
            _ => break,
        }
    }
    index
}

fn find_top_level_equals(tokens: &[TokenTree], start: usize) -> Option<usize> {
    let mut index = start;
    while index < tokens.len() {
        if let TokenTree::Punct(p) = &tokens[index]
            && p.as_char() == '<'
            && let Some(after) = skip_balanced_angles(tokens, index)
        {
            index = after;
            continue;
        }
        if is_single_equals(tokens, index) {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn is_inside_declaration_angles(
    tokens: &[TokenTree],
    annotations: &[TokenAnnotation],
    pos: usize,
) -> bool {
    let mut depth = 0usize;
    for index in (0..pos).rev() {
        match annotations[index] {
            TokenAnnotation::GenericClose => depth += 1,
            TokenAnnotation::GenericOpen => {
                if depth == 0 {
                    return is_kotlin_declaration_type_params(tokens, index);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    false
}

fn has_where_before(tokens: &[TokenTree], pos: usize) -> bool {
    if pos < 2 {
        return false;
    }
    for index in (0..pos - 1).rev() {
        match &tokens[index] {
            TokenTree::Ident(id) if *id == "where" => return true,
            TokenTree::Punct(p) if matches!(p.as_char(), ';' | '=') => return false,
            TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => return false,
            _ => {}
        }
    }
    false
}

fn is_constructor_delegation_colon(tokens: &[TokenTree], pos: usize) -> bool {
    if pos == 0 {
        return false;
    }
    let prev_is_paren = matches!(
        &tokens[pos - 1],
        TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis
    );
    if !prev_is_paren {
        return false;
    }
    let decl_start = skip_annotations_and_modifiers(tokens);
    tokens
        .get(decl_start)
        .is_some_and(|t| is_ident(t, "constructor"))
}

fn is_type_or_object_decl_colon(tokens: &[TokenTree], pos: usize) -> bool {
    let decl_start = skip_annotations_and_modifiers(tokens);
    let is_decl_kw = tokens.get(decl_start).is_some_and(|t| {
        is_ident(t, "class")
            || is_ident(t, "interface")
            || is_ident(t, "object")
            || (is_ident(t, "fun")
                && tokens
                    .get(decl_start + 1)
                    .is_some_and(|next| is_ident(next, "interface")))
    });
    if !is_decl_kw {
        return false;
    }
    // Reject if an `=` occurred before `:` at statement level.
    !tokens[decl_start + 1..pos]
        .iter()
        .enumerate()
        .any(|(i, _)| is_single_equals(tokens, decl_start + 1 + i))
}

fn is_kotlin_block_rhs(tokens: &[TokenTree], rhs_start: usize) -> bool {
    tokens.get(rhs_start).is_some_and(|rhs_first| {
        matches!(
            rhs_first,
            TokenTree::Ident(rhs_id)
                if matches!(
                    rhs_id.to_string().as_str(),
                    "if" | "when" | "try" | "object"
                )
        )
    })
}

fn is_kotlin_block_header(prefix_tokens: &[TokenTree]) -> bool {
    if prefix_tokens.is_empty() {
        return false;
    }
    if ends_with_thin_arrow(prefix_tokens) {
        return true;
    }
    let mut start = skip_annotations_and_modifiers(prefix_tokens);
    // Skip leading statement label (`loop@ for ...` or `$N(lbl)@ for ...`).
    if let Some(after_ident) = super::util::consume_ident_or_name_interp(prefix_tokens, start)
        && matches!(
            prefix_tokens.get(after_ident),
            Some(TokenTree::Punct(p)) if p.as_char() == '@'
        )
    {
        start = after_ident + 1;
    }
    let Some(first) = prefix_tokens.get(start) else {
        return false;
    };
    if let TokenTree::Ident(id) = first {
        let s = id.to_string();
        if matches!(
            s.as_str(),
            "if" | "else"
                | "for"
                | "while"
                | "do"
                | "when"
                | "try"
                | "catch"
                | "finally"
                | "class"
                | "interface"
                | "object"
                | "constructor"
                | "init"
        ) {
            return true;
        }
        if matches!(s.as_str(), "fun" | "get" | "set") {
            let Some(eq) = find_top_level_equals(prefix_tokens, start + 1) else {
                return true;
            };
            return is_kotlin_block_rhs(prefix_tokens, eq + 1);
        }
        // `val x = if (...) { ... }` / `val x = when (...) { ... }` / `val x = try { ... }`
        // vs `val f = { ... }` / `val evens = items.filter { ... }`.
        if matches!(s.as_str(), "val" | "var" | "return" | "throw") {
            let after_rhs = if s == "return" || s == "throw" {
                start + 1
            } else if let Some(eq) = find_top_level_equals(prefix_tokens, start + 1) {
                eq + 1
            } else {
                return false;
            };
            return is_kotlin_block_rhs(prefix_tokens, after_rhs);
        }
    }
    false
}

/// Validate that `<` at `open_pos` is a genuine Kotlin generic type parameter
/// or type argument list rather than a relational comparison
/// (`MAX < LIMIT && FOO > BAR`).
fn is_valid_kotlin_generic_open(
    tokens: &[TokenTree],
    annotations: &[TokenAnnotation],
    open_pos: usize,
) -> bool {
    let Some(close_pos) = find_matching_generic_close(annotations, open_pos) else {
        return false;
    };
    if open_pos == 0 {
        return false;
    }

    let valid_prefix = match &tokens[open_pos - 1] {
        TokenTree::Ident(id) => {
            matches!(id.to_string().as_str(), "fun" | "val" | "var")
                || is_spans_adjacent(&tokens[open_pos - 1], &tokens[open_pos])
        }
        TokenTree::Group(g) => {
            g.delimiter() == Delimiter::Parenthesis
                && open_pos >= 3
                && matches!(&tokens[open_pos - 3], TokenTree::Punct(p) if p.as_char() == '$')
                && (is_ident(&tokens[open_pos - 2], "T")
                    || (is_ident(&tokens[open_pos - 2], "N")
                        && is_spans_adjacent(&tokens[open_pos - 1], &tokens[open_pos])))
        }
        _ => false,
    };
    if !valid_prefix {
        return false;
    }

    let inner = &tokens[open_pos + 1..close_pos];
    if inner.is_empty() {
        return false;
    }

    is_valid_kotlin_generic_inner(inner)
}

fn is_valid_kotlin_generic_inner(tokens: &[TokenTree]) -> bool {
    let mut index = 0;
    while index < tokens.len() {
        match &tokens[index] {
            TokenTree::Ident(_) => {
                index += 1;
            }
            TokenTree::Literal(_) => return false,
            TokenTree::Group(g) => match g.delimiter() {
                Delimiter::Parenthesis => {
                    // Valid inside `<...>` for callable types (`(Int) -> String`)
                    // or annotation arguments (`@Ann(...)`).
                    let is_ann = index > 0 && is_annotation_before(tokens, index);
                    let is_callable_or_grouped = is_thin_arrow_at(tokens, index + 1)
                        || matches!(
                            tokens.get(index + 1),
                            Some(TokenTree::Punct(p)) if p.as_char() == '?'
                        );
                    if !is_ann && !is_callable_or_grouped {
                        return false;
                    }
                    let inner_tokens: Vec<TokenTree> = g.stream().into_iter().collect();
                    if !is_ann && contains_semicolon(&inner_tokens) {
                        return false;
                    }
                    index += 1;
                }
                Delimiter::Bracket | Delimiter::Brace | Delimiter::None => return false,
            },
            TokenTree::Punct(p) => {
                let ch = p.as_char();
                if ch == '$' {
                    index += 1;
                    if index >= tokens.len() {
                        return false;
                    }
                    if is_ident(&tokens[index], "W") {
                        index += 1;
                        continue;
                    }
                    if let TokenTree::Ident(id) = &tokens[index] {
                        let name = id.to_string();
                        index += 1;
                        if matches!(name.as_str(), "for" | "if") {
                            if index + 1 < tokens.len()
                                && matches!(&tokens[index], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
                                && matches!(&tokens[index + 1], TokenTree::Group(g) if g.delimiter() == Delimiter::Brace)
                            {
                                index += 2;
                                continue;
                            }
                            return false;
                        }
                        if matches!(
                            name.as_str(),
                            "T" | "N" | "L" | "C" | "T_join" | "join" | "comment"
                        ) && index < tokens.len()
                            && matches!(&tokens[index], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
                        {
                            index += 1;
                            continue;
                        }
                    }
                    return false;
                }
                if ch == '-' && is_thin_arrow_at(tokens, index) {
                    index += 2;
                    continue;
                }
                if ch == '<' {
                    let Some(after) = skip_balanced_angles(tokens, index) else {
                        return false;
                    };
                    if !is_valid_kotlin_generic_inner(&tokens[index + 1..after - 1]) {
                        return false;
                    }
                    index = after;
                    continue;
                }
                if matches!(ch, ',' | ':' | '.' | '?' | '*' | '@') {
                    index += 1;
                    continue;
                }
                return false;
            }
        }
    }
    true
}
