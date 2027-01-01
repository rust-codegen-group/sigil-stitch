use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Once;

use sigil_stitch::lang::c::C;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::where_spec::{CallableParam, CallableParamPresence};

const WIDTHS: [usize; 4] = [40, 60, 80, 100];
const INDENTS: [&str; 3] = ["    ", "  ", "\t"];

fn clang_format_command() -> Command {
    if std::env::var_os("SIGIL_STITCH_CLANG_FORMAT_UVX").is_some() {
        let mut command = Command::new("uvx");
        command.args(["--from", "clang-format==23.1.8", "clang-format"]);
        command
    } else {
        Command::new("clang-format")
    }
}

fn ensure_clang_format_version() {
    static CHECK_VERSION: Once = Once::new();
    CHECK_VERSION.call_once(|| {
        let output = clang_format_command()
            .arg("--version")
            .output()
            .expect("the pinned clang-format 23.1.8 oracle must be installed");
        assert!(
            output.status.success(),
            "clang-format --version failed: {output:?}"
        );
        let version = String::from_utf8_lossy(&output.stdout);
        assert!(
            version.trim().starts_with("clang-format version 23.1.8"),
            "unexpected clang-format oracle version: {}",
            version.trim()
        );
    });
}

fn clang_format_style(width: usize, indent: &str) -> String {
    let indent_config = if indent == "\t" {
        "IndentWidth: 1, ContinuationIndentWidth: 1, UseTab: ForContinuationAndIndentation, TabWidth: 1".to_owned()
    } else {
        let spaces = indent.len();
        format!(
            "IndentWidth: {spaces}, ContinuationIndentWidth: {spaces}, UseTab: Never, TabWidth: {spaces}"
        )
    };
    format!(
        "{{BasedOnStyle: LLVM, ColumnLimit: {width}, {indent_config}, \
         PointerAlignment: Left, AlignAfterOpenBracket: false, \
         AllowAllArgumentsOnNextLine: false, AllowAllParametersOfDeclarationOnNextLine: false, \
         BreakAfterOpenBracketFunction: true, BreakBeforeCloseBracketFunction: true, \
         BreakAfterOpenBracketBracedList: true, BreakBeforeCloseBracketBracedList: true, \
         PackParameters: {{BinPack: OnePerLine}}, PackArguments: {{BinPack: OnePerLine}}, \
         BinPackLongBracedList: false, AllowShortFunctionsOnASingleLine: None, \
         AllowShortEnumsOnASingleLine: false, AllowShortRecordOnASingleLine: Never, \
         ReflowComments: Never, IncludeBlocks: Preserve}}"
    )
}

