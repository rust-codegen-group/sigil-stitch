use sigil_stitch::lang::lua::Lua;
use sigil_stitch::prelude::*;

fn param(name: &str) -> ParameterSpec {
    ParameterSpec::new(name, TypeName::primitive("")).unwrap()
}

fn stmt_body(statement: &str) -> CodeBlock {
    let mut body = CodeBlock::builder();
    body.add_statement("%L", statement);
    body.build().unwrap()
}

fn lua_four_spaces() -> Lua {
    Lua {
        indent: "    ".to_owned(),
        ..Lua::default()
    }
}

fn lua_tabs() -> Lua {
    Lua {
        indent: "\t".to_owned(),
        ..Lua::default()
    }
}

#[test]
fn fun_spec_and_imports_wrap_without_trailing_commas_or_semicolons_across_indents() {
    let func = FunSpec::builder("process_request")
        .doc("Processes a Lua request.")
        .add_param(param("very_long_first_param"))
        .add_param(param("very_long_second_param"))
        .add_param(param("end"))
        .suffix("-- tail")
        .body(stmt_body("return very_long_first_param"))
        .build()
        .unwrap();

    let import_only = FileSpec::builder_with("imports.lua", Lua::new())
        .add_import(ImportSpec::named("dkjson", "json"))
        .add_import(ImportSpec::named("very.long.config.path", "config"))
        .add_import(ImportSpec::side_effect("very.long.side.effect.module.path"))
        .build()
        .unwrap();
    assert_eq!(
        import_only.render(80).unwrap(),
        "local json = require(\"dkjson\")\n\
         local config = require(\"very/long/config/path\")\n\
         require(\"very/long/side/effect/module/path\")\n"
    );
    assert_eq!(
        import_only.render(40).unwrap(),
        "local json = require(\"dkjson\")\n\
         local config =\n  require(\"very/long/config/path\")\n\
         require(\n  \"very/long/side/effect/module/path\"\n)\n"
    );

    let short_with_long_comment = FunSpec::builder("greet")
        .add_param(param("a"))
        .add_param(param("b"))
        .suffix("-- very long trailing comment that exceeds forty columns")
        .body(stmt_body("return a"))
        .build()
        .unwrap();
    let short_rendered = FileSpec::builder_with("short.lua", Lua::new())
        .add_function(short_with_long_comment)
        .build()
        .unwrap()
        .render(40)
        .unwrap();
    assert_eq!(
        short_rendered,
        "function greet(a, b) -- very long trailing comment that exceeds forty columns\n  return a\nend\n"
    );

    let non_comment_suffix = FunSpec::builder("raw_suffix")
        .add_param(param("a"))
        .suffix("/* note */")
        .body(stmt_body("return a"))
        .build()
        .unwrap();
    assert_eq!(
        FileSpec::builder_with("raw.lua", Lua::new())
            .add_function(non_comment_suffix)
            .build()
            .unwrap()
            .render(80)
            .unwrap(),
        "function raw_suffix(a) /* note */\n  return a\nend\n"
    );

    for (lang, indent) in [
        (Lua::new(), "  "),
        (lua_four_spaces(), "    "),
        (lua_tabs(), "\t"),
    ] {
        let rendered = FileSpec::builder_with("fn.lua", lang)
            .add_function(func.clone())
            .build()
            .unwrap()
            .render(40)
            .unwrap();
        assert_eq!(
            rendered,
            format!(
                "--- Processes a Lua request.\n\
                 function process_request(\n\
                 {indent}very_long_first_param,\n\
                 {indent}very_long_second_param,\n\
                 {indent}end_\n\
                 ) -- tail\n\
                 {indent}return very_long_first_param\n\
                 end\n"
            )
        );
    }
}

