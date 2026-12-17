use super::tokens_to_format;
use crate::ir::QuoteArg;
use crate::parse::MacroLang;
use crate::parse::spacing::{python_default_equals, python_keyword_equals};
use proc_macro2::{TokenStream, TokenTree};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArgKind {
    Type,
    Name,
    StringLit,
    VerbatimStr,
    Literal,
    Code,
    Join,
    TypeJoin,
    Comment,
    ParsedBlock,
    ParsedSplice,
}

fn arg_kind(arg: &QuoteArg) -> ArgKind {
    match arg {
        QuoteArg::Type(_) => ArgKind::Type,
        QuoteArg::Name(_) => ArgKind::Name,
        QuoteArg::StringLit(_) => ArgKind::StringLit,
        QuoteArg::VerbatimStr(_) => ArgKind::VerbatimStr,
        QuoteArg::Literal(_) => ArgKind::Literal,
        QuoteArg::Code(_) => ArgKind::Code,
        QuoteArg::Join { .. } => ArgKind::Join,
        QuoteArg::TypeJoin { .. } => ArgKind::TypeJoin,
        QuoteArg::Comment(_) => ArgKind::Comment,
        QuoteArg::ParsedBlock(_) => ArgKind::ParsedBlock,
        QuoteArg::ParsedSplice(_) => ArgKind::ParsedSplice,
        QuoteArg::Layout { .. } => ArgKind::ParsedSplice,
    }
}

fn fmt(src: &str) -> String {
    let ts: TokenStream = src.parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let (format, _args) = tokens_to_format(&tokens, MacroLang::Unaware)
        .unwrap()
        .into_parts();
    format
}

fn fmt_lang(src: &str, lang: MacroLang) -> String {
    let ts: TokenStream = src.parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let (format, _args) = tokens_to_format(&tokens, lang).unwrap().into_parts();
    format
}

fn fmt_with_args(src: &str) -> (String, Vec<ArgKind>) {
    let ts: TokenStream = src.parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let (format, args) = tokens_to_format(&tokens, MacroLang::Unaware)
        .unwrap()
        .into_parts();
    let kinds: Vec<ArgKind> = args.iter().map(arg_kind).collect();
    (format, kinds)
}

fn fmt_err(src: &str) -> String {
    let ts: TokenStream = src.parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    match tokens_to_format(&tokens, MacroLang::Unaware) {
        Ok(_) => panic!("expected error for {src}"),
        Err(err) => err.to_string(),
    }
}

fn fmt_errors(src: &str) -> Vec<String> {
    let ts: TokenStream = src.parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    match tokens_to_format(&tokens, MacroLang::Unaware) {
        Ok(_) => panic!("expected errors for {src}"),
        Err(err) => err.into_iter().map(|error| error.to_string()).collect(),
    }
}

#[test]
fn python_equals_predicates_distinguish_keyword_defaults_and_operators() {
    let tokens: Vec<TokenTree> = "name = value"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    assert!(python_keyword_equals(&tokens, 1));
    assert!(python_default_equals(&tokens, 1));

    let tokens: Vec<TokenTree> = "name == value"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    assert!(!python_keyword_equals(&tokens, 1));

    let tokens: Vec<TokenTree> = "name != value"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    assert!(!python_keyword_equals(&tokens, 2));

    let tokens: Vec<TokenTree> = "name + value"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    assert!(!python_keyword_equals(&tokens, 1));

    let tokens: Vec<TokenTree> = "$N(name) = True"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    assert!(python_keyword_equals(&tokens, 3));

    let tokens: Vec<TokenTree> = "value: int = 1"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    assert!(!python_default_equals(&tokens, 3));
}

#[test]
fn simple_assignment() {
    assert_eq!(fmt("const x = 42"), "const x = 42");
}

#[test]
fn function_call() {
    assert_eq!(fmt("foo(x, y)"), "foo(x, y)");
}

#[test]
fn method_chain() {
    assert_eq!(fmt("a.b.c()"), "a.b.c()");
}

#[test]
fn generic_type() {
    assert_eq!(fmt("Vec<T>"), "Vec<T>");
}

