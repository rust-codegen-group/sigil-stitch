use super::parse_one_statement;
use crate::ir::{QuoteArg, Statement};
use crate::parse::MacroLang;
use crate::parse::spacing::MacroSpacingPolicy;
use proc_macro2::{TokenStream, TokenTree};

fn parse_stmt(src: &str) -> Statement {
    let ts: TokenStream = src.parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let (stmt, _pos) = parse_one_statement(
        &tokens,
        0,
        MacroLang::Unaware,
        MacroSpacingPolicy::for_language(MacroLang::Unaware),
    )
    .unwrap();
    stmt
}

fn parse_stmt_lang(src: &str, lang: MacroLang) -> Statement {
    let ts: TokenStream = src.parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let (stmt, _pos) =
        parse_one_statement(&tokens, 0, lang, MacroSpacingPolicy::for_language(lang)).unwrap();
    stmt
}

fn parse_all_stmts(src: &str) -> Vec<Statement> {
    let ts: TokenStream = src.parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let mut stmts = Vec::new();
    let mut pos = 0;
    while pos < tokens.len() {
        let (stmt, next) = parse_one_statement(
            &tokens,
            pos,
            MacroLang::Unaware,
            MacroSpacingPolicy::for_language(MacroLang::Unaware),
        )
        .unwrap();
        stmts.push(stmt);
        pos = next;
    }
    stmts
}

#[test]
fn semicolon_terminated_statement() {
    let stmt = parse_stmt("const x = 42;");
    match stmt {
        Statement::Terminated(formatted) => {
            assert_eq!(formatted.format(), "const x = 42");
            assert!(formatted.args().is_empty());
        }
        _ => panic!("expected Statement, got {:?}", stmt_kind(&stmt)),
    }
}

#[test]
fn line_without_semicolon_is_line() {
    let stmts = parse_all_stmts("return x");
    assert_eq!(stmts.len(), 1);
    match &stmts[0] {
        Statement::Line(formatted) => {
            assert_eq!(formatted.format(), "return x");
            assert!(formatted.args().is_empty());
        }
        _ => panic!("expected Line, got {:?}", stmt_kind(&stmts[0])),
    }
}

#[test]
fn multiple_statements() {
    let stmts = parse_all_stmts("let a = 1; let b = 2;");
    assert_eq!(stmts.len(), 2);
    match &stmts[0] {
        Statement::Terminated(formatted) => assert_eq!(formatted.format(), "let a = 1"),
        _ => panic!("expected Statement"),
    }
    match &stmts[1] {
        Statement::Terminated(formatted) => assert_eq!(formatted.format(), "let b = 2"),
        _ => panic!("expected Statement"),
    }
}

#[test]
fn control_flow_if_with_body() {
    let stmt = parse_stmt("if (x > 0) { return x; }");
    match stmt {
        Statement::ControlFlow { branches, .. } => {
            assert_eq!(branches.len(), 1);
            assert_eq!(branches[0].condition.format(), "if (x > 0)");
            assert_eq!(branches[0].body.len(), 1);
        }
        _ => panic!("expected ControlFlow, got {:?}", stmt_kind(&stmt)),
    }
}

#[test]
fn control_flow_if_else() {
    let stmt = parse_stmt("if (x) { a(); } else { b(); }");
    match stmt {
        Statement::ControlFlow { branches, .. } => {
            assert_eq!(branches.len(), 2);
            assert_eq!(branches[0].condition.format(), "if (x)");
            assert_eq!(branches[1].condition.format(), "else");
        }
        _ => panic!("expected ControlFlow, got {:?}", stmt_kind(&stmt)),
    }
}

#[test]
fn comment_directive() {
    let stmt = parse_stmt("$comment(\"hello world\")");
    match stmt {
        Statement::Comment(_) => {}
        _ => panic!("expected Comment, got {:?}", stmt_kind(&stmt)),
    }
}

#[test]
fn comment_directive_expression() {
    let stmt = parse_stmt("$comment(my_var)");
    match stmt {
        Statement::Comment(_) => {}
        _ => panic!("expected Comment, got {:?}", stmt_kind(&stmt)),
    }
}

#[test]
fn comment_directive_format() {
    let stmt = parse_stmt("$comment(format!(\"hello {}\", name))");
    match stmt {
        Statement::Comment(_) => {}
        _ => panic!("expected Comment, got {:?}", stmt_kind(&stmt)),
    }
}

#[test]
fn indent_directive() {
    let stmts = parse_all_stmts("$>");
    assert_eq!(stmts.len(), 1);
    assert!(matches!(stmts[0], Statement::Indent));
}

#[test]
fn dedent_directive() {
    let stmts = parse_all_stmts("$<");
    assert_eq!(stmts.len(), 1);
    assert!(matches!(stmts[0], Statement::Dedent));
}

#[test]
fn statement_with_interpolation() {
    let stmt = parse_stmt("const u: $T(user_type) = getUser();");
    match stmt {
        Statement::Terminated(formatted) => {
            assert_eq!(formatted.format(), "const u: %T = getUser()");
            assert_eq!(formatted.args().len(), 1);
        }
        _ => panic!("expected Statement"),
    }
}

#[test]
fn expression_block_with_meta_statements_is_a_typed_argument() {
    let stmt = parse_stmt("const value = { $let(inner = 1); nested: $L(inner); };");
    let Statement::Terminated(formatted) = stmt else {
        panic!("expected terminated statement");
    };
    assert_eq!(formatted.args().len(), 1);
    assert!(matches!(formatted.args()[0], QuoteArg::ParsedBlock(_)));
}

#[test]
fn newline_before_metafor_without_continuation_still_splits() {
    let stmts = parse_all_stmts("const before = 1\n$for(item in items) { const x = $N(item); }");
    assert_eq!(stmts.len(), 2);
    assert!(matches!(stmts[0], Statement::Line(_)));
    assert!(matches!(stmts[1], Statement::MetaFor { .. }));
}

#[test]
fn go_for_with_embedded_semicolons() {
    let stmt = parse_stmt_lang("for i := 0; i < n; i++ { body(); }", MacroLang::Go);
    match stmt {
        Statement::ControlFlow { branches, .. } => {
            assert!(branches[0].condition.format().contains("for"));
            assert!(branches[0].condition.format().contains(";"));
        }
        _ => panic!("expected ControlFlow, got {:?}", stmt_kind(&stmt)),
    }
}

#[test]
fn go_const_paren_block() {
    let stmt = parse_stmt_lang("const ( x = 1 )", MacroLang::Go);
    match stmt {
        Statement::ParenBlock { header, body } => {
            assert_eq!(header.format(), "const (");
            assert!(header.args().is_empty());
            assert_eq!(body.len(), 1);
        }
        _ => panic!("expected ParenBlock, got {:?}", stmt_kind(&stmt)),
    }
}

#[test]
fn go_var_paren_block() {
    let stmt = parse_stmt_lang("var ( x int )", MacroLang::Go);
    match stmt {
        Statement::ParenBlock { header, .. } => {
            assert_eq!(header.format(), "var (");
        }
        _ => panic!("expected ParenBlock, got {:?}", stmt_kind(&stmt)),
    }
}

#[test]
fn go_import_paren_block() {
    let stmt = parse_stmt_lang("import ( \"fmt\" )", MacroLang::Go);
    match stmt {
        Statement::ParenBlock { header, .. } => {
            assert_eq!(header.format(), "import (");
        }
        _ => panic!("expected ParenBlock, got {:?}", stmt_kind(&stmt)),
    }
}

#[test]
fn go_type_paren_block() {
    let stmt = parse_stmt_lang("type ( A struct{} )", MacroLang::Go);
    match stmt {
        Statement::ParenBlock { header, .. } => {
            assert_eq!(header.format(), "type (");
        }
        _ => panic!("expected ParenBlock, got {:?}", stmt_kind(&stmt)),
    }
}

#[test]
fn go_paren_block_with_metafor() {
    // Verify that $for inside a Go const paren block is parsed recursively.
    let stmt = parse_stmt_lang("const ( $for(v in items) { $L(\"x\") } )", MacroLang::Go);
    match stmt {
        Statement::ParenBlock { body, .. } => {
            assert_eq!(body.len(), 1);
            assert!(matches!(body[0], Statement::MetaFor { .. }));
        }
        _ => panic!("expected ParenBlock, got {:?}", stmt_kind(&stmt)),
    }
}

#[test]
fn control_flow_branches_carry_block_intent() {
    use crate::ir::BranchIntent;

    let stmt = parse_stmt("if (x) { a(); } else if (y) { b(); } else { c(); }");
    let Statement::ControlFlow { branches, .. } = stmt else {
        panic!("expected ControlFlow");
    };
    assert_eq!(branches[0].intent, BranchIntent::If);
    assert_eq!(branches[1].intent, BranchIntent::ElseIf);
    assert_eq!(branches[2].intent, BranchIntent::Else);
}

#[test]
fn ruby_elsif_chain_parses_as_single_control_flow() {
    use crate::ir::BranchIntent;

    let stmt = parse_stmt_lang(
        "if x > 0 { a } elsif x < 0 { b } else { c }",
        MacroLang::Ruby,
    );
    let Statement::ControlFlow { branches, .. } = stmt else {
        panic!("expected ControlFlow");
    };
    assert_eq!(branches.len(), 3);
    assert_eq!(branches[0].condition.format(), "if x > 0");
    assert_eq!(branches[0].intent, BranchIntent::If);
    assert_eq!(branches[1].condition.format(), "elsif x < 0");
    assert_eq!(branches[1].intent, BranchIntent::ElseIf);
    assert_eq!(branches[2].condition.format(), "else");
    assert_eq!(branches[2].intent, BranchIntent::Else);

    let standalone_elsif = parse_stmt_lang("elsif x < 0 { b }", MacroLang::Ruby);
    let Statement::ControlFlow { branches, .. } = standalone_elsif else {
        panic!("expected ControlFlow");
    };
    assert_eq!(branches[0].intent, BranchIntent::ElseIf);
}

