//! Brace classification for `sigil_quote!` control-flow detection.
//!
//! Determines whether a `{` brace group at the start of a new statement
//! introduces control flow (`if`, `for`, `while`, function body, etc.) or
//! is a literal brace expression (object literal, struct init, destructuring).

use proc_macro2::{Delimiter, TokenTree};

use super::MacroLang;
use super::util::{ends_with_sigil_directive, is_ident, is_semicolon};

/// Classification result for a brace group at the statement level.
pub(super) enum BraceKind {
    /// The brace group is control flow — the caller should proceed with
    /// `parse_control_flow`.
    ControlFlow,
    /// The brace group is literal — the caller should keep it as part of
    /// the current statement.
    Literal,
}

/// Classify a brace group given the tokens that precede it.
///
/// Returns `BraceKind::ControlFlow` when the prefix tokens indicate a
/// control-flow header (e.g., `if ... {`, `for ... {`) or an exception
/// applies (function body, method shorthand with sigil markers).
/// Returns `BraceKind::Literal` for clear non-control-flow patterns
/// (assignment, return, single-ident function call).
///
/// Use this as the primary decision point; the two short-circuits in
/// `parse_one_statement` (next-token-is-`;` and next-token-is-`=`) are
/// handled inline because they depend on outer loop context.
pub(super) fn classify(
    prefix_tokens: &[TokenTree],
    group: &proc_macro2::Group,
    after_tokens: &[TokenTree],
    lang: MacroLang,
) -> BraceKind {
    // Rust single-line struct literal expressions (such as a tail `Config { ... }`,
    // `Self { ... }`, `return Config { ... }`, or `Some(x) => Config { ... }`)
    // without semicolons or statement markers stay part of the expression.
    if lang.is_rust()
        && !should_be_block_or_multiline(group)
        && !has_statement_marker(group)
        && super::rust_groups::is_rust_literal_brace_prefix(prefix_tokens, group)
    {
        return BraceKind::Literal;
    }

    // Go single-line composite literals (`Config{...}`, `[]int{...}`,
    // `map[string]int{...}`, `Generic[T, U]{...}`) and empty `struct{}` /
    // `interface{}` stay part of the statement even without a trailing `;`.
    if lang.is_go()
        && !should_be_block_or_multiline(group)
        && !has_statement_marker(group)
        && super::go_groups::is_go_literal_brace_prefix(prefix_tokens, group, after_tokens)
    {
        return BraceKind::Literal;
    }

    // C braced initializers (`= { ... };`), compound literals
    // (`return (struct T){ ... };`, `p = (struct T){ ... };`), and inline
    // `#define` braces stay part of the statement even when multiline,
    // provided the brace contains no semicolons or statement markers.
    if lang.is_c()
        && !has_statement_marker(group)
        && super::c_groups::is_c_literal_brace(prefix_tokens, group)
    {
        return BraceKind::Literal;
    }

    // C++ braced initializers (`Config{.host = "a"}`, `std::vector<int>{1, 2}`,
    // `int a[]{1, 2}`, `$T(ty){...}`, `{1, 2}`) stay part of the statement even
    // when multiline or followed by `.method()`, `;`, `+`, or `,`.
    if lang.is_cpp()
        && !should_be_block(group)
        && !has_statement_marker(group)
        && super::cpp_groups::is_cpp_braced_initializer(prefix_tokens, group, after_tokens)
    {
        return BraceKind::Literal;
    }

    // Java array initializers (`int[] xs = { ... }`, `new int[] { ... }`) stay
    // literal even when written across multiple lines, unless they contain
    // statement-level sigil markers (`$C_each`, `$let`).
    if lang.is_java()
        && !has_statement_marker(group)
        && super::java_groups::is_java_array_initializer_brace(prefix_tokens, group)
    {
        return BraceKind::Literal;
    }

    // Lua table constructors (`local t = { ... }`, `return { ... }`,
    // `foo { ... }`, `M.foo { ... }`, `obj:method { ... }`, `M.foo(...) { ... }`,
    // `#{ ... }`, `cfg or { ... }`, `cond and { ... }`) stay literal even when
    // multiline, unless they contain statement-level sigil markers (`$C_each`, `$let`).
    if lang.is_lua()
        && !has_statement_marker(group)
        && super::lua_groups::is_lua_table_brace(prefix_tokens, group, after_tokens)
    {
        return BraceKind::Literal;
    }

    // Don't intercept `$if(cond) { ... }`, `$for(pat in expr) { ... }`,
    // `$else_if(cond) { ... }`, or `$else { ... }` — these are inline meta
    // directives, not target-language control flow or Swift/Kotlin closures.
    if ends_with_sigil_directive(prefix_tokens) {
        return BraceKind::Literal;
    }

    // Swift has no brace-delimited object/map literals: any multiline `{ ... }`
    // at statement level (such as trailing closures `fetch(url: url) { ... }`
    // or `let f = { ... }`) is a block rather than a flattened inline closure.
    if lang.is_swift() && super::swift_groups::is_swift_multiline_brace_block(group) {
        return BraceKind::ControlFlow;
    }

    // Kotlin classifies trailing lambdas, empty single-line `{}`, and multiline
    // blocks (`with(b) { ... }`, `get() { ... }`, `set(v) { ... }`,
    // `constructor(...) { ... }`, multiline `val f = { ... }`) explicitly.
    if lang.is_kotlin() {
        return super::kotlin_groups::classify_kotlin_brace(prefix_tokens, group, after_tokens);
    }

    // Scala classifies single-line inline lambdas (`{ x => x + 1 }`), empty
    // single-line `{}`, and multiline/declaration blocks explicitly.
    if lang.is_scala() {
        return super::scala_groups::classify_scala_brace(prefix_tokens, group, after_tokens);
    }

    // C# classifies empty `{ }` blocks, initializers (`new Foo { ... }`,
    // `new[] { ... }`, `x with { ... }`, `new { ... }`), single-line
    // auto-properties (`{ get; set; }`), single-line accessors, property
    // patterns, and Allman control-flow/declaration blocks explicitly.
    if lang.is_csharp() {
        return super::csharp_groups::classify_csharp_brace(prefix_tokens, group, after_tokens);
    }

    // Dart classifies map/set literals (`{ 'a': 1 }`, `<K, V>{ ... }`,
    // `const { ... }`), empty single-line `{}`, and control-flow/declaration/
    // expression blocks explicitly.
    if lang.is_dart() {
        return super::dart_groups::classify_dart_brace(prefix_tokens, group, after_tokens);
    }

    // Ruby classifies hash literals (`{host: "localhost"}`, multiline hashes),
    // single-line inline blocks (`items.map { |x| x * 2 }`, `-> (x) { x + 1 }`),
    // and `end`-delimited control-flow/declaration/`do` blocks explicitly.
    if lang.is_ruby() {
        return super::ruby_groups::classify_ruby_brace(prefix_tokens, group, after_tokens);
    }
    // Bash/Zsh classify parameter expansions (`$${var:-default}`), POSIX
    // functions (`foo() { ... }`, `my-func() { ... }`, Zsh anonymous
    // `() { ... }`), control-flow blocks, and brace expansions explicitly.
    if lang.is_shell() {
        return super::shell_groups::classify_shell_brace(prefix_tokens, group, after_tokens, lang);
    }
    // PHP classifies collapsed empty declaration/closure/anonymous-class `{}`
    // blocks as literal and all other braces as structured blocks.
    if lang.is_php() {
        return super::php_groups::classify_php_brace(prefix_tokens, group, after_tokens);
    }
    // OCaml classifies record literals, updates, and record type bodies as
    // literal braces while keeping DSL control-flow/module blocks (`module`,
    // `if`, `for`, `while`, `match ... with`, `try`) as control flow.
    if lang.is_ocaml() {
        return super::ocaml_groups::classify_ocaml_brace(prefix_tokens, group, after_tokens);
    }
    if looks_like_control_flow_header(prefix_tokens, lang) {
        return BraceKind::ControlFlow;
    }

    // Exception: `= { multi-statement }` after a function signature
    // is a function body, not a literal.
    let last_is_eq = prefix_tokens
        .last()
        .is_some_and(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == '='));
    let has_paren_group = prefix_tokens.iter().enumerate().any(|(i, t)| {
        if matches!(t, TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis) {
            // Exclude paren groups that belong to sigil-stitch interpolation
            // markers ($N(...), $V(...), $C_each(...), etc.). These are NOT
            // function-signature parens; they only appear as interpolation args.
            // Pattern: Punct('$'), Ident(_), Group(Paren)
            !is_interpolation_paren(prefix_tokens, i)
        } else {
            false
        }
    });

    // Exception: `foo() { $... }` where a paren group immediately precedes the
    // brace (method shorthand / function declaration) and the body contains
    // sigil-stitch markers, or an ECMAScript method shorthand whose body
    // contains statements (`collect(a, ...rest) { return; }`).
    let last_is_paren = prefix_tokens.len().checked_sub(1).is_some_and(|i| {
        matches!(
            &prefix_tokens[i],
            TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis
        ) && !is_interpolation_paren(prefix_tokens, i)
    });
    let body_has_meta = has_meta_marker(group);
    let body_has_stmt_marker = has_statement_marker(group);
    let is_function_body = last_is_eq && has_paren_group && should_be_block(group);
    let is_method_with_meta = last_is_paren && body_has_meta;
    let is_es_method_body = lang.is_ecmascript() && last_is_paren && should_be_block(group);
    // `= { $C_each(...) }` — object literal containing statement-level markers.
    // Use `has_statement_marker` (not `has_meta_marker`) to avoid triggering on
    // inline specifiers like `$S("x")` inside Lua table constructors.
    let is_eq_object_with_stmt = last_is_eq && body_has_stmt_marker;
    // Any brace body with statement-level markers needs recursive parsing
    // so $C_each/$for/$if/$let inside are recognized. Even without `=` or
    // a paren group, `return { $C_each(fields); }` must not be inlined.
    let is_body_with_stmt_marker = body_has_stmt_marker;

    if is_function_body
        || is_method_with_meta
        || is_es_method_body
        || is_eq_object_with_stmt
        || is_body_with_stmt_marker
    {
        BraceKind::ControlFlow
    } else {
        BraceKind::Literal
    }
}

