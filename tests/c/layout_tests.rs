use sigil_stitch::lang::c::C;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::where_spec::{CallableParam, CallableParamPresence};

fn render_c(block: CodeBlock, width: usize) -> String {
    FileSpec::builder_with("test.c", C::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(width)
        .unwrap()
}

fn callable_param(ty: &str) -> CallableParam {
    CallableParam::Single {
        name: None,
        type_name: TypeName::primitive(ty),
        presence: CallableParamPresence::Required,
    }
}

#[test]
fn c_function_parameters_wrap_one_per_line_with_coupled_tail() {
    let decl = FunSpec::builder("process_record")
        .add_param(ParameterSpec::new("source_path", TypeName::primitive("const char*")).unwrap())
        .add_param(ParameterSpec::new("byte_length", TypeName::primitive("size_t")).unwrap())
        .add_param(ParameterSpec::new("flags", TypeName::primitive("int")).unwrap())
        .returns(vec![TypeName::primitive("int")])
        .build()
        .unwrap();

    let defn = FunSpec::builder("process_record")
        .add_param(ParameterSpec::new("source_path", TypeName::primitive("const char*")).unwrap())
        .add_param(ParameterSpec::new("byte_length", TypeName::primitive("size_t")).unwrap())
        .add_param(ParameterSpec::new("flags", TypeName::primitive("int")).unwrap())
        .returns(vec![TypeName::primitive("int")])
        .body(CodeBlock::of("return flags;", ()).unwrap())
        .build()
        .unwrap();

    let file = FileSpec::builder_with("api.c", C::new())
        .add_function(decl)
        .add_function(defn)
        .build()
        .unwrap();

    assert_eq!(
        file.render(100).unwrap(),
        concat!(
            "int process_record(const char* source_path, size_t byte_length, int flags);\n",
            "\n",
            "int process_record(const char* source_path, size_t byte_length, int flags) {\n",
            "    return flags;\n",
            "}\n",
        )
    );

    assert_eq!(
        file.render(40).unwrap(),
        concat!(
            "int process_record(\n",
            "    const char* source_path,\n",
            "    size_t byte_length,\n",
            "    int flags\n",
            ");\n",
            "\n",
            "int process_record(\n",
            "    const char* source_path,\n",
            "    size_t byte_length,\n",
            "    int flags\n",
            ") {\n",
            "    return flags;\n",
            "}\n",
        )
    );
}

#[test]
fn c_empty_function_body_omits_inner_blank_line() {
    let fun = FunSpec::builder("noop")
        .returns(vec![TypeName::primitive("void")])
        .body(CodeBlock::of("", ()).unwrap())
        .build()
        .unwrap();
    let rendered = FileSpec::builder_with("noop.c", C::new())
        .add_function(fun)
        .build()
        .unwrap()
        .render(80)
        .unwrap();
    assert_eq!(rendered, "void noop() {\n}\n");
}

#[test]
fn c_function_pointer_typedef_wraps_and_preserves_void_prototype() {
    let nullary = TypeSpec::builder("InitHook", TypeKind::TypeAlias)
        .extends(TypeName::callable(
            vec![],
            vec![TypeName::primitive("void")],
        ))
        .build()
        .unwrap();
    let callback = TypeSpec::builder("Callback", TypeKind::TypeAlias)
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

    let file = FileSpec::builder_with("cb.h", C::header())
        .add_type(nullary)
        .add_type(callback)
        .build()
        .unwrap();

    assert_eq!(
        file.render(80).unwrap(),
        "typedef void (*InitHook)(void);\n\ntypedef void (*Callback)(const char*, size_t, int*);\n"
    );
    assert_eq!(
        file.render(40).unwrap(),
        concat!(
            "typedef void (*InitHook)(void);\n",
            "\n",
            "typedef void (*Callback)(\n",
            "    const char*,\n",
            "    size_t,\n",
            "    int*\n",
            ");\n",
        )
    );
}

#[test]
fn c_import_only_file_has_single_trailing_newline_and_sorts_local_headers() {
    let file = FileSpec::builder_with("imports.c", C::new())
        .add_import(ImportSpec::named("stdlib.h", "malloc"))
        .add_import(ImportSpec::named("stdio.h", "printf"))
        .add_import(ImportSpec::named("./config.h", "Config"))
        .add_import(ImportSpec::named("../parent.h", "Parent"))
        .add_import(ImportSpec::named("./-alpha.h", "Alpha"))
        .build()
        .unwrap();

    assert_eq!(
        file.render(80).unwrap(),
        concat!(
            "#include <stdio.h>\n",
            "#include <stdlib.h>\n",
            "\n",
            "#include \"-alpha.h\"\n",
            "#include \"../parent.h\"\n",
            "#include \"config.h\"\n",
        )
    );
}

#[test]
fn c_quote_calls_and_params_wrap_without_trailing_commas() {
    let args = vec!["first_value", "second_value", "third_value"];
    let block = sigil_quote!(C {
        int compute(const char* first_param, size_t second_param, int third_param) {
            dispatch(first_item, second_item, third_item);
            dispatch($for(arg in &args; separator = ", ", trailing = true) { $N(*arg) });
            dispatch(prefix_arg, $for(arg in &args; separator = ", ") { $N(*arg) });
            return 0;
        }
    })
    .unwrap();

    assert_eq!(
        render_c(block.clone(), 100),
        concat!(
            "int compute(const char* first_param, size_t second_param, int third_param) {\n",
            "    dispatch(first_item, second_item, third_item);\n",
            "    dispatch(first_value, second_value, third_value);\n",
            "    dispatch(prefix_arg, first_value, second_value, third_value);\n",
            "    return 0;\n",
            "}\n",
        )
    );

    assert_eq!(
        render_c(block, 40),
        concat!(
            "int compute(\n",
            "    const char* first_param,\n",
            "    size_t second_param,\n",
            "    int third_param\n",
            ") {\n",
            "    dispatch(\n",
            "        first_item,\n",
            "        second_item,\n",
            "        third_item\n",
            "    );\n",
            "    dispatch(\n",
            "        first_value,\n",
            "        second_value,\n",
            "        third_value\n",
            "    );\n",
            "    dispatch(\n",
            "        prefix_arg,\n",
            "        first_value,\n",
            "        second_value,\n",
            "        third_value\n",
            "    );\n",
            "    return 0;\n",
            "}\n",
        )
    );
}

#[test]
fn c_quote_braced_initializers_designated_fields_and_compound_literals() {
    let block = sigil_quote!(C {
        int nums[] = {1, 2, 3};
        struct Config cfg = {.host = $S("localhost"), .port = 8080, .timeout_ms = 5000};
        struct Config forced = {.host = $S("a"), .port = 80,};
        int table[] = {[0] = 100000, [2] = 200000, [4] = 300000};
        struct Point p = (struct Point){.x = 1, .y = 2};
        p = (struct Point){
            .x = 100,
            .y = 200
        };
        return (struct Point){
            .x = 300,
            .y = 400
        };
    })
    .unwrap();

    assert_eq!(
        render_c(block.clone(), 100),
        concat!(
            "int nums[] = {1, 2, 3};\n",
            "struct Config cfg = {.host = \"localhost\", .port = 8080, .timeout_ms = 5000};\n",
            "struct Config forced = {\n",
            "    .host = \"a\",\n",
            "    .port = 80,\n",
            "};\n",
            "int table[] = {[0] = 100000, [2] = 200000, [4] = 300000};\n",
            "struct Point p = (struct Point){.x = 1, .y = 2};\n",
            "p = (struct Point){.x = 100, .y = 200};\n",
            "return (struct Point){.x = 300, .y = 400};\n",
        )
    );

    assert_eq!(
        render_c(block, 36),
        concat!(
            "int nums[] = {1, 2, 3};\n",
            "struct Config cfg = {\n",
            "    .host = \"localhost\",\n",
            "    .port = 8080,\n",
            "    .timeout_ms = 5000\n",
            "};\n",
            "struct Config forced = {\n",
            "    .host = \"a\",\n",
            "    .port = 80,\n",
            "};\n",
            "int table[] = {\n",
            "    [0] = 100000,\n",
            "    [2] = 200000,\n",
            "    [4] = 300000\n",
            "};\n",
            "struct Point p = (struct Point){\n",
            "    .x = 1,\n",
            "    .y = 2\n",
            "};\n",
            "p = (struct Point){\n",
            "    .x = 100,\n",
            "    .y = 200\n",
            "};\n",
            "return (struct Point){\n",
            "    .x = 300,\n",
            "    .y = 400\n",
            "};\n",
        )
    );
}

#[test]
fn c_quote_preprocessor_keeps_include_angles_tight_and_never_wraps_macros() {
    let block = sigil_quote!(C {
        #include <stdio.h>
        #include <sys/types.h>
        #include "config.h"
        #define MAX_SIZE 1024
        #define MIN(a, b) ((a) < (b) ? (a) : (b))
        #define LOG(fmt, ...) printf(fmt, __VA_ARGS__)
        #ifdef DEBUG
        int ok = a < b && c > d;
        #endif
    })
    .unwrap();

    // Even at narrow width 20, preprocessor directives never insert bare newlines.
    assert_eq!(
        render_c(block, 20),
        concat!(
            "#include <stdio.h>\n",
            "#include <sys/types.h>\n",
            "#include \"config.h\"\n",
            "#define MAX_SIZE 1024\n",
            "#define MIN(a, b) ((a) < (b) ? (a) : (b))\n",
            "#define LOG(fmt, ...) printf(fmt, __VA_ARGS__)\n",
            "#ifdef DEBUG\n",
            "int ok = a < b && c > d;\n",
            "#endif\n",
        )
    );
}

#[test]
fn c_quote_pointers_casts_and_binary_operators() {
    let ty = TypeName::primitive("Config");
    let block = sigil_quote!(C {
        $T(ty)* cfg = NULL;
        const char* msg = "hi";
        int** pp = NULL;
        int*** ppp = NULL;
        int a = (int)*ptr;
        int aa = (int)**pp;
        int b = (int)-x;
        void* c = (void*)&x;
        int d = (int)+x;
        int e = (int)~bits;
        int f = (bool)!flag;
        int* arr = (int*)malloc(n * sizeof(int));
        int prod = (a + b) * c;
        int bin = a * b;
        int printf(const char* fmt, ...);
    })
    .unwrap();

    assert_eq!(
        render_c(block, 100),
        concat!(
            "Config* cfg = NULL;\n",
            "const char* msg = \"hi\";\n",
            "int** pp = NULL;\n",
            "int*** ppp = NULL;\n",
            "int a = (int)*ptr;\n",
            "int aa = (int)**pp;\n",
            "int b = (int)-x;\n",
            "void* c = (void*)&x;\n",
            "int d = (int)+x;\n",
            "int e = (int)~bits;\n",
            "int f = (bool)!flag;\n",
            "int* arr = (int*)malloc(n * sizeof(int));\n",
            "int prod = (a + b) * c;\n",
            "int bin = a * b;\n",
            "int printf(const char* fmt, ...);\n",
        )
    );
}

#[test]
fn c_quote_semicolon_blocks_typedef_structs_do_while_and_switch_case() {
    let tags = vec!["TAG_ONE", "TAG_TWO"];
    let include_extra = true;
    let block = sigil_quote!(C {
        struct S {
            int x;
        };

        union U {
            int i;
            double d;
        };

        enum E {
            A,
            B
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
        } pair;

        void run(int x) {
            do {
                x++;
            } while (x < 10);

            switch (x) {
            case 1:
            case 2:
                first();
                break;
            $comment("scoped")
            case 3: {
                int y = 1;
                second(y);
                break;
            }
            $for(tag in &tags) {
                case $N(*tag):
                    handle_tag();
                    break;
            }
            $if(include_extra) {
                case 9:
                    handle_nine();
                    break;
            }
            default:
                fallback();
                break;
            }
        }
    })
    .unwrap();

    assert_eq!(
        render_c(block, 80),
        concat!(
            "struct S {\n",
            "    int x;\n",
            "};\n",
            "\n",
            "union U {\n",
            "    int i;\n",
            "    double d;\n",
            "};\n",
            "\n",
            "enum E {\n",
            "    A,\n",
            "    B\n",
            "};\n",
            "\n",
            "typedef struct Point {\n",
            "    int x;\n",
            "    int y;\n",
            "} Point;\n",
            "\n",
            "typedef enum Status {\n",
            "    STATUS_OK = 0,\n",
            "    STATUS_ERR = 1\n",
            "} Status;\n",
            "\n",
            "struct Pair {\n",
            "    int left;\n",
            "    int right;\n",
            "} pair;\n",
            "\n",
            "void run(int x) {\n",
            "    do {\n",
            "        x++;\n",
            "    } while (x < 10);\n",
            "\n",
            "    switch (x) {\n",
            "    case 1:\n",
            "    case 2:\n",
            "        first();\n",
            "        break;\n",
            "    // scoped\n",
            "    case 3: {\n",
            "        int y = 1;\n",
            "        second(y);\n",
            "        break;\n",
            "    }\n",
            "    case TAG_ONE:\n",
            "        handle_tag();\n",
            "        break;\n",
            "    case TAG_TWO:\n",
            "        handle_tag();\n",
            "        break;\n",
            "    case 9:\n",
            "        handle_nine();\n",
            "        break;\n",
            "    default:\n",
            "        fallback();\n",
            "        break;\n",
            "    }\n",
            "}\n",
        )
    );
}

#[test]
fn c_quote_inline_comments_align_across_statements_calls_initializers_and_params() {
    let block = sigil_quote!(C {
        int f(int a, $comment("first") int very_long_b $comment("second")) {
            int x = 1 $comment("short");
            int very_long = 2 $comment("long");
            call(first_arg, $comment("arg 1") very_long_second_arg $comment("arg 2"));
            struct Config c = {
                .host = $S("a"), $comment("host")
                .very_long_port = 80 $comment("port")
            };
            return x + very_long;
        }
    })
    .unwrap();

    assert_eq!(
        render_c(block, 80),
        concat!(
            "int f(\n",
            "    int a,          // first\n",
            "    int very_long_b // second\n",
            ") {\n",
            "    int x = 1;         // short\n",
            "    int very_long = 2; // long\n",
            "    call(\n",
            "        first_arg,           // arg 1\n",
            "        very_long_second_arg // arg 2\n",
            "    );\n",
            "    struct Config c = {\n",
            "        .host = \"a\",         // host\n",
            "        .very_long_port = 80 // port\n",
            "    };\n",
            "    return x + very_long;\n",
            "}\n",
        )
    );
}

#[test]
fn c_quote_supports_custom_two_space_and_tab_indentation() {
    let block = sigil_quote!(C {
        int f(const char* first_param, size_t second_param) {
            int a = 1 $comment("a");
            int longer = 2 $comment("b");
            call(first_arg, second_arg, third_arg);
            return a + longer;
        }
    })
    .unwrap();

    let two_space = FileSpec::builder_with("two.c", C::new().with_indent("  "))
        .add_code(block.clone())
        .build()
        .unwrap()
        .render(35)
        .unwrap();
    assert_eq!(
        two_space,
        concat!(
            "int f(\n",
            "  const char* first_param,\n",
            "  size_t second_param\n",
            ") {\n",
            "  int a = 1;      // a\n",
            "  int longer = 2; // b\n",
            "  call(\n",
            "    first_arg,\n",
            "    second_arg,\n",
            "    third_arg\n",
            "  );\n",
            "  return a + longer;\n",
            "}\n",
        )
    );

    let tabs = FileSpec::builder_with("tabs.c", C::new().with_indent("\t"))
        .add_code(block)
        .build()
        .unwrap()
        .render(35)
        .unwrap();
    assert_eq!(
        tabs,
        concat!(
            "int f(\n",
            "\tconst char* first_param,\n",
            "\tsize_t second_param\n",
            ") {\n",
            "\tint a = 1;      // a\n",
            "\tint longer = 2; // b\n",
            "\tcall(\n",
            "\t\tfirst_arg,\n",
            "\t\tsecond_arg,\n",
            "\t\tthird_arg\n",
            "\t);\n",
            "\treturn a + longer;\n",
            "}\n",
        )
    );
}

#[test]
fn c_function_suffixes_and_multi_item_braced_initializers_match_clang_format_tiers() {
    let fun = FunSpec::builder("abort_with_reason")
        .add_param(ParameterSpec::new("reason", TypeName::primitive("const char*")).unwrap())
        .add_param(ParameterSpec::new("code", TypeName::primitive("int")).unwrap())
        .returns(vec![TypeName::primitive("void")])
        .suffix("__attribute__((noreturn))")
        .build()
        .unwrap();
    let file = FileSpec::builder_with("abort.h", C::header())
        .add_function(fun)
        .build()
        .unwrap();

    assert_eq!(
        file.render(80).unwrap(),
        "void abort_with_reason(const char* reason, int code) __attribute__((noreturn));\n"
    );
    assert_eq!(
        file.render(60).unwrap(),
        "void abort_with_reason(const char* reason, int code)\n    __attribute__((noreturn));\n"
    );
    assert_eq!(
        file.render(40).unwrap(),
        "void abort_with_reason(\n    const char* reason,\n    int code\n) __attribute__((noreturn));\n"
    );

    let init = sigil_quote!(C {
        int table[] = {[0] = 100000, [2] = 200000, [4] = 300000};
    })
    .unwrap();
    assert_eq!(
        render_c(init.clone(), 80),
        "int table[] = {[0] = 100000, [2] = 200000, [4] = 300000};\n"
    );
    assert_eq!(
        render_c(init.clone(), 50),
        "int table[] =\n    {[0] = 100000, [2] = 200000, [4] = 300000};\n"
    );
    assert_eq!(
        render_c(init, 36),
        "int table[] = {\n    [0] = 100000,\n    [2] = 200000,\n    [4] = 300000\n};\n"
    );

    // Function body that already ends with a newline does not double-emit a blank line,
    // and `do { ... } while (cond)` without `;` renders as a line without trailing `;`.
    let trailing_nl_fun = FunSpec::builder("identity")
        .add_param(ParameterSpec::new("x", TypeName::primitive("int")).unwrap())
        .returns(vec![TypeName::primitive("int")])
        .body(CodeBlock::of("return x;\n", ()).unwrap())
        .build()
        .unwrap();
    assert_eq!(
        FileSpec::builder_with("id.c", C::new())
            .add_function(trailing_nl_fun)
            .build()
            .unwrap()
            .render(80)
            .unwrap(),
        "int identity(int x) {\n    return x;\n}\n"
    );

    let do_no_semi = sigil_quote!(C {
        do {
            x++;
        } while (x < 10)
    })
    .unwrap();
    assert_eq!(
        render_c(do_no_semi, 80),
        "do {\n    x++;\n} while (x < 10)\n"
    );

    let k = "port";
    let desig_interp = sigil_quote!(C {
        struct Config cfg = {.host = $S("a"), .$N(k) = 80};
        Point p = (Point){.x = 1, .y = 2};
    })
    .unwrap();
    assert_eq!(
        render_c(desig_interp, 80),
        "struct Config cfg = {.host = \"a\", .port = 80};\nPoint p = (Point){.x = 1, .y = 2};\n"
    );
}

#[test]
fn c_nullary_callable_typedef_stays_fixed_at_narrow_width_and_suffix_respects_live_indent() {
    let nullary = TypeSpec::builder("InitHook", TypeKind::TypeAlias)
        .extends(TypeName::callable(
            vec![],
            vec![TypeName::primitive("void")],
        ))
        .build()
        .unwrap();
    let narrow_cb = FileSpec::builder_with("narrow.h", C::header())
        .add_type(nullary)
        .build()
        .unwrap()
        .render(20)
        .unwrap();
    assert_eq!(narrow_cb, "typedef void (*InitHook)(void);\n");

    // Emit function with default 4-space C, then render with 2-space and tab C
    // to verify suffix continuation indentation is never baked during lowering.
    let fun = FunSpec::builder("halt_with_reason")
        .add_param(ParameterSpec::new("reason", TypeName::primitive("const char*")).unwrap())
        .add_param(ParameterSpec::new("code", TypeName::primitive("int")).unwrap())
        .returns(vec![TypeName::primitive("void")])
        .suffix("__attribute__((noreturn))")
        .body(CodeBlock::of("exit(code);", ()).unwrap())
        .build()
        .unwrap();
    let lowered = fun.emit(&C::new(), DeclarationContext::TopLevel).unwrap();
    assert_eq!(
        lowered
            .render_standalone(&C::new().with_indent("  "), 60)
            .unwrap(),
        concat!(
            "void halt_with_reason(const char* reason, int code)\n",
            "  __attribute__((noreturn)) {\n",
            "  exit(code);\n",
            "}\n",
        )
    );
    assert_eq!(
        lowered
            .render_standalone(&C::new().with_indent("\t"), 60)
            .unwrap(),
        concat!(
            "void halt_with_reason(const char* reason, int code)\n",
            "\t__attribute__((noreturn)) {\n",
            "\texit(code);\n",
            "}\n",
        )
    );
}

#[test]
fn c_quote_casts_subscripts_preprocessor_compound_literals_enums_and_switch_edge_cases() {
    let tags = vec!["TAG_A", "TAG_B"];
    let extra = true;
    let block = sigil_quote!(C {
        #define DEREF(p) ((int)*p)
        #define ADDR(x) ((void*)&x)
        #define NEG(x) ((int)-(x))
        #define POS(x) ((int)+x)
        #define SWAP(a, b) int _t = (a); (a) = (b); (b) = _t

        struct alignas(16) Aligned {
            int x;
        };

        enum Flag {
            FLAG_NONE = 0
        };

        int edge_cases(int* arr, int* ptr, int i, int n, int mask) {
            int sub1 = (arr[0])*n;
            int sub2 = (arr[i])-1;
            int sub3 = (arr[i])+1;
            int sub4 = (arr[i])&mask;
            int sub5 = (foo(a)[0])*2;
            int sp1 = (int) *ptr;
            void* sp2 = (void*) &i;
            int sp3 = (int) -(i + n);
            int inc1 = (int)++i;
            int dec1 = (int)--i;
            int inc2 = (int) ++i;
            int dec2 = (int) --i;
            int chained = (void*)(int)*ptr;

            point_t p = (point_t){.x = 1, .y = 2};
            p = (point_t){
                .x = 10,
                .y = 20
            };

            do {
                i++;
            } while (i < 5)
            $comment("standalone next-line comment")
            i += 1;

            do {
                i++;
            } while (i < 10) $comment("same-line comment")
            $comment("following standalone comment")
            i += 2;

            switch (i) {
            case 1: return 1;
            case 2: a();
            $comment("loop arms")
            $for(tag in &tags) {
                case $N(*tag):
                    handle_tag();
                    break;
            }
            $comment("conditional arm")
            $if(extra) {
                case 9:
                    handle_nine();
                    break;
            }
            default: return 0;
            }

            return (config_t){
                .host = $S("a"),
                .port = 80
            };
        }
    })
    .unwrap();

    assert_eq!(
        render_c(block, 100),
        concat!(
            "#define DEREF(p) ((int)*p)\n",
            "#define ADDR(x) ((void*)&x)\n",
            "#define NEG(x) ((int)-(x))\n",
            "#define POS(x) ((int)+x)\n",
            "#define SWAP(a, b) int _t = (a); (a) = (b); (b) = _t\n",
            "\n",
            "struct alignas(16) Aligned {\n",
            "    int x;\n",
            "};\n",
            "\n",
            "enum Flag {\n",
            "    FLAG_NONE = 0\n",
            "};\n",
            "\n",
            "int edge_cases(int* arr, int* ptr, int i, int n, int mask) {\n",
            "    int sub1 = (arr[0]) * n;\n",
            "    int sub2 = (arr[i]) - 1;\n",
            "    int sub3 = (arr[i]) + 1;\n",
            "    int sub4 = (arr[i]) & mask;\n",
            "    int sub5 = (foo(a)[0]) * 2;\n",
            "    int sp1 = (int) *ptr;\n",
            "    void* sp2 = (void*) &i;\n",
            "    int sp3 = (int) -(i + n);\n",
            "    int inc1 = (int)++i;\n",
            "    int dec1 = (int)--i;\n",
            "    int inc2 = (int) ++i;\n",
            "    int dec2 = (int) --i;\n",
            "    int chained = (void*)(int)*ptr;\n",
            "\n",
            "    point_t p = (point_t){.x = 1, .y = 2};\n",
            "    p = (point_t){.x = 10, .y = 20};\n",
            "\n",
            "    do {\n",
            "        i++;\n",
            "    } while (i < 5)\n",
            "    // standalone next-line comment\n",
            "    i += 1;\n",
            "\n",
            "    do {\n",
            "        i++;\n",
            "    } while (i < 10) // same-line comment\n",
            "    // following standalone comment\n",
            "    i += 2;\n",
            "\n",
            "    switch (i) {\n",
            "    case 1: return 1;\n",
            "    case 2: a();\n",
            "    // loop arms\n",
            "    case TAG_A:\n",
            "        handle_tag();\n",
            "        break;\n",
            "    case TAG_B:\n",
            "        handle_tag();\n",
            "        break;\n",
            "    // conditional arm\n",
            "    case 9:\n",
            "        handle_nine();\n",
            "        break;\n",
            "    default: return 0;\n",
            "    }\n",
            "\n",
            "    return (config_t){.host = \"a\", .port = 80};\n",
            "}\n",
        )
    );
}