#[test]
fn ruby_elsif_without_brace_reports_error() {
    let ts: TokenStream = "if x > 0 { a } elsif x < 0".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let Err(err) = parse_one_statement(
        &tokens,
        0,
        MacroLang::Ruby,
        MacroSpacingPolicy::for_language(MacroLang::Ruby),
    ) else {
        panic!("expected error for missing brace after elsif");
    };
    assert!(
        err.error.to_string().contains("elsif"),
        "got: {}",
        err.error
    );
}

#[test]
fn go_func_and_cpp_lambda_carry_function_intents() {
    use crate::ir::BranchIntent;

    let stmt = parse_stmt_lang("go func() { body(); }", MacroLang::Go);
    let Statement::ControlFlow { branches, .. } = stmt else {
        panic!("expected ControlFlow");
    };
    assert_eq!(branches[0].intent, BranchIntent::Function);

    let stmt = parse_stmt_lang("auto fn = [&](int x) { return x; };", MacroLang::Cpp);
    let Statement::ControlFlow { branches, .. } = stmt else {
        panic!("expected ControlFlow");
    };
    assert_eq!(branches[0].intent, BranchIntent::Lambda);

    let stmt = parse_stmt_lang("if (matrix[0] > 0) { body(); }", MacroLang::Cpp);
    let Statement::ControlFlow { branches, .. } = stmt else {
        panic!("expected ControlFlow");
    };
    assert_eq!(branches[0].intent, BranchIntent::If);

    // Parameterless, attributed, static, co_yield, `match`-named, and C++20 templated
    // lambdas carry Lambda intent and never set ControlFlowEnding::Semicolon.
    for src in [
        "auto fn = [&] { return 1; };",
        "auto fn = [&] mutable { return 1; };",
        "auto fn = [&] [[nodiscard]] mutable {};",
        "auto fn = [] static {};",
        "auto match = [&](int x) { return x + 1; };",
        "auto fn = [&] noexcept(true) -> int { return 1; };",
        "auto fn = [&]<typename T>(T x) -> T { return x; };",
        "return [&] { return 1; };",
        "co_return [&](int x) { return x; };",
        "co_yield [&] { return 1; };",
    ] {
        let stmt = parse_stmt_lang(src, MacroLang::Cpp);
        let Statement::ControlFlow { branches, ending } = stmt else {
            panic!("expected ControlFlow for {src}, got {:?}", stmt_kind(&stmt));
        };
        assert_eq!(branches[0].intent, BranchIntent::Lambda, "{src}");
        assert!(
            matches!(ending, crate::ir::ControlFlowEnding::Default),
            "lambda must use ControlFlowEnding::Default: {src}"
        );
    }

    // `[[nodiscard]]` attribute before a function is NOT classified as a lambda.
    let attr_fn = parse_stmt_lang(
        "[[nodiscard]] int work(int x) { return x; }",
        MacroLang::Cpp,
    );
    let Statement::ControlFlow { branches, .. } = attr_fn else {
        panic!("expected ControlFlow");
    };
    assert_ne!(branches[0].intent, BranchIntent::Lambda);

    // C++ type declarations preserve trailing `;`, whereas C-style struct-returning functions do not.
    for (src, expected_semi) in [
        ("class Foo { int x; };", true),
        ("struct Point { int x; };", true),
        ("struct alignas(16) Aligned { int x; };", true),
        ("struct alignas(16) Empty {};", true),
        ("union Data { int i; };", true),
        ("enum class Color { Red, Blue };", true),
        ("enum : uint8_t { A, B };", true),
        ("template <typename T> class Box { T v; };", true),
        (
            "struct Point make_point(int x) { return Point{x}; };",
            false,
        ),
    ] {
        let stmt = parse_stmt_lang(src, MacroLang::Cpp);
        let Statement::ControlFlow { ending, .. } = stmt else {
            panic!("expected ControlFlow for {src}, got {:?}", stmt_kind(&stmt));
        };
        assert_eq!(
            matches!(ending, crate::ir::ControlFlowEnding::Semicolon),
            expected_semi,
            "{src}"
        );
    }

    // Semicolon block with trailing inline `$comment(...)` before `;` preserves both.
    let commented_struct = parse_stmt_lang(
        "struct Point { int x; } $comment(\"note\");",
        MacroLang::Cpp,
    );
    let Statement::ControlFlow { ending, .. } = commented_struct else {
        panic!("expected ControlFlow");
    };
    let crate::ir::ControlFlowEnding::TrailingClause(clause) = ending else {
        panic!("expected TrailingClause for commented semicolon block");
    };
    assert!(clause.terminated);
    assert_eq!(clause.code.format(), "%L");

    // Preprocessor `#define` lines containing `;` or `{ ... }` stay single Line statements.
    for macro_src in [
        "#define ASSIGN_PAIR(a, b) a = 1; b = 2",
        "#define DO_STEP(x) do { step(x); } while (0)",
    ] {
        let stmt = parse_stmt_lang(macro_src, MacroLang::Cpp);
        assert!(
            matches!(stmt, Statement::Line(_)),
            "expected single Line for {macro_src}, got {:?}",
            stmt_kind(&stmt)
        );
    }

    // C++ `try { ... } catch (...) { ... }` and `do { ... } while (...);` chain cleanly.
    let try_stmt = parse_stmt_lang(
        "try { risky(); } catch (const std::exception& e) { handle(e); } catch (...) { fallback(); }",
        MacroLang::Cpp,
    );
    let Statement::ControlFlow { branches, .. } = try_stmt else {
        panic!("expected ControlFlow");
    };
    assert_eq!(branches.len(), 3);
    assert_eq!(branches[0].intent, BranchIntent::Try);
    assert!(branches[1].condition.format().starts_with("catch "));
    assert!(branches[2].condition.format().starts_with("catch "));

    let do_while = parse_stmt_lang("do { step(); } while (running);", MacroLang::Cpp);
    let Statement::ControlFlow { branches, ending } = do_while else {
        panic!("expected ControlFlow");
    };
    assert_eq!(branches[0].intent, BranchIntent::Do);
    let crate::ir::ControlFlowEnding::TrailingClause(clause) = ending else {
        panic!("do-while must carry TrailingClause");
    };
    assert!(clause.terminated);
    assert_eq!(clause.code.format(), " while (running)");

    // Next-line standalone `$comment(...)` after `do { ... } while (cond)` is NOT stolen.
    let do_next_line_comment: TokenStream =
        "Cpp {\n    do { step(); } while (running)\n    $comment(\"next\")\n    next();\n}"
            .parse()
            .unwrap();
    let parsed = super::super::parse_input(do_next_line_comment).unwrap();
    assert_eq!(parsed.statements.len(), 3);
    assert!(matches!(parsed.statements[1], Statement::Comment(_)));

    // Error accumulation across `if`, `do`/`while`, and `try`/`catch` reports ALL errors in source order.
    for (src, expected_count) in [
        ("Cpp { if ($L(let)) { $N(struct); } }", 2),
        ("Cpp { do { $N(struct); } while ($L(let)); }", 2),
        ("Cpp { try { ok(); } catch ($T(if) e) { $L(while); } }", 2),
        (
            "Cpp { try { $N(struct); } catch ($T(if) e) { $L(while); } }",
            3,
        ),
    ] {
        let input: TokenStream = src.parse().unwrap();
        let err = match super::super::parse_input(input) {
            Ok(_) => panic!("expected accumulated errors for {src}"),
            Err(err) => err,
        };
        let messages: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
        assert_eq!(messages.len(), expected_count, "for {src}: {messages:?}");
    }

    // Missing `{` after `catch` fails closed with a clear diagnostic.
    let bad_catch: Vec<TokenTree> = "try { risky(); } catch (int e)"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    let Err(err) = parse_one_statement(
        &bad_catch,
        0,
        MacroLang::Cpp,
        MacroSpacingPolicy::for_language(MacroLang::Cpp),
    ) else {
        panic!("expected error for missing brace after catch");
    };
    assert!(err.error.to_string().contains("catch"), "{}", err.error);

    let stmt = parse_stmt_lang("if fn.String() != \"func\" { body(); }", MacroLang::Go);
    let Statement::ControlFlow { branches, .. } = stmt else {
        panic!("expected ControlFlow");
    };
    assert_eq!(branches[0].intent, BranchIntent::If);
}

#[test]
fn haskell_and_ocaml_infix_headers_carry_block_intent() {
    use crate::ir::BranchIntent;

    let stmt = parse_stmt_lang("main = do { body(); }", MacroLang::Haskell);
    let Statement::ControlFlow { branches, .. } = stmt else {
        panic!("expected ControlFlow");
    };
    assert_eq!(branches[0].intent, BranchIntent::Do);

    let stmt = parse_stmt_lang("let x = match v with { body(); }", MacroLang::OCaml);
    let Statement::ControlFlow { branches, .. } = stmt else {
        panic!("expected ControlFlow");
    };
    assert_eq!(branches[0].intent, BranchIntent::Match);
}

#[test]
fn non_go_paren_block_is_literal() {
    // Without MacroLang::Go, `const ( ... )` stays as a literal line.
    let stmt = parse_stmt_lang("const ( x = 1 )", MacroLang::Unaware);
    match stmt {
        Statement::Line(formatted) => {
            assert!(formatted.format().contains("const"));
            assert!(formatted.format().contains("("));
        }
        _ => panic!("expected Line, got {:?}", stmt_kind(&stmt)),
    }
}

