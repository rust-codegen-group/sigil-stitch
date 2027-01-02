use super::*;
use proc_macro2::{TokenStream, TokenTree};

fn annotate_src(src: &str) -> Vec<(String, TokenAnnotation)> {
    let ts: TokenStream = src.parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let annotations = annotate_tokens(&tokens, MacroLang::Unaware);
    tokens
        .iter()
        .zip(annotations.iter())
        .map(|(tt, ann)| (tt.to_string(), *ann))
        .collect()
}

fn annotate_lang(src: &str, lang: MacroLang) -> Vec<(String, TokenAnnotation)> {
    let ts: TokenStream = src.parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let annotations = annotate_tokens(&tokens, lang);
    tokens
        .iter()
        .zip(annotations.iter())
        .map(|(tt, ann)| (tt.to_string(), *ann))
        .collect()
}

fn ann_at(anns: &[(String, TokenAnnotation)], idx: usize) -> TokenAnnotation {
    anns[idx].1
}

#[test]
fn generic_open_close() {
    let a = annotate_src("Vec < T >");
    assert_eq!(ann_at(&a, 1), TokenAnnotation::GenericOpen);
    assert_eq!(ann_at(&a, 3), TokenAnnotation::GenericClose);
}

#[test]
fn generic_not_triggered_for_lowercase() {
    let a = annotate_src("x < y >");
    assert_eq!(ann_at(&a, 1), TokenAnnotation::Normal);
}

#[test]
fn macro_bang() {
    let a = annotate_src("println!");
    assert_eq!(ann_at(&a, 1), TokenAnnotation::MacroBang);
}

#[test]
fn path_sep_adjacent() {
    let a = annotate_src("std::fmt");
    // tokens: "std" ":" ":" "fmt"
    // Second ":" retains PathSepComplete instead of being overwritten by MethodCallColon.
    assert_eq!(ann_at(&a, 2), TokenAnnotation::PathSepComplete);
}

#[test]
fn double_colon_op_spaced() {
    // fmap :: Type — space before `::` makes it an operator
    let a = annotate_src("fmap :: Type");
    assert_eq!(ann_at(&a, 1), TokenAnnotation::DoubleColonOp);
}

#[test]
fn call_open_adjacent() {
    // f(x) — group adjacent to ident → CallOpen
    let a = annotate_src("f(x)");
    assert_eq!(ann_at(&a, 1), TokenAnnotation::CallOpen);
}

#[test]
fn call_open_not_spaced() {
    // f (x) — space before paren → Normal
    let a = annotate_src("f (x)");
    assert_eq!(ann_at(&a, 1), TokenAnnotation::Normal);
}

#[test]
fn dash_sep_hyphenated() {
    let a = annotate_src("from-oci-layout");
    // "from" "-" "oci" "-" "layout"
    assert_eq!(ann_at(&a, 1), TokenAnnotation::DashSep);
    assert_eq!(ann_at(&a, 3), TokenAnnotation::DashSep);
}

#[test]
fn slash_sep_path() {
    let a = annotate_src("linux/amd64");
    // "linux" "/" "amd64"
    assert_eq!(ann_at(&a, 1), TokenAnnotation::SlashSep);
}

#[test]
fn arrow_op_adjacent() {
    let a = annotate_src("ptr->field");
    // "ptr" "-" ">" "field"
    assert_eq!(ann_at(&a, 1), TokenAnnotation::ArrowOp);
}

#[test]
fn prefix_op_star() {
    let a = annotate_src("= *ptr");
    // "=" "*" "ptr" — * after = is prefix
    assert_eq!(ann_at(&a, 1), TokenAnnotation::PrefixOp);
}

#[test]
fn prefix_op_ampersand() {
    let a = annotate_src("= &x");
    assert_eq!(ann_at(&a, 1), TokenAnnotation::PrefixOp);
}

#[test]
fn postfix_question_adjacent() {
    let a = annotate_lang("Int?", MacroLang::CSharp);
    // "Int" "?" — adjacent → PostfixQuestion (C# nullable)
    assert_eq!(ann_at(&a, 1), TokenAnnotation::PostfixQuestion);
}

#[test]
fn postfix_star_adjacent() {
    let a = annotate_lang("Config*", MacroLang::C);
    // "Config" "*" — adjacent → PostfixStar (C pointer)
    assert_eq!(ann_at(&a, 1), TokenAnnotation::PostfixStar);
}

#[test]
fn assign_adjacent() {
    let a = annotate_lang("NAME=val", MacroLang::Bash);
    // "NAME" "=" "val" — shell adjacent assign
    assert_eq!(ann_at(&a, 1), TokenAnnotation::AssignAdjacent);
}

// --- Language-specific ---

#[test]
fn bash_dash_flag() {
    let a = annotate_lang("-avz", MacroLang::Bash);
    assert_eq!(ann_at(&a, 0), TokenAnnotation::DashFlag);
}

#[test]
fn bash_dot_arg() {
    let a = annotate_lang("find .", MacroLang::Bash);
    assert_eq!(ann_at(&a, 1), TokenAnnotation::DotArg);
}

#[test]
fn bash_slash_leading_path() {
    let a = annotate_lang("/usr/local", MacroLang::Bash);
    // "/" "usr" "/" "local"
    assert_eq!(ann_at(&a, 0), TokenAnnotation::PrefixOp);
    assert_eq!(ann_at(&a, 2), TokenAnnotation::SlashSep);

    let cmd = annotate_lang("ls /usr/local/bin", MacroLang::Bash);
    assert_eq!(ann_at(&cmd, 1), TokenAnnotation::PrefixOp);
    assert_eq!(ann_at(&cmd, 3), TokenAnnotation::SlashSep);
    assert_eq!(ann_at(&cmd, 5), TokenAnnotation::SlashSep);
}

#[test]
fn go_receive_adjacent() {
    // <-ch → < is Joint, - adjacent to ch → PrefixOp on -
    let a = annotate_lang("<-ch", MacroLang::Go);
    assert_eq!(ann_at(&a, 1), TokenAnnotation::PrefixOp);
}

#[test]
fn go_send_not_prefix() {
    // ch <- 42 → - is NOT adjacent to 42 → stays Normal
    let a = annotate_lang("ch <- 42", MacroLang::Go);
    assert_eq!(ann_at(&a, 2), TokenAnnotation::Normal);
}

#[test]
fn go_pointer_star_after_field_name() {
    let a = annotate_lang("Raw *http.Response", MacroLang::Go);
    assert_eq!(ann_at(&a, 1), TokenAnnotation::PrefixOp);
}

#[test]
fn go_compact_star_multiplication_not_prefix() {
    assert_eq!(
        ann_at(&annotate_lang("a*b", MacroLang::Go), 1),
        TokenAnnotation::Normal
    );
    assert_eq!(
        ann_at(&annotate_lang("a*(b+c)", MacroLang::Go), 1),
        TokenAnnotation::Normal
    );
    assert_eq!(
        ann_at(&annotate_lang("1*2", MacroLang::Go), 1),
        TokenAnnotation::Normal
    );
}

#[test]
fn ruby_symbol_colon() {
    // space before :, NOT after (:name is adjacent)
    let a = annotate_lang("attr_reader :name", MacroLang::Ruby);
    assert_eq!(
        ann_at(&a, 1),
        TokenAnnotation::SymbolColon,
        "expected SymbolColon, tokens: {}",
        a.iter()
            .map(|(t, a)| format!("{t}({a:?})"))
            .collect::<Vec<_>>()
            .join(" ")
    );
}

#[test]
fn normal_tokens_stay_normal() {
    let a = annotate_src("let x = 42");
    for (_, ann) in &a {
        assert_eq!(*ann, TokenAnnotation::Normal);
    }
}

// --- Language-gated annotation tests ---

#[test]
fn postfix_star_c_languages() {
    // C, C++, C# use postfix * for pointer types
    assert_eq!(
        ann_at(&annotate_lang("Config*", MacroLang::C), 1),
        TokenAnnotation::PostfixStar
    );
    assert_eq!(
        ann_at(&annotate_lang("Config*", MacroLang::Cpp), 1),
        TokenAnnotation::PostfixStar
    );
    assert_eq!(
        ann_at(&annotate_lang("int*", MacroLang::CSharp), 1),
        TokenAnnotation::PostfixStar
    );
}

#[test]
fn postfix_star_not_in_other_languages() {
    assert_eq!(
        ann_at(&annotate_lang("Config*", MacroLang::Go), 1),
        TokenAnnotation::Normal
    );
    assert_eq!(
        ann_at(&annotate_lang("Config*", MacroLang::Ruby), 1),
        TokenAnnotation::Normal
    );
    assert_eq!(
        ann_at(&annotate_lang("Config*", MacroLang::Bash), 1),
        TokenAnnotation::Normal
    );
}

