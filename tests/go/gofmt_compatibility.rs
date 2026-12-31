use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Once;

use sigil_stitch::lang::go::Go;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};

const WIDTHS: [usize; 4] = [40, 60, 80, 100];

fn assert_gofmt_fixed_point(source: &str, filename: &str, width: usize) {
    static CHECK_TOOL: Once = Once::new();
    CHECK_TOOL.call_once(|| {
        let output = Command::new("gofmt")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("gofmt must be installed to run the Go oracle")
            .wait_with_output()
            .expect("wait for gofmt check");
        assert!(output.status.success(), "gofmt check failed: {output:?}");
    });

    let mut child = Command::new("gofmt")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn gofmt oracle");
    child
        .stdin
        .take()
        .expect("gofmt stdin pipe")
        .write_all(source.as_bytes())
        .expect("write source to gofmt stdin");
    let output = child.wait_with_output().expect("wait for gofmt");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let formatted = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stderr.is_empty(),
        "gofmt failed on {filename} at width {width} (status={:?}):\nstderr:\n{stderr}\ninput:\n{source}",
        output.status
    );
    assert_eq!(
        formatted, source,
        "gofmt changed {filename} at width {width}:\n--- expected (generated) ---\n{source}\n--- gofmt output ---\n{formatted}"
    );
}

fn assert_gofmt_file(file: &FileSpec, widths: &[usize]) {
    for &width in widths {
        let rendered = file.render(width).unwrap();
        assert_gofmt_fixed_point(&rendered, file.filename(), width);
    }
}

