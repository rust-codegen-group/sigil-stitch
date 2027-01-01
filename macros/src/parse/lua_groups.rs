//! Lua-owned delimiter, table-constructor, hugging-call, assignment-RHS, and
//! spacing classification for `sigil_quote!(Lua { ... })`.
//!
//! Operates strictly on proc-macro token trees so Lua syntax-aware grouping
//! (zero trailing commas in calls and function parameters, `{ ... }` flat /
//! `IfBroken` trailing-comma table constructors, single-table call hugging
//! without fallback trailing commas, four-tier `= rhs` wrapping, `..` concat
//! vs `.` member access vs `...` vararg spacing, binary XOR `~` vs unary `~`,
//! unary `-` after Lua keywords, non-callable keyword spacing before `(`, and
//! tight `::label::` goto labels) stays target-owned without leaking Lua rules
//! into the shared renderer or generic macro walker.

use proc_macro2::{Delimiter, Group, Spacing, TokenTree};

use super::annotate::TokenAnnotation;
use super::recovery::combine;
use super::spacing::MacroSpacingPolicy;
use super::util::{
    consume_ident_or_name_interp, consume_ident_or_name_interp_backwards,
    contains_explicit_soft_break, contains_semicolon, ends_with_sigil_directive,
    group_has_explicit_newline, has_blank_line_or_multiline_inline_meta, is_comma,
    is_double_colon_at, is_ellipsis_start, is_ident, is_semicolon, is_single_equals,
    push_trailing_inline_comments, starts_inline_comment, strip_trailing_inline_comments,
};
use crate::ir::{
    DelimitedLayout, DelimitedLoopLayout, FormattedCode, LayoutEdgesPlan, LayoutForceBreak,
    LayoutPlan, LoopTrailingCommaCap, SingleItemTrailingComma, SingletonCommaPolicy,
    TrailingCommaPolicy,
};

/// Active Lua syntactic context threaded through `MacroSpacingPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct LuaContext {
    role: LuaGroupRole,
    layout: bool,
    in_control_header: bool,
}

/// Syntactic role of a Lua delimited token region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LuaGroupRole {
    Statement,
    CallArguments,
    FunctionParameters,
    TableConstructor,
    Other,
}

/// Matched top-level Lua `local x = rhs` / `x = rhs` assignment statement.
struct AttachedEqualsMatch {
    eq_pos: usize,
    rhs_end: usize,
}

