use proc_macro2::{Delimiter, Group, Spacing, TokenTree};

use super::annotate::TokenAnnotation;
use super::recovery::combine;
use super::rust_interpolation::parse_string_expr;
use super::spacing::LineSuffixPlan;
use crate::ir::{FormattedCode, LayoutPlan, LineSuffixBreakPolicy, LineSuffixWidthMode, QuoteArg};

/// Matched target-language `<...>` generic span with its child policy and layout plan.
pub(super) struct AngleGroupMatch<C> {
    pub(super) close_pos: usize,
    pub(super) child_policy: C,
    pub(super) layout: LayoutPlan,
}

pub(super) fn is_semicolon(tt: &TokenTree) -> bool {
    matches!(tt, TokenTree::Punct(p) if p.as_char() == ';')
}

pub(super) fn is_comma(tt: &TokenTree) -> bool {
    matches!(tt, TokenTree::Punct(p) if p.as_char() == ',')
}

pub(super) fn is_ident(tt: &TokenTree, name: &str) -> bool {
    matches!(tt, TokenTree::Ident(id) if *id == name)
}

pub(super) fn is_js_var_decl_keyword(tt: &TokenTree) -> bool {
    is_ident(tt, "const") || is_ident(tt, "let") || is_ident(tt, "var")
}

pub(super) fn group_has_explicit_newline(group: &Group, inner: &[TokenTree]) -> bool {
    let Some(first) = inner.first() else {
        return false;
    };
    let Some(last) = inner.last() else {
        return false;
    };
    first.span().start().line > group.span().start().line
        || group.span().end().line > last.span().end().line
}

pub(super) fn angle_group_has_explicit_newline(
    tokens: &[TokenTree],
    open_pos: usize,
    close_pos: usize,
) -> bool {
    let inner = &tokens[open_pos + 1..close_pos];
    let Some(first) = inner.first() else {
        return false;
    };
    let Some(last) = inner.last() else {
        return false;
    };
    first.span().start().line > tokens[open_pos].span().start().line
        || tokens[close_pos].span().end().line > last.span().end().line
}

pub(super) fn contains_explicit_soft_break(tokens: &[TokenTree]) -> bool {
    tokens.windows(2).any(|pair| {
        matches!(&pair[0], TokenTree::Punct(p) if p.as_char() == '$') && is_ident(&pair[1], "W")
    })
}

pub(super) fn contains_semicolon(tokens: &[TokenTree]) -> bool {
    tokens.iter().any(is_semicolon)
}

/// Return whether `tokens[pos..]` starts with an inline `$comment(...)` marker.
pub(super) fn starts_inline_comment(tokens: &[TokenTree], pos: usize) -> bool {
    matches!(tokens.get(pos), Some(TokenTree::Punct(p)) if p.as_char() == '$')
        && tokens.get(pos + 1).is_some_and(|t| is_ident(t, "comment"))
        && matches!(
            tokens.get(pos + 2),
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
        )
}

pub(super) fn skip_inline_comments(tokens: &[TokenTree], mut pos: usize) -> usize {
    while pos < tokens.len() && starts_inline_comment(tokens, pos) {
        pos += 3;
    }
    pos
}

pub(super) fn skip_inline_comments_same_line(
    tokens: &[TokenTree],
    mut pos: usize,
    line: usize,
) -> usize {
    while pos < tokens.len()
        && tokens[pos].span().start().line == line
        && starts_inline_comment(tokens, pos)
    {
        pos += 3;
    }
    pos
}

pub(super) fn strip_trailing_inline_comments(tokens: &[TokenTree]) -> &[TokenTree] {
    let mut end = tokens.len();
    while end >= 3 && starts_inline_comment(tokens, end - 3) {
        end -= 3;
    }
    &tokens[..end]
}

pub(super) fn is_only_inline_comments(tokens: &[TokenTree]) -> bool {
    skip_inline_comments(tokens, 0) == tokens.len()
}

/// Append trailing inline `$comment(...)` tokens as deferred line-suffix comments,
/// accumulating any parse errors into `errors`.
pub(super) fn push_trailing_inline_comments(
    tokens: &[TokenTree],
    cursor: usize,
    out: &mut FormattedCode,
    errors: &mut Option<syn::Error>,
) {
    push_trailing_inline_comments_with_plan(
        tokens,
        cursor,
        LineSuffixPlan {
            leading_ws: " ",
            width_mode: LineSuffixWidthMode::IgnoreWidth,
            break_policy: LineSuffixBreakPolicy::KeepParent,
            alignable: false,
        },
        out,
        errors,
    );
}