#[test]
fn ecmascript_expression_blocks_preserve_trailing_semicolon_only_for_expressions() {
    for (lang, src, expected) in [
        (
            MacroLang::JavaScript,
            "export default (name) => { return name; };",
            true,
        ),
        (
            MacroLang::JavaScript,
            "export default async (name) => { return name; };",
            true,
        ),
        (MacroLang::JavaScript, "(name) => { return name; };", true),
        (MacroLang::JavaScript, "x => { return x; };", true),
        (MacroLang::JavaScript, "throw () => { return err; };", true),
        (
            MacroLang::JavaScript,
            "const greet = (name) => { return name; };",
            true,
        ),
        (
            MacroLang::JavaScript,
            "const fnExpr = function (name) { return name; };",
            true,
        ),
        (
            MacroLang::JavaScript,
            "return (name) => { return name; };",
            true,
        ),
        (
            MacroLang::JavaScript,
            "yield function () { return 1; };",
            true,
        ),
        (
            MacroLang::JavaScript,
            "function greet(name = 1) { return name; };",
            false,
        ),
        (
            MacroLang::JavaScript,
            "export class Foo { count = 0; bar() { return 1; } };",
            false,
        ),
        (MacroLang::JavaScript, "if (ok) { run(); };", false),
        (MacroLang::JavaScript, "outer: { break outer; }", false),
        (
            MacroLang::TypeScript,
            "const greet = (name: string): string => { return name; };",
            true,
        ),
        (
            MacroLang::TypeScript,
            "interface Foo<T = string> { value: T; };",
            false,
        ),
        (
            MacroLang::TypeScript,
            "map<T = string>(x: T) { return x; };",
            false,
        ),
    ] {
        let stmt = parse_stmt_lang(src, lang);
        let Statement::ControlFlow { ending, .. } = stmt else {
            panic!("expected ControlFlow for {src}, got {:?}", stmt_kind(&stmt));
        };
        assert_eq!(
            matches!(ending, crate::ir::ControlFlowEnding::Semicolon),
            expected,
            "{src}"
        );
    }
}

#[test]
fn lua_table_braces_stay_literal_while_functions_and_repeat_until_are_control_flow() {
    for literal_src in [
        "foo { a = 1, b = 2 }",
        "M.foo { a = 1, b = 2 }",
        "obj:method { a = 1, b = 2 }",
        "M.foo(x) { a = 1, b = 2 }",
        "local n = #{ 1, 2, 3 }",
        "local c = cfg or { a = 1 }",
        "local c = cond and { a = 1 }",
        "local t = {\n a = 1,\n b = 2,\n}",
    ] {
        let stmt = parse_stmt_lang(literal_src, MacroLang::Lua);
        assert!(
            matches!(stmt, Statement::Line(_) | Statement::Terminated(_)),
            "expected literal Lua statement for `{literal_src}`, got {}",
            stmt_kind(&stmt)
        );
    }

    for cf_src in [
        "function f(a, b) { return a + b }",
        "function f() { print(1) }",
        "local function f(a, b) { return a + b }",
        "function M.f(a, b) { return a + b }",
        "function M:f(a, b) { return a + b }",
        "local f = function(a, b) { return a + b }",
        "if ready { start() }",
        "while running { step() }",
    ] {
        let stmt = parse_stmt_lang(cf_src, MacroLang::Lua);
        assert!(
            matches!(stmt, Statement::ControlFlow { .. }),
            "expected ControlFlow for `{cf_src}`, got {}",
            stmt_kind(&stmt)
        );
    }

    let repeat_stmt = parse_stmt_lang("repeat { x = x - 1 } until x == 0", MacroLang::Lua);
    let Statement::ControlFlow { branches, ending } = repeat_stmt else {
        panic!("expected ControlFlow for Lua repeat-until");
    };
    assert_eq!(branches.len(), 1);
    assert_eq!(branches[0].condition.format(), "repeat");
    let crate::ir::ControlFlowEnding::TrailingClause(clause) = ending else {
        panic!("expected TrailingClause for Lua repeat-until");
    };
    assert_eq!(clause.code.format(), "until x == 0");
    assert!(!clause.terminated);

    // Multi-statement and `elseif` implicit-opener control flow must NOT be
    // misclassified as table-call literals by looking past statement boundaries,
    // while same-line multi-table conditions before the matching opener stay literal.
    for (src, expected_stmts) in [
        ("if ready { start() } elseif fallback then { retry() }", 1),
        ("if ready { start() }\nfor i = 1, 10 do { print(i) }", 2),
        ("while active { tick() }\nif ready then { start() }", 2),
        (
            "for k, v in pairs(t) { print(k) }\nif ready then { start() }",
            2,
        ),
        ("if ready { start() } if other then { stop() }", 2),
        ("if ready { start() }; for i = 1, 10 do { print(i) }", 2),
        ("function f() { return 1 }; if ready { start() }", 2),
        ("if foo { a = 1 } and bar { b = 2 } then { start() }", 1),
        ("for k, v in iter { a = 1 } do { print(k, v) }", 1),
        ("while check { a = 1 } do { tick() }", 1),
    ] {
        let tokens: Vec<TokenTree> = src.parse::<TokenStream>().unwrap().into_iter().collect();
        let stmts = super::super::parse_body(
            &tokens,
            MacroLang::Lua,
            MacroSpacingPolicy::for_language(MacroLang::Lua),
        )
        .unwrap_or_else(|err| panic!("failed to parse Lua body `{src}`: {err}"));
        assert_eq!(stmts.len(), expected_stmts, "statement count for `{src}`");
        for stmt in &stmts {
            assert!(
                matches!(stmt, Statement::ControlFlow { .. }),
                "expected ControlFlow in `{src}`, got {}",
                stmt_kind(stmt)
            );
        }
    }

    // `not({ a = 1 })` must stay a parenthesized expression, not `LuaHuggingCall`.
    let not_tbl = parse_stmt_lang("local x = not({ a = 1 })", MacroLang::Lua);
    let Statement::Line(formatted) = not_tbl else {
        panic!("expected Line for `not({{ a = 1 }})`");
    };
    fn contains_lua_hugging(formatted: &crate::ir::FormattedCode) -> bool {
        formatted.args().iter().any(|arg| match arg {
            crate::ir::QuoteArg::Layout { code, spec } => {
                matches!(spec, crate::ir::LayoutPlan::LuaHuggingCall) || contains_lua_hugging(code)
            }
            _ => false,
        })
    }
    assert!(
        !contains_lua_hugging(&formatted),
        "`not({{ a = 1 }})` must not lower as LuaHuggingCall"
    );
}

#[test]
fn kotlin_try_catch_finally_do_while_and_multiline_blocks_parse_and_accumulate_errors() {
    use crate::ir::ControlFlowEnding;

    // try / catch / finally chains as one ControlFlow with 3 branches.
    let try_stmt = parse_stmt_lang(
        "try { work() } catch (e: IOException) { recover(e) } finally { cleanup() }",
        MacroLang::Kotlin,
    );
    let Statement::ControlFlow { branches, ending } = try_stmt else {
        panic!("expected ControlFlow for Kotlin try/catch/finally");
    };
    assert_eq!(branches.len(), 3);
    assert!(matches!(ending, ControlFlowEnding::Default));

    // do { ... } while (cond) attaches a TrailingClause without requiring `;`.
    let do_stmt = parse_stmt_lang("do { step() } while (hasNext())", MacroLang::Kotlin);
    let Statement::ControlFlow { branches, ending } = do_stmt else {
        panic!("expected ControlFlow for Kotlin do/while");
    };
    assert_eq!(branches.len(), 1);
    assert!(matches!(
        ending,
        ControlFlowEnding::TrailingClause(ref clause) if !clause.terminated
    ));

    // Multiline `with(b) { ... }`, `get() { ... }`, `set(v) { ... }`, `constructor(...) { ... }`,
    // and multiline `val f = { ... }` classify as ControlFlow blocks (even with trailing `;`).
    for src in [
        "with(b) {\n append(1)\n }",
        "with(b) {\n append(1)\n };",
        "get() {\n return 1\n }",
        "set(v) {\n field = v\n }",
        "constructor(x: Int) {\n value = x\n }",
        "val f = {\n val x = 1\n x + 2\n }",
        "val f = {\n val x = 1\n x + 2\n };",
    ] {
        let stmt = parse_stmt_lang(src, MacroLang::Kotlin);
        assert!(
            matches!(stmt, Statement::ControlFlow { .. }),
            "expected ControlFlow for {src:?}, got {}",
            stmt_kind(&stmt)
        );
    }

    // Single-line trailing lambdas and empty `{}` declarations stay inline `Line`s.
    for src in [
        "val evens = items.filter { it > 0 }.map { it * 2 }",
        "with(b) { append(1) }",
        "fun noop() {}",
        "class Empty {}",
        "get() {}",
        "val empty = {}",
    ] {
        let stmt = parse_stmt_lang(src, MacroLang::Kotlin);
        assert!(
            matches!(stmt, Statement::Line(_)),
            "expected Line for {src:?}, got {}",
            stmt_kind(&stmt)
        );
    }

    // Multi-error accumulation across Kotlin try/catch/finally and do/while.
    let try_err: proc_macro2::TokenStream =
        "Kotlin { try { $L(let) } catch (e: $T(struct)) { $N(enum) } finally { $L(impl) } }"
            .parse()
            .unwrap();
    let err = match super::super::parse_input(try_err) {
        Ok(_) => panic!("expected 4 accumulated errors in Kotlin try/catch/finally"),
        Err(err) => err,
    };
    assert_eq!(err.into_iter().count(), 4);

    let do_err: proc_macro2::TokenStream = "Kotlin { do { $L(let) } while ($N(struct)) }"
        .parse()
        .unwrap();
    let err = match super::super::parse_input(do_err) {
        Ok(_) => panic!("expected 2 accumulated errors in Kotlin do/while"),
        Err(err) => err,
    };
    assert_eq!(err.into_iter().count(), 2);

    // Chained `else when` exercises the non-`if` `else` branch classification.
    let chained = parse_stmt_lang(
        "if (a) { b() } else when (c) { 1 -> d() }",
        MacroLang::Kotlin,
    );
    let Statement::ControlFlow { branches, .. } = chained else {
        panic!("expected ControlFlow for Kotlin if / else when");
    };
    assert_eq!(branches.len(), 2);

    // Labeled `loop@ do { ... } while (cond)` and `$N(lbl)@ do { ... } while (cond)`
    // classify as `BranchIntent::Do` and chain `while (cond)` onto `}`.
    for src in [
        "loop@ do { step() } while (hasNext())",
        "$N(lbl)@ do { step() } while (hasNext())",
    ] {
        let stmt = parse_stmt_lang(src, MacroLang::Kotlin);
        let Statement::ControlFlow { branches, ending } = stmt else {
            panic!("expected ControlFlow for {src:?}");
        };
        assert_eq!(branches.len(), 1, "{src}");
        assert_eq!(branches[0].intent, crate::ir::BranchIntent::Do, "{src}");
        assert!(
            matches!(ending, ControlFlowEnding::TrailingClause(ref clause) if !clause.terminated),
            "{src}"
        );
    }

    // Expression-body `fun` / `get` with inline trailing lambdas or lambda
    // literals stay inline `Line`s; `fun ... = if (...) { ... }` stays `ControlFlow`.
    for src in [
        "fun getEvens(items: List<Int>) = items.filter { it > 0 }.map { it * 2 }",
        "fun makeAdder() = { x: Int -> x + 1 }",
        "get() = items.filter { it > 0 }",
        "items.forEach lit@{ if (it == 0) return@lit }",
    ] {
        let stmt = parse_stmt_lang(src, MacroLang::Kotlin);
        assert!(
            matches!(stmt, Statement::Line(_)),
            "expected Line for {src:?}, got {}",
            stmt_kind(&stmt)
        );
    }
    assert!(matches!(
        parse_stmt_lang(
            "fun choose(ok: Boolean) = if (ok) { 1 } else { 2 }",
            MacroLang::Kotlin
        ),
        Statement::ControlFlow { .. }
    ));

    // Single-line `when` branch blocks expand cleanly without chaining `else ->`.
    let when_stmt = parse_stmt_lang(
        "when (x) {\n    1 -> { log(\"one\") }\n    2 -> log(\"two\")\n    else -> { log(\"other\") }\n}",
        MacroLang::Kotlin,
    );
    let Statement::ControlFlow { branches, .. } = when_stmt else {
        panic!("expected ControlFlow for when");
    };
    assert_eq!(branches.len(), 1);
    assert_eq!(branches[0].body.len(), 3);
    assert!(matches!(branches[0].body[0], Statement::ControlFlow { .. }));
    assert!(matches!(branches[0].body[1], Statement::Line(_)));
    assert!(matches!(branches[0].body[2], Statement::ControlFlow { .. }));
}