const LUA_NON_CALLABLE_KEYWORDS: &[&str] = &[
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in",
    "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

const LUA_NON_ASSIGN_START_KEYWORDS: &[&str] = &[
    "break", "do", "else", "elseif", "end", "for", "function", "goto", "if", "repeat", "return",
    "until", "while",
];

const LUA_BLOCK_START_KEYWORDS: &[&str] = &[
    "break", "do", "else", "elseif", "end", "for", "goto", "if", "local", "repeat", "return",
    "until", "while",
];

const LUA_PREFIX_OP_KEYWORDS: &[&str] = &[
    "and", "do", "else", "elseif", "if", "in", "local", "not", "or", "repeat", "return", "then",
    "until", "while",
];

const LUA_STMT_BOUNDARY_KEYWORDS: &[&str] = &[
    "break", "else", "elseif", "end", "for", "function", "goto", "if", "local", "repeat", "return",
    "until", "while",
];

impl LuaContext {
    pub(super) const fn statement() -> Self {
        Self {
            role: LuaGroupRole::Statement,
            layout: false,
            in_control_header: false,
        }
    }

    pub(super) const fn control_header() -> Self {
        Self {
            role: LuaGroupRole::Statement,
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
        matches!(self.role, LuaGroupRole::Statement) && !self.layout && !self.in_control_header
    }

    pub(super) const fn break_after_comma(self) -> bool {
        self.layout && self.role.has_comma_items()
    }

    pub(super) const fn loop_trailing_comma_cap(self) -> LoopTrailingCommaCap {
        match self.role {
            LuaGroupRole::TableConstructor => LoopTrailingCommaCap::Allowed,
            _ => LoopTrailingCommaCap::Forbidden,
        }
    }

    pub(super) fn annotate_group(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
    ) -> TokenAnnotation {
        if group.delimiter() == Delimiter::Parenthesis && pos > 0 {
            // Keep anonymous function parameter lists tight (`function(a, b)`),
            // matching StyLua's default `space_after_function_names = Never`.
            if is_ident(&tokens[pos - 1], "function") {
                return TokenAnnotation::CallOpen;
            }
            // Non-callable Lua keywords (`not`, `and`, `or`, `elseif`, `then`,
            // `until`, etc.) are never function calls even when span-adjacent
            // to `(` (`not(a and b)`, `a and(b)`, `not({ a = 1 })`).
            if matches!(
                &tokens[pos - 1],
                TokenTree::Ident(id) if LUA_NON_CALLABLE_KEYWORDS.contains(&id.to_string().as_str())
            ) {
                return TokenAnnotation::Normal;
            }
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
        let role = classify_group_role(tokens, pos, group, annotation, inner);
        Self {
            role,
            layout: self.layout,
            in_control_header: false,
        }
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
        let ch = p.as_char();

        // 1. Tight `goto` labels `::done::` / `::$N(label)::` while preserving
        // normal spacing after the closing `::`.
        if ch == ':' {
            if is_goto_label_at(tokens, pos) {
                return TokenAnnotation::DoubleColonOp;
            }
            if pos >= 1 && is_goto_label_at(tokens, pos - 1) {
                return TokenAnnotation::PathSepComplete;
            }
            if is_goto_label_close_first_colon(tokens, pos) {
                return TokenAnnotation::TightBefore;
            }
            if pos >= 1 && is_goto_label_close_first_colon(tokens, pos - 1) {
                return TokenAnnotation::Normal;
            }
            return annotation;
        }

        // 2. Vararg `...` and binary string concatenation `..` (distinct from
        // single-dot member access `a.b`).
        if ch == '.' {
            if is_ellipsis_start(tokens, pos) {
                return TokenAnnotation::DotArg;
            }
            if pos >= 1 && is_ellipsis_start(tokens, pos - 1) {
                return TokenAnnotation::Normal;
            }
            if pos >= 2 && is_ellipsis_start(tokens, pos - 2) {
                return TokenAnnotation::SpacedBinaryPunct;
            }
            if is_concat_first_dot(tokens, pos) {
                return TokenAnnotation::DotArg;
            }
            if is_concat_second_dot(tokens, pos) {
                return TokenAnnotation::SpacedBinaryPunct;
            }
            return annotation;
        }

        // 3. Lua 5.3 binary XOR `a ~ b` vs unary bitwise NOT `~x` vs not-equal `~=`.
        if ch == '~' {
            let is_not_equal = p.spacing() == Spacing::Joint
                && matches!(
                    tokens.get(pos + 1),
                    Some(TokenTree::Punct(np)) if np.as_char() == '='
                );
            if is_not_equal {
                return annotation;
            }
            if is_lua_binary_tilde(tokens, pos) {
                return TokenAnnotation::SpacedBinaryPunct;
            }
            return TokenAnnotation::PrefixOp;
        }

        // 4. Unary `-` after Lua keywords absent from shared `CONTROL_FLOW_KEYWORDS`
        // (`and`, `or`, `not`, `elseif`, `then`, `repeat`), e.g. `a and -(b + c)`.
        if ch == '-'
            && !matches!(
                tokens.get(pos + 1),
                Some(TokenTree::Punct(np))
                    if p.spacing() == Spacing::Joint && matches!(np.as_char(), '-' | '>' | '=')
            )
            && pos > 0
            && is_lua_unary_minus_keyword(&tokens[pos - 1])
        {
            return TokenAnnotation::PrefixOp;
        }

        // 5. Binary `-`/`*`/`&` after a Lua table constructor `{ ... }` or
        // vararg `...` is never a prefix operator (`#{ 1, 2 } - 1`, `... - 1`,
        // `... * 2`, `... & 1`).
        if matches!(ch, '-' | '*' | '&')
            && matches!(
                annotation,
                TokenAnnotation::PrefixOp | TokenAnnotation::DashFlag
            )
            && pos > 0
            && (matches!(
                &tokens[pos - 1],
                TokenTree::Group(g) if g.delimiter() == Delimiter::Brace
            ) || (pos >= 3 && is_ellipsis_start(tokens, pos - 3)))
        {
            return TokenAnnotation::Normal;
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
            || contains_explicit_soft_break(inner)
        {
            return None;
        }

        let has_newline = group_has_explicit_newline(group, inner);
        if has_newline
            && (self.role != LuaGroupRole::TableConstructor
                || has_blank_line_or_multiline_inline_meta(inner))
        {
            return None;
        }

        if self.role == LuaGroupRole::CallArguments {
            if is_single_empty_lua_table(inner) {
                return None;
            }
            if is_single_huggable_lua_table(inner) {
                return Some(LayoutPlan::LuaHuggingCall);
            }
        }

        let effective = strip_trailing_inline_comments(inner);
        let explicit_comma = effective.last().is_some_and(is_comma);

        if self.role == LuaGroupRole::TableConstructor {
            let trailing_comma = if effective.is_empty() || explicit_comma {
                TrailingCommaPolicy::Never
            } else {
                TrailingCommaPolicy::IfBroken
            };
            let force_break = if has_newline || explicit_comma {
                LayoutForceBreak::Forced
            } else {
                LayoutForceBreak::Automatic
            };
            Some(LayoutPlan::Delimited(DelimitedLayout {
                edges: LayoutEdgesPlan::Coupled,
                trailing_comma,
                force_break,
                delimited_loop: Some(DelimitedLoopLayout {
                    edges: LayoutEdgesPlan::Coupled,
                    singleton_comma: SingletonCommaPolicy::ForceBroken,
                    trailing_comma_cap: LoopTrailingCommaCap::Allowed,
                    single_item_trailing: SingleItemTrailingComma::IfBroken,
                }),
                flat_prefix: "{ ".to_owned(),
                flat_suffix: " }".to_owned(),
                broken_prefix: "{".to_owned(),
                broken_suffix: "}".to_owned(),
            }))
        } else {
            Some(LayoutPlan::Delimited(DelimitedLayout {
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
            }))
        }
    }

    fn match_attached_equals(self, tokens: &[TokenTree]) -> Option<AttachedEqualsMatch> {
        if !self.is_statement_root() || tokens.len() < 3 {
            return None;
        }

        match tokens.first()? {
            TokenTree::Punct(p) if p.as_char() == ':' => return None,
            TokenTree::Ident(id) => {
                let s = id.to_string();
                if LUA_NON_ASSIGN_START_KEYWORDS.contains(&s.as_str()) {
                    return None;
                }
                if s == "local" && tokens.get(1).is_some_and(|t| is_ident(t, "function")) {
                    return None;
                }
            }
            _ => {}
        }

        let eq_pos = find_top_level_equals(tokens)?;
        if eq_pos == 0 || (is_ident(&tokens[0], "local") && eq_pos < 2) {
            return None;
        }

        let raw_rhs = &tokens[eq_pos + 1..];
        let rhs = strip_trailing_inline_comments(raw_rhs);
        if rhs.is_empty() || contains_explicit_soft_break(rhs) {
            return None;
        }

        // Preserve explicit multiline RHS expressions so multiline tables break
        // directly on line 1 (`local cfg = {\n  ...\n}`) rather than hitting
        // `AllLinesFlat`'s line-2 tier.
        let eq_line = tokens[eq_pos].span().end().line;
        let first_line = rhs.first()?.span().start().line;
        let last_line = rhs.last()?.span().end().line;
        if first_line != eq_line || last_line != first_line {
            return None;
        }

        // Exclude RHS trees that contain an unconditionally broken inner group
        // (explicit table trailing comma, inner `$comment(...)`, or `$for` with
        // `trailing = ...`) so `AllLinesFlat` never drops the whole RHS onto
        // line 2 when line 1 fits.
        if rhs_has_forced_break_group(rhs) {
            return None;
        }

        // Exclude function/control-flow expressions, parenthesized expressions
        // (StyLua breaks inside `( ... )` rather than after `=`), top-level
        // `$C(...)` / `$L(...)` splices (such as `total $L("//") page_size`),
        // multi-value RHS lists, and top-level binary expressions (StyLua
        // breaks before binary operators instead of after `=`).
        if matches!(
            rhs.first(),
            Some(TokenTree::Ident(id))
                if matches!(
                    id.to_string().as_str(),
                    "function" | "if" | "for" | "while" | "repeat" | "do"
                )
        ) {
            return None;
        }
        if matches!(
            rhs.first(),
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
        ) {
            return None;
        }
        if has_top_level_code_or_literal_interp(rhs)
            || rhs.iter().any(is_comma)
            || has_top_level_lua_binary_op(rhs)
        {
            return None;
        }

        Some(AttachedEqualsMatch {
            eq_pos,
            rhs_end: eq_pos + 1 + rhs.len(),
        })
    }
}

/// Format a top-level Lua `local x = rhs` / `x = rhs` assignment statement so
/// its `= rhs` right-hand side uses `layout::attached_rhs` (4-tier `Flat` ->
/// `AllLinesFlat` -> `AdaptiveFirstLine` -> indented wrapped fallback).
pub(super) fn format_attached_equals_statement(
    tokens: &[TokenTree],
    context: LuaContext,
    mut format_fragment: impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> Option<syn::Result<FormattedCode>> {
    let matched = context.match_attached_equals(tokens)?;
    Some({
        let mut errors = None;
        let mut out =
            match format_fragment(&tokens[..matched.eq_pos], MacroSpacingPolicy::Lua(context)) {
                Ok(out) => out,
                Err(error) => {
                    combine(&mut errors, error);
                    FormattedCode::new()
                }
            };
        let rhs_policy = MacroSpacingPolicy::Lua(LuaContext {
            role: LuaGroupRole::Other,
            layout: false,
            in_control_header: false,
        });
        match format_fragment(&tokens[matched.eq_pos + 1..matched.rhs_end], rhs_policy) {
            Ok(rhs) => out.push_layout(rhs, LayoutPlan::AttachedEqualsRhs),
            Err(error) => combine(&mut errors, error),
        }
        push_trailing_inline_comments(tokens, matched.rhs_end, &mut out, &mut errors);
        match errors {
            Some(error) => Err(error),
            None => Ok(out),
        }
    })
}

/// Return whether `prefix_tokens` before a `{ ... }` brace group in
/// `sigil_quote!(Lua { ... })` denotes a Lua table constructor expression
/// (`local t = { ... }`, `return { ... }`, `foo { ... }`, `M.foo { ... }`,
/// `obj:method { ... }`, `M.foo(...) { ... }`, `#{ ... }`, `cfg or { ... }`,
/// `cond and { ... }`) rather than a control-flow block.
pub(super) fn is_lua_table_brace(
    prefix_tokens: &[TokenTree],
    group: &Group,
    after_tokens: &[TokenTree],
) -> bool {
    if group.delimiter() != Delimiter::Brace {
        return false;
    }
    let effective = strip_trailing_inline_comments(prefix_tokens);
    let Some(last) = effective.last() else {
        return false;
    };
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    if contains_semicolon(&inner) || starts_with_lua_block_keyword(&inner) {
        return false;
    }
    if ends_with_sigil_directive(effective) {
        return false;
    }

    match last {
        TokenTree::Punct(p) if matches!(p.as_char(), '=' | ',' | '#') => return true,
        TokenTree::Ident(id) if matches!(id.to_string().as_str(), "return" | "or" | "and") => {
            return true;
        }
        _ => {}
    }

    is_lua_callable_table_call(effective, group, after_tokens)
}

impl LuaGroupRole {
    const fn has_comma_items(self) -> bool {
        matches!(
            self,
            Self::CallArguments | Self::FunctionParameters | Self::TableConstructor
        )
    }
}

fn classify_group_role(
    tokens: &[TokenTree],
    pos: usize,
    group: &Group,
    annotation: TokenAnnotation,
    inner: &[TokenTree],
) -> LuaGroupRole {
    match group.delimiter() {
        Delimiter::None | Delimiter::Bracket => LuaGroupRole::Other,
        Delimiter::Brace => {
            if !contains_semicolon(inner) && !starts_with_lua_block_keyword(inner) {
                LuaGroupRole::TableConstructor
            } else {
                LuaGroupRole::Other
            }
        }
        Delimiter::Parenthesis => {
            if is_lua_function_parameter_group(tokens, pos) {
                LuaGroupRole::FunctionParameters
            } else if annotation == TokenAnnotation::CallOpen {
                LuaGroupRole::CallArguments
            } else {
                LuaGroupRole::Other
            }
        }
    }
}

/// Recognize Lua function parameter lists:
/// - `function(a, b)`
/// - `function f(a, b)` / `local function f(a, b)`
/// - `function M.f(a, b)` / `function M.a.b(a, b)`
/// - `function M:f(a, b)` / `function M.a:f(a, b)`
fn is_lua_function_parameter_group(tokens: &[TokenTree], pos: usize) -> bool {
    if pos == 0 {
        return false;
    }
    if is_ident(&tokens[pos - 1], "function") {
        return true;
    }
    let Some(mut cursor) = consume_ident_or_name_interp_backwards(tokens, pos) else {
        return false;
    };
    while cursor >= 2 {
        let sep = &tokens[cursor - 1];
        if !matches!(sep, TokenTree::Punct(p) if matches!(p.as_char(), '.' | ':')) {
            break;
        }
        let Some(prev) = consume_ident_or_name_interp_backwards(tokens, cursor - 1) else {
            return false;
        };
        cursor = prev;
    }
    cursor > 0 && is_ident(&tokens[cursor - 1], "function")
}

fn is_single_empty_lua_table(inner: &[TokenTree]) -> bool {
    matches!(
        inner,
        [TokenTree::Group(table)]
            if table.delimiter() == Delimiter::Brace && table.stream().is_empty()
    )
}

fn is_single_huggable_lua_table(inner: &[TokenTree]) -> bool {
    let [TokenTree::Group(table)] = inner else {
        return false;
    };
    if table.delimiter() != Delimiter::Brace {
        return false;
    }
    let table_inner: Vec<TokenTree> = table.stream().into_iter().collect();
    !table_inner.is_empty()
        && !contains_explicit_soft_break(&table_inner)
        && !contains_semicolon(&table_inner)
        && !starts_with_lua_block_keyword(&table_inner)
        && !has_blank_line_or_multiline_inline_meta(&table_inner)
}

fn is_lua_callable_table_call(
    effective: &[TokenTree],
    group: &Group,
    after_tokens: &[TokenTree],
) -> bool {
    let Some(chain_start) = walk_lua_callable_chain_backwards(effective, effective.len()) else {
        return false;
    };

    // Never treat `function ...(...) { ... }` as a table call.
    if chain_start > 0 && is_ident(&effective[chain_start - 1], "function") {
        return false;
    }

    // Inside an `if`/`elseif`/`while`/`for` header before its expected block
    // opener (`then` for `if`/`elseif`, `do` for `for`/`while`), only treat
    // `callee { ... }` as a table literal when that exact opener follows on
    // the same statement without crossing a statement or branch boundary.
    if let Some(TokenTree::Ident(id)) = effective.first() {
        let expected_opener = match id.to_string().as_str() {
            "if" | "elseif" => Some("then"),
            "for" | "while" => Some("do"),
            _ => None,
        };
        if let Some(opener) = expected_opener {
            return after_has_expected_block_opener(group, after_tokens, opener);
        }
    }

    if chain_start == 0 {
        return true;
    }

    match &effective[chain_start - 1] {
        TokenTree::Punct(p) => matches!(
            p.as_char(),
            '=' | ',' | '#' | '+' | '-' | '*' | '/' | '%' | '^' | '<' | '>' | '~' | '&' | '|' | '.'
        ),
        TokenTree::Ident(id) => matches!(id.to_string().as_str(), "return" | "or" | "and" | "not"),
        _ => false,
    }
}

fn ends_with_line_continuation(tokens: &[TokenTree]) -> bool {
    let n = tokens.len();
    if n >= 2
        && matches!(&tokens[n - 2], TokenTree::Punct(p) if p.as_char() == '$')
        && matches!(&tokens[n - 1], TokenTree::Punct(p) if p.as_char() == '+')
    {
        return true;
    }
    match tokens.last() {
        Some(TokenTree::Ident(id)) => matches!(id.to_string().as_str(), "and" | "or"),
        Some(TokenTree::Punct(p)) => matches!(
            p.as_char(),
            '+' | '-' | '*' | '/' | '%' | '^' | '<' | '>' | '=' | '~' | '&' | '|' | '.'
        ),
        _ => false,
    }
}

fn after_has_expected_block_opener(
    group: &Group,
    after_tokens: &[TokenTree],
    expected_opener: &str,
) -> bool {
    let forbidden_opener = if expected_opener == "then" {
        "do"
    } else {
        "then"
    };
    let mut prev_end_line = group.span().end().line;

    for (index, token) in after_tokens.iter().enumerate() {
        if token.span().start().line > prev_end_line
            && !ends_with_line_continuation(&after_tokens[..index])
        {
            return false;
        }
        if is_semicolon(token) {
            return false;
        }
        if let TokenTree::Ident(id) = token {
            let s = id.to_string();
            if s == expected_opener {
                return true;
            }
            if s == forbidden_opener || LUA_STMT_BOUNDARY_KEYWORDS.contains(&s.as_str()) {
                return false;
            }
        }
        prev_end_line = token.span().end().line;
    }
    false
}

/// Walk backwards across a Lua callee expression (`foo`, `M.foo`, `obj:method`,
/// `M.foo(x)`, `handlers[k]`, `$T(mod).foo`, `$N(fn)`) ending at `end`,
/// returning its start index.
fn walk_lua_callable_chain_backwards(tokens: &[TokenTree], end: usize) -> Option<usize> {
    let mut cursor = end;
    let mut progressed = false;

    loop {
        if cursor == 0 {
            return progressed.then_some(0);
        }
        match &tokens[cursor - 1] {
            TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis => {
                if let Some(interp_start) = consume_lua_callable_interp_backwards(tokens, cursor) {
                    cursor = interp_start;
                    progressed = true;
                    if cursor >= 1
                        && matches!(
                            &tokens[cursor - 1],
                            TokenTree::Punct(p) if matches!(p.as_char(), '.' | ':')
                        )
                    {
                        cursor -= 1;
                        continue;
                    }
                    return Some(cursor);
                }
                // Ordinary call suffix `(...)` — must be attached to a callee.
                cursor -= 1;
                progressed = true;
                continue;
            }
            TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket => {
                cursor -= 1;
                progressed = true;
                continue;
            }
            TokenTree::Ident(id) => {
                let s = id.to_string();
                if LUA_NON_CALLABLE_KEYWORDS.contains(&s.as_str()) {
                    return None;
                }
                cursor -= 1;
                progressed = true;
                if cursor >= 1
                    && matches!(
                        &tokens[cursor - 1],
                        TokenTree::Punct(p) if matches!(p.as_char(), '.' | ':')
                    )
                {
                    cursor -= 1;
                    continue;
                }
                return Some(cursor);
            }
            _ => return None,
        }
    }
}

fn consume_lua_callable_interp_backwards(tokens: &[TokenTree], end: usize) -> Option<usize> {
    if end >= 3
        && matches!(
            &tokens[end - 1],
            TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis
        )
        && matches!(
            &tokens[end - 2],
            TokenTree::Ident(id) if matches!(id.to_string().as_str(), "N" | "T" | "L")
        )
        && matches!(&tokens[end - 3], TokenTree::Punct(p) if p.as_char() == '$')
    {
        Some(end - 3)
    } else {
        None
    }
}

fn starts_with_lua_block_keyword(inner: &[TokenTree]) -> bool {
    matches!(
        inner.first(),
        Some(TokenTree::Ident(id)) if LUA_BLOCK_START_KEYWORDS.contains(&id.to_string().as_str())
    )
}

fn is_goto_label_at(tokens: &[TokenTree], start: usize) -> bool {
    if !is_double_colon_at(tokens, start) {
        return false;
    }
    let Some(after_name) = consume_ident_or_name_interp(tokens, start + 2) else {
        return false;
    };
    is_double_colon_at(tokens, after_name)
}

fn is_goto_label_close_first_colon(tokens: &[TokenTree], pos: usize) -> bool {
    if !is_double_colon_at(tokens, pos) {
        return false;
    }
    let Some(name_start) = consume_ident_or_name_interp_backwards(tokens, pos) else {
        return false;
    };
    name_start >= 2 && is_double_colon_at(tokens, name_start - 2)
}

fn is_concat_first_dot(tokens: &[TokenTree], pos: usize) -> bool {
    if is_ellipsis_start(tokens, pos) {
        return false;
    }
    let prev_is_joint_dot = pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Punct(prev) if prev.as_char() == '.' && prev.spacing() == Spacing::Joint
        );
    if prev_is_joint_dot {
        return false;
    }
    matches!(
        (tokens.get(pos), tokens.get(pos + 1)),
        (Some(TokenTree::Punct(p1)), Some(TokenTree::Punct(p2)))
            if p1.as_char() == '.' && p1.spacing() == Spacing::Joint && p2.as_char() == '.'
    )
}

fn is_concat_second_dot(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0 && is_concat_first_dot(tokens, pos - 1)
}

fn is_lua_binary_tilde(tokens: &[TokenTree], pos: usize) -> bool {
    if pos == 0 {
        return false;
    }
    match &tokens[pos - 1] {
        TokenTree::Literal(_) => true,
        TokenTree::Group(g) => matches!(
            g.delimiter(),
            Delimiter::Parenthesis | Delimiter::Bracket | Delimiter::Brace
        ),
        TokenTree::Ident(id) => !LUA_PREFIX_OP_KEYWORDS.contains(&id.to_string().as_str()),
        TokenTree::Punct(_) => pos >= 3 && is_ellipsis_start(tokens, pos - 3),
    }
}

fn is_lua_unary_minus_keyword(token: &TokenTree) -> bool {
    matches!(
        token,
        TokenTree::Ident(id)
            if matches!(
                id.to_string().as_str(),
                "and" | "or" | "not" | "elseif" | "then" | "repeat"
            )
    )
}

fn find_top_level_equals(tokens: &[TokenTree]) -> Option<usize> {
    (0..tokens.len()).find(|&index| is_single_equals(tokens, index))
}

fn has_top_level_code_or_literal_interp(tokens: &[TokenTree]) -> bool {
    tokens.windows(3).any(|window| {
        matches!(&window[0], TokenTree::Punct(p) if p.as_char() == '$')
            && (is_ident(&window[1], "L") || is_ident(&window[1], "C"))
            && matches!(&window[2], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
    })
}

fn rhs_has_forced_break_group(tokens: &[TokenTree]) -> bool {
    for (index, token) in tokens.iter().enumerate() {
        if starts_inline_comment(tokens, index) {
            return true;
        }
        if let TokenTree::Group(group) = token {
            let inner: Vec<TokenTree> = group.stream().into_iter().collect();
            if group.delimiter() == Delimiter::Brace {
                let effective = strip_trailing_inline_comments(&inner);
                if effective.last().is_some_and(is_comma)
                    || brace_contains_trailing_for_loop(effective)
                {
                    return true;
                }
            }
            if rhs_has_forced_break_group(&inner) {
                return true;
            }
        }
    }
    false
}

fn brace_contains_trailing_for_loop(tokens: &[TokenTree]) -> bool {
    tokens.windows(3).any(|window| {
        matches!(&window[0], TokenTree::Punct(p) if p.as_char() == '$')
            && is_ident(&window[1], "for")
            && matches!(
                &window[2],
                TokenTree::Group(header)
                    if header.delimiter() == Delimiter::Parenthesis
                        && header
                            .stream()
                            .into_iter()
                            .any(|token| is_ident(&token, "trailing"))
            )
    })
}

fn has_top_level_lua_binary_op(tokens: &[TokenTree]) -> bool {
    let mut index = 0;
    while index < tokens.len() {
        // Skip `$` interpolation markers so Rust expressions inside `$N(...)`
        // or `$T(...)` are never misread as Lua operators.
        if matches!(&tokens[index], TokenTree::Punct(p) if p.as_char() == '$') {
            index += 2;
            if matches!(tokens.get(index), Some(TokenTree::Group(_))) {
                index += 1;
            }
            continue;
        }
        match &tokens[index] {
            TokenTree::Ident(id) if matches!(id.to_string().as_str(), "and" | "or") => {
                return true;
            }
            TokenTree::Punct(p) => match p.as_char() {
                '+' | '*' | '/' | '%' | '^' | '<' | '>' | '=' | '&' | '|' => return true,
                '-' | '~' => {
                    let is_leading_unary = index == 0
                        || matches!(
                            &tokens[index - 1],
                            TokenTree::Ident(id)
                                if LUA_PREFIX_OP_KEYWORDS.contains(&id.to_string().as_str())
                        )
                        || matches!(
                            &tokens[index - 1],
                            TokenTree::Punct(prev) if matches!(prev.as_char(), '#' | '-' | '~')
                        );
                    if !is_leading_unary {
                        return true;
                    }
                }
                '.' if is_concat_first_dot(tokens, index) => return true,
                _ => {}
            },
            _ => {}
        }
        index += 1;
    }
    false
}