#[test]
fn quoted_lua_calls_params_tables_hugging_and_attached_equals() {
    let block = sigil_quote!(Lua {
        local empty = {}
        local pair = { a = 1, b = 2 }
        local explicit = { a = 1, b = 2, }
        local computed = { ["very_long_key_name"] = "value", [idx + 1] = 42 }
        local config = { host = "localhost", port = 8080, debug = true }
        local cfg = { host = "localhost", port = 8080 }
        local very_long_variable_name = compute_value(first_arg, second_arg)
        local very_long_var = build_client(very_long_first_arg, very_long_second_arg)
        create_client({})
        create_client({ host = "localhost", port = 8080 })
        very_long_function_name_exceeding_forty_cols({ host = "localhost", port = 8080 })
        obj:configure(very_long_first_arg, very_long_second_arg)
        local function process(very_long_first_param, very_long_second_param, ...) {
            return very_long_first_param
        }
        function Service:handle(very_long_first_param, very_long_second_param) {
            return very_long_first_param
        }
        local cb = function(very_long_first_param, very_long_second_param) {
            return very_long_first_param
        }
    })
    .unwrap();

    let rendered = FileSpec::builder_with("layout.lua", Lua::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(40)
        .unwrap();

    assert!(rendered.contains("local empty = {}\n"), "{rendered}");
    assert!(
        rendered.contains("local pair = { a = 1, b = 2 }\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("local explicit = {\n  a = 1,\n  b = 2,\n}\n"),
        "explicit trailing comma must force multiline expansion:\n{rendered}"
    );
    assert!(
        rendered.contains(
            "local computed = {\n  [\"very_long_key_name\"] = \"value\",\n  [idx + 1] = 42,\n}\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "local config = {\n  host = \"localhost\",\n  port = 8080,\n  debug = true,\n}\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("local cfg =\n  { host = \"localhost\", port = 8080 }\n"),
        "{rendered}"
    );
    assert!(
        rendered
            .contains("local very_long_variable_name =\n  compute_value(first_arg, second_arg)\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "local very_long_var = build_client(\n  very_long_first_arg,\n  very_long_second_arg\n)\n"
        ),
        "{rendered}"
    );
    assert!(rendered.contains("create_client({})\n"), "{rendered}");
    assert!(
        rendered.contains("create_client({\n  host = \"localhost\",\n  port = 8080,\n})\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "very_long_function_name_exceeding_forty_cols({\n  host = \"localhost\",\n  port = 8080,\n})\n"
        ),
        "over-width single-table hugging call must keep `({{` on line 1 and break inner table:\n{rendered}"
    );
    assert!(
        rendered.contains("obj:configure(\n  very_long_first_arg,\n  very_long_second_arg\n)\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "local function process(\n  very_long_first_param,\n  very_long_second_param,\n  ...\n)\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "function Service:handle(\n  very_long_first_param,\n  very_long_second_param\n)\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "local cb = function(\n  very_long_first_param,\n  very_long_second_param\n)\n"
        ),
        "{rendered}"
    );
}

#[test]
fn quoted_lua_operators_table_braces_repeat_until_goto_and_comments() {
    let items = ["very_long_first_item", "very_long_second_item"];
    let name = "world";
    let block = sigil_quote!(Lua {
        local greeting = "Hello, " .. $N(name) .. "!"
        local neq = x ~= 0
        local bxor = a ~ b
        local bxor_grouped = (a + b)~c
        local bnot = ~x
        local double_tilde = a ~ ~b
        local floor_div = a $L("//") b
        local very_long_quotient = total_items $L("//") page_size_limit
        local neg = a and -(b + c)
        local neg_or = a or -1
        local neg_not = not -x
        local kw_not = not(a and b)
        local kw_and = a and(b or c)
        local kw_or = a or(b)
        local kw_not_tbl = not({ a = 1 })
        local c_len = a..#b
        local c_neg = a..-1
        local c_bnot = a..~b
        local x_bnot = a~~b
        local x_neg = a~-b
        local x_len = a~#b
        local vararg_or = ... or 1
        local vararg_concat = ... .. "!"
        local vararg_sub = ... - 1
        local vararg_mul = ... * 2
        local vararg_band = ... & 1
        local vararg_add = ...+1
        local vararg_xor = ...~1
        local vararg_eq = ...==nil
        local len_table = #{ 1, 2, 3 }
        local len_sub = #{ 1, 2 } - 1
        local or_table = cfg or { host = "localhost" }
        local and_table = cond and { a = 1 } or { b = 2 }
        foo { a = 1, b = 2 }
        M.foo { a = 1, b = 2 }
        obj:method { a = 1, b = 2 }
        M.foo(x) { a = 1, b = 2 }
        local call_for = invoke($for(item in &items; separator = ", ", trailing = true) { $N(*item) })
        local table_for = { $for(item in &items; separator = ", ") { $N(*item) } }
        local empty_for = { $for(item in std::iter::empty::<&str>(); separator = ", ") { $N(item) } }
        if ready then $comment("enter") {
            start()
        } elseif fallback then $comment("retry") {
            retry()
        } else $comment("stop") {
            stop()
        }
        for i = 1, 10 do $comment("loop") {
            print(i)
        }
        while active do $comment("spin") {
            tick()
        }
        repeat $comment("attempt") {
            x = x - 1
            if x == 5 then {
                goto done
            }
        } until x == 0 $comment("finished")
        ::done::
    })
    .unwrap();

    let file = FileSpec::builder_with("syntax.lua", Lua::new())
        .add_code(block)
        .build()
        .unwrap();
    let wide = file.render(80).unwrap();
    assert!(
        wide.contains("local or_table = cfg or { host = \"localhost\" }\n"),
        "{wide}"
    );
    assert!(
        wide.contains("local and_table = cond and { a = 1 } or { b = 2 }\n"),
        "{wide}"
    );

    let rendered = file.render(40).unwrap();

    assert!(
        rendered.contains("local greeting = \"Hello, \" .. world .. \"!\"\n"),
        "{rendered}"
    );
    assert!(rendered.contains("local neq = x ~= 0\n"), "{rendered}");
    assert!(rendered.contains("local bxor = a ~ b\n"), "{rendered}");
    assert!(
        rendered.contains("local bxor_grouped = (a + b) ~ c\n"),
        "{rendered}"
    );
    assert!(rendered.contains("local bnot = ~x\n"), "{rendered}");
    assert!(
        rendered.contains("local double_tilde = a ~ ~b\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("local floor_div = a // b\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("local very_long_quotient = total_items // page_size_limit\n"),
        "RHS containing $L must not wrap after `=`:\n{rendered}"
    );
    assert!(
        rendered.contains("local neg = a and -(b + c)\n"),
        "{rendered}"
    );
    assert!(rendered.contains("local neg_or = a or -1\n"), "{rendered}");
    assert!(rendered.contains("local neg_not = not -x\n"), "{rendered}");
    assert!(
        rendered.contains("local kw_not = not (a and b)\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("local kw_and = a and (b or c)\n"),
        "{rendered}"
    );
    assert!(rendered.contains("local kw_or = a or (b)\n"), "{rendered}");
    assert!(
        rendered.contains("local kw_not_tbl = not ({ a = 1 })\n"),
        "{rendered}"
    );
    assert!(rendered.contains("local c_len = a .. #b\n"), "{rendered}");
    assert!(rendered.contains("local c_neg = a .. -1\n"), "{rendered}");
    assert!(rendered.contains("local c_bnot = a .. ~b\n"), "{rendered}");
    assert!(rendered.contains("local x_bnot = a ~ ~b\n"), "{rendered}");
    assert!(rendered.contains("local x_neg = a ~ -b\n"), "{rendered}");
    assert!(rendered.contains("local x_len = a ~ #b\n"), "{rendered}");
    assert!(
        rendered.contains("local vararg_or = ... or 1\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("local vararg_concat = ... .. \"!\"\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("local vararg_sub = ... - 1\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("local vararg_mul = ... * 2\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("local vararg_band = ... & 1\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("local vararg_add = ... + 1\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("local vararg_xor = ... ~ 1\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("local vararg_eq = ... == nil\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("local len_table = #{ 1, 2, 3 }\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("local len_sub = #{ 1, 2 } - 1\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("local or_table = cfg or {\n  host = \"localhost\",\n}\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("local and_table = cond and {\n  a = 1,\n} or { b = 2 }\n"),
        "{rendered}"
    );
    assert!(rendered.contains("foo { a = 1, b = 2 }\n"), "{rendered}");
    assert!(rendered.contains("M.foo { a = 1, b = 2 }\n"), "{rendered}");
    assert!(
        rendered.contains("obj:method { a = 1, b = 2 }\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("M.foo(x) { a = 1, b = 2 }\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "local call_for = invoke(\n  very_long_first_item,\n  very_long_second_item\n)\n"
        ),
        "call $for must forbid trailing commas even with trailing = true:\n{rendered}"
    );
    assert!(
        rendered.contains(
            "local table_for = {\n  very_long_first_item,\n  very_long_second_item,\n}\n"
        ),
        "table $for must emit IfBroken trailing comma:\n{rendered}"
    );
    assert!(rendered.contains("local empty_for = {}\n"), "{rendered}");
    assert!(rendered.contains("if ready then -- enter\n"), "{rendered}");
    assert!(!rendered.contains("then then"), "{rendered}");
    assert!(
        rendered.contains("elseif fallback then -- retry\n"),
        "{rendered}"
    );
    assert!(rendered.contains("else -- stop\n"), "{rendered}");
    assert!(
        rendered.contains("for i = 1, 10 do -- loop\n"),
        "{rendered}"
    );
    assert!(!rendered.contains("do do"), "{rendered}");
    assert!(rendered.contains("while active do -- spin\n"), "{rendered}");
    assert!(
        rendered.contains(
            "repeat -- attempt\n  x = x - 1\n  if x == 5 then\n    goto done\n  end\nuntil x == 0 -- finished\n"
        ),
        "{rendered}"
    );
    assert!(rendered.contains("::done::\n"), "{rendered}");
}

#[test]
fn quoted_lua_inline_comments_in_calls_tables_and_headers() {
    let block = sigil_quote!(Lua {
        $comment("Module header");
        local result = compute_value(first_arg, second_arg) $comment("trailing note exceeding eighty columns total for width check");
        local config = { host = $S("localhost"), $comment("primary host") port = 8080 }
        local alt_config = { host = $S("localhost") $comment("primary host"), port = 8080 }
        local hugged = create_client({ host = $S("localhost"), $comment("primary host") port = 8080 })
        local call_a = invoke(first_arg, $comment("first") second_arg)
        local call_b = invoke(first_arg $comment("first"), second_arg)
        local call_last = invoke(first_arg, second_arg $comment("last"))
        local table_last = { first_item, second_item $comment("last") }
        local table_last_explicit = { first_item, second_item, $comment("last") }
        if ready $comment("implicit then") {
            start()
        }
        while active $comment("implicit do") {
            tick()
        }
    })
    .unwrap();

    let rendered = FileSpec::builder_with("comments.lua", Lua::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(40)
        .unwrap();

    assert!(rendered.contains("-- Module header\n"), "{rendered}");
    assert!(
        rendered.contains(
            "local result =\n  compute_value(first_arg, second_arg) -- trailing note exceeding eighty columns total for width check\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "local config = {\n  host = \"localhost\", -- primary host\n  port = 8080,\n}\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "local alt_config = {\n  host = \"localhost\", -- primary host\n  port = 8080,\n}\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("local hugged = create_client({\n  host = \"localhost\", -- primary host\n  port = 8080,\n})\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("local call_a = invoke(\n  first_arg, -- first\n  second_arg\n)\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("local call_b = invoke(\n  first_arg, -- first\n  second_arg\n)\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("local call_last = invoke(\n  first_arg,\n  second_arg -- last\n)\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("local table_last = {\n  first_item,\n  second_item, -- last\n}\n"),
        "{rendered}"
    );
    assert!(
        rendered
            .contains("local table_last_explicit = {\n  first_item,\n  second_item, -- last\n}\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("if ready then -- implicit then\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("while active do -- implicit do\n"),
        "{rendered}"
    );
}
