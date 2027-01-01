use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Once;

use sigil_stitch::lang::lua::Lua;
use sigil_stitch::prelude::*;

const WIDTHS: [usize; 4] = [40, 60, 80, 100];

fn lua_configs() -> [(&'static str, Lua); 3] {
    [
        ("spaces2", Lua::new()),
        (
            "spaces4",
            Lua {
                indent: "    ".to_owned(),
                ..Lua::default()
            },
        ),
        (
            "tabs",
            Lua {
                indent: "\t".to_owned(),
                ..Lua::default()
            },
        ),
    ]
}

fn stylua_bin() -> String {
    std::env::var("SIGIL_STYLUA_BIN").unwrap_or_else(|_| "stylua".to_owned())
}

fn stylua_indent_args(lang: &Lua) -> (&'static str, String) {
    if lang.indent == "\t" {
        // sigil-stitch measures `"\t"` with display width 1 (`text_display_width`).
        ("Tabs", "1".to_owned())
    } else {
        ("Spaces", lang.indent.len().max(1).to_string())
    }
}

fn assert_stylua_fixed_point(source: &str, label: &str, width: usize, lang: &Lua) {
    static CHECK_VERSION: Once = Once::new();
    let bin = stylua_bin();
    CHECK_VERSION.call_once(|| {
        let output = Command::new(&bin)
            .arg("--version")
            .output()
            .expect("the pinned stylua 2.7.0 oracle must be installed");
        assert!(
            output.status.success(),
            "stylua --version failed: {output:?}"
        );
        let version = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            version.trim(),
            "stylua 2.7.0",
            "unexpected StyLua oracle version; run scripts/check-stylua-lua.sh"
        );
    });

    let (indent_type, indent_width) = stylua_indent_args(lang);
    let mut child = Command::new(&bin)
        .args([
            "--no-editorconfig",
            "--syntax",
            "Lua54",
            "--column-width",
            &width.to_string(),
            "--indent-type",
            indent_type,
            "--indent-width",
            &indent_width,
            "--quote-style",
            "AutoPreferDouble",
            "--verify",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the pinned StyLua oracle must be runnable");

    child
        .stdin
        .take()
        .expect("stdin piped")
        .write_all(source.as_bytes())
        .expect("write Lua source to stylua stdin");

    let output = child.wait_with_output().expect("wait on stylua");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stderr.is_empty(),
        "stylua failed on {label} at width {width} (indent={:?}, status={:?}):\nstderr:\n{stderr}\ninput:\n{source}",
        lang.indent,
        output.status
    );
    assert_eq!(
        stdout, source,
        "stylua changed {label} at width {width} (indent={:?}):\n--- expected (generated) ---\n{source}\n--- stylua output ---\n{stdout}",
        lang.indent
    );
}

fn assert_stylua_file(file: &FileSpec, label: &str, lang: &Lua) {
    for &width in &WIDTHS {
        let rendered = file.render(width).unwrap();
        assert_stylua_fixed_point(&rendered, label, width, lang);
    }
}

fn param(name: &str) -> ParameterSpec {
    ParameterSpec::new(name, TypeName::primitive("")).unwrap()
}

fn stmt_body(statement: &str) -> CodeBlock {
    let mut body = CodeBlock::builder();
    body.add_statement("%L", statement);
    body.build().unwrap()
}

#[test]
#[ignore = "requires stylua 2.7.0; run scripts/check-stylua-lua.sh"]
fn functions_and_imports_are_stylua_fixed_points() {
    for (style_name, lang) in lua_configs() {
        let import_only = FileSpec::builder_with("imports.lua", lang.clone())
            .add_import(ImportSpec::named("dkjson", "json"))
            .add_import(ImportSpec::named("very.long.config.path", "config"))
            .add_import(ImportSpec::named(
                "very.long.config.module.path",
                "very_long_config",
            ))
            .add_import(ImportSpec::side_effect("very.long.side.effect.module.path"))
            .build()
            .unwrap();
        assert_stylua_file(&import_only, &format!("import_only_{style_name}"), &lang);

        let greet = FunSpec::builder("greet")
            .doc("Says hello.")
            .doc("")
            .doc("Returns a greeting.")
            .add_param(param("name"))
            .body(
                sigil_quote!(Lua {
                    return "Hello, " .. name .. "!"
                })
                .unwrap(),
            )
            .build()
            .unwrap();

        let process = FunSpec::builder("process_request")
            .doc("Processes a structured Lua request.")
            .add_param(param("very_long_first_param"))
            .add_param(param("very_long_second_param"))
            .add_param(param("end"))
            .suffix("-- tail")
            .body(stmt_body("return very_long_first_param"))
            .build()
            .unwrap();

        let short_with_comment = FunSpec::builder("pair")
            .add_param(param("a"))
            .add_param(param("b"))
            .suffix("-- very long trailing comment that exceeds eighty columns in total")
            .body(stmt_body("return a, b"))
            .build()
            .unwrap();

        let mod_file = FileSpec::builder_with("module.lua", lang.clone())
            .add_import(ImportSpec::named("dkjson", "json"))
            .add_function(greet)
            .add_function(process)
            .add_function(short_with_comment)
            .build()
            .unwrap();
        assert_stylua_file(&mod_file, &format!("functions_{style_name}"), &lang);
    }
}

#[test]
#[ignore = "requires stylua 2.7.0; run scripts/check-stylua-lua.sh"]
fn quoted_lua_groups_hugging_assignments_and_loops_are_stylua_fixed_points() {
    for (style_name, lang) in lua_configs() {
        let block = sigil_quote!(Lua {
            local empty = {}
            local pair = { a = 1, b = 2 }
            local array = { 1, 2, 3 }
            local config = { host = $S("localhost"), port = 8080, debug = true }
            local cfg = { host = $S("localhost"), port = 8080 }
            local nested = { first_long_key = 1, second_long_key = { inner_alpha = 2, inner_beta = 3 } }
            local computed = { ["very_long_key_name"] = $S("value"), [expr] = 42 }
            local explicit_multiline = {
                host = $S("localhost"),
                port = 8080,
                debug = true,
            }
            local explicit_comma = { host = $S("localhost"), port = 8080, }
            local count = #{ very_long_first_item, very_long_second_item }
            create_client({})
            create_client({ host = $S("localhost") })
            create_client({ host = $S("localhost"), port = 8080 })
            create_client({ url = $S("https://very-long-api.example.com/v1/endpoint"), timeout = 5000 })
            very_long_function_name_exceeding_forty_cols({ host = $S("localhost"), port = 8080 })
            local client = create_client({ host = $S("localhost"), port = 8080 })
            local very_long_variable_name = create_client({ host = $S("localhost"), port = 8080 })
            local long_callee_res = very_long_function_name_exceeding_forty_cols({ host = $S("localhost"), port = 8080 })
            local result = compute_value(first_arg, second_arg)
            local very_long_result = compute_value(very_long_first_arg, second_arg)
            local very_long_var = build_client(very_long_first_arg, very_long_second_arg)
            local very_long_ident = some_other_value
            local very_long_flag = not very_long_condition
            local very_long_len = #very_long_table_name
            config.very_long_field_name = compute_value(first_arg)
            obj:configure(very_long_first_arg, very_long_second_arg)
            local function printf(fmt, ...) {
                local args = { ... }
                print(string.format(fmt, ...))
            }
            local function process_items(very_long_first_param, very_long_second_param, ...) {
                return very_long_first_param
            }
            function Service.build(very_long_first_param, very_long_second_param) {
                return very_long_first_param
            }
            function Service:handle_request(very_long_first_param, very_long_second_param) {
                return very_long_first_param
            }
            local callback = function(very_long_first_param, very_long_second_param) {
                return very_long_first_param
            }
        })
        .unwrap();

        let file = FileSpec::builder_with("quoted_groups.lua", lang.clone())
            .add_code(block)
            .build()
            .unwrap();
        assert_stylua_file(&file, &format!("quoted_groups_{style_name}"), &lang);
    }

    // `$for` loops across 0 / 1 / N items and all indent styles, verifying call trailing-comma cap vs table IfBroken.
    let cases: [(&str, &[&str]); 3] = [
        ("loop_empty", &[]),
        ("loop_one", &["very_long_single_argument_name"]),
        (
            "loop_many",
            &[
                "very_long_first_argument_name",
                "very_long_second_argument_name",
                "very_long_third_argument_name",
            ],
        ),
    ];
    for (style_name, lang) in lua_configs() {
        for (label, items) in cases {
            let block = sigil_quote!(Lua {
                local list = { $for(item in items; separator = ", ") { $N(*item) } }
                local map = { $for(item in items; separator = ", ") { $N(*item) = 1 } }
                local res = invoke($for(item in items; separator = ", ", trailing = true) { $N(*item) })
                local function accept($for(item in items; separator = ", ", trailing = true) { $N(*item) }) {
                    return res
                }
            })
            .unwrap();
            let file = FileSpec::builder_with("quoted_loops.lua", lang.clone())
                .add_code(block)
                .build()
                .unwrap();
            assert_stylua_file(&file, &format!("{label}_{style_name}"), &lang);
        }
    }
}

#[test]
#[ignore = "requires stylua 2.7.0; run scripts/check-stylua-lua.sh"]
fn quoted_lua_control_flow_operators_and_comments_are_stylua_fixed_points() {
    for (style_name, lang) in lua_configs() {
        let block = sigil_quote!(Lua {
            $comment("Initialize the service configuration");
            local msg = "Hello, " .. name .. "!"
            local neq = x ~= 0
            local bxor = a ~ b
            local bnot = ~x
            local fdiv = a $L("//") b
            local len = #items
            local neg = a and -(b + c)
            local neg2 = not -x
            local kw_not = not(a and b)
            local kw_and = a and(b or c)
            local kw_or = a or(b and c)
            local kw_not_tbl = not(a or { x = 1 })
            local c_len = a..#b
            local c_neg = a..-1
            local c_bnot = a..~b
            local x_bnot = a~~b
            local x_neg = a~-b
            local x_len = a~#b
            local v = ... or 1
            local v_sub = ... - 1
            local v_mul = ... * 2
            local v_band = ... & 1
            local v_add = ...+1
            local v_xor = ...~1
            local v_eq = ...==nil
            local result = compute_value(first_arg, second_arg) $comment("trailing note that is definitely longer than eighty columns total")
            local config = { host = $S("localhost"), $comment("primary host") port = 8080 }
            local alt_config = { host = $S("localhost") $comment("primary host"), port = 8080 }
            local hugged = create_client({ host = $S("localhost"), $comment("primary host") port = 8080 })
            local call_a = invoke(first_arg, $comment("first") second_arg)
            local call_b = invoke(first_arg $comment("first"), second_arg)
            local call_last = invoke(first_arg, second_arg $comment("last"))
            local tbl_last = { first_item, second_item $comment("last") }
            local tbl_last_explicit = { first_item, second_item, $comment("last") }
            if ready then $comment("enter branch") {
                start()
            } elseif(a or b) and fallback then $comment("fallback branch") {
                retry()
            } else $comment("otherwise") {
                stop()
            }
            for i = 1, 10 do $comment("counted loop") {
                print(i)
            }
            for k, v in pairs(config) do {
                print(k, v)
            }
            while active do $comment("spin") {
                tick()
            }
            repeat $comment("attempt") {
                x = x - 1
            } until(x == 0 or y == 0) and done $comment("done")
            if should_skip then {
                goto done
            }
            ::done::
        })
        .unwrap();

        let file = FileSpec::builder_with("quoted_cf_comments.lua", lang.clone())
            .add_code(block)
            .build()
            .unwrap();
        assert_stylua_file(&file, &format!("quoted_cf_comments_{style_name}"), &lang);
    }
}
