use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use sigil_stitch::lang::kotlin::Kotlin;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::annotation_spec::AnnotationSpec;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::property_spec::PropertySpec;
use sigil_stitch::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};

const QUOTED_WIDTHS: [usize; 3] = [60, 80, 100];
const NARROW_AND_STANDARD_WIDTHS: [usize; 4] = [45, 60, 80, 100];

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempEditorConfigDir {
    path: PathBuf,
}

impl TempEditorConfigDir {
    fn new(width: usize) -> Self {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "sigil-stitch-ktfmt-{}-{id}-{width}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create ktfmt temp directory");
        fs::write(
            path.join(".editorconfig"),
            format!("root = true\n\n[*.kt]\nmax_line_length = {width}\n"),
        )
        .expect("write .editorconfig for ktfmt");
        Self { path }
    }

    fn sample_path(&self) -> PathBuf {
        self.path.join("Sample.kt")
    }
}

impl Drop for TempEditorConfigDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn ktfmt_jar_path() -> PathBuf {
    if let Ok(path) = std::env::var("KTFMT_JAR")
        && !path.is_empty()
    {
        return PathBuf::from(path);
    }
    let cache_root = std::env::var("XDG_CACHE_HOME")
        .ok()
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var("HOME").expect("HOME or KTFMT_JAR must be set"))
                .join(".cache")
        });
    cache_root
        .join("sigil-stitch")
        .join("ktfmt-0.65.1-with-dependencies.jar")
}

fn run_ktfmt(source: &str, width: usize, lang: &Kotlin) -> Output {
    let jar = ktfmt_jar_path();
    assert!(
        jar.is_file(),
        "ktfmt 0.65.1 jar not found at {}; run scripts/check-ktfmt-kotlin.sh",
        jar.display()
    );
    let style_flag = match lang.indent.as_str() {
        "    " => "--kotlinlang-style",
        "  " => "--google-style",
        other => panic!("unsupported Kotlin indent for ktfmt oracle: {other:?}"),
    };
    let tmp = TempEditorConfigDir::new(width);
    let mut child = Command::new("java")
        .arg("-jar")
        .arg(&jar)
        .arg(style_flag)
        .arg("--do-not-remove-unused-imports")
        .arg("--enable-editorconfig")
        .arg(format!("--stdin-name={}", tmp.sample_path().display()))
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn java for ktfmt 0.65.1");
    child
        .stdin
        .take()
        .expect("ktfmt stdin pipe")
        .write_all(source.as_bytes())
        .expect("write Kotlin source to ktfmt stdin");
    child.wait_with_output().expect("wait for ktfmt")
}

fn assert_ktfmt_fixed_point(source: &str, filename: &str, width: usize, lang: &Kotlin) {
    let output = run_ktfmt(source, width, lang);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let formatted = String::from_utf8_lossy(&output.stdout);
    let style_name = if lang.indent == "  " {
        "google-style"
    } else {
        "kotlinlang-style"
    };
    assert!(
        output.status.success() && stderr.is_empty(),
        "ktfmt ({style_name}) failed on {filename} at width {width} (status={:?}):\nstderr:\n{stderr}\ninput:\n{source}",
        output.status
    );
    assert_eq!(
        formatted, source,
        "ktfmt ({style_name}) changed {filename} at width {width}:\n--- expected (generated) ---\n{source}\n--- ktfmt output ---\n{formatted}"
    );
}

fn assert_ktfmt_all_styles_widths(widths: &[usize], build_file: impl Fn(Kotlin) -> FileSpec) {
    for lang in [Kotlin::new(), Kotlin::new().with_indent("  ")] {
        let file = build_file(lang.clone());
        for &width in widths {
            let rendered = file.render(width).unwrap();
            assert_ktfmt_fixed_point(&rendered, file.filename(), width, &lang);
        }
    }
}

fn assert_ktfmt_all_styles(build_file: impl Fn(Kotlin) -> FileSpec) {
    assert_ktfmt_all_styles_widths(&NARROW_AND_STANDARD_WIDTHS, build_file);
}

