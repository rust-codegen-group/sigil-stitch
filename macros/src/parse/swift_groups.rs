//! Swift-owned delimiter, generic, collection, closure, range, implicit-member,
//! and `= rhs` classification for `sigil_quote!(Swift { ... })`.
//!
//! Operates strictly on proc-macro token trees so Swift-specific spacing
//! (leading-dot implicit members, `...`/`..<` ranges, compact `:` vs
//! `#selector` / unapplied method labels, inline closure brace padding),
//! generic comparison downgrading, multi-element collection trailing commas,
//! and attached `=` RHS wrapping stay target-owned without leaking Swift rules
//! into the shared renderer or generic macro walker.

use proc_macro2::{Delimiter, Group, Spacing, TokenTree};

use super::annotate::TokenAnnotation;
use super::recovery::combine;
use super::spacing::{LineSuffixPlan, MacroSpacingPolicy};
use super::util::{
    AngleGroupMatch, angle_group_has_explicit_newline, contains_explicit_soft_break,
    contains_semicolon, find_matching_generic_close, find_matching_generic_open,
    group_has_explicit_newline, is_comma, is_ellipsis_start, is_ident, is_single_comma_for_loop,
    is_single_equals, is_spans_adjacent, is_thin_arrow_at, push_trailing_inline_comments_with_plan,
    skip_balanced_angles, skip_inline_comments_same_line, strip_trailing_inline_comments,
};
use crate::ir::{
    DelimitedLayout, DelimitedLoopLayout, FormattedCode, LayoutEdgesPlan, LayoutForceBreak,
    LayoutPlan, LineSuffixBreakPolicy, LineSuffixWidthMode, LoopTrailingCommaCap,
    SingleItemTrailingComma, SingletonCommaPolicy, TrailingCommaPolicy,
};

/// Active Swift syntactic context threaded through `MacroSpacingPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SwiftContext {
    role: SwiftGroupRole,
    layout: bool,
    in_control_header: bool,
}

/// Syntactic role of a Swift delimited token region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SwiftGroupRole {
    Statement,
    CallArguments,
    FunctionParameters,
    ClosureParameters,
    TypeParameters,
    TypeArguments,
    Attribute,
    /// Compound function name / `#selector` label list such as `(_:baz:)` or
    /// `(a:b:)`: stays unstructured and preserves tight `:` spacing.
    SelectorLabels,
    /// Swift array or dictionary literal (`[a, b]`, `["k": v]`).
    CollectionLiteral,
    /// Swift shorthand array/dictionary type (`[Int]`, `[String: Int]`) or
    /// closure capture list (`[weak self]`): stays unstructured without outer
    /// bracket line breaks or trailing commas.
    TypeOrCaptureBracket,
    /// Multi-argument subscript (`matrix[row, col]`) or single index (`arr[0]`).
    Subscript,
    /// Multi-element tuple or callable parameter list in type position
    /// (`([VeryLongType], Int) -> Void`): wraps on commas while keeping
    /// nested shorthand `[T]` / `[K: V]` brackets classified as types.
    TypeTuple,
    /// Single parenthesized type or single callable parameter in type position
    /// (`([VeryLongType]) -> Void`): stays unwrapped while keeping nested
    /// shorthand `[T]` / `[K: V]` brackets classified as types.
    TypeParen,
    Tuple,
    ControlHeader,
    Parenthesized,
    InlineClosure,
}

/// Matched top-level Swift `let` / `var` / `typealias` / assignment `= rhs`.
struct AttachedEqualsMatch {
    eq_pos: usize,
    rhs_end: usize,
    is_typealias: bool,
}

/// Opening-line closure signature and remaining body tokens for a multiline
/// Swift closure such as `let f = { (x: Int) -> Int in\n    return x * 2\n}`.
pub(super) struct SwiftMultilineClosure<'a> {
    pub(super) header_tokens: &'a [TokenTree],
    pub(super) body_tokens: &'a [TokenTree],
}

impl SwiftContext {
    pub(super) const fn statement() -> Self {
        Self {
            role: SwiftGroupRole::Statement,
            layout: false,
            in_control_header: false,
        }
    }

    pub(super) const fn control_header() -> Self {
        Self {
            role: SwiftGroupRole::Statement,
            layout: false,
            in_control_header: true,
        }
    }

    pub(super) const fn with_layout(mut self) -> Self {
        self.layout = true;
        self
    }

    const fn is_statement_root(self) -> bool {
        matches!(self.role, SwiftGroupRole::Statement) && !self.layout && !self.in_control_header
    }

    pub(super) const fn inline_comment_suffix(self) -> LineSuffixPlan {
        LineSuffixPlan {
            leading_ws: "  ",
            width_mode: LineSuffixWidthMode::IgnoreWidth,
            break_policy: if self.layout {
                LineSuffixBreakPolicy::BreakParent
            } else {
                LineSuffixBreakPolicy::KeepParent
            },
            alignable: false,
        }
    }

    pub(super) const fn break_after_comma(self) -> bool {
        self.layout && self.role.has_comma_items()
    }

    pub(super) const fn loop_trailing_comma_cap(self) -> LoopTrailingCommaCap {
        if matches!(self.role, SwiftGroupRole::CollectionLiteral) {
            LoopTrailingCommaCap::Allowed
        } else {
            LoopTrailingCommaCap::Forbidden
        }
    }