fn stmt_kind(s: &Statement) -> &'static str {
    match s {
        Statement::Terminated(_) => "Statement",
        Statement::Line(_) => "Line",
        Statement::BlankLine => "BlankLine",
        Statement::Comment(_) => "Comment",
        Statement::Attr(_) => "Attr",
        Statement::ControlFlow { .. } => "ControlFlow",
        Statement::Indent => "Indent",
        Statement::Dedent => "Dedent",
        Statement::SpliceEach { .. } => "SpliceEach",
        Statement::MetaIf { .. } => "MetaIf",
        Statement::MetaFor { .. } => "MetaFor",
        Statement::InlineFor { .. } => "InlineFor",
        Statement::MetaLet { .. } => "MetaLet",
        Statement::ParenBlock { .. } => "ParenBlock",
        Statement::BraceBlock { .. } => "BraceBlock",
    }
}

#[test]
fn swift_do_catch_repeat_while_switch_and_closures_parse_cleanly() {
    // `do { ... } catch ... { ... } catch { ... }` chains into one ControlFlow statement.
    let stmt = parse_stmt_lang(
        "do { try run() } catch let e as MyError { log(e) } catch MyError.a where ok { retry() } catch { fallback() }",
        MacroLang::Swift,
    );
    let Statement::ControlFlow { branches, ending } = stmt else {
        panic!("expected ControlFlow for Swift do/catch");
    };
    assert_eq!(branches.len(), 4);
    assert_eq!(branches[0].condition.format(), "do");
    assert_eq!(branches[1].condition.format(), "catch let e as MyError");
    assert_eq!(branches[2].condition.format(), "catch MyError.a where ok");
    assert_eq!(branches[3].condition.format(), "catch");
    assert!(matches!(ending, crate::ir::ControlFlowEnding::Default));

    // Bare `catch` with trailing inline comment stays tight before `{`.
    let stmt = parse_stmt_lang(
        "do { try run() } catch $comment(\"fallback\") { stop() }",
        MacroLang::Swift,
    );
    let Statement::ControlFlow { branches, .. } = stmt else {
        panic!("expected ControlFlow for Swift do/catch with comment");
    };
    assert_eq!(branches[1].condition.format(), "catch%L");

    // `repeat { ... } while cond` attaches the trailing `while` clause.
    let stmt = parse_stmt_lang(
        "repeat {\n    step()\n} while count < limit\n",
        MacroLang::Swift,
    );
    let Statement::ControlFlow { branches, ending } = stmt else {
        panic!("expected ControlFlow for Swift repeat/while");
    };
    assert_eq!(branches.len(), 1);
    assert_eq!(branches[0].condition.format(), "repeat");
    let crate::ir::ControlFlowEnding::TrailingClause(clause) = ending else {
        panic!("expected TrailingClause for Swift repeat/while");
    };
    assert_eq!(clause.code.format(), " while count < limit");
    assert!(!clause.terminated);

    // `repeat { ... } while cond;` consumes optional DSL semicolon.
    let stmt = parse_stmt_lang("repeat { step(); } while count < limit;", MacroLang::Swift);
    let Statement::ControlFlow {
        ending: crate::ir::ControlFlowEnding::TrailingClause(clause),
        ..
    } = stmt
    else {
        panic!("expected TrailingClause for terminated Swift repeat/while");
    };
    assert!(clause.terminated);

    // `switch` dedents `case`, `default`, `@unknown default`, and leading comments.
    let stmt = parse_stmt_lang(
        "switch value {\n$comment(\"first\")\ncase .a:\n    run()\ndefault:\n    stop()\n@unknown default:\n    fail()\n}",
        MacroLang::Swift,
    );
    let Statement::ControlFlow { branches, .. } = stmt else {
        panic!("expected ControlFlow for Swift switch");
    };
    let kinds: Vec<&str> = branches[0].body.iter().map(stmt_kind).collect();
    assert_eq!(
        kinds,
        vec![
            "Dedent", "Comment", "Line", "Indent", "Line", "Dedent", "Line", "Indent", "Line",
            "Dedent", "Line", "Indent", "Line",
        ]
    );

    // Multiline Swift closure with opening-line `in` header produces `BraceBlock`.
    let stmt = parse_stmt_lang(
        "let f: (Int) -> Int = { (x: Int) -> Int in\n    return x * 2\n}",
        MacroLang::Swift,
    );
    let Statement::BraceBlock { header, body } = stmt else {
        panic!("expected BraceBlock for multiline Swift closure with `in` header");
    };
    assert!(header.format().contains("{ "), "{}", header.format());
    assert!(header.format().ends_with(" in"), "{}", header.format());
    assert_eq!(body.len(), 1);

    // Multiline trailing closure without `in` produces `ControlFlow`.
    let stmt = parse_stmt_lang(
        "fetch(url: endpoint) {\n    print(response)\n}",
        MacroLang::Swift,
    );
    assert!(matches!(stmt, Statement::ControlFlow { .. }));

    // `return { (x: Int) -> Int in ... }` and `try await` prefixes parse as `BraceBlock`.
    let stmt = parse_stmt_lang(
        "return { (x: Int) -> Int in\n    x + 1\n}",
        MacroLang::Swift,
    );
    let Statement::BraceBlock { header, body } = stmt else {
        panic!("expected BraceBlock for Swift `return {{ ... in ... }}` closure");
    };
    assert_eq!(header.format(), "return { %L -> Int in");
    assert_eq!(body.len(), 1);

    let stmt = parse_stmt_lang(
        "return try await make { response in\n    response\n}",
        MacroLang::Swift,
    );
    assert!(matches!(stmt, Statement::BraceBlock { .. }));

    // Multiline inline `$if`/`$else` directives in Swift stay expression statements, not ControlFlow.
    let stmt = parse_stmt_lang(
        "let x = $if(flag) {\n    1\n} $else {\n    2\n}",
        MacroLang::Swift,
    );
    assert!(
        matches!(stmt, Statement::Line(_)),
        "got {}",
        stmt_kind(&stmt)
    );
    let stmt = parse_stmt_lang("return $if(flag) {\n    a\n}", MacroLang::Swift);
    assert!(
        matches!(stmt, Statement::Line(_)),
        "got {}",
        stmt_kind(&stmt)
    );

    // Labeled `do`/`catch`, labeled/commented `repeat`/`while`, and `switch` expressions.
    let stmt = parse_stmt_lang(
        "outer: do {\n    try run()\n} catch {\n    fallback()\n}",
        MacroLang::Swift,
    );
    let Statement::ControlFlow { branches, .. } = stmt else {
        panic!("expected ControlFlow for labeled Swift do/catch");
    };
    assert_eq!(branches.len(), 2);
    assert_eq!(branches[0].condition.format(), "outer: do");
    assert_eq!(branches[1].condition.format(), "catch");

    let stmt = parse_stmt_lang(
        "outer: repeat {\n    step()\n} while running",
        MacroLang::Swift,
    );
    let Statement::ControlFlow {
        ending: crate::ir::ControlFlowEnding::TrailingClause(clause),
        ..
    } = stmt
    else {
        panic!("expected TrailingClause for labeled Swift repeat/while");
    };
    assert_eq!(clause.code.format(), " while running");

    let stmt = parse_stmt_lang(
        "repeat $comment(\"loop\") {\n    step()\n} while running",
        MacroLang::Swift,
    );
    let Statement::ControlFlow {
        branches,
        ending: crate::ir::ControlFlowEnding::TrailingClause(clause),
    } = stmt
    else {
        panic!("expected TrailingClause for commented Swift repeat/while");
    };
    assert_eq!(branches[0].condition.format(), "repeat%L");
    assert_eq!(clause.code.format(), " while running");

    for switch_src in [
        "outer: switch color {\ncase .red:\n    break outer\ndefault:\n    break outer\n}",
        "let label = switch color {\ncase .red:\n    \"red\"\ndefault:\n    \"other\"\n}",
        "return switch color {\ncase .red:\n    \"red\"\ndefault:\n    \"other\"\n}",
        "return try await switch color {\ncase .red:\n    \"red\"\ndefault:\n    \"other\"\n}",
    ] {
        let stmt = parse_stmt_lang(switch_src, MacroLang::Swift);
        let Statement::ControlFlow { branches, .. } = stmt else {
            panic!("expected ControlFlow for `{switch_src}`");
        };
        let kinds: Vec<&str> = branches[0].body.iter().map(stmt_kind).collect();
        assert_eq!(
            kinds,
            vec![
                "Dedent", "Line", "Indent", "Line", "Dedent", "Line", "Indent", "Line"
            ],
            "switch body dedent mismatch for `{switch_src}`"
        );
    }
}