#[test]
#[ignore = "requires ktfmt 0.65.1 and JDK; run scripts/check-ktfmt-kotlin.sh"]
fn type_names_fields_and_properties_are_ktfmt_fixed_points() {
    assert_ktfmt_all_styles_widths(&NARROW_AND_STANDARD_WIDTHS, |lang| {
        let nested_map = TypeName::map(
            TypeName::primitive("VeryLongKeyTypeName"),
            TypeName::readonly_array(TypeName::primitive("VeryLongValueTypeName")),
        );
        let simple_map = TypeName::map(
            TypeName::primitive("VeryLongKeyTypeName"),
            TypeName::primitive("VeryLongValueTypeName"),
        );
        let single_array = TypeName::array(TypeName::primitive("VeryLongElementTypeName"));
        let nested_array = TypeName::array(simple_map.clone());
        let wildcard_map = TypeName::map(
            TypeName::wildcard_super(TypeName::primitive("VeryLongLowerBoundTypeName")),
            TypeName::wildcard_extends(TypeName::primitive("VeryLongUpperBoundTypeName")),
        );
        let star_list = TypeName::readonly_array(TypeName::wildcard());
        let callable_type = TypeName::callable(
            vec![
                CallableParam::Single {
                    name: None,
                    type_name: TypeName::primitive("VeryLongFirstParameterType"),
                    presence: CallableParamPresence::Required,
                },
                CallableParam::Single {
                    name: None,
                    type_name: TypeName::primitive("VeryLongSecondParameterType"),
                    presence: CallableParamPresence::Required,
                },
            ],
            vec![TypeName::primitive("VeryLongReturnTypeName")],
        );
        let opt_callable = TypeName::optional(callable_type.clone());

        let config = TypeSpec::builder("Config", TypeKind::Class)
            .visibility(Visibility::Public)
            .add_field(
                FieldSpec::builder("configuredEntries", nested_map)
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .initializer(
                        sigil_quote!(Kotlin {
                            buildDefaultConfiguredEntries(firstArg, secondArg, thirdArg)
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
                        sigil_quote!(Kotlin {
                            computeVeryLongInitializerName(firstArgument, secondArgument)
                        })
                        .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("longConstant", TypeName::primitive("String"))
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .initializer(
                        CodeBlock::of("\"a_very_long_string_literal_value_here\"", ()).unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("singleArray", single_array)
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .initializer(CodeBlock::of("emptyArray()", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("nestedArray", nested_array)
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .initializer(CodeBlock::of("emptyArray()", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("boundedWildcards", wildcard_map)
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .initializer(CodeBlock::of("emptyMap()", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("starList", star_list)
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .initializer(CodeBlock::of("emptyList()", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("handler", callable_type)
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .initializer(CodeBlock::of("TODO()", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("optHandler", opt_callable)
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .initializer(CodeBlock::of("null", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder(
                    "nestedEntry",
                    TypeName::associated_type(TypeName::primitive("Outer"), None, "Inner"),
                )
                .visibility(Visibility::Private)
                .annotate(AnnotationSpec::new("Inject"))
                .initializer(CodeBlock::of("TODO()", ()).unwrap())
                .build()
                .unwrap(),
            )
            .add_property(
                PropertySpec::builder("computedCount", TypeName::primitive("Int"))
                    .visibility(Visibility::Public)
                    .annotate(AnnotationSpec::new("Deprecated").arg("\"old\""))
                    .getter(CodeBlock::of("return 0", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_property(
                PropertySpec::builder("computedEntries", simple_map)
                    .visibility(Visibility::Public)
                    .getter(CodeBlock::of("return emptyMap()", ()).unwrap())
                    .setter("value", CodeBlock::of("println(value)", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        FileSpec::builder_with("Config.kt", lang)
            .add_type(config)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires ktfmt 0.65.1 and JDK; run scripts/check-ktfmt-kotlin.sh"]
fn classes_interfaces_enums_aliases_and_value_classes_are_ktfmt_fixed_points() {
    assert_ktfmt_all_styles_widths(&NARROW_AND_STANDARD_WIDTHS, |lang| {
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

        let annotated_user = TypeSpec::builder("AnnotatedUser", TypeKind::Struct)
            .visibility(Visibility::Public)
            .add_primary_constructor_param(
                ParameterSpec::builder("id", TypeName::primitive("String"))
                    .is_property()
                    .annotate_storage(
                        AnnotationSpec::importable(TypeName::importable(
                            "com.example.json",
                            "JsonProperty",
                        ))
                        .arg("\"user_id\""),
                    )
                    .build()
                    .unwrap(),
            )
            .add_primary_constructor_param(
                ParameterSpec::builder("name", TypeName::primitive("String"))
                    .is_property()
                    .storage_visibility(Visibility::Private)
                    .annotate_storage(AnnotationSpec::new("NotBlank"))
                    .build()
                    .unwrap(),
            )
            .add_primary_constructor_param(
                ParameterSpec::builder("email", TypeName::primitive("String"))
                    .is_property()
                    .default_value(CodeBlock::of("\"a@b.com\"", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let short_annotated = TypeSpec::builder("ShortAnnotated", TypeKind::Struct)
            .visibility(Visibility::Public)
            .add_primary_constructor_param(
                ParameterSpec::builder("x", TypeName::primitive("Int"))
                    .is_property()
                    .annotate_storage(AnnotationSpec::new("Ann"))
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let container = TypeSpec::builder("Container", TypeKind::Class)
            .visibility(Visibility::Public)
            .add_generic_param(
                GenericParamSpec::single("FirstTypeParam")
                    .unwrap()
                    .with_bound(TypeName::application(
                        TypeName::primitive("Comparable"),
                        vec![TypeArgument::Single(TypeName::parameter("FirstTypeParam"))],
                    ))
                    .unwrap()
                    .with_bound(TypeName::primitive("Serializable"))
                    .unwrap(),
            )
            .add_generic_param(
                GenericParamSpec::single("SecondTypeParam")
                    .unwrap()
                    .with_bound(TypeName::primitive("Closeable"))
                    .unwrap()
                    .with_bound(TypeName::primitive("AutoCloseable"))
                    .unwrap(),
            )
            .extends(TypeName::application(
                TypeName::importable("com.example.base", "BaseClass"),
                vec![TypeArgument::Single(TypeName::parameter("FirstTypeParam"))],
            ))
            .implements(TypeName::importable("com.example.auth", "FirstInterface"))
            .implements(TypeName::importable("com.example.audit", "SecondInterface"))
            .add_field(
                FieldSpec::builder("x", TypeName::primitive("Int"))
                    .is_readonly()
                    .initializer(CodeBlock::of("1", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let where_only = TypeSpec::builder("WhereOnly", TypeKind::Class)
            .visibility(Visibility::Public)
            .add_generic_param(GenericParamSpec::single("T").unwrap())
            .add_generic_param(GenericParamSpec::single("U").unwrap())
            .add_where_constraint(
                TypeName::parameter("T"),
                vec![TypeName::primitive("VeryLongFirstBoundName")],
            )
            .add_where_constraint(
                TypeName::parameter("U"),
                vec![TypeName::primitive("VeryLongSecondBoundName")],
            )
            .add_field(
                FieldSpec::builder("x", TypeName::primitive("Int"))
                    .is_readonly()
                    .initializer(CodeBlock::of("1", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let single_where = TypeSpec::builder("SingleWhere", TypeKind::Class)
            .visibility(Visibility::Public)
            .add_generic_param(GenericParamSpec::single("T").unwrap())
            .add_where_constraint(
                TypeName::parameter("T"),
                vec![TypeName::primitive("A"), TypeName::primitive("B")],
            )
            .build()
            .unwrap();

        let combined_repo = TypeSpec::builder("CombinedRepo", TypeKind::Interface)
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

        let plain_enum = TypeSpec::builder("Color", TypeKind::Enum)
            .visibility(Visibility::Public)
            .annotate(AnnotationSpec::new("Suppress").arg("\"UNUSED\""))
            .add_variant(
                EnumVariantSpec::builder("RED")
                    .annotate(AnnotationSpec::new("SerialName").arg("\"red\""))
                    .build()
                    .unwrap(),
            )
            .add_variant(EnumVariantSpec::new("GREEN").unwrap())
            .add_variant(EnumVariantSpec::new("BLUE").unwrap())
            .build()
            .unwrap();

        let http_enum = TypeSpec::builder("HttpCode", TypeKind::Enum)
            .visibility(Visibility::Public)
            .add_primary_constructor_param(
                ParameterSpec::builder("code", TypeName::primitive("Int"))
                    .is_property()
                    .build()
                    .unwrap(),
            )
            .add_primary_constructor_param(
                ParameterSpec::builder("reason", TypeName::primitive("String"))
                    .is_property()
                    .build()
                    .unwrap(),
            )
            .implements(TypeName::primitive("FirstInterface"))
            .implements(TypeName::primitive("SecondInterface"))
            .add_variant(
                EnumVariantSpec::builder("OK")
                    .constructor_argument(sigil_quote!(Kotlin { 200 }).unwrap())
                    .constructor_argument(sigil_quote!(Kotlin { "OK" }).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_variant(
                EnumVariantSpec::builder("INTERNAL_SERVER_ERROR")
                    .constructor_argument(CodeBlock::of("500", ()).unwrap())
                    .constructor_argument(
                        CodeBlock::of("\"Internal Server Error With Very Long Description\"", ())
                            .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("extra", TypeName::primitive("Int"))
                    .is_readonly()
                    .initializer(CodeBlock::of("0", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("describe")
                    .returns(vec![TypeName::primitive("String")])
                    .body(CodeBlock::of("return reason", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let long_alias = TypeSpec::builder("MapOfVeryLongThings", TypeKind::TypeAlias)
            .visibility(Visibility::Public)
            .add_generic_param(GenericParamSpec::single("FirstGenericParam").unwrap())
            .add_generic_param(GenericParamSpec::single("SecondGenericParam").unwrap())
            .extends(TypeName::map(
                TypeName::parameter("FirstGenericParam"),
                TypeName::readonly_array(TypeName::parameter("SecondGenericParam")),
            ))
            .build()
            .unwrap();

        let short_alias = TypeSpec::builder("ShortAlias", TypeKind::TypeAlias)
            .visibility(Visibility::Public)
            .extends(TypeName::primitive("String"))
            .build()
            .unwrap();

        let long_value_class = TypeSpec::builder("VeryLongValueClassName", TypeKind::Newtype)
            .visibility(Visibility::Public)
            .annotate(AnnotationSpec::new("JvmInline"))
            .add_generic_param(
                GenericParamSpec::single("T")
                    .unwrap()
                    .with_bound(TypeName::application(
                        TypeName::primitive("Comparable"),
                        vec![TypeArgument::Single(TypeName::parameter("T"))],
                    ))
                    .unwrap(),
            )
            .add_where_constraint(
                TypeName::parameter("T"),
                vec![TypeName::primitive("Serializable")],
            )
            .extends(TypeName::map(
                TypeName::primitive("String"),
                TypeName::parameter("T"),
            ))
            .build()
            .unwrap();

        let short_value_class = TypeSpec::builder("ShortValue", TypeKind::Newtype)
            .visibility(Visibility::Public)
            .annotate(AnnotationSpec::new("JvmInline"))
            .extends(TypeName::primitive("Int"))
            .build()
            .unwrap();

        FileSpec::builder_with("Types.kt", lang)
            .add_type(empty_class)
            .add_type(empty_interface)
            .add_type(empty_enum)
            .add_type(annotated_user)
            .add_type(short_annotated)
            .add_type(container)
            .add_type(where_only)
            .add_type(single_where)
            .add_type(combined_repo)
            .add_type(plain_enum)
            .add_type(http_enum)
            .add_type(long_alias)
            .add_type(short_alias)
            .add_type(long_value_class)
            .add_type(short_value_class)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires ktfmt 0.65.1 and JDK; run scripts/check-ktfmt-kotlin.sh"]
fn functions_methods_and_secondary_constructors_are_ktfmt_fixed_points() {
    assert_ktfmt_all_styles_widths(&NARROW_AND_STANDARD_WIDTHS, |lang| {
        let map_t_u = TypeName::map(TypeName::parameter("T"), TypeName::parameter("U"));
        let long_map = TypeName::map(
            TypeName::primitive("VeryLongKeyTypeName"),
            TypeName::primitive("VeryLongValueTypeName"),
        );

        let noop = FunSpec::builder("noop")
            .body(CodeBlock::builder().build().unwrap())
            .build()
            .unwrap();

        let transform = FunSpec::builder("transformData")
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
                    .unwrap()
                    .with_bound(TypeName::primitive("AutoCloseable"))
                    .unwrap(),
            )
            .add_param(
                ParameterSpec::new(
                    "firstArgument",
                    TypeName::map(TypeName::primitive("String"), TypeName::parameter("T")),
                )
                .unwrap(),
            )
            .add_param(
                ParameterSpec::new(
                    "secondArgument",
                    TypeName::readonly_array(TypeName::parameter("U")),
                )
                .unwrap(),
            )
            .add_param(
                ParameterSpec::builder("defaultFlag", TypeName::primitive("Boolean"))
                    .default_value(CodeBlock::of("true", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .returns(vec![map_t_u])
            .body(CodeBlock::of("return emptyMap()", ()).unwrap())
            .build()
            .unwrap();

        let no_params_long_ret = FunSpec::builder("noParamsLongReturn")
            .returns(vec![long_map.clone()])
            .body(CodeBlock::of("return emptyMap()", ()).unwrap())
            .build()
            .unwrap();

        let single_param_long_ret = FunSpec::builder("singleParamLongReturn")
            .add_param(ParameterSpec::new("a", TypeName::primitive("Int")).unwrap())
            .returns(vec![long_map])
            .body(CodeBlock::of("return emptyMap()", ()).unwrap())
            .build()
            .unwrap();

        let suspend_fn = FunSpec::builder("fetchUser")
            .is_async()
            .annotate(AnnotationSpec::new("Suppress").arg("\"UNUSED\""))
            .add_param(ParameterSpec::new("id", TypeName::primitive("String")).unwrap())
            .returns(vec![TypeName::importable("com.example.model", "User")])
            .body(CodeBlock::of("return api.fetchUser(id)", ()).unwrap())
            .build()
            .unwrap();

        let service = TypeSpec::builder("Service", TypeKind::Class)
            .visibility(Visibility::Public)
            .extends(TypeName::primitive("BaseService"))
            .add_method(
                FunSpec::builder("constructor")
                    .is_constructor()
                    .add_param(
                        ParameterSpec::new("firstName", TypeName::primitive("String")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("secondName", TypeName::primitive("String")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("thirdName", TypeName::primitive("String")).unwrap(),
                    )
                    .delegation(
                        sigil_quote!(Kotlin {
                            super(firstName, secondName, thirdName)
                        })
                        .unwrap(),
                    )
                    .body(CodeBlock::builder().build().unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("constructor")
                    .is_constructor()
                    .add_param(ParameterSpec::new("a", TypeName::primitive("Int")).unwrap())
                    .delegation(
                        sigil_quote!(Kotlin {
                            this(a.toString(), "", "")
                        })
                        .unwrap(),
                    )
                    .body(CodeBlock::of("println(a)", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("constructor")
                    .is_constructor()
                    .delegation(
                        sigil_quote!(Kotlin {
                            super(firstVeryLongArg, secondVeryLongArg, thirdVeryLongArg)
                        })
                        .unwrap(),
                    )
                    .body(CodeBlock::builder().build().unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("toString")
                    .is_override()
                    .returns(vec![TypeName::primitive("String")])
                    .body(CodeBlock::of("return \"Service\"", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        FileSpec::builder_with("Functions.kt", lang)
            .add_function(noop)
            .add_function(transform)
            .add_function(no_params_long_ret)
            .add_function(single_param_long_ret)
            .add_function(suspend_fn)
            .add_type(service)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires ktfmt 0.65.1 and JDK; run scripts/check-ktfmt-kotlin.sh"]
fn closed_sums_are_ktfmt_fixed_points() {
    assert_ktfmt_all_styles_widths(&NARROW_AND_STANDARD_WIDTHS, |lang| {
        let empty_sum = ClosedSumSpec::builder("EmptyOutcome")
            .visibility(Visibility::Public)
            .build()
            .unwrap();

        let outcome = ClosedSumSpec::builder("Outcome")
            .visibility(Visibility::Public)
            .annotate(AnnotationSpec::new("Suppress").arg("\"UNUSED\""))
            .doc("Sealed result hierarchy.")
            .doc("")
            .doc("@see Pending")
            .add_case(
                ClosedSumCaseSpec::builder("Pending")
                    .annotate(AnnotationSpec::new("SerialName").arg("\"pending\""))
                    .build()
                    .unwrap(),
            )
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
                        FieldSpec::of("amountCents", TypeName::primitive("Long")),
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

        FileSpec::builder_with("Outcome.kt", lang)
            .add_closed_sum(empty_sum)
            .add_closed_sum(outcome)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires ktfmt 0.65.1 and JDK; run scripts/check-ktfmt-kotlin.sh"]
fn imports_and_import_only_file_are_ktfmt_fixed_points() {
    assert_ktfmt_all_styles(|lang| {
        FileSpec::builder_with("ImportsOnly.kt", lang)
            .add_import(ImportSpec::named("kotlin.collections", "List"))
            .add_import(ImportSpec::named("kotlinx.coroutines", "CoroutineScope"))
            .add_import(ImportSpec::named("java.util", "UUID"))
            .add_import(ImportSpec::named("javax.inject", "Inject"))
            .add_import(ImportSpec::named("com.example.model", "User"))
            .add_import(ImportSpec::named("io.ktor.server", "Application"))
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires ktfmt 0.65.1 and JDK; run scripts/check-ktfmt-kotlin.sh"]
fn quoted_kotlin_layout_spacing_and_control_flow_are_ktfmt_fixed_points() {
    assert_ktfmt_all_styles_widths(&QUOTED_WIDTHS, |lang| {
        let extra_args = ["firstLongArg", "secondLongArg", "thirdLongArg"];
        let indices = ["firstIndex", "secondIndex", "thirdIndex"];
        let tail_indices = ["secondIndex", "thirdIndex"];
        let ann = TypeName::importable("com.example.json", "JsonProperty");
        let helper = "transform";
        let loop_label = "outer";

        let quoted = sigil_quote!(Kotlin {
            @Suppress("UNCHECKED_CAST", "DEPRECATION", "UNUSED_PARAMETER")
            fun <T : Comparable<T>> demo(items: List<Int>, name: String?, map: MutableMap<String, Int>) {
                val a = foo(firstArg, secondArg, thirdArg, fourthArg)
                val b = singleCall(veryLongArgumentExpressionNameHere)
                val c = nestedCall(innerCall(firstInnerArg, secondInnerArg, thirdInnerArg))
                val looped = computeValue($for(arg in &extra_args; separator = ", ") { $N(*arg) })
                val sub1 = map["very_long_key_name_for_subscript_test_here"]
                val sub2 = items[firstIndex, secondIndex, thirdIndex, fourthIndex]
                val subLoop = items[$for(i in &indices; separator = ", ", trailing = true) { $N(*i) }]
                val subMixed = items[firstIndex, $for(i in &tail_indices; separator = ", ") { $N(*i) }]
                val bang1 = name!!.length
                val bang2 = x!! + 1
                val bang3 = x!! as Int
                val bang4 = foo()!!.bar
                val range = 0..<10
                val closedRange = 0..10
                val safeStr = name as? String ?: "default"
                val safeLen = safeStr?.length ?: 0
                val membership = safeLen !in 0..10 && name !is Int
                val ref1 = String::length
                val ref2 = ::$N(helper)
                val evens = items.filter { it > 0 }.map { it * 2 }
                val mapped = items.map { x: Int -> x + 1 }
                val fnLit = { a: Int, b: Int -> a + b }
                val emptyLambda = {}
                val ml = {
                    val x = 1
                    x + 2
                }
                with(builder) { append(1) }
                with(builder) {
                    append(1)
                    append(2)
                }
                items.forEach {
                    if (it == 0) return@forEach
                    println(it)
                }
                items.forEach lit@{ if (it == 0) return@lit }
                items.forEach lit@{
                    if (it == 0) return@lit
                    println(it)
                }
                $N(loop_label)@ for (item: Int in items) {
                    if (item < 0) break@outer
                }
                if (safeLen > 10) {
                    println("large")
                } else if (safeLen > 0) {
                    println("small")
                } else {
                    println("empty")
                }
                when (safeLen) {
                    0 -> { log("zero") }
                    1 -> log("one")
                    else -> { log("other") }
                }
                try {
                    work()
                } catch (e: IllegalArgumentException) {
                    recover(e)
                } finally {
                    cleanup()
                }
                do {
                    step()
                } while (hasNext())
                loop@ do {
                    step()
                } while (hasNext())
                val where: String = "here"
                register(object : Listener {})
                val cmp = MAX < LIMIT && FOO > BAR
                val modCmp = data < limit && value < limit
                val short = 1 $comment("trailing comment")
                val noted = compute(firstArg, secondArg) $comment("note")
                call(firstArg, $comment("first") secondArg)
            }

            fun exprBody(firstArg: String, secondArg: String): String = computeResult(firstArg, secondArg)

            fun getEvens(items: List<Int>) = items.filter { it > 0 }.map { it * 2 }

            fun makeAdder() = { x: Int -> x + 1 }

            fun interface Predicate<T> : Base<T> {
                fun test(x: T): Boolean
            }

            typealias QuotedAlias<First, Second> = Map<First, List<Second>>

            typealias VeryLongTypeAliasName<FirstLongParam, SecondLongParam> = Int

            sealed class Result<out T> {
                data class Success<T>(@field:$T(ann)("k") val value: T) : Result<T>()

                data class Err(val msg: String) : Result<Nothing>()
            }

            val genericCall = emptyMap<VeryLongFirstKeyType, VeryLongSecondValueType>()

            inline fun <reified T> parse(raw: String): T {
                return TODO()
            }

            fun <VeryLongFirstTypeParam, VeryLongSecondTypeParam> identity(x: VeryLongFirstTypeParam): VeryLongFirstTypeParam {
                return x
            }

            class Accessors {
                init {
                    println("init")
                }

                var value: Int = 0
                $>
                get() {
                    return field
                }
                set(v) {
                    field = v
                }
                $<

                val emptyGet: Int
                $>
                get() {}
                $<

                val computed: List<Int>
                $>
                get() = items.filter { it > 0 }
                $<

                constructor(x: Int) {
                    value = x
                }

                companion object {
                    const val MAX = 10
                }
            }
        })
        .unwrap();

        FileSpec::builder_with("Quoted.kt", lang)
            .add_code(quoted)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires ktfmt 0.65.1 and JDK; run scripts/check-ktfmt-kotlin.sh"]
fn ktfmt_oracle_fails_closed_on_invalid_or_unformatted_kotlin() {
    let lang = Kotlin::new();

    // 1. Syntax error fails with non-zero status and non-empty stderr.
    let broken = "class Broken { fun f( { }\n";
    let broken_output = run_ktfmt(broken, 80, &lang);
    assert!(
        !broken_output.status.success() || !broken_output.stderr.is_empty(),
        "expected ktfmt to reject invalid Kotlin syntax"
    );

    // 2. Unformatted Kotlin does not match fixed point.
    let unformatted = "class Bad{fun f(a:Int,b:Int){return}}\n";
    let unformatted_output = run_ktfmt(unformatted, 80, &lang);
    assert!(unformatted_output.status.success());
    let formatted = String::from_utf8_lossy(&unformatted_output.stdout);
    assert_ne!(
        formatted, unformatted,
        "expected ktfmt to reformat unformatted Kotlin"
    );
}