pub(super) fn push_trailing_inline_comments_with_plan(
    tokens: &[TokenTree],
    mut cursor: usize,
    plan: LineSuffixPlan,
    out: &mut FormattedCode,
    errors: &mut Option<syn::Error>,
) {
    while cursor + 2 < tokens.len() && starts_inline_comment(tokens, cursor) {
        if let TokenTree::Group(comment_group) = &tokens[cursor + 2] {
            match parse_string_expr(comment_group.stream(), "$comment", comment_group.span()) {
                Ok(value) => out.push_argument(QuoteArg::LineSuffixComment {
                    value,
                    leading_ws: plan.leading_ws,
                    width_mode: plan.width_mode,
                    break_policy: plan.break_policy,
                    alignable: plan.alignable,
                }),
                Err(error) => combine(errors, error),
            }
        }
        cursor += 3;
    }
}

/// Return whether the last comma-separated item in `tokens` starts at an offset
/// satisfying `predicate`.
pub(super) fn last_comma_item_starts_with(
    tokens: &[TokenTree],
    predicate: impl FnOnce(&[TokenTree], usize) -> bool,
) -> bool {
    let trimmed = if tokens.last().is_some_and(is_comma) {
        &tokens[..tokens.len() - 1]
    } else {
        tokens
    };
    if trimmed.is_empty() {
        return false;
    }
    let last_item_start = trimmed
        .iter()
        .rposition(is_comma)
        .map_or(0, |comma| comma + 1);
    predicate(trimmed, last_item_start)
}

/// Return whether `tokens` (ignoring trailing inline comments) is a single
/// `$for(...) { body }` loop whose `body` satisfies `predicate`.
pub(super) fn single_for_loop_body_matches(
    tokens: &[TokenTree],
    predicate: impl FnOnce(&[TokenTree]) -> bool,
) -> bool {
    let effective = strip_trailing_inline_comments(tokens);
    if effective.len() != 4
        || !matches!(&effective[0], TokenTree::Punct(p) if p.as_char() == '$')
        || !is_ident(&effective[1], "for")
    {
        return false;
    }
    let TokenTree::Group(body) = &effective[3] else {
        return false;
    };
    if body.delimiter() != Delimiter::Brace {
        return false;
    }
    let body_tokens: Vec<TokenTree> = body.stream().into_iter().collect();
    predicate(&body_tokens)
}

/// Return whether `tokens` is a single `$for(...) { body }` loop whose `body`
/// satisfies `predicate` at index 0.
pub(super) fn single_for_loop_body_starts_with(
    tokens: &[TokenTree],
    predicate: impl FnOnce(&[TokenTree], usize) -> bool,
) -> bool {
    single_for_loop_body_matches(tokens, |body_tokens| predicate(body_tokens, 0))
}

/// Return whether `tokens` is a single `$for(...; separator = ", " ...) { ... }`
/// inline loop (ignoring trailing inline comments).
pub(super) fn is_single_comma_for_loop(tokens: &[TokenTree]) -> bool {
    let effective = strip_trailing_inline_comments(tokens);
    if effective.len() != 4
        || !matches!(&effective[0], TokenTree::Punct(p) if p.as_char() == '$')
        || !is_ident(&effective[1], "for")
    {
        return false;
    }
    let TokenTree::Group(header) = &effective[2] else {
        return false;
    };
    let TokenTree::Group(body) = &effective[3] else {
        return false;
    };
    if header.delimiter() != Delimiter::Parenthesis || body.delimiter() != Delimiter::Brace {
        return false;
    }
    let header_tokens: Vec<TokenTree> = header.stream().into_iter().collect();
    header_tokens.windows(3).any(|window| {
        is_ident(&window[0], "separator")
            && matches!(&window[1], TokenTree::Punct(p) if p.as_char() == '=')
            && matches!(&window[2], TokenTree::Literal(lit) if lit.to_string() == "\", \"")
    })
}

