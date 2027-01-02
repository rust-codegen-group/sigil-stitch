use proc_macro2::{Delimiter, Spacing, TokenTree};

use super::MacroLang;
use super::brace_classifier::{self, BraceKind};
use super::directives::{parse_for_components, parse_if_components};
use super::format::{tokens_to_format, tokens_to_format_with_policy};
use super::intent::classify_branch;
use super::parse_body;
use super::recovery::{LineBoundary, Recovered, combine, line_boundary};
use super::rust_interpolation::{parse_expr, parse_string_expr};
use super::spacing::MacroSpacingPolicy;
use super::statement_policy::StatementPolicy;
use super::util::{
    is_ident, is_only_inline_comments, is_semicolon, skip_inline_comments,
    skip_inline_comments_same_line,
};
use crate::ir::{
    Branch, BranchIntent, ControlFlowEnding, QuoteArg, Statement, TrailingControlClause,
};

pub(super) fn parse_one_statement(
    tokens: &[TokenTree],
    start: usize,
    lang: MacroLang,
    policy: MacroSpacingPolicy,
) -> Result<(Statement, usize), StatementRecoveryOutcome> {
    // Check for $comment(...) at current position.
    if let Some((comment_text, next)) = try_parse_comment(tokens, start)? {
        return Ok((Statement::Comment(comment_text), next));
    }

    // Check for $attr(...) at current position.
    if let Some((attr_text, next)) = try_parse_attr(tokens, start)? {
        return Ok((Statement::Attr(attr_text), next));
    }

    // Check for $> or $< at current position.
    if let Some((stmt, next)) = try_parse_indent_directive(tokens, start) {
        return Ok((stmt, next));
    }

    // Check for $C_each(expr) at current position.
    if let Some((stmt, next)) = try_parse_splice_each(tokens, start)? {
        return Ok((stmt, next));
    }

    // Check for $if(cond) { ... } [$else_if(cond) { ... }] [$else { ... }]
    if let Some(recovered) = try_parse_meta_if(tokens, start, lang, policy)? {
        return recovered
            .value
            .map(|statement| (statement, recovered.next_pos))
            .map_err(|error| StatementRecoveryOutcome::recovered(error, recovered.next_pos));
    }

    // Check for $for(pat in expr) { ... }
    if let Some((stmt, next)) = try_parse_meta_for(tokens, start, lang, policy)? {
        return Ok((stmt, next));
    }

    // Check for $let(binding);
    if let Some((stmt, next)) = try_parse_meta_let(tokens, start)? {
        return Ok((stmt, next));
    }

    // Collect tokens for this statement, looking for `;` or a brace group.
    let mut pos = start;
    let mut collected: Vec<TokenTree> = Vec::new();
    let mut prev_end_line: Option<usize> = None;

    // Track whether we're inside a control-flow header that allows embedded
    // semicolons (Go: `if init; cond {`, `for init; cond; post {`,
    // `switch init; expr {`). Semicolons before the opening `{` are part of
    // the header, not statement terminators.
    let mut in_cf_header = false;

    while pos < tokens.len() {
        let tt = &tokens[pos];
        let in_preprocessor = (lang.is_c()
            && super::c_groups::is_preprocessor_directive(&collected))
            || (lang.is_cpp()
                && matches!(collected.first(), Some(TokenTree::Punct(p)) if p.as_char() == '#'));

        if collected.is_empty()
            && let TokenTree::Ident(id) = tt
        {
            let s = id.to_string();
            if matches!(s.as_str(), "if" | "for" | "switch")
                || (lang.is_shell() && matches!(s.as_str(), "while" | "until" | "select"))
            {
                in_cf_header = true;
            }
        }

        // Check for `;` — statement terminator, unless inside a CF header, a
        // Ruby `do |x; tmp|` block-local parameter list, a C/C++ preprocessor
        // directive line (e.g. `#define ASSIGN(a, b) a = 1; b = 2`), or a
        // Bash/Zsh `case` terminator (`;;`, `;&`, `;;&`, Zsh `;|`).
        // (Any trailing `$+` in collected is handled by tokens_to_format_inner.)
        let in_ruby_do_block_params =
            lang.is_ruby() && super::ruby_groups::is_ruby_do_param_semicolon(tokens, start, pos);
        let in_shell_case_terminator =
            lang.is_shell() && super::shell_groups::is_shell_case_terminator(tokens, pos);
        if is_semicolon(tt)
            && !in_cf_header
            && !in_preprocessor
            && !in_ruby_do_block_params
            && !in_shell_case_terminator
        {
            let formatted = tokens_to_format_with_policy(&collected, lang, policy)?;
            return Ok((Statement::Terminated(formatted), pos + 1));
        }

        // Check for brace group — potential control flow (skip inside C/C++
        // preprocessor lines such as `#define DO_STEP(x) do { step(x); } while (0)`).
        if let TokenTree::Group(g) = tt
            && g.delimiter() == Delimiter::Brace
            && !in_preprocessor
        {
            let statement_policy = StatementPolicy::for_language(lang);
            // Look ahead: if next token is `;`, this is NOT control flow
            // (it's an object literal or struct init in a statement),
            // UNLESS the preceding tokens indicate control flow AND the
            // body looks like a multi-statement block.
            let next = pos + 1;
            let next_after_comments = skip_inline_comments(tokens, next);
            let is_c_multiline_type_def = lang.is_c()
                && super::c_groups::is_c_type_def_header(&collected)
                && g.span().start().line != g.span().end().line;
            let is_cpp_block_decl_or_lambda = lang.is_cpp()
                && (super::cpp_groups::is_cpp_type_declaration_header(&collected)
                    || super::cpp_groups::is_cpp_lambda_header(&collected));
            let is_lua_table_semi = lang.is_lua()
                && next_after_comments < tokens.len()
                && is_semicolon(&tokens[next_after_comments])
                && super::lua_groups::is_lua_table_brace(&collected, g, &tokens[pos + 1..]);
            let is_lua_control_flow_brace = lang.is_lua()
                && !is_lua_table_semi
                && !super::util::ends_with_sigil_directive(&collected)
                && brace_classifier::looks_like_control_flow_header(&collected, lang);
            let ruby_semi_kind = (lang.is_ruby()
                && next_after_comments < tokens.len()
                && is_semicolon(&tokens[next_after_comments]))
            .then(|| {
                if super::ruby_groups::is_ruby_brace_block(&collected, g) {
                    BraceKind::ControlFlow
                } else {
                    super::ruby_groups::classify_ruby_brace(&collected, g, &tokens[pos + 1..])
                }
            });
            let is_ruby_literal_semi = matches!(ruby_semi_kind, Some(BraceKind::Literal));
            let is_ruby_control_flow_brace = matches!(ruby_semi_kind, Some(BraceKind::ControlFlow));
            let is_swift_multiline_brace = lang.is_swift()
                && !super::util::ends_with_sigil_directive(&collected)
                && super::swift_groups::is_swift_multiline_brace_block(g);
            let is_kotlin_multiline_block =
                lang.is_kotlin() && super::kotlin_groups::is_kotlin_multiline_block(&collected, g);
            let is_scala_multiline_block =
                lang.is_scala() && super::scala_groups::is_scala_multiline_block(&collected, g);
            let is_csharp_block_semi = lang.is_csharp()
                && super::csharp_groups::is_csharp_block_before_semicolon(&collected, g);
            let is_dart_collection_semi = lang.is_dart()
                && next_after_comments < tokens.len()
                && is_semicolon(&tokens[next_after_comments])
                && super::dart_groups::is_dart_collection_brace(&collected, g);
            let is_dart_expression_block = lang.is_dart()
                && !is_dart_collection_semi
                && super::dart_groups::is_dart_expression_block(&collected, g);
            let is_shell_param_expansion = lang.is_shell()
                && super::shell_groups::is_shell_param_expansion_brace(&collected, g);
            let is_shell_control_flow_brace = lang.is_shell()
                && !is_shell_param_expansion
                && !super::util::ends_with_sigil_directive(&collected)
                && super::shell_groups::is_shell_control_flow_header(&collected, lang);
            let is_php_block_semi =
                lang.is_php() && super::php_groups::is_php_block_before_semicolon(&collected, g);
            let is_ocaml_control_flow_brace = lang.is_ocaml()
                && !super::util::ends_with_sigil_directive(&collected)
                && super::ocaml_groups::is_ocaml_control_flow_header(&collected);
            let is_ocaml_record_semi = lang.is_ocaml()
                && next_after_comments < tokens.len()
                && is_semicolon(&tokens[next_after_comments])
                && !is_ocaml_control_flow_brace;
            if next_after_comments < tokens.len()
                && is_semicolon(&tokens[next_after_comments])
                && !is_c_multiline_type_def
                && !is_cpp_block_decl_or_lambda
                && !is_lua_control_flow_brace
                && !is_ruby_control_flow_brace
                && !is_swift_multiline_brace
                && !is_kotlin_multiline_block
                && !is_scala_multiline_block
                && !is_csharp_block_semi
                && !is_dart_expression_block
                && !is_shell_control_flow_brace
                && !is_php_block_semi
                && !is_ocaml_control_flow_brace
                && (is_shell_param_expansion
                    || !brace_classifier::looks_like_control_flow_header(&collected, lang)
                    || !brace_classifier::should_be_block_or_multiline(g)
                    || (lang.is_c() && super::c_groups::is_c_literal_brace(&collected, g))
                    || is_lua_table_semi
                    || is_ruby_literal_semi
                    || is_dart_collection_semi
                    || is_ocaml_record_semi)
            {
                // When the body contains statement-level markers, the brace
                // must be recursively parsed so $C_each/$for/$if are recognized.
                // Fall through to the classify() path instead of inlining.
                if brace_classifier::has_statement_marker(g) {
                    if next_after_comments == next {
                        // Expression brace with statement markers:
                        // e.g., `return { $C_each(items); };`
                        // Recursively parse the body and inline as %L + ParsedBlock.
                        // The `;` at pos+1 is the statement terminator (consumed below
                        // by the normal semicolon path — we skip it via pos+2).
                        let formatted =
                            handle_expression_brace_with_markers(&collected, g, lang, policy)?;
                        return Ok((Statement::Terminated(formatted), pos + 2));
                    }
                } else {
                    // Part of a statement: `const x = { ... };` or `let c = Cfg { ... } $comment("...");`
                    collected.push(tt.clone());
                    prev_end_line = Some(tt.span().end().line);
                    pos += 1;
                    continue;
                }
            }

            // Look ahead: if next token is `=` (alone), this is a destructuring
            // pattern, not control flow (e.g. `const { name, age } = person;`).
            let is_destructuring_brace = next < tokens.len()
                && (matches!(
                    &tokens[next],
                    TokenTree::Punct(eq_p)
                        if eq_p.as_char() == '=' && eq_p.spacing() == Spacing::Alone
                ) || statement_policy
                    .is_typed_destructuring_brace(&collected, &tokens[next..]));
            if is_destructuring_brace {
                collected.push(tt.clone());
                prev_end_line = Some(tt.span().end().line);
                pos += 1;
                continue;
            }

            // (Any trailing `$+` in collected is handled by tokens_to_format_inner.)

            // Distinguish control-flow `{` from literal `{` (e.g., Lua tables).
            // Brace languages always use `{` for blocks, but end-delimited
            // languages (Lua, Ruby, Elixir) use `{` for table/hash literals
            // and can only detect control flow from surrounding keywords.
            // Delegated to `brace_classifier` for the heuristic logic.
            if lang.is_swift()
                && !super::util::ends_with_sigil_directive(&collected)
                && let Some((stmt, next_pos)) =
                    try_parse_swift_multiline_closure(&collected, g, pos, tokens, lang, policy)?
            {
                return Ok((stmt, next_pos));
            }
            if lang.is_scala()
                && !super::util::ends_with_sigil_directive(&collected)
                && let Some((stmt, next_pos)) =
                    try_parse_scala_multiline_lambda(&collected, g, pos, tokens, lang, policy)?
            {
                return Ok((stmt, next_pos));
            }
            if lang.is_ruby()
                && !super::util::ends_with_sigil_directive(&collected)
                && let Some((stmt, next_pos)) =
                    try_parse_ruby_brace_block(&collected, g, pos, tokens, lang, policy)?
            {
                return Ok((stmt, next_pos));
            }
            match brace_classifier::classify(&collected, g, &tokens[pos + 1..], lang) {
                BraceKind::Literal => {
                    collected.push(tt.clone());
                    if lang.is_csharp() && g.stream().is_empty() {
                        let comment_end =
                            skip_inline_comments_same_line(tokens, pos + 1, tt.span().end().line);
                        if super::csharp_groups::is_csharp_empty_branch_before_chain(
                            &collected,
                            &tokens[comment_end..],
                        ) {
                            collected.extend_from_slice(&tokens[pos + 1..comment_end]);
                            let formatted = tokens_to_format_with_policy(&collected, lang, policy)?;
                            return Ok((Statement::Line(formatted), comment_end));
                        }
                    }
                    prev_end_line = Some(tt.span().end().line);
                    pos += 1;
                    continue;
                }
                BraceKind::ControlFlow => {}
            }

            // PHP type declarations (`class`, `interface`, `trait`, `enum`)
            // and named functions/methods use PER-CS 2.0 Allman / multiline-K&R
            // opening braces via `Statement::BraceBlock`, keeping `Php::render_block_open`
            // on K&R ` {` for control flow, closures, and anonymous classes.
            if lang.is_php() && super::php_groups::is_php_allman_declaration_header(&collected) {
                let mut errors = None;
                let header = match super::php_groups::format_declaration_header(
                    &collected,
                    |fragment, fragment_policy| {
                        tokens_to_format_with_policy(fragment, lang, fragment_policy)
                    },
                ) {
                    Ok(header) => header,
                    Err(error) => {
                        combine(&mut errors, error);
                        crate::ir::FormattedCode::new()
                    }
                };
                let body_tokens: Vec<TokenTree> = g.stream().into_iter().collect();
                let body = match parse_body(&body_tokens, lang, policy) {
                    Ok(body) => body,
                    Err(error) => {
                        combine(&mut errors, error);
                        Vec::new()
                    }
                };
                let mut next_pos = pos + 1;
                if next_pos < tokens.len() && is_semicolon(&tokens[next_pos]) {
                    next_pos += 1;
                }
                if let Some(error) = errors {
                    return Err(StatementRecoveryOutcome::recovered(error, next_pos));
                }
                return Ok((Statement::BraceBlock { header, body }, next_pos));
            }

            // Control flow detected (if/for/while/function/class).
            let (stmt, mut next_pos) =
                parse_control_flow(tokens, &collected, g, pos, lang, policy)?;
            // Expression-level control flow (e.g., `match` in PHP/Rust, a Rust
            // value-producing `let x = if ... { ... };`, an ECMAScript arrow /
            // function expression `const greet = (name) => { ... };`, a C
            // semicolon-terminated type block, a C++
            // `class`/`struct`/`union`/`enum` declaration, or a Java block
            // lambda / anonymous class `Runnable r = () -> { ... };`) should
            // emit a trailing statement terminator when `;` is present in source.
            // Guard C++ `BranchIntent::Lambda` OUTSIDE `is_expression_cf`:
            // `Cpp::try_rewrite_nodes` already turns `BlockCloseIntent::Lambda`
            // into `};`, so even a lambda whose header contains `match` must
            // never also emit `ControlFlowEnding::Semicolon`.
            let (first_intent, has_trailing_clause) = match &stmt {
                Statement::ControlFlow { branches, ending } => (
                    branches.first().map(|branch| branch.intent),
                    matches!(ending, ControlFlowEnding::TrailingClause(_)),
                ),
                _ => (None, false),
            };
            let is_cpp_lambda = lang.is_cpp() && first_intent == Some(BranchIntent::Lambda);
            let is_expression_cf = !has_trailing_clause
                && !is_cpp_lambda
                && if lang.is_cpp() {
                    super::cpp_groups::is_cpp_type_declaration_header(&collected)
                } else if lang.is_dart() {
                    super::dart_groups::is_dart_expression_control_flow(&collected)
                } else if lang.is_php() {
                    super::php_groups::is_php_expression_control_flow(&collected)
                } else {
                    collected
                        .iter()
                        .any(|tt| is_ident(tt, "match") || is_ident(tt, "switch"))
                        || (lang.is_rust() && is_rust_expression_control_flow(&collected))
                        || (lang.is_ecmascript()
                            && is_ecmascript_expression_control_flow(&collected))
                        || (lang.is_c() && super::c_groups::is_c_type_def_header(&collected))
                        || (lang.is_csharp()
                            && super::csharp_groups::is_csharp_expression_control_flow(&collected))
                        || (lang.is_java() && is_java_expression_control_flow(&collected))
                };
            let close_line = tokens[next_pos - 1].span().end().line;
            let comment_end = if !has_trailing_clause && is_expression_cf {
                skip_inline_comments_same_line(tokens, next_pos, close_line)
            } else {
                next_pos
            };
            let has_semi = !has_trailing_clause
                && comment_end < tokens.len()
                && is_semicolon(&tokens[comment_end]);
            let stmt = if let Statement::ControlFlow { branches, ending } = stmt {
                let ending = if has_trailing_clause {
                    ending
                } else if is_expression_cf && has_semi && comment_end > next_pos {
                    let code =
                        tokens_to_format_with_policy(&tokens[next_pos..comment_end], lang, policy)?;
                    next_pos = comment_end + 1;
                    ControlFlowEnding::TrailingClause(TrailingControlClause {
                        code,
                        terminated: true,
                    })
                } else if is_expression_cf && has_semi {
                    next_pos = comment_end + 1;
                    ControlFlowEnding::Semicolon
                } else {
                    // Always consume trailing `;` — it's a DSL statement terminator,
                    // not target-language syntax.
                    if next_pos < tokens.len() && is_semicolon(&tokens[next_pos]) {
                        next_pos += 1;
                    }
                    ControlFlowEnding::Default
                };
                Statement::ControlFlow { branches, ending }
            } else {
                stmt
            };
            return Ok((stmt, next_pos));
        }

        // Check for paren group — potential declaration block (Go: const, var, import, type).
        if let TokenTree::Group(g) = tt
            && g.delimiter() == Delimiter::Parenthesis
            && is_paren_block_start(&collected, lang)
        {
            let (stmt, next_pos) = parse_paren_block(&collected, g, pos, lang, policy)?;
            return Ok((stmt, next_pos));
        }

        // Line-break detection: split statement when tokens span multiple lines.
        // In OCaml, a new line starting with `|>` continues the preceding pipe chain,
        // and a standalone `in` line closes a preceding `let ... = <rhs>` binding.
        let ocaml_continuation = lang.is_ocaml()
            && !collected.is_empty()
            && prev_end_line.is_some_and(|line| tokens[pos].span().start().line > line)
            && (super::ocaml_groups::starts_with_ocaml_pipe(tokens, pos)
                || super::ocaml_groups::continues_ocaml_let_with_in(&collected, tokens, pos));
        if !ocaml_continuation {
            match line_boundary(tokens, pos, &collected, prev_end_line) {
                LineBoundary::Continue => {}
                LineBoundary::ContinueWithoutMarker => {
                    collected.pop();
                    collected.pop();
                }
                LineBoundary::Split => {
                    let formatted = tokens_to_format_with_policy(&collected, lang, policy)
                        .map_err(|error| StatementRecoveryOutcome::recovered(error, pos))?;
                    return Ok((Statement::Line(formatted), pos));
                }
            }
        }

        collected.push(tt.clone());
        prev_end_line = Some(tt.span().end().line);
        pos += 1;
    }

    // End of input without `;` — emit as a Line.
    // Strip here (not just in tokens_to_format_inner) so a bare `$+` yields
    // an empty `collected` → `BlankLine` instead of `Line { format: "" }`.
    strip_trailing_continuation(&mut collected);
    if collected.is_empty() {
        Ok((Statement::BlankLine, pos))
    } else {
        let formatted = tokens_to_format_with_policy(&collected, lang, policy)
            .map_err(|error| StatementRecoveryOutcome::recovered(error, pos))?;
        Ok((Statement::Line(formatted), pos))
    }
}

