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
    let a = annotate_src("println !");
    assert_eq!(ann_at(&a, 1), TokenAnnotation::MacroBang);
}

#[test]
fn path_sep_adjacent() {
    let a = annotate_src("std::fmt");
    // tokens: "std" ":" ":" "fmt"
    // Second ":" gets MethodCallColon (adjacent both sides); both
    // MethodCallColon and PathSepComplete suppress space — same effect.
    assert_eq!(ann_at(&a, 2), TokenAnnotation::MethodCallColon);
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
    assert_eq!(ann_at(&a, 0), TokenAnnotation::SlashSep);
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
}

#[test]
fn postfix_question_not_in_other_languages() {
    assert_eq!(
        ann_at(&annotate_lang("foo?", MacroLang::Ruby), 1),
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