    pub(super) fn annotate_group(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
    ) -> TokenAnnotation {
        if group.delimiter() == Delimiter::Parenthesis
            && is_swift_modifier_paren(tokens, pos)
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

    /// Return whether a non-layout Swift inline brace group (closure) should
    /// receive single-line inner padding spaces (`{ item in item * 2 }`) while
    /// keeping empty `{}` tight.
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
        let Some(TokenTree::Punct(p)) = tokens.get(pos) else {
            return annotation;
        };
        let ch = p.as_char();

        // Downgrade non-generic `<`/`>` pairs (`MAX < LIMIT && FOO > BAR`,
        // `foo(A < B, C > D)`) back to spaced comparisons.
        match annotation {
            TokenAnnotation::GenericOpen
                if !is_valid_swift_generic_open(tokens, annotations, pos) =>
            {
                return TokenAnnotation::Normal;
            }
            TokenAnnotation::GenericClose
                if !find_matching_generic_open(annotations, pos)
                    .is_some_and(|open| is_valid_swift_generic_open(tokens, annotations, open)) =>
            {
                return TokenAnnotation::Normal;
            }
            _ => {}
        }

        // Preserve tight `:` inside `#selector(Foo.bar(_:baz:))` and unapplied
        // method references `foo(a:b:)`, while downgrading `MethodCallColon`
        // everywhere else so compact `foo(label:value)`, `[String:Int]`, and
        // `["a":1]` emit Swift's standard `: ` spacing.
        if ch == ':' {
            if self.role == SwiftGroupRole::SelectorLabels {
                return TokenAnnotation::MethodCallColon;
            }
            if annotation == TokenAnnotation::MethodCallColon {
                return TokenAnnotation::Normal;
            }
        }

        // Half-open range operator `..<`: keep `<` glued to its upper bound
        // (`0..<10`, `a..<b`, `..<10`).
        if ch == '<' && is_half_open_range_lt(tokens, pos) {
            return TokenAnnotation::PrefixOp;
        }

        // Range operators `...` and `..<`: prefix partial ranges (`...10`,
        // `..<10`) allow a space before the first dot, while binary/postfix
        // ranges (`0...10`, `0..<10`, `1...`) stay attached to the lower bound.
        if ch == '.' && is_swift_range_start(tokens, pos) {
            if pos > 0 && is_swift_member_receiver(tokens, annotations, pos - 1) {
                return TokenAnnotation::Normal;
            }
            return TokenAnnotation::DotArg;
        }

        // Trailing dot of `...`: allow a space after a postfix `1...` when the
        // following token is separated by whitespace (e.g. `1... as PartialRangeFrom<Int>`).
        if ch == '.'
            && pos >= 2
            && is_ellipsis_start(tokens, pos - 2)
            && p.spacing() == Spacing::Alone
            && tokens
                .get(pos + 1)
                .is_some_and(|next| !is_spans_adjacent(&tokens[pos], next))
        {
            return TokenAnnotation::DotArg;
        }

        // Leading-dot implicit member expressions (`case .a:`, `return .none`,
        // `let c: Color = .red`, `foo(bar: .baz)`, `x == .done`).
        if ch == '.'
            && !is_part_of_swift_range(tokens, pos)
            && is_followed_by_member_name(tokens, pos)
            && (pos == 0 || !is_swift_member_receiver(tokens, annotations, pos - 1))
        {
            return TokenAnnotation::PrefixOp;
        }

        annotation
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
            || !self.role.has_comma_items()
            || group_has_explicit_newline(group, inner)
            || contains_explicit_soft_break(inner)
        {
            return None;
        }

        // Empty dictionary literal `[:]` stays flat without wrapping.
        if self.role == SwiftGroupRole::CollectionLiteral && is_empty_dict_colon(inner) {
            return None;
        }

        // Single-argument subscripts (`arr[0]`, `arr[0..<n]`) stay unwrapped;
        // multi-argument subscripts (`matrix[row, col]`) wrap on commas.
        if self.role == SwiftGroupRole::Subscript
            && !inner.iter().any(is_comma)
            && !is_single_comma_for_loop(inner)
        {
            return None;
        }

        let effective = strip_trailing_inline_comments(inner);
        let comma_count = effective.iter().filter(|token| is_comma(token)).count();
        let explicit_comma = effective.last().is_some_and(is_comma);

        // Swift (`multiElementCollectionTrailingCommas: true`): trailing commas
        // apply ONLY to multi-element array/dictionary literals (`>= 2` items),
        // never to 1-item collections, calls, parameters, generics, attributes,
        // subscripts, or tuples.
        let (trailing_comma, force_break, delimited_loop) =
            if self.role == SwiftGroupRole::CollectionLiteral {
                let multi_element_without_explicit = comma_count >= 1 && !explicit_comma;
                let multi_element_with_explicit = comma_count >= 2 && explicit_comma;
                let trailing_comma = if multi_element_without_explicit {
                    TrailingCommaPolicy::IfBroken
                } else {
                    TrailingCommaPolicy::Never
                };
                let force_break = if multi_element_with_explicit {
                    LayoutForceBreak::Forced
                } else {
                    LayoutForceBreak::Automatic
                };
                let delimited_loop = Some(DelimitedLoopLayout {
                    edges: LayoutEdgesPlan::Coupled,
                    singleton_comma: SingletonCommaPolicy::ForceBroken,
                    trailing_comma_cap: LoopTrailingCommaCap::Allowed,
                    single_item_trailing: SingleItemTrailingComma::Never,
                });
                (trailing_comma, force_break, delimited_loop)
            } else {
                (
                    TrailingCommaPolicy::Never,
                    LayoutForceBreak::Automatic,
                    Some(DelimitedLoopLayout {
                        edges: LayoutEdgesPlan::Coupled,
                        singleton_comma: SingletonCommaPolicy::ForceBroken,
                        trailing_comma_cap: LoopTrailingCommaCap::Forbidden,
                        single_item_trailing: SingleItemTrailingComma::Never,
                    }),
                )
            };

        Some(LayoutPlan::Delimited(DelimitedLayout {
            edges: LayoutEdgesPlan::Coupled,
            trailing_comma,
            force_break,
            delimited_loop,
            flat_prefix: open.to_owned(),
            flat_suffix: close.to_owned(),
            broken_prefix: open.to_owned(),
            broken_suffix: close.to_owned(),
        }))
    }

