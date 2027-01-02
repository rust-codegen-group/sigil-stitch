//! Shell-owned delimiter, array-literal, command-chain, parameter-expansion,
//! redirection, brace-classification, and spacing policy for
//! `sigil_quote!(Bash { ... })` and `sigil_quote!(Zsh { ... })`.
//!
//! Operates strictly on proc-macro token trees so Bash/Zsh grammar rules
//! (space-separated arrays with zero commas, width-aware `|`/`|&`/`&&`/`||`
//! command chains, tight FD redirections `2>&1`/`2>/dev/null`/`>>file`/
//! `<<<$S(...)`, tight `+=` assignments, associative array `[k]=v` brackets vs
//! padded `[ ... ]` / `[[ ... ]]` test brackets, compact `${...}` parameter
//! expansions including Zsh flags `${(L)var}` / `${(j:,:)arr}`, POSIX
//! `foo() { ... }` functions, `case` `;;` terminators, and aligned deferred
//! inline `$comment(...)` suffixes) stay target-owned without leaking shell
//! syntax into the shared renderer or generic macro walker.

use proc_macro2::{Delimiter, Group, Spacing, TokenTree};

use super::annotate::TokenAnnotation;
use super::brace_classifier::{BraceKind, has_statement_marker, should_be_block_or_multiline};
use super::lang::MacroLang;
use super::recovery::combine;
use super::rust_interpolation::parse_string_expr;
use super::spacing::{LineSuffixPlan, MacroSpacingPolicy};
use super::util::{
    consume_ident_or_name_interp_backwards, contains_explicit_soft_break,
    ends_with_sigil_directive, group_has_explicit_newline, has_blank_line_or_multiline_inline_meta,
    is_ident, is_semicolon, is_spans_adjacent, push_trailing_inline_comments_with_plan,
    skip_inline_comments, starts_inline_comment, strip_trailing_inline_comments,
};
use crate::ir::{
    FormattedCode, LayoutForceBreak, LayoutPlan, LineSuffixBreakPolicy, LineSuffixWidthMode,
    NoArgMarker, QuoteArg,
};

/// Shell dialect handled by [`ShellContext`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ShellDialect {
    Bash,
    Zsh,
}

impl ShellDialect {
    fn from_lang(lang: MacroLang) -> Self {
        match lang {
            MacroLang::Zsh => Self::Zsh,
            _ => Self::Bash,
        }
    }
}

/// Active Bash/Zsh syntactic context threaded through `MacroSpacingPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ShellContext {
    dialect: ShellDialect,
    role: ShellGroupRole,
    layout: bool,
    in_control_header: bool,
}

/// Syntactic role of a Bash/Zsh delimited token region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShellGroupRole {
    Statement,
    ArrayLiteral,
    ParamExpansion,
    ArithmeticOuter,
    Arithmetic,
    TestBracket,
    CommandSubst,
    Subshell,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChainOperator {
    Pipe,
    PipeStderr,
    And,
    Or,
}

impl ChainOperator {
    const fn token_len(self) -> usize {
        match self {
            Self::Pipe => 1,
            Self::PipeStderr | Self::And | Self::Or => 2,
        }
    }

    const fn rendered_suffix(self) -> &'static str {
        match self {
            Self::Pipe => " |",
            Self::PipeStderr => " |&",
            Self::And => " &&",
            Self::Or => " ||",
        }
    }
}

struct ChainSegment<'a> {
    tokens: &'a [TokenTree],
    trailing_op: Option<ChainOperator>,
    post_op_comments: &'a [TokenTree],
}

const SHELL_CONTROL_HEADER_KEYWORDS: &[&str] = &[
    "if", "elif", "else", "for", "while", "until", "select", "case", "function", "coproc", "time",
];

impl ShellContext {
    pub(super) const fn statement(dialect: ShellDialect) -> Self {
        Self {
            dialect,
            role: ShellGroupRole::Statement,
            layout: false,
            in_control_header: false,
        }
    }

    pub(super) const fn control_header(dialect: ShellDialect) -> Self {
        Self {
            dialect,
            role: ShellGroupRole::Statement,
            layout: false,
            in_control_header: true,
        }
    }

    pub(super) const fn with_layout(mut self) -> Self {
        self.layout = true;
        self
    }

    pub(super) const fn is_array_layout(self) -> bool {
        self.layout && matches!(self.role, ShellGroupRole::ArrayLiteral)
    }

    pub(super) const fn inline_comment_suffix(self) -> LineSuffixPlan {
        LineSuffixPlan {
            leading_ws: " ",
            width_mode: LineSuffixWidthMode::IgnoreWidth,
            break_policy: if self.layout {
                LineSuffixBreakPolicy::BreakParent
            } else {
                LineSuffixBreakPolicy::KeepParent
            },
            alignable: true,
        }
    }

    pub(super) fn pads_test_bracket(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
    ) -> bool {
        if matches!(
            self.role,
            ShellGroupRole::ArrayLiteral
                | ShellGroupRole::ParamExpansion
                | ShellGroupRole::ArithmeticOuter
                | ShellGroupRole::Arithmetic
        ) {
            return false;
        }
        // Preserve separating spaces inside `$( (x=1) )` and `( (cmd) )` so a
        // nested subshell does not collapse into `$((...))` / `((...))` arithmetic.
        if group.delimiter() == Delimiter::Parenthesis {
            if pos > 0
                && is_shell_array_assignment_equals(tokens, pos - 1)
                && is_spans_adjacent(&tokens[pos - 1], &tokens[pos])
            {
                return false;
            }
            let inner: Vec<TokenTree> = group.stream().into_iter().collect();
            return inner.len() == 1
                && matches!(&inner[0], TokenTree::Group(ig) if ig.delimiter() == Delimiter::Parenthesis)
                && !is_double_paren_arithmetic_outer(tokens, pos, &inner);
        }
        if group.delimiter() != Delimiter::Bracket || annotation == TokenAnnotation::CallOpen {
            return false;
        }
        if is_associative_key_bracket(tokens, pos) {
            return false;
        }
        let inner: Vec<TokenTree> = group.stream().into_iter().collect();
        let is_double_bracket_outer = inner.len() == 1
            && matches!(&inner[0], TokenTree::Group(ig) if ig.delimiter() == Delimiter::Bracket);
        !is_double_bracket_outer
    }