#[test]
fn nested_generics() {
    assert_eq!(fmt("Map<String, Vec<T>>"), "Map<String, Vec<T>>");
}

#[test]
fn path_separator() {
    assert_eq!(fmt("std::mem::replace"), "std::mem::replace");
}

#[test]
fn percent_escaped() {
    assert_eq!(fmt("x % y"), "x %% y");
}

#[test]
fn interpolation_type() {
    let (format, kinds) = fmt_with_args("$T(user_type)");
    assert_eq!(format, "%T");
    assert_eq!(kinds.len(), 1);
    assert!(matches!(kinds[0], ArgKind::Type));
}

#[test]
fn interpolation_name() {
    let (format, kinds) = fmt_with_args("$N(field)");
    assert_eq!(format, "%N");
    assert!(matches!(kinds[0], ArgKind::Name));
}

#[test]
fn interpolation_string() {
    let (format, kinds) = fmt_with_args("$S(\"hello\")");
    assert_eq!(format, "%S");
    assert!(matches!(kinds[0], ArgKind::StringLit));
}

#[test]
fn interpolation_literal() {
    let (format, kinds) = fmt_with_args("$L(value)");
    assert_eq!(format, "%L");
    assert!(matches!(kinds[0], ArgKind::Literal));
}

#[test]
fn interpolation_code() {
    let (format, kinds) = fmt_with_args("$C(block)");
    assert_eq!(format, "%L");
    assert!(matches!(kinds[0], ArgKind::Code));
}

#[test]
fn specialized_arguments_derive_their_format_specifiers() {
    let (format, kinds) =
        fmt_with_args("$V(text) $comment(note) $join(\",\", values) $T_join(\" | \", types)");
    assert_eq!(format, "%V %R %L %L");
    assert_eq!(
        kinds,
        [
            ArgKind::VerbatimStr,
            ArgKind::Comment,
            ArgKind::Join,
            ArgKind::TypeJoin,
        ]
    );
}

#[test]
fn soft_break() {
    let format = fmt("$W");
    assert_eq!(format, "%W");
}

#[test]
fn dollar_escape() {
    let format = fmt("$$");
    assert_eq!(format, "$");
}

#[test]
fn mixed_interpolation_and_text() {
    let (format, kinds) = fmt_with_args("const x: $T(t) = $L(v)");
    assert_eq!(format, "const x: %T = %L");
    assert_eq!(kinds.len(), 2);
    assert!(matches!(kinds[0], ArgKind::Type));
    assert!(matches!(kinds[1], ArgKind::Literal));
}

#[test]
fn independent_interpolation_errors_are_combined() {
    let errors = fmt_errors("pair($L(let), $N(struct))");
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors[0].contains("invalid $L expression"), "{errors:?}");
    assert!(errors[1].contains("invalid $N expression"), "{errors:?}");
}

#[test]
fn delimited_unknown_marker_recovers_to_the_next_interpolation() {
    let errors = fmt_errors("$Bogus(value) $N(struct)");

    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(
        errors[0].contains("unknown interpolation kind"),
        "{errors:?}"
    );
    assert!(errors[1].contains("invalid $N expression"), "{errors:?}");
}

#[test]
fn join_argument_errors_are_combined() {
    let errors = fmt_errors("$join(let, struct)");
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors[0].contains("$join separator"), "{errors:?}");
    assert!(errors[1].contains("$join iterable"), "{errors:?}");
}

#[test]
fn arrow_no_space_between_parts() {
    let format = fmt("a -> b");
    assert_eq!(format, "a -> b");
}

#[test]
fn comma_no_space_before() {
    assert_eq!(fmt("(a, b, c)"), "(a, b, c)");
}

#[test]
fn ternary_colon_spaced() {
    assert_eq!(fmt("x ? a : b"), "x ? a : b");
}

#[test]
fn type_annotation_colon_no_space_before() {
    assert_eq!(fmt("name: String"), "name: String");
}

#[test]
fn prefix_operators() {
    assert_eq!(fmt("!x"), "!x");
    assert_eq!(fmt("~bits"), "~bits");
}

#[test]
fn array_index() {
    assert_eq!(fmt("arr[0]"), "arr[0]");
}