#[test]
fn postfix_ampersand_cpp_only() {
    assert_eq!(
        ann_at(&annotate_lang("auto&", MacroLang::Cpp), 1),
        TokenAnnotation::PostfixAmpersand
    );
}

#[test]
fn postfix_ampersand_not_in_other_languages() {
    // C has no references, & is address-of (prefix)
    assert_eq!(
        ann_at(&annotate_lang("auto&", MacroLang::C), 1),
        TokenAnnotation::Normal
    );
    assert_eq!(
        ann_at(&annotate_lang("auto&", MacroLang::Go), 1),
        TokenAnnotation::Normal
    );
}

#[test]
fn postfix_question_nullable_languages() {
    assert_eq!(
        ann_at(&annotate_lang("Int?", MacroLang::CSharp), 1),
        TokenAnnotation::PostfixQuestion
    );
    assert_eq!(
        ann_at(&annotate_lang("string?", MacroLang::TypeScript), 1),
        TokenAnnotation::PostfixQuestion
    );
    assert_eq!(
        ann_at(&annotate_lang("Int?", MacroLang::Swift), 1),
        TokenAnnotation::PostfixQuestion
    );
    assert_eq!(
        ann_at(&annotate_lang("Int?", MacroLang::Kotlin), 1),
        TokenAnnotation::PostfixQuestion
    );
    assert_eq!(
        ann_at(&annotate_lang("int?", MacroLang::Dart), 1),
        TokenAnnotation::PostfixQuestion
    );
    assert_eq!(
        ann_at(&annotate_lang("foo?", MacroLang::Ruby), 1),
        TokenAnnotation::PostfixQuestion
    );
}

#[test]
fn postfix_question_not_in_other_languages() {
    assert_eq!(
        ann_at(&annotate_lang("x?", MacroLang::Python), 1),
        TokenAnnotation::Normal
    );
    assert_eq!(
        ann_at(&annotate_lang("x?", MacroLang::Php), 1),
        TokenAnnotation::Normal
    );
}

#[test]
fn assign_adjacent_shell_only() {
    assert_eq!(
        ann_at(&annotate_lang("NAME=val", MacroLang::Bash), 1),
        TokenAnnotation::AssignAdjacent
    );
    assert_eq!(
        ann_at(&annotate_lang("NAME=val", MacroLang::Zsh), 1),
        TokenAnnotation::AssignAdjacent
    );
}

#[test]
fn assign_adjacent_not_in_non_shell() {
    assert_eq!(
        ann_at(&annotate_lang("x=5", MacroLang::Go), 1),
        TokenAnnotation::Normal
    );
    assert_eq!(
        ann_at(&annotate_lang("x=5", MacroLang::C), 1),
        TokenAnnotation::Normal
    );
    assert_eq!(
        ann_at(&annotate_lang("x=5", MacroLang::Cpp), 1),
        TokenAnnotation::Normal
    );
    assert_eq!(
        ann_at(&annotate_lang("x=5", MacroLang::Unaware), 1),
        TokenAnnotation::Normal
    );
}

// --- Compound operator tests ---

#[test]
fn compound_and_infix() {
    // a && b: second & should be Normal (infix)
    assert_eq!(
        ann_at(&annotate_lang("a && b", MacroLang::Cpp), 2),
        TokenAnnotation::Normal
    );
}

#[test]
fn compound_and_prefix() {
    // &&str: second & should be PrefixOp (prefix compound)
    assert_eq!(
        ann_at(&annotate_lang("&&str", MacroLang::Unaware), 1),
        TokenAnnotation::PrefixOp
    );
}

#[test]
fn compound_and_postfix() {
    // auto&& item: second & should be Normal (postfix)
    assert_eq!(
        ann_at(&annotate_lang("auto&& item", MacroLang::Cpp), 2),
        TokenAnnotation::Normal
    );
}

#[test]
fn compound_star_infix() {
    // a ** b: second * should be Normal (infix)
    assert_eq!(
        ann_at(&annotate_lang("a ** b", MacroLang::Unaware), 2),
        TokenAnnotation::Normal
    );
}

#[test]
fn compound_star_prefix() {
    // **ptr: second * should be PrefixOp (prefix compound)
    assert_eq!(
        ann_at(&annotate_lang("**ptr", MacroLang::Unaware), 1),
        TokenAnnotation::PrefixOp
    );
}

// --- PostfixQuestion ternary tests ---

#[test]
fn postfix_question_ternary_literal() {
    // x?1:2: ? should be Normal (compact ternary with literal)
    assert_eq!(
        ann_at(&annotate_lang("x?1:2", MacroLang::CSharp), 1),
        TokenAnnotation::Normal
    );
}

#[test]
fn postfix_question_ternary_ident() {
    // x?y:z: ? should be Normal (compact ternary with ident)
    assert_eq!(
        ann_at(&annotate_lang("x?y:z", MacroLang::CSharp), 1),
        TokenAnnotation::Normal
    );
}

#[test]
fn postfix_question_nullable_with_space() {
    // Int? name: ? followed by space then ident → nullable, not ternary
    assert_eq!(
        ann_at(&annotate_lang("Int? name", MacroLang::CSharp), 1),
        TokenAnnotation::PostfixQuestion
    );
}

#[test]
fn postfix_question_nullable_comma() {
    // Int?,: ? followed by comma → nullable
    assert_eq!(
        ann_at(&annotate_lang("Int?, x", MacroLang::CSharp), 1),
        TokenAnnotation::PostfixQuestion
    );
}

#[test]
fn postfix_question_optional_property() {
    // name?: string: ? followed by : is TS optional property, not ternary
    assert_eq!(
        ann_at(&annotate_lang("name?: string", MacroLang::TypeScript), 1),
        TokenAnnotation::PostfixQuestion
    );
}

// --- GenericOpen gate tests ---

#[test]
fn generic_open_gated_for_c() {
    // C has no angle generics — < should be Normal
    assert_eq!(
        ann_at(&annotate_lang("Array<T>", MacroLang::C), 1),
        TokenAnnotation::Normal
    );
}

#[test]
fn generic_open_allowed_for_generic_lang() {
    // Unaware (C-like) — < should be GenericOpen
    assert_eq!(
        ann_at(&annotate_lang("Vec<T>", MacroLang::Unaware), 1),
        TokenAnnotation::GenericOpen
    );
}

#[test]
fn ruby_inheritance_angle_preserved() {
    assert_eq!(
        ann_at(&annotate_lang("class Dog < Animal", MacroLang::Ruby), 2),
        TokenAnnotation::InheritanceAngle
    );
}

#[test]
fn macro_lang_parses_all_built_in_languages() {
    for (name, expected) in [
        ("Bash", MacroLang::Bash),
        ("C", MacroLang::C),
        ("Cpp", MacroLang::Cpp),
        ("CSharp", MacroLang::CSharp),
        ("Dart", MacroLang::Dart),
        ("Go", MacroLang::Go),
        ("Haskell", MacroLang::Haskell),
        ("Java", MacroLang::Java),
        (
            "sigil_stitch::lang::javascript::JavaScript",
            MacroLang::JavaScript,
        ),
        ("Kotlin", MacroLang::Kotlin),
        ("Lua", MacroLang::Lua),
        ("OCaml", MacroLang::OCaml),
        ("Php", MacroLang::Php),
        ("Python", MacroLang::Python),
        ("Ruby", MacroLang::Ruby),
        ("Rust", MacroLang::Rust),
        ("Scala", MacroLang::Scala),
        ("Swift", MacroLang::Swift),
        ("TypeScript", MacroLang::TypeScript),
        ("Zsh", MacroLang::Zsh),
        ("CustomLang", MacroLang::Unaware),
    ] {
        let parsed = MacroLang::parse(name.parse().unwrap()).unwrap();
        assert_eq!(parsed, expected, "for {name}");
    }
}

#[test]
fn generic_open_gated_for_javascript_lua_and_scala() {
    for lang in [MacroLang::JavaScript, MacroLang::Lua, MacroLang::Scala] {
        assert_eq!(
            ann_at(&annotate_lang("Foo < Bar", lang), 1),
            TokenAnnotation::Normal
        );
    }
    for lang in [MacroLang::Java, MacroLang::Rust] {
        assert_eq!(
            ann_at(&annotate_lang("Vec<T>", lang), 1),
            TokenAnnotation::GenericOpen
        );
    }
}