pub(super) fn is_fat_arrow_at(tokens: &[TokenTree], pos: usize) -> bool {
    matches!(
        (tokens.get(pos), tokens.get(pos + 1)),
        (Some(TokenTree::Punct(eq)), Some(TokenTree::Punct(gt)))
            if eq.as_char() == '=' && eq.spacing() == Spacing::Joint && gt.as_char() == '>'
    )
}

pub(super) fn ends_with_fat_arrow(prefix: &[TokenTree]) -> bool {
    prefix.len() >= 2 && is_fat_arrow_at(prefix, prefix.len() - 2)
}

pub(super) fn is_thin_arrow_at(tokens: &[TokenTree], pos: usize) -> bool {
    matches!(
        (tokens.get(pos), tokens.get(pos + 1)),
        (Some(TokenTree::Punct(dash)), Some(TokenTree::Punct(gt)))
            if dash.as_char() == '-' && dash.spacing() == Spacing::Joint && gt.as_char() == '>'
    )
}

pub(super) fn ends_with_thin_arrow(prefix: &[TokenTree]) -> bool {
    prefix.len() >= 2 && is_thin_arrow_at(prefix, prefix.len() - 2)
}

pub(super) fn is_arrow_gt_at(tokens: &[TokenTree], index: usize) -> bool {
    index > 0 && (is_fat_arrow_at(tokens, index - 1) || is_thin_arrow_at(tokens, index - 1))
}

/// Return whether `tokens[pos]` is a standalone assignment `=` (not `==`, `!=`,
/// `~=`, `<=`, `>=`, `=>`, `:=`, or compound assignment `+=`, `-=`, `*=`, `/=`,
/// `%=`, `&=`, `|=`, `^=`).
pub(super) fn is_single_equals(tokens: &[TokenTree], pos: usize) -> bool {
    let Some(TokenTree::Punct(eq)) = tokens.get(pos) else {
        return false;
    };
    if eq.as_char() != '=' {
        return false;
    }
    if eq.spacing() == Spacing::Joint
        && matches!(
            tokens.get(pos + 1),
            Some(TokenTree::Punct(next)) if matches!(next.as_char(), '=' | '>')
        )
    {
        return false;
    }
    if pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Punct(prev)
                if prev.spacing() == Spacing::Joint
                    && matches!(
                        prev.as_char(),
                        '=' | '!' | '<' | '>' | '+' | '-' | '*' | '/' | '%' | '&' | '|' | '^' | ':' | '~'
                    )
        )
    {
        return false;
    }
    if pos >= 2
        && matches!(
            &tokens[pos - 1],
            TokenTree::Punct(prev) if prev.as_char() == '?' && prev.spacing() == Spacing::Joint
        )
        && matches!(
            &tokens[pos - 2],
            TokenTree::Punct(prev2) if prev2.as_char() == '?' && prev2.spacing() == Spacing::Joint
        )
    {
        return false;
    }
    true
}