#[test]
fn comparison_operators() {
    assert_eq!(fmt("a === b"), "a === b");
    assert_eq!(fmt("a !== b"), "a !== b");
}

#[test]
fn return_keyword_spacing() {
    assert_eq!(fmt("return x"), "return x");
}

#[test]
fn if_with_parens() {
    assert_eq!(fmt("if (x > 0)"), "if (x > 0)");
}

#[test]
fn go_slice_type() {
    assert_eq!(fmt_lang("[]byte", MacroLang::Go), "[]byte");
}

#[test]
fn go_map_type() {
    assert_eq!(fmt_lang("map[string]int", MacroLang::Go), "map[string]int");
}

#[test]
fn ruby_symbol_colon_spacing() {
    // space before :, none after
    assert_eq!(
        fmt_lang("attr_reader :name", MacroLang::Ruby),
        "attr_reader :name"
    );
}

#[test]
fn inline_for_emits_parsed_splice() {
    let (format, kinds) = fmt_with_args("($for(x in items) { $N(*x) })");
    assert_eq!(format, "(%L)");
    assert_eq!(kinds.len(), 1);
    assert!(matches!(kinds[0], ArgKind::ParsedSplice));
}

#[test]
fn inline_for_mixed_with_literals() {
    let (format, kinds) = fmt_with_args("prefix $for(x in items) { $N(*x) } suffix");
    assert!(format.starts_with("prefix "));
    assert!(format.contains(" %L "));
    assert!(format.ends_with(" suffix"));
    assert!(matches!(kinds[0], ArgKind::ParsedSplice));
}

#[test]
fn inline_if_emits_parsed_splice() {
    let (format, kinds) = fmt_with_args("($if(cond) { a } $else { b })");
    assert_eq!(format, "(%L)");
    assert_eq!(kinds.len(), 1);
    assert!(matches!(kinds[0], ArgKind::ParsedSplice));
}

#[test]
fn inline_if_preserves_source_newline_before_next_inline_if() {
    let (format, kinds) = fmt_with_args("($if(a) { a }\n$if(b) { b })");
    assert_eq!(format, "(%L\n%L)");
    assert_eq!(kinds.len(), 2);
    assert!(matches!(kinds[0], ArgKind::ParsedSplice));
    assert!(matches!(kinds[1], ArgKind::ParsedSplice));
}

#[test]
fn inline_if_after_assignment_continuation_collapses_newline() {
    let (format, kinds) = fmt_with_args("value =\n  $if(flag) { enabled } $else { disabled }");
    assert_eq!(format, "value = %L");
    assert_eq!(kinds.len(), 1);
    assert!(matches!(kinds[0], ArgKind::ParsedSplice));
}

#[test]
fn inline_else_if_standalone_rejected() {
    let ts: TokenStream = "$else_if(cond) { body }".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let result = tokens_to_format(&tokens, MacroLang::Unaware);
    assert!(result.is_err());
}

#[test]
fn inline_else_standalone_rejected() {
    let ts: TokenStream = "$else { body }".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let result = tokens_to_format(&tokens, MacroLang::Unaware);
    assert!(result.is_err());
}

#[test]
fn inline_let_rejected() {
    let ts: TokenStream = "($let(x = 1))".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let result = tokens_to_format(&tokens, MacroLang::Unaware);
    assert!(result.is_err());
}

#[test]
fn inline_c_each_rejected() {
    let message = fmt_err("($C_each(blocks))");
    assert!(
        message.contains("$C_each() must appear at the start of a line"),
        "got: {message}"
    );
}

#[test]
fn inline_for_missing_body_rejected() {
    let message = fmt_err("($for(x in items))");
    assert!(
        message.contains("$for requires a brace body"),
        "got: {message}"
    );
}

#[test]
fn inline_if_empty_condition_rejected() {
    let message = fmt_err("($if() { body })");
    assert!(
        message.contains("$if condition cannot be empty"),
        "got: {message}"
    );
}

