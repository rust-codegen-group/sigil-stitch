use super::helpers::*;

#[test]
fn test_dot_chaining() {
    let block = sigil_quote!(TypeScript {
        foo.bar.baz();
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("foo.bar.baz();"), "got: {output}");
}

#[test]
fn test_triple_equals() {
    let block = sigil_quote!(TypeScript {
        if(x === 0) {
            return;
        }
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("x === 0"), "got: {output}");
}

#[test]
fn test_not_equals() {
    let block = sigil_quote!(TypeScript {
        if(x !== null) {
            return;
        }
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("x !== null"), "got: {output}");
}

#[test]
fn test_arrow_function() {
    let block = sigil_quote!(TypeScript {
        const fn = (x) => x + 1;
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("=>"), "got: {output}");
    assert!(output.contains("x + 1"), "got: {output}");
}

#[test]
fn test_rust_path_separator() {
    let block = sigil_quote!(Rust {
        let x = std::mem::size_of::<u32>();
    })
    .unwrap();

    let output = render_rs(&block);
    assert!(output.contains("std::mem::size_of"), "got: {output}");
    assert!(!output.contains(":: "), "no space after ::, got: {output}");
    assert!(!output.contains(" ::"), "no space before ::, got: {output}");
}

#[test]
fn test_unary_not() {
    let block = sigil_quote!(TypeScript {
        if(!flag) {
            return;
        }
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("!flag"), "got: {output}");
}

#[test]
fn test_bracket_access() {
    let block = sigil_quote!(TypeScript {
        const x = arr[0];
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("arr[0]"), "got: {output}");
}

#[test]
fn test_comma_spacing() {
    let block = sigil_quote!(TypeScript {
        foo(a, b, c);
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("foo(a, b, c);"), "got: {output}");
}

#[test]
fn test_parenthesized_expression() {
    let block = sigil_quote!(TypeScript {
        const x = (a + b) * c;
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("(a + b) * c"), "got: {output}");
}

#[test]
fn test_nested_parens() {
    let block = sigil_quote!(TypeScript {
        foo((a, b));
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("foo((a, b))"), "got: {output}");
}

#[test]
fn test_array_literal() {
    let block = sigil_quote!(TypeScript {
        const arr = [1, 2, 3];
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("[1, 2, 3]"), "got: {output}");
}

// --- Colon spacing: ternary, elvis, type annotations ---

#[test]
fn test_java_ternary_colon_spacing() {
    let block = sigil_quote!(Java {
        String result = x != null ? x.toString() : "default";
    })
    .unwrap();

    let output = render_java(&block);
    assert!(
        output.contains("? x.toString() : \"default\""),
        "ternary colon should have space before it. got: {output}"
    );
}

#[test]
fn test_simple_ternary_colon_spacing() {
    let block = sigil_quote!(TypeScript {
        const y = x > 0 ? x : 0;
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(
        output.contains("? x : 0"),
        "ternary colon should have space before it. got: {output}"
    );
}

#[test]
fn test_kotlin_elvis_spacing() {
    let block = sigil_quote!(Kotlin {
        val result = x ?: "default";
    })
    .unwrap();

    let output = render_kt(&block);
    assert!(
        output.contains("x ?: \"default\""),
        "elvis operator should stay glued. got: {output}"
    );
}

#[test]
fn test_type_annotation_colon_no_space() {
    let block = sigil_quote!(TypeScript {
        const name: string = "foo";
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(
        output.contains("name: string"),
        "type annotation colon should have no space before it. got: {output}"
    );
    assert!(
        !output.contains("name : string"),
        "should not have space before colon in type annotation. got: {output}"
    );
}

#[test]
fn test_go_walrus_spacing() {
    let block = sigil_quote!(Go {
        x := 42;
    })
    .unwrap();

    let output = render_go(&block);
    assert!(
        output.contains("x := 42"),
        "Go := should have space before colon. got: {output}"
    );
}

#[test]
fn test_ternary_resets_after_colon() {
    let block = sigil_quote!(TypeScript {
        const a = x ? 1 : 2;
        const b: number = 3;
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(
        output.contains("? 1 : 2"),
        "ternary should have space before colon. got: {output}"
    );
    assert!(
        output.contains("b: number"),
        "type annotation after ternary should suppress space. got: {output}"
    );
}

// --- Comprehensive ColonContext coverage ---

#[test]
fn test_colon_type_annotation_in_function_param() {
    let block = sigil_quote!(TypeScript {
        function greet(name: string, age: number) {
            return name;
        }
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("name: string"), "got: {output}");
    assert!(output.contains("age: number"), "got: {output}");
}

#[test]
fn test_colon_type_annotation_with_interpolated_type() {
    let t = TypeName::primitive("string");
    let block = sigil_quote!(TypeScript {
        const x: $T(t) = "hello";
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("x: string"), "got: {output}");
    assert!(!output.contains("x : string"), "got: {output}");
}

#[test]
fn test_colon_type_annotation_resets_after_semicolon() {
    let block = sigil_quote!(TypeScript {
        const a = x ? 1 : 2;
        const b: string = "hi";
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("? 1 : 2"), "ternary space. got: {output}");
    assert!(
        output.contains("b: string"),
        "type annotation after semicolon. got: {output}"
    );
}

#[test]
fn test_colon_type_annotation_multiple_per_line() {
    let block = sigil_quote!(TypeScript {
        const fn = (a: number, b: string) => a;
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("a: number"), "got: {output}");
    assert!(output.contains("b: string"), "got: {output}");
}

#[test]
fn test_colon_map_entry_in_object_literal() {
    let block = sigil_quote!(TypeScript {
        const config = { timeout: 5000, retries: 3 };
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("timeout: 5000"), "got: {output}");
    assert!(output.contains("retries: 3"), "got: {output}");
    assert!(!output.contains("timeout : 5000"), "got: {output}");
}

#[test]
fn test_colon_map_entry_restores_after_brace_group() {
    let block = sigil_quote!(TypeScript {
        const config = { timeout: 5000 };
        const x: number = 1;
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("timeout: 5000"), "got: {output}");
    assert!(
        output.contains("x: number"),
        "type annotation after object literal. got: {output}"
    );
}

#[test]
fn test_colon_ternary_inside_object_literal() {
    let block = sigil_quote!(TypeScript {
        const config = { value: x ? 1 : 0 };
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("value:"), "map entry colon. got: {output}");
    assert!(
        output.contains("? 1 : 0"),
        "ternary inside object should have space. got: {output}"
    );
}

#[test]
fn test_colon_ternary_with_function_calls() {
    let block = sigil_quote!(TypeScript {
        const result = isValid(x) ? getValue(x) : getDefault();
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(
        output.contains("? getValue(x) : getDefault()"),
        "got: {output}"
    );
}

#[test]
fn test_colon_nested_ternary() {
    let block = sigil_quote!(TypeScript {
        const r = a ? 1 : b ? 2 : 3;
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("a ? 1 : b"), "first ternary. got: {output}");
    assert!(
        output.contains("b ? 2 : 3"),
        "nested ternary. got: {output}"
    );
}

#[test]
fn test_colon_ternary_with_interpolation() {
    let default_val = "fallback";
    let block = sigil_quote!(TypeScript {
        const x = cond ? value : $L(default_val);
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(
        output.contains("? value : fallback"),
        "ternary with interpolation. got: {output}"
    );
}

#[test]
fn test_colon_ternary_resets_at_statement_boundary() {
    let block = sigil_quote!(TypeScript {
        const a = x ? y : z;
        const b: string = "ok";
        const c = p ? q : r;
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("? y : z"), "first ternary. got: {output}");
    assert!(
        output.contains("b: string"),
        "type annotation between ternaries. got: {output}"
    );
    assert!(output.contains("? q : r"), "second ternary. got: {output}");
}

#[test]
fn test_colon_ternary_in_java_error_handling() {
    let block = sigil_quote!(Java {
        String msg = error != null ? error.getMessage() : "unknown";
    })
    .unwrap();

    let output = render_java(&block);
    assert!(
        output.contains("? error.getMessage() : \"unknown\""),
        "got: {output}"
    );
}

#[test]
fn test_colon_path_separator_rust() {
    let block = sigil_quote!(Rust {
        let v = std::collections::HashMap::new();
    })
    .unwrap();

    let output = render_rs(&block);
    assert!(output.contains("std::"), "got: {output}");
    assert!(output.contains("HashMap::"), "got: {output}");
    assert!(
        !output.contains("std ::"),
        "no space before first colon. got: {output}"
    );
}

#[test]
fn test_colon_path_separator_cpp() {
    let block = sigil_quote!(Cpp {
        auto v = std::make_unique(42);
    })
    .unwrap();

    let file = FileSpec::builder_with("test.cpp", sigil_stitch::lang::cpp::Cpp::new())
        .add_code(block)
        .build()
        .unwrap();
    let output = file.render(80).unwrap();
    assert!(output.contains("std::"), "got: {output}");
    assert!(
        !output.contains("std ::"),
        "no space before first colon. got: {output}"
    );
}

#[test]
fn test_colon_path_then_type_annotation() {
    let block = sigil_quote!(Rust {
        let x: std::string::String = String::new();
    })
    .unwrap();

    let output = render_rs(&block);
    assert!(output.contains("x: std::"), "got: {output}");
    assert!(!output.contains("x : std"), "got: {output}");
}

#[test]
fn test_colon_walrus_with_expression() {
    let block = sigil_quote!(Go {
        result := computeValue(42);
    })
    .unwrap();

    let output = render_go(&block);
    assert!(
        output.contains("result := computeValue(42)"),
        "got: {output}"
    );
}

#[test]
fn test_colon_walrus_multiple_assignments() {
    let block = sigil_quote!(Go {
        x := 1;
        y := 2;
        z := x + y;
    })
    .unwrap();

    let output = render_go(&block);
    assert!(output.contains("x := 1"), "got: {output}");
    assert!(output.contains("y := 2"), "got: {output}");
    assert!(output.contains("z := x + y"), "got: {output}");
}

#[test]
fn test_colon_walrus_in_control_flow() {
    let block = sigil_quote!(Go {
        if err := doSomething() {
            return err;
        }
    })
    .unwrap();

    let output = render_go(&block);
    assert!(output.contains("err := doSomething()"), "got: {output}");
}

#[test]
fn test_colon_context_walrus_then_type_annotation() {
    let block = sigil_quote!(TypeScript {
        const x = { a: 1 };
        const y: number = 2;
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("a: 1"), "map entry. got: {output}");
    assert!(
        output.contains("y: number"),
        "type annotation. got: {output}"
    );
}

#[test]
fn test_colon_context_all_in_sequence() {
    let block = sigil_quote!(TypeScript {
        const a: string = x ? "y" : "z";
        const b = { key: a };
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(
        output.contains("a: string"),
        "type annotation. got: {output}"
    );
    assert!(
        output.contains("? \"y\" : \"z\"") || output.contains("? 'y' : 'z'"),
        "ternary. got: {output}"
    );
    assert!(output.contains("key: a"), "map entry. got: {output}");
}

#[test]
fn test_colon_context_kotlin_full_scenario() {
    let block = sigil_quote!(Kotlin {
        val name: String = value ?: "default";
    })
    .unwrap();

    let output = render_kt(&block);
    assert!(
        output.contains("name: String"),
        "type annotation. got: {output}"
    );
    assert!(output.contains("?: \"default\""), "elvis. got: {output}");
}

#[test]
fn test_colon_switch_case_label() {
    let block = sigil_quote!(Java {
        switch(x) {
            case(1):
            return "one";
        }
    })
    .unwrap();

    let output = render_java(&block);
    assert!(output.contains("case (1):"), "got: {output}");
}

// --- Safe-call `?.` spacing ---

#[test]
fn test_safe_call_no_space_before_question_dot() {
    let block = sigil_quote!(Kotlin {
        val name = response.body?.string();
    })
    .unwrap();

    let output = render_kt(&block);
    assert!(output.contains("response.body?.string()"), "got: {output}");
}

#[test]
fn test_safe_call_let_no_space() {
    let block = sigil_quote!(Kotlin {
        value?.let { process(it) }
    })
    .unwrap();

    let output = render_kt(&block);
    assert!(output.contains("value?.let"), "got: {output}");
}

#[test]
fn test_ternary_still_has_space_before_question() {
    let block = sigil_quote!(Java {
        String result = x != null ? x.toString() : "default";
    })
    .unwrap();

    let output = render_java(&block);
    assert!(output.contains("null ? x"), "got: {output}");
    assert!(output.contains(": \"default\""), "got: {output}");
}

#[test]
fn test_elvis_no_space_before_question() {
    let block = sigil_quote!(Kotlin {
        val result = x ?: "default";
    })
    .unwrap();

    let output = render_kt(&block);
    assert!(output.contains("x ?: \"default\""), "got: {output}");
}

// --- Postfix pointer (`*`) spacing (Issue #44) ---

#[test]
fn test_postfix_star_pointer_type() {
    let block = sigil_quote!(Cpp {
        Config* cfg = get_config();
    })
    .unwrap();

    let output = render_cpp(&block);
    assert!(
        output.contains("Config*"),
        "no space before * in pointer type. got: {output}"
    );
}

#[test]
fn test_postfix_star_const_pointer() {
    let block = sigil_quote!(Cpp {
        const char* host = get_host();
    })
    .unwrap();

    let output = render_cpp(&block);
    assert!(
        output.contains("char*"),
        "no space before * after type name. got: {output}"
    );
}

#[test]
fn test_multiplication_still_spaced() {
    // After a group close, `*` should still be multiplication
    let block = sigil_quote!(TypeScript {
        const x = (a + b) * c;
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(
        output.contains("(a + b) * c"),
        "multiplication should keep spaces. got: {output}"
    );
}

// --- Postfix `++` and `--` spacing ---

#[test]
fn test_postfix_increment() {
    let block = sigil_quote!(JavaScript {
        for (let i = 0; i < 10; i++) {
            count++;
        }
    })
    .unwrap();

    let output = render_js(&block);
    assert!(output.contains("i++"), "got: {output}");
    assert!(output.contains("count++"), "got: {output}");
}

#[test]
fn test_postfix_decrement() {
    let block = sigil_quote!(JavaScript {
        while (n > 0) {
            n--;
        }
    })
    .unwrap();

    let output = render_js(&block);
    assert!(output.contains("n--"), "got: {output}");
}

#[test]
fn test_binary_plus_still_spaced() {
    let block = sigil_quote!(JavaScript {
        const x = a + b;
    })
    .unwrap();

    let output = render_js(&block);
    assert!(
        output.contains("a + b"),
        "binary + should keep spaces. got: {output}"
    );
}

#[test]
fn test_binary_minus_still_spaced() {
    let block = sigil_quote!(JavaScript {
        const x = a - b;
    })
    .unwrap();

    let output = render_js(&block);
    assert!(
        output.contains("a - b"),
        "binary - should keep spaces. got: {output}"
    );
}

#[test]
fn test_binary_star_still_spaced() {
    let block = sigil_quote!(C {
        int x = a * b;
    })
    .unwrap();

    let output = render_c(&block);
    assert!(
        output.contains("a * b"),
        "binary * should keep spaces. got: {output}"
    );
}

// ── Dash flag spacing (#93) ──────────────────────────────

#[test]
fn test_dash_flag_no_space() {
    let block = sigil_quote!(TypeScript {
        console.log(-q, -f, -avz);
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(output.contains("-q"), "got: {output}");
    assert!(output.contains("-f"), "got: {output}");
    assert!(output.contains("-avz"), "got: {output}");
}

#[test]
fn test_dash_binary_with_space() {
    let block = sigil_quote!(TypeScript {
        const x = a - b;
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(
        output.contains("a - b"),
        "binary minus should keep spaces, got: {output}"
    );
}

// ── Slash path spacing (#93) ─────────────────────────────

#[test]
fn test_slash_path_no_space() {
    let block = sigil_quote!(TypeScript {
        const path = linux/amd64;
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(
        output.contains("linux/amd64"),
        "path separator should be tight, got: {output}"
    );
}

#[test]
fn test_slash_division_with_space() {
    let block = sigil_quote!(TypeScript {
        const x = a / b;
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(
        output.contains("a / b"),
        "division should keep spaces, got: {output}"
    );
}

#[test]
fn test_hyphenated_flag_intact() {
    let block = sigil_quote!(TypeScript {
        console.log(--from-oci-layout);
    })
    .unwrap();

    let output = render_ts(&block);
    assert!(
        output.contains("--from-oci-layout"),
        "hyphenated flag should stay intact, got: {output}"
    );
}

#[test]
fn test_postfix_decrement_before_operators_keeps_spaces() {
    let block = sigil_quote!(JavaScript {
        while (a-- > 0) {
            const x = a-- - 1;
        }
    })
    .unwrap();

    let output = render_js(&block);
    assert!(output.contains("a-- > 0"), "got: {output}");
    assert!(output.contains("a-- - 1"), "got: {output}");
}

#[test]
fn test_javascript_lua_scala_comparisons_not_treated_as_generics() {
    let js = sigil_quote!(JavaScript {
        if (Foo < Bar) {
            return;
        }
    })
    .unwrap();
    assert!(render_js(&js).contains("Foo < Bar"));

    let lua = sigil_quote!(Lua {
        if Foo < Bar then {
            return 1
        }
    })
    .unwrap();
    let lua_out = FileSpec::builder_with("test.lua", Lua::new())
        .add_code(lua)
        .build()
        .unwrap()
        .render(80)
        .unwrap();
    assert!(lua_out.contains("Foo < Bar"), "got: {lua_out}");

    let scala = sigil_quote!(Scala {
        if (Foo < Bar) {
            return 1
        }
    })
    .unwrap();
    let scala_out = FileSpec::builder_with("test.scala", Scala::new())
        .add_code(scala)
        .build()
        .unwrap()
        .render(80)
        .unwrap();
    assert!(scala_out.contains("Foo < Bar"), "got: {scala_out}");
}

#[test]
fn test_nullable_parameter_and_generic_arrows_spacing() {
    let ts = sigil_quote!(TypeScript {
        type Fn = Record<string, (x: number) => boolean>;
        function f(x: number?, y: string) {
            return y;
        }
    })
    .unwrap();
    let ts_out = render_ts(&ts);
    assert!(
        ts_out.contains("Record<string, (x: number) => boolean>"),
        "got: {ts_out}"
    );
    assert!(ts_out.contains("x: number?, y: string"), "got: {ts_out}");
}

#[test]
fn test_generic_close_adjacent_interpolations() {
    let inner = TypeName::primitive("unknown");
    let rhs = TypeName::primitive("B");
    let ctor = TypeName::primitive("JSONApiResponse");
    let wrapper = TypeName::primitive("JSONApiResponse");
    let success = TypeName::primitive("HttpSuccessResponse");
    let array_suffix = CodeBlock::of("[]", ()).unwrap();

    assert_quote!(TypeScript, {
        type X = A<unknown>$L("[]");
    }, "type X = A<unknown>[];\n");

    assert_quote!(TypeScript, {
        type X = A<unknown>$C(array_suffix);
    }, "type X = A<unknown>[];\n");

    assert_quote!(TypeScript, {
        type X = A<unknown>$L("");
    }, "type X = A<unknown>;\n");

    assert_quote!(TypeScript, {
        type X = A<unknown> $L("[]");
    }, "type X = A<unknown> [];\n");

    assert_quote!(TypeScript, {
        type X = A<$T(inner.clone())>$L(" & ")$T(rhs.clone());
    }, "type X = A<unknown> & B;\n");

    assert_quote!(TypeScript, {
        type X = A<$T(inner.clone())> & $T(rhs);
    }, "type X = A<unknown> & B;\n");

    assert_quote!(TypeScript, width = 100, {
        return new $T(ctor)(response) as $T(wrapper)<$T(inner)>$L(" & ")$T(success);
    }, "return new JSONApiResponse(response) as JSONApiResponse<unknown> & HttpSuccessResponse;\n");
}

#[test]
fn test_cross_language_adjacent_interpolations_and_generic_operators() {
    use sigil_stitch::lang::cpp::Cpp;
    use sigil_stitch::lang::csharp::CSharp;
    use sigil_stitch::lang::dart::Dart;
    use sigil_stitch::lang::java::Java;
    use sigil_stitch::lang::kotlin::Kotlin;
    use sigil_stitch::lang::ocaml::OCaml;
    use sigil_stitch::lang::php::Php;
    use sigil_stitch::lang::rust::Rust;
    use sigil_stitch::lang::swift::Swift;

    let inner = TypeName::primitive("unknown");
    let rhs = TypeName::primitive("B");
    let user = TypeName::primitive("User");
    let label = "opt";

    assert_quote!(TypeScript, {
        type X = string?$L("[]");
        type Y = A<$T(inner)>?$L(" & ")$T(rhs);
        type Z = string?[];
    }, "type X = string?[];\ntype Y = A<unknown>? & B;\ntype Z = string?[];\n");

    assert_quote!(Rust, {
        let items = Vec<String>$L("::new()");
        let next = foo()?$L(".bar()");
        let elem = foo()?[0];
    }, "let items = Vec<String>::new();\nlet next = foo()?.bar();\nlet elem = foo()?[0];\n");

    assert_quote!(Java, {
        List<String>$L("[]") items = null;
        class Box<T extends Comparable<T> & Serializable> {}
    }, "List<String>[] items = null;\nclass Box<T extends Comparable<T> & Serializable> {\n}\n");

    assert_quote!(CSharp, {
        List<int>$L("[]") lists = null;
        int?$L("[]") values = null;
        int?[] direct = null;
    }, "List<int>[] lists = null;\nint?[] values = null;\nint?[] direct = null;\n");

    assert_quote!(Kotlin, {
        val a: List<Int>$L("?") = null;
        val b: String?$L(" = null");
    }, "val a: List<Int>? = null\nval b: String? = null\n");

    assert_quote!(Swift, {
        let a: Array<Int>$L("?") = nil;
        let b: Int?$L(" = nil");
    }, "let a: Array<Int>? = nil\nlet b: Int? = nil\n");

    assert_quote!(Dart, {
        List<int>$L("?") a = null;
        String?$L(" = null");
    }, "List<int>? a = null;\nString? = null;\n");

    assert_quote!(Cpp, {
        std::vector<int>$L("::iterator") it;
    }, "std::vector<int>::iterator it;\n");

    assert_quote!(Php, {
        function find(?$T(user.clone()) $$u): ?$T(user.clone()) {
            return $$u;
        }
        public ?$T(user) $$current;
    }, "function find(?User $u): ?User {\n    return $u;\n}\npublic ?User $current;\n");

    assert_quote!(OCaml, {
        let f ?$N(label) x = x
    }, "let f ?opt x = x\n");
}

#[test]
fn test_unary_and_postfix_bang_spacing_end_to_end() {
    use sigil_stitch::lang::bash::Bash;
    use sigil_stitch::lang::java::Java;
    use sigil_stitch::lang::ruby::Ruby;
    use sigil_stitch::lang::rust::Rust;
    use sigil_stitch::lang::swift::Swift;

    assert_quote!(TypeScript, {
        if (!flag) {
            return !flag;
        }
        if !flag {
            throw !e;
        }
        while !done {
            const p = await !ready;
        }
    }, "if (!flag) {\n  return !flag;\n}\nif !flag {\n  throw !e;\n}\nwhile !done {\n  const p = await !ready;\n}\n");

    assert_quote!(Java, {
        assert !ok;
    }, "assert !ok;\n");

    assert_quote!(Bash, {
        if ! grep -q foo bar {
            echo missing
        }
        if [[ ! -f foo ]] {
            echo absent
        }
    }, "if ! grep -q foo bar; then\n    echo missing\nfi\nif [[ ! -f foo ]]; then\n    echo absent\nfi\n");

    assert_quote!(Zsh, {
        if ! cmd {
            echo failed
        }
    }, "if ! cmd; then\n    echo failed\nfi\n");

    assert_quote!(Swift, {
        let decoded = try! decode(data)
        let user = obj as! User
        let s: String! = nil
        let arr: Array<String>! = nil
        let list: List<String!> = []
    }, "let decoded = try! decode(data)\nlet user = obj as! User\nlet s: String! = nil\nlet arr: Array<String>! = nil\nlet list: List<String!> = []\n");

    assert_quote!(TypeScript, {
        const a = ref!.current;
        const b = val!.foo;
        const c = foo()!.bar;
        const d = arr[0]!;
        const e = foo! + 1;
        const f = foo! - 1;
        const g = foo! * 2;
        const h = foo! & mask;
        const i = foo! as number;
        const j = x ? a! : b;
        name!: string;
    }, "const a = ref!.current;\nconst b = val!.foo;\nconst c = foo()!.bar;\nconst d = arr[0]!;\nconst e = foo! + 1;\nconst f = foo! - 1;\nconst g = foo! * 2;\nconst h = foo! & mask;\nconst i = foo! as number;\nconst j = x ? a! : b;\nname!: string;\n");

    assert_quote!(Rust, {
        println!();
        vec![1, 2];
        println!{};
        println!$L("()");
        macro_rules! foo {}
    }, "println!();\nvec![1, 2];\nprintln!{};\nprintln!();\nmacro_rules! foo {\n}\n");

    assert_quote!(Ruby, {
        s!~pat
    }, "s !~pat\n");
}

#[test]
fn test_colon_path_sep_for_range_and_nested_ternaries_end_to_end() {
    use sigil_stitch::lang::bash::Bash;
    use sigil_stitch::lang::cpp::Cpp;
    use sigil_stitch::lang::ocaml::OCaml;
    use sigil_stitch::lang::php::Php;
    use sigil_stitch::lang::python::Python;
    use sigil_stitch::lang::zsh::Zsh;

    assert_quote!(Python, {
        x = items[i := 0]
        y = items[i := 0 : j := 1]
    }, "x = items[i := 0]\ny = items[i := 0:j := 1]\n");

    assert_quote!(Cpp, {
        auto v = x ? std::min(a, b) : std::max(a, b);
        for (std::string s : items) {
            use_item(s);
        }
    }, "auto v = x ? std::min(a, b) : std::max(a, b);\nfor (std::string s : items) {\n    use_item(s);\n}\n");

    assert_quote!(Php, {
        $$res = $$x ? Foo::bar() : Baz::qux();
        $$elvis = $$a ? $$b ?: $$c : $$d;
    }, "$res = $x ? Foo::bar() : Baz::qux();\n$elvis = $a ? $b ?: $c : $d;\n");

    assert_quote!(OCaml, {
        let x = foo::bar
    }, "let x = foo::bar\n");

    assert_quote!(Bash, {
        echo foo::bar
    }, "echo foo::bar\n");

    assert_quote!(Zsh, {
        echo foo::bar
    }, "echo foo::bar\n");

    assert_quote!(TypeScript, {
        const a = x ? y ? 1 : 2 : 3;
        const b = x?y?1:2:3;
        const c = cond ? (x: number) => x : y;
        const d = (cond ? { a: 1 } : { b: 2 });
    }, "const a = x ? y ? 1 : 2 : 3;\nconst b = x ? y ? 1 : 2 : 3;\nconst c = cond ? (x: number) => x : y;\nconst d = (cond ? { a: 1 } : { b: 2 });\n");
}

#[test]
fn test_nullable_prefix_and_ruby_symbol_interpolation_end_to_end() {
    use sigil_stitch::lang::ocaml::OCaml;
    use sigil_stitch::lang::php::Php;
    use sigil_stitch::lang::ruby::Ruby;

    assert_quote!(Php, {
        public ?User $$user;
        function foo(int $$x, ?User $$y): ?User {
            return $$y;
        }
    }, "public ?User $user;\nfunction foo(int $x, ?User $y): ?User {\n    return $y;\n}\n");

    assert_quote!(OCaml, {
        let f ?label x = x
    }, "let f ?label x = x\n");

    let sym = "name";
    let val = "user_name";
    let a = "yes";
    let b = "no";
    assert_quote!(Ruby, {
        attr_reader :$N(sym)
        h = { key:$N(val) }
        s = { key: :$N(sym) }
        pick = cond ? :$N(a) : :$N(b)
    }, "attr_reader :name\nh = {key:user_name}\ns = {key: :name}\npick = cond ? :yes : :no\n");
}

#[test]
fn test_cross_language_bang_and_non_ternary_question_boundaries_end_to_end() {
    use sigil_stitch::lang::bash::Bash;
    use sigil_stitch::lang::c::C;
    use sigil_stitch::lang::haskell::Haskell;
    use sigil_stitch::lang::java::Java;
    use sigil_stitch::lang::ocaml::OCaml;
    use sigil_stitch::lang::php::Php;
    use sigil_stitch::lang::ruby::Ruby;
    use sigil_stitch::lang::swift::Swift;
    use sigil_stitch::lang::zsh::Zsh;

    assert_quote!(C, {
        int b = (bool)!x;
    }, "int b = (bool)!x;\n");

    assert_quote!(Java, {
        boolean ok = (boolean)!failed;
        switch (obj) {
            case List<?> x:
                break;
            case Map<?, String> m:
                break;
            case Map<? super A, ? extends B> n:
                break;
        }
    }, "boolean ok = (boolean)!failed;\nswitch (obj) {\n    case List<?> x:\n    break;\n    case Map<?, String> m:\n    break;\n    case Map<? super A, ? extends B> n:\n    break;\n}\n");

    assert_quote!(Swift, {
        let neg = try! -(a + b)
    }, "let neg = try! -(a + b)\n");

    assert_quote!(Bash, {
        sed s!foo!bar!g
        echo a!b
        echo foo! bar
    }, "sed s!foo!bar!g\necho a!b\necho foo! bar\n");

    assert_quote!(Zsh, {
        sed s!foo!bar!g
        echo a!b
    }, "sed s!foo!bar!g\necho a!b\n");

    let label = "opt";
    assert_quote!(OCaml, {
        let f ?(x = 1) ~y:z = x
        val g : ?$N(label):int -> int
    }, "let f ? (x = 1) ~y:z = x\nval g : ?opt:int -> int\n");

    assert_quote!(Haskell, {
        f ?x = a:bs
    }, "f ? x = a:bs\n");

    assert_quote!(Php, {
        $$v = $$x ?a : b;
        foo(res: $$x ? $$a?->b() : $$c, next: 1);
    }, "$v = $x ? a : b;\nfoo(res: $x ? $a ?->b() : $c, next: 1);\n");

    let none_sym = "none";
    let some_sym = "some";
    assert_quote!(Ruby, {
        foo(x.empty?, y.nil?, a: 1, b: 2)
        foo(status: items.empty? ? :none : :some, limit: 10)
        foo(status: items.empty? ? :$N(none_sym) : :$N(some_sym), limit: 10)
        foo(x.empty? or status == :ok, limit: 10)
        foo(status: items.include?(x) ? :none : :some, limit: 10)
        foo(status: items.include?(x) ? :$N(none_sym) : :$N(some_sym), limit: 10)
        foo(x.is_a?(String) && status == :ok, limit: 10)
    }, "foo(x.empty ?, y.nil ?, a: 1, b: 2)\nfoo(status: items.empty ? ? :none : :some, limit: 10)\nfoo(status: items.empty ? ? :none : :some, limit: 10)\nfoo(x.empty ? or status == :ok, limit: 10)\nfoo(status: items.include ? (x) ? :none : :some, limit: 10)\nfoo(status: items.include ? (x) ? :none : :some, limit: 10)\nfoo(x.is_a ? (String) && status == :ok, limit: 10)\n");
}

#[test]
fn quote_specifier_group_explicit_space_preservation() {
    use sigil_stitch::lang::bash::Bash;
    use sigil_stitch::lang::dart::Dart;
    use sigil_stitch::lang::go::Go;
    use sigil_stitch::lang::haskell::Haskell;
    use sigil_stitch::lang::ocaml::OCaml;
    use sigil_stitch::lang::python::Python;
    use sigil_stitch::lang::rust::Rust;
    use sigil_stitch::lang::zsh::Zsh;

    assert_quote!(Bash, {
        if $L("test") [ -f foo ]; then
            echo ok
        fi
    }, "if test [ -f foo ]; then\necho ok\nfi\n");

    assert_quote!(Zsh, {
        if $L("test") [ -f foo ]; then
            echo ok
        fi
    }, "if test [ -f foo ]; then\necho ok\nfi\n");

    let user = TypeName::primitive("User");
    assert_quote!(Rust, {
        let u = $T(user) { id: 1 };
    }, "let u = User { id: 1 };\n");

    let srv = TypeName::primitive("Server");
    assert_quote!(Go, {
        start($T(srv){})
    }, "start(Server{})\n");

    let f_name = "apply";
    assert_quote!(Haskell, {
        let y = $N(f_name) (a + b)
    }, "let y = apply (a + b)\n");

    assert_quote!(OCaml, {
        let y = $N(f_name) (a + b)
    }, "let y = apply (a + b)\n");

    let mixins = vec![
        TypeName::primitive("Printable"),
        TypeName::primitive("Comparable"),
    ];
    assert_quote!(Dart, {
        class User extends BaseModel with $T_join(", ", &mixins) {}
    }, "class User extends BaseModel with Printable, Comparable {\n}\n");

    let callable = TypeName::primitive("Builder");
    assert_quote!(Python, {
        $T(callable.clone())(a, b)
        $T(callable) (a, b)
        $N(f_name)(a, b)
        $N(f_name) (a, b)
    }, "Builder(a, b)\nBuilder (a, b)\napply(a, b)\napply (a, b)\n");
}

#[test]
fn quote_name_interpolation_generics_and_comparisons() {
    use sigil_stitch::lang::rust::Rust;
    use sigil_stitch::lang::typescript::TypeScript;

    let fn_name = "identity";
    let cls_name = "Box";
    let a = "lhs";
    let b = "rhs";
    let elem = TypeName::primitive("Item");
    let wrapper = TypeName::primitive("Vec");

    // Note: `$N(a)<=$N(b)` emits `lhs <=rhs` because `=` carries `Spacing::Joint`
    // before the span-adjacent `$`; `$N(a)<=10` and `$N(a) <= $N(b)` emit spaces on both sides.
    assert_quote!(TypeScript, {
        function $N(fn_name)<T>(x: T): T {
            return x;
        }
        class $N(cls_name)<$T(elem)> {}
        type Nested = $N(cls_name)<$T(wrapper)<Item>>;
        const lt = $N(a) < $N(b);
        const lit_lt = $L("lhs")<rhs;
        const le = $N(a)<=$N(b);
        const le_val = $N(a)<=10;
        const shl = $N(a)<<1;
    }, "function identity<T>(x: T): T {\n  return x;\n}\nclass Box<Item> {\n}\ntype Nested = Box<Vec<Item>>;\nconst lt = lhs < rhs;\nconst lit_lt = lhs < rhs;\nconst le = lhs <=rhs;\nconst le_val = lhs <= 10;\nconst shl = lhs << 1;\n");

    assert_quote!(Rust, {
        fn $N(fn_name)<T>(x: T) -> T {
            x
        }
        let le = $N(a) <= $N(b);
        let shl = $N(a)<<1;
    }, "fn identity<T>(x: T) -> T {\n    x\n}\nlet le = lhs <= rhs;\nlet shl = lhs << 1;\n");
}

#[test]
fn quote_type_pointers_references_and_compound_assignments() {
    use sigil_stitch::lang::c::C;
    use sigil_stitch::lang::cpp::Cpp;
    use sigil_stitch::lang::csharp::CSharp;

    let ty = TypeName::primitive("Config");

    assert_quote!(C, {
        $T(ty.clone())* cfg = NULL;
        $T(ty.clone())** pp = &cfg;
        a*=2;
        arr[0]*=2;
    }, "Config* cfg = NULL;\nConfig** pp = &cfg;\na *= 2;\narr[0] *= 2;\n");

    assert_quote!(Cpp, {
        $T(ty.clone())* ptr = nullptr;
        const $T(ty.clone())& ref = item;
        const $T(ty.clone())&& rref = move(item);
        a*=2;
        a&=mask;
        arr[0]*=2;
        arr[0]&=mask;
    }, "Config* ptr = nullptr;\nconst Config& ref = item;\nconst Config&& rref = move(item);\na *= 2;\na &= mask;\narr[0] *= 2;\narr[0] &= mask;\n");

    assert_quote!(CSharp, {
        $T(ty)* ptr = null;
        a*=2;
    }, "Config* ptr = null;\na *= 2;\n");
}

#[test]
fn quote_group_close_compact_operators_and_tight_followers() {
    use sigil_stitch::lang::bash::Bash;
    use sigil_stitch::lang::c::C;
    use sigil_stitch::lang::cpp::Cpp;
    use sigil_stitch::lang::go::Go;
    use sigil_stitch::lang::kotlin::Kotlin;
    use sigil_stitch::lang::lua::Lua;
    use sigil_stitch::lang::python::Python;
    use sigil_stitch::lang::typescript::TypeScript;
    use sigil_stitch::lang::zsh::Zsh;

    assert_quote!(TypeScript, {
        arr[0]=1;
        arr[0]+=1;
        const sum = (a+b)+c;
        const prod = (a+b)*c;
        const diff = (a+b)-c;
        const quot = (a+b)/c;
        const eq = foo()==bar();
        const ne = foo()!=bar();
        const sne = foo()!==bar();
        const both = foo()&&bar();
        const either = foo()||bar();
        const non_null = foo()!.bar;
        const cont = (a + b)$+
            = c;
    }, "arr[0] = 1;\narr[0] += 1;\nconst sum = (a + b) + c;\nconst prod = (a + b) * c;\nconst diff = (a + b) - c;\nconst quot = (a + b) / c;\nconst eq = foo() == bar();\nconst ne = foo() != bar();\nconst sne = foo() !== bar();\nconst both = foo() && bar();\nconst either = foo() || bar();\nconst non_null = foo()!.bar;\nconst cont = (a + b) = c;\n");

    assert_quote!(Python, {
        arr[0]=1
        prod = (a+b)*c
        diff = (a+b)-c
        eq = foo()==bar()
    }, "arr[0] = 1\nprod = (a + b) * c\ndiff = (a + b) - c\neq = foo() == bar()\n");

    assert_quote!(C, {
        int x = (int)~bits;
        int y = (int)0;
        int b = (bool)!flag;
    }, "int x = (int)~bits;\nint y = (int)0;\nint b = (bool)!flag;\n");

    assert_quote!(Cpp, {
        int masked = (a)&b;
    }, "int masked = (a) & b;\n");

    assert_quote!(Kotlin, {
        val x = foo()!!.bar
    }, "val x = foo()!!.bar\n");

    assert_quote!(Lua, {
        local ne = (a)~=b
    }, "local ne = (a) ~= b\n");

    let item = TypeName::primitive("Item");
    assert_quote!(Go, {
        var s []*$T(item.clone())
        var m map[string]*$T(item.clone())
        var a [3]*int
        var g [][3]*int
        var ch []<-chan $T(item)
        p := arr[0]*2
        q := arr[0]*b
        r := (a+b)*c
        arr[0]*=2
    }, "var s []*Item\nvar m map[string]*Item\nvar a [3]*int\nvar g [][3]*int\nvar ch []<-chan Item\np := arr[0] * 2\nq := arr[0] * b\nr := (a + b) * c\narr[0] *= 2\n");

    let pkg = "sigil";
    let dir = "build";
    let tag = "latest";
    let suffix = "v1";
    assert_quote!(Bash, {
        arr[0]=val
        echo $N(pkg)-suffix
        echo $L("foo")-bar
        echo $L("foo")-$L(suffix)
        echo $N(pkg) -flag
        echo $$(cmd)-suffix
        echo $$(pwd)/$L(suffix)
        echo $L("${dir}")/$L(suffix)
        ls /$$dir
        ls /$N(dir)
        cd /$L("tmp")
        ls /?
        ls /.env
        ls $$(pwd)/?.rs
        ls $N(dir)/?.txt
        ls $N(dir)/$L("*.txt")
        rsync $$(pwd)/ $$dst
        PATH=$$HOME/bin:$$PATH
        docker pull myapp:$N(tag)
        docker pull $$(cmd):$$tag
        (rm -rf $${dir}/?)
        (ls $${dir}/?.txt)
        (cd $${dir}/..)
        (rm $${dir}/.env)
        (ls $${dir}/-file)
        (rsync $${src}/ $${dst}/)
        (PATH=$${DIR}:$$PATH)
        (docker pull $${img}:$$tag)
        (docker pull $${img}:$N(tag))
        (chown $${USER}:$$GROUP file)
        (export PATH=$${DIR}:)
    }, "arr[0]=val\necho sigil-suffix\necho foo-bar\necho foo-v1\necho sigil -flag\necho $(cmd)-suffix\necho $(pwd)/v1\necho ${dir}/v1\nls /$dir\nls /build\ncd /tmp\nls /?\nls /.env\nls $(pwd)/?.rs\nls build/?.txt\nls build/*.txt\nrsync $(pwd)/ $dst\nPATH=$HOME/bin:$PATH\ndocker pull myapp:latest\ndocker pull $(cmd):$tag\n(rm -rf ${dir}/?)\n(ls ${dir}/?.txt)\n(cd ${dir}/..)\n(rm ${dir}/.env)\n(ls ${dir}/-file)\n(rsync ${src}/ ${dst}/)\n(PATH=${DIR}:$PATH)\n(docker pull ${img}:$tag)\n(docker pull ${img}:latest)\n(chown ${USER}:$GROUP file)\n(export PATH=${DIR}:)\n");

    assert_quote!(Zsh, {
        arr[0]=val
        echo $N(pkg)-suffix
        echo $L("foo")-bar
        echo $L("foo")-$L(suffix)
        echo $$(cmd)-suffix
        echo $L("${dir}")/$L(suffix)
        ls /$$dir
        ls /$N(dir)
        cd /$L("tmp")
        ls $$(pwd)/?.rs
        ls $N(dir)/?.txt
        PATH=$$HOME/bin:$$PATH
        docker pull myapp:$N(tag)
        (rm -rf $${dir}/?)
        (cd $${dir}/..)
        (rm $${dir}/.env)
        (rsync $${src}/ $${dst}/)
        (PATH=$${DIR}:$$PATH)
        (export PATH=$${DIR}:)
    }, "arr[0]=val\necho sigil-suffix\necho foo-bar\necho foo-v1\necho $(cmd)-suffix\necho ${dir}/v1\nls /$dir\nls /build\ncd /tmp\nls $(pwd)/?.rs\nls build/?.txt\nPATH=$HOME/bin:$PATH\ndocker pull myapp:latest\n(rm -rf ${dir}/?)\n(cd ${dir}/..)\n(rm ${dir}/.env)\n(rsync ${src}/ ${dst}/)\n(PATH=${DIR}:$PATH)\n(export PATH=${DIR}:)\n");
}

#[test]
fn quote_postfix_inc_dec_and_binary_concat_spacing() {
    use sigil_stitch::lang::bash::Bash;
    use sigil_stitch::lang::haskell::Haskell;
    use sigil_stitch::lang::scala::Scala;
    use sigil_stitch::lang::typescript::TypeScript;
    use sigil_stitch::lang::zsh::Zsh;

    assert_quote!(TypeScript, {
        a++$L(";")
        a++ $L(";")
        a--$L(";")
        arr[0]++$L(";")
        const sub = a++ - 1;
        const cmp = a-- > 0;
        const sum = a++$+
            + 1;
        const diff = a--$+
            - 1;
    }, "a++;\na++ ;\na--;\narr[0]++;\nconst sub = a++ - 1;\nconst cmp = a-- > 0;\nconst sum = a++ + 1;\nconst diff = a-- - 1;\n");

    let ys = "ys";
    assert_quote!(Haskell, {
        zs = xs ++ $N(ys)
        ws = xs -- $N(ys)
    }, "zs = xs ++ ys\nws = xs -- ys\n");

    assert_quote!(Scala, {
        val zs = xs ++ $N(ys)
        val ws = xs -- $N(ys)
    }, "val zs = xs ++ ys\nval ws = xs -- ys\n");

    let file = "main.rs";
    assert_quote!(Bash, {
        cmd --$L("verbose")
        git commit --amend
        git checkout -- file.txt
        git checkout -- $N(file)
    }, "cmd --verbose\ngit commit --amend\ngit checkout -- file.txt\ngit checkout -- main.rs\n");

    assert_quote!(Zsh, {
        cmd --$L("verbose")
        git commit --amend
        git checkout -- file.txt
        git checkout -- $N(file)
    }, "cmd --verbose\ngit commit --amend\ngit checkout -- file.txt\ngit checkout -- main.rs\n");
}
