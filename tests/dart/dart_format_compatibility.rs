use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use sigil_stitch::lang::dart::Dart;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::annotation_spec::AnnotationSpec;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};

const DECLARATION_WIDTHS: [usize; 6] = [40, 45, 50, 60, 80, 100];
const QUOTED_WIDTHS: [usize; 3] = [60, 80, 100];
const QUOTED_NARROW_AND_STANDARD_WIDTHS: [usize; 4] = [40, 60, 80, 100];

fn dart_bin_path() -> PathBuf {
    if let Ok(path) = std::env::var("SIGIL_DART_BIN")
        && !path.is_empty()
    {
        return PathBuf::from(path);
    }
    let cache_root = std::env::var("XDG_CACHE_HOME")
        .ok()
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var("HOME").expect("HOME or SIGIL_DART_BIN must be set"))
                .join(".cache")
        });
    cache_root
        .join("sigil-stitch")
        .join("dart-3.14.5")
        .join("dart-sdk")
        .join("bin")
        .join("dart")
}

fn run_dart_format(source: &str, width: usize) -> Output {
    let dart = dart_bin_path();
    assert!(
        dart.is_file(),
        "Dart SDK 3.14.5 binary not found at {}; run scripts/check-dart-format-dart.sh",
        dart.display()
    );
    let mut child = Command::new(&dart)
        .arg("format")
        .arg("--output=show")
        .arg("--summary=none")
        .arg("--show=none")
        .arg("--language-version=3.14")
        .arg(format!("--page-width={width}"))
        .arg("--stdin-name=sample.dart")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn dart format 3.14.5");
    child
        .stdin
        .take()
        .expect("dart format stdin pipe")
        .write_all(source.as_bytes())
        .expect("write Dart source to dart format stdin");
    child.wait_with_output().expect("wait for dart format")
}

fn assert_dart_format_fixed_point(source: &str, filename: &str, width: usize) {
    let output = run_dart_format(source, width);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let formatted = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stderr.is_empty(),
        "dart format failed on {filename} at width {width} (status={:?}):\nstderr:\n{stderr}\ninput:\n{source}",
        output.status
    );
    assert_eq!(
        formatted, source,
        "dart format changed {filename} at width {width}:\n--- expected (generated) ---\n{source}\n--- dart format output ---\n{formatted}"
    );
}

fn assert_dart_format_widths(widths: &[usize], build_file: impl Fn(Dart) -> FileSpec) {
    let file = build_file(Dart::new());
    for &width in widths {
        let rendered = file.render(width).unwrap();
        assert_dart_format_fixed_point(&rendered, file.filename(), width);
    }
}