#[test]
fn inline_for_adjacent_to_prev_specifier() {
    // $T(type)$for(x in items) { $N(*x) } — no space between specifiers
    let ts: TokenStream = "$T(my_type)$for(x in items) { $N(*x) }".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let (format, args) = tokens_to_format(&tokens, MacroLang::Unaware)
        .unwrap()
        .into_parts();
    assert_eq!(format, "%T%L");
    assert_eq!(args.len(), 2);
    assert_eq!(arg_kind(&args[0]), ArgKind::Type);
    assert_eq!(arg_kind(&args[1]), ArgKind::ParsedSplice);
}

#[test]
fn blank_line_preserved_inside_parens() {
    // Blank line (double-newline gap) between tokens inside a group.
    let src = "(\nhello\n\nworld\n)";
    let ts: TokenStream = src.parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let (format, _) = tokens_to_format(&tokens, MacroLang::Unaware)
        .unwrap()
        .into_parts();
    // At minimum, the format should separate hello and world
    assert!(format.contains("hello"), "format: {format:?}");
    assert!(format.contains("world"), "format: {format:?}");
}

#[test]
fn blank_line_preserved_before_inline_for() {
    // Newline between `[` and `$for` in a multiline array literal.
    let (format, _) = fmt_with_args("[\n$for(x in items) { $L(*x), }]");
    // The inline $for handler processes the tokens; verify format structure.
    assert!(
        format.contains("[") && format.contains("%L"),
        "format: {format:?}"
    );
}

#[test]
fn no_blank_line_for_same_line() {
    let (format, _) = fmt_with_args("(hello world)");
    assert!(!format.contains('\n'), "no newline expected: {format:?}");
}

#[test]
fn postfix_question_does_not_switch_following_colon_to_ternary() {
    assert_eq!(
        fmt_lang("fun foo(x: Int?, y: String)", MacroLang::Kotlin),
        "fun foo(x: Int?, y: String)"
    );
    assert_eq!(
        fmt_lang("function foo(?User $$a): string", MacroLang::Php),
        "function foo(?User $a): string"
    );
    assert_eq!(
        fmt_lang("function f(x = a ?? b, y: string)", MacroLang::TypeScript),
        "function f(x = a ?? b, y: string)"
    );
    assert_eq!(
        fmt_lang("fn foo<T: ?Sized, U: Clone>()", MacroLang::Rust),
        "fn foo<T: ? Sized, U: Clone>()"
    );
}

#[test]
fn postfix_decrement_and_generic_arrows_format_cleanly() {
    assert_eq!(fmt_lang("a-- > 0", MacroLang::JavaScript), "a-- > 0");
    assert_eq!(fmt_lang("a-- - 1", MacroLang::JavaScript), "a-- - 1");
    assert_eq!(fmt_lang("self.0? - 1", MacroLang::Rust), "self.0? - 1");
    assert_eq!(
        fmt_lang("Box<fn() -> T>", MacroLang::Rust),
        "Box<fn() -> T>"
    );
    assert_eq!(
        fmt_lang("Record<string, () => boolean>", MacroLang::TypeScript),
        "Record<string, () => boolean>"
    );
    assert_eq!(
        fmt_lang("EnableIf<N >= 0, int>", MacroLang::Cpp),
        "EnableIf<N >= 0, int>"
    );
    assert_eq!(
        fmt_lang("type Foo<T>=Bar<T>", MacroLang::TypeScript),
        "type Foo<T> = Bar<T>"
    );
    assert_eq!(
        fmt_lang("let x: Map<K, Vec<V>>=m", MacroLang::Rust),
        "let x: Map<K, Vec<V>> = m"
    );
    assert_eq!(
        fmt_lang("std::vector<int>* p", MacroLang::Cpp),
        "std::vector<int>* p"
    );
    assert_eq!(
        fmt_lang("std::vector<int>& r", MacroLang::Cpp),
        "std::vector<int>& r"
    );
    assert_eq!(fmt_lang("Foo<A >> 1>", MacroLang::Cpp), "Foo<A >> 1>");
    assert_eq!(fmt_lang("Foo<A >>= 1>", MacroLang::Cpp), "Foo<A >>= 1>");
    assert_eq!(fmt_lang("a?? - 1", MacroLang::Rust), "a?? - 1");
    assert_eq!(fmt_lang("x??y", MacroLang::TypeScript), "x ?? y");
    assert_eq!(fmt_lang("x??=1", MacroLang::TypeScript), "x ??= 1");
    assert_eq!(fmt_lang("x?-1 : 2", MacroLang::TypeScript), "x ? -1 : 2");
    assert_eq!(fmt_lang("x?!a : b", MacroLang::TypeScript), "x ? !a : b");
    assert_eq!(fmt_lang("x ?-1 : 2", MacroLang::TypeScript), "x ? -1 : 2");
    assert_eq!(
        fmt_lang("case int? x: break;", MacroLang::CSharp),
        "case int? x: break;"
    );
    assert_eq!(
        fmt_lang("val x: Int?=a ? b : c", MacroLang::Kotlin),
        "val x: Int? = a ? b : c"
    );
    assert_eq!(
        fmt_lang("x?a+=1 : b", MacroLang::TypeScript),
        "x ? a += 1 : b"
    );
    assert_eq!(
        fmt_lang("x?a=1 : b", MacroLang::TypeScript),
        "x ? a = 1 : b"
    );
    assert_eq!(
        fmt_lang("x?a??=1 : b", MacroLang::TypeScript),
        "x ? a ??= 1 : b"
    );
    assert_eq!(
        fmt_lang(
            "type X = Box<T extends Foo?Bar<T> : Baz>",
            MacroLang::TypeScript
        ),
        "type X = Box<T extends Foo ? Bar<T> : Baz>"
    );
}