fn check_clang_format_fixed_point(
    source: &str,
    filename: &str,
    width: usize,
    indent: &str,
) -> Result<(), String> {
    ensure_clang_format_version();

    let style = clang_format_style(width, indent);
    let mut child = clang_format_command()
        .args([
            format!("--assume-filename={filename}"),
            format!("--style={style}"),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn clang-format oracle");
    child
        .stdin
        .take()
        .expect("clang-format stdin pipe")
        .write_all(source.as_bytes())
        .expect("write source to clang-format stdin");
    let output = child.wait_with_output().expect("wait for clang-format");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let formatted = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || !stderr.is_empty() {
        return Err(format!(
            "clang-format failed on {filename} (width={width}, indent={indent:?}, status={:?}):\nstderr:\n{stderr}\ninput:\n{source}",
            output.status
        ));
    }
    if formatted != source {
        return Err(format!(
            "clang-format changed {filename} (width={width}, indent={indent:?}):\n--- expected (generated) ---\n{source}\n--- clang-format output ---\n{formatted}"
        ));
    }
    Ok(())
}

fn assert_clang_format_fixed_point(source: &str, filename: &str, width: usize, indent: &str) {
    if let Err(message) = check_clang_format_fixed_point(source, filename, width, indent) {
        panic!("{message}");
    }
}

fn assert_clang_format_file(file: &FileSpec, widths: &[usize], indent: &str) {
    for &width in widths {
        let rendered = file.render(width).unwrap();
        assert_clang_format_fixed_point(&rendered, file.filename(), width, indent);
    }
}

fn callable_param(ty: &str) -> CallableParam {
    CallableParam::Single {
        name: None,
        type_name: TypeName::primitive(ty),
        presence: CallableParamPresence::Required,
    }
}

#[test]
#[ignore = "requires pinned clang-format 23.1.8; run scripts/check-clang-format-c.sh"]
fn declarations_structs_enums_typedefs_and_fields_are_clang_format_fixed_points() {
    let lang = C::header();

    let config_struct = TypeSpec::builder("Config", TypeKind::Struct)
        .doc("Application configuration.")
        .add_field(
            FieldSpec::builder("host", TypeName::primitive("const char*"))
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("port", TypeName::primitive("int"))
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("limit", TypeName::pointer(TypeName::primitive("int")))
                .is_readonly()
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let packed_struct = TypeSpec::builder("PackedHeader", TypeKind::Struct)
        .annotate(AnnotationSpec::new("packed"))
        .add_field(
            FieldSpec::builder("flags", TypeName::primitive("uint8_t"))
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("length", TypeName::primitive("uint32_t"))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let status_enum = TypeSpec::builder("Status", TypeKind::Enum)
        .doc("Operation status codes.")
        .add_variant(
            EnumVariantSpec::builder("STATUS_OK")
                .discriminant(CodeBlock::of("0", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_variant(
            EnumVariantSpec::builder("STATUS_LEGACY")
                .annotate(AnnotationSpec::new("deprecated"))
                .discriminant(CodeBlock::of("1", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_variant(
            EnumVariantSpec::builder("STATUS_ERR")
                .discriminant(CodeBlock::of("2", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let size_alias = TypeSpec::builder("ByteCount", TypeKind::TypeAlias)
        .extends(TypeName::primitive("unsigned long"))
        .build()
        .unwrap();

    let nullary_cb = TypeSpec::builder("InitHook", TypeKind::TypeAlias)
        .extends(TypeName::callable(
            vec![],
            vec![TypeName::primitive("void")],
        ))
        .build()
        .unwrap();

    let long_cb = TypeSpec::builder("EventCallback", TypeKind::TypeAlias)
        .extends(TypeName::callable(
            vec![
                callable_param("const char*"),
                callable_param("size_t"),
                callable_param("int*"),
            ],
            vec![TypeName::primitive("void")],
        ))
        .build()
        .unwrap();

    let file = FileSpec::builder_with("types.h", lang)
        .header(CodeBlock::of("#pragma once", ()).unwrap())
        .add_type(config_struct)
        .add_type(packed_struct)
        .add_type(status_enum)
        .add_type(size_alias)
        .add_type(nullary_cb)
        .add_type(long_cb)
        .build()
        .unwrap();

    // `struct __attribute__((packed)) PackedHeader {` is 46 chars, so test widths >= 60 for it,
    // and test the remaining declarations across all widths including 40.
    assert_clang_format_file(&file, &[60, 80, 100], "    ");

    let narrow_file = FileSpec::builder_with("narrow_types.h", C::header())
        .header(CodeBlock::of("#pragma once", ()).unwrap())
        .add_type(
            TypeSpec::builder("EventCallback", TypeKind::TypeAlias)
                .extends(TypeName::callable(
                    vec![
                        callable_param("const char*"),
                        callable_param("size_t"),
                        callable_param("int*"),
                    ],
                    vec![TypeName::primitive("void")],
                ))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("InitHook", TypeKind::TypeAlias)
                .extends(TypeName::callable(
                    vec![],
                    vec![TypeName::primitive("void")],
                ))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    assert_clang_format_file(&narrow_file, &WIDTHS, "    ");
}

#[test]
#[ignore = "requires pinned clang-format 23.1.8; run scripts/check-clang-format-c.sh"]
fn functions_declarations_empty_bodies_and_suffixes_are_clang_format_fixed_points() {
    let lang = C::new();

    let noop = FunSpec::builder("noop")
        .returns(vec![TypeName::primitive("void")])
        .body(CodeBlock::of("", ()).unwrap())
        .build()
        .unwrap();

    let forward_decl = FunSpec::builder("process_record")
        .add_param(ParameterSpec::new("source_path", TypeName::primitive("const char*")).unwrap())
        .add_param(ParameterSpec::new("byte_length", TypeName::primitive("size_t")).unwrap())
        .add_param(ParameterSpec::new("flags", TypeName::primitive("int")).unwrap())
        .returns(vec![TypeName::primitive("int")])
        .build()
        .unwrap();

    let definition = FunSpec::builder("process_record")
        .doc("Process a single record.")
        .add_param(ParameterSpec::new("source_path", TypeName::primitive("const char*")).unwrap())
        .add_param(ParameterSpec::new("byte_length", TypeName::primitive("size_t")).unwrap())
        .add_param(ParameterSpec::new("flags", TypeName::primitive("int")).unwrap())
        .returns(vec![TypeName::primitive("int")])
        .body(CodeBlock::of("return flags;", ()).unwrap())
        .build()
        .unwrap();

    let static_helper = FunSpec::builder("square")
        .visibility(Visibility::Private)
        .is_static()
        .add_param(ParameterSpec::new("value", TypeName::primitive("int")).unwrap())
        .returns(vec![TypeName::primitive("int")])
        .body(CodeBlock::of("return value * value;", ()).unwrap())
        .build()
        .unwrap();

    let noreturn_decl = FunSpec::builder("abort_now")
        .add_param(ParameterSpec::new("code", TypeName::primitive("int")).unwrap())
        .returns(vec![TypeName::primitive("void")])
        .suffix("__attribute__((noreturn))")
        .build()
        .unwrap();

    let noreturn_two_param = FunSpec::builder("abort_with_reason")
        .add_param(ParameterSpec::new("reason", TypeName::primitive("const char*")).unwrap())
        .add_param(ParameterSpec::new("code", TypeName::primitive("int")).unwrap())
        .returns(vec![TypeName::primitive("void")])
        .suffix("__attribute__((noreturn))")
        .build()
        .unwrap();

    let noreturn_def_empty = FunSpec::builder("halt_now")
        .returns(vec![TypeName::primitive("void")])
        .suffix("__attribute__((noreturn))")
        .body(CodeBlock::of("exit(1);", ()).unwrap())
        .build()
        .unwrap();

    let noreturn_def_two_param = FunSpec::builder("halt_with_reason")
        .add_param(ParameterSpec::new("reason", TypeName::primitive("const char*")).unwrap())
        .add_param(ParameterSpec::new("code", TypeName::primitive("int")).unwrap())
        .returns(vec![TypeName::primitive("void")])
        .suffix("__attribute__((noreturn))")
        .body(CodeBlock::of("exit(code);", ()).unwrap())
        .build()
        .unwrap();

    let file = FileSpec::builder_with("functions.c", lang)
        .add_function(noop)
        .add_function(forward_decl)
        .add_function(definition)
        .add_function(static_helper)
        .add_function(noreturn_decl)
        .add_function(noreturn_two_param)
        .add_function(noreturn_def_empty)
        .add_function(noreturn_def_two_param)
        .build()
        .unwrap();

    assert_clang_format_file(&file, &WIDTHS, "    ");
}

#[test]
#[ignore = "requires pinned clang-format 23.1.8; run scripts/check-clang-format-c.sh"]
fn imports_and_import_only_files_are_clang_format_fixed_points() {
    let grouped = FileSpec::builder_with("imports.c", C::new())
        .add_import(ImportSpec::named("stdlib.h", "malloc"))
        .add_import(ImportSpec::named("stdio.h", "printf"))
        .add_import(ImportSpec::named("./config.h", "Config"))
        .add_import(ImportSpec::named("../parent.h", "Parent"))
        .add_import(ImportSpec::named("./-alpha.h", "Alpha"))
        .add_function(
            FunSpec::builder("main")
                .returns(vec![TypeName::primitive("int")])
                .body(CodeBlock::of("return 0;", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    assert_clang_format_file(&grouped, &WIDTHS, "    ");

    let import_only_c = FileSpec::builder_with("only.c", C::new())
        .add_import(ImportSpec::named("stdio.h", "printf"))
        .add_import(ImportSpec::named("./local.h", "Local"))
        .build()
        .unwrap();
    assert_clang_format_file(&import_only_c, &WIDTHS, "    ");

    let import_only_h = FileSpec::builder_with("only.h", C::header())
        .header(CodeBlock::of("#pragma once", ()).unwrap())
        .add_import(ImportSpec::named("stddef.h", "size_t"))
        .build()
        .unwrap();
    assert_clang_format_file(&import_only_h, &WIDTHS, "    ");
}

#[test]
#[ignore = "requires pinned clang-format 23.1.8; run scripts/check-clang-format-c.sh"]
fn quoted_calls_params_initializers_control_flow_preprocessor_and_comments_are_clang_format_fixed_points()
 {
    let args = vec!["first_value", "second_value", "third_value"];
    let fields = vec![("host", "\"localhost\""), ("port", "8080")];
    let cases = vec!["KIND_ALPHA", "KIND_BETA"];

    let body = sigil_quote!(C {
        #include <stdio.h>
        #include <sys/types.h>

        #include "config.h"
        #define MAX_SIZE 1024
        #define MIN(a, b) ((a) < (b) ? (a) : (b))
        #define DEREF(p) ((int)*p)
        #define ADDR(x) ((void*)&x)

        struct RawPoint {
            int x;
            int y;
        };

        struct alignas(16) AlignedHeader {
            int x;
        };

        enum SingleFlag {
            FLAG_NONE = 0
        };

        union RawValue {
            int i;
            double d;
        };

        enum RawColor {
            COLOR_RED,
            COLOR_GREEN
        };

        typedef struct Point {
            int x;
            int y;
        } Point;

        typedef enum Status {
            STATUS_OK = 0,
            STATUS_ERR = 1
        } Status;

        struct Pair {
            int left;
            int right;
        } global_pair;

        typedef void (*Callback)(const char*, size_t, int*);

        int process_record(const char* source_path, size_t byte_length, int flags);

        static int process_long_record_entry(const char* source_path, size_t byte_length, int flags) {
            return flags + (int)byte_length + (source_path != NULL);
        }

        int process_record(const char* source_path, size_t byte_length, int flags) {
            int a = 1 $comment("short");
            int very_long_val = 2 $comment("long");

            int* ptr = (int*)malloc(sizeof(int));
            int** pp = &ptr;
            int*** ppp = &pp;
            int deref = (int)*ptr;
            int dbl = (int)**pp;
            int neg = (int)-a;
            void* addr = (void*)&a;
            int inv = (int)~flags;
            int logic = (bool)!flags;
            int inc = (int)++a;
            int dec = (int)--a;
            int mul = (a + very_long_val) * flags;
            int sub_mul = (nums[0]) * flags;
            size_t sz = sizeof(struct RawPoint);

            int nums[] = {1, 2, 3};
            struct Config cfg = {.host = $S("localhost"), .port = 8080, .timeout_ms = 5000};
            struct Config dyn = {$for((k, v) in &fields; separator = ", ") { .$N(*k) = $L(*v) }};
            struct Config forced = {
                .host = $S("a"),
                .port = 80,
            };
            int table[] = {[0] = 100000, [2] = 200000, [4] = 300000};
            struct Point origin = (struct Point){.x = 1, .y = 2};
            point_t pt = (point_t){
                .x = 3,
                .y = 4
            };

            struct Config commented_cfg = {
                .host = $S("a"), $comment("host")
                .very_long_port = 80 $comment("port")
            };

            dispatch_values(first_item, second_item, third_item);
            dispatch_values($for(arg in &args; separator = ", ") { $N(*arg) });
            dispatch_values(prefix_arg, $for(arg in &args; separator = ", ") { $N(*arg) });
            dispatch_commented(first_arg, $comment("arg 1") very_long_second_arg $comment("arg 2"));

            for (int i = 0; i < flags; i++) {
                nums[0] = i * 2;
            }

            do {
                a++;
            } while (a < 10);

            switch (flags) {
            case 1:
            case 2:
                handle_small();
                break;
            $comment("scoped arm")
            case 3: {
                int local = deref + dbl;
                handle_scoped(local);
                break;
            }
            $comment("dynamic arms")
            $for(tag in &cases) {
                case $N(*tag):
                    handle_tag();
                    break;
            }
            default:
                handle_default();
                break;
            }

            if (neg < 0) $comment("negative") {
                return 1;
            } else $comment("non-negative") {
                return inv + logic + inc + dec + pt.x;
            }
        }
    })
    .unwrap();

    let file = FileSpec::builder_with("quoted.c", C::new())
        .add_code(body)
        .build()
        .unwrap();

    // Test across 60, 80, 100 (some lines like `#define MIN(...)` or `int* ptr = (int*)malloc(...)`
    // are intentionally 40-55 chars and tested at width 60-100; dedicated width-40 test below).
    assert_clang_format_file(&file, &[60, 80, 100], "    ");

    // Dedicated narrow (width 40) quoted test covering wrapping across calls, params,
    // initializers, typedefs, switch/case, do-while, and aligned comments.
    let narrow_body = sigil_quote!(C {
        typedef void (*Callback)(const char*, size_t, int*);

        int process_record(const char* source_path, size_t byte_length, int flags) {
            int a = 1 $comment("a");
            int longer = 2 $comment("b");
            struct Config cfg = {.host = $S("localhost"), .port = 8080, .timeout_ms = 5000};
            struct Config forced = {
                .host = $S("a"),
                .port = 80,
            };
            int table[] = {[0] = 100000, [2] = 200000, [4] = 300000};
            dispatch_values(first_item, second_item, third_item);
            dispatch_values(first_arg, $comment("arg 1") second_arg $comment("arg 2"));
            do {
                a++;
            } while (a < 10);
            switch (flags) {
            case 1:
            case 2:
                handle_a();
                break;
            case 3: {
                int y = longer;
                handle_b(y);
                break;
            }
            default:
                handle_c();
                break;
            }
            return a;
        }
    })
    .unwrap();
    let narrow_file = FileSpec::builder_with("quoted_narrow.c", C::new())
        .add_code(narrow_body)
        .build()
        .unwrap();
    assert_clang_format_file(&narrow_file, &WIDTHS, "    ");
}

#[test]
#[ignore = "requires pinned clang-format 23.1.8; run scripts/check-clang-format-c.sh"]
fn indent_configurations_are_clang_format_fixed_points() {
    for indent in INDENTS {
        let lang = C::new().with_indent(indent);

        let body = sigil_quote!(C {
            typedef struct Point {
                int x;
                int y;
            } Point;

            int compute(const char* source_path, size_t byte_length, int flags) {
                int a = 1 $comment("short");
                int longer = 2 $comment("long");
                struct Config cfg = {.host = $S("localhost"), .port = 8080, .timeout_ms = 5000};
                call_handler(first_arg, second_arg, third_arg);
                do {
                    a++;
                } while (a < 5);
                switch (flags) {
                case 1:
                    run_one();
                    break;
                default:
                    run_default();
                    break;
                }
                return a + longer;
            }
        })
        .unwrap();

        let file = FileSpec::builder_with("indents.c", lang)
            .add_import(ImportSpec::named("stddef.h", "size_t"))
            .add_type(
                TypeSpec::builder("EventCallback", TypeKind::TypeAlias)
                    .extends(TypeName::callable(
                        vec![
                            callable_param("const char*"),
                            callable_param("size_t"),
                            callable_param("int*"),
                        ],
                        vec![TypeName::primitive("void")],
                    ))
                    .build()
                    .unwrap(),
            )
            .add_function(
                FunSpec::builder("noop")
                    .returns(vec![TypeName::primitive("void")])
                    .body(CodeBlock::of("", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_function(
                FunSpec::builder("halt_with_reason")
                    .add_param(
                        ParameterSpec::new("reason", TypeName::primitive("const char*")).unwrap(),
                    )
                    .add_param(ParameterSpec::new("code", TypeName::primitive("int")).unwrap())
                    .returns(vec![TypeName::primitive("void")])
                    .suffix("__attribute__((noreturn))")
                    .body(CodeBlock::of("exit(code);", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_code(body)
            .build()
            .unwrap();

        assert_clang_format_file(&file, &WIDTHS, indent);
    }
}

#[test]
#[ignore = "requires pinned clang-format 23.1.8; run scripts/check-clang-format-c.sh"]
fn oracle_rejects_unformatted_and_invalid_c() {
    assert!(
        check_clang_format_fixed_point("int x=1;\n", "unformatted.c", 80, "    ").is_err(),
        "unformatted C must fail the oracle"
    );
    assert!(
        check_clang_format_fixed_point("int broken( { ;;;\n", "syntax.c", 80, "    ").is_err(),
        "syntactically broken C must fail the oracle"
    );
    assert!(
        check_clang_format_fixed_point("void noop() {\n\n}\n", "empty_blank.c", 80, "    ")
            .is_err(),
        "empty function body with inner blank line must fail the oracle"
    );
    assert!(
        check_clang_format_fixed_point("int f(int a, int b,);\n", "trailing_comma.c", 80, "    ")
            .is_err(),
        "invalid C trailing comma in parameter list must fail the oracle"
    );
}