#[test]
fn rust_postfix_question_and_binary_minus() {
    let a = annotate_lang("value? - 1", MacroLang::Rust);
    assert_eq!(ann_at(&a, 1), TokenAnnotation::PostfixQuestion);
    assert_eq!(ann_at(&a, 2), TokenAnnotation::Normal);

    let call = annotate_lang("foo()?", MacroLang::Rust);
    assert_eq!(ann_at(&call, 2), TokenAnnotation::PostfixQuestion);

    let tuple_field = annotate_lang("self.0? - 1", MacroLang::Rust);
    assert_eq!(ann_at(&tuple_field, 3), TokenAnnotation::PostfixQuestion);
    assert_eq!(ann_at(&tuple_field, 4), TokenAnnotation::Normal);

    let block_expr = annotate_lang("{ fallible() }? - 1", MacroLang::Rust);
    assert_eq!(ann_at(&block_expr, 1), TokenAnnotation::PostfixQuestion);
    assert_eq!(ann_at(&block_expr, 2), TokenAnnotation::Normal);

    let chained = annotate_lang("a?? - 1", MacroLang::Rust);
    assert_eq!(ann_at(&chained, 1), TokenAnnotation::PostfixQuestion);
    assert_eq!(ann_at(&chained, 2), TokenAnnotation::PostfixQuestion);
    assert_eq!(ann_at(&chained, 3), TokenAnnotation::Normal);
}

#[test]
fn postfix_decrement_preserves_following_operator_annotations() {
    let cmp = annotate_lang("a-- > 0", MacroLang::JavaScript);
    assert_eq!(ann_at(&cmp, 1), TokenAnnotation::PostfixIncDec);
    assert_eq!(ann_at(&cmp, 2), TokenAnnotation::Normal);

    let sub = annotate_lang("a-- - 1", MacroLang::JavaScript);
    assert_eq!(ann_at(&sub, 1), TokenAnnotation::PostfixIncDec);
    assert_eq!(ann_at(&sub, 2), TokenAnnotation::Normal);
    assert_eq!(ann_at(&sub, 3), TokenAnnotation::Normal);

    let inc_sub = annotate_lang("a++ - 1", MacroLang::JavaScript);
    assert_eq!(ann_at(&inc_sub, 1), TokenAnnotation::PostfixIncDec);
    assert_eq!(ann_at(&inc_sub, 3), TokenAnnotation::Normal);
}

#[test]
fn postfix_question_in_parameter_list_and_generic_not_ternary() {
    let params = annotate_lang("x: Int?, y: String", MacroLang::Kotlin);
    assert_eq!(ann_at(&params, 3), TokenAnnotation::PostfixQuestion);

    let assigned = annotate_lang("val x: Int? = cond ? a : b", MacroLang::Kotlin);
    assert_eq!(ann_at(&assigned, 4), TokenAnnotation::PostfixQuestion);

    let path = annotate_lang("val x: Int? = Foo::bar", MacroLang::Kotlin);
    assert_eq!(ann_at(&path, 4), TokenAnnotation::PostfixQuestion);

    let generic = annotate_lang("List<Int>?", MacroLang::Kotlin);
    assert_eq!(ann_at(&generic, 4), TokenAnnotation::PostfixQuestion);

    let multiline = annotate_lang("Int?\nlabel: String", MacroLang::Kotlin);
    assert_eq!(ann_at(&multiline, 1), TokenAnnotation::PostfixQuestion);

    let where_clause = annotate_lang("func foo<T>() -> Int? where T: Equatable", MacroLang::Swift);
    assert_eq!(ann_at(&where_clause, 9), TokenAnnotation::PostfixQuestion);

    let generic_where = annotate_lang("fun <T> foo(): List<Int?> where T: Any", MacroLang::Kotlin);
    assert_eq!(ann_at(&generic_where, 10), TokenAnnotation::PostfixQuestion);

    let csharp_case = annotate_lang("case int? x: break;", MacroLang::CSharp);
    assert_eq!(ann_at(&csharp_case, 2), TokenAnnotation::PostfixQuestion);

    let csharp_case_after_semi = annotate_lang("break; case int? x: return;", MacroLang::CSharp);
    assert_eq!(
        ann_at(&csharp_case_after_semi, 4),
        TokenAnnotation::PostfixQuestion
    );

    let csharp_case_next_line = annotate_lang("foo();\ncase int? x: return;", MacroLang::CSharp);
    assert_eq!(
        ann_at(&csharp_case_next_line, 5),
        TokenAnnotation::PostfixQuestion
    );

    let swift_case = annotate_lang("case let x as? Int:", MacroLang::Swift);
    assert_eq!(ann_at(&swift_case, 4), TokenAnnotation::PostfixQuestion);

    let compact_nullish = annotate_lang("x??y", MacroLang::TypeScript);
    assert_eq!(ann_at(&compact_nullish, 1), TokenAnnotation::Normal);

    let compact_assign_after_nullable = annotate_lang("val x: Int?=a ? b : c", MacroLang::Kotlin);
    assert_eq!(
        ann_at(&compact_assign_after_nullable, 4),
        TokenAnnotation::PostfixQuestion
    );
}

#[test]
fn compact_ternary_with_compound_operators_stays_normal() {
    for src in [
        "x?a==b:c",
        "x?a!=b:c",
        "x?a<=b:c",
        "x?a<<1:b",
        "x?a+=1:b",
        "x?a-=1:b",
        "x?a=1:b",
        "x?a??=1:b",
        "x?a?.b:c",
        "x?a?:b:c",
        "x?Foo::bar:Baz::qux",
        "x?a?b:c:d",
    ] {
        let a = annotate_lang(src, MacroLang::TypeScript);
        assert_eq!(ann_at(&a, 1), TokenAnnotation::Normal, "for {src}");
    }

    let generic_ternary = annotate_lang(
        "type X = Box<T extends Foo?Bar<T>:Baz>",
        MacroLang::TypeScript,
    );
    assert_eq!(ann_at(&generic_ternary, 8), TokenAnnotation::Normal);

    let generic_ge_ternary = annotate_lang(
        "type X = Box<T extends Foo?a >= b:c>",
        MacroLang::TypeScript,
    );
    assert_eq!(ann_at(&generic_ge_ternary, 8), TokenAnnotation::Normal);

    let generic_shift_ternary = annotate_lang(
        "type X = Box<T extends Foo?a >> 1:c>",
        MacroLang::TypeScript,
    );
    assert_eq!(ann_at(&generic_shift_ternary, 8), TokenAnnotation::Normal);

    let arrow_ternary = annotate_lang(
        "type X = Box<T extends Foo?(x: number) => T:never>",
        MacroLang::TypeScript,
    );
    assert_eq!(ann_at(&arrow_ternary, 8), TokenAnnotation::Normal);
}

#[test]
fn arrows_and_ge_do_not_pop_generic_stack() {
    let rust_fn = annotate_lang("Box<fn() -> T>", MacroLang::Rust);
    assert_eq!(ann_at(&rust_fn, 1), TokenAnnotation::GenericOpen);
    assert_eq!(ann_at(&rust_fn, 5), TokenAnnotation::Normal); // `>` of `->`
    assert_eq!(ann_at(&rust_fn, 7), TokenAnnotation::GenericClose);

    let ts_arrow = annotate_lang("Record<string, () => boolean>", MacroLang::TypeScript);
    assert_eq!(ann_at(&ts_arrow, 1), TokenAnnotation::GenericOpen);
    assert_eq!(ann_at(&ts_arrow, 6), TokenAnnotation::Normal); // `>` of `=>`
    assert_eq!(ann_at(&ts_arrow, 8), TokenAnnotation::GenericClose);

    let cpp_ge = annotate_lang("EnableIf<N >= 0, int>", MacroLang::Cpp);
    assert_eq!(ann_at(&cpp_ge, 1), TokenAnnotation::GenericOpen);
    assert_eq!(ann_at(&cpp_ge, 3), TokenAnnotation::Normal); // `>` of `>=`
    assert_eq!(ann_at(&cpp_ge, 8), TokenAnnotation::GenericClose);

    let cpp_shift = annotate_lang("Foo<A >> 1>", MacroLang::Cpp);
    assert_eq!(ann_at(&cpp_shift, 1), TokenAnnotation::GenericOpen);
    assert_eq!(ann_at(&cpp_shift, 3), TokenAnnotation::Normal);
    assert_eq!(ann_at(&cpp_shift, 4), TokenAnnotation::Normal);
    assert_eq!(ann_at(&cpp_shift, 6), TokenAnnotation::GenericClose);

    let cpp_shift_assign = annotate_lang("Foo<A >>= 1>", MacroLang::Cpp);
    assert_eq!(ann_at(&cpp_shift_assign, 1), TokenAnnotation::GenericOpen);
    assert_eq!(ann_at(&cpp_shift_assign, 3), TokenAnnotation::Normal);
    assert_eq!(ann_at(&cpp_shift_assign, 4), TokenAnnotation::Normal);
    assert_eq!(ann_at(&cpp_shift_assign, 7), TokenAnnotation::GenericClose);

    let compact_assign = annotate_lang("type Foo<T>=Bar<T>", MacroLang::TypeScript);
    assert_eq!(ann_at(&compact_assign, 2), TokenAnnotation::GenericOpen);
    assert_eq!(ann_at(&compact_assign, 4), TokenAnnotation::GenericClose);

    let cpp_generic_ptr = annotate_lang("std::vector<int>* p", MacroLang::Cpp);
    assert_eq!(ann_at(&cpp_generic_ptr, 7), TokenAnnotation::PostfixStar);

    let cpp_generic_ref = annotate_lang("std::vector<int>& r", MacroLang::Cpp);
    assert_eq!(
        ann_at(&cpp_generic_ref, 7),
        TokenAnnotation::PostfixAmpersand
    );
}