#[derive(Debug)]
pub(super) struct StatementRecoveryOutcome {
    pub(super) error: syn::Error,
    pub(super) next_pos: Option<usize>,
}

impl StatementRecoveryOutcome {
    fn recovered(error: syn::Error, next_pos: usize) -> Self {
        Self {
            error,
            next_pos: Some(next_pos),
        }
    }
}

impl From<syn::Error> for StatementRecoveryOutcome {
    fn from(error: syn::Error) -> Self {
        Self {
            error,
            next_pos: None,
        }
    }
}

/// Parse a control-flow chain after target-owned statement preparation.
fn parse_control_flow(
    tokens: &[TokenTree],
    condition_tokens: &[TokenTree],
    first_brace: &proc_macro2::Group,
    brace_pos: usize,
    lang: MacroLang,
    policy: MacroSpacingPolicy,
) -> Result<(Statement, usize), syn::Error> {
    let mut errors = None;
    let statement_policy = StatementPolicy::for_language(lang);
    let header_policy = policy.for_control_header(lang);
    let normalized_condition = statement_policy.normalize_control_header(condition_tokens);
    let condition = match tokens_to_format_with_policy(&normalized_condition, lang, header_policy) {
        Ok(condition) => condition,
        Err(error) => {
            combine(&mut errors, error);
            crate::ir::FormattedCode::new()
        }
    };
    let intent = classify_branch(&normalized_condition, lang);
    let body_tokens: Vec<TokenTree> = first_brace.stream().into_iter().collect();
    let body_policy = if lang.is_go() {
        MacroSpacingPolicy::for_language(lang)
    } else {
        policy
    };
    let mut body = match parse_body(&body_tokens, lang, body_policy) {
        Ok(body) => body,
        Err(error) => {
            combine(&mut errors, error);
            Vec::new()
        }
    };
    if lang.is_c()
        && normalized_condition
            .first()
            .is_some_and(|t| is_ident(t, "switch"))
    {
        body = super::stmt_rewrite::rewrite_c_switch_body(body);
    } else if lang.is_swift() && super::swift_groups::is_swift_switch_header(&normalized_condition)
    {
        body = super::stmt_rewrite::rewrite_swift_switch_body(body);
    } else if lang.is_csharp()
        && super::csharp_groups::is_csharp_switch_statement_header(&normalized_condition)
    {
        body = super::stmt_rewrite::rewrite_csharp_switch_body(body);
    } else if lang.is_dart()
        && super::dart_groups::is_dart_switch_statement_header(&normalized_condition)
    {
        body = super::stmt_rewrite::rewrite_dart_switch_body(body);
    } else if lang.is_ruby() && super::ruby_groups::is_ruby_case_header(&normalized_condition) {
        body = super::stmt_rewrite::rewrite_ruby_case_body(body);
    } else if lang.is_shell() && intent == BranchIntent::Case {
        body = super::stmt_rewrite::rewrite_shell_case_body(body);
    } else if lang.is_php()
        && super::php_groups::is_php_switch_statement_header(&normalized_condition)
    {
        body = super::stmt_rewrite::rewrite_php_switch_body(body);
    } else if lang.is_ocaml()
        && super::ocaml_groups::is_ocaml_standalone_match_or_try_header(&normalized_condition)
    {
        body = super::stmt_rewrite::rewrite_ocaml_match_body(body);
    }

    let mut branches = vec![Branch {
        condition,
        body,
        intent,
    }];

    let mut pos = brace_pos + 1;

    // Check for else / catch / finally chain.
    while pos < tokens.len() {
        let is_else = is_ident(&tokens[pos], "else")
            && !(lang.is_kotlin() && super::util::is_thin_arrow_at(tokens, pos + 1));
        let is_elseif = is_ident(&tokens[pos], "elseif");
        let is_elif = is_ident(&tokens[pos], "elif");
        let is_elsif = is_ident(&tokens[pos], "elsif");
        let is_cpp_catch = lang.is_cpp()
            && branches
                .first()
                .is_some_and(|branch| branch.intent == BranchIntent::Try)
            && is_ident(&tokens[pos], "catch");
        let is_elif_like = is_elseif || is_elif || is_elsif;
        let is_try_catch_clause = (lang.is_java()
            || lang.is_kotlin()
            || lang.is_scala()
            || lang.is_csharp()
            || lang.is_php())
            && is_ident(&tokens[pos], "catch");
        let is_finally_clause = (lang.is_java()
            || lang.is_kotlin()
            || lang.is_scala()
            || lang.is_csharp()
            || lang.is_php())
            && is_ident(&tokens[pos], "finally");
        let is_scala_yield_block = lang.is_scala()
            && branches.len() == 1
            && super::scala_groups::is_scala_for_header(&normalized_condition)
            && is_ident(&tokens[pos], "yield")
            && matches!(
                tokens.get(skip_inline_comments(tokens, pos + 1)),
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace
            );
        let is_dart_try = lang.is_dart()
            && branches
                .first()
                .is_some_and(|branch| branch.intent == BranchIntent::Try);
        let is_dart_on = is_dart_try && is_ident(&tokens[pos], "on");
        let is_dart_catch = is_dart_try && is_ident(&tokens[pos], "catch");
        let is_dart_finally = is_dart_try && is_ident(&tokens[pos], "finally");
        let is_swift_catch = lang.is_swift()
            && branches
                .first()
                .is_some_and(|branch| branch.intent == BranchIntent::Do)
            && is_ident(&tokens[pos], "catch");
        let ruby_allows_rescue = lang.is_ruby()
            && super::ruby_groups::can_have_ruby_rescue_clause(&normalized_condition);
        let is_ruby_rescue = ruby_allows_rescue && is_ident(&tokens[pos], "rescue");
        let is_ruby_ensure = ruby_allows_rescue && is_ident(&tokens[pos], "ensure");

        if lang.is_csharp()
            && (is_else || is_try_catch_clause || is_finally_clause)
            && super::csharp_groups::next_branch_brace_is_empty(tokens, pos + 1)
        {
            break;
        }

        if is_else
            || is_elif_like
            || is_cpp_catch
            || is_try_catch_clause
            || is_finally_clause
            || is_scala_yield_block
            || is_dart_on
            || is_dart_catch
            || is_dart_finally
            || is_swift_catch
            || is_ruby_rescue
            || is_ruby_ensure
        {
            let kw_span = tokens[pos].span();
            let keyword: String = tokens[pos].to_string();
            pos += 1; // consume keyword

            // For bare `else`/`finally`, bare Swift/Scala/C# `catch`, Ruby
            // `rescue`/`ensure`, and Scala `for { ... } yield { ... }` with no
            // condition tokens, use keyword as-is. For `elseif`/`elif`/`elsif`/
            // patterned `catch`/`on`/`rescue`, collect tokens until `{` as condition.
            let is_bare_keyword = is_else
                || is_finally_clause
                || is_dart_finally
                || is_swift_catch
                || is_ruby_rescue
                || is_ruby_ensure
                || ((lang.is_scala() || lang.is_csharp()) && is_try_catch_clause)
                || is_scala_yield_block;

            // Collect tokens until we find a brace group.
            let mut else_condition_tokens: Vec<TokenTree> = Vec::new();
            let mut found_brace = false;

            while pos < tokens.len() {
                if let TokenTree::Group(g) = &tokens[pos]
                    && g.delimiter() == Delimiter::Brace
                    && !(lang.is_shell()
                        && super::shell_groups::is_shell_branch_header_literal_brace(
                            &else_condition_tokens,
                            g,
                            &tokens[pos + 1..],
                        ))
                {
                    if lang.is_ruby()
                        && super::ruby_groups::is_ruby_branch_condition_brace(
                            is_bare_keyword,
                            &else_condition_tokens,
                            g,
                            &tokens[pos + 1..],
                        )
                    {
                        else_condition_tokens.push(tokens[pos].clone());
                        pos += 1;
                        continue;
                    }
                    let normalized_condition_tokens = statement_policy
                        .normalize_branch_condition(&else_condition_tokens, is_elif_like);
                    let bare_keyword_with_comments = is_bare_keyword
                        && !else_condition_tokens.is_empty()
                        && is_only_inline_comments(&else_condition_tokens);
                    let branch_header_policy = if lang.is_php() && is_try_catch_clause {
                        MacroSpacingPolicy::for_php_catch_header()
                    } else {
                        header_policy
                    };
                    let mut condition = if normalized_condition_tokens.is_empty() {
                        crate::ir::FormattedCode::new()
                    } else {
                        match tokens_to_format_with_policy(
                            &normalized_condition_tokens,
                            lang,
                            branch_header_policy,
                        ) {
                            Ok(condition) => condition,
                            Err(error) => {
                                combine(&mut errors, error);
                                crate::ir::FormattedCode::new()
                            }
                        }
                    };
                    let body_toks: Vec<TokenTree> = g.stream().into_iter().collect();
                    let body = match parse_body(&body_toks, lang, body_policy) {
                        Ok(body) => body,
                        Err(error) => {
                            combine(&mut errors, error);
                            Vec::new()
                        }
                    };
                    let prefix = if is_else { "else" } else { keyword.as_str() };
                    if condition.format().is_empty() {
                        condition.format_mut().push_str(prefix);
                    } else if bare_keyword_with_comments
                        && header_policy.inline_comment_suffix().is_some()
                    {
                        // Deferred line suffixes carry their own leading spacing so
                        // `else` / `finally` stays tight before `{` or `:`.
                        condition.format_mut().insert_str(0, prefix);
                    } else {
                        condition.format_mut().insert_str(0, &format!("{prefix} "));
                    }

                    let branch_intent = if is_cpp_catch
                        || is_try_catch_clause
                        || is_finally_clause
                        || is_scala_yield_block
                        || is_dart_on
                        || is_dart_catch
                        || is_dart_finally
                        || is_swift_catch
                        || is_ruby_rescue
                        || is_ruby_ensure
                    {
                        BranchIntent::Generic
                    } else if is_elif_like {
                        BranchIntent::ElseIf
                    } else if else_condition_tokens.is_empty() || bare_keyword_with_comments {
                        BranchIntent::Else
                    } else {
                        match classify_branch(&normalized_condition_tokens, lang) {
                            BranchIntent::If => BranchIntent::ElseIf,
                            other => other,
                        }
                    };

                    branches.push(Branch {
                        condition,
                        body,
                        intent: branch_intent,
                    });
                    pos += 1;
                    found_brace = true;
                    break;
                }
                else_condition_tokens.push(tokens[pos].clone());
                pos += 1;
            }

            if !found_brace {
                let message = if is_dart_on || is_dart_catch || is_dart_finally {
                    "expected `{` after `on`/`catch`/`finally`"
                } else if is_ruby_rescue || is_ruby_ensure {
                    "expected `{` after `rescue`/`ensure`"
                } else if is_try_catch_clause || is_finally_clause {
                    "expected `{` after `catch`/`finally`"
                } else if is_cpp_catch || is_swift_catch {
                    "expected `{` after `catch`"
                } else {
                    "expected `{` after `else`/`elseif`/`elif`/`elsif`"
                };
                combine(&mut errors, syn::Error::new(kw_span, message));
                break;
            }
        } else {
            break;
        }
    }

    let (ending, pos) = if lang.is_c() && branches.len() == 1 {
        super::c_groups::parse_c_trailing_clause(
            tokens,
            pos,
            condition_tokens,
            first_brace,
            branches[0].intent,
            header_policy,
            policy,
            |fragment, frag_policy| tokens_to_format_with_policy(fragment, lang, frag_policy),
            &mut errors,
        )
    } else if lang.is_cpp()
        && branches.len() == 1
        && branches[0].intent == BranchIntent::Do
        && pos < tokens.len()
        && is_ident(&tokens[pos], "while")
    {
        // C++ `do { ... } while (cond);` chains the trailing `while (...)` clause
        // onto the closing-brace line. Only consume trailing `$comment(...)` tokens
        // on the same line as `while (...)` so next-line standalone comments stay
        // separate statements.
        let clause_start = pos;
        pos += 1;
        if matches!(
            tokens.get(pos),
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
        ) {
            pos += 1;
        }
        let clause_line = tokens[pos - 1].span().end().line;
        pos = skip_inline_comments_same_line(tokens, pos, clause_line);
        let clause_end = pos;
        let terminated = pos < tokens.len() && is_semicolon(&tokens[pos]);
        if terminated {
            pos += 1;
        }
        let mut code = match tokens_to_format_with_policy(
            &tokens[clause_start..clause_end],
            lang,
            header_policy,
        ) {
            Ok(code) => code,
            Err(error) => {
                combine(&mut errors, error);
                crate::ir::FormattedCode::new()
            }
        };
        code.format_mut().insert(0, ' ');
        (
            ControlFlowEnding::TrailingClause(TrailingControlClause { code, terminated }),
            pos,
        )
    } else if (lang.is_java()
        || lang.is_kotlin()
        || lang.is_csharp()
        || lang.is_dart()
        || lang.is_php())
        && branches.len() == 1
        && branches[0].intent == BranchIntent::Do
        && pos < tokens.len()
        && is_ident(&tokens[pos], "while")
    {
        // Java / Kotlin / C# / Dart / PHP `do { ... } while (cond)` trailing while-condition clause.
        let mut tail_tokens = Vec::new();
        let mut tail_prev_end_line: Option<usize> = None;
        let mut terminated = false;
        while pos < tokens.len() {
            if is_semicolon(&tokens[pos]) {
                terminated = true;
                pos += 1;
                break;
            }
            if !tail_tokens.is_empty()
                && tail_prev_end_line.is_some_and(|line| tokens[pos].span().start().line > line)
                && matches!(
                    tail_tokens.last(),
                    Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
                )
            {
                break;
            }
            tail_prev_end_line = Some(tokens[pos].span().end().line);
            tail_tokens.push(tokens[pos].clone());
            pos += 1;
        }
        let mut code = match tokens_to_format_with_policy(&tail_tokens, lang, header_policy) {
            Ok(code) => code,
            Err(error) => {
                combine(&mut errors, error);
                crate::ir::FormattedCode::new()
            }
        };
        code.format_mut().insert(0, ' ');
        (
            ControlFlowEnding::TrailingClause(TrailingControlClause { code, terminated }),
            pos,
        )
    } else if lang.is_lua()
        && branches.len() == 1
        && condition_tokens
            .first()
            .is_some_and(|token| is_ident(token, "repeat"))
        && pos < tokens.len()
        && is_ident(&tokens[pos], "until")
    {
        // Lua `repeat { ... } until <cond>` trailing clause emitted on its own
        // dedented line (no leading space, paired with `Lua::render_block_close`
        // returning `""` for `repeat` blocks).
        let mut tail_tokens = Vec::new();
        let mut tail_prev_end_line: Option<usize> = None;
        while pos < tokens.len() {
            if is_semicolon(&tokens[pos]) {
                pos += 1;
                break;
            }
            match line_boundary(tokens, pos, &tail_tokens, tail_prev_end_line) {
                LineBoundary::Continue => {}
                LineBoundary::ContinueWithoutMarker => {
                    tail_tokens.pop();
                    tail_tokens.pop();
                }
                LineBoundary::Split => break,
            }
            tail_prev_end_line = Some(tokens[pos].span().end().line);
            tail_tokens.push(tokens[pos].clone());
            pos += 1;
        }
        strip_trailing_continuation(&mut tail_tokens);
        let code = match tokens_to_format_with_policy(&tail_tokens, lang, header_policy) {
            Ok(code) => code,
            Err(error) => {
                combine(&mut errors, error);
                crate::ir::FormattedCode::new()
            }
        };
        (
            ControlFlowEnding::TrailingClause(TrailingControlClause {
                code,
                terminated: false,
            }),
            pos,
        )
    } else if lang.is_swift()
        && branches.len() == 1
        && super::swift_groups::is_swift_repeat_header(&normalized_condition)
        && pos < tokens.len()
        && is_ident(&tokens[pos], "while")
    {
        // Swift `repeat { ... } while cond` trailing while-condition clause.
        let (tail_tokens, terminated, next_pos) = collect_trailing_clause_tokens(tokens, pos);
        let mut code = match tokens_to_format_with_policy(&tail_tokens, lang, header_policy) {
            Ok(code) => code,
            Err(error) => {
                combine(&mut errors, error);
                crate::ir::FormattedCode::new()
            }
        };
        code.format_mut().insert(0, ' ');
        (
            ControlFlowEnding::TrailingClause(TrailingControlClause { code, terminated }),
            next_pos,
        )
    } else if lang.is_scala()
        && branches.len() == 1
        && super::scala_groups::is_scala_for_header(&normalized_condition)
        && pos < tokens.len()
        && is_ident(&tokens[pos], "yield")
    {
        // Scala `for { ... } yield <expr>` trailing yield clause emitted on the
        // closing-brace line.
        let (mut tail_tokens, _terminated, next_pos) = collect_trailing_clause_tokens(tokens, pos);
        strip_trailing_continuation(&mut tail_tokens);
        let mut code = match tokens_to_format_with_policy(&tail_tokens, lang, header_policy) {
            Ok(code) => code,
            Err(error) => {
                combine(&mut errors, error);
                crate::ir::FormattedCode::new()
            }
        };
        code.format_mut().insert(0, ' ');
        (
            ControlFlowEnding::TrailingClause(TrailingControlClause {
                code,
                terminated: false,
            }),
            next_pos,
        )
    } else {
        (ControlFlowEnding::Default, pos)
    };

    if let Some(error) = errors {
        return Err(error);
    }

    Ok((Statement::ControlFlow { branches, ending }, pos))
}