/// Check whether the tokens before a `{` brace group look like a control-flow
/// header (e.g. `if ... {`, `for ... {`, `function ... {`) rather than a
/// literal brace expression (e.g. Lua table constructor `local t = { ... }`).
///
/// Returns `false` (→ literal) only for clear literal patterns: tokens ending
/// with `=`, `,`, `return`, or a single identifier before `()` (function call
/// with table argument, e.g. `foo(...) {`). Everything else defaults to
/// `true` (→ control flow), which is correct for all brace languages.
pub(super) fn looks_like_control_flow_header(tokens: &[TokenTree], lang: MacroLang) -> bool {
    if tokens.is_empty() {
        return false;
    }

    let n = tokens.len();
    let last = &tokens[n - 1];

    // Control-flow keywords that always precede `{`
    if is_ident(last, "then") || is_ident(last, "do") || is_ident(last, "else") {
        return true;
    }

    // `=` → assignment of a table/object literal
    if matches!(last, TokenTree::Punct(p) if p.as_char() == '=') {
        return false;
    }
    // `,` → table entry separator (unlikely at statement level, but safe)
    if matches!(last, TokenTree::Punct(p) if p.as_char() == ',') {
        return false;
    }
    // `return` → returning a table
    if is_ident(last, "return") {
        return false;
    }

    // ECMAScript expression (and TypeScript type-position) braces: ternary
    // `?` / `:`, nullish `??`, logical/type `|` / `&`, `export default { ... }`,
    // and TypeScript non-switch-label type annotations (`const x: { ... } = ...`).
    // In JavaScript, `:` only stays a literal brace when preceded by ternary `?`
    // so labeled blocks (`outer: { break outer; }`) remain control flow.
    if lang.is_ecmascript() {
        if matches!(last, TokenTree::Punct(p) if matches!(p.as_char(), '?' | '|' | '&')) {
            return false;
        }
        if matches!(last, TokenTree::Punct(p) if p.as_char() == ':')
            && !is_ident(&tokens[0], "case")
            && !is_ident(&tokens[0], "default")
            && (lang.is_typescript()
                || tokens
                    .iter()
                    .any(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == '?')))
        {
            return false;
        }
        if is_ident(last, "default") && n >= 2 && is_ident(&tokens[n - 2], "export") {
            return false;
        }
    }

    // `(...)` group — check if it's a function call with table argument.
    if matches!(last, TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis) {
        // Only one token before `()` and it's an ident → function call
        // (e.g. `foo(...) {` with table arg). This is a literal.
        if n == 2 && matches!(&tokens[0], TokenTree::Ident(_)) {
            let s = tokens[0].to_string();
            // Known control-flow keywords that appear as a single ident
            // before `()` are NOT function calls.
            if matches!(
                s.as_str(),
                "if" | "for"
                    | "while"
                    | "catch"
                    | "switch"
                    | "foreach"
                    | "for_each"
                    | "unless"
                    | "until"
                    | "match"
                    | "try"
                    | "synchronized"
                    | "when"
                    | "guard"
                    | "function"
            ) {
                return true;
            }
            // Single ident (not a keyword) → function call → literal
            return false;
        }
        // Multiple tokens before `()` or starts with keyword → control flow
        return true;
    }

    // `repeat` starts a control-flow block
    if is_ident(&tokens[0], "repeat") {
        return true;
    }

    // Default: assume control flow — backward compatible with brace languages
    // where `{` at statement level always denotes a block.
    true
}