#[test]
fn swift_control_flow_and_closures_accumulate_multiple_errors() {
    // Missing `{` after `catch` combines with earlier errors inside `do` body.
    let input: TokenStream = "Swift { do { let x = $L(let) } catch MyError.failed }"
        .parse()
        .unwrap();
    let err = match super::super::parse_input(input) {
        Ok(_) => panic!("expected Swift do/catch errors"),
        Err(err) => err,
    };
    let messages: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(
        messages[0].contains("invalid $L expression"),
        "{messages:?}"
    );
    assert!(
        messages[1].contains("expected `{` after `catch`"),
        "{messages:?}"
    );

    // `repeat { ... } while ...` combines body and trailing-clause errors.
    let input: TokenStream = "Swift { repeat {\n    step($L(let))\n} while $N(struct) }"
        .parse()
        .unwrap();
    let err = match super::super::parse_input(input) {
        Ok(_) => panic!("expected Swift repeat/while errors"),
        Err(err) => err,
    };
    let messages: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(
        messages[0].contains("invalid $L expression"),
        "{messages:?}"
    );
    assert!(
        messages[1].contains("invalid $N expression"),
        "{messages:?}"
    );

    // Multiline closure combines prefix, opening-line signature, and body errors.
    let input: TokenStream = "Swift { let $N(struct) = { (x: $T(let)) in\n    return $L(enum)\n} }"
        .parse()
        .unwrap();
    let err = match super::super::parse_input(input) {
        Ok(_) => panic!("expected Swift multiline closure errors"),
        Err(err) => err,
    };
    let messages: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(messages.len(), 3, "{messages:?}");
    assert!(
        messages[0].contains("invalid $N expression"),
        "{messages:?}"
    );
    assert!(
        messages[1].contains("invalid $T expression"),
        "{messages:?}"
    );
    assert!(
        messages[2].contains("invalid $L expression"),
        "{messages:?}"
    );
}

#[test]
fn scala_control_flow_braces_and_lambdas_classify_accurately() {
    // Parameterless `def foo: Int = { ... }` is a control-flow block.
    let def_stmt = parse_stmt_lang("def foo: Int = {\n  val a = 1\n  a\n}", MacroLang::Scala);
    assert!(matches!(def_stmt, Statement::ControlFlow { .. }));

    // Empty `{}` on `class Empty {}`, `def noop(): Unit = {}`, `list.map {}` stays inline.
    for inline_src in [
        "class Empty {}",
        "def noop(): Unit = {}",
        "val x = list.map {}",
        "val y = list.map { x => x + 1 }",
        "val z = items.filter { x => x > 0 }.map { x => x * 2 }",
    ] {
        let stmt = parse_stmt_lang(inline_src, MacroLang::Scala);
        assert!(
            matches!(stmt, Statement::Line(_) | Statement::Terminated(_)),
            "expected inline statement for `{inline_src}`"
        );
    }

    // Multiline block lambda keeps opening-line `x =>` on the `{` header.
    let lambda_stmt = parse_stmt_lang(
        "val ys = list.map { x =>\n  val y = x + 1\n  y * 2\n}",
        MacroLang::Scala,
    );
    assert!(matches!(lambda_stmt, Statement::BraceBlock { .. }));

    // `try { ... } catch { ... } finally { ... }` chains into 3 branches.
    let try_stmt = parse_stmt_lang(
        "try { risky() } catch { case e: Exception => handle(e) } finally { cleanup() }",
        MacroLang::Scala,
    );
    let Statement::ControlFlow { branches, .. } = try_stmt else {
        panic!("expected ControlFlow for try/catch/finally");
    };
    assert_eq!(branches.len(), 3);
    assert_eq!(branches[1].condition.format(), "catch");
    assert_eq!(branches[2].condition.format(), "finally");

    // `for { ... } yield (a, b)` attaches a `TrailingClause`.
    let for_yield_expr = parse_stmt_lang(
        "val pairs = for {\n  a <- xs\n} yield (a, a)",
        MacroLang::Scala,
    );
    let Statement::ControlFlow { branches, ending } = for_yield_expr else {
        panic!("expected ControlFlow for for-yield expr");
    };
    assert_eq!(branches.len(), 1);
    assert!(matches!(
        ending,
        crate::ir::ControlFlowEnding::TrailingClause(_)
    ));

    // `for { ... } yield { ... }` chains `yield` as a second branch.
    let for_yield_block = parse_stmt_lang(
        "val pairs = for {\n  a <- xs\n} yield {\n  a * 2\n}",
        MacroLang::Scala,
    );
    let Statement::ControlFlow { branches, .. } = for_yield_block else {
        panic!("expected ControlFlow for for-yield block");
    };
    assert_eq!(branches.len(), 2);
    assert_eq!(branches[1].condition.format(), "yield");

    // Semicolon-free `for { ... } yield expr` splits cleanly at the next statement line.
    let ts: TokenStream = "Scala { val pairs = for {\n  a <- xs\n} yield a\nval next = 1 }"
        .parse()
        .unwrap();
    let parsed = super::super::parse_input(ts).unwrap();
    assert_eq!(parsed.statements.len(), 2);
    assert!(matches!(
        parsed.statements[0],
        Statement::ControlFlow {
            ending: crate::ir::ControlFlowEnding::TrailingClause(_),
            ..
        }
    ));

    // Standalone multiline lambda with empty prefix, empty chained try/catch,
    // single-line non-lambda blocks (`if`, `case class`, `case object`),
    // bare blocks, annotation-only blocks, partial-function blocks, and `$for`.
    let standalone_lambda = parse_stmt_lang("{ x =>\n  x + 1\n}", MacroLang::Scala);
    assert!(matches!(standalone_lambda, Statement::BraceBlock { .. }));

    let empty_try = parse_stmt_lang("try {} catch { case _ => () }", MacroLang::Scala);
    assert!(matches!(empty_try, Statement::ControlFlow { .. }));

    let single_if = parse_stmt_lang("if (cond) { work() }", MacroLang::Scala);
    assert!(matches!(single_if, Statement::ControlFlow { .. }));

    let single_case_class =
        parse_stmt_lang("case class Foo(x: Int) { def y = x }", MacroLang::Scala);
    assert!(matches!(single_case_class, Statement::ControlFlow { .. }));

    let single_case_obj = parse_stmt_lang("case object Bar { val x = 1 }", MacroLang::Scala);
    assert!(matches!(single_case_obj, Statement::ControlFlow { .. }));

    let bare_block = parse_stmt_lang("{\n  val x = 1\n}", MacroLang::Scala);
    assert!(matches!(bare_block, Statement::ControlFlow { .. }));

    let ann_block = parse_stmt_lang("@ann {\n  1\n}", MacroLang::Scala);
    assert!(matches!(ann_block, Statement::ControlFlow { .. }));

    let pf_next_line = parse_stmt_lang("items.map {\n  case 1 => 2\n}", MacroLang::Scala);
    assert!(matches!(pf_next_line, Statement::ControlFlow { .. }));

    let pf_same_line = parse_stmt_lang("items.map { case 1 =>\n  2\n}", MacroLang::Scala);
    assert!(matches!(pf_same_line, Statement::ControlFlow { .. }));

    let for_dir = parse_stmt_lang("$for(x in xs) { val y = $N(x); }", MacroLang::Scala);
    assert!(matches!(for_dir, Statement::MetaFor { .. }));

    // Multiline inline `$if`/`$else` directive inside a Scala statement.
    let inline_if = parse_stmt_lang(
        "val x = $if(flag) {\n  1\n} $else {\n  2\n};",
        MacroLang::Scala,
    );
    assert!(matches!(inline_if, Statement::Terminated(_)));
}

#[test]
fn scala_control_flow_and_lambdas_accumulate_multiple_errors() {
    // Missing `{` after `catch` combines with earlier errors inside `try` body.
    let try_input: TokenStream = "Scala { try { val x = $L(let) } catch broken }"
        .parse()
        .unwrap();
    let try_err = match super::super::parse_input(try_input) {
        Ok(_) => panic!("expected Scala try/catch errors"),
        Err(err) => err,
    };
    let try_messages: Vec<String> = try_err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(try_messages.len(), 2, "{try_messages:?}");
    assert!(
        try_messages[0].contains("invalid $L expression"),
        "{try_messages:?}"
    );
    assert!(
        try_messages[1].contains("expected `{` after `catch`/`finally`"),
        "{try_messages:?}"
    );

    // `for { ... } yield ...` combines body and trailing yield clause errors.
    let for_input: TokenStream = "Scala { val res = for {\n  x <- $L(let)\n} yield $N(struct) }"
        .parse()
        .unwrap();
    let for_err = match super::super::parse_input(for_input) {
        Ok(_) => panic!("expected Scala for/yield errors"),
        Err(err) => err,
    };
    let for_messages: Vec<String> = for_err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(for_messages.len(), 2, "{for_messages:?}");
    assert!(
        for_messages[0].contains("invalid $L expression"),
        "{for_messages:?}"
    );
    assert!(
        for_messages[1].contains("invalid $N expression"),
        "{for_messages:?}"
    );

    // Multiline block lambda combines prefix, opening-line signature, and body errors.
    let lambda_input: TokenStream =
        "Scala { val $N(struct) = items.map { $N(enum) =>\n  $L(let)\n} }"
            .parse()
            .unwrap();
    let lambda_err = match super::super::parse_input(lambda_input) {
        Ok(_) => panic!("expected Scala multiline lambda errors"),
        Err(err) => err,
    };
    let lambda_messages: Vec<String> = lambda_err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(lambda_messages.len(), 3, "{lambda_messages:?}");
    assert!(
        lambda_messages[0].contains("invalid $N expression"),
        "{lambda_messages:?}"
    );
    assert!(
        lambda_messages[1].contains("invalid $N expression"),
        "{lambda_messages:?}"
    );
    assert!(
        lambda_messages[2].contains("invalid $L expression"),
        "{lambda_messages:?}"
    );
}