    pub(super) fn match_angle_group(
        self,
        tokens: &[TokenTree],
        annotations: &[TokenAnnotation],
        open_pos: usize,
    ) -> Option<AngleGroupMatch<Self>> {
        if !is_valid_swift_generic_open(tokens, annotations, open_pos) {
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

        let role = if is_swift_declaration_type_params(tokens, open_pos) {
            SwiftGroupRole::TypeParameters
        } else {
            SwiftGroupRole::TypeArguments
        };

        Some(AngleGroupMatch {
            close_pos,
            child_policy: Self {
                role,
                layout: self.layout,
                in_control_header: false,
            },
            layout: LayoutPlan::Delimited(DelimitedLayout {
                edges: LayoutEdgesPlan::Coupled,
                trailing_comma: TrailingCommaPolicy::Never,
                force_break: LayoutForceBreak::Automatic,
                delimited_loop: Some(DelimitedLoopLayout {
                    edges: LayoutEdgesPlan::Coupled,
                    singleton_comma: SingletonCommaPolicy::ForceBroken,
                    trailing_comma_cap: LoopTrailingCommaCap::Forbidden,
                    single_item_trailing: SingleItemTrailingComma::Never,
                }),
                flat_prefix: "<".to_owned(),
                flat_suffix: ">".to_owned(),
                broken_prefix: "<".to_owned(),
                broken_suffix: ">".to_owned(),
            }),
        })
    }

    fn match_attached_equals(self, tokens: &[TokenTree]) -> Option<AttachedEqualsMatch> {
        if !self.is_statement_root() || tokens.len() < 3 {
            return None;
        }

        let mut index = 0;
        while let Some(token) = tokens.get(index) {
            if is_swift_declaration_modifier(token) {
                index += 1;
                // Skip `private(set)` / `internal(set)` / `fileprivate(set)` / `public(set)`.
                if matches!(
                    tokens.get(index),
                    Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
                ) {
                    index += 1;
                }
            } else {
                break;
            }
        }

        let first = tokens.get(index)?;
        if is_swift_non_assignment_head(first) {
            return None;
        }
        let is_typealias = is_ident(first, "typealias");
        let is_binding = is_ident(first, "let") || is_ident(first, "var") || is_typealias;
        let search_start = if is_binding { index + 1 } else { 1 };

        // Reject modifier prefixes when not followed by `let`/`var`/`typealias`
        // (e.g. `public func ...` or `public class ...` were already filtered above).
        if index > 0 && !is_binding {
            return None;
        }

        let eq_pos = find_top_level_equals(tokens, search_start)?;
        let raw_rhs = &tokens[eq_pos + 1..];
        let rhs = strip_trailing_inline_comments(raw_rhs);
        if rhs.is_empty() || contains_explicit_soft_break(rhs) {
            return None;
        }

        // Preserve explicit multiline RHS expressions, control-flow/closure RHS,
        // and bare `$C(...)`/`$L(...)` splices (except on `typealias`).
        let eq_line = tokens[eq_pos].span().end().line;
        let first_line = rhs.first()?.span().start().line;
        let last_line = rhs.last()?.span().end().line;
        if first_line != eq_line || last_line != first_line {
            return None;
        }
        if rhs.iter().any(|t| is_ident(t, "else")) {
            return None;
        }
        if matches!(
            rhs.first(),
            Some(TokenTree::Ident(id))
                if matches!(id.to_string().as_str(), "if" | "switch" | "do")
        ) {
            return None;
        }
        if matches!(
            rhs.first(),
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace
        ) {
            return None;
        }
        // Let bare array/dictionary literals (`let xs = [a, b, c]`) keep `[`
        // attached to `=` and break directly inside `[...]` instead of moving
        // `[` onto a continuation line before breaking elements.
        // Shorthand type aliases (`typealias Alias = [T]` / `[K: V]`) break
        // after `=`, matching `swift format`.
        if !is_typealias
            && matches!(
                rhs,
                [TokenTree::Group(g)] if g.delimiter() == Delimiter::Bracket
            )
        {
            return None;
        }
        if !is_typealias
            && matches!(rhs.first(), Some(TokenTree::Punct(p)) if p.as_char() == '$')
            && rhs
                .get(1)
                .is_some_and(|t| is_ident(t, "C") || is_ident(t, "L"))
        {
            return None;
        }

        Some(AttachedEqualsMatch {
            eq_pos,
            rhs_end: eq_pos + 1 + rhs.len(),
            is_typealias,
        })
    }
}

/// Format a top-level Swift `let`, `var`, `typealias`, or assignment statement
/// so its `= rhs` right-hand side uses `layout::attached_rhs` (4-tier `Flat` ->
/// `AllLinesFlat` -> `AdaptiveFirstLine` -> indented wrapped fallback).
pub(super) fn format_attached_equals_statement(
    tokens: &[TokenTree],
    context: SwiftContext,
    mut format_fragment: impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> Option<syn::Result<FormattedCode>> {
    let matched = context.match_attached_equals(tokens)?;
    Some({
        let mut errors = None;
        let mut out = match format_fragment(
            &tokens[..matched.eq_pos],
            MacroSpacingPolicy::Swift(context),
        ) {
            Ok(out) => out,
            Err(error) => {
                combine(&mut errors, error);
                FormattedCode::new()
            }
        };
        let rhs_role = if matched.is_typealias {
            SwiftGroupRole::TypeOrCaptureBracket
        } else {
            SwiftGroupRole::Parenthesized
        };
        let rhs_policy = MacroSpacingPolicy::Swift(SwiftContext {
            role: rhs_role,
            layout: false,
            in_control_header: false,
        });
        match format_fragment(&tokens[matched.eq_pos + 1..matched.rhs_end], rhs_policy) {
            Ok(rhs) => out.push_layout(rhs, LayoutPlan::AttachedEqualsRhs),
            Err(error) => combine(&mut errors, error),
        }
        push_trailing_inline_comments_with_plan(
            tokens,
            matched.rhs_end,
            context.inline_comment_suffix(),
            &mut out,
            &mut errors,
        );
        match errors {
            Some(error) => Err(error),
            None => Ok(out),
        }
    })
}

/// Split a multiline Swift brace group whose opening line carries a closure
/// signature ending with `in` (such as `{ (x: Int) -> Int in\n    return x * 2\n}`
/// or `fetch(url: url) { response in\n    print(response)\n}`).
pub(super) fn split_swift_multiline_closure<'a>(
    prefix_tokens: &[TokenTree],
    group: &Group,
    inner: &'a [TokenTree],
) -> Option<SwiftMultilineClosure<'a>> {
    if group.delimiter() != Delimiter::Brace
        || inner.is_empty()
        || group.span().end().line <= group.span().start().line
    {
        return None;
    }
    if starts_with_swift_block_declaration_or_control(prefix_tokens) {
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
    if !header_core.last().is_some_and(|t| is_ident(t, "in")) {
        return None;
    }
    let header_end = skip_inline_comments_same_line(inner, header_core.len(), open_line);
    Some(SwiftMultilineClosure {
        header_tokens: &inner[..header_end],
        body_tokens: &inner[header_end..],
    })
}

/// Return whether a multiline Swift brace group at statement level should be
/// classified as a block rather than a flattened inline closure.
pub(super) fn is_swift_multiline_brace_block(group: &Group) -> bool {
    group.delimiter() == Delimiter::Brace && group.span().end().line > group.span().start().line
}

/// Strip a leading Swift statement label (`outer:`) when followed by at least
/// one token (e.g., `outer: do`, `outer: repeat`, `outer: switch color`).
pub(super) fn strip_swift_label(tokens: &[TokenTree]) -> &[TokenTree] {
    if tokens.len() >= 3
        && matches!(&tokens[0], TokenTree::Ident(_))
        && matches!(
            &tokens[1],
            TokenTree::Punct(p) if p.as_char() == ':' && p.spacing() == Spacing::Alone
        )
    {
        &tokens[2..]
    } else {
        tokens
    }
}

/// Return whether a normalized Swift control-flow header introduces a `switch`
/// statement or expression (`switch x`, `outer: switch x`, `let y = switch x`,
/// `return switch x`).
pub(super) fn is_swift_switch_header(tokens: &[TokenTree]) -> bool {
    fn starts_with_switch_expr(slice: &[TokenTree]) -> bool {
        let mut idx = 0;
        while let Some(tok) = slice.get(idx) {
            if is_ident(tok, "try") || is_ident(tok, "await") {
                idx += 1;
                if matches!(
                    slice.get(idx),
                    Some(TokenTree::Punct(p)) if matches!(p.as_char(), '?' | '!')
                ) {
                    idx += 1;
                }
            } else {
                break;
            }
        }
        slice.get(idx).is_some_and(|t| is_ident(t, "switch"))
    }

    let rest = strip_swift_label(tokens);
    if rest.first().is_some_and(|t| is_ident(t, "switch")) {
        return true;
    }
    if rest.first().is_some_and(|t| is_ident(t, "return")) {
        return starts_with_switch_expr(&rest[1..]);
    }
    if let Some(eq_pos) = find_top_level_equals(rest, 0) {
        return starts_with_switch_expr(&rest[eq_pos + 1..]);
    }
    false
}

/// Return whether a normalized Swift control-flow header introduces a `repeat`
/// loop (`repeat`, `outer: repeat`, `repeat $comment("...")`).
pub(super) fn is_swift_repeat_header(tokens: &[TokenTree]) -> bool {
    let core = strip_trailing_inline_comments(tokens);
    let rest = strip_swift_label(core);
    matches!(rest, [tok] if is_ident(tok, "repeat"))
}

impl SwiftGroupRole {
    const fn has_comma_items(self) -> bool {
        matches!(
            self,
            Self::CallArguments
                | Self::FunctionParameters
                | Self::ClosureParameters
                | Self::TypeParameters
                | Self::TypeArguments
                | Self::Attribute
                | Self::CollectionLiteral
                | Self::Subscript
                | Self::TypeTuple
                | Self::Tuple
        )
    }
}

fn classify_group_role(
    parent_role: SwiftGroupRole,
    tokens: &[TokenTree],
    pos: usize,
    group: &Group,
    annotation: TokenAnnotation,
    inner: &[TokenTree],
) -> SwiftGroupRole {
    match group.delimiter() {
        Delimiter::None => SwiftGroupRole::Parenthesized,
        Delimiter::Brace => SwiftGroupRole::InlineClosure,
        Delimiter::Bracket => {
            if annotation == TokenAnnotation::CallOpen {
                SwiftGroupRole::Subscript
            } else if is_swift_type_or_capture_bracket(parent_role, tokens, pos, inner) {
                SwiftGroupRole::TypeOrCaptureBracket
            } else {
                SwiftGroupRole::CollectionLiteral
            }
        }
        Delimiter::Parenthesis => {
            if is_swift_modifier_paren(tokens, pos) {
                SwiftGroupRole::Parenthesized
            } else if is_swift_selector_label_list(inner)
                && (annotation == TokenAnnotation::CallOpen || is_attribute_paren(tokens, pos))
            {
                SwiftGroupRole::SelectorLabels
            } else if is_attribute_paren(tokens, pos) {
                SwiftGroupRole::Attribute
            } else if is_swift_control_header_before(tokens, pos) {
                SwiftGroupRole::ControlHeader
            } else if is_swift_function_parameter_group(tokens, pos) {
                SwiftGroupRole::FunctionParameters
            } else if is_swift_closure_parameter_group(parent_role, tokens, pos) {
                SwiftGroupRole::ClosureParameters
            } else if annotation == TokenAnnotation::CallOpen {
                SwiftGroupRole::CallArguments
            } else if is_swift_type_paren(parent_role, tokens, pos) {
                if inner.iter().any(is_comma) || is_single_comma_for_loop(inner) {
                    SwiftGroupRole::TypeTuple
                } else {
                    SwiftGroupRole::TypeParen
                }
            } else if inner.iter().any(is_comma) || is_single_comma_for_loop(inner) {
                SwiftGroupRole::Tuple
            } else {
                SwiftGroupRole::Parenthesized
            }
        }
    }
}

fn is_empty_dict_colon(inner: &[TokenTree]) -> bool {
    matches!(inner, [TokenTree::Punct(p)] if p.as_char() == ':')
}

/// Return whether `inner` is a Swift compound function name or `#selector`
/// argument-label list such as `(_:baz:)`, `(a:b:)`, or `(myMethod:)`.
fn is_swift_selector_label_list(inner: &[TokenTree]) -> bool {
    if inner.len() < 2 || !inner.len().is_multiple_of(2) {
        return false;
    }
    let mut index = 0;
    while index < inner.len() {
        if !matches!(&inner[index], TokenTree::Ident(_))
            || !matches!(
                &inner[index + 1],
                TokenTree::Punct(p) if p.as_char() == ':' && p.spacing() == Spacing::Alone
            )
        {
            return false;
        }
        index += 2;
    }
    true
}

fn is_attribute_paren(tokens: &[TokenTree], pos: usize) -> bool {
    pos >= 2
        && matches!(&tokens[pos - 1], TokenTree::Ident(_))
        && matches!(&tokens[pos - 2], TokenTree::Punct(p) if p.as_char() == '@')
}

fn is_swift_modifier_paren(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Ident(id)
                if matches!(
                    id.to_string().as_str(),
                    "private" | "fileprivate" | "internal" | "public" | "open" | "unowned"
                )
        )
}

