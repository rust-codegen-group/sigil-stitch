use sigil_stitch::lang::dart::Dart;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::annotation_spec::AnnotationSpec;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::where_spec::{CallableParam, CallableParamPresence};

fn render_dart(block: CodeBlock, width: usize) -> String {
    FileSpec::builder_with("sample.dart", Dart::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(width)
        .unwrap()
}

#[test]
fn dart_import_only_file_and_trailing_blank_line_trimming() {
    let imports_only = FileSpec::builder_with("imports.dart", Dart::new())
        .add_import(ImportSpec::named("dart:async", "Future"))
        .add_import(ImportSpec::named("package:http/http.dart", "Client"))
        .add_import(ImportSpec::named("models/user.dart", "User"))
        .build()
        .unwrap();
    assert_eq!(
        imports_only.render(80).unwrap(),
        "import 'dart:async';\n\nimport 'package:http/http.dart';\n\nimport 'models/user.dart';\n"
    );

    let trailing_blanks = FileSpec::builder_with("trim.dart", Dart::new())
        .add_code(CodeBlock::of("final x = 1;\n\n\n", ()).unwrap())
        .build()
        .unwrap();
    assert_eq!(trailing_blanks.render(80).unwrap(), "final x = 1;\n");
}

#[test]
fn dart_empty_bodies_collapse_to_single_line_braces() {
    let empty_class = TypeSpec::builder("Empty", TypeKind::Class).build().unwrap();
    let empty_abstract = TypeSpec::builder("EmptyAbs", TypeKind::Class)
        .is_abstract()
        .build()
        .unwrap();
    let empty_fn = FunSpec::builder("noop")
        .returns(vec![TypeName::primitive("void")])
        .body(CodeBlock::builder().build().unwrap())
        .build()
        .unwrap();

    let rendered = FileSpec::builder_with("empty.dart", Dart::new())
        .add_type(empty_class)
        .add_type(empty_abstract)
        .add_function(empty_fn)
        .build()
        .unwrap()
        .render(80)
        .unwrap();

    assert_eq!(
        rendered,
        "class Empty {}\n\n\
         abstract class EmptyAbs {}\n\n\
         void noop() {}\n"
    );
}

#[test]
fn dart_type_names_wrap_without_trailing_commas_on_generics_and_with_commas_on_tuples_and_callables()
 {
    let dart = Dart::new();

    let map_ty = TypeName::map(
        TypeName::primitive("VeryLongKeyType"),
        TypeName::array(TypeName::primitive("VeryLongValueType")),
    );
    assert_eq!(
        CodeBlock::of("%T", map_ty.clone())
            .unwrap()
            .render_standalone(&dart, 80)
            .unwrap(),
        "Map<VeryLongKeyType, List<VeryLongValueType>>"
    );
    assert_eq!(
        CodeBlock::of("%T", map_ty)
            .unwrap()
            .render_standalone(&dart, 32)
            .unwrap(),
        "Map<\n  VeryLongKeyType,\n  List<VeryLongValueType>\n>"
    );

    let single_tuple = TypeName::tuple(vec![TypeName::primitive("VeryLongRecordItem")]);
    assert_eq!(
        CodeBlock::of("%T", single_tuple.clone())
            .unwrap()
            .render_standalone(&dart, 40)
            .unwrap(),
        "(VeryLongRecordItem,)"
    );
    assert_eq!(
        CodeBlock::of("%T", single_tuple)
            .unwrap()
            .render_standalone(&dart, 15)
            .unwrap(),
        "(\n  VeryLongRecordItem,\n)"
    );

    let pair_tuple = TypeName::tuple(vec![
        TypeName::primitive("FirstRecordType"),
        TypeName::primitive("SecondRecordType"),
    ]);
    assert_eq!(
        CodeBlock::of("%T", pair_tuple.clone())
            .unwrap()
            .render_standalone(&dart, 60)
            .unwrap(),
        "(FirstRecordType, SecondRecordType)"
    );
    assert_eq!(
        CodeBlock::of("%T", pair_tuple)
            .unwrap()
            .render_standalone(&dart, 24)
            .unwrap(),
        "(\n  FirstRecordType,\n  SecondRecordType,\n)"
    );

    let callable = TypeName::callable(
        vec![
            CallableParam::Single {
                name: None,
                type_name: TypeName::primitive("VeryLongFirstType"),
                presence: CallableParamPresence::Required,
            },
            CallableParam::Single {
                name: None,
                type_name: TypeName::primitive("VeryLongSecondType"),
                presence: CallableParamPresence::Required,
            },
        ],
        vec![TypeName::primitive("VeryLongReturnType")],
    );
    assert_eq!(
        CodeBlock::of("%T", callable.clone())
            .unwrap()
            .render_standalone(&dart, 90)
            .unwrap(),
        "VeryLongReturnType Function(VeryLongFirstType, VeryLongSecondType)"
    );
    assert_eq!(
        CodeBlock::of("%T", callable.clone())
            .unwrap()
            .render_standalone(&dart, 36)
            .unwrap(),
        "VeryLongReturnType Function(\n  VeryLongFirstType,\n  VeryLongSecondType,\n)"
    );
    assert_eq!(
        CodeBlock::of("%T", TypeName::optional(callable))
            .unwrap()
            .render_standalone(&dart, 90)
            .unwrap(),
        "VeryLongReturnType Function(VeryLongFirstType, VeryLongSecondType)?"
    );
}

#[test]
fn dart_type_parameter_bound_break_threshold_and_typedef_wrapping() {
    let short_param = TypeSpec::builder("Box", TypeKind::Class)
        .add_generic_param(
            GenericParamSpec::single("Key")
                .unwrap()
                .with_bound(TypeName::primitive("VeryLongBoundTypeName"))
                .unwrap(),
        )
        .build()
        .unwrap();
    let long_param = TypeSpec::builder("Box", TypeKind::Class)
        .add_generic_param(
            GenericParamSpec::single("KeyType")
                .unwrap()
                .with_bound(TypeName::primitive("VeryLongBoundTypeName"))
                .unwrap(),
        )
        .build()
        .unwrap();

    let rendered_short = FileSpec::builder_with("short.dart", Dart::new())
        .add_type(short_param)
        .build()
        .unwrap()
        .render(32)
        .unwrap();
    assert_eq!(
        rendered_short,
        "class Box<\n  Key extends VeryLongBoundTypeName\n> {}\n"
    );

    let rendered_long = FileSpec::builder_with("long.dart", Dart::new())
        .add_type(long_param)
        .build()
        .unwrap()
        .render(32)
        .unwrap();
    assert_eq!(
        rendered_long,
        "class Box<\n  KeyType\n      extends VeryLongBoundTypeName\n> {}\n"
    );

    let alias = TypeSpec::builder("VeryLongAliasName", TypeKind::TypeAlias)
        .add_generic_param(GenericParamSpec::single("T").unwrap())
        .extends(TypeName::map(
            TypeName::primitive("String"),
            TypeName::primitive("T"),
        ))
        .build()
        .unwrap();
    let rendered_alias = FileSpec::builder_with("alias.dart", Dart::new())
        .add_type(alias)
        .build()
        .unwrap();
    assert_eq!(
        rendered_alias.render(80).unwrap(),
        "typedef VeryLongAliasName<T> = Map<String, T>;\n"
    );
    assert_eq!(
        rendered_alias.render(38).unwrap(),
        "typedef VeryLongAliasName<T> =\n    Map<String, T>;\n"
    );
}

#[test]
fn dart_enums_render_inline_multiline_and_with_members() {
    let simple = TypeSpec::builder("Color", TypeKind::Enum)
        .add_variant(EnumVariantSpec::new("red").unwrap())
        .add_variant(EnumVariantSpec::new("green").unwrap())
        .add_variant(EnumVariantSpec::new("blue").unwrap())
        .build()
        .unwrap();
    let file = FileSpec::builder_with("color.dart", Dart::new())
        .add_type(simple)
        .build()
        .unwrap();
    assert_eq!(
        file.render(80).unwrap(),
        "enum Color { red, green, blue }\n"
    );
    assert_eq!(
        file.render(24).unwrap(),
        "enum Color {\n  red,\n  green,\n  blue,\n}\n"
    );

    let with_extra = TypeSpec::builder("Status", TypeKind::Enum)
        .add_variant(EnumVariantSpec::new("open").unwrap())
        .add_variant(
            EnumVariantSpec::builder("closed")
                .annotate(AnnotationSpec::new("deprecated"))
                .build()
                .unwrap(),
        )
        .extra_member(
            sigil_quote!(Dart {
                bool isClosed() {
                    return this == closed;
                }
            })
            .unwrap(),
        )
        .build()
        .unwrap();
    let rendered = FileSpec::builder_with("status.dart", Dart::new())
        .add_type(with_extra)
        .build()
        .unwrap()
        .render(80)
        .unwrap();
    assert_eq!(
        rendered,
        "enum Status {\n  open,\n  @deprecated\n  closed;\n\n  bool isClosed() {\n    return this == closed;\n  }\n}\n"
    );
}

#[test]
fn dart_quoted_mixed_params_cascades_switch_and_try_on_catch_finally() {
    let mixed = sigil_quote!(Dart {
        class Client {
            void connect(String url, {required String host, int port = 8080}) {}
            void fetch(String host, int port, [int? retries, String? label]) {}
        }
    })
    .unwrap();
    assert_eq!(
        render_dart(mixed.clone(), 80),
        "class Client {\n  void connect(String url, {required String host, int port = 8080}) {}\n  void fetch(String host, int port, [int? retries, String? label]) {}\n}\n"
    );
    assert_eq!(
        render_dart(mixed, 42),
        "class Client {\n  void connect(\n    String url, {\n    required String host,\n    int port = 8080,\n  }) {}\n  void fetch(\n    String host,\n    int port, [\n    int? retries,\n    String? label,\n  ]) {}\n}\n"
    );

    let cascades = sigil_quote!(Dart {
        final one = StringBuffer()..write("hello");
        final two = StringBuffer()..write("hello")..write(" world");
        final opt = maybeBuf?..write("a");
    })
    .unwrap();
    assert_eq!(
        render_dart(cascades.clone(), 80),
        "final one = StringBuffer()..write(\"hello\");\n\
         final two = StringBuffer()\n  ..write(\"hello\")\n  ..write(\" world\");\n\
         final opt = maybeBuf?..write(\"a\");\n"
    );
    assert_eq!(
        render_dart(cascades, 32),
        "final one = StringBuffer()\n  ..write(\"hello\");\n\
         final two = StringBuffer()\n  ..write(\"hello\")\n  ..write(\" world\");\n\
         final opt = maybeBuf\n  ?..write(\"a\");\n"
    );

    let control = sigil_quote!(Dart {
        final label = switch (code) {
            0 => "zero",
            _ => "other",
        };
        switch (code) {
            case 0:
                handleZero();
                break;
            default:
                handleOther();
        }
        try {
            work();
        } on FormatException {
            bad();
        } on Exception catch (e, s) {
            log(e, s);
        } catch (e) {
            fallback(e);
        } finally {
            done();
        }
        do {
            step();
        } while (more());
    })
    .unwrap();
    assert_eq!(
        render_dart(control, 80),
        "final label = switch (code) {\n  0 => \"zero\",\n  _ => \"other\",\n};\n\
         switch (code) {\n  case 0:\n    handleZero();\n    break;\n  default:\n    handleOther();\n}\n\
         try {\n  work();\n} on FormatException {\n  bad();\n} on Exception catch (e, s) {\n  log(e, s);\n} catch (e) {\n  fallback(e);\n} finally {\n  done();\n}\n\
         do {\n  step();\n} while (more());\n"
    );
}

#[test]
fn dart_quoted_spread_generators_operators_and_generics_for_loop_cap() {
    let type_args = [
        TypeName::primitive("FirstVeryLongType"),
        TypeName::primitive("SecondVeryLongType"),
    ];
    let block = sigil_quote!(Dart {
        final xs = [1, ...a, ...?b];
        final m = <String, Object>{"a": 1};
        final g = make<$for(t in &type_args; separator = ", ", trailing = true) { $T(t.clone()) }>();
        final t = cond ? a?[0] : b;
        final u = cond ? x as int? : null;
        Stream<int> gen() async* {
            yield* other();
        }
        Iterable<int> syncGen() sync* {
            yield 1;
        }
        bool operator ==(Object other) => identical(this, other);
        void operator []=(int i, int v) {}
    })
    .unwrap();

    assert_eq!(
        render_dart(block, 36),
        "final xs = [1, ...a, ...?b];\n\
         final m = <String, Object>{\"a\": 1};\n\
         final g =\n    make<\n      FirstVeryLongType,\n      SecondVeryLongType\n    >();\n\
         final t = cond ? a?[0] : b;\n\
         final u = cond ? x as int? : null;\n\
         Stream<int> gen() async* {\n  yield* other();\n}\n\
         Iterable<int> syncGen() sync* {\n  yield 1;\n}\n\
         bool operator ==(Object other) =>\n    identical(this, other);\n\
         void operator []=(int i, int v) {}\n"
    );
}

#[test]
fn dart_generics_typedefs_fields_interfaces_and_arrow_collections_cover_layout_branches() {
    // Typedef with Callable and Tuple targets (block-like wrapping preference).
    let cb_alias = TypeSpec::builder("LongCallbackAlias", TypeKind::TypeAlias)
        .add_generic_param(GenericParamSpec::single("FirstArg").unwrap())
        .add_generic_param(GenericParamSpec::single("SecondArg").unwrap())
        .extends(TypeName::callable(
            vec![
                CallableParam::Single {
                    name: None,
                    type_name: TypeName::primitive("FirstArg"),
                    presence: CallableParamPresence::Required,
                },
                CallableParam::Single {
                    name: None,
                    type_name: TypeName::primitive("SecondArg"),
                    presence: CallableParamPresence::Required,
                },
            ],
            vec![TypeName::primitive("bool")],
        ))
        .build()
        .unwrap();
    let tuple_alias = TypeSpec::builder("LongTupleAlias", TypeKind::TypeAlias)
        .add_generic_param(GenericParamSpec::single("A").unwrap())
        .add_generic_param(GenericParamSpec::single("B").unwrap())
        .extends(TypeName::tuple(vec![
            TypeName::primitive("A"),
            TypeName::primitive("B"),
        ]))
        .build()
        .unwrap();

    // Generic classes exercising extends-only, implements-only, extends+implements,
    // empty interface, untyped parameter, static generic method, zero-param generic
    // function, block-like field initializer, and opaque multiline field initializer.
    let ext_only = TypeSpec::builder("ChildBox", TypeKind::Class)
        .add_generic_param(GenericParamSpec::single("T").unwrap())
        .extends(TypeName::primitive("BaseBox"))
        .build()
        .unwrap();
    let imp_only = TypeSpec::builder("ImplBox", TypeKind::Class)
        .add_generic_param(GenericParamSpec::single("T").unwrap())
        .implements(TypeName::primitive("Printable"))
        .build()
        .unwrap();
    let both_supers = TypeSpec::builder("FullBox", TypeKind::Class)
        .add_generic_param(GenericParamSpec::single("T").unwrap())
        .extends(TypeName::primitive("BaseBox"))
        .implements(TypeName::primitive("Printable"))
        .add_field(
            FieldSpec::builder("items", TypeName::array(TypeName::primitive("String")))
                .is_readonly()
                .initializer(
                    sigil_quote!(Dart {
                        [$S("alpha"), $S("beta"), $S("gamma")]
                    })
                    .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("raw", TypeName::primitive("String"))
                .is_readonly()
                .initializer(
                    CodeBlock::of(
                        "%V",
                        (sigil_stitch::code_block::VerbatimStrArg(
                            "line1\nline2".to_owned(),
                        ),),
                    )
                    .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("create")
                .is_static()
                .add_generic_param(GenericParamSpec::single("U").unwrap())
                .returns(vec![TypeName::primitive("U")])
                .body(CodeBlock::of("throw UnimplementedError();", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("untyped")
                .add_generic_param(GenericParamSpec::single("V").unwrap())
                .add_param(ParameterSpec::new("x", TypeName::primitive("")).unwrap())
                .body(CodeBlock::of("return x;", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    let empty_iface = TypeSpec::builder("Marker", TypeKind::Interface)
        .build()
        .unwrap();

    let rendered = FileSpec::builder_with("branches.dart", Dart::new())
        .add_type(cb_alias)
        .add_type(tuple_alias)
        .add_type(ext_only)
        .add_type(imp_only)
        .add_type(both_supers)
        .add_type(empty_iface)
        .build()
        .unwrap()
        .render(52)
        .unwrap();

    assert!(rendered.contains("typedef LongCallbackAlias<FirstArg, SecondArg> ="));
    assert!(rendered.contains("typedef LongTupleAlias<A, B> = (A, B);"));
    assert!(rendered.contains("class ChildBox<T> extends BaseBox {}"));
    assert!(rendered.contains("class ImplBox<T> implements Printable {}"));
    assert!(rendered.contains("abstract class Marker {}"));
    assert!(rendered.contains("static U create<U>() {"));
    assert!(rendered.contains("untyped<V>(x) {"));
    assert!(rendered.contains("'line1\nline2';"));

    // Quoted arrow collection RHS (`__sigil_attached_block_arrow_rhs`) and
    // mixed parameters with explicit trailing comma + inline comment.
    let quoted = sigil_quote!(Dart {
        List<String> values() => ["firstItem", "secondItem", "thirdItem"];
        void withComma(String url, {required String host,}) {}
        void withNote(String url, {required String host $comment("note")}) {}
    })
    .unwrap();
    let out = render_dart(quoted, 36);
    assert_eq!(
        out,
        "List<String> values() => [\n  \"firstItem\",\n  \"secondItem\",\n  \"thirdItem\",\n];\n\
         void withComma(\n  String url, {\n  required String host,\n}) {}\n\
         void withNote(\n  String url, {\n  required String host, // note\n}) {}\n"
    );
}

#[test]
fn dart_extends_implements_wrapping_and_cascade_semantics() {
    let admin = TypeSpec::builder("AdminService", TypeKind::Class)
        .extends(TypeName::primitive("BaseService"))
        .implements(TypeName::primitive("Authenticatable"))
        .implements(TypeName::primitive("Serializable"))
        .build()
        .unwrap();
    let admin_file = FileSpec::builder_with("admin.dart", Dart::new())
        .add_type(admin)
        .build()
        .unwrap();
    assert_eq!(
        admin_file.render(80).unwrap(),
        "class AdminService extends BaseService\n    implements Authenticatable, Serializable {}\n"
    );
    assert_eq!(
        admin_file.render(42).unwrap(),
        "class AdminService extends BaseService\n    implements\n        Authenticatable,\n        Serializable {}\n"
    );

    let long_extends = TypeSpec::builder("Foo", TypeKind::Class)
        .extends(TypeName::primitive("VeryLongSuperclassNameThatOverflows"))
        .implements(TypeName::primitive("I1"))
        .implements(TypeName::primitive("I2"))
        .build()
        .unwrap();
    let long_file = FileSpec::builder_with("long.dart", Dart::new())
        .add_type(long_extends)
        .build()
        .unwrap();
    assert_eq!(
        long_file.render(40).unwrap(),
        "class Foo\n    extends\n        VeryLongSuperclassNameThatOverflows\n    implements I1, I2 {}\n"
    );
    assert_eq!(
        long_file.render(60).unwrap(),
        "class Foo extends VeryLongSuperclassNameThatOverflows\n    implements I1, I2 {}\n"
    );
}

#[test]
fn dart_quoted_calls_arrow_maps_mixed_for_switch_meta_and_edge_cases() {
    // 1. Bare/method calls with trailing map/list hug instead of misrouting to DartMixedParams.
    let calls = sigil_quote!(Dart {
        client.post(endpointUrl, {"host": "localhost", "port": 8080});
        foo(a, [firstItem, secondItem, thirdItem]);
    })
    .unwrap();
    assert_eq!(
        render_dart(calls.clone(), 40),
        "client.post(endpointUrl, {\n  \"host\": \"localhost\",\n  \"port\": 8080,\n});\n\
         foo(a, [\n  firstItem,\n  secondItem,\n  thirdItem,\n]);\n"
    );
    assert_eq!(
        render_dart(calls, 25),
        "client.post(\n  endpointUrl,\n  {\n    \"host\": \"localhost\",\n    \"port\": 8080,\n  },\n);\n\
         foo(a, [\n  firstItem,\n  secondItem,\n  thirdItem,\n]);\n"
    );

    // 2. Multiline arrow map literal preserves `;`, nested `=> {}` and `{...{}}`, `??=` closure.
    let arrows = sigil_quote!(Dart {
        Map<String, int> foo() => {
            "a": 1,
            "b": 2,
        };
        final mapped = items.map((x) => {"firstKey": x, "secondKey": y});
        final spread = {...{"alphaEntry", "betaEntry", "gammaEntry"}};
        callback ??= (int x) {
            work(x);
        };
    })
    .unwrap();
    assert_eq!(
        render_dart(arrows, 40),
        "Map<String, int> foo() => {\n  \"a\": 1,\n  \"b\": 2,\n};\n\
         final mapped = items.map(\n  (x) => {\n    \"firstKey\": x,\n    \"secondKey\": y,\n  },\n);\n\
         final spread = {\n  ...{\n    \"alphaEntry\",\n    \"betaEntry\",\n    \"gammaEntry\",\n  },\n};\n\
         callback ??= (int x) {\n  work(x);\n};\n"
    );

    // 3. `$for` inside mixed params, `$for`/`$if` case blocks after an earlier `case:`,
    //    `case 0: $comment(...)`, `class Box<T>{}`, `Pair(...) : _a = a, _b = b;`,
    //    collection-if `<String>{...}`, single-field records with `?`, and cascades after `=`/`=>`.
    let pos = [("String", "url"), ("int", "port")];
    let opt = [("bool", "tls"), ("int", "timeout")];
    let extra = ["2", "3"];
    let flag = true;
    let misc = sigil_quote!(Dart {
        void mixed($for((t, n) in &pos; separator = ", ") { $N(*t) $N(*n) }, {$for((t, n) in &opt; separator = ", ") { required $N(*t) $N(*n) }}) {}
        switch (code) {
            case 0: $comment("zero")
                return 0;
            $for(n in &extra) {
                case $L(*n):
                    return $L(*n);
            }
            $if(flag) {
                case 4:
                    return 4;
            }
            default: $comment("other")
                return -1;
        }
        class Box<T>{}
        Pair(int a, int b) : _a = a, _b = b;
        final xs = [if (cond) <String>{"alpha", "beta"}];
        final r1 = (name: user?.name);
        final r2 = (host: maybe ?? "x");
        final veryLongVariableName = StringBuffer()..write("a")..write("b");
        StringBuffer buildBuf() => StringBuffer()..write("a")..write("b");
    })
    .unwrap();
    assert_eq!(
        render_dart(misc, 40),
        "void mixed(\n  String url,\n  int port, {\n  required bool tls,\n  required int timeout,\n}) {}\n\
         switch (code) {\n  case 0: // zero\n    return 0;\n  case 2:\n    return 2;\n  case 3:\n    return 3;\n  case 4:\n    return 4;\n  default: // other\n    return -1;\n}\n\
         class Box<T> {}\n\
         Pair(int a, int b) : _a = a, _b = b;\n\
         final xs = [\n  if (cond) <String>{\"alpha\", \"beta\"},\n];\n\
         final r1 = (name: user?.name);\n\
         final r2 = (host: maybe ?? \"x\");\n\
         final veryLongVariableName =\n    StringBuffer()\n      ..write(\"a\")\n      ..write(\"b\");\n\
         StringBuffer buildBuf() =>\n    StringBuffer()\n      ..write(\"a\")\n      ..write(\"b\");\n"
    );
}