#[test]
fn csharp_control_flow_switch_properties_and_error_accumulation() {
    // `try { ... } catch (...) when (...) { ... } catch { ... } finally { ... }`
    // chains into one ControlFlow statement.
    let stmt = parse_stmt_lang(
        "try { Risky(); } catch (InvalidOperationException ex) when (ex.Message.Length > 0) { Log(ex); } catch { Rethrow(); } finally { Cleanup(); }",
        MacroLang::CSharp,
    );
    let Statement::ControlFlow { branches, ending } = stmt else {
        panic!("expected ControlFlow for C# try/catch/finally");
    };
    assert_eq!(branches.len(), 4);
    assert_eq!(branches[0].condition.format(), "try");
    assert!(branches[1].condition.format().starts_with("catch "));
    assert_eq!(branches[2].condition.format(), "catch");
    assert_eq!(branches[3].condition.format(), "finally");
    assert!(matches!(ending, crate::ir::ControlFlowEnding::Default));

    // `do { ... } while (cond);` attaches the trailing `while` clause.
    let stmt = parse_stmt_lang("do { Step(); } while (cond);", MacroLang::CSharp);
    let Statement::ControlFlow { branches, ending } = stmt else {
        panic!("expected ControlFlow for C# do/while");
    };
    assert_eq!(branches.len(), 1);
    assert_eq!(branches[0].intent, crate::ir::BranchIntent::Do);
    let crate::ir::ControlFlowEnding::TrailingClause(clause) = ending else {
        panic!("expected TrailingClause for C# do/while");
    };
    assert!(clause.terminated);

    // Block lambdas and `switch` expressions preserve trailing `;`.
    for src in [
        "Action a = () => { Work(); };",
        "var r = shape switch { Circle c => c.R, _ => 0, };",
    ] {
        let stmt = parse_stmt_lang(src, MacroLang::CSharp);
        assert!(
            matches!(
                stmt,
                Statement::ControlFlow {
                    ending: crate::ir::ControlFlowEnding::Semicolon,
                    ..
                }
            ),
            "expected ControlFlowEnding::Semicolon for {src:?}, got {}",
            stmt_kind(&stmt)
        );
    }

    // Single-line auto-properties, empty `{ }`, and initializers stay inline.
    for src in [
        "public string Name { get; set; }",
        "public string Title { get; init; } = \"\";",
        "public int Count { get; private set; }",
        "if (cond) { }",
        "var u = new User { Name = \"Ada\", Age = 30 };",
    ] {
        let stmt = parse_stmt_lang(src, MacroLang::CSharp);
        assert!(
            matches!(stmt, Statement::Line(_) | Statement::Terminated(_)),
            "expected inline statement for {src:?}, got {}",
            stmt_kind(&stmt)
        );
    }

    // `switch` statements keep `case`/`default` and leading comments at `+1x`
    // while indenting case bodies to `+2x`.
    let stmt = parse_stmt_lang(
        "switch (x) {\n$comment(\"one\")\ncase 1:\n    DoOne();\n    break;\ndefault:\n    DoDefault();\n    break;\n}",
        MacroLang::CSharp,
    );
    let Statement::ControlFlow { branches, .. } = stmt else {
        panic!("expected ControlFlow for C# switch");
    };
    let kinds: Vec<&str> = branches[0].body.iter().map(stmt_kind).collect();
    assert_eq!(
        kinds,
        vec![
            "Comment",
            "Line",
            "Indent",
            "Statement",
            "Statement",
            "Dedent",
            "Line",
            "Indent",
            "Statement",
            "Statement",
            "Dedent",
        ]
    );

    // Multi-error accumulation across `try`/`catch`/`finally` and `do`/`while`.
    let input: TokenStream = "CSharp { try { $L(let); } catch (Ex e) when ($N(struct)) { $L(enum); } finally { $L(fn); } }"
        .parse()
        .unwrap();
    let err = match super::super::parse_input(input) {
        Ok(_) => panic!("expected C# try/catch/finally errors"),
        Err(err) => err,
    };
    assert_eq!(err.into_iter().count(), 4);

    let input: TokenStream = "CSharp { do { $L(let); } while ($N(struct)); }"
        .parse()
        .unwrap();
    let err = match super::super::parse_input(input) {
        Ok(_) => panic!("expected C# do/while errors"),
        Err(err) => err,
    };
    assert_eq!(err.into_iter().count(), 2);

    // Missing `{` after `catch` / `finally` reports a clear diagnostic.
    let input: TokenStream = "CSharp { try { Work(); } catch (Exception ex) }"
        .parse()
        .unwrap();
    let err = match super::super::parse_input(input) {
        Ok(_) => panic!("expected missing brace error after C# catch"),
        Err(err) => err,
    };
    assert!(
        err.to_string()
            .contains("expected `{` after `catch`/`finally`"),
        "{err}"
    );

    // `switch` body rewriting recurses into `$if` / `$else_if` / `$else` branches.
    let stmt = parse_stmt_lang(
        "switch (x) {\n$if(a) {\ncase 1:\n    One();\n    break;\n} $else_if(b) {\ncase 2:\n    Two();\n    break;\n} $else {\ndefault:\n    Other();\n    break;\n}\n}",
        MacroLang::CSharp,
    );
    let Statement::ControlFlow { branches, .. } = stmt else {
        panic!("expected ControlFlow for C# switch with $if/$else_if/$else");
    };
    assert_eq!(branches[0].body.len(), 1);
    assert_eq!(stmt_kind(&branches[0].body[0]), "MetaIf");

    // Single-line brace classification without `;`: control headers, declaration
    // headers, lambdas, `switch` expressions, trailing `else`/`catch`, property
    // patterns, initializers, auto-properties, and `$for` directives.
    for (src, expect_cf) in [
        ("if (cond) { $C(body) }", true),
        ("public class Box { $C(members) }", true),
        ("enum Color { Red, Blue }", true),
        ("void Foo(int a, int b) { $C(body) }", true),
        ("Action f = () => { $C(body) }", true),
        ("var m = x switch { 1 => 2 }", true),
        ("try { $C(body) } catch { $C(err) }", true),
        ("var p = obj is { Length: > 0 }", false),
        ("var u = new User { Name = \"Ada\" }", false),
        ("var broken = { get; private }", true),
        ("var broken2 = { get x }", false),
        ("var plain = { 1, 2 }", false),
        ("var x = $for(i in xs) { $L(i) };", false),
        ("private get { $C(body) }", false),
        (
            "public class Factory<T> where T : new() { public T Make() { return new T(); } }",
            true,
        ),
        (
            "public void Create<T>() where T : new() { if (ok) { Work(); } }",
            true,
        ),
        ("public new void Work() { if (ok) { DoWork(); } }", true),
        (
            "public new int Value { get { return _v; } set { _v = value; } }",
            true,
        ),
        ("var t = new() { Name = \"Ada\" }", false),
        ("var arr = new[] { 1, 2 }", false),
    ] {
        let stmt = parse_stmt_lang(src, MacroLang::CSharp);
        assert_eq!(
            matches!(stmt, Statement::ControlFlow { .. }),
            expect_cf,
            "unexpected brace classification for {src:?}: {}",
            stmt_kind(&stmt)
        );
    }
}

