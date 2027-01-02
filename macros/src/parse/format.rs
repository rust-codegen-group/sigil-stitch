use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};

use super::MacroLang;
use super::annotate::{
    CONTROL_FLOW_KEYWORDS, DECLARATION_KEYWORDS, TokenAnnotation, annotate_tokens,
    is_go_type_bracket, is_ternary_question,
};
use super::directives::{parse_for_raw_components, parse_if_components};
use super::recovery::combine;
use super::rust_interpolation::{parse_expr, parse_string_expr};
use super::spacing::{
    ColonContext, ColonSpacing, MacroSpacingPolicy, PrevTokenKind, SpacingState, maybe_space,
    maybe_space_with_colon,
};
use super::util::{is_ident, starts_inline_comment};
use crate::ir::{FormattedCode, NoArgMarker, QuoteArg, Statement};

/// Convert a sequence of tokens into a format string and typed argument list.
///
/// Handles interpolation markers (`$T(expr)`, `$W`, `$$`, etc.) and
/// escapes `%` to `%%` in literal text. Recursively handles groups.
pub(crate) fn tokens_to_format(
    tokens: &[TokenTree],
    lang: MacroLang,
) -> syn::Result<FormattedCode> {
    tokens_to_format_with_policy(tokens, lang, MacroSpacingPolicy::for_language(lang))
}

pub(super) fn tokens_to_format_with_policy(
    tokens: &[TokenTree],
    lang: MacroLang,
    policy: MacroSpacingPolicy,
) -> syn::Result<FormattedCode> {
    let special = match policy {
        MacroSpacingPolicy::EcmaScript(context) => {
            super::ecmascript_groups::format_type_alias_statement(tokens, context, |lhs| {
                format_regular_tokens(lhs, lang, policy)
            })
        }
        MacroSpacingPolicy::Rust(context) => super::rust_groups::format_attached_equals_statement(
            tokens,
            context,
            |fragment, fragment_policy| format_regular_tokens(fragment, lang, fragment_policy),
        ),
        MacroSpacingPolicy::Go(context) => {
            super::go_groups::format_special(tokens, context, |fragment, fragment_policy| {
                format_regular_tokens(fragment, lang, fragment_policy)
            })
        }
        MacroSpacingPolicy::C(context) => {
            super::c_groups::format_special(tokens, context, |fragment, fragment_policy| {
                format_regular_tokens(fragment, lang, fragment_policy)
            })
        }
        MacroSpacingPolicy::CSharp(context) => {
            super::csharp_groups::format_special(tokens, context, |fragment, fragment_policy| {
                format_regular_tokens(fragment, lang, fragment_policy)
            })
        }
        MacroSpacingPolicy::Dart(context) => {
            super::dart_groups::format_special(tokens, context, |fragment, fragment_policy| {
                format_regular_tokens(fragment, lang, fragment_policy)
            })
        }
        MacroSpacingPolicy::Java(context) => {
            super::java_groups::format_attached_assignment_statement(
                tokens,
                context,
                |fragment, fragment_policy| format_regular_tokens(fragment, lang, fragment_policy),
            )
        }
        MacroSpacingPolicy::Lua(context) => super::lua_groups::format_attached_equals_statement(
            tokens,
            context,
            |fragment, fragment_policy| format_regular_tokens(fragment, lang, fragment_policy),
        ),
        MacroSpacingPolicy::OCaml(context) => {
            super::ocaml_groups::format_special(tokens, context, |fragment, fragment_policy| {
                format_regular_tokens(fragment, lang, fragment_policy)
            })
        }
        MacroSpacingPolicy::Php(context) => {
            super::php_groups::format_special(tokens, context, |fragment, fragment_policy| {
                format_regular_tokens(fragment, lang, fragment_policy)
            })
        }
        MacroSpacingPolicy::Swift(context) => {
            super::swift_groups::format_attached_equals_statement(
                tokens,
                context,
                |fragment, fragment_policy| format_regular_tokens(fragment, lang, fragment_policy),
            )
        }
        MacroSpacingPolicy::Kotlin(context) => {
            super::kotlin_groups::format_attached_equals_statement(
                tokens,
                context,
                |fragment, fragment_policy| format_regular_tokens(fragment, lang, fragment_policy),
            )
        }
        MacroSpacingPolicy::Scala(context) => super::scala_groups::format_special_statement(
            tokens,
            context,
            |fragment, fragment_policy| format_regular_tokens(fragment, lang, fragment_policy),
        ),
        MacroSpacingPolicy::Shell(context) => {
            super::shell_groups::format_special(tokens, context, |fragment, fragment_policy| {
                format_regular_tokens(fragment, lang, fragment_policy)
            })
        }
        MacroSpacingPolicy::Python(_) => {
            super::python_expressions::format_expression(tokens, policy, |fragment| {
                format_regular_tokens(fragment, lang, policy)
            })
        }
        MacroSpacingPolicy::Cpp(_) | MacroSpacingPolicy::Ruby(_) | MacroSpacingPolicy::Generic => {
            None
        }
    };
    special.unwrap_or_else(|| format_regular_tokens(tokens, lang, policy))
}

fn format_regular_tokens(
    tokens: &[TokenTree],
    lang: MacroLang,
    policy: MacroSpacingPolicy,
) -> syn::Result<FormattedCode> {
    let mut formatted = FormattedCode::new();
    let mut state = SpacingState::new(lang);
    let annotations = annotate_tokens(tokens, lang);

    tokens_to_format_inner(
        tokens,
        &annotations,
        &mut formatted,
        &mut state,
        lang,
        policy,
    )?;

    Ok(formatted)
}

fn tokens_to_format_with_policy_and_layout(
    tokens: &[TokenTree],
    lang: MacroLang,
    policy: MacroSpacingPolicy,
) -> syn::Result<FormattedCode> {
    tokens_to_format_with_policy(tokens, lang, policy.with_layout())
}

