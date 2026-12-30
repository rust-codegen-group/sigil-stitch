use proc_macro2::{Delimiter, Group, Spacing, TokenTree};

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

/// Return whether `tokens[pos..]` starts with an inline `$comment(...)` marker.
pub(super) fn starts_inline_comment(tokens: &[TokenTree], pos: usize) -> bool {
    matches!(tokens.get(pos), Some(TokenTree::Punct(p)) if p.as_char() == '$')
        && tokens.get(pos + 1).is_some_and(|t| is_ident(t, "comment"))
        && matches!(
            tokens.get(pos + 2),
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
        )
}

pub(super) fn strip_trailing_inline_comments(tokens: &[TokenTree]) -> &[TokenTree] {
    let mut end = tokens.len();
    while end >= 3 && starts_inline_comment(tokens, end - 3) {
        end -= 3;
    }
    &tokens[..end]
}

pub(super) fn is_only_inline_comments(tokens: &[TokenTree]) -> bool {
    let mut index = 0;
    while index < tokens.len() {
        if starts_inline_comment(tokens, index) {
            index += 3;
        } else {
            return false;
        }
    }
    true
}

/// Return whether `tokens[pos]` is a standalone assignment `=` (not `==`, `!=`,
/// `<=`, `>=`, or `=>`).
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
                    && matches!(prev.as_char(), '=' | '!' | '<' | '>')
        )
    {
        return false;
    }
    true
}