fn is_swift_control_header_before(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Ident(id)
                if matches!(
                    id.to_string().as_str(),
                    "if" | "while" | "switch" | "guard" | "catch" | "for"
                )
        )
}

fn is_swift_function_parameter_group(tokens: &[TokenTree], pos: usize) -> bool {
    if pos == 0 {
        return false;
    }
    let mut head = pos;
    // Skip optional `<...>` generic parameters before `(`.
    if matches!(
        tokens.get(head - 1),
        Some(TokenTree::Punct(p)) if p.as_char() == '>'
    ) {
        let Some(open) = super::util::skip_balanced_angles_backwards(tokens, head - 1) else {
            return false;
        };
        head = open;
    }
    // Skip `init?` / `init!` postfix `?` / `!`.
    if head > 0
        && matches!(
            &tokens[head - 1],
            TokenTree::Punct(p) if matches!(p.as_char(), '?' | '!')
        )
        && head >= 2
        && is_ident(&tokens[head - 2], "init")
    {
        return true;
    }
    if head > 0 && (is_ident(&tokens[head - 1], "init") || is_ident(&tokens[head - 1], "subscript"))
    {
        return true;
    }
    // `func name(...)` or `func $N(name)(...)`
    let Some(name_start) = super::util::consume_ident_or_name_interp_backwards(tokens, head) else {
        return false;
    };
    name_start > 0 && is_ident(&tokens[name_start - 1], "func")
}