/// Try to parse `$C_each(expr)` at position `start`.
/// Produces `Statement::SpliceEach` which splices each code block from an iterable.
fn try_parse_splice_each(
    tokens: &[TokenTree],
    start: usize,
) -> Result<Option<(Statement, usize)>, syn::Error> {
    // Need at least 3 tokens: `$`, `C_each`, `(expr)`
    if start + 2 >= tokens.len() {
        return Ok(None);
    }

    let is_dollar = matches!(&tokens[start], TokenTree::Punct(p) if p.as_char() == '$');
    if !is_dollar {
        return Ok(None);
    }

    if !is_ident(&tokens[start + 1], "C_each") {
        return Ok(None);
    }

    let group = match &tokens[start + 2] {
        TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis => g,
        _ => {
            return Err(syn::Error::new(
                tokens[start + 2].span(),
                "$C_each requires a parenthesized expression: $C_each(expr)",
            ));
        }
    };

    let mut next = start + 3;
    // Skip optional trailing semicolon.
    if next < tokens.len() && is_semicolon(&tokens[next]) {
        next += 1;
    }

    Ok(Some((
        Statement::SpliceEach {
            expr: parse_expr(group.stream(), "$C_each", group.span())?,
        },
        next,
    )))
}

/// Try to parse `$if(cond) { ... } [$else_if(cond) { ... }] [$else { ... }]`
/// at position `start`. These are meta-conditionals that control which builder
/// calls are emitted at runtime, NOT target-language control flow.
fn try_parse_meta_if(
    tokens: &[TokenTree],
    start: usize,
    lang: MacroLang,
    policy: MacroSpacingPolicy,
) -> Result<Option<Recovered<Statement>>, syn::Error> {
    // Need at least 4 tokens: `$`, `if`, `(cond)`, `{ body }`
    if start + 3 >= tokens.len() {
        return Ok(None);
    }

    let is_dollar = matches!(&tokens[start], TokenTree::Punct(p) if p.as_char() == '$');
    if !is_dollar {
        return Ok(None);
    }

    if !is_ident(&tokens[start + 1], "if") {
        return Ok(None);
    }

    let parts = parse_if_components(tokens, start + 2, lang, policy)?;

    Ok(Some(Recovered {
        next_pos: parts.next_pos,
        value: parts.value.map(Statement::MetaIf),
    }))
}