    pub(super) fn enter_group(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
        inner: &[TokenTree],
    ) -> Self {
        let role = if self.role == ShellGroupRole::ParamExpansion {
            ShellGroupRole::ParamExpansion
        } else if (self.role == ShellGroupRole::ArithmeticOuter
            && group.delimiter() == Delimiter::Parenthesis)
            || self.role == ShellGroupRole::Arithmetic
        {
            ShellGroupRole::Arithmetic
        } else {
            match group.delimiter() {
                Delimiter::Brace => {
                    if is_param_expansion_brace_at(tokens, pos) {
                        ShellGroupRole::ParamExpansion
                    } else {
                        ShellGroupRole::Other
                    }
                }
                Delimiter::Bracket => {
                    if self.role == ShellGroupRole::ArrayLiteral
                        || annotation == TokenAnnotation::CallOpen
                        || is_associative_key_bracket(tokens, pos)
                    {
                        ShellGroupRole::Other
                    } else {
                        ShellGroupRole::TestBracket
                    }
                }
                Delimiter::Parenthesis => {
                    if matches!(
                        self.role,
                        ShellGroupRole::Statement
                            | ShellGroupRole::CommandSubst
                            | ShellGroupRole::Subshell
                    ) && pos > 0
                        && is_shell_array_assignment_equals(tokens, pos - 1)
                        && is_spans_adjacent(&tokens[pos - 1], &tokens[pos])
                    {
                        ShellGroupRole::ArrayLiteral
                    } else if is_double_paren_arithmetic_outer(tokens, pos, inner) {
                        ShellGroupRole::ArithmeticOuter
                    } else if is_command_subst_at(tokens, pos) {
                        ShellGroupRole::CommandSubst
                    } else if annotation == TokenAnnotation::CallOpen {
                        ShellGroupRole::Other
                    } else {
                        ShellGroupRole::Subshell
                    }
                }
                Delimiter::None => ShellGroupRole::Other,
            }
        };

        Self {
            dialect: self.dialect,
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

        match self.role {
            ShellGroupRole::ParamExpansion => {
                let prev_adj = pos > 0 && is_spans_adjacent(&tokens[pos - 1], &tokens[pos]);
                let next_adj = pos + 1 < tokens.len()
                    && is_spans_adjacent(&tokens[pos], &tokens[pos + 1])
                    && !is_line_continuation_at(tokens, pos + 1);
                if ch == '!' && prev_adj && !next_adj && annotation == TokenAnnotation::MacroBang {
                    return annotation;
                }
                return match (prev_adj, next_adj) {
                    (true, true) => TokenAnnotation::AssignAdjacent,
                    (true, false) => TokenAnnotation::TightBefore,
                    (false, true) => TokenAnnotation::PrefixOp,
                    (false, false) => TokenAnnotation::Normal,
                };
            }
            ShellGroupRole::Arithmetic | ShellGroupRole::ArithmeticOuter => {
                if (ch == '=' && annotation == TokenAnnotation::AssignAdjacent)
                    || (ch == '/' && annotation == TokenAnnotation::SlashSep)
                {
                    return TokenAnnotation::Normal;
                }
                return annotation;
            }
            ShellGroupRole::TestBracket => {
                // Keep a space after `=~` regex match inside `[[ ... ]]` (`[[ $a =~ foo ]]`)
                // while leaving standalone `~` (`~/dir`, `~user`) tight.
                if ch == '~'
                    && pos > 0
                    && matches!(
                        &tokens[pos - 1],
                        TokenTree::Punct(prev)
                            if prev.as_char() == '=' && prev.spacing() == Spacing::Joint
                    )
                {
                    return TokenAnnotation::SpacedBinaryPunct;
                }
                return annotation;
            }
            ShellGroupRole::Other
                if ch == ','
                    && pos > 0
                    && pos + 1 < tokens.len()
                    && is_spans_adjacent(&tokens[pos - 1], &tokens[pos])
                    && is_spans_adjacent(&tokens[pos], &tokens[pos + 1]) =>
            {
                return TokenAnnotation::AssignAdjacent;
            }
            _ => {}
        }

        // Keep a separating space before inline shell `case` terminators (`echo ok ;;`, `;&`, `;;&`, Zsh `;|`).
        if ch == ';'
            && p.spacing() == Spacing::Joint
            && matches!(
                tokens.get(pos + 1),
                Some(TokenTree::Punct(next)) if matches!(next.as_char(), ';' | '&' | '|')
            )
            && !(pos > 0
                && matches!(
                    &tokens[pos - 1],
                    TokenTree::Punct(prev) if prev.as_char() == ';' && prev.spacing() == Spacing::Joint
                ))
        {
            return TokenAnnotation::PrefixOp;
        }

        // Tight `+=` shell assignment (`ARR+=(x)`, `VAR+=foo`, `arr[0]+=x`, `[k]+=v`).
        if ch == '+' && is_shell_plus_equals_plus(tokens, pos) {
            return TokenAnnotation::TightBefore;
        }
        if ch == '=' && is_shell_plus_equals_eq(tokens, pos) {
            return TokenAnnotation::AssignAdjacent;
        }

        // Keep `|&` spaced before the downstream command (`cmd1 |& cmd2`).
        if ch == '&'
            && annotation == TokenAnnotation::PrefixOp
            && pos > 0
            && matches!(
                &tokens[pos - 1],
                TokenTree::Punct(prev) if prev.as_char() == '|' && prev.spacing() == Spacing::Joint
            )
        {
            return TokenAnnotation::Normal;
        }

        // Keep FD-closing `>&-` / `<&-` spaced before a following token (`exec 3>&- 4>&-`,
        // `cmd 2>&- arg`, `exec 3<&- 4<&-`).
        if ch == '-'
            && annotation == TokenAnnotation::PrefixOp
            && pos >= 2
            && matches!(
                &tokens[pos - 1],
                TokenTree::Punct(prev) if prev.as_char() == '&' && prev.spacing() == Spacing::Joint
            )
            && matches!(
                &tokens[pos - 2],
                TokenTree::Punct(prev2)
                    if matches!(prev2.as_char(), '>' | '<') && prev2.spacing() == Spacing::Joint
            )
            && !(pos + 1 < tokens.len() && is_spans_adjacent(&tokens[pos], &tokens[pos + 1]))
        {
            return TokenAnnotation::Normal;
        }

        // Keep noclobber redirection target tight (`2>|file.txt`, `>|file.txt`).
        if self.role != ShellGroupRole::ArrayLiteral
            && ch == '|'
            && p.spacing() == Spacing::Alone
            && pos > 0
            && matches!(
                &tokens[pos - 1],
                TokenTree::Punct(prev) if prev.as_char() == '>' && prev.spacing() == Spacing::Joint
            )
            && pos + 1 < tokens.len()
            && is_spans_adjacent(&tokens[pos], &tokens[pos + 1])
            && !is_line_continuation_at(tokens, pos + 1)
        {
            return TokenAnnotation::PrefixOp;
        }

        // File-descriptor and target-adjacent shell redirections (`2>&1`,
        // `2>/dev/null`, `1>&2`, `>&2`, `&>/dev/null`, `>>file`, `<<<"hi"`,
        // `<input.txt`, `<(cmd)`, `>(cmd)`), excluding array literals.
        if self.role != ShellGroupRole::ArrayLiteral
            && matches!(ch, '>' | '<')
            && !is_non_redirect_angle(tokens, pos, p)
        {
            let prev_is_fd = pos > 0
                && !prev_is_joint_redirect_op(tokens, pos)
                && is_shell_fd_literal(&tokens[pos - 1])
                && is_spans_adjacent(&tokens[pos - 1], &tokens[pos]);
            let next_is_adj_target = p.spacing() == Spacing::Alone
                && pos + 1 < tokens.len()
                && is_spans_adjacent(&tokens[pos], &tokens[pos + 1])
                && !is_line_continuation_at(tokens, pos + 1);
            return match (prev_is_fd, next_is_adj_target) {
                (true, true) => TokenAnnotation::AssignAdjacent,
                (true, false) => TokenAnnotation::TightBefore,
                (false, true) => TokenAnnotation::PrefixOp,
                (false, false) => annotation,
            };
        }

        annotation
    }
}

/// Format a top-level shell pipeline (`|`, `|&`) or logical (`&&`, `||`) command
/// chain (at statement root or inside an `if`/`elif`/`while`/`until` header) so
/// overflowing chains wrap onto `+1x`-indented continuation lines matching `shfmt`.
pub(super) fn format_special(
    tokens: &[TokenTree],
    context: ShellContext,
    mut format_fragment: impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> Option<syn::Result<FormattedCode>> {
    if context.role != ShellGroupRole::Statement || context.layout || tokens.len() < 3 {
        return None;
    }

    let effective = strip_trailing_inline_comments(tokens);
    let trailing_comment_start = effective.len();
    if effective.len() < 3 || contains_explicit_soft_break(effective) {
        return None;
    }

    let (leading_kw, chain_start, chain_end, trailing_header) = if context.in_control_header {
        let (kw, start) = match effective.first() {
            Some(TokenTree::Ident(id)) => match id.to_string().as_str() {
                "if" => (Some("if "), 1),
                "while" => (Some("while "), 1),
                "until" => (Some("until "), 1),
                "for" | "select" | "case" | "function" | "else" => return None,
                _ => (None, 0),
            },
            _ => (None, 0),
        };
        let (body_end, suffix) = split_control_header_suffix(effective, start);
        (kw, start, body_end, suffix)
    } else {
        (None, 0, effective.len(), None)
    };

    let chain_tokens = &effective[chain_start..chain_end];
    if chain_tokens.len() < 3 || has_unwrappable_chain_token(chain_tokens) {
        return None;
    }

    let segments = split_command_chain(chain_tokens)?;

    Some({
        let mut errors = None;
        let mut out = FormattedCode::new();
        if let Some(kw) = leading_kw {
            out.format_mut().push_str(kw);
        }

        let segment_context = ShellContext {
            dialect: context.dialect,
            role: ShellGroupRole::Statement,
            layout: true,
            in_control_header: false,
        };
        let segment_policy = MacroSpacingPolicy::Shell(segment_context);
        let inline_plan = segment_context.inline_comment_suffix();

        let mut chain_code = FormattedCode::new();
        for (index, segment) in segments.iter().enumerate() {
            if index > 0 {
                chain_code.push_marker(NoArgMarker::SoftBreak);
            }
            let seg_body = strip_trailing_inline_comments(segment.tokens);
            let comment_start = seg_body.len();
            match format_fragment(seg_body, segment_policy) {
                Ok(fragment) => chain_code.append(fragment),
                Err(error) => combine(&mut errors, error),
            }
            if let Some(op) = segment.trailing_op {
                chain_code.format_mut().push_str(op.rendered_suffix());
            }
            if comment_start < segment.tokens.len() {
                push_trailing_inline_comments_with_plan(
                    segment.tokens,
                    comment_start,
                    inline_plan,
                    &mut chain_code,
                    &mut errors,
                );
            }
            if !segment.post_op_comments.is_empty() {
                push_trailing_inline_comments_with_plan(
                    segment.post_op_comments,
                    0,
                    inline_plan,
                    &mut chain_code,
                    &mut errors,
                );
            }
        }
        out.push_layout(chain_code, LayoutPlan::ShellCommandChain);

        if let Some(suffix) = trailing_header {
            out.format_mut().push_str(suffix);
        }
        push_trailing_inline_comments_with_plan(
            tokens,
            trailing_comment_start,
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

/// Format a structured shell array literal `(...)` (`ITEMS=(a b c)`,
/// `local -a ITEMS=(...)`, `declare -A MAP=([k]=v ...)`, `ARR+=(...)`,
/// `ITEMS=($for(...; separator = " ") { ... })`) into `LayoutPlan::ShellArray`.
pub(super) fn format_special_group(
    context: ShellContext,
    group: &Group,
    inner: &[TokenTree],
    mut format_fragment: impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> Option<syn::Result<QuoteArg>> {
    if context.role != ShellGroupRole::ArrayLiteral
        || group.delimiter() != Delimiter::Parenthesis
        || inner.is_empty()
        || contains_explicit_soft_break(inner)
    {
        return None;
    }

    let has_newline = group_has_explicit_newline(group, inner);
    let item_policy = MacroSpacingPolicy::Shell(context).with_layout();

    // Single `$for(...; separator = " ") { ... }` loop (inline or multiline).
    if is_single_space_for_loop(inner) {
        let force_break = if has_newline {
            LayoutForceBreak::Forced
        } else {
            LayoutForceBreak::Automatic
        };
        return Some(
            format_fragment(inner, item_policy).map(|code| QuoteArg::Layout {
                code: Box::new(code),
                spec: LayoutPlan::ShellArray { force_break },
            }),
        );
    }

    if has_newline && has_blank_line_or_multiline_inline_meta(inner) {
        return None;
    }

    let element_slices = if has_newline {
        split_array_lines(inner)
    } else {
        split_array_words(inner)
    };
    if element_slices.is_empty() {
        return None;
    }

    let force_break = if has_newline
        || element_slices
            .iter()
            .any(|s| is_standalone_comment_slice(s))
    {
        LayoutForceBreak::Forced
    } else {
        LayoutForceBreak::Automatic
    };

    Some({
        let mut errors = None;
        let mut code = FormattedCode::new();
        for (index, element) in element_slices.into_iter().enumerate() {
            if index > 0 {
                code.push_marker(NoArgMarker::SoftBreak);
            }
            if is_standalone_comment_slice(element) {
                if let TokenTree::Group(comment_group) = &element[2] {
                    match parse_string_expr(
                        comment_group.stream(),
                        "$comment",
                        comment_group.span(),
                    ) {
                        Ok(value) => code.push_argument(QuoteArg::Comment(value)),
                        Err(error) => combine(&mut errors, error),
                    }
                }
                continue;
            }
            match format_fragment(element, item_policy) {
                Ok(fragment) => code.append(fragment),
                Err(error) => combine(&mut errors, error),
            }
        }
        match errors {
            Some(error) => Err(error),
            None => Ok(QuoteArg::Layout {
                code: Box::new(code),
                spec: LayoutPlan::ShellArray { force_break },
            }),
        }
    })
}

/// Classify a statement-level `{ ... }` brace group in Bash or Zsh.
pub(super) fn classify_shell_brace(
    prefix_tokens: &[TokenTree],
    group: &Group,
    _after_tokens: &[TokenTree],
    lang: MacroLang,
) -> BraceKind {
    if is_shell_param_expansion_brace(prefix_tokens, group) {
        return BraceKind::Literal;
    }
    if ends_with_sigil_directive(prefix_tokens) {
        return BraceKind::Literal;
    }
    let effective = strip_trailing_inline_comments(prefix_tokens);
    if is_shell_control_flow_header(effective, lang) {
        return BraceKind::ControlFlow;
    }
    if has_statement_marker(group) || should_be_block_or_multiline(group) {
        return BraceKind::ControlFlow;
    }
    BraceKind::Literal
}

/// Return whether a `{ ... }` brace inside a shell `elif` branch header is a
/// literal shell token (`$${b:-}`, `file_{a,b}`, `{a,b}.txt`, `echo {a,b};`,
/// or `$if(...) { ... }`) rather than the branch's body block.
pub(super) fn is_shell_branch_header_literal_brace(
    prefix_tokens: &[TokenTree],
    group: &Group,
    after_tokens: &[TokenTree],
) -> bool {
    if is_shell_param_expansion_brace(prefix_tokens, group)
        || ends_with_sigil_directive(prefix_tokens)
    {
        return true;
    }
    if has_statement_marker(group) || should_be_block_or_multiline(group) {
        return false;
    }
    let group_start = group.span().start();
    let group_end = group.span().end();
    let adj_prev = prefix_tokens.last().is_some_and(|prev| {
        let end = prev.span().end();
        end.line == group_start.line && end.column == group_start.column
    });
    let adj_next = after_tokens.first().is_some_and(|next| {
        let start = next.span().start();
        group_end.line == start.line && group_end.column == start.column
    });
    if adj_prev || adj_next {
        return true;
    }
    // Standalone single-line brace expansion before `;` or `then` (e.g. `elif echo {a,b}; { ... }`).
    let preceded_by_header_end = prefix_tokens
        .last()
        .is_some_and(|prev| is_semicolon(prev) || is_ident(prev, "then"));
    !preceded_by_header_end
        && after_tokens.first().is_some_and(|next| {
            next.span().start().line == group_end.line
                && (is_semicolon(next) || is_ident(next, "then"))
        })
}

/// Return whether `prefix_tokens` immediately before `group` ends with an
/// adjacent literal `$$` (or even run of `$` tokens) introducing a shell
/// parameter expansion `${...}`.
pub(super) fn is_shell_param_expansion_brace(prefix_tokens: &[TokenTree], group: &Group) -> bool {
    if group.delimiter() != Delimiter::Brace || prefix_tokens.len() < 2 {
        return false;
    }
    let Some(last) = prefix_tokens.last() else {
        return false;
    };
    let last_end = last.span().end();
    let group_start = group.span().start();
    if last_end.line != group_start.line || last_end.column != group_start.column {
        return false;
    }
    let dollar_count = prefix_tokens
        .iter()
        .rev()
        .take_while(|tt| matches!(tt, TokenTree::Punct(p) if p.as_char() == '$'))
        .count();
    dollar_count >= 2 && dollar_count % 2 == 0
}

fn is_shell_function_name_tokens(tokens: &[TokenTree]) -> bool {
    if tokens.is_empty() {
        return false;
    }
    if tokens.len() == 1
        && let TokenTree::Ident(id) = &tokens[0]
        && SHELL_CONTROL_HEADER_KEYWORDS.contains(&id.to_string().as_str())
    {
        return false;
    }
    let mut pos = 0usize;
    let mut expect_segment = true;
    while pos < tokens.len() {
        if pos > 0 && !is_spans_adjacent(&tokens[pos - 1], &tokens[pos]) {
            return false;
        }
        if expect_segment {
            if matches!(&tokens[pos], TokenTree::Ident(_))
                || (pos > 0 && is_shell_fd_literal(&tokens[pos]))
            {
                pos += 1;
            } else if matches!(&tokens[pos], TokenTree::Punct(p) if p.as_char() == '$')
                && tokens.get(pos + 1).is_some_and(|t| is_ident(t, "N"))
                && matches!(
                    tokens.get(pos + 2),
                    Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
                )
            {
                pos += 3;
            } else {
                return false;
            }
            expect_segment = false;
        } else if matches!(&tokens[pos], TokenTree::Punct(p) if p.as_char() == '-') {
            pos += 1;
            expect_segment = true;
        } else {
            return false;
        }
    }
    !expect_segment
}

/// Return whether `tokens` (already stripped of trailing inline comments) is a
/// POSIX shell function header (`foo()`, `my-func()`, `$N(name)()`) or a Zsh
/// anonymous function header (`()`).
pub(super) fn is_shell_posix_function_header(tokens: &[TokenTree], lang: MacroLang) -> bool {
    let effective = strip_trailing_inline_comments(tokens);
    let Some((TokenTree::Group(paren), prefix)) = effective.split_last() else {
        return false;
    };
    if paren.delimiter() != Delimiter::Parenthesis || !paren.stream().is_empty() {
        return false;
    }
    if prefix.is_empty() {
        return ShellDialect::from_lang(lang) == ShellDialect::Zsh;
    }
    is_shell_function_name_tokens(prefix)
}

/// Return whether `prefix_tokens` opens a shell control-flow or function block.
pub(super) fn is_shell_control_flow_header(prefix_tokens: &[TokenTree], lang: MacroLang) -> bool {
    let effective = strip_trailing_inline_comments(prefix_tokens);
    if effective.is_empty() {
        return false;
    }
    if is_shell_posix_function_header(effective, lang) {
        return true;
    }
    if matches!(
        effective.first(),
        Some(TokenTree::Ident(id))
            if SHELL_CONTROL_HEADER_KEYWORDS.contains(&id.to_string().as_str())
    ) {
        return true;
    }
    matches!(
        effective.last(),
        Some(TokenTree::Ident(id)) if matches!(id.to_string().as_str(), "then" | "do" | "in")
    )
}

/// Return whether `tokens[pos]` is part of a shell `case` clause terminator
/// (`;;`, `;&`, `;;&`, or Zsh `;|`) so the statement parser collects it
/// verbatim instead of splitting on `;`.
pub(super) fn is_shell_case_terminator(tokens: &[TokenTree], pos: usize) -> bool {
    let Some(TokenTree::Punct(p)) = tokens.get(pos) else {
        return false;
    };
    if p.as_char() != ';' {
        return false;
    }
    // First `;` of `;;`, `;&`, `;;&`, or Zsh `;|`.
    if p.spacing() == Spacing::Joint
        && matches!(
            tokens.get(pos + 1),
            Some(TokenTree::Punct(next)) if matches!(next.as_char(), ';' | '&' | '|')
        )
    {
        return true;
    }
    // Second `;` of `;;` or `;;&`.
    pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Punct(prev) if prev.as_char() == ';' && prev.spacing() == Spacing::Joint
        )
}

fn is_param_expansion_brace_at(tokens: &[TokenTree], pos: usize) -> bool {
    if pos < 2 {
        return false;
    }
    let TokenTree::Group(group) = &tokens[pos] else {
        return false;
    };
    is_shell_param_expansion_brace(&tokens[..pos], group)
}

fn is_command_subst_at(tokens: &[TokenTree], pos: usize) -> bool {
    if pos < 2 || !is_spans_adjacent(&tokens[pos - 1], &tokens[pos]) {
        return false;
    }
    let dollar_count = tokens[..pos]
        .iter()
        .rev()
        .take_while(|tt| matches!(tt, TokenTree::Punct(p) if p.as_char() == '$'))
        .count();
    dollar_count >= 2 && dollar_count % 2 == 0
}

fn is_double_paren_arithmetic_outer(tokens: &[TokenTree], pos: usize, inner: &[TokenTree]) -> bool {
    if inner.len() != 1 {
        return false;
    }
    let TokenTree::Group(inner_group) = &inner[0] else {
        return false;
    };
    if inner_group.delimiter() != Delimiter::Parenthesis {
        return false;
    }
    // Exclude array literals (`ITEMS=((a))`) — handled before this check — and
    // require span adjacency so spaced nested subshells `( (cmd) )` and
    // `$( (x=1) )` stay subshells rather than arithmetic contexts.
    if let TokenTree::Group(outer) = &tokens[pos] {
        let outer_start = outer.span().start();
        let inner_start = inner_group.span().start();
        return outer_start.line == inner_start.line
            && inner_start.column == outer_start.column + 1;
    }
    false
}

fn is_associative_key_bracket(tokens: &[TokenTree], pos: usize) -> bool {
    let Some(next) = tokens.get(pos + 1) else {
        return false;
    };
    if !is_spans_adjacent(&tokens[pos], next) {
        return false;
    }
    match next {
        TokenTree::Punct(p) if p.as_char() == '=' => {
            !(p.spacing() == Spacing::Joint
                && matches!(
                    tokens.get(pos + 2),
                    Some(TokenTree::Punct(after)) if matches!(after.as_char(), '=' | '>')
                ))
        }
        TokenTree::Punct(p) if p.as_char() == '+' && p.spacing() == Spacing::Joint => matches!(
            tokens.get(pos + 2),
            Some(TokenTree::Punct(eq)) if eq.as_char() == '='
        ),
        _ => false,
    }
}

fn is_shell_plus_equals_plus(tokens: &[TokenTree], pos: usize) -> bool {
    if pos == 0 {
        return false;
    }
    let Some(TokenTree::Punct(p)) = tokens.get(pos) else {
        return false;
    };
    if p.as_char() != '+' || p.spacing() != Spacing::Joint {
        return false;
    }
    let Some(TokenTree::Punct(eq)) = tokens.get(pos + 1) else {
        return false;
    };
    if eq.as_char() != '=' {
        return false;
    }
    if eq.spacing() == Spacing::Joint
        && matches!(
            tokens.get(pos + 2),
            Some(TokenTree::Punct(after)) if matches!(after.as_char(), '=' | '>')
        )
    {
        return false;
    }
    is_shell_assignable_lhs(tokens, pos)
}

fn is_shell_plus_equals_eq(tokens: &[TokenTree], pos: usize) -> bool {
    pos >= 2 && is_shell_plus_equals_plus(tokens, pos - 1)
}

fn is_shell_assignable_lhs(tokens: &[TokenTree], op_pos: usize) -> bool {
    if op_pos == 0 || !is_spans_adjacent(&tokens[op_pos - 1], &tokens[op_pos]) {
        return false;
    }
    match &tokens[op_pos - 1] {
        TokenTree::Ident(_) | TokenTree::Literal(_) => true,
        TokenTree::Group(g) => {
            g.delimiter() == Delimiter::Bracket
                || consume_ident_or_name_interp_backwards(tokens, op_pos).is_some()
        }
        _ => false,
    }
}

fn is_shell_array_assignment_equals(tokens: &[TokenTree], eq_pos: usize) -> bool {
    if eq_pos == 0 {
        return false;
    }
    let Some(TokenTree::Punct(eq)) = tokens.get(eq_pos) else {
        return false;
    };
    if eq.as_char() != '=' {
        return false;
    }
    if eq.spacing() == Spacing::Joint
        && matches!(
            tokens.get(eq_pos + 1),
            Some(TokenTree::Punct(next)) if matches!(next.as_char(), '=' | '>')
        )
    {
        return false;
    }
    let lhs_end = if matches!(
        &tokens[eq_pos - 1],
        TokenTree::Punct(p) if p.as_char() == '+' && p.spacing() == Spacing::Joint
    ) {
        if eq_pos < 2 || !is_spans_adjacent(&tokens[eq_pos - 2], &tokens[eq_pos - 1]) {
            return false;
        }
        eq_pos - 1
    } else {
        if !is_spans_adjacent(&tokens[eq_pos - 1], &tokens[eq_pos]) {
            return false;
        }
        eq_pos
    };
    let Some(lhs_start) = consume_ident_or_name_interp_backwards(tokens, lhs_end) else {
        return false;
    };
    !(lhs_start > 0
        && matches!(
            &tokens[lhs_start - 1],
            TokenTree::Punct(p) if matches!(p.as_char(), '-' | '.' | '/')
        )
        && is_spans_adjacent(&tokens[lhs_start - 1], &tokens[lhs_start]))
}

fn is_shell_fd_literal(token: &TokenTree) -> bool {
    let TokenTree::Literal(lit) = token else {
        return false;
    };
    let text = lit.to_string();
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn prev_is_joint_redirect_op(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Punct(prev)
                if prev.spacing() == Spacing::Joint
                    && matches!(prev.as_char(), '>' | '<' | '&')
        )
}

fn is_non_redirect_angle(tokens: &[TokenTree], pos: usize, p: &proc_macro2::Punct) -> bool {
    if pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Punct(prev)
                if prev.spacing() == Spacing::Joint && matches!(prev.as_char(), '-' | '=')
        )
    {
        return true;
    }
    p.spacing() == Spacing::Joint
        && matches!(
            tokens.get(pos + 1),
            Some(TokenTree::Punct(next)) if next.as_char() == '='
        )
}

fn is_line_continuation_at(tokens: &[TokenTree], pos: usize) -> bool {
    matches!(tokens.get(pos), Some(TokenTree::Punct(p)) if p.as_char() == '$')
        && matches!(tokens.get(pos + 1), Some(TokenTree::Punct(p)) if p.as_char() == '+')
}

fn match_chain_operator(tokens: &[TokenTree], pos: usize) -> Option<ChainOperator> {
    let TokenTree::Punct(p) = tokens.get(pos)? else {
        return None;
    };
    let prev_is_joint_pipe_or_amp = pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Punct(prev)
                if prev.spacing() == Spacing::Joint
                    && matches!(prev.as_char(), '|' | '&' | '>' | '<' | ';')
        );
    if prev_is_joint_pipe_or_amp {
        return None;
    }
    match p.as_char() {
        '|' => match p.spacing() {
            Spacing::Alone => Some(ChainOperator::Pipe),
            Spacing::Joint => match tokens.get(pos + 1) {
                Some(TokenTree::Punct(next))
                    if next.as_char() == '|' && next.spacing() == Spacing::Alone =>
                {
                    Some(ChainOperator::Or)
                }
                Some(TokenTree::Punct(next))
                    if next.as_char() == '&' && next.spacing() == Spacing::Alone =>
                {
                    Some(ChainOperator::PipeStderr)
                }
                _ => None,
            },
        },
        '&' if p.spacing() == Spacing::Joint => match tokens.get(pos + 1) {
            Some(TokenTree::Punct(next))
                if next.as_char() == '&' && next.spacing() == Spacing::Alone =>
            {
                Some(ChainOperator::And)
            }
            _ => None,
        },
        _ => None,
    }
}

fn split_command_chain(tokens: &[TokenTree]) -> Option<Vec<ChainSegment<'_>>> {
    let mut segments = Vec::new();
    let mut seg_start = 0usize;
    let mut pos = 0usize;

    while pos < tokens.len() {
        if matches!(&tokens[pos], TokenTree::Punct(p) if p.as_char() == '$') {
            pos = advance_sigil_unit(tokens, pos);
            continue;
        }
        if let Some(op) = match_chain_operator(tokens, pos) {
            let op_end = pos + op.token_len();
            let next_seg_start = skip_inline_comments(tokens, op_end);
            if seg_start == pos
                || strip_trailing_inline_comments(&tokens[seg_start..pos]).is_empty()
            {
                return None;
            }
            segments.push(ChainSegment {
                tokens: &tokens[seg_start..pos],
                trailing_op: Some(op),
                post_op_comments: &tokens[op_end..next_seg_start],
            });
            seg_start = next_seg_start;
            pos = next_seg_start;
            continue;
        }
        pos += 1;
    }

    if segments.is_empty()
        || seg_start >= tokens.len()
        || strip_trailing_inline_comments(&tokens[seg_start..]).is_empty()
    {
        return None;
    }

    segments.push(ChainSegment {
        tokens: &tokens[seg_start..],
        trailing_op: None,
        post_op_comments: &[],
    });
    Some(segments)
}

fn split_control_header_suffix(
    tokens: &[TokenTree],
    start: usize,
) -> (usize, Option<&'static str>) {
    let len = tokens.len();
    if len >= start + 2 && is_semicolon(&tokens[len - 2]) {
        if is_ident(&tokens[len - 1], "then") {
            return (len - 2, Some("; then"));
        }
        if is_ident(&tokens[len - 1], "do") {
            return (len - 2, Some("; do"));
        }
    }
    if len > start && is_semicolon(&tokens[len - 1]) {
        return (len - 1, Some(";"));
    }
    (len, None)
}

fn has_unwrappable_chain_token(tokens: &[TokenTree]) -> bool {
    let mut pos = 0;
    while pos < tokens.len() {
        if matches!(&tokens[pos], TokenTree::Punct(p) if p.as_char() == '$') {
            if matches!(tokens.get(pos + 1), Some(TokenTree::Punct(p2)) if p2.as_char() == '$') {
                pos += 2;
                continue;
            }
            if tokens
                .get(pos + 1)
                .is_some_and(|t| is_ident(t, "L") || is_ident(t, "C"))
                && matches!(
                    tokens.get(pos + 2),
                    Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
                )
            {
                return true;
            }
            let next_pos = advance_sigil_unit(tokens, pos);
            // Bail out when a top-level `$if`/`$else_if`/`$else`/`$for` directive
            // carries a multiline `{ ... }` body so multiline meta blocks are never
            // spliced into `HangingContinuation`.
            if tokens
                .get(pos + 1)
                .is_some_and(|t| is_ident(t, "if") || is_ident(t, "for"))
                && tokens[pos..next_pos].iter().any(|tt| {
                    if let TokenTree::Group(g) = tt
                        && g.delimiter() == Delimiter::Brace
                    {
                        let inner: Vec<TokenTree> = g.stream().into_iter().collect();
                        group_has_explicit_newline(g, &inner)
                    } else {
                        false
                    }
                })
            {
                return true;
            }
            pos = next_pos;
            continue;
        }
        pos += 1;
    }
    false
}

fn is_single_space_for_loop(tokens: &[TokenTree]) -> bool {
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
            && matches!(&window[2], TokenTree::Literal(lit) if lit.to_string() == "\" \"")
    })
}

fn is_standalone_comment_slice(tokens: &[TokenTree]) -> bool {
    tokens.len() == 3 && starts_inline_comment(tokens, 0)
}

fn split_array_lines(inner: &[TokenTree]) -> Vec<&[TokenTree]> {
    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut prev_end_line: Option<usize> = None;

    for (index, token) in inner.iter().enumerate() {
        let start_line = token.span().start().line;
        if let Some(prev_line) = prev_end_line
            && start_line > prev_line
        {
            if index > start {
                lines.push(&inner[start..index]);
            }
            start = index;
        }
        prev_end_line = Some(token.span().end().line);
    }
    if start < inner.len() {
        lines.push(&inner[start..]);
    }
    lines
}

fn split_array_words(inner: &[TokenTree]) -> Vec<&[TokenTree]> {
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    let mut cursor = 0usize;

    while cursor < inner.len() {
        if starts_inline_comment(inner, cursor) {
            if let Some(last) = ranges.last_mut() {
                last.1 = cursor + 3;
            } else {
                ranges.push((cursor, cursor + 3));
            }
            cursor += 3;
            continue;
        }

        let word_start = cursor;
        cursor = advance_array_unit(inner, cursor);
        while cursor < inner.len()
            && !starts_inline_comment(inner, cursor)
            && is_spans_adjacent(&inner[cursor - 1], &inner[cursor])
        {
            cursor = advance_array_unit(inner, cursor);
        }
        ranges.push((word_start, cursor));
    }

    ranges
        .into_iter()
        .map(|(start, end)| &inner[start..end])
        .collect()
}

fn advance_array_unit(tokens: &[TokenTree], pos: usize) -> usize {
    if matches!(tokens.get(pos), Some(TokenTree::Punct(p)) if p.as_char() == '$') {
        advance_sigil_unit(tokens, pos)
    } else {
        pos + 1
    }
}

fn advance_sigil_unit(tokens: &[TokenTree], pos: usize) -> usize {
    let Some(next) = tokens.get(pos + 1) else {
        return pos + 1;
    };
    match next {
        TokenTree::Punct(p) if matches!(p.as_char(), '$' | '>' | '<' | '+') => pos + 2,
        TokenTree::Ident(id) if *id == "W" => pos + 2,
        TokenTree::Ident(id) if *id == "for" => {
            if matches!(
                (tokens.get(pos + 2), tokens.get(pos + 3)),
                (Some(TokenTree::Group(h)), Some(TokenTree::Group(b)))
                    if h.delimiter() == Delimiter::Parenthesis && b.delimiter() == Delimiter::Brace
            ) {
                pos + 4
            } else {
                pos + 2
            }
        }
        TokenTree::Ident(id) if *id == "if" => {
            let mut end = if matches!(
                (tokens.get(pos + 2), tokens.get(pos + 3)),
                (Some(TokenTree::Group(c)), Some(TokenTree::Group(b)))
                    if c.delimiter() == Delimiter::Parenthesis && b.delimiter() == Delimiter::Brace
            ) {
                pos + 4
            } else {
                return pos + 2;
            };
            loop {
                if matches!(tokens.get(end), Some(TokenTree::Punct(p)) if p.as_char() == '$')
                    && tokens.get(end + 1).is_some_and(|t| is_ident(t, "else_if"))
                    && matches!(
                        (tokens.get(end + 2), tokens.get(end + 3)),
                        (Some(TokenTree::Group(c)), Some(TokenTree::Group(b)))
                            if c.delimiter() == Delimiter::Parenthesis
                                && b.delimiter() == Delimiter::Brace
                    )
                {
                    end += 4;
                    continue;
                }
                if matches!(tokens.get(end), Some(TokenTree::Punct(p)) if p.as_char() == '$')
                    && tokens.get(end + 1).is_some_and(|t| is_ident(t, "else"))
                    && matches!(
                        tokens.get(end + 2),
                        Some(TokenTree::Group(b)) if b.delimiter() == Delimiter::Brace
                    )
                {
                    end += 3;
                }
                break;
            }
            end
        }
        TokenTree::Ident(_) => {
            if matches!(
                tokens.get(pos + 2),
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
            ) {
                pos + 3
            } else {
                pos + 2
            }
        }
        _ => pos + 1,
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use proc_macro2::TokenStream;

    use super::*;
    use crate::parse::parse_input;

    fn tokens(src: &str) -> Vec<TokenTree> {
        TokenStream::from_str(src)
            .expect("test token stream parses")
            .into_iter()
            .collect()
    }

    fn as_group(tt: &TokenTree) -> &Group {
        match tt {
            TokenTree::Group(g) => g,
            _ => panic!("expected group token"),
        }
    }

    fn parse_errors(src: &str) -> Vec<String> {
        let stream: TokenStream = src.parse().expect("token stream parses");
        parse_input(stream)
            .err()
            .expect("expected parse error")
            .into_iter()
            .map(|err| err.to_string())
            .collect()
    }

    #[test]
    fn shell_array_and_chain_accumulate_multiple_independent_errors() {
        let array_errors = parse_errors(
            r#"Bash {
                ITEMS=($S(let) $N(struct) $comment(enum))
            }"#,
        );
        assert_eq!(array_errors.len(), 3, "{array_errors:?}");

        let multiline_array_errors =
            parse_errors("Bash {\nITEMS=(\n$comment(let)\n$S(struct)\n$N(enum)\n)\n}");
        assert_eq!(
            multiline_array_errors.len(),
            3,
            "{multiline_array_errors:?}"
        );

        let chain_errors = parse_errors(
            r#"Bash {
                echo $S(let) | $comment(fn) grep $N(struct) && echo $S(enum) $comment(match)
            }"#,
        );
        assert_eq!(chain_errors.len(), 5, "{chain_errors:?}");

        let header_chain_errors = parse_errors(
            r#"Zsh {
                if test $S(let) && grep $N(struct); $comment(enum) {
                    print ok
                }
            }"#,
        );
        assert_eq!(header_chain_errors.len(), 3, "{header_chain_errors:?}");
    }

    #[test]
    fn shell_brace_classification_and_case_terminators() {
        // Bare `${var}` and `${1:?msg}` stay Literal; POSIX `foo() { ... }` and
        // control headers classify as ControlFlow; single-line `{a,b}` stays Literal.
        let param_tokens = tokens("local name=$${1:?Usage}");
        let param_group = as_group(param_tokens.last().unwrap());
        assert!(matches!(
            classify_shell_brace(
                &param_tokens[..param_tokens.len() - 1],
                param_group,
                &[],
                MacroLang::Bash,
            ),
            BraceKind::Literal
        ));

        let posix_fn = tokens("foo() { echo hi }");
        let fn_group = as_group(posix_fn.last().unwrap());
        assert!(matches!(
            classify_shell_brace(
                &posix_fn[..posix_fn.len() - 1],
                fn_group,
                &[],
                MacroLang::Bash,
            ),
            BraceKind::ControlFlow
        ));
        assert!(is_shell_posix_function_header(
            &posix_fn[..posix_fn.len() - 1],
            MacroLang::Bash,
        ));

        // Hyphenated POSIX function names (`my-func()`, `step-1()`) work in Bash & Zsh;
        // anonymous `()` functions are gated strictly to Zsh.
        let hyphen_fn = tokens("my-func-1()");
        assert!(is_shell_posix_function_header(&hyphen_fn, MacroLang::Bash));
        let invalid_hyphen = tokens("my-()");
        assert!(!is_shell_posix_function_header(
            &invalid_hyphen,
            MacroLang::Bash
        ));
        let spaced_fn = tokens("a b()");
        assert!(!is_shell_posix_function_header(&spaced_fn, MacroLang::Bash));
        let kw_fn = tokens("if()");
        assert!(!is_shell_posix_function_header(&kw_fn, MacroLang::Bash));
        let anon_fn = tokens("()");
        assert!(is_shell_posix_function_header(&anon_fn, MacroLang::Zsh));
        assert!(!is_shell_posix_function_header(&anon_fn, MacroLang::Bash));

        let brace_exp = tokens("echo {a,b}");
        let exp_group = as_group(brace_exp.last().unwrap());
        assert!(matches!(
            classify_shell_brace(
                &brace_exp[..brace_exp.len() - 1],
                exp_group,
                &[],
                MacroLang::Bash,
            ),
            BraceKind::Literal
        ));

        // Branch header literal brace helper skips `$${...}`, `file_{a,b}`, `{a,b}.txt`,
        // `echo {a,b};`, and stops at the real `elif` body brace.
        let elif_param = tokens("test -n $${b:-}; { echo b }");
        assert!(is_shell_branch_header_literal_brace(
            &elif_param[..5],
            as_group(&elif_param[5]),
            &elif_param[6..],
        ));
        assert!(!is_shell_branch_header_literal_brace(
            &elif_param[..7],
            as_group(&elif_param[7]),
            &[],
        ));
        let elif_glob = tokens("test -f file_{a,b}; { echo c }");
        assert!(is_shell_branch_header_literal_brace(
            &elif_glob[..4],
            as_group(&elif_glob[4]),
            &elif_glob[5..],
        ));
        let elif_standalone_exp = tokens("echo {a,b}; { echo c }");
        assert!(is_shell_branch_header_literal_brace(
            &elif_standalone_exp[..1],
            as_group(&elif_standalone_exp[1]),
            &elif_standalone_exp[2..],
        ));

        let term_double = tokens(";;");
        assert!(is_shell_case_terminator(&term_double, 0));
        assert!(is_shell_case_terminator(&term_double, 1));

        let term_fallthrough = tokens(";&");
        assert!(is_shell_case_terminator(&term_fallthrough, 0));

        let term_continue = tokens(";;&");
        assert!(is_shell_case_terminator(&term_continue, 0));
        assert!(is_shell_case_terminator(&term_continue, 1));

        let single_semi = tokens("a; b");
        assert!(!is_shell_case_terminator(&single_semi, 1));
    }

    #[test]
    fn shell_array_assignment_and_fd_detection_reject_non_matches() {
        // `--opt=(val)` is a CLI flag, not an array assignment.
        let flag_eq = tokens("cmd --opt=(val)");
        let eq_pos = flag_eq
            .iter()
            .position(|tt| matches!(tt, TokenTree::Punct(p) if p.as_char() == '='))
            .unwrap();
        assert!(!is_shell_array_assignment_equals(&flag_eq, eq_pos));

        // `==` is comparison, not assignment.
        let cmp_eq = tokens("x==(a)");
        assert!(!is_shell_array_assignment_equals(&cmp_eq, 1));

        // `ITEMS=(a)` and `ARR+=(a)` are valid array assignments.
        let arr_eq = tokens("ITEMS=(a)");
        assert!(is_shell_array_assignment_equals(&arr_eq, 1));
        let arr_append = tokens("ARR+=(a)");
        assert!(is_shell_array_assignment_equals(&arr_append, 2));

        // FD literals accept pure ASCII digits only.
        let fd_tokens = tokens("2 \"2\" 2.0");
        assert!(is_shell_fd_literal(&fd_tokens[0]));
        assert!(!is_shell_fd_literal(&fd_tokens[1]));
        assert!(!is_shell_fd_literal(&fd_tokens[2]));
    }

    #[test]
    fn shell_chain_guards_reject_empty_segments_and_non_chain_headers() {
        let leading_pipe = tokens("| grep foo");
        assert!(split_command_chain(&leading_pipe).is_none());

        let trailing_pipe = tokens("cat /etc/hosts |");
        assert!(split_command_chain(&trailing_pipe).is_none());

        let comment_only_seg = tokens("$comment(\"only\") | grep foo");
        assert!(split_command_chain(&comment_only_seg).is_none());

        let for_header = tokens("for x in a b | c");
        let ctx = ShellContext::control_header(ShellDialect::Bash);
        assert!(format_special(&for_header, ctx, |_, _| Ok(FormattedCode::new())).is_none());

        let with_soft_break = tokens("cat a $W | grep b");
        let stmt_ctx = ShellContext::statement(ShellDialect::Bash);
        assert!(
            format_special(&with_soft_break, stmt_ctx, |_, _| Ok(FormattedCode::new())).is_none()
        );

        let with_literal_interp = tokens("echo $L(\"a\") | grep b");
        assert!(has_unwrappable_chain_token(&with_literal_interp));
        let with_escaped_dollar = tokens("echo $$L | grep b");
        assert!(!has_unwrappable_chain_token(&with_escaped_dollar));
        let with_multiline_if = tokens("cat a | $if(ok) {\n    grep b\n}");
        assert!(has_unwrappable_chain_token(&with_multiline_if));
        assert!(
            format_special(
                &with_multiline_if,
                stmt_ctx,
                |_, _| Ok(FormattedCode::new())
            )
            .is_none()
        );
        let with_multiline_for = tokens("cat a | $for(x in xs) {\n    grep b\n}");
        assert!(has_unwrappable_chain_token(&with_multiline_for));
        let with_single_line_if = tokens("cat a | $if(ok) { grep b }");
        assert!(!has_unwrappable_chain_token(&with_single_line_if));
    }

    #[test]
    fn shell_array_special_group_handles_empty_soft_break_and_if_units() {
        let ctx = ShellContext {
            dialect: ShellDialect::Bash,
            role: ShellGroupRole::ArrayLiteral,
            layout: false,
            in_control_header: false,
        };
        let empty_group = Group::new(Delimiter::Parenthesis, TokenStream::new());
        let noop_fmt = |_: &[TokenTree], _: MacroSpacingPolicy| Ok(FormattedCode::new());
        assert!(format_special_group(ctx, &empty_group, &[], noop_fmt).is_none());

        let soft_tokens = tokens("a $W b");
        assert!(format_special_group(ctx, &empty_group, &soft_tokens, noop_fmt).is_none());

        let if_chain = tokens("$if(a) { one } $else_if(b) { two } $else { three } tail");
        let words = split_array_words(&if_chain);
        assert_eq!(words.len(), 2);

        // Leading comment in single-line array starts its own slice.
        let leading_comment = tokens("$comment(\"lead\") one two");
        assert_eq!(split_array_words(&leading_comment).len(), 3);

        // Multiline blank-line / inline-meta guard returns None.
        let blank_line_stream: TokenStream = "(\na\n\nb\n)".parse().unwrap();
        let blank_tt = blank_line_stream.into_iter().next().unwrap();
        let blank_group = as_group(&blank_tt);
        let blank_inner: Vec<TokenTree> = blank_group.stream().into_iter().collect();
        assert!(format_special_group(ctx, blank_group, &blank_inner, noop_fmt).is_none());
    }

    #[test]
    fn shell_context_and_edge_guards_cover_defensive_branches() {
        // Test bracket padding suppression inside ArrayLiteral / ParamExpansion / Arithmetic.
        let arr_ctx = ShellContext {
            dialect: ShellDialect::Bash,
            role: ShellGroupRole::ArrayLiteral,
            layout: false,
            in_control_header: false,
        };
        let bracket_tokens = tokens("[k]=v");
        let bracket_group = as_group(&bracket_tokens[0]);
        assert!(!arr_ctx.pads_test_bracket(
            &bracket_tokens,
            0,
            bracket_group,
            TokenAnnotation::Normal,
        ));

        // Associative key detection: `==`, `+=`, non-adjacent, trailing bracket.
        let cmp_bracket = tokens("[a]==b");
        assert!(!is_associative_key_bracket(&cmp_bracket, 0));
        let plus_eq_bracket = tokens("[a]+=b");
        assert!(is_associative_key_bracket(&plus_eq_bracket, 0));
        let spaced_bracket = tokens("[a] = b");
        assert!(!is_associative_key_bracket(&spaced_bracket, 0));
        let lone_bracket = tokens("[a]");
        assert!(!is_associative_key_bracket(&lone_bracket, 0));

        // `+=` guards: index 0, non-punct, non-`+`, `+=` followed by `=`, non-assignable LHS.
        let plus_tokens = tokens("+= a+=b a+==b (a)+=b +b");
        assert!(!is_shell_plus_equals_plus(&plus_tokens, 0));
        assert!(!is_shell_plus_equals_plus(&plus_tokens, 2)); // `a`
        assert!(is_shell_plus_equals_plus(&plus_tokens, 3)); // `a+=b`
        assert!(!is_shell_plus_equals_plus(&plus_tokens, 7)); // `a+==b`
        assert!(!is_shell_plus_equals_plus(&plus_tokens, 12)); // `(a)+=b`
        let bare_plus = tokens("a + b");
        assert!(!is_shell_plus_equals_plus(&bare_plus, 1));
        assert!(!is_shell_assignable_lhs(&bare_plus, 0));

        // Array assignment `=` guards: pos 0, non-adjacent `a =(b)`, `a +=(b)`.
        let eq_tokens = tokens("=(a) a =(b) a +=(b) a+ =(b)");
        assert!(!is_shell_array_assignment_equals(&eq_tokens, 0));
        let spaced_eq = tokens("a =(b)");
        assert!(!is_shell_array_assignment_equals(&spaced_eq, 1));
        let spaced_plus_eq = tokens("a +=(b)");
        assert!(!is_shell_array_assignment_equals(&spaced_plus_eq, 2));

        // Parameter expansion, control-flow header, and brace guards.
        let empty_brace = Group::new(Delimiter::Brace, TokenStream::new());
        assert!(!is_shell_param_expansion_brace(&[], &empty_brace));
        assert!(!is_shell_param_expansion_brace(
            &tokens("$$ "),
            &empty_brace
        ));
        assert!(!is_param_expansion_brace_at(&tokens("a b"), 1));
        assert!(!is_param_expansion_brace_at(&tokens("a b c"), 2));
        assert!(!is_shell_control_flow_header(&[], MacroLang::Bash));
        assert!(!is_shell_case_terminator(&tokens("foo"), 0));
        assert!(!is_command_subst_at(&tokens("a"), 0));

        // Brace preceded by `$directive` (`$if(cond) { ... }`) classifies as Literal.
        let dir_tokens = tokens("$if(cond) { body }");
        let dir_group = as_group(dir_tokens.last().unwrap());
        assert!(matches!(
            classify_shell_brace(
                &dir_tokens[..dir_tokens.len() - 1],
                dir_group,
                &[],
                MacroLang::Bash,
            ),
            BraceKind::Literal
        ));

        // Nested subshell `( (echo hi) )` and `$$( (x=1) )` stay subshells, not arithmetic.
        let nested_sub = tokens("( (echo hi) )");
        let sub_group = as_group(&nested_sub[0]);
        let sub_inner: Vec<TokenTree> = sub_group.stream().into_iter().collect();
        assert!(!is_double_paren_arithmetic_outer(
            &nested_sub,
            0,
            &sub_inner
        ));
        let cmd_sub = tokens("$$( (x=1) )");
        let cmd_sub_group = as_group(&cmd_sub[2]);
        let cmd_sub_inner: Vec<TokenTree> = cmd_sub_group.stream().into_iter().collect();
        assert!(!is_double_paren_arithmetic_outer(
            &cmd_sub,
            2,
            &cmd_sub_inner
        ));

        // Non-redirect arrows/comparisons (`a => b`, `a -> b`, `a <= b`) and `$+` continuation.
        let arrow = tokens("a => b");
        assert!(matches!(
            &arrow[2],
            TokenTree::Punct(gt) if is_non_redirect_angle(&arrow, 2, gt)
        ));
        let cont = tokens("$+");
        assert!(is_line_continuation_at(&cont, 0));

        // `match_chain_operator` rejects `|=` and bare `&`.
        let pipe_eq = tokens("a |= b");
        assert!(match_chain_operator(&pipe_eq, 1).is_none());
        let bare_amp = tokens("a & b");
        assert!(match_chain_operator(&bare_amp, 1).is_none());

        // `annotate_punctuation` fallback for non-punct, `ParamExpansion` `!` and spaced punct,
        // and `Delimiter::None` group entry.
        let stmt_ctx = ShellContext::statement(ShellDialect::Bash);
        let ident_tok = tokens("foo");
        assert_eq!(
            stmt_ctx.annotate_punctuation(&ident_tok, &[], 0, TokenAnnotation::Normal),
            TokenAnnotation::Normal
        );
        let param_ctx = ShellContext {
            dialect: ShellDialect::Bash,
            role: ShellGroupRole::ParamExpansion,
            layout: false,
            in_control_header: false,
        };
        let bang_tok = tokens("foo! bar");
        assert_eq!(
            param_ctx.annotate_punctuation(&bang_tok, &[], 1, TokenAnnotation::MacroBang),
            TokenAnnotation::MacroBang
        );
        let spaced_colon = tokens("a : b");
        assert_eq!(
            param_ctx.annotate_punctuation(&spaced_colon, &[], 1, TokenAnnotation::Normal),
            TokenAnnotation::Normal
        );
        let none_group = Group::new(Delimiter::None, TokenStream::new());
        assert_eq!(
            stmt_ctx
                .enter_group(&[], 0, &none_group, TokenAnnotation::Normal, &[])
                .role,
            ShellGroupRole::Other
        );

        // `advance_sigil_unit` defensive fallbacks (lone `$`, malformed `$for`/`$if`/`$X`, `$1`).
        assert_eq!(advance_sigil_unit(&tokens("$"), 0), 1);
        assert_eq!(advance_sigil_unit(&tokens("$for x"), 0), 2);
        assert_eq!(advance_sigil_unit(&tokens("$if x"), 0), 2);
        assert_eq!(advance_sigil_unit(&tokens("$N x"), 0), 2);
        assert_eq!(advance_sigil_unit(&tokens("$1"), 0), 1);

        // `is_single_space_for_loop` non-group / non-paren guards.
        assert!(!is_single_space_for_loop(&tokens("$for x y")));
        assert!(!is_single_space_for_loop(&tokens("$for(x) y")));
        assert!(!is_single_space_for_loop(&tokens("$for[x] { y }")));
    }
}
