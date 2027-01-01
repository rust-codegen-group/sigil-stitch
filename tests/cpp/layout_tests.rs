use sigil_stitch::lang::cpp::Cpp;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};

fn render_cpp(block: CodeBlock, width: usize) -> String {
    FileSpec::builder_with("test.cpp", Cpp::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(width)
        .unwrap()
}

#[test]
fn cpp_template_declarations_and_empty_bodies_wrap_cleanly() {
    let class = TypeSpec::builder("MapEntry", TypeKind::Class)
        .add_generic_param(GenericParamSpec::single("FirstKey").unwrap())
        .add_generic_param(GenericParamSpec::single("SecondValue").unwrap())
        .extends(TypeName::primitive("BaseEntity"))
        .extends(TypeName::primitive("Serializable"))
        .build()
        .unwrap();
    let func = FunSpec::builder("dispatch")
        .add_generic_param(GenericParamSpec::single("FirstKey").unwrap())
        .add_generic_param(GenericParamSpec::single("SecondValue").unwrap())
        .add_param(ParameterSpec::new("first_arg", TypeName::parameter("FirstKey")).unwrap())
        .add_param(ParameterSpec::new("second_arg", TypeName::parameter("SecondValue")).unwrap())
        .returns(vec![TypeName::primitive("void")])
        .body(CodeBlock::of("", ()).unwrap())
        .build()
        .unwrap();

    let file = FileSpec::builder_with("templates.hpp", Cpp::header())
        .add_type(class)
        .add_function(func)
        .build()
        .unwrap();

    let wide = file.render(100).unwrap();
    assert_eq!(
        wide,
        concat!(
            "template <typename FirstKey, typename SecondValue>\n",
            "class MapEntry : public BaseEntity, public Serializable {\n",
            "};\n",
            "\n",
            "template <class FirstKey, class SecondValue>\n",
            "void dispatch(FirstKey first_arg, SecondValue second_arg) {\n",
            "}\n",
        )
    );

    let narrow = file.render(40).unwrap();
    assert_eq!(
        narrow,
        concat!(
            "template <\n",
            "    typename FirstKey,\n",
            "    typename SecondValue\n",
            ">\n",
            "class MapEntry :\n",
            "    public BaseEntity,\n",
            "    public Serializable {\n",
            "};\n",
            "\n",
            "template <\n",
            "    class FirstKey,\n",
            "    class SecondValue\n",
            ">\n",
            "void dispatch(\n",
            "    FirstKey first_arg,\n",
            "    SecondValue second_arg\n",
            ") {\n",
            "}\n",
        )
    );
}

#[test]
fn cpp_template_arguments_callables_and_using_aliases_wrap_structured() {
    let single_wrapped_multi = TypeName::array(TypeName::tuple(vec![
        TypeName::primitive("FirstColumn"),
        TypeName::primitive("SecondColumn"),
        TypeName::primitive("ThirdColumn"),
    ]));
    let callable = TypeName::callable(
        vec![
            CallableParam::Single {
                name: None,
                type_name: TypeName::reference(TypeName::primitive("Request")),
                presence: CallableParamPresence::Required,
            },
            CallableParam::Single {
                name: None,
                type_name: TypeName::reference(TypeName::primitive("Context")),
                presence: CallableParamPresence::Required,
            },
        ],
        vec![TypeName::primitive("Response")],
    );
    let long_callable = TypeName::callable(
        vec![
            CallableParam::Single {
                name: None,
                type_name: TypeName::reference(TypeName::primitive("VeryLongRequestType")),
                presence: CallableParamPresence::Required,
            },
            CallableParam::Single {
                name: None,
                type_name: TypeName::reference(TypeName::primitive("VeryLongContextType")),
                presence: CallableParamPresence::Required,
            },
        ],
        vec![TypeName::primitive("VeryLongResponseType")],
    );
    let empty_bundle = TypeName::application(TypeName::primitive("Bundle"), vec![]);
    let empty_tuple = TypeName::tuple(vec![]);
    let single_tuple = TypeName::tuple(vec![TypeName::primitive("int")]);
    let zero_callable = TypeName::callable(vec![], vec![]);
    let nested_pair = TypeName::array(TypeName::application(
        TypeName::primitive("Pair"),
        vec![
            TypeArgument::Single(TypeName::primitive("VeryLongFirstKeyType")),
            TypeArgument::Single(TypeName::primitive("VeryLongSecondValueType")),
        ],
    ));
    let pack_bundle = TypeName::application(
        TypeName::primitive("Bundle"),
        vec![TypeArgument::Expansion {
            pattern: TypeName::parameter("Ts"),
        }],
    );
    let pack_pairs = TypeName::application(
        TypeName::primitive("Tuple"),
        vec![TypeArgument::Expansion {
            pattern: TypeName::application(
                TypeName::primitive("Pair"),
                vec![
                    TypeArgument::Single(TypeName::parameter("As")),
                    TypeArgument::Single(TypeName::parameter("Bs")),
                ],
            ),
        }],
    );

    let file = FileSpec::builder_with("aliases.hpp", Cpp::header())
        .add_type(
            TypeSpec::builder("VeryLongAliasName", TypeKind::TypeAlias)
                .extends(TypeName::primitive("VeryLongTargetTypeName"))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Rows", TypeKind::TypeAlias)
                .extends(single_wrapped_multi)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Nested", TypeKind::TypeAlias)
                .extends(nested_pair)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Handler", TypeKind::TypeAlias)
                .extends(callable)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("LongHandler", TypeKind::TypeAlias)
                .extends(long_callable)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("VoidCallback", TypeKind::TypeAlias)
                .extends(zero_callable)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("EmptyBundle", TypeKind::TypeAlias)
                .extends(empty_bundle)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("EmptyTuple", TypeKind::TypeAlias)
                .extends(empty_tuple)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("SingleTuple", TypeKind::TypeAlias)
                .extends(single_tuple)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("PackBundle", TypeKind::TypeAlias)
                .add_generic_param(GenericParamSpec::pack("Ts").unwrap())
                .extends(pack_bundle)
                .build()
                .unwrap(),
        )
        .add_function(
            FunSpec::builder("zip_pairs")
                .add_generic_param(GenericParamSpec::pack("As").unwrap())
                .add_generic_param(GenericParamSpec::pack("Bs").unwrap())
                .returns(vec![pack_pairs])
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let medium = file.render(60).unwrap();
    assert!(
        medium.contains(
            "using Nested = std::vector<\n    Pair<VeryLongFirstKeyType, VeryLongSecondValueType>\n>;\n"
        ),
        "{medium}"
    );
    let narrow = file.render(40).unwrap();
    assert!(
        medium.contains("using VoidCallback = std::function<void()>;\n"),
        "{medium}"
    );
    assert!(
        narrow.contains("using VoidCallback =\n    std::function<void()>;\n"),
        "{narrow}"
    );
    assert!(
        narrow.contains("using SingleTuple = std::tuple<int>;\n"),
        "{narrow}"
    );
    assert!(
        narrow.contains("using VeryLongAliasName =\n    VeryLongTargetTypeName;\n"),
        "{narrow}"
    );
    assert!(
        narrow.contains(
            "using Rows = std::vector<std::tuple<\n    FirstColumn,\n    SecondColumn,\n    ThirdColumn\n>>;\n"
        ),
        "{narrow}"
    );
    assert!(
        narrow.contains(
            "using Handler = std::function<Response(\n    const Request&,\n    const Context&\n)>;\n"
        ),
        "{narrow}"
    );
    assert!(
        narrow.contains(
            "using LongHandler =\n    std::function<VeryLongResponseType(\n        const VeryLongRequestType&,\n        const VeryLongContextType&\n    )>;\n"
        ),
        "{narrow}"
    );
    assert!(
        narrow.contains("using EmptyBundle = Bundle<>;\n"),
        "{narrow}"
    );
    assert!(
        narrow.contains("using EmptyTuple = std::tuple<>;\n"),
        "{narrow}"
    );
    assert!(
        narrow.contains("template <typename... Ts>\nusing PackBundle = Bundle<Ts...>;\n"),
        "{narrow}"
    );
    assert!(
        narrow
            .contains("template <class... As, class... Bs>\nTuple<Pair<As, Bs>...> zip_pairs();\n"),
        "{narrow}"
    );
    let very_narrow = file.render(20).unwrap();
    assert!(
        very_narrow.contains(
            "template <\n    class... As,\n    class... Bs\n>\nTuple<Pair<\n    As,\n    Bs\n>...> zip_pairs();\n"
        ),
        "{very_narrow}"
    );
}

#[test]
fn cpp_constructor_initializer_lists_cascade_from_wrapped_parameters() {
    let hound = FunSpec::builder("Hound")
        .is_constructor()
        .add_param(
            ParameterSpec::new(
                "first_name",
                TypeName::reference(TypeName::primitive("std::string")),
            )
            .unwrap(),
        )
        .add_param(ParameterSpec::new("current_age", TypeName::primitive("int")).unwrap())
        .delegation(CodeBlock::of("Animal(first_name), age_(current_age)", ()).unwrap())
        .body(CodeBlock::of("", ()).unwrap())
        .build()
        .unwrap();

    let counter = FunSpec::builder("Counter")
        .is_constructor()
        .delegation(CodeBlock::of("very_long_count_(0), ready_flag_(true)", ()).unwrap())
        .build()
        .unwrap();

    let lang = Cpp::header();
    let hound_block = hound.emit(&lang, DeclarationContext::Member).unwrap();
    let counter_block = counter.emit(&lang, DeclarationContext::Member).unwrap();

    // Wide: single-line signature and initializer list.
    assert_eq!(
        hound_block.render_standalone(&lang, 100).unwrap(),
        "Hound(const std::string& first_name, int current_age) : Animal(first_name), age_(current_age) {\n}\n"
    );
    // Medium: parameters stay flat while initializers wrap one per line after `:`.
    assert_eq!(
        hound_block.render_standalone(&lang, 60).unwrap(),
        "Hound(const std::string& first_name, int current_age) :\n    Animal(first_name),\n    age_(current_age) {\n}\n"
    );
    // Narrow: parameter wrap cascades into initializer wrap.
    assert_eq!(
        hound_block.render_standalone(&lang, 40).unwrap(),
        "Hound(\n    const std::string& first_name,\n    int current_age\n) :\n    Animal(first_name),\n    age_(current_age) {\n}\n"
    );
    // Zero-parameter constructor wraps initializers after `:` when narrow.
    assert_eq!(
        counter_block.render_standalone(&lang, 40).unwrap(),
        "Counter() :\n    very_long_count_(0),\n    ready_flag_(true) {\n}\n"
    );
}

#[test]
fn cpp_imports_sort_local_headers_by_printed_path_and_omit_trailing_blank_line() {
    let file = FileSpec::builder_with("imports.hpp", Cpp::header())
        .add_import(ImportSpec::named("vector", "std::vector"))
        .add_import(ImportSpec::named("algorithm", "std::sort"))
        .add_import(ImportSpec::named("./zeta.hpp", "Zeta"))
        .add_import(ImportSpec::named("../common.hpp", "Common"))
        .add_import(ImportSpec::named("./alpha.hpp", "Alpha"))
        .build()
        .unwrap();

    assert_eq!(
        file.render(80).unwrap(),
        concat!(
            "#include <algorithm>\n",
            "#include <vector>\n",
            "\n",
            "#include \"../common.hpp\"\n",
            "#include \"alpha.hpp\"\n",
            "#include \"zeta.hpp\"\n",
        )
    );
}

#[test]
fn cpp_quote_braced_initializers_designated_fields_and_loops() {
    let ty = TypeName::primitive("Config");
    let items = ["first_item", "second_item", "third_item"];
    let arr_name = "dynamic_arr";
    let block = sigil_quote!(Cpp {
        auto cfg = Config{.host_name = "localhost", .port_number = 8080};
        auto typed = $T(ty){.a = 1, .b = 2};
        auto vec = std::vector<int>{$for(item in items; separator = ", ") { $N(item) }};
        int arr[]{1, 2, 3};
        auto forced = Config{.a = 1, .b = 2,};
        auto chained = Config{.a = 1}.build();
        auto combined = Config{.a = 1} + Config{.a = 2};
        auto multi = Config{
            .a = 1,
            .b = 2
        };
        auto multi_forced = Config{
            .host_name = "localhost",
            .port_number = 8080,
        };
        auto multi_commented = Config{
            .host_name = "localhost", $comment("host")
            .port_number = 8080 $comment("port")
        };
        auto ok = Config{.a = 1} && flag;
        auto diff = Config{.a = 1} - other;
        auto after_call_and = ready() && Config{.a = 1};
        auto after_call_and_multi = ready() && Config{
            .host_name = "localhost",
            .port_number = 8080,
        };
        auto after_ternary = cond ? make_a() : Config{.a = 1};
        auto after_arrow = get_ptr()->val + Config{.a = 1};
        int grid[2][3]{1, 2, 3};
        int $N(arr_name)[]{1, 2, 3};
        struct ns::Point qualified_init{1, 2};
    })
    .unwrap();

    let wide = render_cpp(block.clone(), 100);
    assert!(
        wide.contains("auto cfg = Config{.host_name = \"localhost\", .port_number = 8080};\n"),
        "{wide}"
    );
    assert!(
        wide.contains("auto typed = Config{.a = 1, .b = 2};\n"),
        "{wide}"
    );
    assert!(
        wide.contains("auto vec = std::vector<int>{first_item, second_item, third_item};\n"),
        "{wide}"
    );
    assert!(wide.contains("int arr[]{1, 2, 3};\n"), "{wide}");
    assert!(
        wide.contains("auto forced = Config{\n    .a = 1,\n    .b = 2,\n};\n"),
        "{wide}"
    );
    assert!(
        wide.contains("auto chained = Config{.a = 1}.build();\n"),
        "{wide}"
    );
    assert!(
        wide.contains("auto combined = Config{.a = 1} + Config{.a = 2};\n"),
        "{wide}"
    );
    assert!(
        wide.contains("auto multi = Config{.a = 1, .b = 2};\n"),
        "{wide}"
    );
    assert!(
        wide.contains(
            "auto multi_forced = Config{\n    .host_name = \"localhost\",\n    .port_number = 8080,\n};\n"
        ),
        "{wide}"
    );
    assert!(
        wide.contains(
            "auto multi_commented = Config{\n    .host_name = \"localhost\", // host\n    .port_number = 8080       // port\n};\n"
        ),
        "{wide}"
    );
    assert!(
        wide.contains("auto ok = Config{.a = 1} && flag;\n"),
        "{wide}"
    );
    assert!(
        wide.contains("auto diff = Config{.a = 1} - other;\n"),
        "{wide}"
    );
    assert!(
        wide.contains("auto after_call_and = ready() && Config{.a = 1};\n"),
        "{wide}"
    );
    assert!(
        wide.contains(
            "auto after_call_and_multi = ready() && Config{\n    .host_name = \"localhost\",\n    .port_number = 8080,\n};\n"
        ),
        "{wide}"
    );
    assert!(
        wide.contains("auto after_ternary = cond ? make_a() : Config{.a = 1};\n"),
        "{wide}"
    );
    assert!(
        wide.contains("auto after_arrow = get_ptr()->val + Config{.a = 1};\n"),
        "{wide}"
    );
    assert!(wide.contains("int grid[2][3]{1, 2, 3};\n"), "{wide}");
    assert!(wide.contains("int dynamic_arr[]{1, 2, 3};\n"), "{wide}");
    assert!(
        wide.contains("struct ns::Point qualified_init{1, 2};\n"),
        "{wide}"
    );

    let narrow = render_cpp(block, 24);
    assert!(
        narrow.contains("auto multi = Config{\n    .a = 1,\n    .b = 2\n};\n"),
        "{narrow}"
    );
    assert!(
        narrow.contains(
            "auto cfg = Config{\n    .host_name = \"localhost\",\n    .port_number = 8080\n};\n"
        ),
        "{narrow}"
    );
    assert!(
        narrow.contains(
            "auto vec = std::vector<int>{\n    first_item,\n    second_item,\n    third_item\n};\n"
        ),
        "{narrow}"
    );
}

#[test]
fn cpp_quote_templates_comparisons_packs_prefix_keywords_and_preprocessor() {
    let block = sigil_quote!(Cpp {
        #pragma once
        #include <iostream>
        #include <sys/types.h>
        #define LONG_MACRO(first_arg, second_arg, third_arg) ((first_arg) + (second_arg) + (third_arg))
        #define ASSIGN_PAIR(a, b) a = 1; b = 2
        #define DO_STEP(x) do { step(x); } while (0)

        template <typename FirstKey, typename SecondValue>
        struct PairBox {
            FirstKey first;
            SecondValue second;
        };

        template <typename... Args>
        size_t count_args(Args... args) {
            return sizeof...(Args);
        }

        void log_fmt(const char* fmt, ...);

        void inspect(int* ptr, int** pp) {
            if (MAX < LIMIT && FOO > BAR) {
                auto val = static_cast<int>(*ptr);
                auto p = std::make_unique<Config>(val, 2);
                delete *ptr;
                delete **pp;
                delete[] *ptr;
            }
            if (matrix[i][j]<limit && other>0) {
                foo(ns::a < b, ns::c > d);
                auto t = ns::a < b ? y : z > w;
                auto cmp = A<B << 1 && C > D;
            }
            co_return **pp;
        }
    })
    .unwrap();

    let wide = render_cpp(block.clone(), 120);
    assert!(wide.contains("#pragma once\n"), "{wide}");
    assert!(wide.contains("#include <iostream>\n"), "{wide}");
    assert!(wide.contains("#include <sys/types.h>\n"), "{wide}");
    assert!(
        wide.contains("#define LONG_MACRO(first_arg, second_arg, third_arg) ((first_arg) + (second_arg) + (third_arg))\n"),
        "{wide}"
    );
    assert!(
        wide.contains("#define ASSIGN_PAIR(a, b) a = 1; b = 2\n"),
        "{wide}"
    );
    assert!(
        wide.contains("#define DO_STEP(x) do { step(x); } while (0)\n"),
        "{wide}"
    );
    assert!(
        wide.contains("template <typename FirstKey, typename SecondValue>\nstruct PairBox {\n    FirstKey first;\n    SecondValue second;\n};\n"),
        "{wide}"
    );
    assert!(
        wide.contains("template <typename... Args>\nsize_t count_args(Args... args) {\n    return sizeof...(Args);\n}\n"),
        "{wide}"
    );
    assert!(
        wide.contains("void log_fmt(const char* fmt, ...);\n"),
        "{wide}"
    );
    assert!(wide.contains("if (MAX < LIMIT && FOO > BAR) {\n"), "{wide}");
    assert!(
        wide.contains("auto val = static_cast<int>(*ptr);\n"),
        "{wide}"
    );
    assert!(wide.contains("delete *ptr;\n"), "{wide}");
    assert!(wide.contains("delete **pp;\n"), "{wide}");
    assert!(wide.contains("delete[] *ptr;\n"), "{wide}");
    assert!(
        wide.contains("if (matrix[i][j] < limit && other > 0) {\n"),
        "{wide}"
    );
    assert!(wide.contains("foo(ns::a < b, ns::c > d);\n"), "{wide}");
    assert!(wide.contains("auto t = ns::a < b ? y : z > w;\n"), "{wide}");
    assert!(wide.contains("auto cmp = A < B << 1 && C > D;\n"), "{wide}");
    assert!(wide.contains("co_return **pp;\n"), "{wide}");

    let shift_template = sigil_quote!(Cpp {
        EnableIf<A << 1, int> flag;
    })
    .unwrap();
    assert_eq!(
        render_cpp(shift_template, 16),
        "EnableIf<\n    A << 1,\n    int\n> flag;\n"
    );

    let narrow = render_cpp(block, 36);
    // `#define` line must stay unwrapped even at narrow width.
    assert!(
        narrow.contains("#define LONG_MACRO(first_arg, second_arg, third_arg) ((first_arg) + (second_arg) + (third_arg))\n"),
        "{narrow}"
    );
    assert!(
        narrow.contains("template <\n    typename FirstKey,\n    typename SecondValue\n>\n"),
        "{narrow}"
    );
}

#[test]
fn cpp_quote_semicolon_blocks_lambdas_do_while_try_catch_and_comments() {
    let block = sigil_quote!(Cpp {
        class Empty {};
        struct Point {
            int x;
            int y;
        } $comment("point");
        struct alignas(16) Aligned {
            int x;
        };
        struct alignas(16) EmptyAligned {};
        union Data {
            int i;
            double d;
        };
        enum class Color {
            Red,
            Blue
        };
        enum : uint8_t {
            Low,
            High
        };

        void run() {
            auto normal = [&](int x) {
                return x * 2;
            };
            auto match = [&](int x) {
                return x + 1;
            };
            auto bare = [&] {
                return 1;
            };
            auto attr_mut = [&] [[nodiscard]] mutable {};
            auto static_lam = [] static {};
            co_yield [&] {
                return 1;
            };
            auto templated = [&]<typename T>(T x) -> T {
                return x;
            };
            auto empty_lambda = [&] {};

            switch (mode) {
                case 1: {
                    break;
                }
                case Color::Red: {
                    break;
                }
            }

            do {
                step();
            } while (running);

            do {
                poll();
            } while (ready)
            $comment("standalone after do-while")
            finish();

            try {
                risky();
            } catch (const std::exception& err) {
                handle(err);
            } catch (...) {
                fallback();
            }

            int a = 1 $comment("short");
            int longer_name = 2 $comment("aligned");
            process(a, $comment("first") longer_name $comment("second"));
        }
    })
    .unwrap();

    let output = render_cpp(block, 80);
    assert!(output.contains("class Empty {\n};\n"), "{output}");
    assert!(
        output.contains("struct Point {\n    int x;\n    int y;\n}; // point\n"),
        "{output}"
    );
    assert!(
        output.contains("struct alignas(16) Aligned {\n    int x;\n};\n"),
        "{output}"
    );
    assert!(
        output.contains("struct alignas(16) EmptyAligned {\n};\n"),
        "{output}"
    );
    assert!(
        output.contains("union Data {\n    int i;\n    double d;\n};\n"),
        "{output}"
    );
    assert!(
        output.contains("enum class Color {\n    Red,\n    Blue\n};\n"),
        "{output}"
    );
    assert!(
        output.contains("enum : uint8_t {\n    Low,\n    High\n};\n"),
        "{output}"
    );
    // Critical: lambdas (including ones named `match`, attributed, static, and `co_yield`)
    // must emit exactly one `;` (never `};;` or `};\n;\n`).
    assert!(
        !output.contains("};;") && !output.contains("};\n    ;\n") && !output.contains("};\n;\n"),
        "double semicolon on lambda:\n{output}"
    );
    assert!(
        output.contains("auto match = [&](int x) {\n        return x + 1;\n    };\n"),
        "{output}"
    );
    assert!(
        output.contains("auto attr_mut = [&] [[nodiscard]] mutable {\n    };\n"),
        "{output}"
    );
    assert!(
        output.contains("auto static_lam = [] static {\n    };\n"),
        "{output}"
    );
    assert!(
        output.contains("co_yield [&] {\n        return 1;\n    };\n"),
        "{output}"
    );
    assert!(output.contains("case 1: {\n"), "{output}");
    assert!(output.contains("case Color::Red: {\n"), "{output}");
    assert!(
        output.contains(
            "do {\n        poll();\n    } while (ready)\n    // standalone after do-while\n    finish();\n"
        ),
        "{output}"
    );
    assert!(
        output.contains("auto bare = [&] {\n        return 1;\n    };\n"),
        "{output}"
    );
    assert!(
        output
            .contains("auto templated = [&]<typename T>(T x) -> T {\n        return x;\n    };\n"),
        "{output}"
    );
    assert!(
        output.contains("auto empty_lambda = [&] {\n    };\n"),
        "{output}"
    );
    assert!(
        output.contains("do {\n        step();\n    } while (running);\n"),
        "{output}"
    );
    assert!(
        output.contains(
            "try {\n        risky();\n    } catch (const std::exception& err) {\n        handle(err);\n    } catch (...) {\n        fallback();\n    }\n"
        ),
        "{output}"
    );
    assert!(
        output.contains("int a = 1;           // short\n    int longer_name = 2; // aligned\n"),
        "{output}"
    );
    assert!(
        output.contains(
            "process(\n        a,          // first\n        longer_name // second\n    );\n"
        ),
        "{output}"
    );
}

#[test]
fn cpp_quote_loops_forbid_trailing_commas_in_calls_and_templates() {
    let args = ["first_argument", "second_argument", "third_argument"];
    let types = [
        TypeName::primitive("VeryLongFirstKey"),
        TypeName::primitive("VeryLongSecondValue"),
    ];
    let block = sigil_quote!(Cpp {
        std::tuple<$for(t in types; separator = ", ", trailing = true) { $T(t) }> row;
        send_request($for(arg in args; separator = ", ", trailing = true) { $N(arg) });
    })
    .unwrap();

    let narrow = render_cpp(block, 36);
    assert_eq!(
        narrow,
        concat!(
            "std::tuple<\n",
            "    VeryLongFirstKey,\n",
            "    VeryLongSecondValue\n",
            "> row;\n",
            "send_request(\n",
            "    first_argument,\n",
            "    second_argument,\n",
            "    third_argument\n",
            ");\n",
        )
    );
}

#[test]
fn cpp_quote_declarations_trailing_specifiers_and_edge_blocks() {
    let cls_name = "DynamicBox";
    let field_name = "port";
    let block = sigil_quote!(Cpp {
        namespace api {
            extern "C" {
                void c_entry();
            }
            template <typename T> struct [[nodiscard]] Box<T> final : public Base {
                T value;
            };
            class $N(cls_name) {
                int x;
            };
            typedef struct {
                int raw;
            };
            struct Point p = {1, 2};
            struct Point q{3, 4};
            auto dyn_field = Config{.$N(field_name) = 8080};
            void method() const {
                return;
            }
            void ref_method() & {
                return;
            }
            auto trailing_ret() -> int {
                return 0;
            }
            Hound(int x) : Base(x) {
                use_val(x);
            }
            auto attr_lambda = [&] [[nodiscard]] {
                return 1;
            };
            auto mut_templated = [&]<typename T>(T x) mutable {
                return x;
            };
            auto no_param_templated = [&]<typename T> {
                return T{};
            };
            do {
                tick();
            } while (active)
        }
    })
    .unwrap();

    let output = render_cpp(block, 100);
    assert!(output.contains("namespace api {\n"), "{output}");
    assert!(output.contains("extern \"C\" {\n"), "{output}");
    assert!(output.contains("class DynamicBox {\n"), "{output}");
    assert!(output.contains("struct Point p = {1, 2};\n"), "{output}");
    assert!(output.contains("struct Point q{3, 4};\n"), "{output}");
    assert!(
        output.contains("auto dyn_field = Config{.port = 8080};\n"),
        "{output}"
    );
    assert!(output.contains("void method() const {\n"), "{output}");
    assert!(output.contains("void ref_method() & {\n"), "{output}");
    assert!(
        output.contains("auto trailing_ret() -> int {\n"),
        "{output}"
    );
    assert!(output.contains("Hound(int x) : Base(x) {\n"), "{output}");
    assert!(
        output.contains("auto attr_lambda = [&] [[nodiscard]] {\n"),
        "{output}"
    );
    assert!(
        output.contains("auto mut_templated = [&]<typename T>(T x) mutable {\n"),
        "{output}"
    );
    assert!(
        output.contains("auto no_param_templated = [&]<typename T> {\n"),
        "{output}"
    );
    assert!(output.contains("} while (active)\n"), "{output}");
    assert!(!output.contains("};;"), "{output}");
}
