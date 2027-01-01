use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use sigil_stitch::lang::java::Java;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::where_spec::TypeArgument;

const WIDTHS: [usize; 3] = [60, 80, 100];

fn gjf_jar_path() -> PathBuf {
    if let Ok(path) = std::env::var("GOOGLE_JAVA_FORMAT_JAR")
        && !path.is_empty()
    {
        return PathBuf::from(path);
    }
    let cache_root = std::env::var("XDG_CACHE_HOME")
        .ok()
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(
                std::env::var("HOME").expect("HOME or GOOGLE_JAVA_FORMAT_JAR must be set"),
            )
            .join(".cache")
        });
    cache_root
        .join("sigil-stitch")
        .join("google-java-format-2.0.0-all-deps.jar")
}

fn run_google_java_format(source: &str, width: usize, lang: &Java) -> Output {
    let jar = gjf_jar_path();
    assert!(
        jar.is_file(),
        "google-java-format 2.0.0 jar not found at {}; run scripts/check-google-java-format-java.sh",
        jar.display()
    );
    let style_flag = match lang.indent.as_str() {
        "    " => "--aosp",
        "  " => "--google-style",
        other => panic!("unsupported Java indent for google-java-format oracle: {other:?}"),
    };
    let mut child = Command::new("java")
        .arg("-jar")
        .arg(&jar)
        .arg(style_flag)
        .arg("--max-line-length")
        .arg(width.to_string())
        .arg("--skip-sorting-imports")
        .arg("--skip-removing-unused-imports")
        .arg("--skip-javadoc-formatting")
        .arg("--assume-filename")
        .arg("Sample.java")
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn java for google-java-format 2.0.0");
    child
        .stdin
        .take()
        .expect("google-java-format stdin pipe")
        .write_all(source.as_bytes())
        .expect("write Java source to google-java-format stdin");
    child
        .wait_with_output()
        .expect("wait for google-java-format")
}

fn assert_gjf_fixed_point(source: &str, filename: &str, width: usize, lang: &Java) {
    let output = run_google_java_format(source, width, lang);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let formatted = String::from_utf8_lossy(&output.stdout);
    let style_name = if lang.indent == "  " {
        "google-style"
    } else {
        "aosp"
    };
    assert!(
        output.status.success() && stderr.is_empty(),
        "google-java-format ({style_name}) failed on {filename} at width {width} (status={:?}):\nstderr:\n{stderr}\ninput:\n{source}",
        output.status
    );
    assert_eq!(
        formatted, source,
        "google-java-format ({style_name}) changed {filename} at width {width}:\n--- expected (generated) ---\n{source}\n--- google-java-format output ---\n{formatted}"
    );
}

fn assert_gjf_all_styles(build_file: impl Fn(Java) -> FileSpec) {
    for lang in [Java::new(), Java::new().with_indent("  ")] {
        let file = build_file(lang.clone());
        for width in WIDTHS {
            let rendered = file.render(width).unwrap();
            assert_gjf_fixed_point(&rendered, file.filename(), width, &lang);
        }
    }
}