#[test]
fn dart_control_flow_switch_and_error_accumulation() {
    // `try { ... } on Type { ... } on Type catch (e, s) { ... } catch (e) { ... } finally { ... }`
    let stmt = parse_stmt_lang(
        "try { work(); } on FormatException { a(); } on Exception catch (e, s) { b(e, s); } catch (e) { c(e); } finally { done(); }",
        MacroLang::Dart,
    );
    let Statement::ControlFlow { branches, ending } = stmt else {
        panic!("expected ControlFlow for Dart try/on/catch/finally");
    };
    assert_eq!(branches.len(), 5);
    assert_eq!(branches[0].condition.format(), "try");
    assert_eq!(branches[1].condition.format(), "on FormatException");
    assert_eq!(branches[2].condition.format(), "on Exception catch (e, s)");
    assert_eq!(branches[3].condition.format(), "catch (e)");
    assert_eq!(branches[4].condition.format(), "finally");
    assert!(matches!(ending, crate::ir::ControlFlowEnding::Default));

    // `do { ... } while (cond);` attaches trailing clause.
    let stmt = parse_stmt_lang("do {\n    step();\n} while (more());", MacroLang::Dart);
    let Statement::ControlFlow { branches, ending } = stmt else {
        panic!("expected ControlFlow for Dart do/while");
    };
    assert_eq!(branches.len(), 1);
    assert_eq!(branches[0].condition.format(), "do");
    let crate::ir::ControlFlowEnding::TrailingClause(clause) = ending else {
        panic!("expected TrailingClause for Dart do/while");
    };
    assert!(clause.terminated);

    // Dart `switch` statement indents case body statements (+1x case, +2x body),
    // while Dart 3 `switch` expression does NOT wrap arms in Indent/Dedent.
    let switch_stmt = parse_stmt_lang(
        "switch (code) {\n    case 0:\n    case 1:\n        handleSmall();\n        break;\n    default:\n        handleOther();\n}",
        MacroLang::Dart,
    );
    let Statement::ControlFlow { branches, .. } = switch_stmt else {
        panic!("expected ControlFlow for Dart switch statement");
    };
    let kinds: Vec<&str> = branches[0].body.iter().map(stmt_kind).collect();
    assert_eq!(
        kinds,
        vec![
            "Line",
            "Line",
            "Indent",
            "Statement",
            "Statement",
            "Dedent",
            "Line",
            "Indent",
            "Statement",
            "Dedent",
        ]
    );

    let switch_expr = parse_stmt_lang(
        "final label = switch (code) {\n    0 => \"zero\",\n    _ => \"other\",\n};",
        MacroLang::Dart,
    );
    let Statement::ControlFlow { branches, ending } = switch_expr else {
        panic!("expected ControlFlow for Dart switch expression");
    };
    assert!(matches!(ending, crate::ir::ControlFlowEnding::Semicolon));
    assert!(
        branches[0]
            .body
            .iter()
            .all(|s| !matches!(s, Statement::Indent | Statement::Dedent)),
        "switch expression arms must not gain extra Indent/Dedent"
    );

    // Semicolon-terminated closure parses as terminated ControlFlow.
    let closure = parse_stmt_lang(
        "final f = (int x) async* {\n    yield x;\n};",
        MacroLang::Dart,
    );
    let Statement::ControlFlow { ending, .. } = closure else {
        panic!("expected ControlFlow for Dart multiline closure");
    };
    assert!(matches!(ending, crate::ir::ControlFlowEnding::Semicolon));

    // Multi-error accumulation in Dart `try`/`on`/`catch`/`finally` and `do`/`while`.
    let input: TokenStream =
        "Dart { try { $L(let); } on $T(struct) { $N(enum); } catch (e) { $L(fn); } finally { $N(type); } }"
            .parse()
            .unwrap();
    let err = match super::super::parse_input(input) {
        Ok(_) => panic!("expected Dart try/on/catch/finally errors"),
        Err(err) => err,
    };
    let messages: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(messages.len(), 5, "{messages:?}");

    let input: TokenStream = "Dart { do { $L(let); } while ($N(struct)); }"
        .parse()
        .unwrap();
    let err = match super::super::parse_input(input) {
        Ok(_) => panic!("expected Dart do/while errors"),
        Err(err) => err,
    };
    let messages: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(messages.len(), 2, "{messages:?}");

    // Missing `{` after `on` combines with earlier `try` body errors.
    let input: TokenStream = "Dart { try { $L(let); } on FormatException }"
        .parse()
        .unwrap();
    let err = match super::super::parse_input(input) {
        Ok(_) => panic!("expected missing brace error after on"),
        Err(err) => err,
    };
    let messages: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(
        messages[1].contains("expected `{` after `on`/`catch`/`finally`"),
        "{messages:?}"
    );

    // Labeled `switch` with `$if`/`$else_if`/`$else`, `$for`, blank lines,
    // empty chained `try {} catch (e) {} finally {}`, and `async` closure.
    for src in [
        "Dart { outer: switch (code) {\n    $if(a) {\n        case 1:\n            one();\n            break;\n    } $else_if(b) {\n        case 2:\n            two();\n            break;\n    } $else {\n        default:\n            other();\n    }\n\n    $for(k in ks) {\n        case $N(k):\n            work($N(k));\n            break;\n    }\n} }",
        "Dart { try {} catch (e) {} finally {} }",
        "Dart { final f = (int x) async {\n    return await work(x);\n}; }",
        "Dart { callback ??= (int x) {\n    work(x);\n}; }",
    ] {
        let input: TokenStream = src.parse().unwrap();
        assert!(
            super::super::parse_input(input).is_ok(),
            "failed to parse Dart control-flow case: {src}"
        );
    }

    // `$for` and `$if` emitting `case:` after an earlier `case:` close the
    // prior case body indent before emitting the meta block, and `case 0: $comment(...)`
    // stays at `+1x`.
    let sw = parse_stmt_lang(
        "switch (code) {\n    case 0: $comment(\"zero\")\n        return 0;\n    $for(k in ks) {\n        case $N(k):\n            return $N(k);\n    }\n    $if(flag) {\n        case 4:\n            return 4;\n    }\n    default: $comment(\"other\")\n        return -1;\n}",
        MacroLang::Dart,
    );
    let Statement::ControlFlow { branches, .. } = sw else {
        panic!("expected ControlFlow for Dart switch with meta cases");
    };
    let kinds: Vec<&str> = branches[0].body.iter().map(stmt_kind).collect();
    assert_eq!(
        kinds,
        vec![
            "Line",
            "Indent",
            "Statement",
            "Dedent",
            "MetaFor",
            "MetaIf",
            "Line",
            "Indent",
            "Statement",
            "Dedent",
        ]
    );
}

#[test]
fn php_control_flow_declarations_switch_and_error_accumulation() {
    // Non-empty Allman declarations (`class`, `interface`, `trait`, `enum`,
    // named `function`/method) emit `Statement::BraceBlock`, while empty ones
    // collapse onto one inline `Statement::Line`.
    for decl in [
        "class Box {\n    public int $$x;\n}",
        "interface Runner {\n    public function run(): void;\n}",
        "trait Helper {\n    public function help(): void {}\n}",
        "enum Color: string {\n    case Red = \"red\";\n}",
        "public function work(int $$a): int {\n    return $$a;\n}",
        "class WithSemi {\n    public int $$x;\n};",
    ] {
        let stmt = parse_stmt_lang(decl, MacroLang::Php);
        assert!(
            matches!(stmt, Statement::BraceBlock { .. }),
            "expected BraceBlock for PHP declaration {decl:?}, got {}",
            stmt_kind(&stmt)
        );
    }

    for empty_decl in [
        "class Empty {}",
        "interface Marker {}",
        "trait Blank {}",
        "enum EmptyEnum {}",
        "public function noop(): void {}",
    ] {
        let stmt = parse_stmt_lang(empty_decl, MacroLang::Php);
        assert!(
            matches!(stmt, Statement::Line(_)),
            "expected collapsed inline Line for {empty_decl:?}, got {}",
            stmt_kind(&stmt)
        );
    }

    // `try`/`catch`/`finally` chains into one `ControlFlow` with compact union
    // exception types in `catch (...)`.
    let try_stmt = parse_stmt_lang(
        "try { work(); } catch (FirstException|SecondException $$e) { log($$e); } finally { cleanup(); }",
        MacroLang::Php,
    );
    let Statement::ControlFlow { branches, ending } = try_stmt else {
        panic!("expected ControlFlow for PHP try/catch/finally");
    };
    assert_eq!(branches.len(), 3);
    assert_eq!(branches[0].condition.format(), "try");
    assert_eq!(
        branches[1].condition.format(),
        "catch (FirstException|SecondException $e)"
    );
    assert_eq!(branches[2].condition.format(), "finally");
    assert!(matches!(ending, crate::ir::ControlFlowEnding::Default));

    // `do { ... } while (...);` attaches trailing clause.
    let do_stmt = parse_stmt_lang("do {\n    step();\n} while ($$more);", MacroLang::Php);
    let Statement::ControlFlow { branches, ending } = do_stmt else {
        panic!("expected ControlFlow for PHP do/while");
    };
    assert_eq!(branches.len(), 1);
    assert_eq!(branches[0].condition.format(), "do");
    let crate::ir::ControlFlowEnding::TrailingClause(clause) = ending else {
        panic!("expected TrailingClause for PHP do/while");
    };
    assert!(clause.terminated);

    // Closures, `match (...) { ... };`, and anonymous classes preserve trailing `;`.
    for expr_block in [
        "$$fn = function (int $$x) use ($$y): int {\n    return $$x + $$y;\n};",
        "$$label = match ($$code) {\n    1 => \"one\",\n    default => \"other\",\n};",
        "$$obj = new class($$a) {\n    public function run(): void {}\n};",
    ] {
        let stmt = parse_stmt_lang(expr_block, MacroLang::Php);
        assert!(
            matches!(
                stmt,
                Statement::ControlFlow {
                    ending: crate::ir::ControlFlowEnding::Semicolon,
                    ..
                }
            ),
            "expected ControlFlowEnding::Semicolon for {expr_block:?}, got {}",
            stmt_kind(&stmt)
        );
    }

    // Empty closures and anonymous classes collapse inline and preserve `;`.
    for empty_expr in ["$$fn = function (): void {};", "$$obj = new class {};"] {
        let stmt = parse_stmt_lang(empty_expr, MacroLang::Php);
        assert!(
            matches!(stmt, Statement::Terminated(_)),
            "expected Terminated inline statement for {empty_expr:?}, got {}",
            stmt_kind(&stmt)
        );
    }

    // `switch` statements keep `case:` / `default:` at `+1x` and indent case
    // body statements to `+2x`, while `match` expressions do not add extra indent.
    let sw = parse_stmt_lang(
        "switch ($$code) {\n    case 0:\n    case 1:\n        handleSmall();\n        break;\n    default:\n        handleOther();\n        break;\n}",
        MacroLang::Php,
    );
    let Statement::ControlFlow { branches, .. } = sw else {
        panic!("expected ControlFlow for PHP switch");
    };
    let kinds: Vec<&str> = branches[0].body.iter().map(stmt_kind).collect();
    assert_eq!(
        kinds,
        vec![
            "Line",
            "Line",
            "Indent",
            "Statement",
            "Statement",
            "Dedent",
            "Line",
            "Indent",
            "Statement",
            "Statement",
            "Dedent",
        ]
    );

    // Multi-error accumulation across Allman declaration header + body,
    // `try`/`catch`/`finally`, `do`/`while`, and missing `{` diagnostics.
    let decl_input: TokenStream =
        "Php { class $N(struct) extends $T(let) { public function $N(enum)(): void { $L(for); } } }"
            .parse()
            .unwrap();
    let decl_err = match super::super::parse_input(decl_input) {
        Ok(_) => panic!("expected PHP declaration header + body errors"),
        Err(err) => err,
    };
    assert_eq!(decl_err.into_iter().count(), 4);

    // Same-line failing PHP Allman declarations preserve `next_pos` so the
    // second declaration's diagnostics are accumulated rather than dropped.
    let same_line_decls: TokenStream =
        "Php { class $N(struct) { $L(let); } class $N(enum) { $L(for); } }"
            .parse()
            .unwrap();
    let same_line_err = match super::super::parse_input(same_line_decls) {
        Ok(_) => panic!("expected accumulated errors from both same-line PHP declarations"),
        Err(err) => err,
    };
    assert_eq!(same_line_err.into_iter().count(), 4);

    let try_input: TokenStream =
        "Php { try { $L(let); } catch ($T(struct) $$e) { $L(enum); } finally { $L(for); } }"
            .parse()
            .unwrap();
    let try_err = match super::super::parse_input(try_input) {
        Ok(_) => panic!("expected PHP try/catch/finally errors"),
        Err(err) => err,
    };
    assert_eq!(try_err.into_iter().count(), 4);

    let do_input: TokenStream = "Php { do { $L(let); } while ($N(struct)); }"
        .parse()
        .unwrap();
    let do_err = match super::super::parse_input(do_input) {
        Ok(_) => panic!("expected PHP do/while errors"),
        Err(err) => err,
    };
    assert_eq!(do_err.into_iter().count(), 2);

    let missing_brace: TokenStream = "Php { try { $L(let); } catch (Exception $$e) }"
        .parse()
        .unwrap();
    let missing_err = match super::super::parse_input(missing_brace) {
        Ok(_) => panic!("expected missing brace error after PHP catch"),
        Err(err) => err,
    };
    let messages: Vec<String> = missing_err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(
        messages[1].contains("expected `{` after `catch`/`finally`"),
        "{messages:?}"
    );
}