/// Check whether the paren group at `pos` in `tokens` is part of a
/// sigil-stitch interpolation marker (pattern: `$Ident(...)`).
fn is_interpolation_paren(tokens: &[TokenTree], pos: usize) -> bool {
    if pos < 2 {
        return false;
    }
    matches!(&tokens[pos - 2], TokenTree::Punct(p) if p.as_char() == '$')
        && matches!(&tokens[pos - 1], TokenTree::Ident(_))
}

/// Check if a brace group contains a statement-level sigil marker
/// (`$C_each`, `$let`) that requires a control-flow context.
/// Note: `$for`/`$if`/`$else_if`/`$else` are now handled inline by
/// `tokens_to_format_inner` and do NOT need statement-level interception.
/// Unlike `has_meta_marker`, this skips inline specifiers (`$S`, `$V`, `$L`,
/// `$N`, `$T`, `$join`) which work fine inside literal brace groups.
pub(super) fn has_statement_marker(g: &proc_macro2::Group) -> bool {
    let stream: Vec<TokenTree> = g.stream().into_iter().collect();
    let mut i = 0;
    while i < stream.len() {
        if i + 1 < stream.len()
            && let TokenTree::Punct(p) = &stream[i]
            && p.as_char() == '$'
            && let TokenTree::Ident(id) = &stream[i + 1]
        {
            let s = id.to_string();
            if matches!(s.as_str(), "C_each" | "let") {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Check if a brace group contains any `$` sigil at the top level,
/// indicating it's code using sigil-stitch markers (not an object literal).
/// Used to disambiguate `foo() { $C_each(...) }` (method body) from
/// `func({ key: value })` (call with object-literal argument).
fn has_meta_marker(g: &proc_macro2::Group) -> bool {
    let stream: Vec<TokenTree> = g.stream().into_iter().collect();
    for tt in &stream {
        match tt {
            TokenTree::Punct(p) if p.as_char() == '$' => return true,
            TokenTree::Group(g) if has_meta_marker(g) => return true,
            _ => {}
        }
    }
    false
}

/// Determine if a brace group contains multiple statements (semicolons)
/// and thus should be treated as a block rather than inlined.
pub(super) fn should_be_block(g: &proc_macro2::Group) -> bool {
    let stream: Vec<TokenTree> = g.stream().into_iter().collect();
    for tt in &stream {
        if is_semicolon(tt) {
            return true;
        }
    }
    false
}

/// Like `should_be_block`, but also returns true for multi-line bodies.
/// Used for `{...};` with control-flow headers where semicolons may be
/// absent (e.g. Kotlin `when`, Haskell `do`).
pub(super) fn should_be_block_or_multiline(g: &proc_macro2::Group) -> bool {
    let stream: Vec<TokenTree> = g.stream().into_iter().collect();
    if stream.is_empty() {
        return false;
    }
    for tt in &stream {
        if is_semicolon(tt) {
            return true;
        }
    }
    let first_line = stream.first().unwrap().span().start().line;
    let last_line = stream.last().unwrap().span().end().line;
    first_line != last_line
}