#[test]
fn generic_close_keeps_following_binary_operators_normal() {
    let ts_intersection = annotate_lang("type X = A<unknown> & B", MacroLang::TypeScript);
    assert_eq!(ann_at(&ts_intersection, 6), TokenAnnotation::GenericClose);
    assert_eq!(ann_at(&ts_intersection, 7), TokenAnnotation::Normal);

    let java_bound = annotate_lang(
        "class Foo<T extends Comparable<T> & Serializable>",
        MacroLang::Java,
    );
    assert_eq!(ann_at(&java_bound, 8), TokenAnnotation::GenericClose);
    assert_eq!(ann_at(&java_bound, 9), TokenAnnotation::Normal);

    let rust_sub = annotate_lang("Foo<T> - 1", MacroLang::Rust);
    assert_eq!(ann_at(&rust_sub, 3), TokenAnnotation::GenericClose);
    assert_eq!(ann_at(&rust_sub, 4), TokenAnnotation::Normal);

    let rust_mul = annotate_lang("Foo<T> * 2", MacroLang::Rust);
    assert_eq!(ann_at(&rust_mul, 3), TokenAnnotation::GenericClose);
    assert_eq!(ann_at(&rust_mul, 4), TokenAnnotation::Normal);

    // Non-generic `>` (return arrow or comparison) still allows prefix `&`/`-`.
    let rust_ret_ref = annotate_lang("fn foo<T>() -> &T", MacroLang::Rust);
    assert_eq!(ann_at(&rust_ret_ref, 8), TokenAnnotation::PrefixOp);

    let cmp_neg = annotate_lang("x > -1", MacroLang::TypeScript);
    assert_eq!(ann_at(&cmp_neg, 2), TokenAnnotation::DashFlag);
}

#[test]
fn postfix_question_marks_adjacent_call_or_index_as_call_open() {
    let csharp_nullable_array = annotate_lang("Int?[]", MacroLang::CSharp);
    assert_eq!(
        ann_at(&csharp_nullable_array, 1),
        TokenAnnotation::PostfixQuestion
    );
    assert_eq!(ann_at(&csharp_nullable_array, 2), TokenAnnotation::CallOpen);

    let rust_try_index = annotate_lang("foo()?[0]", MacroLang::Rust);
    assert_eq!(ann_at(&rust_try_index, 2), TokenAnnotation::PostfixQuestion);
    assert_eq!(ann_at(&rust_try_index, 3), TokenAnnotation::CallOpen);

    let rust_try_call = annotate_lang("foo()?()", MacroLang::Rust);
    assert_eq!(ann_at(&rust_try_call, 2), TokenAnnotation::PostfixQuestion);
    assert_eq!(ann_at(&rust_try_call, 3), TokenAnnotation::CallOpen);

    let spaced = annotate_lang("Int? []", MacroLang::CSharp);
    assert_eq!(ann_at(&spaced, 2), TokenAnnotation::Normal);

    let compact_ternary_array = annotate_lang("x?[0]:y", MacroLang::TypeScript);
    assert_eq!(ann_at(&compact_ternary_array, 1), TokenAnnotation::Normal);
    assert_eq!(ann_at(&compact_ternary_array, 2), TokenAnnotation::Normal);
}