#[test]
#[ignore = "requires Dart SDK 3.14.5; run scripts/check-dart-format-dart.sh"]
fn type_names_and_fields_are_dart_format_fixed_points() {
    assert_dart_format_widths(&DECLARATION_WIDTHS, |lang| {
        let simple_map = TypeName::map(
            TypeName::primitive("VeryLongKeyTypeName"),
            TypeName::primitive("VeryLongValueTypeName"),
        );
        let nested_map = TypeName::map(
            TypeName::primitive("VeryLongKeyTypeName"),
            TypeName::array(TypeName::primitive("VeryLongValueTypeName")),
        );
        let list_of_app = TypeName::array(TypeName::application(
            TypeName::primitive("Envelope"),
            vec![
                TypeArgument::Single(TypeName::primitive("FirstPayloadType")),
                TypeArgument::Single(TypeName::primitive("SecondPayloadType")),
            ],
        ));
        let empty_record = TypeName::tuple(vec![]);
        let single_record = TypeName::tuple(vec![TypeName::primitive("VeryLongSingleRecordItem")]);
        let pair_record = TypeName::tuple(vec![
            TypeName::primitive("VeryLongFirstRecordElement"),
            TypeName::primitive("VeryLongSecondRecordElement"),
        ]);
        let opt_pair = TypeName::optional(pair_record.clone());
        let callable_type = TypeName::callable(
            vec![
                CallableParam::Single {
                    name: None,
                    type_name: TypeName::primitive("VeryLongFirstParamType"),
                    presence: CallableParamPresence::Required,
                },
                CallableParam::Single {
                    name: None,
                    type_name: TypeName::primitive("VeryLongSecondParamType"),
                    presence: CallableParamPresence::Required,
                },
            ],
            vec![TypeName::primitive("VeryLongReturnTypeName")],
        );
        let opt_callable = TypeName::optional(callable_type.clone());
        let nested_callable = TypeName::callable(
            vec![CallableParam::Single {
                name: None,
                type_name: TypeName::primitive("int"),
                presence: CallableParamPresence::Required,
            }],
            vec![simple_map.clone()],
        );

        let holder = TypeSpec::builder("TypeHolder", TypeKind::Class)
            .add_field(
                FieldSpec::builder("simpleMap", simple_map)
                    .is_readonly()
                    .initializer(sigil_quote!(Dart { const {} }).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("nestedMap", nested_map)
                    .is_readonly()
                    .initializer(sigil_quote!(Dart { const {} }).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("envelopes", list_of_app)
                    .is_readonly()
                    .initializer(sigil_quote!(Dart { const [] }).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("unit", empty_record)
                    .is_readonly()
                    .initializer(CodeBlock::of("()", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("single", single_record)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("pair", pair_record)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("optPair", opt_pair)
                    .is_readonly()
                    .initializer(CodeBlock::of("null", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("handler", callable_type)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("optHandler", opt_callable)
                    .is_readonly()
                    .initializer(CodeBlock::of("null", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("factoryFn", nested_callable)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder(
                    "longBlockInit",
                    TypeName::array(TypeName::primitive("String")),
                )
                .is_readonly()
                .initializer(
                    sigil_quote!(Dart {
                        [$S("alphaEntry"), $S("betaEntry"), $S("gammaEntry")]
                    })
                    .unwrap(),
                )
                .build()
                .unwrap(),
            )
            .add_field(
                FieldSpec::builder("longCallInit", TypeName::primitive("String"))
                    .is_readonly()
                    .initializer(
                        sigil_quote!(Dart {
                            buildIdentifier(firstLongSegment, secondLongSegment)
                        })
                        .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("staticConst", TypeName::primitive("int"))
                    .is_static()
                    .is_readonly()
                    .initializer(CodeBlock::of("42", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("veryLongFieldIdentifierName", TypeName::primitive("String"))
                    .initializer(CodeBlock::of("veryLongDefaultValueIdentifier", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        FileSpec::builder_with("types_and_fields.dart", lang)
            .add_type(holder)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires Dart SDK 3.14.5; run scripts/check-dart-format-dart.sh"]
fn declarations_typedefs_and_enums_are_dart_format_fixed_points() {
    assert_dart_format_widths(&DECLARATION_WIDTHS, |lang| {
        let short_alias = TypeSpec::builder("UserId", TypeKind::TypeAlias)
            .extends(TypeName::primitive("String"))
            .build()
            .unwrap();

        let generic_alias = TypeSpec::builder("ResultMap", TypeKind::TypeAlias)
            .add_generic_param(GenericParamSpec::single("K").unwrap())
            .add_generic_param(GenericParamSpec::single("V").unwrap())
            .extends(TypeName::map(
                TypeName::primitive("K"),
                TypeName::array(TypeName::primitive("V")),
            ))
            .build()
            .unwrap();

        let long_alias = TypeSpec::builder("VeryLongCallbackTypeAliasName", TypeKind::TypeAlias)
            .add_generic_param(GenericParamSpec::single("FirstParam").unwrap())
            .add_generic_param(GenericParamSpec::single("SecondParam").unwrap())
            .extends(TypeName::callable(
                vec![
                    CallableParam::Single {
                        name: None,
                        type_name: TypeName::primitive("FirstParam"),
                        presence: CallableParamPresence::Required,
                    },
                    CallableParam::Single {
                        name: None,
                        type_name: TypeName::primitive("SecondParam"),
                        presence: CallableParamPresence::Required,
                    },
                ],
                vec![TypeName::primitive("bool")],
            ))
            .build()
            .unwrap();

        let empty_class = TypeSpec::builder("Empty", TypeKind::Class).build().unwrap();

        let empty_abstract = TypeSpec::builder("EmptyAbstract", TypeKind::Class)
            .is_abstract()
            .build()
            .unwrap();

        let bounded_class = TypeSpec::builder("Repository", TypeKind::Class)
            .annotate(AnnotationSpec::new("immutable"))
            .doc("Generic repository with long bounds.")
            .add_generic_param(
                GenericParamSpec::single("T")
                    .unwrap()
                    .with_bound(TypeName::primitive("Comparable"))
                    .unwrap(),
            )
            .add_generic_param(
                GenericParamSpec::single("VeryLongEntityType")
                    .unwrap()
                    .with_bound(TypeName::primitive("SerializableRecord"))
                    .unwrap(),
            )
            .extends(TypeName::primitive("BaseRepository"))
            .implements(TypeName::primitive("ReadableStore"))
            .implements(TypeName::primitive("WritableStore"))
            .implements(TypeName::primitive("CloseableResource"))
            .add_field(
                FieldSpec::builder("name", TypeName::primitive("String"))
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let empty_with_supers = TypeSpec::builder("MarkerService", TypeKind::Class)
            .extends(TypeName::primitive("BaseService"))
            .implements(TypeName::primitive("Authenticatable"))
            .implements(TypeName::primitive("Serializable"))
            .build()
            .unwrap();

        let long_extends = TypeSpec::builder("Foo", TypeKind::Class)
            .extends(TypeName::primitive("VeryLongSuperclassNameThatOverflows"))
            .build()
            .unwrap();

        let generic_extends = TypeSpec::builder("GenericChild", TypeKind::Class)
            .add_generic_param(GenericParamSpec::single("T").unwrap())
            .extends(TypeName::application(
                TypeName::primitive("BaseRepo"),
                vec![
                    TypeArgument::Single(TypeName::primitive("FirstArg")),
                    TypeArgument::Single(TypeName::primitive("SecondArg")),
                ],
            ))
            .implements(TypeName::primitive("I1"))
            .implements(TypeName::primitive("I2"))
            .build()
            .unwrap();

        let very_long_generic_extends = TypeSpec::builder("DeepChild", TypeKind::Class)
            .extends(TypeName::application(
                TypeName::primitive("BaseRepo"),
                vec![
                    TypeArgument::Single(TypeName::primitive("FirstVeryLongArg")),
                    TypeArgument::Single(TypeName::primitive("SecondVeryLongArg")),
                ],
            ))
            .build()
            .unwrap();

        let short_enum = TypeSpec::builder("Color", TypeKind::Enum)
            .doc("Primary palette.")
            .add_variant(EnumVariantSpec::new("red").unwrap())
            .add_variant(EnumVariantSpec::new("green").unwrap())
            .add_variant(EnumVariantSpec::new("blue").unwrap())
            .build()
            .unwrap();

        let long_enum = TypeSpec::builder("HttpResponseCategory", TypeKind::Enum)
            .add_variant(EnumVariantSpec::new("informationalResponse").unwrap())
            .add_variant(EnumVariantSpec::new("successfulResponse").unwrap())
            .add_variant(EnumVariantSpec::new("redirectionResponse").unwrap())
            .add_variant(EnumVariantSpec::new("clientErrorResponse").unwrap())
            .build()
            .unwrap();

        let annotated_enum = TypeSpec::builder("Priority", TypeKind::Enum)
            .add_variant(
                EnumVariantSpec::builder("low")
                    .doc("Low urgency.")
                    .build()
                    .unwrap(),
            )
            .add_variant(
                EnumVariantSpec::builder("high")
                    .annotate(AnnotationSpec::new("deprecated"))
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let rich_enum = TypeSpec::builder("Status", TypeKind::Enum)
            .add_variant(EnumVariantSpec::new("pending").unwrap())
            .add_variant(EnumVariantSpec::new("active").unwrap())
            .add_variant(EnumVariantSpec::new("closed").unwrap())
            .extra_member(
                sigil_quote!(Dart {
                    bool isDone() {
                        return this == closed;
                    }
                })
                .unwrap(),
            )
            .build()
            .unwrap();

        FileSpec::builder_with("declarations.dart", lang)
            .add_type(short_alias)
            .add_type(generic_alias)
            .add_type(long_alias)
            .add_type(empty_class)
            .add_type(empty_abstract)
            .add_type(bounded_class)
            .add_type(empty_with_supers)
            .add_type(long_extends)
            .add_type(generic_extends)
            .add_type(very_long_generic_extends)
            .add_type(short_enum)
            .add_type(long_enum)
            .add_type(annotated_enum)
            .add_type(rich_enum)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires Dart SDK 3.14.5; run scripts/check-dart-format-dart.sh"]
fn functions_methods_and_constructors_are_dart_format_fixed_points() {
    assert_dart_format_widths(&DECLARATION_WIDTHS, |lang| {
        let noop = FunSpec::builder("noop")
            .returns(vec![TypeName::primitive("void")])
            .body(CodeBlock::builder().build().unwrap())
            .build()
            .unwrap();

        let generic_fn = FunSpec::builder("transformValues")
            .add_generic_param(
                GenericParamSpec::single("T")
                    .unwrap()
                    .with_bound(TypeName::primitive("Comparable"))
                    .unwrap(),
            )
            .add_generic_param(GenericParamSpec::single("U").unwrap())
            .add_param(ParameterSpec::new("firstItem", TypeName::primitive("T")).unwrap())
            .add_param(ParameterSpec::new("secondItem", TypeName::primitive("U")).unwrap())
            .returns(vec![TypeName::map(
                TypeName::primitive("T"),
                TypeName::primitive("U"),
            )])
            .body(CodeBlock::of("return {firstItem: secondItem};", ()).unwrap())
            .build()
            .unwrap();

        let async_fn = FunSpec::builder("fetchPayload")
            .is_async()
            .add_param(ParameterSpec::new("endpointUrl", TypeName::primitive("String")).unwrap())
            .add_param(ParameterSpec::new("retryBudget", TypeName::primitive("int")).unwrap())
            .returns(vec![TypeName::application(
                TypeName::primitive("Future"),
                vec![TypeArgument::Single(TypeName::primitive("String"))],
            )])
            .body(CodeBlock::of("return endpointUrl;", ()).unwrap())
            .build()
            .unwrap();

        let service = TypeSpec::builder("ApiClient", TypeKind::Class)
            .extends(TypeName::primitive("BaseClient"))
            .add_field(
                FieldSpec::builder("baseUrl", TypeName::primitive("String"))
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("ApiClient")
                    .is_constructor()
                    .add_param(
                        ParameterSpec::new("baseUrl", TypeName::primitive("String")).unwrap(),
                    )
                    .delegation(sigil_quote!(Dart { super(baseUrl) }).unwrap())
                    .body(CodeBlock::of("this.baseUrl = baseUrl;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("ApiClient.withOptions")
                    .is_constructor()
                    .add_param(
                        ParameterSpec::new("firstOption", TypeName::primitive("String")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("secondOption", TypeName::primitive("String")).unwrap(),
                    )
                    .delegation(
                        sigil_quote!(Dart {
                            super(firstOption, secondOption, $S("defaultChannel"))
                        })
                        .unwrap(),
                    )
                    .body(CodeBlock::builder().build().unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("ApiClient.empty")
                    .is_constructor()
                    .delegation(
                        sigil_quote!(Dart {
                            super(firstLongDefaultArg, secondLongDefaultArg)
                        })
                        .unwrap(),
                    )
                    .body(CodeBlock::builder().build().unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("createDefault")
                    .is_static()
                    .returns(vec![TypeName::primitive("ApiClient")])
                    .body(
                        sigil_quote!(Dart {
                            return ApiClient($S("https://example.com"));
                        })
                        .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("toString")
                    .is_override()
                    .returns(vec![TypeName::primitive("String")])
                    .body(CodeBlock::of("return baseUrl;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let long_ret_generic_fn = FunSpec::builder("work")
            .add_generic_param(GenericParamSpec::single("FirstType").unwrap())
            .add_generic_param(GenericParamSpec::single("SecondType").unwrap())
            .add_param(ParameterSpec::new("a", TypeName::primitive("FirstType")).unwrap())
            .add_param(ParameterSpec::new("b", TypeName::primitive("SecondType")).unwrap())
            .returns(vec![TypeName::primitive("VeryLongReturnType")])
            .body(CodeBlock::of("return a;", ()).unwrap())
            .build()
            .unwrap();

        let async_gen_fn = FunSpec::builder("streamItems")
            .suffix("async*")
            .add_param(ParameterSpec::new("limit", TypeName::primitive("int")).unwrap())
            .returns(vec![TypeName::application(
                TypeName::primitive("Stream"),
                vec![TypeArgument::Single(TypeName::primitive("int"))],
            )])
            .body(CodeBlock::of("yield limit;", ()).unwrap())
            .build()
            .unwrap();

        let sync_gen_fn = FunSpec::builder("iterItems")
            .suffix("sync*")
            .add_param(ParameterSpec::new("limit", TypeName::primitive("int")).unwrap())
            .returns(vec![TypeName::application(
                TypeName::primitive("Iterable"),
                vec![TypeArgument::Single(TypeName::primitive("int"))],
            )])
            .body(CodeBlock::of("yield limit;", ()).unwrap())
            .build()
            .unwrap();

        let contract = TypeSpec::builder("RequestHandler", TypeKind::Interface)
            .add_method(
                FunSpec::builder("handle")
                    .is_abstract()
                    .add_param(
                        ParameterSpec::new("requestId", TypeName::primitive("String")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("payload", TypeName::primitive("String")).unwrap(),
                    )
                    .returns(vec![TypeName::primitive("bool")])
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        FileSpec::builder_with("functions.dart", lang)
            .add_function(noop)
            .add_function(generic_fn)
            .add_function(long_ret_generic_fn)
            .add_function(async_fn)
            .add_function(async_gen_fn)
            .add_function(sync_gen_fn)
            .add_type(contract)
            .add_type(service)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires Dart SDK 3.14.5; run scripts/check-dart-format-dart.sh"]
fn closed_sums_are_dart_format_fixed_points() {
    assert_dart_format_widths(&DECLARATION_WIDTHS, |lang| {
        let outcome = ClosedSumSpec::builder("Outcome")
            .doc("Sealed hierarchy representing job outcomes.")
            .add_case(ClosedSumCaseSpec::builder("Pending").build().unwrap())
            .add_case(
                ClosedSumCaseSpec::builder("Single")
                    .positional_payload(TypeName::primitive("VeryLongPayloadTypeName"))
                    .build()
                    .unwrap(),
            )
            .add_case(
                ClosedSumCaseSpec::record(
                    "Completed",
                    vec![
                        FieldSpec::of("transactionId", TypeName::primitive("String")),
                        FieldSpec::of("amountCents", TypeName::primitive("int")),
                        FieldSpec::of("currencyCode", TypeName::primitive("String")),
                    ],
                )
                .unwrap(),
            )
            .add_case(
                ClosedSumCaseSpec::record(
                    "Detailed",
                    vec![
                        FieldSpec::of("firstFieldName", TypeName::primitive("VeryLongFirstType")),
                        FieldSpec::of("secondFieldName", TypeName::primitive("VeryLongSecondType")),
                    ],
                )
                .unwrap(),
            )
            .build()
            .unwrap();

        FileSpec::builder_with("outcome.dart", lang)
            .add_closed_sum(outcome)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires Dart SDK 3.14.5; run scripts/check-dart-format-dart.sh"]
fn imports_and_import_only_file_are_dart_format_fixed_points() {
    assert_dart_format_widths(&DECLARATION_WIDTHS, |lang| {
        FileSpec::builder_with("imports_only.dart", lang)
            .add_import(ImportSpec::named("dart:async", "Future"))
            .add_import(ImportSpec::named("dart:convert", "jsonDecode"))
            .add_import(ImportSpec::named("package:http/http.dart", "Client"))
            .add_import(ImportSpec::named("package:meta/meta.dart", "immutable"))
            .add_import(ImportSpec::named("models/user.dart", "User"))
            .add_import(ImportSpec::named("utils/format.dart", "formatName"))
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires Dart SDK 3.14.5; run scripts/check-dart-format-dart.sh"]
fn quoted_dart_layout_spacing_and_control_flow_are_dart_format_fixed_points() {
    assert_dart_format_widths(&QUOTED_WIDTHS, |lang| {
        let extra_args = ["firstLongArg", "secondLongArg", "thirdLongArg"];
        let type_args = [
            TypeName::primitive("FirstTypeArg"),
            TypeName::primitive("SecondTypeArg"),
        ];

        let quoted = sigil_quote!(Dart {
            void demo(List<int> items, String? name, Map<String, Object?> map) {
                final a = foo(firstArg, secondArg, thirdArg, fourthArg);
                final b = singleCall(veryLongArgumentExpressionNameHere);
                final c = nestedCall(innerCall(firstInnerArg, secondInnerArg, thirdInnerArg));
                final looped = computeValue($for(arg in &extra_args; separator = ", ") { $N(*arg) });
                final list = [firstElement, secondElement, thirdElement, fourthElement];
                final typedList = <String>[firstElement, secondElement, thirdElement];
                final mapLit = {"host": "localhost", "port": 8080, "protocol": "https"};
                final typedMap = <String, Object?>{"host": "localhost", "port": 8080};
                final emptyConstMap = const <String, int>{};
                final setLit = {"alpha", "beta", "gamma", "delta"};
                final spreadList = [0, ...items, ...?nullableItems];
                final singleRec = (onlyElement,);
                final pairRec = (firstRecordItem, secondRecordItem, thirdRecordItem);
                final namedRec = (host: "localhost", port: 8080, secure: true);
                final sub = map["key"];
                final nullSub = items?[0];
                final nullCoalesce = name ?? "anonymous";
                final nullCast = cond ? x as int? : null;
                final cmp = MAX < LIMIT && FOO > BAR;
                final genericCall = createPair<$for(t in &type_args; separator = ", ") { $T(t.clone()) }>();
                list ??= [];

                final singleCascade = StringBuffer()..write("hello");
                final multiCascade = StringBuffer()..write("hello")..write(" world")..writeln("!");
                final nullCascade = maybeBuf?..write("a")..write("b");

                final closure = (int x, int y) {
                    final sum = x + y;
                    return sum;
                };

                final label = switch (status) {
                    0 => "zero",
                    1 => "one",
                    _ => "other",
                };

                switch (status) {
                    case 0:
                    case 1:
                        handleSmall();
                        break;
                    default:
                        handleOther();
                }

                try {
                    riskyWork();
                } on FormatException {
                    handleFormat();
                } on Exception catch (e, s) {
                    logError(e, s);
                } catch (e) {
                    fallback(e);
                } finally {
                    cleanup();
                }

                do {
                    step();
                } while (hasNext());

                if (items.isNotEmpty) {
                    process(items);
                } else if (name != null) {
                    greet(name);
                } else {
                    noop();
                }

                for (final (a: x, b: y) in pairs) {
                    use(x, y);
                }

                final short = 1; $comment("trailing comment")
                final noted = compute(firstArg, secondArg); $comment("note")
            }

            void namedOnly({required String host, int port = 8080, bool useTls = true}) {}

            void optionalOnly([int? retries, String? label, Duration? timeout]) {}

            void mixedNamed(String url, {required String host, int port = 8080}) {}

            void mixedMulti(String host, int port, {required bool tls, int timeout = 30}) {}

            void mixedOptional(String endpoint, [int? retries, String? label]) {}

            String arrowCall(String firstArg, String secondArg) => computeResult(firstArg, secondArg);

            List<String> arrowList() => ["firstEntry", "secondEntry", "thirdEntry", "fourthEntry"];

            Stream<int> countAsync(int limit) async* {
                for (var i = 0; i < limit; i++) {
                    yield i;
                }
                yield* otherStream();
            }

            Iterable<int> countSync(int limit) sync* {
                for (var i = 0; i < limit; i++) {
                    yield i;
                }
            }

            class Vector {
                final int x;
                final int y;

                const Vector(this.x, this.y);

                Vector.origin() : this(0, 0);

                @override
                bool operator ==(Object other) => identical(this, other);

                int operator [](int index) => index == 0 ? x : y;

                void operator []=(int index, int value) {}

                Vector operator +(Vector other) => Vector(x + other.x, y + other.y);
            }
        })
        .unwrap();

        FileSpec::builder_with("quoted.dart", lang)
            .add_code(quoted)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires Dart SDK 3.14.5; run scripts/check-dart-format-dart.sh"]
fn dart_format_oracle_fails_closed_on_invalid_or_unformatted_dart() {
    // 1. Syntax error fails with non-zero status or non-empty stderr.
    let broken = "class Broken { void f( { }\n";
    let broken_output = run_dart_format(broken, 80);
    assert!(
        !broken_output.status.success() || !broken_output.stderr.is_empty(),
        "expected dart format to reject invalid Dart syntax"
    );

    // 2. Unformatted Dart does not match fixed point.
    let unformatted = "class Bad{void f(int a,int b){return;}}\n";
    let unformatted_output = run_dart_format(unformatted, 80);
    assert!(unformatted_output.status.success());
    let formatted = String::from_utf8_lossy(&unformatted_output.stdout);
    assert_ne!(
        formatted, unformatted,
        "expected dart format to reformat unformatted Dart"
    );
}

#[test]
#[ignore = "requires Dart SDK 3.14.5; run scripts/check-dart-format-dart.sh"]
fn quoted_dart_calls_collections_switch_meta_and_cascades_are_dart_format_fixed_points() {
    assert_dart_format_widths(&QUOTED_NARROW_AND_STANDARD_WIDTHS, |lang| {
        let pos_params = [("String", "endpoint"), ("int", "port")];
        let opt_params = [("bool", "tls"), ("int", "timeout")];
        let extra_cases = ["2", "3"];
        let include_four = true;

        let quoted = sigil_quote!(Dart {
            void callForms() {
                client.post(endpointUrl, {"host": "localhost", "port": 8080});
                foo(a, [firstItem, secondItem, thirdItem]);
                client.post(endpointUrl, const {"host": "localhost", "port": 8080});
                final mapped = items.map((x) => {"firstKey": x, "secondKey": y});
                final spreadSet = {...{"alphaEntry", "betaEntry", "gammaEntry"}};
                final condSet = [if (cond) <String>{"alpha", "beta"}];
                final recNull = (name: user?.name);
                final recCoalesce = (host: maybe ?? "x");
                callback ??= (int x) {
                    work(x);
                };

                final veryLongVariableName = StringBuffer()..write("hello");
                final veryLongMultiCascade = StringBuffer()..write("a")..write("b");
            }

            Map<String, int> shortArrowMap() => {"firstKey": 1, "secondKey": 2};

            Map<String, int> longArrowMap() => {
                "firstVeryLongEntryKeyName": 1,
                "secondVeryLongEntryKeyName": 2,
                "thirdVeryLongEntryKeyName": 3,
                "fourthVeryLongEntryKeyName": 4,
            };

            StringBuffer buildSingleCascade() => StringBuffer()..write("hello");

            StringBuffer buildMultiCascade() => StringBuffer()..write("a")..write("b");

            int switchWithMeta(int code) {
                switch (code) {
                    case 0: $comment("zero")
                        return 0;
                    case 1:
                        return 1;
                    $for(n in &extra_cases) {
                        case $L(*n):
                            return $L(*n);
                    }
                    $if(include_four) {
                        case 4:
                            return 4;
                    }
                    default: $comment("other")
                        return -1;
                }
            }

            void mixedWithFor($for((ty, name) in &pos_params; separator = ", ") { $N(*ty) $N(*name) }, {$for((ty, name) in &opt_params; separator = ", ") { required $N(*ty) $N(*name) }}) {}

            abstract class Endpoint {
                void run(int a, {required String b});
            }

            class Pair {
                final int _a;
                final int _b;
                Pair(int a, int b) : _a = a, _b = b;
            }
        })
        .unwrap();

        FileSpec::builder_with("quoted_extended.dart", lang)
            .add_code(quoted)
            .build()
            .unwrap()
    });
}