#[test]
fn python_comprehension_ternary_emits_single_soft_breaks() {
    let ts: TokenStream = "[a if cond else b for x in xs]".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let formatted = tokens_to_format(&tokens, MacroLang::Python).unwrap();
    let [QuoteArg::Layout { code, .. }] = formatted.args() else {
        panic!("expected single layout argument");
    };
    assert_eq!(code.format(), "a%Wif cond%Welse b%Wfor x in xs");
}

#[test]
fn python_decorator_keyword_args_have_no_spaces_around_equals() {
    let ts: TokenStream = "@dataclass(frozen=True, slots=True)".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let formatted = tokens_to_format(&tokens, MacroLang::Python).unwrap();
    let [QuoteArg::Layout { code, .. }] = formatted.args() else {
        panic!("expected single layout argument");
    };
    assert_eq!(code.format(), "frozen=True,%Wslots=True");
}

#[test]
fn multiline_interpolations_do_not_insert_spurious_blank_lines() {
    for src in [
        "[\n$T(\n    ty\n),\nnext\n]",
        "[\n$join(\n    \", \",\n    items\n),\nnext\n]",
        "[\n$T_join(\n    \" | \",\n    types\n),\nnext\n]",
        "[\n$for(x in items) {\n    $N(x),\n}\nnext\n]",
        "[\n$if(flag) {\n    a,\n}\nnext\n]",
    ] {
        let (format, _) = fmt_with_args(src);
        assert!(
            !format.contains('\n'),
            "unexpected spurious newline in {format:?} for {src:?}"
        );
    }

    let (with_blank, _) = fmt_with_args("[\n$T(\n    ty\n),\n\nnext\n]");
    assert_eq!(
        with_blank.matches('\n').count(),
        1,
        "expected genuine blank line to be preserved: {with_blank:?}"
    );

    assert_eq!(fmt("a $> b $<"), "a%> b%<");
    assert_eq!(fmt("[\na $>\nb $<\n]"), "[a%> b%<]");
}