/// Try to parse `$for(pat in expr) { ... }` at position `start`.
/// Produces `Statement::MetaFor` which expands to a Rust `for` loop at compile time.
fn try_parse_meta_for(
    tokens: &[TokenTree],
    start: usize,
    lang: MacroLang,
    policy: MacroSpacingPolicy,
) -> Result<Option<(Statement, usize)>, syn::Error> {
    // Need at least 4 tokens: `$`, `for`, `(pat in expr)`, `{ body }`
    if start + 3 >= tokens.len() {
        return Ok(None);
    }

    let is_dollar = matches!(&tokens[start], TokenTree::Punct(p) if p.as_char() == '$');
    if !is_dollar {
        return Ok(None);
    }

    if !is_ident(&tokens[start + 1], "for") {
        return Ok(None);
    }

    let (next_pos, pat, iter_expr, separator, body) =
        parse_for_components(tokens, start + 2, lang, policy)?;

    Ok(Some((
        Statement::MetaFor {
            pat,
            iter_expr,
            separator,
            body,
        },
        next_pos, // helper returns paren_pos + 2 = start + 4
    )))
}

/// Try to parse `$let(binding);` at position `start`.
///
/// Emits a Rust-level `let` binding in the generated code, allowing
/// intermediate variable bindings (including fallible `?`) inside
/// `$for` and `$if` bodies.
fn try_parse_meta_let(
    tokens: &[TokenTree],
    start: usize,
) -> Result<Option<(Statement, usize)>, syn::Error> {
    // Need at least 4 tokens: `$`, `let`, `(binding)`, `;`
    if start + 3 >= tokens.len() {
        return Ok(None);
    }

    let is_dollar = matches!(&tokens[start], TokenTree::Punct(p) if p.as_char() == '$');
    if !is_dollar {
        return Ok(None);
    }

    if !is_ident(&tokens[start + 1], "let") {
        return Ok(None);
    }

    let paren_group = match &tokens[start + 2] {
        TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis => g.clone(),
        _ => {
            return Err(syn::Error::new(
                tokens[start + 2].span(),
                "$let requires a parenthesized binding: $let(var = expr);",
            ));
        }
    };

    let binding = paren_group.stream();
    if binding.is_empty() {
        return Err(syn::Error::new(
            paren_group.span(),
            "$let binding cannot be empty: $let(var = expr);",
        ));
    }

    if !is_semicolon(&tokens[start + 3]) {
        return Err(syn::Error::new(
            tokens[start + 3].span(),
            "$let must be followed by `;`: $let(var = expr);",
        ));
    }

    let block = syn::parse2::<syn::Block>(quote::quote! {{ let #binding; }})
        .map_err(|error| syn::Error::new(error.span(), format!("invalid $let binding: {error}")))?;
    let mut parsed = block.stmts.into_iter();
    let local = match (parsed.next(), parsed.next()) {
        (Some(syn::Stmt::Local(local)), None) => local,
        _ => {
            return Err(syn::Error::new(
                paren_group.span(),
                "$let must contain exactly one local binding",
            ));
        }
    };

    Ok(Some((
        Statement::MetaLet {
            local,
            marker_span: tokens[start + 1].span(),
        },
        start + 4,
    )))
}

/// Return whether `collected` introduces a value-producing Rust control-flow
/// statement (such as `let x = if ...`, `const X = if ...`, `return if ...`,
/// or `x = if ...`) whose trailing `;` is target-language syntax.
fn is_rust_expression_control_flow(collected: &[TokenTree]) -> bool {
    if collected
        .first()
        .is_some_and(|tt| is_ident(tt, "let") || is_ident(tt, "return"))
    {
        return true;
    }
    for (index, token) in collected.iter().enumerate() {
        if super::util::is_single_equals(collected, index) {
            return true;
        }
        if matches!(
            token,
            TokenTree::Ident(id)
                if matches!(
                    id.to_string().as_str(),
                    "if" | "while" | "for" | "loop" | "match" | "unsafe" | "async"
                )
        ) {
            return false;
        }
    }
    false
}

/// Return whether `collected` introduces an ECMAScript expression-level block
/// statement (such as `const greet = (name) => { ... };`,
/// `export default (name) => { ... };`, `(name) => { ... };`,
/// `const fn = function(...) { ... };`, or `return () => { ... };`) whose
/// trailing `;` is target-language syntax.
fn is_ecmascript_expression_control_flow(collected: &[TokenTree]) -> bool {
    if super::util::ends_with_fat_arrow(super::util::strip_trailing_inline_comments(collected)) {
        return true;
    }
    if collected.first().is_some_and(|tt| {
        is_ident(tt, "return")
            || is_ident(tt, "yield")
            || is_ident(tt, "await")
            || is_ident(tt, "throw")
    }) {
        return true;
    }
    let mut index = 0;
    while index < collected.len() {
        // Skip balanced `<...>` type parameter lists (e.g., TS `map<T = string>(x: T)`).
        if matches!(&collected[index], TokenTree::Punct(p) if p.as_char() == '<')
            && let Some(after_angles) = super::util::skip_balanced_angles(collected, index)
        {
            index = after_angles;
            continue;
        }
        if super::util::is_single_equals(collected, index) {
            return true;
        }
        if matches!(
            &collected[index],
            TokenTree::Ident(id)
                if matches!(
                    id.to_string().as_str(),
                    "if" | "for"
                        | "while"
                        | "switch"
                        | "try"
                        | "function"
                        | "class"
                        | "interface"
                        | "enum"
                        | "namespace"
                )
        ) {
            return false;
        }
        index += 1;
    }
    false
}

/// Return whether `collected` introduces a Java expression-level block
/// statement (such as a block lambda `Runnable r = () -> { ... };`,
/// `return () -> { ... };`, or an anonymous class
/// `Runnable r = new Runnable() { ... };`) whose trailing `;` is target-language
/// syntax.
fn is_java_expression_control_flow(collected: &[TokenTree]) -> bool {
    let trimmed = super::util::strip_trailing_inline_comments(collected);
    if super::util::ends_with_thin_arrow(trimmed) {
        return true;
    }
    if collected
        .first()
        .is_some_and(|tt| is_ident(tt, "return") || is_ident(tt, "yield") || is_ident(tt, "throw"))
    {
        return true;
    }
    let mut index = 0;
    while index < collected.len() {
        if matches!(&collected[index], TokenTree::Punct(p) if p.as_char() == '<')
            && let Some(after_angles) = super::util::skip_balanced_angles(collected, index)
        {
            index = after_angles;
            continue;
        }
        if is_ident(&collected[index], "new") || super::util::is_single_equals(collected, index) {
            return true;
        }
        if matches!(
            &collected[index],
            TokenTree::Ident(id)
                if matches!(
                    id.to_string().as_str(),
                    "if" | "for"
                        | "while"
                        | "try"
                        | "catch"
                        | "finally"
                        | "do"
                        | "class"
                        | "interface"
                        | "enum"
                        | "record"
                        | "synchronized"
                )
        ) {
            return false;
        }
        index += 1;
    }
    false
}

/// Strip a trailing `$+` continuation marker from collected tokens.
fn strip_trailing_continuation(collected: &mut Vec<TokenTree>) {
    let n = collected.len();
    if n >= 2
        && matches!(&collected[n - 2], TokenTree::Punct(p) if p.as_char() == '$')
        && matches!(&collected[n - 1], TokenTree::Punct(p) if p.as_char() == '+')
    {
        collected.pop();
        collected.pop();
    }
}

/// Check for `$>` or `$<` at position `start`.
fn try_parse_indent_directive(tokens: &[TokenTree], start: usize) -> Option<(Statement, usize)> {
    if start + 1 >= tokens.len() {
        return None;
    }
    let is_dollar = matches!(&tokens[start], TokenTree::Punct(p) if p.as_char() == '$');
    if !is_dollar {
        return None;
    }
    if let TokenTree::Punct(p2) = &tokens[start + 1] {
        match p2.as_char() {
            '>' => return Some((Statement::Indent, start + 2)),
            '<' => return Some((Statement::Dedent, start + 2)),
            _ => {}
        }
    }
    None
}

/// Try to parse `$comment(expr)` at position `start`.
fn try_parse_comment(
    tokens: &[TokenTree],
    start: usize,
) -> syn::Result<Option<(crate::ir::StringValue, usize)>> {
    // Need at least 3 tokens: `$`, `comment`, `(...)`.
    if start + 2 >= tokens.len() {
        return Ok(None);
    }

    // Check for `$` punct.
    let _dollar = match &tokens[start] {
        TokenTree::Punct(p) if p.as_char() == '$' => p,
        _ => return Ok(None),
    };

    // Check for `comment` ident.
    if !is_ident(&tokens[start + 1], "comment") {
        return Ok(None);
    }

    // Check for parenthesized expression.
    let group = match &tokens[start + 2] {
        TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis => g,
        _ => {
            return Err(syn::Error::new(
                tokens[start + 2].span(),
                "$comment requires parenthesized expression: $comment(expr)",
            ));
        }
    };

    let expr = parse_string_expr(group.stream(), "$comment", group.span())?;

    // Skip optional semicolon after $comment(expr);
    let mut next = start + 3;
    if next < tokens.len() && is_semicolon(&tokens[next]) {
        next += 1;
    }

    Ok(Some((expr, next)))
}

/// Try to parse `$attr(expr)` at position `start`.
fn try_parse_attr(
    tokens: &[TokenTree],
    start: usize,
) -> syn::Result<Option<(crate::ir::StringValue, usize)>> {
    // Need at least 3 tokens: `$`, `attr`, `(...)`.
    if start + 2 >= tokens.len() {
        return Ok(None);
    }

    // Check for `$` punct.
    let _dollar = match &tokens[start] {
        TokenTree::Punct(p) if p.as_char() == '$' => p,
        _ => return Ok(None),
    };

    // Check for `attr` ident.
    if !is_ident(&tokens[start + 1], "attr") {
        return Ok(None);
    }

    // Check for parenthesized expression.
    let group = match &tokens[start + 2] {
        TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis => g,
        _ => {
            return Err(syn::Error::new(
                tokens[start + 2].span(),
                "$attr requires a parenthesized expression: $attr(expr)",
            ));
        }
    };

    let expr = parse_string_expr(group.stream(), "$attr", group.span())?;

    // Skip optional semicolon after $attr(expr);
    let mut next = start + 3;
    if next < tokens.len() && is_semicolon(&tokens[next]) {
        next += 1;
    }

    Ok(Some((expr, next)))
}

/// Handle a brace group containing statement-level markers in an expression
/// position (e.g., `return { $C_each(items); };`).
///
/// Recursively parses the body inside the brace group, formats the prefix
/// tokens, and produces a `(format, args)` pair with `ParsedBlock` for the body.
fn handle_expression_brace_with_markers(
    prefix_tokens: &[TokenTree],
    brace_group: &proc_macro2::Group,
    lang: MacroLang,
    policy: MacroSpacingPolicy,
) -> syn::Result<crate::ir::FormattedCode> {
    let body_tokens: Vec<TokenTree> = brace_group.stream().into_iter().collect();
    let body_stmts = parse_body(&body_tokens, lang, policy)?;

    let mut formatted = tokens_to_format(prefix_tokens, lang)?;
    formatted.push_argument(QuoteArg::ParsedBlock(body_stmts));
    Ok(formatted)
}

/// Check whether the collected prefix tokens and language indicate a
/// paren-delimited declaration block (Go: `const`, `var`, `import`, `type`).
fn is_paren_block_start(collected: &[TokenTree], lang: MacroLang) -> bool {
    if lang != MacroLang::Go || collected.len() != 1 {
        return false;
    }
    matches!(
        &collected[0],
        TokenTree::Ident(id)
            if matches!(id.to_string().as_str(), "const" | "var" | "import" | "type")
    )
}

/// Parse a parenthesized declaration block.
///
/// Formats the header tokens (e.g., `"const"`) as `"const ("`, then recursively
/// parses the body inside the paren group with a Go `ParenDeclBlock` policy so
/// structured `const` / `var` / `type` entries align across columns.
fn parse_paren_block(
    header_tokens: &[TokenTree],
    paren_group: &proc_macro2::Group,
    paren_pos: usize,
    lang: MacroLang,
    _policy: MacroSpacingPolicy,
) -> Result<(Statement, usize), syn::Error> {
    let mut header = tokens_to_format(header_tokens, lang)?;
    header.format_mut().push_str(" (");

    let keyword = header_tokens
        .first()
        .map(ToString::to_string)
        .unwrap_or_default();
    let body_tokens: Vec<TokenTree> = paren_group.stream().into_iter().collect();
    let body_policy = match keyword.as_str() {
        "const" | "var" => MacroSpacingPolicy::Go(super::go_groups::GoContext::paren_decl_block(
            super::go_groups::GoParenDeclKind::Value,
        )),
        "type" => MacroSpacingPolicy::Go(super::go_groups::GoContext::paren_decl_block(
            super::go_groups::GoParenDeclKind::Type,
        )),
        _ => MacroSpacingPolicy::for_language(lang),
    };
    let body = parse_body(&body_tokens, lang, body_policy)?;

    Ok((Statement::ParenBlock { header, body }, paren_pos + 1))
}

/// Collect tokens belonging to a single-line trailing control-flow clause
/// (such as Swift `while <cond>` or Scala `yield <expr>`) until `;` or a line
/// split, returning `(tail_tokens, saw_semicolon, next_pos)`.
fn collect_trailing_clause_tokens(
    tokens: &[TokenTree],
    mut pos: usize,
) -> (Vec<TokenTree>, bool, usize) {
    let mut tail_tokens = Vec::new();
    let mut tail_prev_end_line: Option<usize> = None;
    let mut terminated = false;
    while pos < tokens.len() {
        if is_semicolon(&tokens[pos]) {
            terminated = true;
            pos += 1;
            break;
        }
        match line_boundary(tokens, pos, &tail_tokens, tail_prev_end_line) {
            LineBoundary::Continue => {}
            LineBoundary::ContinueWithoutMarker => {
                tail_tokens.pop();
                tail_tokens.pop();
            }
            LineBoundary::Split => break,
        }
        tail_prev_end_line = Some(tokens[pos].span().end().line);
        tail_tokens.push(tokens[pos].clone());
        pos += 1;
    }
    (tail_tokens, terminated, pos)
}

/// Format a multiline closure/lambda whose opening line carries a header
/// signature (Swift `... in`, Scala `... =>`) and remaining body statements.
fn parse_multiline_block_with_opening_header(
    prefix_tokens: &[TokenTree],
    header_tokens: &[TokenTree],
    body_tokens: &[TokenTree],
    brace_pos: usize,
    tokens: &[TokenTree],
    lang: MacroLang,
    policy: MacroSpacingPolicy,
) -> syn::Result<(Statement, usize)> {
    let mut errors = None;
    let header_policy = policy.for_control_header(lang);
    let mut header = if prefix_tokens.is_empty() {
        crate::ir::FormattedCode::new()
    } else {
        match tokens_to_format_with_policy(prefix_tokens, lang, header_policy) {
            Ok(prefix) => prefix,
            Err(error) => {
                combine(&mut errors, error);
                crate::ir::FormattedCode::new()
            }
        }
    };
    if header_tokens.is_empty() {
        if header.format().is_empty() {
            header.format_mut().push('{');
        } else {
            header.format_mut().push_str(" {");
        }
    } else {
        if header.format().is_empty() {
            header.format_mut().push_str("{ ");
        } else {
            header.format_mut().push_str(" { ");
        }
        let signature_policy = if lang.is_ruby() {
            MacroSpacingPolicy::Ruby(super::ruby_groups::RubyContext::inline_block())
        } else {
            header_policy
        };
        match tokens_to_format_with_policy(header_tokens, lang, signature_policy) {
            Ok(signature) => header.append(signature),
            Err(error) => combine(&mut errors, error),
        }
    }

    let body = match parse_body(body_tokens, lang, policy) {
        Ok(body) => body,
        Err(error) => {
            combine(&mut errors, error);
            Vec::new()
        }
    };

    let mut next_pos = brace_pos + 1;
    if next_pos < tokens.len() && is_semicolon(&tokens[next_pos]) {
        next_pos += 1;
    }

    if let Some(error) = errors {
        return Err(error);
    }

    Ok((Statement::BraceBlock { header, body }, next_pos))
}

/// Parse a multiline or multi-statement Ruby brace block (`items.map { |x|\n  x * 2\n}`,
/// `inc = -> (x) {\n  x + 1\n}`, `items.each { |x| a = x + 1; puts(a) }`) so it
/// lowers to a real `{ ... }` block rather than an `end`-delimited block.
fn try_parse_ruby_brace_block(
    prefix_tokens: &[TokenTree],
    brace_group: &proc_macro2::Group,
    brace_pos: usize,
    tokens: &[TokenTree],
    lang: MacroLang,
    policy: MacroSpacingPolicy,
) -> syn::Result<Option<(Statement, usize)>> {
    let inner: Vec<TokenTree> = brace_group.stream().into_iter().collect();
    let Some(split) =
        super::ruby_groups::split_ruby_brace_block(prefix_tokens, brace_group, &inner)
    else {
        return Ok(None);
    };
    parse_multiline_block_with_opening_header(
        prefix_tokens,
        split.header_tokens,
        split.body_tokens,
        brace_pos,
        tokens,
        lang,
        policy,
    )
    .map(Some)
}

/// Parse a multiline Swift closure whose opening line carries a signature
/// ending in `in` (such as `let f = { (x: Int) -> Int in\n    return x * 2\n}`
/// or `fetch(url: url) { response in\n    print(response)\n}`).
fn try_parse_swift_multiline_closure(
    prefix_tokens: &[TokenTree],
    brace_group: &proc_macro2::Group,
    brace_pos: usize,
    tokens: &[TokenTree],
    lang: MacroLang,
    policy: MacroSpacingPolicy,
) -> syn::Result<Option<(Statement, usize)>> {
    let inner: Vec<TokenTree> = brace_group.stream().into_iter().collect();
    let Some(split) =
        super::swift_groups::split_swift_multiline_closure(prefix_tokens, brace_group, &inner)
    else {
        return Ok(None);
    };
    parse_multiline_block_with_opening_header(
        prefix_tokens,
        split.header_tokens,
        split.body_tokens,
        brace_pos,
        tokens,
        lang,
        policy,
    )
    .map(Some)
}

/// Parse a multiline Scala block lambda whose opening line carries a parameter
/// signature ending in `=>` (such as `list.map { x =>\n  val y = x + 1\n  y * 2\n}`
/// or `val f = { x: Int =>\n  x + 1\n}`).
fn try_parse_scala_multiline_lambda(
    prefix_tokens: &[TokenTree],
    brace_group: &proc_macro2::Group,
    brace_pos: usize,
    tokens: &[TokenTree],
    lang: MacroLang,
    policy: MacroSpacingPolicy,
) -> syn::Result<Option<(Statement, usize)>> {
    let inner: Vec<TokenTree> = brace_group.stream().into_iter().collect();
    let Some(split) =
        super::scala_groups::split_scala_multiline_lambda(prefix_tokens, brace_group, &inner)
    else {
        return Ok(None);
    };
    parse_multiline_block_with_opening_header(
        prefix_tokens,
        split.header_tokens,
        split.body_tokens,
        brace_pos,
        tokens,
        lang,
        policy,
    )
    .map(Some)
}

#[cfg(test)]
#[path = "statements_tests.rs"]
mod tests;