fn is_swift_closure_parameter_group(
    parent_role: SwiftGroupRole,
    tokens: &[TokenTree],
    pos: usize,
) -> bool {
    let at_closure_head = pos == 0
        || (pos == 1
            && matches!(
                &tokens[0],
                TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket
            ));
    if !at_closure_head {
        return false;
    }
    if parent_role == SwiftGroupRole::InlineClosure {
        return tokens[pos + 1..].iter().any(|t| is_ident(t, "in"));
    }
    // Opening-line closure signature formatted in `split_swift_multiline_closure`
    // has `parent_role == Statement` and ends with `in` (before any inline comments).
    strip_trailing_inline_comments(tokens)
        .last()
        .is_some_and(|t| is_ident(t, "in"))
}

fn is_swift_type_paren(parent_role: SwiftGroupRole, tokens: &[TokenTree], pos: usize) -> bool {
    is_swift_type_position_before(parent_role, tokens, pos)
        || is_followed_by_swift_function_arrow(tokens, pos)
}

fn is_followed_by_swift_function_arrow(tokens: &[TokenTree], pos: usize) -> bool {
    let mut idx = pos + 1;
    while let Some(tok) = tokens.get(idx) {
        if is_ident(tok, "async") || is_ident(tok, "throws") || is_ident(tok, "rethrows") {
            idx += 1;
            if matches!(
                tokens.get(idx),
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
            ) {
                idx += 1;
            }
        } else {
            break;
        }
    }
    is_thin_arrow_at(tokens, idx)
}