#[test]
#[ignore = "requires gofmt; run scripts/check-gofmt-go.sh"]
fn types_aliases_and_newtypes_are_gofmt_fixed_points() {
    let lang = Go::new();

    let multi_generic = TypeName::application(
        TypeName::primitive("Pair"),
        vec![
            TypeArgument::Single(TypeName::primitive("VeryLongFirstKeyType")),
            TypeArgument::Single(TypeName::primitive("VeryLongSecondValueType")),
        ],
    );
    let single_compound = TypeName::application(
        TypeName::primitive("Box"),
        vec![TypeArgument::Single(multi_generic.clone())],
    );
    let callable_multi = TypeName::callable(
        vec![
            CallableParam::Single {
                name: None,
                type_name: TypeName::primitive("VeryLongFirstParam"),
                presence: CallableParamPresence::Required,
            },
            CallableParam::Single {
                name: None,
                type_name: TypeName::primitive("VeryLongSecondParam"),
                presence: CallableParamPresence::Required,
            },
        ],
        vec![
            TypeName::primitive("VeryLongResultType"),
            TypeName::primitive("error"),
        ],
    );
    let callable_single = TypeName::callable(
        vec![CallableParam::Single {
            name: None,
            type_name: TypeName::primitive("string"),
            presence: CallableParamPresence::Required,
        }],
        vec![TypeName::primitive("bool")],
    );

    let file = FileSpec::builder_with("types.go", lang)
        .header(CodeBlock::of("package types", ()).unwrap())
        .add_type(
            TypeSpec::builder("MultiGenericAlias", TypeKind::TypeAlias)
                .extends(multi_generic)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("SingleCompoundAlias", TypeKind::TypeAlias)
                .extends(single_compound)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("CallableMultiAlias", TypeKind::TypeAlias)
                .extends(callable_multi)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("CallableSingleAlias", TypeKind::TypeAlias)
                .extends(callable_single)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("MapAlias", TypeKind::TypeAlias)
                .extends(TypeName::map(
                    TypeName::primitive("string"),
                    TypeName::slice(TypeName::pointer(TypeName::wildcard())),
                ))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("PtrBox", TypeKind::Struct)
                .add_generic_param(
                    GenericParamSpec::single("T")
                        .unwrap()
                        .with_bound(TypeName::pointer(TypeName::primitive("int")))
                        .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("RawPtrBox", TypeKind::Newtype)
                .add_generic_param(
                    GenericParamSpec::single("T")
                        .unwrap()
                        .with_bound(TypeName::raw("*string"))
                        .unwrap(),
                )
                .extends(TypeName::primitive("int"))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("BoundedNewtype", TypeKind::Newtype)
                .add_generic_param(
                    GenericParamSpec::single("T")
                        .unwrap()
                        .with_bound(TypeName::primitive("VeryLongFirstConstraint"))
                        .unwrap()
                        .with_bound(TypeName::primitive("VeryLongSecondConstraint"))
                        .unwrap(),
                )
                .extends(TypeName::slice(TypeName::parameter("T")))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    assert_gofmt_file(&file, &WIDTHS);
}

#[test]
#[ignore = "requires gofmt; run scripts/check-gofmt-go.sh"]
fn functions_methods_and_interfaces_are_gofmt_fixed_points() {
    let lang = Go::new();

    let repo_interface = TypeSpec::builder("Repository", TypeKind::Interface)
        .doc("Repository manages domain entities.")
        .add_embedded(TypeName::importable("io", "Closer"))
        .add_method(
            FunSpec::builder("FindByKey")
                .add_param(
                    ParameterSpec::new("ctx", TypeName::importable("context", "Context")).unwrap(),
                )
                .add_param(
                    ParameterSpec::new("tenantID", TypeName::primitive("VeryLongTenantIdentifier"))
                        .unwrap(),
                )
                .add_param(ParameterSpec::new("key", TypeName::primitive("string")).unwrap())
                .returns(vec![
                    TypeName::pointer(TypeName::primitive("VeryLongDomainEntity")),
                    TypeName::primitive("error"),
                ])
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("Ping")
                .returns(vec![TypeName::primitive("error")])
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let service_struct = TypeSpec::builder("Service", TypeKind::Struct)
        .add_field(
            FieldSpec::builder("name", TypeName::primitive("string"))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let file = FileSpec::builder_with("functions.go", lang)
        .header(CodeBlock::of("package service", ()).unwrap())
        .add_type(repo_interface)
        .add_type(service_struct)
        .add_function(
            FunSpec::builder("EmptyFunc")
                .body(CodeBlock::of("", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_function(
            FunSpec::builder("SharedParams")
                .add_param(ParameterSpec::new("firstKey", TypeName::primitive("")).unwrap())
                .add_param(
                    ParameterSpec::new("secondKey", TypeName::primitive("VeryLongKeyType"))
                        .unwrap(),
                )
                .returns(vec![
                    TypeName::primitive("VeryLongKeyType"),
                    TypeName::primitive("error"),
                ])
                .body(CodeBlock::of("return firstKey, nil", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_function(
            FunSpec::builder("Transform")
                .add_generic_param(
                    GenericParamSpec::single("K")
                        .unwrap()
                        .with_bound(TypeName::primitive("comparable"))
                        .unwrap(),
                )
                .add_generic_param(
                    GenericParamSpec::single("V")
                        .unwrap()
                        .with_bound(TypeName::primitive("FirstConstraint"))
                        .unwrap()
                        .with_bound(TypeName::primitive("SecondConstraint"))
                        .unwrap(),
                )
                .add_param(
                    ParameterSpec::new(
                        "input",
                        TypeName::map(TypeName::parameter("K"), TypeName::parameter("V")),
                    )
                    .unwrap(),
                )
                .add_param(ParameterSpec::new("limit", TypeName::primitive("int")).unwrap())
                .returns(vec![
                    TypeName::slice(TypeName::parameter("V")),
                    TypeName::primitive("error"),
                ])
                .body(CodeBlock::of("return nil, nil", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_function(
            FunSpec::builder("Handle")
                .receiver(
                    ParameterSpec::new("s", TypeName::pointer(TypeName::primitive("Service")))
                        .unwrap(),
                )
                .add_param(
                    ParameterSpec::new("ctx", TypeName::importable("context", "Context")).unwrap(),
                )
                .add_param(
                    ParameterSpec::new("payload", TypeName::primitive("VeryLongRequestPayload"))
                        .unwrap(),
                )
                .returns(vec![
                    TypeName::primitive("VeryLongResponsePayload"),
                    TypeName::primitive("error"),
                ])
                .body(CodeBlock::of("return VeryLongResponsePayload{}, nil", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    assert_gofmt_file(&file, &WIDTHS);
}

#[test]
#[ignore = "requires gofmt; run scripts/check-gofmt-go.sh"]
fn structs_alignment_tags_unicode_and_multiline_fields_are_gofmt_fixed_points() {
    let lang = Go::new();

    let tagged = TypeSpec::builder("Config", TypeKind::Struct)
        .doc("Config holds application settings.")
        .add_embedded(TypeName::primitive("BaseConfig"))
        .add_field(
            FieldSpec::builder("ID", TypeName::primitive("int"))
                .tag("json:\"id\"")
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("LongHostName", TypeName::primitive("string"))
                .tag("json:\"host\" yaml:\"host\"")
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("Untagged", TypeName::primitive("bool"))
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("Port", TypeName::primitive("int"))
                .tag("json:\"port\"")
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("TimeoutSeconds", TypeName::primitive("int64"))
                .tag("json:\"timeout\"")
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("WithDoc", TypeName::primitive("string"))
                .doc("WithDoc resets column alignment.")
                .tag("json:\"doc\"")
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("Short", TypeName::primitive("int"))
                .tag("json:\"short\"")
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let multiline_and_imports = TypeSpec::builder("Pipeline", TypeKind::Struct)
        .add_field(
            FieldSpec::builder("A", TypeName::importable("alpha/pkg", "Item"))
                .tag("json:\"a\"")
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder(
                "LongMapping",
                TypeName::application(
                    TypeName::primitive("Pair"),
                    vec![
                        TypeArgument::Single(TypeName::importable("beta/pkg", "Item")),
                        TypeArgument::Single(TypeName::primitive("VeryLongValueType")),
                    ],
                ),
            )
            .tag("json:\"mapping\"")
            .build()
            .unwrap(),
        )
        .add_field(
            FieldSpec::builder("After", TypeName::primitive("string"))
                .tag("json:\"after\"")
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let unicode_fields = TypeSpec::builder("UnicodeRecord", TypeKind::Struct)
        .add_field(
            FieldSpec::builder("αβ", TypeName::primitive("int"))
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
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let file = FileSpec::builder_with("structs.go", lang)
        .header(CodeBlock::of("package structs", ()).unwrap())
        .add_type(tagged)
        .add_type(multiline_and_imports)
        .add_type(unicode_fields)
        .build()
        .unwrap();

    assert_gofmt_file(&file, &WIDTHS);
}

#[test]
#[ignore = "requires gofmt; run scripts/check-gofmt-go.sh"]
fn imports_variants_and_import_only_file_are_gofmt_fixed_points() {
    let lang = Go::new();

    let single_import = FileSpec::builder_with("single.go", lang.clone())
        .header(CodeBlock::of("package single", ()).unwrap())
        .add_import(ImportSpec::named("fmt", "Println"))
        .add_code(CodeBlock::of("func main() {\n%>fmt.Println(\"ok\")\n%<}\n", ()).unwrap())
        .build()
        .unwrap();
    assert_gofmt_file(&single_import, &WIDTHS);

    let grouped = FileSpec::builder_with("grouped.go", lang.clone())
        .header(CodeBlock::of("package grouped", ()).unwrap())
        .add_import(ImportSpec::named("fmt", "Println"))
        .add_import(ImportSpec::named_as("net/http", "Server", "httpapi"))
        .add_import(ImportSpec::wildcard("math"))
        .add_import(ImportSpec::side_effect("github.com/example/driver"))
        .add_import(ImportSpec::named("github.com/example/client", "Client"))
        .build()
        .unwrap();
    assert_gofmt_file(&grouped, &WIDTHS);

    let import_only = FileSpec::builder_with("import_only.go", lang)
        .header(CodeBlock::of("package only", ()).unwrap())
        .add_import(ImportSpec::side_effect("embed"))
        .build()
        .unwrap();
    assert_gofmt_file(&import_only, &WIDTHS);
}

#[test]
#[ignore = "requires gofmt; run scripts/check-gofmt-go.sh"]
fn quote_literals_calls_spacing_paren_blocks_and_comments_are_gofmt_fixed_points() {
    let lang = Go::new();
    let entries = vec![("Host", "\"localhost\""), ("VeryLongKey", "8080")];
    let values = vec!["firstValue", "secondVeryLongValue", "thirdValue"];
    let const_items = vec![("Alpha", "1"), ("VeryLongBeta", "2")];

    let body = sigil_quote!(Go {
        const (
            A = 1 $comment("first")
            LongConst = 2 $comment("second")
            B int = 3 $comment("typed")

            ShortUntyped = 10
            VeryLongUntyped = 20
        )

        const (
            Short = iota
            LongIota
            End
        )

        const (
            $for((name, val) in &const_items) {
                $N(*name) = $L(*val)
            }
        )

        var (
            veryLong = 2 $comment("v1")
            nested = Config{Host: $S("localhost"), VeryLongField: 42} $comment("v2")
            shortVar = 3 $comment("v3")
            longerVar = 4 $comment("v4")
        )

        var (
            a = 1
            b int = 2
            veryLongName string
        )

        type (
            Foo int $comment("foo")
            LongType = string $comment("long")
        )

        func Generic[T any, VeryLongParam comparable](firstParam int, secondVeryLongParam string, args ...string) (VeryLongResult, error) {
            cfg := Config{Host: $S("localhost"), Port: 8080}
            aligned := Config{Host: $S("localhost"), VeryLongFieldName: 8080, TimeoutSeconds: 30}
            unicodeMap := map[string]int{$S("αβ"): 1, $S("abcd"): 2, $S("中文"): 3}
            nestedCfg := Config{Host: $S("a"), LongKey: Nested{X: 1, LongInnerValue: 2, ExtraValue: 3}, Port: 80}
            dynCfg := Config{$for((k, v) in &entries; separator = ", ") { $N(*k): $L(*v) }}
            explicitTrail := Config{Host: $S("a"), Port: 80,}
            positional := []string{$for(v in &values; separator = ", ") { $L(*v) }}
            elided := []Config{{Host: $S("a")}, {Host: $S("b")}}
            arr := [...]int{1, 2, 3}
            genericVal := Generic[VeryLongFirstTypeArg, VeryLongSecondTypeArg]{}
            emptyStruct := struct{}{}
            emptyBytes := []byte{}
            var emptyIface interface{}

            s1 := arr[1:2]
            s2 := arr[:2]
            s3 := arr[1:]
            s4 := arr[:]
            s5 := arr[1:2:3]

            var ch1 chan<- int
            var ch2 <-chan int
            var ch3 chan<- <-chan int
            ch1 <- 42
            v := <-ch2

            foo(Config{Host: $S("localhost"), VeryLongOptionName: 8080})
            foo(&Config{Host: $S("localhost"), VeryLongOptionName: 8080})
            foo([]string{$S("first_very_long_entry"), $S("second_very_long_entry")})
            foo(map[string]int{$S("first_key"): 1, $S("very_long_second_key"): 2})
            bar(firstLongArgument, secondVeryLongArgument, args...)

            x := 1 $comment("short stmt")
            veryLongStatementName := 2 $comment("long stmt")

            _ = call(firstArg, $comment("arg 1") veryLongSecondArg $comment("arg 2"))
            _ = Config{Host: $S("a"), $comment("host") Timeout: 30 $comment("timeout")}
            _ = Config{Host: $S("a"), LongKey: Nested{X: 1, LongInner: 2, Extra: 3}, $comment("nested") Port: 80 $comment("port")}
            _ = []int{1, $comment("one") 2222 $comment("two")}

            _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _ = cfg, aligned, unicodeMap, nestedCfg, dynCfg, explicitTrail, positional, elided, genericVal, emptyStruct, emptyBytes, emptyIface, s1, s2, s3, s4, s5, ch3, v, x, veryLongStatementName, firstParam, secondVeryLongParam
            return VeryLongResult{}, nil
        }

        func CommentedSignature[T any, $comment("first tp") VeryLongParam comparable $comment("second tp")](a int, $comment("p1") veryLongParam string $comment("p2")) (int, $comment("r1") error $comment("r2")) {
            return a, nil
        }

        type SinglePtr[T *int,] struct{}
        type SinglePtrGeneric[T *Pair[K, V],] struct{}
        type TildePtr[T ~*int] struct{}
        type SingleBox = Box[Pair[VeryLongKeyType, VeryLongValueType]]

        func ForcedFuncPtrComma[T *int,](x T) {
            _ = x
        }

        func MakeSlice() []int {
            return nil
        }

        type Logger interface {
            Printf(format string, args ...any)
            Method(a int, $comment("p1") veryLongParam string $comment("p2")) error
        }

        const (
            isolatedA = 1
            $comment("breaks alignment")
            typedB int = 2
        )

        const (
            untypedBeforeBare = 1
            BareIdent
            typedAfterBare int = 2
        )

        var (
            aNoType = 1
            veryLongTypedOnly string
            bWithType int = 2
        )

        var (
            beforeFunc = 1
            longFunc = func() int {
                x := 1
                return x
            }
            afterFunc = 2
        )

        type (
            NestedIface interface {
                Short() string
                LongMethod(a int, b string) error
            }
            AfterIface = string
        )

        func ControlAndMapCases(v any, x Config, y Config, items []int) {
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
            if x == (Config{Host: $S("a")}) {
                _ = x
            }
            if x == y {
                _ = x
            }
            ok := x == Config{Host: $S("a")}
            neq := x != Config{Host: $S("b")}
            foo(x == Config{Host: $S("a")})
            fns := []func() int{nil}
            elidedMap := map[string]Config{"a": {Host: $S("localhost"), VeryLongField: 8080}}
            mixedFor := Config{A: 1, $for((k, v) in &entries; separator = ", ") { $N(*k): $L(*v) }}
            var recvChan <-chan <-chan int
            foo(env, Config{Host: $S("localhost"), VeryLongOptionName: 8080})
            foo(pkg.Config{Host: $S("localhost"), VeryLongOptionName: 8080})
            _, _, _, _, _, _ = ok, neq, fns, elidedMap, mixedFor, recvChan
        }
    })
    .unwrap();

    let file = FileSpec::builder_with("quoted.go", lang)
        .header(CodeBlock::of("package quoted", ()).unwrap())
        .add_code(body)
        .build()
        .unwrap();

    assert_gofmt_file(&file, &WIDTHS);
}