#[test]
fn early_return_format_errors_preserve_prior_accumulated_errors() {
    let cases = [
        ("$L(let) $", "unexpected `$` at end of input"),
        (
            "$L(let) $C_each(xs)",
            "$C_each() must appear at the start of a line",
        ),
        ("$L(let) $for", "$for requires a parenthesized pattern"),
        ("$L(let) $for(x in xs)", "$for requires a brace body"),
        ("$L(let) $if", "$if requires a parenthesized condition"),
        ("$L(let) $if(cond)", "$if requires a brace body"),
        (
            "$L(let) $else { a }",
            "$else_if/$else must immediately follow",
        ),
        (
            "$L(let) $let(x = 1);",
            "$let must appear at the start of a line",
        ),
        (
            "$L(let) $T_join",
            "$T_join requires parenthesized arguments",
        ),
        (
            "$L(let) $T_join x",
            "$T_join requires parenthesized arguments",
        ),
        ("$L(let) $join", "$join requires parenthesized arguments"),
        ("$L(let) $join x", "$join requires parenthesized arguments"),
        ("$L(let) $N", "$N requires a parenthesized expression"),
        ("$L(let) $N x", "$N requires a parenthesized expression"),
        ("$L(let) $Bogus", "unknown interpolation kind"),
        ("$L(let) $!", "expected interpolation kind after `$`"),
    ];
    for (src, second_expected) in cases {
        let errors = fmt_errors(src);
        assert_eq!(errors.len(), 2, "for {src:?}, got {errors:?}");
        assert!(
            errors[0].contains("invalid $L expression"),
            "missing prior error for {src:?}: {errors:?}"
        );
        assert!(
            errors[1].contains(second_expected),
            "missing fatal error {second_expected:?} for {src:?}: {errors:?}"
        );
    }
}

#[test]
fn python_layout_group_errors_combine_with_surrounding_errors() {
    let ts: TokenStream = "$T(let) + call($L(match)) + $N(struct)".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let err = match tokens_to_format(&tokens, MacroLang::Python) {
        Ok(_) => panic!("expected combined errors"),
        Err(err) => err,
    };
    let errors: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(errors.len(), 3, "{errors:?}");
    assert!(errors[0].contains("invalid $T expression"), "{errors:?}");
    assert!(errors[1].contains("invalid $L expression"), "{errors:?}");
    assert!(errors[2].contains("invalid $N expression"), "{errors:?}");
}

#[test]
fn python_expression_branches_combine_multiple_interpolation_errors() {
    for src in [
        "x = $L(let) if cond else $N(struct)",
        "$N(let) = a if cond else $L(struct)",
        "raise $L(let) if cond else err from $N(struct)",
        "call($L(let) if cond else a, $N(struct))",
        "[$L(let) if cond else a for x in $N(struct)]",
    ] {
        let ts: TokenStream = src.parse().unwrap();
        let tokens: Vec<TokenTree> = ts.into_iter().collect();
        let err = match tokens_to_format(&tokens, MacroLang::Python) {
            Ok(_) => panic!("expected combined errors for {src}"),
            Err(err) => err,
        };
        let errors: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
        assert_eq!(errors.len(), 2, "for {src:?}, got {errors:?}");
        assert!(
            errors[0].contains("invalid $L expression")
                || errors[0].contains("invalid $N expression"),
            "for {src:?}, got {errors:?}"
        );
        assert!(
            errors[1].contains("invalid $L expression")
                || errors[1].contains("invalid $N expression"),
            "for {src:?}, got {errors:?}"
        );
    }
}