fn starts_with_typealias(tokens: &[TokenTree]) -> bool {
    let mut idx = 0;
    while let Some(tok) = tokens.get(idx) {
        if is_swift_declaration_modifier(tok) {
            idx += 1;
        } else {
            break;
        }
    }
    tokens.get(idx).is_some_and(|t| is_ident(t, "typealias"))
}

fn has_assignment_or_ternary_in_current_item(tokens: &[TokenTree], colon_pos: usize) -> bool {
    let item_start = tokens[..colon_pos]
        .iter()
        .rposition(is_comma)
        .map_or(0, |comma| comma + 1);
    let mut i = item_start;
    while i < colon_pos {
        if is_single_equals(tokens, i) {
            return true;
        }
        if matches!(&tokens[i], TokenTree::Punct(p) if p.as_char() == '?' && p.spacing() == Spacing::Alone)
            && (i == item_start || !is_spans_adjacent(&tokens[i - 1], &tokens[i]))
        {
            return true;
        }
        i += 1;
    }
    false
}

fn is_swift_type_position_before(
    parent_role: SwiftGroupRole,
    tokens: &[TokenTree],
    pos: usize,
) -> bool {
    if matches!(
        parent_role,
        SwiftGroupRole::TypeArguments
            | SwiftGroupRole::TypeParameters
            | SwiftGroupRole::TypeOrCaptureBracket
            | SwiftGroupRole::TypeTuple
            | SwiftGroupRole::TypeParen
    ) {
        return true;
    }
    if pos == 0 {
        return false;
    }
    let prev = &tokens[pos - 1];
    let is_after_arrow = pos >= 2 && is_thin_arrow_at(tokens, pos - 2);
    let is_after_cast = is_ident(prev, "as")
        || is_ident(prev, "is")
        || (pos >= 2
            && is_ident(&tokens[pos - 2], "as")
            && matches!(prev, TokenTree::Punct(p) if matches!(p.as_char(), '?' | '!')));
    let is_after_typealias_eq = is_single_equals(tokens, pos - 1) && starts_with_typealias(tokens);
    let is_after_type_colon = matches!(prev, TokenTree::Punct(p) if p.as_char() == ':')
        && !matches!(
            parent_role,
            SwiftGroupRole::CallArguments
                | SwiftGroupRole::CollectionLiteral
                | SwiftGroupRole::Attribute
        )
        && !has_assignment_or_ternary_in_current_item(tokens, pos - 1);
    is_after_arrow || is_after_cast || is_after_typealias_eq || is_after_type_colon
}

fn is_swift_type_or_capture_bracket(
    parent_role: SwiftGroupRole,
    tokens: &[TokenTree],
    pos: usize,
    inner: &[TokenTree],
) -> bool {
    // Capture list at the start of a closure (`{ [weak self] item in ... }`).
    if pos == 0
        && (parent_role == SwiftGroupRole::InlineClosure
            || strip_trailing_inline_comments(tokens)
                .last()
                .is_some_and(|t| is_ident(t, "in")))
        && tokens[pos + 1..].iter().any(|t| is_ident(t, "in"))
    {
        return true;
    }

    // Commas or comma `$for` loops are always collection literals, never `[T]`/`[K: V]`.
    if inner.iter().any(is_comma) || is_single_comma_for_loop(inner) {
        return false;
    }

    if is_swift_type_position_before(parent_role, tokens, pos) {
        return true;
    }

    // Followed by `?`, `!`, `.self`, `.Type`, or `()` constructor call (`[String: Int]()`).
    match tokens.get(pos + 1) {
        Some(TokenTree::Punct(p)) if matches!(p.as_char(), '?' | '!') => true,
        Some(TokenTree::Punct(p))
            if p.as_char() == '.'
                && tokens
                    .get(pos + 2)
                    .is_some_and(|t| is_ident(t, "self") || is_ident(t, "Type")) =>
        {
            true
        }
        Some(TokenTree::Group(g))
            if g.delimiter() == Delimiter::Parenthesis
                && is_spans_adjacent(&tokens[pos], &tokens[pos + 1]) =>
        {
            true
        }
        _ => false,
    }
}

