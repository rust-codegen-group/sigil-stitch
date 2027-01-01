use std::io::Write;
use std::process::{Command, Output, Stdio};
use std::sync::Once;

use sigil_stitch::lang::swift::Swift;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};

const QUOTED_ORACLE_WIDTHS: [usize; 3] = [60, 80, 100];
const SPEC_ORACLE_WIDTHS: [usize; 4] = [40, 60, 80, 100];

fn swift_format_config(width: usize, spaces: usize) -> String {
    format!(
        "{{\"version\":1,\"lineLength\":{width},\"indentation\":{{\"spaces\":{spaces}}},\"rules\":{{\"OrderedImports\":false,\"NoVoidReturnOnFunctionSignature\":false,\"UseSingleLinePropertyGetter\":false}}}}"
    )
}

fn run_swift_format(source: &str, width: usize, lang: &Swift) -> Output {
    static CHECK_VERSION: Once = Once::new();
    CHECK_VERSION.call_once(|| {
        let version = Command::new("swift")
            .args(["format", "--version"])
            .output()
            .expect("swift format must be installed to run the Swift oracle");
        assert!(
            version.status.success(),
            "swift format --version failed: {version:?}"
        );
        let stdout = String::from_utf8_lossy(&version.stdout);
        let trimmed = stdout.trim();
        assert!(
            trimmed.starts_with("6.3."),
            "expected swift format 6.3.x, found `{trimmed}`"
        );
    });

    let spaces = lang.indent.len();
    assert!(
        spaces == 2 || spaces == 4,
        "unsupported Swift indent for swift format oracle: {:?}",
        lang.indent
    );
    let config = swift_format_config(width, spaces);
    let mut child = Command::new("swift")
        .args([
            "format",
            "format",
            "--configuration",
            &config,
            "--assume-filename",
            "Sample.swift",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn swift format oracle");
    child
        .stdin
        .take()
        .expect("swift format stdin pipe")
        .write_all(source.as_bytes())
        .expect("write Swift source to swift format stdin");
    child.wait_with_output().expect("wait for swift format")
}

fn assert_swift_format_fixed_point(source: &str, filename: &str, width: usize, lang: &Swift) {
    let output = run_swift_format(source, width, lang);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let formatted = String::from_utf8_lossy(&output.stdout);
    let indent_label = format!("{}-space", lang.indent.len());
    assert!(
        output.status.success() && stderr.is_empty(),
        "swift format ({indent_label}) failed on {filename} at width {width} (status={:?}):\nstderr:\n{stderr}\ninput:\n{source}",
        output.status
    );
    assert_eq!(
        formatted, source,
        "swift format ({indent_label}) changed {filename} at width {width}:\n--- expected (generated) ---\n{source}\n--- swift format output ---\n{formatted}"
    );
}

fn assert_swift_format_all_styles(widths: &[usize], build_file: impl Fn(Swift) -> FileSpec) {
    for lang in [Swift::new(), Swift::new().with_indent("  ")] {
        let file = build_file(lang.clone());
        for &width in widths {
            let rendered = file.render(width).unwrap();
            assert_swift_format_fixed_point(&rendered, file.filename(), width, &lang);
        }
    }
}

#[test]
#[ignore = "requires Swift 6.3 (swift format 6.3.0); run scripts/check-swift-format-swift.sh"]
fn imports_and_type_names_are_swift_format_fixed_points() {
    // Import-only file (single trailing newline, Apple frameworks before third-party).
    assert_swift_format_all_styles(&SPEC_ORACLE_WIDTHS, |lang| {
        FileSpec::builder_with("ImportsOnly.swift", lang)
            .add_import(ImportSpec::named("Foundation", "URL"))
            .add_import(ImportSpec::named("SwiftUI", "View"))
            .add_import(ImportSpec::named("Alamofire", "Session"))
            .add_import(ImportSpec::named("MyModule", "Client"))
            .build()
            .unwrap()
    });

    // All Swift TypeName forms inside stored properties and function signatures.
    assert_swift_format_all_styles(&SPEC_ORACLE_WIDTHS, |lang| {
        let app_ty = TypeName::application(
            TypeName::primitive("Dictionary"),
            vec![
                TypeArgument::Single(TypeName::primitive("VeryLongKeyIdentifier")),
                TypeArgument::Single(TypeName::primitive("VeryLongValuePayload")),
            ],
        );
        let nested_app_ty = TypeName::application(
            TypeName::primitive("Result"),
            vec![
                TypeArgument::Single(app_ty.clone()),
                TypeArgument::Single(TypeName::primitive("ServiceFailureError")),
            ],
        );
        let array_ty = TypeName::array(app_ty.clone());
        let map_ty = TypeName::map(
            TypeName::primitive("VeryLongKeyIdentifier"),
            TypeName::primitive("VeryLongValuePayload"),
        );
        let tuple_ty = TypeName::tuple(vec![
            TypeName::primitive("FirstElementType"),
            TypeName::primitive("SecondElementType"),
            TypeName::primitive("ThirdElementType"),
        ]);
        let intersection_ty = TypeName::intersection(vec![
            TypeName::primitive("AlphaProtocol"),
            TypeName::primitive("BetaProtocol"),
            TypeName::primitive("GammaProtocol"),
        ]);
        let opt_intersection_ty = TypeName::optional(intersection_ty.clone());
        let dyn_trait_ty = TypeName::dyn_trait(vec![
            TypeName::primitive("AlphaProtocol"),
            TypeName::primitive("BetaProtocol"),
            TypeName::primitive("Sendable"),
        ]);
        let impl_trait_ty = TypeName::impl_trait(vec![
            TypeName::primitive("AlphaProtocol"),
            TypeName::primitive("BetaProtocol"),
            TypeName::primitive("Sendable"),
        ]);
        let callable_ty = TypeName::callable(
            vec![
                CallableParam::Single {
                    name: None,
                    type_name: TypeName::primitive("FirstParameterType"),
                    presence: CallableParamPresence::Required,
                },
                CallableParam::Single {
                    name: None,
                    type_name: TypeName::primitive("SecondParameterType"),
                    presence: CallableParamPresence::Required,
                },
            ],
            vec![TypeName::primitive("ComputedResultType")],
        );
        let opt_callable_ty = TypeName::optional(callable_ty.clone());
        let empty_callable_ty =
            TypeName::callable(vec![], vec![TypeName::primitive("ComputedResultType")]);
        let composition_return_callable_ty =
            TypeName::callable(vec![], vec![intersection_ty.clone()]);
        let impl_return_callable_ty = TypeName::callable(
            vec![CallableParam::Single {
                name: None,
                type_name: TypeName::primitive("AlphaInput"),
                presence: CallableParamPresence::Required,
            }],
            vec![impl_trait_ty.clone()],
        );
        let assoc_ty = TypeName::associated_type(TypeName::primitive("Container"), None, "Element");

        let holder = TypeSpec::builder("TypeCatalog", TypeKind::Struct)
            .visibility(Visibility::Public)
            .add_field(
                FieldSpec::builder("entries", nested_app_ty)
                    .visibility(Visibility::Public)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("snapshots", array_ty)
                    .visibility(Visibility::Public)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("lookupTable", map_ty)
                    .visibility(Visibility::Public)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("coordinates", tuple_ty)
                    .visibility(Visibility::Public)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("delegate", opt_intersection_ty)
                    .visibility(Visibility::Public)
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("service", dyn_trait_ty)
                    .visibility(Visibility::Public)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("handler", opt_callable_ty)
                    .visibility(Visibility::Public)
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("compositionFactory", composition_return_callable_ty)
                    .visibility(Visibility::Public)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("opaqueFactory", impl_return_callable_ty)
                    .visibility(Visibility::Public)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("factory", empty_callable_ty)
                    .visibility(Visibility::Public)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("firstItem", assoc_ty)
                    .visibility(Visibility::Public)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("makeOpaqueService")
                    .visibility(Visibility::Public)
                    .returns(vec![impl_trait_ty])
                    .body(CodeBlock::of("return defaultService", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        FileSpec::builder_with("TypeCatalog.swift", lang)
            .add_type(holder)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires Swift 6.3 (swift format 6.3.0); run scripts/check-swift-format-swift.sh"]
fn type_declarations_heritage_where_and_properties_are_swift_format_fixed_points() {
    assert_swift_format_all_styles(&SPEC_ORACLE_WIDTHS, |lang| {
        let empty_struct = TypeSpec::builder("EmptyStruct", TypeKind::Struct)
            .visibility(Visibility::Public)
            .build()
            .unwrap();
        let empty_class = TypeSpec::builder("EmptyClass", TypeKind::Class)
            .visibility(Visibility::Public)
            .extends(TypeName::primitive("BaseObject"))
            .implements(TypeName::primitive("FirstProtocol"))
            .implements(TypeName::primitive("SecondProtocol"))
            .build()
            .unwrap();
        let empty_protocol = TypeSpec::builder("EmptyProtocol", TypeKind::Interface)
            .visibility(Visibility::Public)
            .build()
            .unwrap();
        let empty_enum = TypeSpec::builder("EmptyEnum", TypeKind::Enum)
            .visibility(Visibility::Public)
            .build()
            .unwrap();

        let service = TypeSpec::builder("AdminService", TypeKind::Class)
            .visibility(Visibility::Public)
            .doc("Service coordinating administrative workflows.")
            .add_generic_param(
                GenericParamSpec::single("FirstKey")
                    .unwrap()
                    .with_bound(TypeName::primitive("Comparable"))
                    .unwrap()
                    .with_bound(TypeName::primitive("Hashable"))
                    .unwrap(),
            )
            .add_generic_param(
                GenericParamSpec::single("SecondValue")
                    .unwrap()
                    .with_bound(TypeName::primitive("Codable"))
                    .unwrap(),
            )
            .extends(TypeName::importable("MyModule", "BaseService"))
            .implements(TypeName::importable("Foundation", "Codable"))
            .implements(TypeName::primitive("Sendable"))
            .add_where_constraint(
                TypeName::parameter("FirstKey"),
                vec![
                    TypeName::primitive("CustomStringConvertible"),
                    TypeName::primitive("Sendable"),
                ],
            )
            .add_where_constraint(
                TypeName::parameter("SecondValue"),
                vec![TypeName::primitive("Equatable")],
            )
            .add_field(
                FieldSpec::builder(
                    "endpointConfiguration",
                    TypeName::primitive("VeryLongEndpointConfigurationType"),
                )
                .visibility(Visibility::Private)
                .is_readonly()
                .initializer(
                    sigil_quote!(Swift {
                        makeDefaultConfiguration(host: $S("localhost"), port: 8080)
                    })
                    .unwrap(),
                )
                .build()
                .unwrap(),
            )
            .add_field(
                FieldSpec::builder("fallbackTimeout", TypeName::primitive("Int"))
                    .visibility(Visibility::Private)
                    .initializer(CodeBlock::of("30", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_property(
                PropertySpec::builder(
                    "activeSummary",
                    TypeName::application(
                        TypeName::primitive("Dictionary"),
                        vec![
                            TypeArgument::Single(TypeName::primitive("String")),
                            TypeArgument::Single(TypeName::primitive("SecondValue")),
                        ],
                    ),
                )
                .visibility(Visibility::Public)
                .getter(CodeBlock::of("return currentSummary", ()).unwrap())
                .setter(
                    "newValue",
                    CodeBlock::of("updateSummary(newValue)", ()).unwrap(),
                )
                .build()
                .unwrap(),
            )
            .add_method(
                FunSpec::builder("init?")
                    .visibility(Visibility::Public)
                    .is_constructor()
                    .add_param(
                        ParameterSpec::new("firstKey", TypeName::parameter("FirstKey")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("secondValue", TypeName::parameter("SecondValue"))
                            .unwrap(),
                    )
                    .suffix("throws")
                    .delegation(CodeBlock::of("super.init()", ()).unwrap())
                    .body(CodeBlock::builder().build().unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("noop")
                    .visibility(Visibility::Public)
                    .body(CodeBlock::builder().build().unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let single_where = TypeSpec::builder("OrderedBox", TypeKind::Struct)
            .visibility(Visibility::Public)
            .add_generic_param(GenericParamSpec::single("Element").unwrap())
            .add_where_constraint(
                TypeName::parameter("Element"),
                vec![TypeName::primitive("Comparable")],
            )
            .add_field(
                FieldSpec::builder("element", TypeName::parameter("Element"))
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let proto = TypeSpec::builder("DataRepository", TypeKind::Interface)
            .visibility(Visibility::Public)
            .add_generic_param(GenericParamSpec::single("Record").unwrap())
            .add_method(
                FunSpec::builder("fetchLatestRecordSnapshot")
                    .add_param(
                        ParameterSpec::new("identifier", TypeName::primitive("String")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("includeArchived", TypeName::primitive("Bool")).unwrap(),
                    )
                    .is_async()
                    .suffix("throws")
                    .returns(vec![TypeName::optional(TypeName::parameter("Record"))])
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("clearCache")
                    .is_async()
                    .suffix("throws")
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        FileSpec::builder_with("Declarations.swift", lang)
            .add_type(empty_struct)
            .add_type(empty_class)
            .add_type(empty_protocol)
            .add_type(empty_enum)
            .add_type(service)
            .add_type(single_where)
            .add_type(proto)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires Swift 6.3 (swift format 6.3.0); run scripts/check-swift-format-swift.sh"]
fn functions_enums_and_closed_sums_are_swift_format_fixed_points() {
    assert_swift_format_all_styles(&SPEC_ORACLE_WIDTHS, |lang| {
        let async_throws = FunSpec::builder("synchronizeRemoteSnapshot")
            .visibility(Visibility::Public)
            .add_generic_param(
                GenericParamSpec::single("Payload")
                    .unwrap()
                    .with_bound(TypeName::primitive("Codable"))
                    .unwrap()
                    .with_bound(TypeName::primitive("Sendable"))
                    .unwrap(),
            )
            .add_param(
                ParameterSpec::builder("endpoint", TypeName::primitive("EndpointIdentifier"))
                    .default_value(CodeBlock::of("defaultEndpoint", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_param(
                ParameterSpec::builder("payload", TypeName::parameter("Payload"))
                    .build()
                    .unwrap(),
            )
            .is_async()
            .suffix("throws")
            .returns(vec![TypeName::application(
                TypeName::primitive("Result"),
                vec![
                    TypeArgument::Single(TypeName::parameter("Payload")),
                    TypeArgument::Single(TypeName::primitive("SyncFailure")),
                ],
            )])
            .body(
                sigil_quote!(Swift {
                    return try await client.sync(endpoint, payload)
                })
                .unwrap(),
            )
            .build()
            .unwrap();

        let void_fn = FunSpec::builder("notifyCompletion")
            .visibility(Visibility::Public)
            .is_async()
            .suffix("throws")
            .returns(vec![TypeName::primitive("Void")])
            .body(CodeBlock::of("print(\"done\")", ()).unwrap())
            .build()
            .unwrap();

        let empty_fn = FunSpec::builder("emptyHook")
            .visibility(Visibility::Public)
            .returns(vec![TypeName::primitive("Void")])
            .body(CodeBlock::builder().build().unwrap())
            .build()
            .unwrap();

        let network_enum = TypeSpec::builder("NetworkResult", TypeKind::Enum)
            .visibility(Visibility::Public)
            .add_variant(
                EnumVariantSpec::builder("success")
                    .positional_payload(TypeName::importable("Foundation", "Data"))
                    .build()
                    .unwrap(),
            )
            .add_variant(
                EnumVariantSpec::builder("failure")
                    .positional_payload(TypeName::primitive("VeryLongErrorCodeType"))
                    .positional_payload(TypeName::primitive("VeryLongErrorMessageType"))
                    .build()
                    .unwrap(),
            )
            .add_variant(EnumVariantSpec::new("loading").unwrap())
            .build()
            .unwrap();

        let closed_sum = ClosedSumSpec::builder("OperationOutcome")
            .visibility(Visibility::Public)
            .add_case(ClosedSumCaseSpec::unit("idle").unwrap())
            .add_case(
                ClosedSumCaseSpec::positional(
                    "progress",
                    vec![
                        TypeName::primitive("CompletedStepCount"),
                        TypeName::primitive("TotalStepCount"),
                    ],
                )
                .unwrap(),
            )
            .add_case(
                ClosedSumCaseSpec::record(
                    "failure",
                    vec![
                        FieldSpec::of("code", TypeName::primitive("VeryLongErrorCodeType")),
                        FieldSpec::of("message", TypeName::primitive("VeryLongErrorMessageType")),
                    ],
                )
                .unwrap(),
            )
            .build()
            .unwrap();

        let empty_sum = ClosedSumSpec::builder("Uninhabited")
            .visibility(Visibility::Public)
            .build()
            .unwrap();

        FileSpec::builder_with("FunctionsAndSums.swift", lang)
            .add_function(async_throws)
            .add_function(void_fn)
            .add_function(empty_fn)
            .add_type(network_enum)
            .add_closed_sum(closed_sum)
            .add_closed_sum(empty_sum)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires Swift 6.3 (swift format 6.3.0); run scripts/check-swift-format-swift.sh"]
fn sigil_quote_statements_collections_closures_and_control_flow_are_swift_format_fixed_points() {
    assert_swift_format_all_styles(&QUOTED_ORACLE_WIDTHS, |lang| {
        let single_item = ["singleEntry"];
        let many_items = [
            "firstConfigurationEntry",
            "secondConfigurationEntry",
            "thirdConfigurationEntry",
        ];
        let dict_entries = [
            ("firstHeaderKey", "firstHeaderValue"),
            ("secondHeaderKey", "secondHeaderValue"),
            ("thirdHeaderKey", "thirdHeaderValue"),
        ];

        let code = sigil_quote!(Swift {
            typealias ElementListAlias = [VeryLongElementTypeName]
            typealias LookupMapAlias = [String: Int]

            struct NoncopyableBox<T: ~Copyable> {
                let cb: ([ElementType], Int) -> Void
            }

            func makeTransformer() -> (Int) -> Int {
                return { (x: Int) -> Int in
                    x * 2
                }
            }

            func describeColor(_ color: Color) -> String {
                return switch color {
                case .red:
                    "red"
                default:
                    "other"
                }
            }

            @available(*, deprecated, renamed: $S("runWorkflow"), message: $S("Use runWorkflow"))
            func legacyWorkflow(firstParam: FirstParameterType, secondParam: SecondParameterType) -> Bool {
                let emptyList: [Int] = []
                let emptyMap: [String: Int] = [:]
                let oneItem = [$for(item in &single_item; separator = ", ") { $L(*item) }]
                let manyItems = [$for(item in &many_items; separator = ", ") { $L(*item) }]
                let headers = [$for((k, v) in &dict_entries; separator = ", ") { $S(*k): $L(*v) }]
                let compactMap: [String:Int] = ["alpha":1, "beta":2]
                let tuplePair = (firstValue, secondValue, thirdValue)
                let rangeA = 0..<10
                let rangeB = 0...10
                let rangeC = ...10
                let rangeD = ..<10
                let memberRange = obj.default...end
                let urls = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)
                let compared = MAX < LIMIT && FOO > BAR
                guard let boxed = raw as? Box<Int> else {
                    return false
                }
                let color: Color = .red
                let chosen = chooseColor(primary:.red, secondary:.blue)
                let negOptional = try? -(a + b)
                let negForced = try! -(a + b)
                let sel = #selector(Handler.didTap(_:sender:))
                let unapplied = Handler.process(first:second:)
                let keyPath = items.map($L("\\.name"))
                let status = 200 $comment("ok status")
                let mapped = computeResult(firstArgument: firstValue, $comment("first") secondArgument: secondValue $comment("second"))

                let transform: (Int) -> Int = { (x: Int) -> Int in
                    return x * 2
                }
                let handler = { [weak self] item in
                    self?.handle(item)
                }
                let sorted = items.sorted(by: { a, b in a.name < b.name })
                fetch(url: endpointURL) {
                    print(response)
                }
                fetch(url: endpointURL) { response in
                    print(response)
                }

                for (k, v) in pairs {
                    print(k, v)
                }

                outerDo: do {
                    try performWork()
                } catch ServiceError.notFound where shouldRetry {
                    retryWork()
                } catch let err as ServiceError {
                    logError(err)
                } catch {
                    handleFallback()
                }

                repeat $comment("advance") {
                    advanceCursor()
                } while cursor < totalCount

                outerRepeat: repeat {
                    advanceCursor()
                } while cursor < totalCount

                outerSwitch: switch color {
                case .red:
                    return true
                case .green: $comment("green branch")
                    return false
                default:
                    return compared
                @unknown default:
                    return false
                }
            }
        })
        .unwrap();

        FileSpec::builder_with("Quoted.swift", lang)
            .add_code(code)
            .build()
            .unwrap()
    });
}