#[test]
#[ignore = "requires google-java-format 2.0.0 and JDK; run scripts/check-google-java-format-java.sh"]
fn type_names_and_fields_are_google_java_format_fixed_points() {
    assert_gjf_all_styles(|lang| {
        let nested_map = TypeName::map(
            TypeName::primitive("VeryLongKeyTypeName"),
            TypeName::array(TypeName::primitive("VeryLongValueTypeName")),
        );
        let simple_map = TypeName::map(
            TypeName::primitive("VeryLongKeyTypeName"),
            TypeName::primitive("VeryLongValueTypeName"),
        );
        let wildcard_map = TypeName::map(
            TypeName::wildcard_super(TypeName::primitive("VeryLongLowerBoundTypeName")),
            TypeName::wildcard_extends(TypeName::primitive("VeryLongUpperBoundTypeName")),
        );
        let opt_map = TypeName::optional(simple_map.clone());

        let config = TypeSpec::builder("Config", TypeKind::Class)
            .visibility(Visibility::Public)
            .add_field(
                FieldSpec::builder("configuredEntries", nested_map)
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .initializer(
                        sigil_quote!(Java {
                            buildDefaultConfiguredEntries(firstArg, secondArg, thirdArg)
                        })
                        .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder(
                    "entries",
                    TypeName::map(TypeName::primitive("String"), TypeName::primitive("String")),
                )
                .visibility(Visibility::Private)
                .is_readonly()
                .initializer(
                    sigil_quote!(Java {
                        computeDefaultEntries(firstName, secondName)
                    })
                    .unwrap(),
                )
                .build()
                .unwrap(),
            )
            .add_field(
                FieldSpec::builder("shortField", TypeName::primitive("String"))
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .initializer(
                        sigil_quote!(Java {
                            computeVeryLongInitializerName(firstArgument, secondArgument)
                        })
                        .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("SIMPLE_LONG_CONSTANT", TypeName::primitive("String"))
                    .visibility(Visibility::Private)
                    .is_static()
                    .is_readonly()
                    .initializer(
                        CodeBlock::of("\"a_very_long_string_literal_value_here\"", ()).unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("veryLongFieldName", simple_map)
                    .visibility(Visibility::Private)
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("boundedWildcards", wildcard_map)
                    .visibility(Visibility::Private)
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("optMap", opt_map)
                    .visibility(Visibility::Private)
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder(
                    "nestedEntry",
                    TypeName::associated_type(TypeName::primitive("Outer"), None, "Inner"),
                )
                .visibility(Visibility::Private)
                .build()
                .unwrap(),
            )
            .build()
            .unwrap();

        FileSpec::builder_with("Config.java", lang)
            .add_type(config)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires google-java-format 2.0.0 and JDK; run scripts/check-google-java-format-java.sh"]
fn classes_interfaces_enums_and_heritage_are_google_java_format_fixed_points() {
    assert_gjf_all_styles(|lang| {
        let empty_class = TypeSpec::builder("EmptyClass", TypeKind::Class)
            .visibility(Visibility::Public)
            .build()
            .unwrap();
        let empty_interface = TypeSpec::builder("EmptyInterface", TypeKind::Interface)
            .visibility(Visibility::Public)
            .build()
            .unwrap();
        let empty_enum = TypeSpec::builder("EmptyEnum", TypeKind::Enum)
            .visibility(Visibility::Public)
            .build()
            .unwrap();

        let admin_service = TypeSpec::builder("AdminService", TypeKind::Class)
            .visibility(Visibility::Public)
            .add_generic_param(
                GenericParamSpec::single("T")
                    .unwrap()
                    .with_bound(TypeName::application(
                        TypeName::primitive("Comparable"),
                        vec![TypeArgument::Single(TypeName::parameter("T"))],
                    ))
                    .unwrap()
                    .with_bound(TypeName::primitive("Serializable"))
                    .unwrap(),
            )
            .add_generic_param(
                GenericParamSpec::single("U")
                    .unwrap()
                    .with_bound(TypeName::primitive("Closeable"))
                    .unwrap(),
            )
            .extends(TypeName::application(
                TypeName::importable("com.example.base", "BaseService"),
                vec![TypeArgument::Single(TypeName::parameter("T"))],
            ))
            .implements(TypeName::importable("com.example.auth", "Authenticatable"))
            .implements(TypeName::importable("com.example.audit", "AuditTarget"))
            .implements(TypeName::importable(
                "com.example.metrics",
                "MetricsProvider",
            ))
            .add_method(
                FunSpec::builder("isAdmin")
                    .visibility(Visibility::Public)
                    .returns(vec![TypeName::primitive("boolean")])
                    .body(CodeBlock::of("return true;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let container = TypeSpec::builder("VeryLongContainerName", TypeKind::Class)
            .visibility(Visibility::Public)
            .add_generic_param(GenericParamSpec::single("FirstGenericParam").unwrap())
            .add_generic_param(GenericParamSpec::single("SecondGenericParam").unwrap())
            .add_field(
                FieldSpec::builder("count", TypeName::primitive("int"))
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let bounded_generic = TypeSpec::builder("BoundedGeneric", TypeKind::Class)
            .visibility(Visibility::Public)
            .add_generic_param(
                GenericParamSpec::single("T")
                    .unwrap()
                    .with_bound(TypeName::primitive("VeryLongFirstInterface"))
                    .unwrap()
                    .with_bound(TypeName::primitive("VeryLongSecondInterface"))
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("value", TypeName::parameter("T"))
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let combined_repo = TypeSpec::builder("CombinedRepository", TypeKind::Interface)
            .visibility(Visibility::Public)
            .add_generic_param(
                GenericParamSpec::single("T")
                    .unwrap()
                    .with_bound(TypeName::application(
                        TypeName::primitive("Comparable"),
                        vec![TypeArgument::Single(TypeName::parameter("T"))],
                    ))
                    .unwrap(),
            )
            .add_generic_param(GenericParamSpec::single("U").unwrap())
            .extends(TypeName::application(
                TypeName::primitive("BaseRepository"),
                vec![TypeArgument::Single(TypeName::parameter("T"))],
            ))
            .extends(TypeName::application(
                TypeName::primitive("AuditableRepository"),
                vec![TypeArgument::Single(TypeName::parameter("U"))],
            ))
            .extends(TypeName::primitive("Closeable"))
            .add_method(
                FunSpec::builder("findById")
                    .add_param(ParameterSpec::new("id", TypeName::primitive("String")).unwrap())
                    .returns(vec![TypeName::parameter("T")])
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let status_enum = TypeSpec::builder("HttpCode", TypeKind::Enum)
            .visibility(Visibility::Public)
            .implements(TypeName::primitive("FirstInterfaceName"))
            .implements(TypeName::primitive("SecondInterfaceName"))
            .implements(TypeName::primitive("ThirdInterfaceName"))
            .add_variant(
                EnumVariantSpec::builder("OK")
                    .constructor_argument(sigil_quote!(Java { 200 }).unwrap())
                    .constructor_argument(sigil_quote!(Java { "OK" }).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_variant(
                EnumVariantSpec::builder("INTERNAL_ERROR")
                    .constructor_argument(CodeBlock::of("500", ()).unwrap())
                    .constructor_argument(CodeBlock::of("\"Internal Server Error\"", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("code", TypeName::primitive("int"))
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("label", TypeName::primitive("String"))
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("HttpCode")
                    .is_constructor()
                    .add_param(ParameterSpec::new("code", TypeName::primitive("int")).unwrap())
                    .add_param(ParameterSpec::new("label", TypeName::primitive("String")).unwrap())
                    .body(CodeBlock::of("this.code = code;\nthis.label = label;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let enum_with_extra_member_only = TypeSpec::builder("Mode", TypeKind::Enum)
            .visibility(Visibility::Public)
            .add_variant(EnumVariantSpec::new("FAST").unwrap())
            .add_variant(EnumVariantSpec::new("SAFE").unwrap())
            .extra_member(
                sigil_quote!(Java {
                    public boolean isSafe() {
                        return this == SAFE;
                    }
                })
                .unwrap(),
            )
            .build()
            .unwrap();

        let multiline_extends_cascade = TypeSpec::builder("CascadingSub", TypeKind::Class)
            .visibility(Visibility::Public)
            .extends(TypeName::application(
                TypeName::primitive("VeryLongBaseClassNameHere"),
                vec![
                    TypeArgument::Single(TypeName::primitive("VeryLongFirstTypeArg")),
                    TypeArgument::Single(TypeName::primitive("VeryLongSecondTypeArgName")),
                ],
            ))
            .implements(TypeName::primitive("Auditable"))
            .build()
            .unwrap();

        let tier2_extends_inline_implements = TypeSpec::builder("TierTwoBase", TypeKind::Class)
            .visibility(Visibility::Public)
            .extends(TypeName::application(
                TypeName::primitive("ModeratelyLongBaseClass"),
                vec![TypeArgument::Single(TypeName::primitive("String"))],
            ))
            .implements(TypeName::primitive("AutoCloseable"))
            .build()
            .unwrap();

        FileSpec::builder_with("Types.java", lang)
            .add_type(empty_class)
            .add_type(empty_interface)
            .add_type(empty_enum)
            .add_type(admin_service)
            .add_type(container)
            .add_type(bounded_generic)
            .add_type(combined_repo)
            .add_type(status_enum)
            .add_type(enum_with_extra_member_only)
            .add_type(multiline_extends_cascade)
            .add_type(tier2_extends_inline_implements)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires google-java-format 2.0.0 and JDK; run scripts/check-google-java-format-java.sh"]
fn methods_constructors_generics_and_throws_are_google_java_format_fixed_points() {
    assert_gjf_all_styles(|lang| {
        let map_t_list_u = TypeName::map(
            TypeName::parameter("T"),
            TypeName::array(TypeName::parameter("U")),
        );
        let long_map = TypeName::map(
            TypeName::primitive("VeryLongKeyTypeName"),
            TypeName::primitive("VeryLongValueTypeName"),
        );

        let service = TypeSpec::builder("Service", TypeKind::Class)
            .visibility(Visibility::Public)
            .is_abstract()
            .doc("Service exercising method, constructor, generic, and throws layout.")
            .add_method(
                FunSpec::builder("Service")
                    .is_constructor()
                    .visibility(Visibility::Public)
                    .body(CodeBlock::builder().build().unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("Service")
                    .is_constructor()
                    .visibility(Visibility::Public)
                    .add_generic_param(GenericParamSpec::single("T").unwrap())
                    .add_param(
                        ParameterSpec::new("firstName", TypeName::primitive("String")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("lastName", TypeName::primitive("String")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("accountAge", TypeName::primitive("int")).unwrap(),
                    )
                    .throws(vec![
                        TypeName::primitive("FirstCheckedException"),
                        TypeName::primitive("SecondCheckedException"),
                    ])
                    .delegation(CodeBlock::of("this()", ()).unwrap())
                    .body(CodeBlock::builder().build().unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("noop")
                    .visibility(Visibility::Public)
                    .returns(vec![TypeName::primitive("void")])
                    .body(CodeBlock::builder().build().unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("exactTier2")
                    .visibility(Visibility::Public)
                    .returns(vec![TypeName::primitive("void")])
                    .add_param(
                        ParameterSpec::new("firstName", TypeName::primitive("String")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("lastName", TypeName::primitive("String")).unwrap(),
                    )
                    .add_param(ParameterSpec::new("age", TypeName::primitive("int")).unwrap())
                    .body(CodeBlock::of("return;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("threeTierParams")
                    .visibility(Visibility::Public)
                    .returns(vec![TypeName::primitive("void")])
                    .add_param(
                        ParameterSpec::new("firstName", TypeName::primitive("String")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("lastName", TypeName::primitive("String")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("accountAge", TypeName::primitive("int")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("active", TypeName::primitive("boolean")).unwrap(),
                    )
                    .body(CodeBlock::of("return;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("computeValue")
                    .visibility(Visibility::Public)
                    .add_generic_param(
                        GenericParamSpec::single("T")
                            .unwrap()
                            .with_bound(TypeName::application(
                                TypeName::primitive("Comparable"),
                                vec![TypeArgument::Single(TypeName::parameter("T"))],
                            ))
                            .unwrap()
                            .with_bound(TypeName::primitive("Serializable"))
                            .unwrap(),
                    )
                    .add_generic_param(GenericParamSpec::single("U").unwrap())
                    .returns(vec![map_t_list_u.clone()])
                    .add_param(
                        ParameterSpec::new("firstName", TypeName::primitive("String")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("lastName", TypeName::primitive("String")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("accountAge", TypeName::primitive("int")).unwrap(),
                    )
                    .throws(vec![
                        TypeName::primitive("FirstCheckedException"),
                        TypeName::primitive("SecondCheckedException"),
                    ])
                    .body(CodeBlock::of("return null;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("shortParams")
                    .visibility(Visibility::Public)
                    .add_generic_param(
                        GenericParamSpec::single("T")
                            .unwrap()
                            .with_bound(TypeName::application(
                                TypeName::primitive("Comparable"),
                                vec![TypeArgument::Single(TypeName::parameter("T"))],
                            ))
                            .unwrap(),
                    )
                    .add_generic_param(GenericParamSpec::single("U").unwrap())
                    .returns(vec![map_t_list_u])
                    .add_param(ParameterSpec::new("a", TypeName::primitive("String")).unwrap())
                    .throws(vec![
                        TypeName::primitive("FirstCheckedException"),
                        TypeName::primitive("SecondCheckedException"),
                    ])
                    .body(CodeBlock::of("return null;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("singleLongParam")
                    .visibility(Visibility::Public)
                    .returns(vec![TypeName::primitive("void")])
                    .add_param(ParameterSpec::new("entries", long_map.clone()).unwrap())
                    .body(CodeBlock::of("return;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("twoParamsWithLongThrows")
                    .visibility(Visibility::Public)
                    .returns(vec![TypeName::primitive("void")])
                    .add_param(ParameterSpec::new("a", TypeName::primitive("String")).unwrap())
                    .add_param(ParameterSpec::new("b", TypeName::primitive("String")).unwrap())
                    .throws(vec![
                        TypeName::primitive("FirstCheckedException"),
                        TypeName::primitive("SecondCheckedException"),
                    ])
                    .body(CodeBlock::of("return;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("genericLongRet")
                    .visibility(Visibility::Public)
                    .add_generic_param(GenericParamSpec::single("T").unwrap())
                    .returns(vec![long_map.clone()])
                    .add_param(
                        ParameterSpec::new("firstParam", TypeName::primitive("String")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("secondParam", TypeName::primitive("String")).unwrap(),
                    )
                    .body(CodeBlock::of("return null;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("brokenParamsCascadeThrows")
                    .visibility(Visibility::Public)
                    .returns(vec![TypeName::primitive("void")])
                    .add_param(
                        ParameterSpec::new("firstLongParamName", TypeName::primitive("String"))
                            .unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("secondLongParamName", TypeName::primitive("String"))
                            .unwrap(),
                    )
                    .throws(vec![TypeName::primitive("E")])
                    .body(CodeBlock::of("return;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("brokenParamsMultiThrows")
                    .visibility(Visibility::Public)
                    .returns(vec![TypeName::primitive("void")])
                    .add_param(
                        ParameterSpec::new("firstLongParamName", TypeName::primitive("String"))
                            .unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("secondLongParamName", TypeName::primitive("String"))
                            .unwrap(),
                    )
                    .throws(vec![
                        TypeName::primitive("FirstEx"),
                        TypeName::primitive("SecondEx"),
                    ])
                    .body(CodeBlock::of("return;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("tier2ParamsInlineThrows")
                    .visibility(Visibility::Public)
                    .returns(vec![TypeName::primitive("void")])
                    .add_param(
                        ParameterSpec::new("firstName", TypeName::primitive("String")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("lastName", TypeName::primitive("String")).unwrap(),
                    )
                    .throws(vec![TypeName::primitive("E")])
                    .body(CodeBlock::of("return;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("tier2ParamsOverflowThrows")
                    .visibility(Visibility::Public)
                    .returns(vec![TypeName::primitive("void")])
                    .add_param(
                        ParameterSpec::new("firstName", TypeName::primitive("String")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("lastName", TypeName::primitive("String")).unwrap(),
                    )
                    .add_param(ParameterSpec::new("age", TypeName::primitive("int")).unwrap())
                    .throws(vec![TypeName::primitive("VeryLongException")])
                    .body(CodeBlock::of("return;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("abstractMethod")
                    .visibility(Visibility::Public)
                    .is_abstract()
                    .returns(vec![long_map])
                    .add_param(
                        ParameterSpec::new("firstName", TypeName::primitive("String")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("lastName", TypeName::primitive("String")).unwrap(),
                    )
                    .throws(vec![TypeName::primitive("FirstCheckedException")])
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("multi")
                    .add_generic_param(
                        GenericParamSpec::single("VeryLongFirstTypeParam")
                            .unwrap()
                            .with_bound(TypeName::application(
                                TypeName::primitive("Comparable"),
                                vec![TypeArgument::Single(TypeName::parameter(
                                    "VeryLongFirstTypeParam",
                                ))],
                            ))
                            .unwrap(),
                    )
                    .add_generic_param(GenericParamSpec::single("VeryLongSecondTypeParam").unwrap())
                    .returns(vec![TypeName::primitive("void")])
                    .add_param(ParameterSpec::new("a", TypeName::primitive("String")).unwrap())
                    .body(CodeBlock::of("return;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("toString")
                    .visibility(Visibility::Public)
                    .is_override()
                    .returns(vec![TypeName::primitive("String")])
                    .body(CodeBlock::of("return \"Service\";", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        FileSpec::builder_with("Service.java", lang)
            .add_type(service)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires google-java-format 2.0.0 and JDK; run scripts/check-google-java-format-java.sh"]
fn closed_sums_are_google_java_format_fixed_points() {
    assert_gjf_all_styles(|lang| {
        let sum = ClosedSumSpec::builder("Outcome")
            .visibility(Visibility::Public)
            .doc("Sealed result hierarchy.")
            .add_case(ClosedSumCaseSpec::unit("Empty").unwrap())
            .add_case(
                ClosedSumCaseSpec::builder("Single")
                    .positional_payload(TypeName::primitive("String"))
                    .build()
                    .unwrap(),
            )
            .add_case(
                ClosedSumCaseSpec::record(
                    "Medium",
                    vec![
                        FieldSpec::of("firstValue", TypeName::primitive("String")),
                        FieldSpec::of("secondValue", TypeName::primitive("int")),
                    ],
                )
                .unwrap(),
            )
            .add_case(
                ClosedSumCaseSpec::record(
                    "VeryVeryLongTierTwoRecordCaseName",
                    vec![
                        FieldSpec::of("a", TypeName::primitive("String")),
                        FieldSpec::of("b", TypeName::primitive("int")),
                    ],
                )
                .unwrap(),
            )
            .add_case(
                ClosedSumCaseSpec::record(
                    "LongRecord",
                    vec![
                        FieldSpec::of("firstValue", TypeName::primitive("String")),
                        FieldSpec::of("secondValue", TypeName::primitive("int")),
                        FieldSpec::of("activeFlag", TypeName::primitive("boolean")),
                    ],
                )
                .unwrap(),
            )
            .add_case(
                ClosedSumCaseSpec::record(
                    "LongSingle",
                    vec![FieldSpec::of(
                        "payload",
                        TypeName::map(
                            TypeName::primitive("VeryLongKeyTypeName"),
                            TypeName::primitive("VeryLongValueTypeName"),
                        ),
                    )],
                )
                .unwrap(),
            )
            .build()
            .unwrap();

        FileSpec::builder_with("Outcome.java", lang)
            .add_closed_sum(sum)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires google-java-format 2.0.0 and JDK; run scripts/check-google-java-format-java.sh"]
fn imports_and_import_only_file_are_google_java_format_fixed_points() {
    assert_gjf_all_styles(|lang| {
        FileSpec::builder_with("ImportsOnly.java", lang)
            .add_import(ImportSpec::named("java.util", "List"))
            .add_import(ImportSpec::named("java.util", "Map"))
            .add_import(ImportSpec::named("javax.annotation", "Nullable"))
            .add_import(ImportSpec::named("com.example.model", "User"))
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires google-java-format 2.0.0 and JDK; run scripts/check-google-java-format-java.sh"]
fn quoted_java_layout_control_flow_and_comments_are_google_java_format_fixed_points() {
    assert_gjf_all_styles(|lang| {
        let extra_args = ["firstLongArg", "secondLongArg", "thirdLongArg"];
        let body = sigil_quote!(Java {
            var shortCall = computeValue(firstArg, secondArg);
            var wrappedAssign = computeValue(firstLongArg, secondLongArg, thirdLongArg);
            var loopCall = computeValue($for(arg in &extra_args; separator = ", ", trailing = true) { $N(*arg) });
            int[] xs = {1, 2, 3};
            int[][] grid = new int[][] {{1, 2}, {3, 4}};
            String[] longNames = {"veryLongFirstElementNameHere", "veryLongSecondElementNameHere", "veryLongThirdElementNameHere"};
            String[] created = new String[] {"veryLongFirstElementNameHere", "veryLongSecondElementNameHere"};
            String[] multilineBare = {
                "veryLongFirstElementNameHere",
                "veryLongSecondElementNameHere"
            };
            String[] multilineTyped = new String[] {
                "veryLongFirstElementNameHere",
                "veryLongSecondElementNameHere"
            };
            int total = 0;
            total += computeValue(firstLongArg, secondLongArg, thirdLongArg);
            total -= 1;
            total *= 2;
            total /= 2;
            total %= 5;
            int flags = 0;
            flags &= mask;
            flags |= mask;
            flags ^= mask;
            flags <<= computeShiftAmount(firstLongArg, secondLongArg);
            flags >>= 1;
            flags >>>= 1;
            int cmp = MAX < LIMIT && FOO > BAR ? 1 : 0;
            var empty = Collections.<String, Integer>emptyMap();
            var singletonRef = Collections::<String>singletonList;
            var filtered = filterItems(u->u.isActive());
            Runnable noop = () -> {};
            try {
                work();
            } catch (IOException e) {
                handle(e);
            } finally {
                cleanup();
            }
            do {
                step();
            } while (running);
            call(firstArg, $comment("one") secondArg);
            compute(a, b) $comment("long note");
        })
        .unwrap();

        let lambda_return = sigil_quote!(Java {
            return () -> {
                System.out.println("hi");
            };
        })
        .unwrap();

        let extra_methods = sigil_quote!(Java {
            @RequestMapping(path = "/api/v1/users", method = RequestMethod.GET, produces = "application/json")
            @Roles({"veryLongFirstRoleNameHere", "veryLongSecondRoleNameHere"})
            @Roles(value = {"veryLongFirstRoleNameHere", "veryLongSecondRoleNameHere"})
            @Roles(value = {"admin", "user"}, required = true)
            public void annotated(String... values) {
                System.out.println(values.length);
            }

            <T> T packagePrivateWork(T value) {
                return value;
            }

            synchronized <T> void syncWork(T value) {
                consume(value);
            }

            public @Ann(1) <T> T annotatedGeneric(T value) {
                return value;
            }
        })
        .unwrap();

        let default_generic_iface = TypeSpec::builder("GenericHelper", TypeKind::Interface)
            .visibility(Visibility::Public)
            .extra_member(
                sigil_quote!(Java {
                    default <T> T identity(T value) {
                        return value;
                    }
                })
                .unwrap(),
            )
            .build()
            .unwrap();

        let demo = TypeSpec::builder("Demo", TypeKind::Class)
            .visibility(Visibility::Public)
            .add_method(
                FunSpec::builder("run")
                    .visibility(Visibility::Public)
                    .returns(vec![TypeName::primitive("void")])
                    .body(body)
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("makeCallback")
                    .visibility(Visibility::Public)
                    .returns(vec![TypeName::primitive("Runnable")])
                    .body(lambda_return)
                    .build()
                    .unwrap(),
            )
            .extra_member(extra_methods)
            .build()
            .unwrap();

        FileSpec::builder_with("Demo.java", lang)
            .add_type(default_generic_iface)
            .add_type(demo)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires google-java-format 2.0.0 and JDK; run scripts/check-google-java-format-java.sh"]
fn google_java_format_oracle_fails_closed_on_invalid_or_unformatted_java() {
    let lang = Java::new();

    // 1. Syntax error fails with non-zero status and non-empty stderr.
    let broken = "public class Broken { void f( { }\n";
    let broken_output = run_google_java_format(broken, 80, &lang);
    assert!(
        !broken_output.status.success() || !broken_output.stderr.is_empty(),
        "expected google-java-format to reject invalid Java syntax"
    );

    // 2. Unformatted Java does not match fixed point.
    let unformatted = "public class Bad{void f(int a,int b){return;}}\n";
    let unformatted_output = run_google_java_format(unformatted, 80, &lang);
    assert!(unformatted_output.status.success());
    let formatted = String::from_utf8_lossy(&unformatted_output.stdout);
    assert_ne!(
        formatted, unformatted,
        "expected google-java-format to reformat unformatted Java"
    );
}