fn is_swift_declaration_type_params(tokens: &[TokenTree], open_pos: usize) -> bool {
    if open_pos < 2 {
        return false;
    }
    if is_ident(&tokens[open_pos - 1], "init") {
        return true;
    }
    if matches!(
        &tokens[open_pos - 1],
        TokenTree::Punct(p) if matches!(p.as_char(), '?' | '!')
    ) && open_pos >= 3
        && is_ident(&tokens[open_pos - 2], "init")
    {
        return true;
    }
    let Some(name_start) = super::util::consume_ident_or_name_interp_backwards(tokens, open_pos)
    else {
        return false;
    };
    name_start > 0
        && matches!(
            &tokens[name_start - 1],
            TokenTree::Ident(id)
                if matches!(
                    id.to_string().as_str(),
                    "func" | "class" | "struct" | "enum" | "protocol" | "actor" | "typealias"
                )
        )
}

fn is_valid_swift_generic_open(
    tokens: &[TokenTree],
    annotations: &[TokenAnnotation],
    open_pos: usize,
) -> bool {
    if open_pos == 0 || annotations.get(open_pos) != Some(&TokenAnnotation::GenericOpen) {
        return false;
    }
    // Swift generic `<` attaches directly to the preceding identifier, `init?`,
    // or `$T(...)`/`$N(...)` interpolation; a spaced `A < B` is a comparison.
    let prev_is_type_interp = open_pos >= 3
        && matches!(&tokens[open_pos - 1], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
        && is_ident(&tokens[open_pos - 2], "T")
        && matches!(&tokens[open_pos - 3], TokenTree::Punct(p) if p.as_char() == '$');
    if !is_spans_adjacent(&tokens[open_pos - 1], &tokens[open_pos]) && !prev_is_type_interp {
        return false;
    }

    let Some(close_pos) = find_matching_generic_close(annotations, open_pos) else {
        return false;
    };
    let inner = &tokens[open_pos + 1..close_pos];
    if inner.is_empty() || contains_semicolon(inner) {
        return false;
    }
    if contains_disallowed_generic_token(inner) {
        return false;
    }

    // A Swift generic argument/parameter list is never followed immediately by
    // a bare non-keyword operand identifier or literal (`A<B, C> D`).
    if let Some(after) = tokens.get(close_pos + 1) {
        match after {
            TokenTree::Literal(_) => return false,
            TokenTree::Ident(id) => {
                let word = id.to_string();
                let allowed_keyword = matches!(
                    word.as_str(),
                    "where" | "in" | "is" | "as" | "async" | "throws" | "rethrows" | "else"
                );
                if !allowed_keyword {
                    return false;
                }
            }
            _ => {}
        }
    }

    true
}

fn contains_disallowed_generic_token(tokens: &[TokenTree]) -> bool {
    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            TokenTree::Punct(p) if p.as_char() == '$' => {
                // Skip interpolation markers ($T(...), $N(...), $for(...) { ... }, etc.).
                i += 2;
                if matches!(tokens.get(i), Some(TokenTree::Group(_))) {
                    i += 1;
                }
                continue;
            }
            TokenTree::Punct(p) => {
                let ch = p.as_char();
                // Allow `->` inside callable type args, single `&` for protocol
                // compositions, `:` for bounds, `,`, `.`, `?`, `!`, `<`, `>`, `_`.
                if ch == '-' && is_thin_arrow_at(tokens, i) {
                    i += 2;
                    continue;
                }
                if ch == '&'
                    && p.spacing() == Spacing::Joint
                    && matches!(
                        tokens.get(i + 1),
                        Some(TokenTree::Punct(next)) if next.as_char() == '&'
                    )
                {
                    return true;
                }
                if matches!(ch, '=' | '+' | '-' | '*' | '/' | '%' | '^' | '|' | ';') {
                    return true;
                }
            }
            TokenTree::Ident(id) => {
                let word = id.to_string();
                if matches!(
                    word.as_str(),
                    "if" | "else"
                        | "for"
                        | "while"
                        | "repeat"
                        | "switch"
                        | "case"
                        | "default"
                        | "do"
                        | "catch"
                        | "guard"
                        | "return"
                        | "throw"
                        | "break"
                        | "continue"
                        | "let"
                        | "var"
                        | "in"
                        | "where"
                        | "try"
                        | "await"
                        | "as"
                        | "is"
                        | "func"
                        | "class"
                        | "struct"
                        | "enum"
                        | "protocol"
                ) {
                    return true;
                }
            }
            _ => {}
        }
        i += 1;
    }
    false
}

fn is_swift_range_start(tokens: &[TokenTree], pos: usize) -> bool {
    matches!(
        (tokens.get(pos), tokens.get(pos + 1), tokens.get(pos + 2)),
        (
            Some(TokenTree::Punct(p1)),
            Some(TokenTree::Punct(p2)),
            Some(TokenTree::Punct(p3)),
        ) if p1.as_char() == '.'
            && p1.spacing() == Spacing::Joint
            && p2.as_char() == '.'
            && p2.spacing() == Spacing::Joint
            && matches!(p3.as_char(), '.' | '<')
    )
}