#[test]
fn macro_bang_requires_span_adjacency_and_preserves_unary_bang_after_keywords() {
    for (src, lang) in [
        ("if !flag", MacroLang::TypeScript),
        ("return !flag;", MacroLang::Rust),
        ("while !done", MacroLang::JavaScript),
        ("await !p", MacroLang::TypeScript),
        ("throw !e", MacroLang::TypeScript),
        ("assert !ok;", MacroLang::Java),
        ("then ! cmd", MacroLang::Bash),
        ("println !()", MacroLang::Rust),
    ] {
        let a = annotate_lang(src, lang);
        assert_eq!(ann_at(&a, 1), TokenAnnotation::Normal, "for {src}");
    }

    // Span-adjacent postfix/macro `!` works even after keyword identifiers.
    for (src, lang, idx) in [
        ("try! decode(data)", MacroLang::Swift, 1),
        ("obj as! User", MacroLang::Swift, 2),
        ("ref!.current", MacroLang::TypeScript, 1),
        ("val!.foo", MacroLang::TypeScript, 1),
        ("foo()!.bar", MacroLang::TypeScript, 2),
        ("arr[0]!", MacroLang::TypeScript, 2),
        ("Array<String>!", MacroLang::Swift, 4),
        ("List<String!>", MacroLang::Swift, 3),
        ("name!: string;", MacroLang::TypeScript, 1),
        ("foo!;", MacroLang::TypeScript, 1),
        (r#"println!$L("()")"#, MacroLang::Rust, 1),
        ("name!!.length", MacroLang::Kotlin, 1),
        ("name!!.length", MacroLang::Kotlin, 2),
        ("x!! + 1", MacroLang::Kotlin, 1),
        ("x!! + 1", MacroLang::Kotlin, 2),
        ("foo()!!.bar", MacroLang::Kotlin, 2),
        ("foo()!!.bar", MacroLang::Kotlin, 3),
        ("arr[0]!!", MacroLang::Kotlin, 2),
        ("arr[0]!!", MacroLang::Kotlin, 3),
        ("List<String>!!", MacroLang::Kotlin, 4),
        ("List<String>!!", MacroLang::Kotlin, 5),
    ] {
        let a = annotate_lang(src, lang);
        assert_eq!(ann_at(&a, idx), TokenAnnotation::MacroBang, "for {src}");
    }

    // Compound operators, prefix `!!`, and literals do not annotate as MacroBang.
    for (src, lang, idx) in [
        ("a!=b", MacroLang::TypeScript, 1),
        ("a!==b", MacroLang::TypeScript, 1),
        ("a!=b", MacroLang::Kotlin, 1),
        ("a!==b", MacroLang::Kotlin, 1),
        ("val y = !!flag", MacroLang::Kotlin, 3),
        ("val y = !!flag", MacroLang::Kotlin, 4),
        ("return !!flag", MacroLang::Kotlin, 1),
        ("a!~b", MacroLang::Ruby, 1),
        ("1!", MacroLang::Unaware, 1),
        ("1!!", MacroLang::Kotlin, 1),
    ] {
        let a = annotate_lang(src, lang);
        assert_eq!(ann_at(&a, idx), TokenAnnotation::Normal, "for {src}");
    }
}

#[test]
fn macro_bang_keeps_following_binary_operators_normal_and_marks_adjacent_groups_call_open() {
    for src in ["foo! - 1", "foo! * 2", "foo! & mask"] {
        let a = annotate_lang(src, MacroLang::TypeScript);
        assert_eq!(ann_at(&a, 1), TokenAnnotation::MacroBang, "for {src}");
        assert_eq!(ann_at(&a, 2), TokenAnnotation::Normal, "for {src}");
    }

    assert_eq!(
        ann_at(&annotate_lang("println!()", MacroLang::Rust), 2),
        TokenAnnotation::CallOpen
    );
    assert_eq!(
        ann_at(&annotate_lang("vec![1, 2]", MacroLang::Rust), 2),
        TokenAnnotation::CallOpen
    );
    assert_eq!(
        ann_at(&annotate_lang("println!{}", MacroLang::Rust), 2),
        TokenAnnotation::CallOpen
    );
    assert_eq!(
        ann_at(&annotate_lang("println! {}", MacroLang::Rust), 2),
        TokenAnnotation::Normal
    );
    assert_eq!(
        ann_at(&annotate_lang("macro_rules! foo {}", MacroLang::Rust), 3),
        TokenAnnotation::Normal
    );
}

#[test]
fn path_sep_complete_and_compact_ternary_colon_annotations() {
    let cpp = annotate_lang("x ? std::min(a, b) : std::max(a, b)", MacroLang::Cpp);
    // "x" "?" "std" ":" ":" "min" "(a, b)" ":" "std" ":" ":" "max" "(a, b)"
    assert_eq!(ann_at(&cpp, 4), TokenAnnotation::PathSepComplete);
    assert_eq!(ann_at(&cpp, 7), TokenAnnotation::Normal);
    assert_eq!(ann_at(&cpp, 10), TokenAnnotation::PathSepComplete);

    let compact = annotate_lang("a?b?1:2:3", MacroLang::TypeScript);
    assert_eq!(ann_at(&compact, 1), TokenAnnotation::Normal);
    assert_eq!(ann_at(&compact, 3), TokenAnnotation::Normal);
    assert_eq!(ann_at(&compact, 5), TokenAnnotation::Normal);
    assert_eq!(ann_at(&compact, 7), TokenAnnotation::Normal);

    let simple_compact = annotate_lang("x?a:b", MacroLang::TypeScript);
    assert_eq!(ann_at(&simple_compact, 1), TokenAnnotation::Normal);
    assert_eq!(ann_at(&simple_compact, 3), TokenAnnotation::Normal);

    let qualified_generic = annotate_lang("std::map<int, int>", MacroLang::Cpp);
    // "std" ":" ":" "map" "<" "int" "," "int" ">"
    assert_eq!(
        ann_at(&qualified_generic, 2),
        TokenAnnotation::PathSepComplete
    );
    assert_eq!(ann_at(&qualified_generic, 4), TokenAnnotation::GenericOpen);
    assert_eq!(ann_at(&qualified_generic, 8), TokenAnnotation::GenericClose);

    let spaced_qualified_generic = annotate_lang("std::map <int, int>", MacroLang::Cpp);
    assert_eq!(
        ann_at(&spaced_qualified_generic, 2),
        TokenAnnotation::PathSepComplete
    );
    assert_eq!(
        ann_at(&spaced_qualified_generic, 4),
        TokenAnnotation::GenericOpen
    );
    assert_eq!(
        ann_at(&spaced_qualified_generic, 8),
        TokenAnnotation::GenericClose
    );

    let global = annotate_lang("x ? ::foo() : ::bar()", MacroLang::Cpp);
    // "x" "?" ":" ":" "foo" "()" ":" ":" ":" "bar" "()"
    assert_eq!(ann_at(&global, 2), TokenAnnotation::DoubleColonOp);
    assert_eq!(ann_at(&global, 3), TokenAnnotation::MethodCallColon);
    assert_eq!(ann_at(&global, 6), TokenAnnotation::Normal);

    let elvis = annotate_lang("a ? b ?: c : d", MacroLang::Php);
    // "a" "?" "b" "?" ":" "c" ":" "d"
    assert_eq!(ann_at(&elvis, 4), TokenAnnotation::Normal);
    assert_eq!(ann_at(&elvis, 6), TokenAnnotation::Normal);

    let bash_tag = annotate_lang("ls foo? myapp:latest", MacroLang::Bash);
    // "ls" "foo" "?" "myapp" ":" "latest"
    assert_eq!(ann_at(&bash_tag, 4), TokenAnnotation::MethodCallColon);

    let lua_call = annotate_lang("obj:method()", MacroLang::Lua);
    assert_eq!(ann_at(&lua_call, 1), TokenAnnotation::MethodCallColon);

    let lua_ternary_method = annotate_lang("cond ? obj:method() : other", MacroLang::Lua);
    // "cond" "?" "obj" ":" "method" "()" ":" "other"
    assert_eq!(
        ann_at(&lua_ternary_method, 3),
        TokenAnnotation::MethodCallColon
    );
    assert_eq!(ann_at(&lua_ternary_method, 6), TokenAnnotation::Normal);
}

#[test]
fn nullable_prefix_annotates_php_and_ocaml_prefixes() {
    let php_prop = annotate_lang("public ?User $$user;", MacroLang::Php);
    assert_eq!(ann_at(&php_prop, 1), TokenAnnotation::NullablePrefix);

    let php_param = annotate_lang("int $$x, ?User $$y", MacroLang::Php);
    // "int" "$" "$" "x" "," "?" "User" "$" "$" "y"
    assert_eq!(ann_at(&php_param, 5), TokenAnnotation::NullablePrefix);

    let php_ret = annotate_lang("function findUser(int $$id): ?User", MacroLang::Php);
    assert_eq!(ann_at(&php_ret, 4), TokenAnnotation::NullablePrefix);

    let ocaml = annotate_lang("let f ?label x = x", MacroLang::OCaml);
    assert_eq!(ann_at(&ocaml, 2), TokenAnnotation::NullablePrefix);
}

#[test]
fn ruby_symbol_colon_supports_value_interpolations_without_overwriting_paths_or_hashes() {
    let interp = annotate_lang("attr_reader :$N(sym)", MacroLang::Ruby);
    assert_eq!(ann_at(&interp, 1), TokenAnnotation::SymbolColon);

    let literal_interp = annotate_lang(r#"attr_reader :$L("name")"#, MacroLang::Ruby);
    assert_eq!(ann_at(&literal_interp, 1), TokenAnnotation::SymbolColon);

    // Path separator keeps PathSepComplete instead of SymbolColon.
    let path_interp = annotate_lang("Foo::$N(bar)", MacroLang::Ruby);
    assert_eq!(ann_at(&path_interp, 2), TokenAnnotation::PathSepComplete);

    // Adjacent predecessor (`key:$N(val)`) is a hash entry, not a symbol prefix.
    let hash_entry = annotate_lang("key:$N(val)", MacroLang::Ruby);
    assert_eq!(ann_at(&hash_entry, 1), TokenAnnotation::Normal);

    // Non-value `$` markers do not annotate as SymbolColon.
    for src in [
        "a :$W",
        "a :$+",
        "a :$>",
        "a :$<",
        "a :$$",
        r#"a :$comment("x")"#,
    ] {
        let a = annotate_lang(src, MacroLang::Ruby);
        assert_eq!(ann_at(&a, 1), TokenAnnotation::Normal, "for {src}");
    }

    // Non-Ruby languages are unaffected.
    let ts = annotate_lang("attr_reader :$N(sym)", MacroLang::TypeScript);
    assert_eq!(ann_at(&ts, 1), TokenAnnotation::Normal);
}

#[test]
fn cast_unary_bang_and_try_bang_unary_minus_annotations() {
    // Unary `!` directly after a cast or parenthesized condition stays Normal.
    for (src, lang, idx) in [
        ("(bool)!x", MacroLang::C, 1),
        ("(int)!0", MacroLang::Cpp, 1),
        ("(boolean)!ok", MacroLang::Java, 1),
        ("if(a)!b", MacroLang::TypeScript, 2),
        ("static_cast<bool>!x", MacroLang::Cpp, 4),
    ] {
        let a = annotate_lang(src, lang);
        assert_eq!(ann_at(&a, idx), TokenAnnotation::Normal, "for {src}");
    }

    // Swift `try! -(a + b)` treats `-` as PrefixOp, while `foo! - (a + b)` stays binary.
    let swift_try_neg = annotate_lang("try! -(a + b)", MacroLang::Swift);
    assert_eq!(ann_at(&swift_try_neg, 1), TokenAnnotation::MacroBang);
    assert_eq!(ann_at(&swift_try_neg, 2), TokenAnnotation::PrefixOp);

    let ts_bang_sub = annotate_lang("foo! - (a + b)", MacroLang::TypeScript);
    assert_eq!(ann_at(&ts_bang_sub, 1), TokenAnnotation::MacroBang);
    assert_eq!(ann_at(&ts_bang_sub, 2), TokenAnnotation::Normal);
}

#[test]
fn non_ternary_questions_in_ocaml_haskell_php_java_and_ruby() {
    // OCaml `?(x = 1)` and `?$N(label):int` preserve MethodCallColon on labeled/type colons.
    let ocaml_opt = annotate_lang("let f ?(x = 1) ~y:z = x", MacroLang::OCaml);
    // "let" "f" "?" "(x = 1)" "~" "y" ":" "z" "=" "x"
    assert_eq!(ann_at(&ocaml_opt, 6), TokenAnnotation::MethodCallColon);

    let ocaml_interp = annotate_lang("val f : ?$N(label):int -> int", MacroLang::OCaml);
    // "val" "f" ":" "?" "$" "N" "(label)" ":" "int" "-" ">" "int"
    assert_eq!(ann_at(&ocaml_interp, 7), TokenAnnotation::MethodCallColon);

    // Haskell implicit param `?x` preserves MethodCallColon on cons `a:bs`.
    let haskell_cons = annotate_lang("f ?x = a:bs", MacroLang::Haskell);
    // "f" "?" "x" "=" "a" ":" "bs"
    assert_eq!(ann_at(&haskell_cons, 5), TokenAnnotation::MethodCallColon);

    // PHP compact ternary `?a : b` does not annotate as NullablePrefix; OCaml `?label:int` still does.
    let php_compact = annotate_lang("$$x ?a : b", MacroLang::Php);
    // "$" "$" "x" "?" "a" ":" "b"
    assert_eq!(ann_at(&php_compact, 3), TokenAnnotation::Normal);

    let php_nullsafe_compact = annotate_lang("$$x?$$a?->b():$$c", MacroLang::Php);
    // "$" "$" "x" "?" "$" "$" "a" "?" "-" ">" "b" "()" ":" "$" "$" "c"
    assert_eq!(ann_at(&php_nullsafe_compact, 3), TokenAnnotation::Normal);
    assert_eq!(ann_at(&php_nullsafe_compact, 12), TokenAnnotation::Normal);

    let ocaml_labeled = annotate_lang("val f : ?label:int -> int", MacroLang::OCaml);
    // "val" "f" ":" "?" "label" ":" "int" "-" ">" "int"
    assert_eq!(ann_at(&ocaml_labeled, 3), TokenAnnotation::NullablePrefix);

    // Ruby predicate `ident?` (including parenthesized calls like `include?(x)`)
    // attaches tightly via `PostfixQuestion` and does not leak ternary depth onto later colons.
    let ruby_pred_sym = annotate_lang(
        "status: items.empty? ? :none : :some, limit: 10",
        MacroLang::Ruby,
    );
    // "status" ":" "items" "." "empty" "?" "?" ":" "none" ":" ":" "some" "," "limit" ":" "10"
    assert_eq!(ann_at(&ruby_pred_sym, 5), TokenAnnotation::PostfixQuestion);
    assert_eq!(ann_at(&ruby_pred_sym, 7), TokenAnnotation::SymbolColon);
    assert_eq!(ann_at(&ruby_pred_sym, 9), TokenAnnotation::Normal);
    assert_eq!(ann_at(&ruby_pred_sym, 10), TokenAnnotation::SymbolColon);

    let ruby_paren_pred_sym = annotate_lang(
        "status: items.include?(x) ? :none : :some, limit: 10",
        MacroLang::Ruby,
    );
    // "status" ":" "items" "." "include" "?" "(x)" "?" ":" "none" ":" ":" "some" "," "limit" ":" "10"
    assert_eq!(
        ann_at(&ruby_paren_pred_sym, 5),
        TokenAnnotation::PostfixQuestion
    );
    assert_eq!(ann_at(&ruby_paren_pred_sym, 6), TokenAnnotation::CallOpen);
    assert_eq!(
        ann_at(&ruby_paren_pred_sym, 8),
        TokenAnnotation::SymbolColon
    );
    assert_eq!(ann_at(&ruby_paren_pred_sym, 10), TokenAnnotation::Normal);
    assert_eq!(
        ann_at(&ruby_paren_pred_sym, 11),
        TokenAnnotation::SymbolColon
    );
}

#[test]
fn name_and_type_interpolation_generics_and_comparisons() {
    // Span-adjacent `$N(...)<` opens generics in angle-generic languages,
    // matching `$T(...)<` while excluding `<=` and `<<`.
    for lang in [
        MacroLang::TypeScript,
        MacroLang::Rust,
        MacroLang::Java,
        MacroLang::Cpp,
        MacroLang::CSharp,
        MacroLang::Kotlin,
        MacroLang::Swift,
        MacroLang::Dart,
    ] {
        // "$" "N" "(name)" "<" "T" ">"
        let a = annotate_lang("$N(name)<T>", lang);
        assert_eq!(ann_at(&a, 3), TokenAnnotation::GenericOpen, "{lang:?}");
        assert_eq!(ann_at(&a, 5), TokenAnnotation::GenericClose, "{lang:?}");

        // "class" "$" "N" "(name)" "<" "$" "T" "(t)" ">"
        let cls = annotate_lang("class $N(name)<$T(t)>", lang);
        assert_eq!(ann_at(&cls, 4), TokenAnnotation::GenericOpen, "{lang:?}");
        assert_eq!(ann_at(&cls, 8), TokenAnnotation::GenericClose, "{lang:?}");

        // "$" "T" "(ty)" "<" "$" "T" "(inner)" ">"
        let ty = annotate_lang("$T(ty)<$T(inner)>", lang);
        assert_eq!(ann_at(&ty, 3), TokenAnnotation::GenericOpen, "{lang:?}");
        assert_eq!(ann_at(&ty, 7), TokenAnnotation::GenericClose, "{lang:?}");

        // Spaced `$T(ty) <T>` keeps GenericOpen (type interpolation always produces a type).
        let ty_spaced = annotate_lang("$T(ty) <T>", lang);
        assert_eq!(
            ann_at(&ty_spaced, 3),
            TokenAnnotation::GenericOpen,
            "{lang:?}"
        );
        assert_eq!(
            ann_at(&ty_spaced, 5),
            TokenAnnotation::GenericClose,
            "{lang:?}"
        );

        // Nested `$N(a)<$T(b)<C>>` opens and closes both generic layers cleanly.
        // "$" "N" "(a)" "<" "$" "T" "(b)" "<" "C" ">" ">"
        let nested = annotate_lang("$N(a)<$T(b)<C>>", lang);
        assert_eq!(ann_at(&nested, 3), TokenAnnotation::GenericOpen, "{lang:?}");
        assert_eq!(ann_at(&nested, 7), TokenAnnotation::GenericOpen, "{lang:?}");
        assert_eq!(
            ann_at(&nested, 9),
            TokenAnnotation::GenericClose,
            "{lang:?}"
        );
        assert_eq!(
            ann_at(&nested, 10),
            TokenAnnotation::GenericClose,
            "{lang:?}"
        );

        // `$L(a)<b` stays a comparison rather than opening a generic list.
        let lit_cmp = annotate_lang("$L(a)<b", lang);
        assert_eq!(ann_at(&lit_cmp, 3), TokenAnnotation::Normal, "{lang:?}");

        // Spaced `$N(a) < $N(b)` stays a comparison, not a generic opener.
        let cmp = annotate_lang("$N(a) < $N(b)", lang);
        assert_eq!(ann_at(&cmp, 3), TokenAnnotation::Normal, "{lang:?}");

        // `<=` and `<<` after `$N(...)` or `$T(...)` never open a generic list.
        for src in [
            "$N(a)<=$N(b)",
            "$N(a)<=b",
            "$N(a)<<1",
            "$T(a)<=$T(b)",
            "$T(a) <= $T(b)",
            "$T(a)<<1",
        ] {
            let op = annotate_lang(src, lang);
            assert_eq!(ann_at(&op, 3), TokenAnnotation::Normal, "{src} in {lang:?}");
        }
    }

    // Non-angle-generic languages keep `<` Normal after `$N(...)` and `$T(...)`.
    for lang in [
        MacroLang::JavaScript,
        MacroLang::Go,
        MacroLang::Ruby,
        MacroLang::Python,
    ] {
        let a = annotate_lang("$N(a)<$N(b)>", lang);
        assert_eq!(ann_at(&a, 3), TokenAnnotation::Normal, "{lang:?}");
        assert_eq!(ann_at(&a, 7), TokenAnnotation::Normal, "{lang:?}");
    }
}

#[test]
fn postfix_star_and_ampersand_type_interp_and_compound_assign() {
    // `$T(ty)*` is PostfixStar in C, C++, and C#; `const $T(ty)&` is PostfixAmpersand in C++.
    for lang in [MacroLang::C, MacroLang::Cpp, MacroLang::CSharp] {
        // "$" "T" "(ty)" "*" "p"
        let ptr = annotate_lang("$T(ty)* p", lang);
        assert_eq!(ann_at(&ptr, 3), TokenAnnotation::PostfixStar, "{lang:?}");

        // "$" "T" "(ty)" "*" "*" "pp"
        let double_ptr = annotate_lang("$T(ty)** pp", lang);
        assert_eq!(
            ann_at(&double_ptr, 3),
            TokenAnnotation::PostfixStar,
            "{lang:?}"
        );
        assert_eq!(ann_at(&double_ptr, 4), TokenAnnotation::Normal, "{lang:?}");

        // Literal `$` + `$T(ty)*` (odd `$` count).
        let literal_plus_type = annotate_lang("$$$T(ty)* p", lang);
        assert_eq!(
            ann_at(&literal_plus_type, 5),
            TokenAnnotation::PostfixStar,
            "{lang:?}"
        );

        // Escaped `$$T(ty)*2` (even `$` count), calls `T(x)*2`, groups `(a+b)*c`,
        // `$N(x)*2`, and spaced `$T(ty) * b` stay Normal.
        for (src, idx) in [
            ("$$T(ty)*2", 4),
            ("T(x)*2", 2),
            ("(a + b)*c", 1),
            ("x + (a + b)*c", 3),
            ("$N(x)*2", 3),
            ("$T(ty) * b", 3),
            ("x*2", 1),
        ] {
            let a = annotate_lang(src, lang);
            if src == "x*2" {
                assert_eq!(ann_at(&a, idx), TokenAnnotation::PostfixStar, "{src}");
            } else {
                assert_eq!(ann_at(&a, idx), TokenAnnotation::Normal, "{src} {lang:?}");
            }
        }

        // Compound assignment `a*=2`, `$T(ty)*=2`, `std::vector<int>*=2` stay Normal,
        // while spaced default pointer param `int* = nullptr` remains PostfixStar.
        for (src, idx) in [("a*=2", 1), ("$T(ty)*=2", 3)] {
            let a = annotate_lang(src, lang);
            assert_eq!(ann_at(&a, idx), TokenAnnotation::Normal, "{src} {lang:?}");
        }
        let default_ptr = annotate_lang("int* = nullptr", lang);
        assert_eq!(
            ann_at(&default_ptr, 1),
            TokenAnnotation::PostfixStar,
            "default pointer parameter in {lang:?}"
        );
    }

    // C++ reference types and compound `&=`.
    let cpp_ref = annotate_lang("const $T(ty)& x", MacroLang::Cpp);
    assert_eq!(ann_at(&cpp_ref, 4), TokenAnnotation::PostfixAmpersand);

    let cpp_rref = annotate_lang("const $T(ty)&& x", MacroLang::Cpp);
    assert_eq!(ann_at(&cpp_rref, 4), TokenAnnotation::PostfixAmpersand);
    assert_eq!(ann_at(&cpp_rref, 5), TokenAnnotation::Normal);

    let cpp_gen_star_assign = annotate_lang("std::vector<int>*=2", MacroLang::Cpp);
    // "std" ":" ":" "vector" "<" "int" ">" "*" "=" "2"
    assert_eq!(ann_at(&cpp_gen_star_assign, 7), TokenAnnotation::Normal);

    for (src, idx) in [
        ("a&=mask", 1),
        ("$T(ty)&=mask", 3),
        ("(a)&b", 1),
        ("$$T(ty)&b", 4),
    ] {
        let a = annotate_lang(src, MacroLang::Cpp);
        assert_eq!(ann_at(&a, idx), TokenAnnotation::Normal, "{src}");
    }

    // Non-C-family languages do not annotate `$T(ty)*` as PostfixStar.
    let rust_star = annotate_lang("$T(ty)*p", MacroLang::Rust);
    assert_eq!(ann_at(&rust_star, 3), TokenAnnotation::Normal);
}

#[test]
fn go_pointer_prefix_vs_group_multiplication() {
    // Go pointer type brackets keep `*` as PrefixOp.
    for (src, idx) in [
        ("[]*T", 1),
        ("[3]*int", 1),
        ("[][3]*int", 2),
        ("map[string]*T", 2),
        ("map[string][3]*int", 3),
        ("var m [2][3]*int", 4),
        ("x:=[2][3]*int{}", 5),
        // Synthetic brace-group predecessor to exercise the non-paren/non-bracket delimiter arm.
        ("struct{}*T", 2),
    ] {
        let a = annotate_lang(src, MacroLang::Go);
        assert_eq!(ann_at(&a, idx), TokenAnnotation::PrefixOp, "for {src}");
    }

    // Multiplication after a paren, index bracket, or literal stays Normal.
    for (src, idx) in [
        ("(a+b)*c", 1),
        ("foo()*b", 2),
        ("arr[0]*b", 2),
        ("arr[0][1]*b", 3),
        ("get()[0]*b", 3),
        ("arr[0]*2", 2),
        ("2*x", 1),
    ] {
        let a = annotate_lang(src, MacroLang::Go);
        assert_eq!(ann_at(&a, idx), TokenAnnotation::Normal, "for {src}");
    }
}

#[test]
fn group_binary_minus_slash_and_shell_separators() {
    // Non-shell subtraction and division after groups stay Normal (not DashFlag or SlashSep).
    for (src, idx) in [
        ("(a+b)-c", 1),
        ("arr[0]-1", 2),
        ("foo()-bar()", 2),
        ("(a+b)/c", 1),
        ("arr[0]/2", 2),
    ] {
        let a = annotate_lang(src, MacroLang::TypeScript);
        assert_eq!(ann_at(&a, idx), TokenAnnotation::Normal, "for {src}");
    }

    // Spaced unary minus after a group still gets DashFlag.
    let spaced_neg = annotate_lang("foo() -1", MacroLang::TypeScript);
    assert_eq!(ann_at(&spaced_neg, 2), TokenAnnotation::DashFlag);

    // Shell DashSep and SlashSep cover `${...}`, `$(...)`, and non-`$+` interpolations.
    for lang in [MacroLang::Bash, MacroLang::Zsh] {
        // "$" "$" "{name}" "-" "suffix"
        let brace_dash = annotate_lang("$${name}-suffix", lang);
        assert_eq!(ann_at(&brace_dash, 3), TokenAnnotation::DashSep, "{lang:?}");

        // "$" "$" "{name}" "-" "$" "L" "(\"a\")"
        let brace_dash_interp = annotate_lang("$${name}-$L(\"a\")", lang);
        assert_eq!(
            ann_at(&brace_dash_interp, 3),
            TokenAnnotation::DashSep,
            "{lang:?}"
        );

        // "$" "$" "(cmd)" "-" "suffix"
        let cmd_dash = annotate_lang("$$(cmd)-suffix", lang);
        assert_eq!(ann_at(&cmd_dash, 3), TokenAnnotation::DashSep, "{lang:?}");

        // Value-producing `$N(...)`/`$L(...)` interpolations before `-` join as DashSep,
        // while escaped `$$N(...)` and spaced `$N(pkg) -suffix` do not.
        for (src, idx) in [
            ("echo $N(pkg)-suffix", 4),
            ("echo $L(\"foo\")-bar", 4),
            ("echo $L(\"foo\")-$L(\"bar\")", 4),
        ] {
            let a = annotate_lang(src, lang);
            assert_eq!(
                ann_at(&a, idx),
                TokenAnnotation::DashSep,
                "{src} in {lang:?}"
            );
        }
        let escaped_interp_dash = annotate_lang("echo $$N(pkg)-suffix", lang);
        assert_eq!(
            ann_at(&escaped_interp_dash, 5),
            TokenAnnotation::Normal,
            "{lang:?}"
        );
        let spaced_flag_after_interp = annotate_lang("echo $N(pkg) -suffix", lang);
        assert_eq!(
            ann_at(&spaced_flag_after_interp, 4),
            TokenAnnotation::DashFlag,
            "{lang:?}"
        );

        // Plain `(a+b)-c` in shell is not a `$(...)` command substitution.
        let plain_paren_dash = annotate_lang("(a+b)-c", lang);
        assert_eq!(
            ann_at(&plain_paren_dash, 1),
            TokenAnnotation::Normal,
            "{lang:?}"
        );

        // `$+` continuation after `-` or `/` is excluded from shell separators.
        let cont_dash = annotate_lang("$${name}-$+ a", lang);
        assert_ne!(ann_at(&cont_dash, 3), TokenAnnotation::DashSep, "{lang:?}");
        let cont_slash = annotate_lang("$${dir}/$+ a", lang);
        assert_eq!(ann_at(&cont_slash, 3), TokenAnnotation::Normal, "{lang:?}");

        // Shell `/` paths with `${dir}`, `$(pwd)`, globs/dots, and interpolations.
        for (src, idx) in [
            ("$${dir}/sub", 3),
            ("$${dir}/$L(\"a\")", 3),
            ("rm -rf $${dir}/?", 6),
            ("ls $${dir}/?.txt", 4),
            ("cd $${dir}/..", 4),
            ("rm $${dir}/.env", 4),
            ("ls $${dir}/-file", 4),
            ("ls $$(pwd)/?.rs", 4),
            ("ls $N(dir)/?.txt", 4),
            ("$$(pwd)/bin", 3),
            ("$L(\"reg\")/$N(img)", 3),
        ] {
            let a = annotate_lang(src, lang);
            assert_eq!(
                ann_at(&a, idx),
                TokenAnnotation::SlashSep,
                "{src} in {lang:?}"
            );
        }

        // Non-adjacent shell leading `/` before `$`, `?`, or `.` stays Normal (never fuses onto command).
        for (src, idx) in [
            ("ls /$$dir", 1),
            ("ls /$N(dir)", 1),
            ("cd /$L(\"tmp\")", 1),
            ("ls /?", 1),
            ("ls /.env", 1),
            ("a /= 2", 1),
        ] {
            let a = annotate_lang(src, lang);
            assert_eq!(
                ann_at(&a, idx),
                TokenAnnotation::Normal,
                "{src} in {lang:?}"
            );
        }

        // Shell `:` before `$` joins as MethodCallColon without hijacking `::`, `:=`, `:-`, `:+`, or `$+`.
        for (src, idx) in [
            ("PATH=$${DIR}:$$PATH", 5),
            ("docker pull $${img}:$$tag", 5),
            ("docker pull $${img}:$N(tag)", 5),
            ("chown $${USER}:$$GROUP file", 4),
            ("PATH=$$HOME/bin:$$PATH", 7),
            ("myapp:$N(tag)", 1),
            ("$$(cmd):$$tag", 3),
        ] {
            let a = annotate_lang(src, lang);
            assert_eq!(
                ann_at(&a, idx),
                TokenAnnotation::MethodCallColon,
                "{src} in {lang:?}"
            );
        }
        for (src, idx) in [
            ("foo:=bar", 1),
            ("foo:-bar", 1),
            ("foo:+alt", 1),
            ("myapp:$+ tag", 1),
        ] {
            let a = annotate_lang(src, lang);
            assert_eq!(
                ann_at(&a, idx),
                TokenAnnotation::Normal,
                "{src} in {lang:?}"
            );
        }
        let shell_double_colon = annotate_lang("foo::bar", lang);
        assert_eq!(
            ann_at(&shell_double_colon, 2),
            TokenAnnotation::PathSepComplete,
            "{lang:?}"
        );
    }
}

#[test]
fn postfix_inc_dec_span_adjacency_and_interpolation_lookahead() {
    // Span-adjacent `++`/`--` before `$L(";")` stays PostfixIncDec in non-binary-`++` languages.
    for lang in [
        MacroLang::C,
        MacroLang::Cpp,
        MacroLang::CSharp,
        MacroLang::Java,
        MacroLang::JavaScript,
        MacroLang::TypeScript,
        MacroLang::Kotlin,
        MacroLang::Dart,
        MacroLang::Go,
        MacroLang::Php,
        MacroLang::Unaware,
    ] {
        for src in [
            "a++$L(\";\")",
            "a--$L(\";\")",
            "arr[0]++$L(\";\")",
            "1++$L(\";\")",
        ] {
            let a = annotate_lang(src, lang);
            let op_idx = if src.starts_with("arr") { 2 } else { 1 };
            assert_eq!(
                ann_at(&a, op_idx),
                TokenAnnotation::PostfixIncDec,
                "{src} in {lang:?}"
            );
        }

        // `$+` continuation is never treated as a binary operand.
        let cont = annotate_lang("a++$+ + 1", lang);
        assert_eq!(
            ann_at(&cont, 1),
            TokenAnnotation::PostfixIncDec,
            "continuation in {lang:?}"
        );
    }

    // Spaced `a ++ ;`, keyword `return++;`, and adjacent punct `=++a` are never PostfixIncDec.
    for (src, idx) in [("a ++ ;", 1), ("a -- ;", 1), ("return++;", 1), ("=++a", 1)] {
        let a = annotate_lang(src, MacroLang::TypeScript);
        assert_eq!(ann_at(&a, idx), TokenAnnotation::Normal, "for {src}");
    }

    // Haskell and Scala treat `++`/`--` before operands or `$N(ys)` as binary operators.
    for lang in [MacroLang::Haskell, MacroLang::Scala] {
        for src in [
            "xs ++ $N(ys)",
            "xs -- $N(ys)",
            "xs++$N(ys)",
            "xs--$N(ys)",
            "xs++ys",
        ] {
            let a = annotate_lang(src, lang);
            assert_eq!(ann_at(&a, 1), TokenAnnotation::Normal, "{src} in {lang:?}");
        }
    }

    // Unaware treats non-adjacent `++ $N(ys)` as binary, while `$W`, `$comment`,
    // and adjacent `a++$L(";")` remain postfix.
    let unaware_binary = annotate_lang("xs++ $N(ys)", MacroLang::Unaware);
    assert_eq!(ann_at(&unaware_binary, 1), TokenAnnotation::Normal);
    for src in ["a++ $W", "a++ $comment(\"inc\")"] {
        let a = annotate_lang(src, MacroLang::Unaware);
        assert_eq!(ann_at(&a, 1), TokenAnnotation::PostfixIncDec, "for {src}");
    }

    // Shell treats `--` before flags or interpolations as Normal (not PostfixIncDec).
    for lang in [MacroLang::Bash, MacroLang::Zsh] {
        for src in [
            "cmd --$L(\"flag\")",
            "cmd--$L(\"flag\")",
            "git checkout -- file.txt",
        ] {
            let a = annotate_lang(src, lang);
            let idx = if src.starts_with("git") { 2 } else { 1 };
            assert_eq!(
                ann_at(&a, idx),
                TokenAnnotation::Normal,
                "{src} in {lang:?}"
            );
        }
    }
}

#[test]
fn ocaml_cons_arrow_optional_and_label_colon_annotations() {
    // OCaml `::` is always list cons (`DoubleColonOp`), never `PathSepComplete`
    // or `MethodCallColon`, even when span-adjacent to operands.
    for (src, first_colon) in [
        ("x::xs", 1),
        ("foo::bar", 1),
        ("x :: xs", 1),
        ("$N(head)::$N(tail)", 3),
    ] {
        let a = annotate_lang(src, MacroLang::OCaml);
        assert_eq!(
            ann_at(&a, first_colon),
            TokenAnnotation::DoubleColonOp,
            "first `:` for {src}"
        );
        assert_eq!(
            ann_at(&a, first_colon + 1),
            TokenAnnotation::Normal,
            "second `:` for {src}"
        );
    }

    // OCaml `->` is always a spaced function/match arrow, never `ArrowOp`.
    let arrow = annotate_lang("a->b", MacroLang::OCaml);
    assert_eq!(ann_at(&arrow, 1), TokenAnnotation::Normal);
    assert_eq!(ann_at(&arrow, 2), TokenAnnotation::Normal);

    // OCaml `?(x = 1)` and `?$N(label):int` annotate `?` as `NullablePrefix`.
    let opt_paren = annotate_lang("let f ?(x = 1) = x", MacroLang::OCaml);
    // "let" "f" "?" "(x = 1)" "=" "x"
    assert_eq!(ann_at(&opt_paren, 2), TokenAnnotation::NullablePrefix);

    let opt_interp = annotate_lang("let f ?$N(label):$N(v) = v", MacroLang::OCaml);
    // "let" "f" "?" "$" "N" "(label)" ":" "$" "N" "(v)" "=" "v"
    assert_eq!(ann_at(&opt_interp, 2), TokenAnnotation::NullablePrefix);
    assert_eq!(ann_at(&opt_interp, 6), TokenAnnotation::MethodCallColon);

    // Labeled type variable `lbl:'a` and labeled argument `~lbl:$N(v)` annotate `:` tight.
    let lbl_ty = annotate_lang("val f : lbl:'a -> 'a", MacroLang::OCaml);
    // "val" "f" ":" "lbl" ":" "'" "a" "-" ">" "'" "a"
    assert_eq!(ann_at(&lbl_ty, 2), TokenAnnotation::Normal);
    assert_eq!(ann_at(&lbl_ty, 4), TokenAnnotation::MethodCallColon);

    let tilde_interp = annotate_lang("f ~lbl:$N(v)", MacroLang::OCaml);
    // "f" "~" "lbl" ":" "$" "N" "(v)"
    assert_eq!(ann_at(&tilde_interp, 3), TokenAnnotation::MethodCallColon);
}