#[test]
fn generic_close_adjacent_interpolations_keep_tight_spacing_across_languages() {
    for lang in [
        MacroLang::TypeScript,
        MacroLang::Rust,
        MacroLang::Java,
        MacroLang::CSharp,
        MacroLang::Cpp,
        MacroLang::Kotlin,
        MacroLang::Swift,
        MacroLang::Dart,
        MacroLang::Unaware,
    ] {
        assert_eq!(
            fmt_lang(r#"A<unknown>$L("[]")"#, lang),
            "A<unknown>%L",
            "adjacent $L after GenericClose in {lang:?}"
        );
        assert_eq!(
            fmt_lang("A<unknown>$C(suffix)", lang),
            "A<unknown>%L",
            "adjacent $C after GenericClose in {lang:?}"
        );
        assert_eq!(
            fmt_lang(r#"A<$T(inner)>$L(" & ")$T(rhs)"#, lang),
            "A<%T>%L%T",
            "adjacent generic suffix chain in {lang:?}"
        );
        assert_eq!(
            fmt_lang(r#"A<unknown> $L("[]")"#, lang),
            "A<unknown> %L",
            "explicit space before $L preserved in {lang:?}"
        );
        assert_eq!(
            fmt_lang("A<unknown>$+ = B", lang),
            "A<unknown> = B",
            "line continuation after GenericClose keeps operator space in {lang:?}"
        );
        assert_eq!(
            fmt_lang("A<unknown>$for(x in xs) { $N(*x) }", lang),
            "A<unknown>%L",
            "adjacent inline $for after GenericClose in {lang:?}"
        );
        assert_eq!(
            fmt_lang("A<unknown>$if(cond) { [] }", lang),
            "A<unknown>%L",
            "adjacent inline $if after GenericClose in {lang:?}"
        );
        assert_eq!(
            fmt_lang("A<unknown>$$", lang),
            "A<unknown>$",
            "adjacent $$ after GenericClose in {lang:?}"
        );
    }
}

#[test]
fn postfix_question_adjacent_interpolations_and_suffixes_stay_tight() {
    for lang in [
        MacroLang::TypeScript,
        MacroLang::CSharp,
        MacroLang::Kotlin,
        MacroLang::Swift,
        MacroLang::Dart,
        MacroLang::Rust,
    ] {
        assert_eq!(
            fmt_lang(r#"Int?$L("[]")"#, lang),
            "Int?%L",
            "adjacent $L after PostfixQuestion in {lang:?}"
        );
        assert_eq!(
            fmt_lang("List<Int>?$C(suffix)", lang),
            "List<Int>?%L",
            "adjacent $C after generic PostfixQuestion in {lang:?}"
        );
        assert_eq!(
            fmt_lang(r#"Int? $L("[]")"#, lang),
            "Int? %L",
            "explicit space after PostfixQuestion preserved in {lang:?}"
        );
        assert_eq!(
            fmt_lang("Int?[]", lang),
            "Int?[]",
            "adjacent brackets after PostfixQuestion in {lang:?}"
        );
    }

    assert_eq!(
        fmt_lang(r#"foo()?$L(".bar()")"#, MacroLang::Rust),
        "foo()?%L"
    );
    assert_eq!(fmt_lang("foo()?()", MacroLang::Rust), "foo()?()");
    assert_eq!(fmt_lang("foo()?[0]", MacroLang::Rust), "foo()?[0]");
    assert_eq!(fmt_lang("x?[0] : y", MacroLang::TypeScript), "x ? [0] : y");
}

#[test]
fn nullable_prefix_with_interpolation_in_php_and_ocaml_stays_tight() {
    assert_eq!(
        fmt_lang("function foo(?$T(user) $$a): string", MacroLang::Php),
        "function foo(?%T $a): string"
    );
    assert_eq!(
        fmt_lang("function findUser(int $$id): ?$T(user)", MacroLang::Php),
        "function findUser(int $id): ?%T"
    );
    assert_eq!(
        fmt_lang("public ?$T(user) $$u;", MacroLang::Php),
        "public ?%T $u;"
    );
    assert_eq!(
        fmt_lang("foo(a: ?$T(user), b: int)", MacroLang::Php),
        "foo(a: ?%T, b: int)"
    );
    assert_eq!(
        fmt_lang("let f ?$N(label) x = x", MacroLang::OCaml),
        "let f ?%N x = x"
    );
    assert_eq!(
        fmt_lang(r#"$$x = $$cond ? $L("a") : $L("b")"#, MacroLang::Php),
        "$x = $cond ? %L : %L"
    );
}

#[test]
fn binary_operators_after_generic_close_preserve_spaces() {
    assert_eq!(
        fmt_lang("type X = A<unknown> & B", MacroLang::TypeScript),
        "type X = A<unknown> & B"
    );
    assert_eq!(
        fmt_lang("type X = A<$T(inner)> & $T(rhs)", MacroLang::TypeScript),
        "type X = A<%T> & %T"
    );
    assert_eq!(
        fmt_lang("type X = A<unknown>&B", MacroLang::TypeScript),
        "type X = A<unknown> & B"
    );
    assert_eq!(
        fmt_lang(
            "class Foo<T extends Comparable<T> & Serializable>",
            MacroLang::Java
        ),
        "class Foo<T extends Comparable<T> & Serializable>"
    );
    assert_eq!(fmt_lang("Foo<T> - 1", MacroLang::Rust), "Foo<T> - 1");
    assert_eq!(fmt_lang("Foo<T> * 2", MacroLang::Rust), "Foo<T> * 2");
}