fn is_half_open_range_lt(tokens: &[TokenTree], pos: usize) -> bool {
    pos >= 2
        && matches!(
            (&tokens[pos - 2], &tokens[pos - 1], &tokens[pos]),
            (
                TokenTree::Punct(p1),
                TokenTree::Punct(p2),
                TokenTree::Punct(p3),
            ) if p1.as_char() == '.'
                && p1.spacing() == Spacing::Joint
                && p2.as_char() == '.'
                && p2.spacing() == Spacing::Joint
                && p3.as_char() == '<'
        )
}

fn is_part_of_swift_range(tokens: &[TokenTree], pos: usize) -> bool {
    is_swift_range_start(tokens, pos)
        || (pos >= 1 && is_swift_range_start(tokens, pos - 1))
        || (pos >= 2 && is_ellipsis_start(tokens, pos - 2))
}

fn is_followed_by_member_name(tokens: &[TokenTree], dot_pos: usize) -> bool {
    match tokens.get(dot_pos + 1) {
        Some(TokenTree::Ident(_)) => true,
        Some(TokenTree::Punct(p)) if p.as_char() == '$' => tokens
            .get(dot_pos + 2)
            .is_some_and(|t| is_ident(t, "N") || is_ident(t, "L")),
        _ => false,
    }
}

fn is_swift_member_receiver(
    tokens: &[TokenTree],
    annotations: &[TokenAnnotation],
    pos: usize,
) -> bool {
    match &tokens[pos] {
        TokenTree::Literal(_) | TokenTree::Group(_) => true,
        TokenTree::Ident(id) => {
            // A keyword identifier immediately after a member-access `.`
            // (such as `FileManager.default.urls(...)` or `obj.default...end`)
            // is a member name, so it can receive another `.` or range operator.
            if pos > 0
                && matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == '.')
                && !is_part_of_swift_range(tokens, pos - 1)
            {
                return true;
            }
            let word = id.to_string();
            !matches!(
                word.as_str(),
                "if" | "else"
                    | "for"
                    | "while"
                    | "repeat"
                    | "switch"
                    | "case"
                    | "default"
                    | "do"
                    | "catch"
                    | "guard"
                    | "return"
                    | "throw"
                    | "try"
                    | "await"
                    | "let"
                    | "var"
                    | "in"
                    | "where"
                    | "as"
                    | "is"
                    | "some"
                    | "any"
            )
        }
        TokenTree::Punct(_) => match annotations.get(pos).copied() {
            Some(TokenAnnotation::GenericClose | TokenAnnotation::SafeCallQ) => true,
            Some(TokenAnnotation::PostfixQuestion | TokenAnnotation::MacroBang) => {
                // `try? .none`, `try! .none`, `x as? .Sub`, `x as! .Sub` are
                // prefix/cast operators, not member receivers.
                !(pos > 0
                    && matches!(
                        &tokens[pos - 1],
                        TokenTree::Ident(id) if *id == "try" || *id == "as"
                    ))
            }
            _ => false,
        },
    }
}

fn is_swift_declaration_modifier(token: &TokenTree) -> bool {
    matches!(
        token,
        TokenTree::Ident(id)
            if matches!(
                id.to_string().as_str(),
                "public"
                    | "private"
                    | "internal"
                    | "fileprivate"
                    | "open"
                    | "static"
                    | "class"
                    | "weak"
                    | "unowned"
                    | "lazy"
                    | "nonisolated"
                    | "final"
                    | "override"
            )
    )
}

fn is_swift_block_head(token: &TokenTree) -> bool {
    matches!(
        token,
        TokenTree::Ident(id)
            if matches!(
                id.to_string().as_str(),
                "if" | "else"
                    | "guard"
                    | "while"
                    | "for"
                    | "switch"
                    | "case"
                    | "default"
                    | "do"
                    | "catch"
                    | "repeat"
                    | "defer"
                    | "func"
                    | "init"
                    | "deinit"
                    | "subscript"
                    | "class"
                    | "struct"
                    | "enum"
                    | "protocol"
                    | "extension"
                    | "actor"
                    | "import"
                    | "get"
                    | "set"
                    | "willSet"
                    | "didSet"
            )
    )
}

fn is_swift_non_assignment_head(token: &TokenTree) -> bool {
    is_swift_block_head(token)
        || matches!(
            token,
            TokenTree::Ident(id) if matches!(id.to_string().as_str(), "return" | "throw")
        )
}

fn starts_with_swift_block_declaration_or_control(tokens: &[TokenTree]) -> bool {
    let mut index = 0;
    while let Some(token) = tokens.get(index) {
        if is_swift_declaration_modifier(token)
            || matches!(
                token,
                TokenTree::Ident(id)
                    if matches!(
                        id.to_string().as_str(),
                        "mutating" | "nonmutating" | "convenience" | "required" | "indirect"
                    )
            )
        {
            index += 1;
            if matches!(
                tokens.get(index),
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
            ) {
                index += 1;
            }
        } else {
            break;
        }
    }
    tokens.get(index).is_some_and(is_swift_block_head)
}

fn find_top_level_equals(tokens: &[TokenTree], start: usize) -> Option<usize> {
    let mut index = start;
    while index < tokens.len() {
        if let TokenTree::Punct(p) = &tokens[index] {
            if p.as_char() == '<'
                && let Some(after) = skip_balanced_angles(tokens, index)
            {
                index = after;
                continue;
            }
            if is_single_equals(tokens, index) {
                return Some(index);
            }
        }
        index += 1;
    }
    None
}
