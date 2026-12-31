use sigil_stitch::lang::go::Go;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};

fn render_go(block: CodeBlock, width: usize) -> String {
    FileSpec::builder_with("test.go", Go::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(width)
        .unwrap()
}

#[test]
fn go_type_arguments_keep_single_arg_attached_and_wrap_multi_arg() {
    let inner_map = TypeName::application(
        TypeName::primitive("Map"),
        vec![
            TypeArgument::Single(TypeName::primitive("VeryLongKeyType")),
            TypeArgument::Single(TypeName::primitive("VeryLongValueType")),
        ],
    );
    let box_of_map = TypeName::application(
        TypeName::primitive("Box"),
        vec![TypeArgument::Single(inner_map)],
    );
    let block = CodeBlock::of("var x %T\n", (box_of_map,)).unwrap();

    assert_eq!(
        render_go(block.clone(), 80),
        "var x Box[Map[VeryLongKeyType, VeryLongValueType]]\n"
    );
    // Single outer `[...]` stays attached to `Box[Map[` even when inner `Map[...]` breaks.
    assert_eq!(
        render_go(block, 30),
        "var x Box[Map[\n\tVeryLongKeyType,\n\tVeryLongValueType,\n]]\n"
    );
}

#[test]
fn go_single_pointer_type_constraint_requires_comma_only_on_type_decls() {
    let ptr_struct = TypeSpec::builder("PtrBox", TypeKind::Struct)
        .add_generic_param(
            GenericParamSpec::single("T")
                .unwrap()
                .with_bound(TypeName::pointer(TypeName::primitive("int")))
                .unwrap(),
        )
        .build()
        .unwrap();
    let ptr_func = FunSpec::builder("PtrFn")
        .add_generic_param(
            GenericParamSpec::single("T")
                .unwrap()
                .with_bound(TypeName::pointer(TypeName::primitive("int")))
                .unwrap(),
        )
        .add_param(ParameterSpec::new("x", TypeName::parameter("T")).unwrap())
        .returns(vec![TypeName::parameter("T")])
        .body(CodeBlock::of("return x", ()).unwrap())
        .build()
        .unwrap();

    let file = FileSpec::builder_with("ptr.go", Go::new())
        .header(CodeBlock::of("package ptr", ()).unwrap())
        .add_type(ptr_struct)
        .add_function(ptr_func)
        .build()
        .unwrap();

    let wide = file.render(80).unwrap();
    assert!(wide.contains("type PtrBox[T *int,] struct {\n}"), "{wide}");
    assert!(wide.contains("func PtrFn[T *int](x T) T {"), "{wide}");

    let narrow = file.render(16).unwrap();
    assert!(
        narrow.contains("type PtrBox[\n\tT *int,\n] struct {\n}"),
        "{narrow}"
    );
    assert!(
        narrow.contains("func PtrFn[\n\tT *int,\n](x T) T {"),
        "{narrow}"
    );
}

#[test]
fn go_empty_function_body_omits_blank_line() {
    let fun = FunSpec::builder("NoOp")
        .body(CodeBlock::of("", ()).unwrap())
        .build()
        .unwrap();
    let rendered = FileSpec::builder_with("noop.go", Go::new())
        .add_function(fun)
        .build()
        .unwrap()
        .render(80)
        .unwrap();
    assert_eq!(rendered, "func NoOp() {\n}\n");
}

#[test]
fn go_struct_fields_align_columns_with_subruns_unicode_docs_and_multiline_types() {
    let record = TypeSpec::builder("Record", TypeKind::Struct)
        .add_field(
            FieldSpec::builder("αβ", TypeName::primitive("int"))
                .tag("json:\"ab\"")
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("abcd", TypeName::primitive("string"))
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("中文", TypeName::primitive("bool"))
                .tag("json:\"zh\"")
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("LongField", TypeName::primitive("int64"))
                .tag("json:\"long\"")
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder(
                "Mapping",
                TypeName::application(
                    TypeName::primitive("Pair"),
                    vec![
                        TypeArgument::Single(TypeName::primitive("VeryLongKeyType")),
                        TypeArgument::Single(TypeName::primitive("VeryLongValueType")),
                    ],
                ),
            )
            .tag("json:\"map\"")
            .build()
            .unwrap(),
        )
        .add_field(
            FieldSpec::builder("After", TypeName::primitive("string"))
                .tag("json:\"after\"")
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("Documented", TypeName::primitive("int"))
                .doc("Documented resets alignment.")
                .tag("json:\"doc\"")
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("Z", TypeName::primitive("bool"))
                .tag("json:\"z\"")
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let output = FileSpec::builder_with("record.go", Go::new())
        .add_type(record)
        .build()
        .unwrap()
        .render(40)
        .unwrap();
    assert_eq!(
        output,
        concat!(
            "type Record struct {\n",
            "\tαβ        int `json:\"ab\"`\n",
            "\tabcd      string\n",
            "\t中文        bool  `json:\"zh\"`\n",
            "\tLongField int64 `json:\"long\"`\n",
            "\tMapping   Pair[\n",
            "\t\tVeryLongKeyType,\n",
            "\t\tVeryLongValueType,\n",
            "\t] `json:\"map\"`\n",
            "\tAfter string `json:\"after\"`\n",
            "\t// Documented resets alignment.\n",
            "\tDocumented int  `json:\"doc\"`\n",
            "\tZ          bool `json:\"z\"`\n",
            "}\n",
        )
    );
}

#[test]
fn go_callable_and_function_parameters_adopt_tail_and_wrap_multi_returns() {
    let cb_type = TypeName::callable(
        vec![
            CallableParam::Single {
                name: None,
                type_name: TypeName::primitive("FirstParamType"),
                presence: CallableParamPresence::Required,
            },
            CallableParam::Single {
                name: None,
                type_name: TypeName::primitive("SecondParamType"),
                presence: CallableParamPresence::Required,
            },
        ],
        vec![
            TypeName::primitive("FirstReturnType"),
            TypeName::primitive("SecondReturnType"),
        ],
    );
    let block = CodeBlock::of("var fn %T\n", (cb_type,)).unwrap();
    assert_eq!(
        render_go(block.clone(), 100),
        "var fn func(FirstParamType, SecondParamType) (FirstReturnType, SecondReturnType)\n"
    );
    // Medium width breaks parameters while keeping returns flat.
    assert_eq!(
        render_go(block.clone(), 45),
        "var fn func(\n\tFirstParamType,\n\tSecondParamType,\n) (FirstReturnType, SecondReturnType)\n"
    );
    // Narrow width breaks both parameters and return list.
    assert_eq!(
        render_go(block, 25),
        "var fn func(\n\tFirstParamType,\n\tSecondParamType,\n) (\n\tFirstReturnType,\n\tSecondReturnType,\n)\n"
    );
}

#[test]
fn go_custom_indent_applies_to_grouped_imports_and_import_only_file_has_no_extra_blank_line() {
    let go = Go::new().with_indent("    ");
    let file = FileSpec::builder_with("imports.go", go)
        .header(CodeBlock::of("package imports", ()).unwrap())
        .add_import(ImportSpec::named("fmt", "Println"))
        .add_import(ImportSpec::named("github.com/example/pkg", "Client"))
        .build()
        .unwrap();
    assert_eq!(
        file.render(80).unwrap(),
        "package imports\n\nimport (\n    \"fmt\"\n\n    \"github.com/example/pkg\"\n)\n"
    );
}

#[test]
fn go_quote_composite_literals_hug_and_align_only_when_expanded() {
    let block = sigil_quote!(Go {
        foo(Config{Host: $S("localhost"), VeryLongKey: 8080})
    })
    .unwrap();

    // Wide: single-line flat with no tabular padding.
    assert_eq!(
        render_go(block.clone(), 80),
        "foo(Config{Host: \"localhost\", VeryLongKey: 8080})\n"
    );
    // Medium: call hugs `Config{`, inner keys align.
    assert_eq!(
        render_go(block.clone(), 30),
        "foo(Config{\n\tHost:        \"localhost\",\n\tVeryLongKey: 8080,\n})\n"
    );
    // Narrow: line 1 `foo(Config{` overflows -> rolls back to indented fallback with clean alignment.
    assert_eq!(
        render_go(block, 10),
        "foo(\n\tConfig{\n\t\tHost:        \"localhost\",\n\t\tVeryLongKey: 8080,\n\t},\n)\n"
    );
}

#[test]
fn go_quote_spacing_covers_channels_variadics_slices_and_tight_braces() {
    let block = sigil_quote!(Go {
        func send(ch chan<- <-chan int, args ...string) {
            bar(args...)
            _ = [...]int{1, 2, 3}
            _ = arr[1:2]
            _ = arr[:2]
            _ = arr[1:]
            _ = arr[:]
            _ = arr[1:2:3]
            _ = struct{}{}
            var empty interface{}
            _ = empty
        }
    })
    .unwrap();

    assert_eq!(
        render_go(block, 100),
        concat!(
            "func send(ch chan<- <-chan int, args ...string) {\n",
            "\tbar(args...)\n",
            "\t_ = [...]int{1, 2, 3}\n",
            "\t_ = arr[1:2]\n",
            "\t_ = arr[:2]\n",
            "\t_ = arr[1:]\n",
            "\t_ = arr[:]\n",
            "\t_ = arr[1:2:3]\n",
            "\t_ = struct{}{}\n",
            "\tvar empty interface{}\n",
            "\t_ = empty\n",
            "}\n",
        )
    );
}

#[test]
fn go_quote_paren_block_adds_trailing_newline_and_aligns_columns() {
    let block = sigil_quote!(Go {
        const (
            A = 1 $comment("a")
            LongConst = 2 $comment("long")
            B int = 3 $comment("typed")

            Short = 10
            LongerUntyped = 20
        )
        const ()
        var next = A
    })
    .unwrap();

    assert_eq!(
        render_go(block, 80),
        concat!(
            "const (\n",
            "\tA             = 1 // a\n",
            "\tLongConst     = 2 // long\n",
            "\tB         int = 3 // typed\n",
            "\n",
            "\tShort         = 10\n",
            "\tLongerUntyped = 20\n",
            ")\n",
            "const (\n",
            ")\n",
            "var next = A\n",
        )
    );
}

#[test]
fn go_quote_inline_comments_align_in_code_and_stay_single_space_in_signatures() {
    let block = sigil_quote!(Go {
        func F[T any, $comment("tp1") LongParam comparable $comment("tp2")](a int, $comment("p1") longParam string $comment("p2")) (int, $comment("r1") error $comment("r2")) {
            x := 1 $comment("first")
            veryLong := 2 $comment("second")
            return x, nil
        }
    })
    .unwrap();

    assert_eq!(
        render_go(block, 100),
        concat!(
            "func F[\n",
            "\tT any, // tp1\n",
            "\tLongParam comparable, // tp2\n",
            "](\n",
            "\ta int, // p1\n",
            "\tlongParam string, // p2\n",
            ") (\n",
            "\tint, // r1\n",
            "\terror, // r2\n",
            ") {\n",
            "\tx := 1        // first\n",
            "\tveryLong := 2 // second\n",
            "\treturn x, nil\n",
            "}\n",
        )
    );
}

#[test]
fn go_quote_mixed_typed_untyped_paren_blocks_avoid_stray_double_spaces_and_keep_nested_bodies_clean()
 {
    let include_typed = false;
    let block = sigil_quote!(Go {
        const (
            a1 = 1
            $comment("breaks alignment")
            b1 int = 2
        )
        const (
            a2 = 1
            C2
            b2 int = 2
        )
        var (
            a3 = 1
            veryLongName string
            b3 int = 2
        )
        var (
            a4 = 1
            $if(include_typed) {
                b4 int = 2
            }
        )
        var (
            a5 = 1
            multi = Config{Host: $S("localhost"), VeryLongKey: 8080}
            b5 int = 2
        )
        var (
            a6 = 1
            longFunc = func() int {
                x := 1
                return x
            }
            b6 = 2
        )
        type (
            I interface {
                Short() string
                LongMethod(a int, b string) error
            }
            LongAlias = string
        )
        const (
            $L("RawOpaque = 1")
            $L("LongRawOpaque = 2")
        )
    })
    .unwrap();

    assert_eq!(
        render_go(block, 40),
        concat!(
            "const (\n",
            "\ta1 = 1\n",
            "\t// breaks alignment\n",
            "\tb1 int = 2\n",
            ")\n",
            "const (\n",
            "\ta2 = 1\n",
            "\tC2\n",
            "\tb2 int = 2\n",
            ")\n",
            "var (\n",
            "\ta3           = 1\n",
            "\tveryLongName string\n",
            "\tb3           int = 2\n",
            ")\n",
            "var (\n",
            "\ta4 = 1\n",
            ")\n",
            "var (\n",
            "\ta5    = 1\n",
            "\tmulti = Config{\n",
            "\t\tHost:        \"localhost\",\n",
            "\t\tVeryLongKey: 8080,\n",
            "\t}\n",
            "\tb5 int = 2\n",
            ")\n",
            "var (\n",
            "\ta6       = 1\n",
            "\tlongFunc = func() int {\n",
            "\t\tx := 1\n",
            "\t\treturn x\n",
            "\t}\n",
            "\tb6 = 2\n",
            ")\n",
            "type (\n",
            "\tI interface {\n",
            "\t\tShort() string\n",
            "\t\tLongMethod(a int, b string) error\n",
            "\t}\n",
            "\tLongAlias = string\n",
            ")\n",
            "const (\n",
            "\tRawOpaque = 1\n",
            "\tLongRawOpaque = 2\n",
            ")\n",
        )
    );
}

#[test]
fn go_quote_header_literals_comparisons_func_slices_maps_channels_interface_methods_and_hugging() {
    let entries = vec![("Port", "80"), ("VeryLongKey", "8080")];
    let ret_ty = TypeName::primitive("Result");
    let use_alt = false;
    let block = sigil_quote!(Go {
        type Logger interface {
            Printf(format string, args ...any)
            Write(p []byte)
            Use(u *User)
            Recv(ch <-chan int)
            Accept(x $T(ret_ty.clone())) *User
            Stream() <-chan int
            Load() $T(ret_ty.clone())
            Method(a int, $comment("p1") veryLongParam string $comment("p2")) error
        }

        type (
            GenericAlias[T any] struct{}
        )

        var (
            x1, x2 int = 1, 2
            longPair   = 3
        )

        type PtrGeneric[T *Map[K, V],] struct{}
        type TildePtr[T ~*int] struct{}

        func ForceComma[T *int,](x T) {
            _ = x
        }

        func makeSlice() []int {
            return nil
        }

        func demo(v any, x Config, y Config, items []int, ch chan Config) {
            for _, item := range []int{1, 2} {
                _ = item
            }
            for _, item := range items {
                _ = item
            }
            if xs := []int{1, 2}; len(xs) > 0 {
                _ = xs
            }
            if v == struct{}{} {
                _ = v
            }
            if x == (Config{A: 1}) {
                _ = x
            }
            if x == Config{A: 1} {
                _ = x
            }
            if x == y {
                _ = x
            }
            switch v {
            case Config{A: 1}:
                _ = v
            }
            ch <- Config{A: 1}
            ok := x == Config{A: 1}
            neq := x != Config{A: 2}
            foo(x == Config{A: 1})
            fns := []func() int{nil}
            fns0 := []func(){nil}
            m := map[string]Config{"a": {Host: $S("localhost"), VeryLongField: 8080}}
            mixed := Config{Host: $S("localhost"), $for((k, v) in &entries; separator = ", ") { $N(*k): $L(*v) }}
            condCfg := Config{Host: $S("localhost"), $if(use_alt) { Alt: 1 } $else { VeryLongKey: 8080 }}
            var recv <-chan <-chan int
            foo(env, Config{Host: $S("localhost"), VeryLongKey: 8080})
            foo(pkg.Config{Host: $S("localhost"), VeryLongKey: 8080})
            _, _, _, _, _, _, _, _ = ok, neq, fns, fns0, m, mixed, condCfg, recv
        }
    })
    .unwrap();

    let rendered = render_go(block, 40);
    assert!(
        rendered.contains("\tPrintf(format string, args ...any)\n"),
        "{rendered}"
    );
    assert!(
        rendered
            .contains("\tMethod(\n\t\ta int, // p1\n\t\tveryLongParam string, // p2\n\t) error\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("type PtrGeneric[T *Map[K, V],] struct{}\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("type TildePtr[T ~*int] struct{}\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("func ForceComma[\n\tT *int,\n](x T) {\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("func makeSlice() []int {\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("\tfor _, item := range []int{1, 2} {\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("\tif xs := []int{1, 2}; len(xs) > 0 {\n"),
        "{rendered}"
    );
    assert!(rendered.contains("\tif v == struct{}{} {\n"), "{rendered}");
    assert!(
        rendered.contains("\tif x == (Config{A: 1}) {\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("\tif x == Config{A: 1} {\n"),
        "{rendered}"
    );
    assert!(rendered.contains("\tcase Config{A: 1}:\n"), "{rendered}");
    assert!(
        rendered.contains("\tok := x == Config{A: 1}\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("\tneq := x != Config{A: 2}\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("\tfoo(x == Config{A: 1})\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("\tfns := []func() int{nil}\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "\tm := map[string]Config{\n\t\t\"a\": {\n\t\t\tHost:          \"localhost\",\n\t\t\tVeryLongField: 8080,\n\t\t},\n\t}\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "\tmixed := Config{\n\t\tHost:        \"localhost\",\n\t\tPort:        80,\n\t\tVeryLongKey: 8080,\n\t}\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("\tvar recv <-chan <-chan int\n"),
        "{rendered}"
    );
    // Multi-arg `foo(env, Config{...})` must NOT hug `env` onto line 1.
    assert!(
        rendered.contains(
            "\tfoo(\n\t\tenv,\n\t\tConfig{\n\t\t\tHost:        \"localhost\",\n\t\t\tVeryLongKey: 8080,\n\t\t},\n\t)\n"
        ),
        "{rendered}"
    );
    // Single-arg `foo(pkg.Config{...})` hugs cleanly at width 40.
    assert!(
        rendered.contains(
            "\tfoo(pkg.Config{\n\t\tHost:        \"localhost\",\n\t\tVeryLongKey: 8080,\n\t})\n"
        ),
        "{rendered}"
    );
}

#[test]
fn go_paren_block_mixed_fallible_args_and_control_literal_continuations() {
    let custom_ty = TypeName::importable("context", "Context");
    let flag = false;
    let other = true;
    let block = sigil_quote!(Go {
        var (
            $N("cfg") = Config{Host: $S("localhost"), Port: 80}
            $N("alt") = Config{Host: $S("backup"), $if(flag) { Port: 80, } $else_if(other) { Port: 81, } $else { Port: 82, }}
        )

        type Runner interface {
            Do(ctx $T(custom_ty))
        }

        func (r *Recv) Run(a int) (int) {
            if eq := Config{A: 1} == Config{A: 2}; eq && x == Config{A: 3} && y != Config{A: 4} || ok {
                if (a > 0) {
                    return a
                }
            }
            if neq := Config{A: 1} != Config{A: 2}; neq {
                return 1
            }
            return 0
        }
    })
    .unwrap();

    let rendered = FileSpec::builder_with("mixed.go", Go::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(120)
        .unwrap();

    assert!(
        rendered.contains("\tcfg = Config{Host: \"localhost\", Port: 80}\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("\talt = Config{\n\t\tHost: \"backup\",\n\t\tPort: 81,\n\t}\n")
            || rendered.contains("\talt = Config{Host: \"backup\", Port: 81,}\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("\tDo(ctx context.Context)\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("func (r *Recv) Run(a int) (int) {\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "\tif eq := Config{A: 1} == Config{A: 2}; eq && x == Config{A: 3} && y != Config{A: 4} || ok {\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("\tif neq := Config{A: 1} != Config{A: 2}; neq {\n"),
        "{rendered}"
    );
    assert!(rendered.contains("\t\tif (a > 0) {\n"), "{rendered}");
}