fn tokens_to_format_inner(
    tokens: &[TokenTree],
    annotations: &[TokenAnnotation],
    formatted: &mut FormattedCode,
    state: &mut SpacingState,
    lang: MacroLang,
    mut policy: MacroSpacingPolicy,
) -> syn::Result<()> {
    let mut pos = 0;
    let mut errors = None;
    let mut prev_end_line: Option<usize> = None;
    let mut pending_separator_break = false;
    let base_column = tokens
        .first()
        .map(|tt| tt.span().start().column)
        .unwrap_or(0);

    while pos < tokens.len() {
        let tt = &tokens[pos];

        // Detect blank lines via span-location gaps between tokens.
        // Only emit for blank lines (gap >= 2), not consecutive lines.
        // Consecutive line breaks are handled by the statement parser.
        let tt_start = tt.span().start();
        let tt_line = tt_start.line;
        if let Some(prev_line) = prev_end_line {
            let gap = tt_line.saturating_sub(prev_line).saturating_sub(1);
            for _ in 0..gap {
                formatted.format_mut().push('\n');
                state.prev = PrevTokenKind::None;
            }
            if gap == 0 && tt_line > prev_line && preserves_newline_before_inline_meta(tokens, pos)
            {
                formatted.format_mut().push('\n');
                for _ in 0..tt_start.column.saturating_sub(base_column) {
                    formatted.format_mut().push(' ');
                }
                state.prev = PrevTokenKind::None;
            }
        }
        prev_end_line = Some(tt.span().end().line);
        if let TokenTree::Punct(p) = tt
            && p.as_char() == '$'
        {
            // Check if this `$` is immediately adjacent to the previous
            // specifier's closing group (e.g. `$L("a")$L("b")` with no
            // whitespace). Used to suppress unwanted space insertion.
            let dollar_start = p.span().start();
            let adjacent_to_prev_specifier = state
                .prev_specifier_end
                .is_some_and(|(line, col)| dollar_start.line == line && dollar_start.column == col);

            pos += 1;
            if pos >= tokens.len() {
                return Err(fail_with(
                    &mut errors,
                    syn::Error::new(p.span(), "unexpected `$` at end of input"),
                ));
            }

            let next = &tokens[pos];

            // `$$` -> literal `$`
            if let TokenTree::Punct(p2) = next
                && p2.as_char() == '$'
            {
                if !adjacent_to_prev_specifier {
                    maybe_space(
                        formatted.format_mut(),
                        state,
                        PrevTokenKind::DollarLiteral,
                        TokenAnnotation::Normal,
                    );
                }
                formatted.format_mut().push('$');
                // Haskell: `$` is an infix operator that needs space after it.
                // Other languages (shell): `$` glues to the next token (`$VAR`).
                state.prev = if lang == MacroLang::Haskell {
                    PrevTokenKind::Punct('$', Spacing::Alone)
                } else {
                    PrevTokenKind::DollarLiteral
                };
                state.prev_specifier_end = None;
                prev_end_line = Some(next.span().end().line);
                pos += 1;
                continue;
            }

            // `$>` -> `%>` (indent)
            if let TokenTree::Punct(p2) = next
                && p2.as_char() == '>'
            {
                formatted.push_marker(NoArgMarker::Indent);
                state.prev = PrevTokenKind::Specifier;
                state.prev_specifier_end = None;
                prev_end_line = Some(next.span().end().line);
                pos += 1;
                continue;
            }

            // `$<` -> `%<` (dedent)
            if let TokenTree::Punct(p2) = next
                && p2.as_char() == '<'
            {
                formatted.push_marker(NoArgMarker::Dedent);
                state.prev = PrevTokenKind::Specifier;
                state.prev_specifier_end = None;
                prev_end_line = Some(next.span().end().line);
                pos += 1;
                continue;
            }

            // `$+` — line continuation marker (no-op, consumed by parser).
            if let TokenTree::Punct(p2) = next
                && p2.as_char() == '+'
            {
                state.prev_specifier_end = None;
                prev_end_line = Some(next.span().end().line);
                pos += 1;
                continue;
            }

            // `$W` -> `%W` (no arg, no parens)
            if is_ident(next, "W") {
                formatted.push_marker(NoArgMarker::SoftBreak);
                state.prev = PrevTokenKind::SoftBreak;
                state.prev_specifier_end = None;
                prev_end_line = Some(next.span().end().line);
                pos += 1;
                continue;
            }

            // `$comment(...)` — inline comment. Falls through to the
            // interpolation handler below.

            // `$C_each(...)` should have been caught earlier (statement-level).
            if is_ident(next, "C_each") {
                return Err(fail_with(
                    &mut errors,
                    syn::Error::new(next.span(), "$C_each() must appear at the start of a line"),
                ));
            }

            // `$for(pat in expr) { body }` — inline meta-for loop.
            if is_ident(next, "for") {
                pos += 1;
                if pos >= tokens.len() {
                    return Err(fail_with(
                        &mut errors,
                        syn::Error::new(
                            next.span(),
                            "$for requires a parenthesized pattern: $for(pat in expr) { ... }",
                        ),
                    ));
                }
                let parts = match parse_for_raw_components(tokens, pos) {
                    Ok(parts) => parts,
                    Err(error) => return Err(fail_with(&mut errors, error)),
                };
                let after_for = parts.next_pos;
                let end = tokens[after_for - 1].span().end();
                prev_end_line = Some(end.line);
                let body = tokens_to_format_with_policy(&parts.body_tokens, lang, policy);
                let (pat, iter_expr, separator, body) = match (parts.header, body) {
                    (Ok((pat, iter_expr, separator)), Ok(body)) => (
                        pat,
                        iter_expr,
                        separator.map(|separator| {
                            policy.classify_loop_separator(separator, &parts.body_tokens)
                        }),
                        body,
                    ),
                    (header, body) => {
                        if let Err(error) = header {
                            combine(&mut errors, error);
                        }
                        if let Err(error) = body {
                            combine(&mut errors, error);
                        }
                        pos = after_for;
                        continue;
                    }
                };

                if !adjacent_to_prev_specifier {
                    maybe_space(
                        formatted.format_mut(),
                        state,
                        PrevTokenKind::Specifier,
                        TokenAnnotation::Normal,
                    );
                }
                state.prev = PrevTokenKind::ParsedSplice;
                state.prev_specifier_end = Some((end.line, end.column));

                formatted.push_argument(QuoteArg::ParsedSplice(vec![Statement::InlineFor {
                    pat,
                    iter_expr,
                    separator,
                    body,
                }]));
                pos = after_for;
                continue;
            }

            // `$if(cond) { body } [$else_if(cond) { body }]* [$else { body }]`
            // — inline meta-conditional.
            if is_ident(next, "if") {
                pos += 1;
                if pos >= tokens.len() {
                    return Err(fail_with(
                        &mut errors,
                        syn::Error::new(
                            next.span(),
                            "$if requires a parenthesized condition: $if(condition) { ... }",
                        ),
                    ));
                }
                let parts = match parse_if_components(tokens, pos, lang, policy) {
                    Ok(parts) => parts,
                    Err(error) => return Err(fail_with(&mut errors, error)),
                };
                let after_if = parts.next_pos;
                let end = tokens[after_if - 1].span().end();
                prev_end_line = Some(end.line);
                let meta_if = match parts.value {
                    Ok(meta_if) => meta_if,
                    Err(error) => {
                        combine(&mut errors, error);
                        pos = after_if;
                        continue;
                    }
                };

                if !adjacent_to_prev_specifier {
                    maybe_space(
                        formatted.format_mut(),
                        state,
                        PrevTokenKind::Specifier,
                        TokenAnnotation::Normal,
                    );
                }
                state.prev = PrevTokenKind::ParsedSplice;
                state.prev_specifier_end = Some((end.line, end.column));

                formatted.push_argument(QuoteArg::ParsedSplice(vec![Statement::MetaIf(meta_if)]));
                pos = after_if;
                continue;
            }

            // `$else_if` / `$else` only valid as continuation of `$if`.
            if is_ident(next, "else_if") || is_ident(next, "else") {
                return Err(fail_with(
                    &mut errors,
                    syn::Error::new(
                        next.span(),
                        "$else_if/$else must immediately follow a $if(condition) { ... } branch",
                    ),
                ));
            }

            // `$let` is a Rust-level binding, only meaningful at statement level.
            if is_ident(next, "let") {
                return Err(fail_with(
                    &mut errors,
                    syn::Error::new(next.span(), "$let must appear at the start of a line"),
                ));
            }

            // `$T_join(sep, iter)` — inline type join; each item tracked via %T.
            if is_ident(next, "T_join") {
                pos += 1;
                if pos >= tokens.len() {
                    return Err(fail_with(
                        &mut errors,
                        syn::Error::new(
                            next.span(),
                            "$T_join requires parenthesized arguments: $T_join(sep, iter)",
                        ),
                    ));
                }
                let group = match &tokens[pos] {
                    TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis => g,
                    _ => {
                        return Err(fail_with(
                            &mut errors,
                            syn::Error::new(
                                tokens[pos].span(),
                                "$T_join requires parenthesized arguments: $T_join(sep, iter)",
                            ),
                        ));
                    }
                };
                let group_end = group.span().end();
                prev_end_line = Some(group_end.line);
                let (sep_expr, iter_expr) = match split_join_args(group) {
                    Ok(args) => args,
                    Err(error) => {
                        combine(&mut errors, error);
                        pos += 1;
                        continue;
                    }
                };

                if !adjacent_to_prev_specifier {
                    maybe_space(
                        formatted.format_mut(),
                        state,
                        PrevTokenKind::Specifier,
                        TokenAnnotation::Normal,
                    );
                }
                state.prev = PrevTokenKind::Specifier;
                state.prev_specifier_end = Some((group_end.line, group_end.column));

                formatted.push_argument(QuoteArg::TypeJoin {
                    separator: sep_expr,
                    iter: iter_expr,
                });

                pos += 1;
                continue;
            }

            // `$join(sep, iter)` — inline join expression, emits as %L.
            if is_ident(next, "join") {
                pos += 1;
                if pos >= tokens.len() {
                    return Err(fail_with(
                        &mut errors,
                        syn::Error::new(
                            next.span(),
                            "$join requires parenthesized arguments: $join(sep, iter)",
                        ),
                    ));
                }
                let group = match &tokens[pos] {
                    TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis => g,
                    _ => {
                        return Err(fail_with(
                            &mut errors,
                            syn::Error::new(
                                tokens[pos].span(),
                                "$join requires parenthesized arguments: $join(sep, iter)",
                            ),
                        ));
                    }
                };
                let group_end = group.span().end();
                prev_end_line = Some(group_end.line);

                let (sep_expr, iter_expr) = match split_join_args(group) {
                    Ok(args) => args,
                    Err(error) => {
                        combine(&mut errors, error);
                        pos += 1;
                        continue;
                    }
                };

                if !adjacent_to_prev_specifier {
                    maybe_space(
                        formatted.format_mut(),
                        state,
                        PrevTokenKind::Specifier,
                        TokenAnnotation::Normal,
                    );
                }
                state.prev = PrevTokenKind::Specifier;
                state.prev_specifier_end = Some((group_end.line, group_end.column));

                formatted.push_argument(QuoteArg::Join {
                    separator: sep_expr,
                    iter: iter_expr,
                });

                pos += 1;
                continue;
            }

            // `$T(expr)`, `$N(expr)`, `$S(expr)`, `$V(expr)`, `$L(expr)`, `$C(expr)`
            if let TokenTree::Ident(id) = next {
                let kind_str = id.to_string();
                if !matches!(
                    kind_str.as_str(),
                    "T" | "N" | "S" | "V" | "L" | "C" | "comment"
                ) {
                    let error = syn::Error::new(
                        id.span(),
                        format!(
                            "unknown interpolation kind `${kind_str}`. \
                                 Expected $T, $N, $S, $V, $L, $C, $W, $T_join, $join, $comment, $for, $if, or $C_each"
                        ),
                    );
                    if let Some(TokenTree::Group(group)) = tokens.get(pos + 1)
                        && group.delimiter() == Delimiter::Parenthesis
                    {
                        combine(&mut errors, error);
                        let group_end = group.span().end();
                        prev_end_line = Some(group_end.line);
                        state.prev = PrevTokenKind::None;
                        state.prev_specifier_end = None;
                        pos += 2;
                        continue;
                    }

                    return Err(fail_with(&mut errors, error));
                }

                pos += 1;
                if pos >= tokens.len() {
                    return Err(fail_with(
                        &mut errors,
                        syn::Error::new(
                            id.span(),
                            format!(
                                "${kind_str} requires a parenthesized expression: ${kind_str}(expr)"
                            ),
                        ),
                    ));
                }

                let group = match &tokens[pos] {
                    TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis => g,
                    _ => {
                        return Err(fail_with(
                            &mut errors,
                            syn::Error::new(
                                tokens[pos].span(),
                                format!(
                                    "${kind_str} requires a parenthesized expression: ${kind_str}(expr)"
                                ),
                            ),
                        ));
                    }
                };
                let group_end = group.span().end();
                prev_end_line = Some(group_end.line);

                let expr_tokens = group.stream();
                let expr_span = group.span();
                let suffix_plan = if kind_str == "comment" {
                    policy.inline_comment_suffix()
                } else {
                    None
                };
                let arg = match kind_str.as_str() {
                    "T" => parse_expr(expr_tokens, "$T", expr_span).map(QuoteArg::Type),
                    "N" => parse_expr(expr_tokens, "$N", expr_span).map(QuoteArg::Name),
                    "S" => parse_expr(expr_tokens, "$S", expr_span).map(QuoteArg::StringLit),
                    "V" => {
                        parse_string_expr(expr_tokens, "$V", expr_span).map(QuoteArg::VerbatimStr)
                    }
                    "L" => parse_string_expr(expr_tokens, "$L", expr_span).map(QuoteArg::Literal),
                    "C" => parse_expr(expr_tokens, "$C", expr_span).map(QuoteArg::Code),
                    "comment" => {
                        parse_string_expr(expr_tokens, "$comment", expr_span).map(|value| {
                            if let Some(plan) = suffix_plan {
                                QuoteArg::LineSuffixComment {
                                    value,
                                    leading_ws: plan.leading_ws,
                                    width_mode: plan.width_mode,
                                    break_policy: plan.break_policy,
                                    alignable: plan.alignable,
                                }
                            } else {
                                QuoteArg::Comment(value)
                            }
                        })
                    }
                    _ => Err(syn::Error::new(
                        id.span(),
                        "internal interpolation classification error",
                    )),
                };
                let arg = match arg {
                    Ok(arg) => arg,
                    Err(error) => {
                        combine(&mut errors, error);
                        pos += 1;
                        continue;
                    }
                };

                if suffix_plan.is_some() {
                    // Deferred line suffixes emit zero bytes at their inline
                    // position, so preserve `state.prev` unless flushing a
                    // deferred comma soft break.
                    formatted.push_argument(arg);
                    if pending_separator_break {
                        if pos + 1 < tokens.len() && !starts_inline_comment(tokens, pos + 1) {
                            formatted.push_marker(NoArgMarker::SoftBreak);
                            state.prev = PrevTokenKind::SoftBreak;
                            state.prev_specifier_end = None;
                            pending_separator_break = false;
                        } else if pos + 1 >= tokens.len() {
                            pending_separator_break = false;
                        }
                    }
                    pos += 1;
                    continue;
                }

                if !adjacent_to_prev_specifier {
                    maybe_space(
                        formatted.format_mut(),
                        state,
                        PrevTokenKind::Specifier,
                        TokenAnnotation::Normal,
                    );
                }
                state.prev = PrevTokenKind::Specifier;
                state.prev_specifier_end = Some((group_end.line, group_end.column));

                formatted.push_argument(arg);

                pos += 1;
                continue;
            }

            return Err(fail_with(
                &mut errors,
                syn::Error::new(
                    next.span(),
                    "expected interpolation kind after `$`: $T, $N, $S, $V, $L, $C, $W, $T_join, $join, $for, $if, or $$",
                ),
            ));
        }

        let mut annotation = annotations[pos];

        // Capture specifier adjacency before clearing it for regular tokens
        // so `TokenTree::Group` only suppresses space when span-adjacent.
        let prev_specifier_end = state.prev_specifier_end.take();

        // Regular tokens.
        match tt {
            TokenTree::Ident(id) => {
                let s = id.to_string();
                let kind = if CONTROL_FLOW_KEYWORDS.contains(&s.as_str())
                    || DECLARATION_KEYWORDS.contains(&s.as_str())
                {
                    PrevTokenKind::Keyword
                } else if s.starts_with(|c: char| c.is_uppercase()) {
                    PrevTokenKind::TypeIdent
                } else {
                    PrevTokenKind::Ident
                };
                if policy.break_before_comprehension_clause(tokens, pos) {
                    formatted.push_marker(NoArgMarker::SoftBreak);
                    state.prev = PrevTokenKind::SoftBreak;
                }
                maybe_space(formatted.format_mut(), state, kind, annotation);
                formatted.format_mut().push_str(&s.replace('%', "%%"));
                state.prev = kind;
                policy = policy.after_ident(&s);
            }
            TokenTree::Punct(p) => {
                let ch = p.as_char();
                if ch == '<'
                    && annotation == TokenAnnotation::GenericOpen
                    && let Some((close_pos, child_policy, layout_spec)) =
                        policy.match_angle_group(tokens, annotations, pos)
                {
                    let space_annotation =
                        policy.angle_open_space_annotation(tokens, pos, annotation);
                    if !is_rust_for_binder_angle(lang, tokens, pos, annotation) {
                        maybe_space(
                            formatted.format_mut(),
                            state,
                            PrevTokenKind::Punct('<', Spacing::Alone),
                            space_annotation,
                        );
                    }
                    let angle_inner = &tokens[pos + 1..close_pos];
                    match tokens_to_format_with_policy_and_layout(angle_inner, lang, child_policy) {
                        Ok(inner_formatted) => formatted.push_layout(inner_formatted, layout_spec),
                        Err(error) => combine(&mut errors, error),
                    }
                    prev_end_line = Some(tokens[close_pos].span().end().line);
                    let close_next_is_joint_dollar = matches!(
                        &tokens[close_pos],
                        TokenTree::Punct(close_p)
                            if is_joint_dollar_following(tokens, close_pos, close_p)
                    );
                    let tight_type_witness =
                        policy.type_witness_attaches_to_next(tokens, annotations, pos, close_pos);
                    state.prev = if tight_type_witness {
                        PrevTokenKind::PathSep
                    } else if close_next_is_joint_dollar {
                        PrevTokenKind::Punct('>', Spacing::Joint)
                    } else {
                        PrevTokenKind::Punct('>', Spacing::Alone)
                    };
                    state.prev_specifier_end = None;
                    pos = close_pos + 1;
                    continue;
                }
                annotation = policy.annotate_punctuation(tokens, annotations, pos, annotation);
                let new_kind = PrevTokenKind::Punct(ch, p.spacing());

                let is_double_colon_start = ch == ':'
                    && p.spacing() == Spacing::Joint
                    && matches!(
                        tokens.get(pos + 1),
                        Some(TokenTree::Punct(next_p)) if next_p.as_char() == ':'
                    );
                let is_walrus_start = ch == ':'
                    && p.spacing() == Spacing::Joint
                    && matches!(
                        tokens.get(pos + 1),
                        Some(TokenTree::Punct(next_p)) if next_p.as_char() == '='
                    );
                let prev_is_joint_q = ch == ':'
                    && pos > 0
                    && matches!(
                        &tokens[pos - 1],
                        TokenTree::Punct(prev_p)
                            if prev_p.as_char() == '?' && prev_p.spacing() == Spacing::Joint
                    );
                let prev_is_joint_colon = ch == ':'
                    && pos > 0
                    && matches!(
                        &tokens[pos - 1],
                        TokenTree::Punct(prev_p)
                            if prev_p.as_char() == ':' && prev_p.spacing() == Spacing::Joint
                    );
                // Handle single-token `::`, `:=`, and `?:` spacing locally so they
                // never overwrite `ForRange` or outer ternary tracking.
                let local_colon = if ch != ':' {
                    None
                } else if is_walrus_start {
                    Some(ColonSpacing::SpaceBefore)
                } else if (is_double_colon_start
                    && annotations[pos + 1] == TokenAnnotation::PathSepComplete)
                    || prev_is_joint_q
                    || prev_is_joint_colon
                {
                    Some(ColonSpacing::Suppress)
                } else {
                    policy.colon_spacing(tokens, annotations, pos)
                };

                let space_annotation = if ch == '<' {
                    policy.angle_open_space_annotation(tokens, pos, annotation)
                } else {
                    annotation
                };
                if !is_rust_for_binder_angle(lang, tokens, pos, annotation) {
                    maybe_space_with_colon(
                        formatted.format_mut(),
                        state,
                        new_kind,
                        space_annotation,
                        local_colon,
                    );
                }
                if ch == '%' {
                    formatted.format_mut().push_str("%%");
                } else {
                    formatted.format_mut().push(ch);
                }
                let is_layout_separator =
                    (ch == ',' && policy.break_after_comma() && pos + 1 < tokens.len())
                        || (ch == ';' && policy.break_after_semicolon());
                let deferred_sep_break = is_layout_separator
                    && pos + 1 < tokens.len()
                    && policy.inline_comment_suffix().is_some()
                    && starts_inline_comment(tokens, pos + 1);
                if is_layout_separator {
                    if deferred_sep_break {
                        pending_separator_break = true;
                    } else {
                        formatted.push_marker(NoArgMarker::SoftBreak);
                    }
                }
                let next_is_joint_dollar = is_joint_dollar_following(tokens, pos, p);
                let is_ternary_q = is_ternary_question(tokens, pos, p, annotation, lang);
                let is_ternary_colon = ch == ':'
                    && annotation == TokenAnnotation::Normal
                    && !is_double_colon_start
                    && !is_walrus_start
                    && !prev_is_joint_q
                    && !prev_is_joint_colon;
                // Context transitions after emitting the token.
                if is_ternary_q {
                    state.ternary_depth += 1;
                } else if is_ternary_colon {
                    state.ternary_depth = state.ternary_depth.saturating_sub(1);
                } else if ch == ';' {
                    state.ternary_depth = 0;
                    state.colon_ctx = if lang.default_colon_is_space_before() {
                        ColonContext::SpaceBefore
                    } else {
                        ColonContext::TypeAnnotation
                    };
                }
                policy = policy.after_punctuation(ch);
                // Set prev based on annotation.
                state.prev = if is_layout_separator && !deferred_sep_break {
                    PrevTokenKind::SoftBreak
                } else if is_ternary_q {
                    PrevTokenKind::Punct('?', Spacing::Alone)
                } else {
                    match annotation {
                        TokenAnnotation::PathSepComplete => PrevTokenKind::PathSep,
                        TokenAnnotation::GenericOpen => PrevTokenKind::GenericOpen,
                        TokenAnnotation::GenericClose => {
                            let tight_type_witness =
                                super::util::find_matching_generic_open(annotations, pos)
                                    .is_some_and(|open| {
                                        policy.type_witness_attaches_to_next(
                                            tokens,
                                            annotations,
                                            open,
                                            pos,
                                        )
                                    });
                            if tight_type_witness {
                                PrevTokenKind::PathSep
                            } else if next_is_joint_dollar {
                                new_kind
                            } else {
                                PrevTokenKind::Punct('>', Spacing::Alone)
                            }
                        }
                        TokenAnnotation::MacroBang => {
                            if next_is_joint_dollar
                                || (lang.is_shell() && next_is_adjacent(tokens, pos, p))
                            {
                                new_kind
                            } else {
                                PrevTokenKind::Literal
                            }
                        }
                        TokenAnnotation::PostfixQuestion => {
                            if next_is_joint_dollar {
                                new_kind
                            } else {
                                PrevTokenKind::Punct('?', Spacing::Alone)
                            }
                        }
                        TokenAnnotation::PrefixOp
                        | TokenAnnotation::SymbolColon
                        | TokenAnnotation::SliceColon
                        | TokenAnnotation::ClosurePipeOpen => PrevTokenKind::PrefixOp(ch),
                        TokenAnnotation::ClosurePipeClose => {
                            PrevTokenKind::Punct('|', Spacing::Alone)
                        }
                        TokenAnnotation::NullablePrefix => PrevTokenKind::PrefixOp('?'),
                        TokenAnnotation::DashFlag => PrevTokenKind::PrefixOp(ch),
                        TokenAnnotation::ArrowOp
                        | TokenAnnotation::AssignAdjacent
                        | TokenAnnotation::MethodCallColon
                        | TokenAnnotation::DashSep
                        | TokenAnnotation::SlashSep => PrevTokenKind::PathSep,
                        TokenAnnotation::DotArg => {
                            if p.spacing() == Spacing::Joint {
                                new_kind // Punct('.', Joint) — keeps `..` glued
                            } else {
                                PrevTokenKind::Literal // standalone `.` — allow space after
                            }
                        }
                        TokenAnnotation::SpacedBinaryPunct => PrevTokenKind::Literal,
                        TokenAnnotation::Normal
                            if pos > 0
                                && annotations[pos - 1] == TokenAnnotation::PostfixIncDec
                                && !next_is_joint_dollar =>
                        {
                            PrevTokenKind::Punct(ch, Spacing::Alone)
                        }
                        TokenAnnotation::Normal
                            if ch == ':' && lang.is_swift() && !next_is_joint_dollar =>
                        {
                            PrevTokenKind::Punct(':', Spacing::Alone)
                        }
                        TokenAnnotation::Normal
                            if ch == ':'
                                && lang.is_ruby()
                                && !is_double_colon_start
                                && !prev_is_joint_colon
                                && !prev_is_joint_q =>
                        {
                            PrevTokenKind::Punct(':', Spacing::Alone)
                        }
                        TokenAnnotation::Normal
                            if ch == '!'
                                && lang.is_shell()
                                && !next_is_adjacent(tokens, pos, p) =>
                        {
                            PrevTokenKind::Literal
                        }
                        _ => new_kind,
                    }
                };
            }
            TokenTree::Literal(lit) => {
                maybe_space(
                    formatted.format_mut(),
                    state,
                    PrevTokenKind::Literal,
                    annotation,
                );
                let s = lit.to_string();
                formatted.format_mut().push_str(&s.replace('%', "%%"));
                state.prev = PrevTokenKind::Literal;
            }
            TokenTree::Group(g) => {
                let (open, close) = match g.delimiter() {
                    Delimiter::Parenthesis => ("(", ")"),
                    Delimiter::Bracket => ("[", "]"),
                    Delimiter::Brace => ("{", "}"),
                    Delimiter::None => ("", ""),
                };
                let add_bracket_spaces = policy.pads_shell_test_bracket(tokens, pos, g, annotation);
                let group_start = g.span().start();
                let adjacent_to_prev_specifier = prev_specifier_end.is_some_and(|(line, col)| {
                    group_start.line == line && group_start.column == col
                });
                let annotation = policy.annotate_group(tokens, pos, g, annotation);
                let new_kind = PrevTokenKind::GroupOpen;
                if !(adjacent_to_prev_specifier
                    && matches!(
                        state.prev,
                        PrevTokenKind::Specifier | PrevTokenKind::ParsedSplice
                    ))
                {
                    maybe_space(formatted.format_mut(), state, new_kind, annotation);
                }

                let saved_ctx = state.colon_ctx;
                let saved_ternary_depth = state.ternary_depth;
                state.ternary_depth = 0;
                let inner: Vec<TokenTree> = g.stream().into_iter().collect();
                let group_policy = policy.enter_group(tokens, pos, g, annotation, &inner);
                if group_policy.uses_map_entry_colons() {
                    state.colon_ctx = ColonContext::MapEntry;
                } else if !lang.is_swift()
                    && !lang.is_dart()
                    && !lang.is_php()
                    && g.delimiter() == Delimiter::Parenthesis
                    && pos > 0
                    && let TokenTree::Ident(id) = &tokens[pos - 1]
                    && *id == "for"
                {
                    state.colon_ctx = ColonContext::ForRange;
                }
                if add_bracket_spaces {
                    state.prev = PrevTokenKind::Literal;
                } else {
                    state.prev = PrevTokenKind::GroupOpen;
                }

                if let MacroSpacingPolicy::Dart(dart_ctx) = group_policy
                    && let Some(special_group) = super::dart_groups::format_special_group(
                        dart_ctx,
                        g,
                        &inner,
                        |fragment, fragment_policy| {
                            format_regular_tokens(fragment, lang, fragment_policy)
                        },
                    )
                {
                    match special_group {
                        Ok(arg) => formatted.push_argument(arg),
                        Err(error) => combine(&mut errors, error),
                    }
                    state.colon_ctx = saved_ctx;
                    state.ternary_depth = saved_ternary_depth;
                    state.prev = prev_after_group_close(tokens, annotations, pos, g, lang);
                    state.prev_specifier_end = None;
                    pos += 1;
                    continue;
                }

                if let MacroSpacingPolicy::Shell(shell_ctx) = group_policy
                    && let Some(special_group) = super::shell_groups::format_special_group(
                        shell_ctx,
                        g,
                        &inner,
                        |fragment, fragment_policy| {
                            format_regular_tokens(fragment, lang, fragment_policy)
                        },
                    )
                {
                    match special_group {
                        Ok(arg) => formatted.push_argument(arg),
                        Err(error) => combine(&mut errors, error),
                    }
                    state.colon_ctx = saved_ctx;
                    state.ternary_depth = saved_ternary_depth;
                    state.prev = prev_after_group_close(tokens, annotations, pos, g, lang);
                    state.prev_specifier_end = None;
                    pos += 1;
                    continue;
                }

                if let MacroSpacingPolicy::OCaml(ocaml_ctx) = group_policy
                    && let Some(special_group) = super::ocaml_groups::format_special_group(
                        ocaml_ctx,
                        g,
                        &inner,
                        |fragment, fragment_policy| {
                            format_regular_tokens(fragment, lang, fragment_policy)
                        },
                    )
                {
                    match special_group {
                        Ok(arg) => formatted.push_argument(arg),
                        Err(error) => combine(&mut errors, error),
                    }
                    state.colon_ctx = saved_ctx;
                    state.ternary_depth = saved_ternary_depth;
                    state.prev = prev_after_group_close(tokens, annotations, pos, g, lang);
                    state.prev_specifier_end = None;
                    pos += 1;
                    continue;
                }

                if let Some(layout_spec) = group_policy.layout_spec(g, &inner, open, close) {
                    if !layout_spec.owns_open_delimiter() {
                        formatted.format_mut().push_str(open);
                    }
                    match tokens_to_format_with_policy_and_layout(&inner, lang, group_policy) {
                        Ok(inner_formatted) => formatted.push_layout(inner_formatted, layout_spec),
                        Err(error) => combine(&mut errors, error),
                    }
                    state.colon_ctx = saved_ctx;
                    state.ternary_depth = saved_ternary_depth;
                    state.prev = prev_after_group_close(tokens, annotations, pos, g, lang);
                    state.prev_specifier_end = None;
                    pos += 1;
                    continue;
                }
                let pad_inline_braces = group_policy.pads_inline_braces(tokens, pos, g, &inner);
                formatted.format_mut().push_str(open);
                if pad_inline_braces {
                    formatted.format_mut().push(' ');
                }
                // For parenthesized groups: if the first inner token is on a
                // different line from `(`, emit a newline so content starts on
                // a new line. This matches Go's paren-block behavior.
                // Braces and brackets already have language-specific newline
                // handling via begin_control_flow / block indentation.
                if g.delimiter() == Delimiter::Parenthesis
                    && let Some(first) = inner.first()
                {
                    let open_line = g.span().start().line;
                    let first_line = first.span().start().line;
                    if first_line > open_line {
                        formatted.format_mut().push('\n');
                        state.prev = PrevTokenKind::None;
                    }
                }
                let inner_annotations = annotate_tokens(&inner, lang);
                if let Err(error) = tokens_to_format_inner(
                    &inner,
                    &inner_annotations,
                    formatted,
                    state,
                    lang,
                    group_policy,
                ) {
                    combine(&mut errors, error);
                }

                if g.delimiter() == Delimiter::Parenthesis
                    && let Some(last) = inner.last()
                {
                    let last_line = last.span().end().line;
                    let close_line = g.span().end().line;
                    if close_line > last_line
                        && state.prev == PrevTokenKind::ParsedSplice
                        && !formatted.format().ends_with('\n')
                    {
                        formatted.format_mut().push('\n');
                        state.prev = PrevTokenKind::None;
                    }
                }

                state.colon_ctx = saved_ctx;
                state.ternary_depth = saved_ternary_depth;
                if add_bracket_spaces || (pad_inline_braces && !inner.is_empty()) {
                    formatted.format_mut().push(' ');
                }
                formatted.format_mut().push_str(close);

                // Suppress space after a closing delimiter only when the next
                // span-adjacent token is a legitimate tight follower (e.g. Go
                // `[]byte`, `[]*T`, `[]<-chan T`, casts `(int)x`/`(bool)!x`,
                // chained calls, or non-`$+` interpolations), not a compact
                // binary operator (`arr[0]=1`, `(a+b)*c`, `foo()==bar()`).
                state.prev = prev_after_group_close(tokens, annotations, pos, g, lang);
                state.prev_specifier_end = None;
            }
        }
        pos += 1;
    }

    match errors {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

fn is_rust_for_binder_angle(
    lang: MacroLang,
    tokens: &[TokenTree],
    pos: usize,
    annotation: TokenAnnotation,
) -> bool {
    lang.is_rust()
        && annotation == TokenAnnotation::GenericOpen
        && pos > 0
        && is_ident(&tokens[pos - 1], "for")
        && super::util::is_spans_adjacent(&tokens[pos - 1], &tokens[pos])
}

fn prev_after_group_close(
    tokens: &[TokenTree],
    annotations: &[TokenAnnotation],
    pos: usize,
    g: &proc_macro2::Group,
    lang: MacroLang,
) -> PrevTokenKind {
    let Some(next) = tokens.get(pos + 1) else {
        return PrevTokenKind::Literal;
    };
    let group_end = g.span().end();
    let next_start = next.span().start();
    if group_end.line != next_start.line || group_end.column != next_start.column {
        return PrevTokenKind::Literal;
    }
    if lang.is_php()
        && (super::php_groups::is_php_cast_group(tokens, pos, g)
            || matches!(next, TokenTree::Group(ng) if ng.delimiter() == Delimiter::Brace))
    {
        return PrevTokenKind::Literal;
    }
    let is_tight_follower = match next {
        TokenTree::Ident(_) | TokenTree::Literal(_) | TokenTree::Group(_) => true,
        TokenTree::Punct(p) => match p.as_char() {
            '$' => !matches!(
                tokens.get(pos + 2),
                Some(TokenTree::Punct(after)) if after.as_char() == '+'
            ),
            '!' => {
                !(p.spacing() == Spacing::Joint
                    && matches!(
                        tokens.get(pos + 2),
                        Some(TokenTree::Punct(np)) if matches!(np.as_char(), '=' | '~')
                    ))
            }
            '~' => {
                lang != MacroLang::Lua
                    && !(p.spacing() == Spacing::Joint
                        && matches!(
                            tokens.get(pos + 2),
                            Some(TokenTree::Punct(np)) if np.as_char() == '='
                        ))
            }
            '*' if lang == MacroLang::Go && is_go_type_bracket(tokens, annotations, pos, g) => {
                tokens.get(pos + 2).is_some_and(|after| {
                    let star_end = p.span().end();
                    let after_start = after.span().start();
                    star_end.line == after_start.line
                        && star_end.column == after_start.column
                        && match after {
                            TokenTree::Ident(_) => true,
                            TokenTree::Group(ag) => ag.delimiter() == Delimiter::Bracket,
                            TokenTree::Punct(ap) if ap.as_char() == '*' => true,
                            TokenTree::Punct(ap) if ap.as_char() == '$' => !matches!(
                                tokens.get(pos + 3),
                                Some(TokenTree::Punct(after_dollar))
                                    if after_dollar.as_char() == '+'
                            ),
                            _ => false,
                        }
                })
            }
            '<' if lang == MacroLang::Go && is_go_type_bracket(tokens, annotations, pos, g) => {
                p.spacing() == Spacing::Joint
                    && matches!(
                        tokens.get(pos + 2),
                        Some(TokenTree::Punct(dash))
                            if dash.as_char() == '-' && dash.spacing() == Spacing::Alone
                    )
                    && tokens.get(pos + 3).is_some_and(|t| is_ident(t, "chan"))
            }
            '*' | '-' | '&' | '+'
                if lang == MacroLang::C
                    && super::c_groups::is_c_cast_before_unary_op(tokens, pos) =>
            {
                true
            }
            '/' | ':' if lang.is_shell() && is_shell_expansion_group(tokens, pos, g) => true,
            _ => false,
        },
    };
    if is_tight_follower {
        PrevTokenKind::GroupOpen
    } else {
        PrevTokenKind::Literal
    }
}

fn is_shell_expansion_group(tokens: &[TokenTree], pos: usize, g: &proc_macro2::Group) -> bool {
    g.delimiter() == Delimiter::Brace
        || (g.delimiter() == Delimiter::Parenthesis
            && pos > 0
            && matches!(
                &tokens[pos - 1],
                TokenTree::Punct(pp) if pp.as_char() == '$'
            ))
}

fn is_joint_dollar_following(tokens: &[TokenTree], pos: usize, p: &proc_macro2::Punct) -> bool {
    p.spacing() == Spacing::Joint
        && next_is_adjacent(tokens, pos, p)
        && matches!(
            tokens.get(pos + 1),
            Some(TokenTree::Punct(next_p)) if next_p.as_char() == '$'
        )
        && !matches!(
            tokens.get(pos + 2),
            Some(TokenTree::Punct(after_dollar)) if after_dollar.as_char() == '+'
        )
}

fn next_is_adjacent(tokens: &[TokenTree], pos: usize, p: &proc_macro2::Punct) -> bool {
    tokens.get(pos + 1).is_some_and(|next| {
        let cur_end = p.span().end();
        let next_start = next.span().start();
        cur_end.line == next_start.line && cur_end.column == next_start.column
    })
}

fn fail_with(errors: &mut Option<syn::Error>, error: syn::Error) -> syn::Error {
    match errors.take() {
        Some(mut existing) => {
            existing.combine(error);
            existing
        }
        None => error,
    }
}

fn preserves_newline_before_inline_meta(tokens: &[TokenTree], pos: usize) -> bool {
    if pos + 1 >= tokens.len() || !matches!(&tokens[pos], TokenTree::Punct(p) if p.as_char() == '$')
    {
        return false;
    }

    if is_ident(&tokens[pos + 1], "for") {
        return true;
    }

    if is_ident(&tokens[pos + 1], "if") {
        return !matches!(
            pos.checked_sub(1).and_then(|prev| tokens.get(prev)),
            Some(TokenTree::Punct(p)) if p.as_char() == '='
        );
    }

    false
}

/// Split `$join(sep, iter)` arguments on the first top-level comma.
pub(super) fn split_join_args(group: &proc_macro2::Group) -> syn::Result<(syn::Expr, syn::Expr)> {
    let tokens: Vec<TokenTree> = group.stream().into_iter().collect();
    let mut split_pos = None;

    for (i, tt) in tokens.iter().enumerate() {
        if let TokenTree::Punct(p) = tt
            && p.as_char() == ','
        {
            split_pos = Some(i);
            break;
        }
    }

    let split_pos = match split_pos {
        Some(p) => p,
        None => {
            return Err(syn::Error::new(
                group.span(),
                "$join requires two arguments separated by comma: $join(sep, iter)",
            ));
        }
    };

    let sep_tokens: TokenStream = tokens[..split_pos].iter().cloned().collect();
    let iter_tokens: TokenStream = tokens[split_pos + 1..].iter().cloned().collect();

    if sep_tokens.is_empty() {
        return Err(syn::Error::new(
            group.span(),
            "$join separator expression cannot be empty",
        ));
    }
    if iter_tokens.is_empty() {
        return Err(syn::Error::new(
            group.span(),
            "$join iterable expression cannot be empty",
        ));
    }

    let separator = parse_expr(sep_tokens, "$join separator", group.span());
    let iterable = parse_expr(iter_tokens, "$join iterable", group.span());
    match (separator, iterable) {
        (Ok(separator), Ok(iterable)) => Ok((separator, iterable)),
        (Err(mut first), Err(second)) => {
            first.combine(second);
            Err(first)
        }
        (Err(error), Ok(_)) | (Ok(_), Err(error)) => Err(error),
    }
}

#[cfg(test)]
#[path = "format_tests.rs"]
mod tests;