pub(super) fn find_matching_generic_close(
    annotations: &[TokenAnnotation],
    open_pos: usize,
) -> Option<usize> {
    if annotations.get(open_pos) != Some(&TokenAnnotation::GenericOpen) {
        return None;
    }
    let mut depth = 0usize;
    for (index, &annotation) in annotations.iter().enumerate().skip(open_pos) {
        match annotation {
            TokenAnnotation::GenericOpen => depth += 1,
            TokenAnnotation::GenericClose => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

pub(super) fn find_matching_generic_open(
    annotations: &[TokenAnnotation],
    close_pos: usize,
) -> Option<usize> {
    if annotations.get(close_pos) != Some(&TokenAnnotation::GenericClose) {
        return None;
    }
    let mut depth = 0usize;
    for index in (0..=close_pos).rev() {
        match annotations[index] {
            TokenAnnotation::GenericClose => depth += 1,
            TokenAnnotation::GenericOpen => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

pub(super) fn consume_ident_or_name_interp(tokens: &[TokenTree], start: usize) -> Option<usize> {
    if matches!(tokens.get(start), Some(TokenTree::Ident(_))) {
        return Some(start + 1);
    }
    if matches!(tokens.get(start), Some(TokenTree::Punct(p)) if p.as_char() == '$')
        && tokens.get(start + 1).is_some_and(|t| is_ident(t, "N"))
        && matches!(
            tokens.get(start + 2),
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
        )
    {
        return Some(start + 3);
    }
    None
}

pub(super) fn consume_ident_or_name_interp_backwards(
    tokens: &[TokenTree],
    end: usize,
) -> Option<usize> {
    if end > 0 && matches!(&tokens[end - 1], TokenTree::Ident(_)) {
        return Some(end - 1);
    }
    if end >= 3
        && matches!(&tokens[end - 1], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
        && is_ident(&tokens[end - 2], "N")
        && matches!(&tokens[end - 3], TokenTree::Punct(p) if p.as_char() == '$')
    {
        return Some(end - 3);
    }
    None
}

pub(super) fn skip_balanced_angles(tokens: &[TokenTree], open_pos: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(open_pos) {
        if let TokenTree::Punct(p) = token {
            if p.as_char() == '<' {
                depth += 1;
            } else if p.as_char() == '>' {
                if is_arrow_gt_at(tokens, index) {
                    continue;
                }
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index + 1);
                }
            }
        }
    }
    None
}

pub(super) fn skip_balanced_angles_backwards(
    tokens: &[TokenTree],
    close_pos: usize,
) -> Option<usize> {
    let mut depth = 0usize;
    for index in (0..=close_pos).rev() {
        if let TokenTree::Punct(p) = &tokens[index] {
            if p.as_char() == '>' {
                if is_arrow_gt_at(tokens, index) {
                    continue;
                }
                depth += 1;
            } else if p.as_char() == '<' {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
        }
    }
    None
}

pub(super) fn is_spans_adjacent(left: &TokenTree, right: &TokenTree) -> bool {
    let left_end = left.span().end();
    let right_start = right.span().start();
    left_end.line == right_start.line && left_end.column == right_start.column
}

/// Return whether `tokens[pos..pos + 3]` forms a contiguous `...` ellipsis.
pub(super) fn is_ellipsis_start(tokens: &[TokenTree], pos: usize) -> bool {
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
            && p3.as_char() == '.'
    )
}

/// Return whether `tokens[pos..pos + 2]` forms a contiguous `::` double colon.
pub(super) fn is_double_colon_at(tokens: &[TokenTree], pos: usize) -> bool {
    matches!(
        (tokens.get(pos), tokens.get(pos + 1)),
        (Some(TokenTree::Punct(first)), Some(TokenTree::Punct(second)))
            if first.as_char() == ':'
                && first.spacing() == Spacing::Joint
                && second.as_char() == ':'
    )
}

/// Return whether `tokens` ends with a sigil-stitch inline directive prefix
/// (`$if(...)`, `$for(...)`, `$else_if(...)`, or `$else`) whose immediately
/// following brace group is the directive body.
pub(super) fn ends_with_sigil_directive(tokens: &[TokenTree]) -> bool {
    let n = tokens.len();
    if n >= 2
        && matches!(&tokens[n - 2], TokenTree::Punct(p) if p.as_char() == '$')
        && is_ident(&tokens[n - 1], "else")
    {
        return true;
    }
    n >= 3
        && matches!(&tokens[n - 3], TokenTree::Punct(p) if p.as_char() == '$')
        && matches!(
            &tokens[n - 2],
            TokenTree::Ident(id) if matches!(id.to_string().as_str(), "if" | "for" | "else_if")
        )
        && matches!(
            &tokens[n - 1],
            TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis
        )
}

/// Return whether `inner` contains a blank line (`gap > 1`) or an inline
/// `$for`/`$if` directive starting on a new line.
pub(super) fn has_blank_line_or_multiline_inline_meta(inner: &[TokenTree]) -> bool {
    let mut prev_end_line: Option<usize> = None;
    for (idx, tt) in inner.iter().enumerate() {
        let start_line = tt.span().start().line;
        if let Some(prev_line) = prev_end_line {
            if start_line.saturating_sub(prev_line) > 1 {
                return true;
            }
            if start_line > prev_line
                && matches!(tt, TokenTree::Punct(p) if p.as_char() == '$')
                && inner
                    .get(idx + 1)
                    .is_some_and(|next| is_ident(next, "for") || is_ident(next, "if"))
            {
                return true;
            }
        }
        prev_end_line = Some(tt.span().end().line);
    }
    false
}