#[test]
fn ocaml_brace_classification_match_dedenting_let_boundaries_and_recovery() {
    // Record literals, record updates, record types, constructor records, and
    // function bodies returning records stay `Statement::Line` (`BraceKind::Literal`),
    // even when multiline or semicolon-separated.
    for record_src in [
        "let p = { a = 1; b = 2 }",
        "let u = { p with a = 2; b = 3 }",
        "type t = { a : int; b : string }",
        "let f (x : int) = {\n    a = x;\n    b = true;\n}",
        "let wrapped = Some { a = 1; b = 2 }",
        "let punned = { name; age }",
    ] {
        let stmt = parse_stmt_lang(record_src, MacroLang::OCaml);
        assert!(
            matches!(stmt, Statement::Line(_)),
            "expected Line for OCaml record {record_src:?}, got {}",
            stmt_kind(&stmt)
        );
    }

    // OCaml DSL control-flow and module blocks parse as `Statement::ControlFlow`.
    for cf_src in [
        "module M {\n    let x = 1\n}",
        "module type S {\n    val x : int\n}",
        "if x > 0 {\n    1\n} else if x = 0 {\n    0\n} else {\n    -1\n}",
        "for i = 0 to 9 {\n    print_int i\n}",
        "while !r > 0 {\n    r := !r - 1\n}",
        "match x with {\n    | Some v -> v\n    | None -> 0\n}",
        "try f x with {\n    | Not_found -> 0\n}",
        "let describe x = match x with {\n    | Some v -> v\n    | None -> 0\n}",
        "let safe f x = try f x with {\n    | Not_found -> 0\n}",
    ] {
        let stmt = parse_stmt_lang(cf_src, MacroLang::OCaml);
        assert!(
            matches!(stmt, Statement::ControlFlow { .. }),
            "expected ControlFlow for OCaml block {cf_src:?}, got {}",
            stmt_kind(&stmt)
        );
    }

    // Standalone `match` / `try` dedents `| ` arms (and attached comments) to `+0x`
    // while indenting multiline arm body continuations to `+2x`, leaving
    // `let d x = match x with` undedented.
    let standalone_match = parse_stmt_lang(
        "match opt with {\n    $comment(\"present\")\n    | Some v ->\n        let s = string_of_int v in\n        s\n    | None ->\n        \"none\"\n}",
        MacroLang::OCaml,
    );
    let Statement::ControlFlow { branches, .. } = standalone_match else {
        panic!("expected ControlFlow for standalone match");
    };
    let kinds: Vec<&str> = branches[0].body.iter().map(stmt_kind).collect();
    assert_eq!(
        kinds,
        vec![
            "Dedent", "Comment", "Line", "Indent", "Indent", "Line", "Line", "Dedent", "Dedent",
            "Line", "Indent", "Indent", "Line", "Dedent",
        ]
    );

    let let_match = parse_stmt_lang(
        "let describe x = match x with {\n    | Some v -> v\n    | None -> 0\n}",
        MacroLang::OCaml,
    );
    let Statement::ControlFlow {
        branches: let_branches,
        ..
    } = let_match
    else {
        panic!("expected ControlFlow for let ... = match");
    };
    let let_kinds: Vec<&str> = let_branches[0].body.iter().map(stmt_kind).collect();
    assert_eq!(let_kinds, vec!["Line", "Line"]);

    // `rewrite_ocaml` indents `let ... =` bodies, keeps local `let ... in` (including
    // multiline `|>` pipe chains with standalone `in`) inside the body, and stops
    // indenting at subsequent top-level declarations (`let`, `type`, `module`, `open`,
    // `val`, `exception`, `external`, `include`).
    let parsed = super::super::parse_input(
        "OCaml {\n    let f x =\n        let y = x\n            |> inc\n        in\n        y + 1\n    let g z =\n        z * 2\n    type t = int\n    open List\n}"
            .parse()
            .unwrap(),
    )
    .unwrap();
    let top_kinds: Vec<&str> = parsed.statements.iter().map(stmt_kind).collect();
    assert_eq!(
        top_kinds,
        vec![
            "Line", // let f x =
            "Indent", "Line", // let y = x |> inc in
            "Line", // y + 1
            "Dedent", "Line", // let g z =
            "Indent", "Line", // z * 2
            "Dedent", "Line", // type t = int
            "Line", // open List
        ]
    );

    // Multi-error accumulation inside OCaml control flow and let bindings.
    let err_input: TokenStream =
        "OCaml {\n    module $N(struct) { let $N(let) = $L(enum) }\n    match $N(for) with { | _ -> $L(while) }\n}"
            .parse()
            .unwrap();
    let err = match super::super::parse_input(err_input) {
        Ok(_) => panic!("expected accumulated OCaml errors"),
        Err(err) => err,
    };
    assert_eq!(err.into_iter().count(), 5);

    // Additional OCaml rewrite, `in`-continuation negative paths, semicolon-terminated
    // record literal, comments inside/between `let` bodies, and meta-directives inside
    // standalone `match`.
    for valid_src in [
        "OCaml {\n    let p = { a = 1; b = 2 };\n}",
        "OCaml {\n    let f x =\n        $comment(\"body note\")\n        x + 1\n    $comment(\"next decl note\")\n    let g y =\n        $comment(\"trailing note\")\n}",
        "OCaml {\n    let f x =\n        let y = 1 in $comment(\"inline\")\n        $comment(\"after in\")\n        let z = 2 in\n        y + z\n    $comment(\"before blank\")\n\n    let h = 3\n}",
        "OCaml {\n    match x with {\n        (* pre-arm *)\n        let pre = 1 in\n        $comment(\"doc1\")\n        $comment(\"doc2\")\n        | A ->\n            1\n\n        $if(flag) {\n            | B -> 2\n        }\n        $for(v in vs) {\n            | $N(v) -> 3\n        }\n    }\n}",
        "OCaml {\n    let x = 1\n    in foo\n}",
        "OCaml {\n    foo\n    in\n}",
        "OCaml {\n    let x\n    in\n}",
        "OCaml {\n    let x = 1 in\n    in\n}",
        "OCaml {\n    let rec even n =\n        if n = 0 then true else odd (n - 1)\n    and odd n =\n        if n = 0 then false else even (n - 1)\n}",
        "OCaml {\n    let f x = $comment(\"note\")\n        x + 1\n}",
        "OCaml {\n    let f x =\n        let y =\n            let a = x + 1 in\n            a * 2\n        in\n        y + 1\n}",
        "OCaml {\n    let f x =\n        let unclosed =\n    type t = int\n}",
        "OCaml {\n    let f x =\n        let unclosed_eof =\n}",
        "OCaml {\n    let f x = try foo x { | _ -> 0 }\n}",
        "OCaml {\n    let f x = (try foo x) { $let(y = 1);\n        | _ -> 0 }\n}",
        "OCaml {\n    let f x = (match x with) { $let(y = 1);\n        | _ -> 0 }\n}",
        "OCaml {\n    let x = (~)\n    val cons : int -> int list -> int list\n    let m = (a + b) #method_call\n}",
    ] {
        let parsed = super::super::parse_input(valid_src.parse().unwrap());
        if let Err(err) = parsed {
            panic!("failed to parse {valid_src}: {err}");
        }
    }

    // Error recovery on OCaml `|>` continuation lines must advance past the
    // consumed continuation tokens and emit exactly one diagnostic (never
    // re-parsing the `|>` line and duplicating `syn::Error`).
    let pipe_err_input: TokenStream = "OCaml {\n    let x = a\n        |> f $N(struct)\n}"
        .parse()
        .unwrap();
    let pipe_err = match super::super::parse_input(pipe_err_input) {
        Ok(_) => panic!("expected single error on OCaml pipe continuation"),
        Err(err) => err,
    };
    let pipe_messages: Vec<String> = pipe_err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(pipe_messages.len(), 1, "{pipe_messages:?}");

    // `let ... = if ...` classifies as `BranchIntent::If` (not `Generic`).
    let let_if = parse_stmt_lang(
        "let f x = if x > 0 {\n    1\n} else {\n    2\n}",
        MacroLang::OCaml,
    );
    let Statement::ControlFlow { branches, .. } = let_if else {
        panic!("expected ControlFlow for OCaml let ... = if");
    };
    assert_eq!(branches[0].intent, crate::ir::BranchIntent::If);
    assert_eq!(branches[1].intent, crate::ir::BranchIntent::Else);
}
