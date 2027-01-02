use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::Once;

use sigil_stitch::lang::scala::Scala;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::annotation_spec::AnnotationSpec;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::property_spec::PropertySpec;
use sigil_stitch::spec::where_spec::{
    CallableParam, CallableParamPresence, GenericParamDomain, KindExpr, TypeArgument,
};

const SPEC_WIDTHS: [usize; 4] = [45, 60, 80, 100];
const QUOTED_WIDTHS: [usize; 3] = [60, 80, 100];

fn scalafmt_bin_path() -> PathBuf {
    if let Ok(path) = std::env::var("SIGIL_SCALAFMT_BIN")
        && !path.is_empty()
    {
        return PathBuf::from(path);
    }
    let cache_root = std::env::var("XDG_CACHE_HOME")
        .ok()
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var("HOME").expect("HOME or SIGIL_SCALAFMT_BIN must be set"))
                .join(".cache")
        });
    cache_root
        .join("sigil-stitch")
        .join("scalafmt-3.11.5")
        .join("scalafmt")
}

fn scalafmt_config(width: usize, indent_len: usize) -> String {
    let defn_indent = indent_len * 2;
    format!(
        "version = 3.11.5\n\
         runner.dialect = scala3\n\
         maxColumn = {width}\n\
         indent.main = {indent_len}\n\
         indent.callSite = {indent_len}\n\
         indent.defnSite = {defn_indent}\n\
         indent.extendSite = {defn_indent}\n\
         docstrings.style = keep\n\
         docstrings.forceBlankLineBefore = false"
    )
}

fn run_scalafmt(source: &str, width: usize, lang: &Scala) -> Output {
    static CHECK_VERSION: Once = Once::new();
    let bin = scalafmt_bin_path();
    assert!(
        bin.is_file(),
        "scalafmt 3.11.5 binary not found at {}; run scripts/check-scalafmt-scala.sh",
        bin.display()
    );
    CHECK_VERSION.call_once(|| {
        let output = Command::new(&bin)
            .arg("--version")
            .output()
            .expect("run scalafmt --version");
        assert!(
            output.status.success(),
            "scalafmt --version failed: {output:?}"
        );
        let version = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            version.trim(),
            "scalafmt 3.11.5",
            "unexpected scalafmt oracle version; run scripts/check-scalafmt-scala.sh"
        );
    });

    let indent_len = match lang.indent.as_str() {
        "  " => 2,
        "    " => 4,
        other => panic!("unsupported Scala indent for scalafmt oracle: {other:?}"),
    };
    let config = scalafmt_config(width, indent_len);
    let mut child = Command::new(&bin)
        .args([
            "--config-str",
            &config,
            "--stdin",
            "--stdout",
            "--assume-filename",
            "Sample.scala",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn scalafmt 3.11.5");
    child
        .stdin
        .take()
        .expect("scalafmt stdin pipe")
        .write_all(source.as_bytes())
        .expect("write Scala source to scalafmt stdin");
    child.wait_with_output().expect("wait for scalafmt")
}

fn assert_scalafmt_fixed_point(source: &str, filename: &str, width: usize, lang: &Scala) {
    let output = run_scalafmt(source, width, lang);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let formatted = String::from_utf8_lossy(&output.stdout);
    let style_name = format!("{}-space", lang.indent.len());
    assert!(
        output.status.success() && stderr.is_empty(),
        "scalafmt ({style_name}) failed on {filename} at width {width} (status={:?}):\nstderr:\n{stderr}\ninput:\n{source}",
        output.status
    );
    assert_eq!(
        formatted, source,
        "scalafmt ({style_name}) changed {filename} at width {width}:\n--- expected (generated) ---\n{source}\n--- scalafmt output ---\n{formatted}"
    );
}

fn assert_scalafmt_all_styles_widths(widths: &[usize], build_file: impl Fn(Scala) -> FileSpec) {
    for lang in [Scala::new(), Scala::new().with_indent("    ")] {
        let file = build_file(lang.clone());
        for &width in widths {
            let rendered = file.render(width).unwrap();
            assert_scalafmt_fixed_point(&rendered, file.filename(), width, &lang);
        }
    }
}

#[test]
#[ignore = "requires scalafmt 3.11.5; run scripts/check-scalafmt-scala.sh"]
fn imports_only_and_grouped_imports_are_scalafmt_fixed_points() {
    assert_scalafmt_all_styles_widths(&SPEC_WIDTHS, |lang| {
        FileSpec::builder_with("ImportsOnly.scala", lang)
            .add_import(ImportSpec::named("scala.collection.immutable", "List"))
            .add_import(ImportSpec::named("scala.collection.mutable", "ListBuffer"))
            .add_import(ImportSpec::wildcard("scala.util"))
            .add_import(ImportSpec::named("java.util", "UUID"))
            .add_import(ImportSpec::named("javax.inject", "Inject"))
            .add_import(ImportSpec::named("com.example.model", "User"))
            .add_import(ImportSpec::named("org.apache.spark", "SparkContext"))
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires scalafmt 3.11.5; run scripts/check-scalafmt-scala.sh"]
fn type_names_fields_and_properties_are_scalafmt_fixed_points() {
    assert_scalafmt_all_styles_widths(&SPEC_WIDTHS, |lang| {
        let nested_map = TypeName::map(
            TypeName::primitive("VeryLongKeyTypeName"),
            TypeName::readonly_array(TypeName::primitive("VeryLongValueTypeName")),
        );
        let simple_map = TypeName::map(
            TypeName::primitive("VeryLongKeyTypeName"),
            TypeName::primitive("VeryLongValueTypeName"),
        );
        let single_array = TypeName::array(TypeName::primitive("VeryLongElementTypeName"));
        let nested_option = TypeName::optional(simple_map.clone());
        let tuple1 = TypeName::tuple(vec![TypeName::primitive("VeryLongElementTypeName")]);
        let tuple3 = TypeName::tuple(vec![
            TypeName::primitive("VeryLongFirstType"),
            TypeName::primitive("VeryLongSecondType"),
            TypeName::primitive("VeryLongThirdType"),
        ]);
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
        let zero_arg_callable = TypeName::callable(vec![], vec![TypeName::primitive("Unit")]);
        let union_type = TypeName::union(vec![
            TypeName::primitive("VeryLongFirstUnionMember"),
            TypeName::primitive("VeryLongSecondUnionMember"),
            TypeName::primitive("VeryLongThirdUnionMember"),
        ]);
        let intersection_type = TypeName::intersection(vec![
            TypeName::primitive("VeryLongFirstInterMember"),
            TypeName::primitive("VeryLongSecondInterMember"),
            TypeName::primitive("VeryLongThirdInterMember"),
        ]);
        let paren_union_in_inter = TypeName::intersection(vec![
            TypeName::union(vec![
                TypeName::primitive("VeryLongFirstUnionMember"),
                TypeName::primitive("VeryLongSecondUnionMember"),
            ]),
            TypeName::primitive("VeryLongInterMember"),
        ]);
        let paren_callable_in_union = TypeName::union(vec![
            callable_type.clone(),
            TypeName::primitive("VeryLongOtherType"),
        ]);
        let int_union = TypeName::union(vec![
            TypeName::integer_literal("200"),
            TypeName::integer_literal("201"),
            TypeName::integer_literal("2147483648"),
        ]);

        let config = TypeSpec::builder("Config", TypeKind::Class)
            .doc("Service configuration container.")
            .add_field(
                FieldSpec::builder("configuredEntries", nested_map)
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .initializer(
                        sigil_quote!(Scala {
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
                        sigil_quote!(Scala {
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
                FieldSpec::builder(
                    "shortName",
                    TypeName::primitive("VeryLongSimpleTypeNameThatOverflowsAlways"),
                )
                .is_readonly()
                .initializer(CodeBlock::of("???", ()).unwrap())
                .build()
                .unwrap(),
            )
            .add_field(
                FieldSpec::builder(
                    "veryLongFieldIdentifierNameHere",
                    TypeName::primitive("VeryLongSimpleTypeNameThatOverflowsAlways"),
                )
                .is_readonly()
                .initializer(CodeBlock::of("???", ()).unwrap())
                .build()
                .unwrap(),
            )
            .add_field(
                FieldSpec::builder(
                    "noInit",
                    TypeName::primitive("VeryLongSimpleTypeNameThatOverflowsAlways"),
                )
                .is_readonly()
                .build()
                .unwrap(),
            )
            .add_field(
                FieldSpec::builder(
                    "veryLongAbstractFieldIdentifierName",
                    TypeName::primitive("VeryLongSimpleTypeNameThatOverflowsAlways"),
                )
                .is_readonly()
                .build()
                .unwrap(),
            )
            .add_field(
                FieldSpec::builder("type_", TypeName::primitive("Int"))
                    .initializer(CodeBlock::of("1", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("singleArray", single_array)
                    .is_readonly()
                    .initializer(CodeBlock::of("Array.empty", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("nestedOption", nested_option)
                    .is_readonly()
                    .initializer(CodeBlock::of("None", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("singleTuple", tuple1)
                    .is_readonly()
                    .initializer(CodeBlock::of("???", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("tripleTuple", tuple3)
                    .is_readonly()
                    .initializer(CodeBlock::of("???", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("boundedWildcards", wildcard_map)
                    .is_readonly()
                    .initializer(CodeBlock::of("Map.empty", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("starList", star_list)
                    .is_readonly()
                    .initializer(CodeBlock::of("IArray.empty", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("handler", callable_type)
                    .is_readonly()
                    .initializer(CodeBlock::of("???", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("callback", zero_arg_callable)
                    .is_readonly()
                    .initializer(CodeBlock::of("() => ()", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder(
                    "nestedEntry",
                    TypeName::associated_type(TypeName::primitive("Outer"), None, "Inner"),
                )
                .annotate(
                    AnnotationSpec::new("deprecated")
                        .arg("\"old\"")
                        .arg("\"1.0\""),
                )
                .initializer(CodeBlock::of("???", ()).unwrap())
                .build()
                .unwrap(),
            )
            .add_property(
                PropertySpec::builder("computedCount", TypeName::primitive("Int"))
                    .annotate(
                        AnnotationSpec::new("deprecated")
                            .arg("\"old\"")
                            .arg("\"1.0\""),
                    )
                    .getter(CodeBlock::of("0", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_property(
                PropertySpec::builder("current_", TypeName::primitive("VeryLongReturnTypeName"))
                    .getter(CodeBlock::of("???", ()).unwrap())
                    .setter("value_", CodeBlock::of("println(value_)", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_property(
                PropertySpec::builder("computedEntries", simple_map)
                    .getter(CodeBlock::of("Map.empty", ()).unwrap())
                    .setter("value", CodeBlock::of("println(value)", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let union_alias = TypeSpec::builder("UnionAlias", TypeKind::TypeAlias)
            .extends(union_type)
            .build()
            .unwrap();
        let inter_alias = TypeSpec::builder("InterAlias", TypeKind::TypeAlias)
            .extends(intersection_type)
            .build()
            .unwrap();
        let paren_union_alias = TypeSpec::builder("ParenUnionInter", TypeKind::TypeAlias)
            .extends(paren_union_in_inter)
            .build()
            .unwrap();
        let paren_callable_alias = TypeSpec::builder("ParenCallableUnion", TypeKind::TypeAlias)
            .extends(paren_callable_in_union)
            .build()
            .unwrap();
        let status_alias = TypeSpec::builder("Status", TypeKind::TypeAlias)
            .extends(int_union)
            .build()
            .unwrap();

        FileSpec::builder_with("Config.scala", lang)
            .add_type(config)
            .add_type(union_alias)
            .add_type(inter_alias)
            .add_type(paren_union_alias)
            .add_type(paren_callable_alias)
            .add_type(status_alias)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires scalafmt 3.11.5; run scripts/check-scalafmt-scala.sh"]
fn classes_case_classes_traits_enums_aliases_and_newtypes_are_scalafmt_fixed_points() {
    assert_scalafmt_all_styles_widths(&SPEC_WIDTHS, |lang| {
        let empty_class = TypeSpec::builder("EmptyClass", TypeKind::Class)
            .build()
            .unwrap();
        let empty_trait = TypeSpec::builder("EmptyTrait", TypeKind::Trait)
            .build()
            .unwrap();
        let empty_enum = TypeSpec::builder("EmptyEnum", TypeKind::Enum)
            .build()
            .unwrap();
        let empty_case = TypeSpec::builder("EmptyCase", TypeKind::Struct)
            .build()
            .unwrap();
        let generic_empty_case = TypeSpec::builder("GenericEmptyCase", TypeKind::Struct)
            .add_generic_param(GenericParamSpec::single("VeryLongFirstTypeParam").unwrap())
            .add_generic_param(GenericParamSpec::single("VeryLongSecondTypeParam").unwrap())
            .extends(TypeName::primitive("VeryLongBaseClass"))
            .implements(TypeName::primitive("FirstTrait"))
            .implements(TypeName::primitive("SecondTrait"))
            .build()
            .unwrap();
        let edge_brace_class = TypeSpec::builder("VeryLongClassNameHereNowEdge", TypeKind::Class)
            .add_primary_constructor_param(
                ParameterSpec::new("a", TypeName::primitive("Int")).unwrap(),
            )
            .build()
            .unwrap();
        let edge_brace_generic =
            TypeSpec::builder("VeryLongGenericClassNameHereEdge", TypeKind::Class)
                .add_generic_param(GenericParamSpec::single("T").unwrap())
                .build()
                .unwrap();

        let user = TypeSpec::builder("User", TypeKind::Struct)
            .doc("A user case class.")
            .annotate(
                AnnotationSpec::new("JsonCodec")
                    .arg("veryLongFirstArgument")
                    .arg("veryLongSecondArgument")
                    .arg("veryLongThirdArgument"),
            )
            .add_primary_constructor_param(
                ParameterSpec::new("firstName", TypeName::primitive("String")).unwrap(),
            )
            .add_primary_constructor_param(
                ParameterSpec::new("lastName", TypeName::primitive("String")).unwrap(),
            )
            .add_primary_constructor_param(
                ParameterSpec::builder("age", TypeName::primitive("Int"))
                    .default_value(CodeBlock::of("0", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let container = TypeSpec::builder("Container", TypeKind::Class)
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
                    .with_context_bound(TypeName::primitive("Ordering"))
                    .unwrap()
                    .with_context_bound(TypeName::primitive("Numeric"))
                    .unwrap(),
            )
            .add_primary_constructor_param(
                ParameterSpec::builder("firstField", TypeName::primitive("String"))
                    .is_property()
                    .build()
                    .unwrap(),
            )
            .add_primary_constructor_param(
                ParameterSpec::builder("secondField", TypeName::primitive("Int"))
                    .is_mutable_property()
                    .storage_visibility(Visibility::Private)
                    .default_value(CodeBlock::of("42", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .extends(TypeName::application(
                TypeName::importable("com.example.base", "BaseClass"),
                vec![TypeArgument::Single(TypeName::parameter("FirstTypeParam"))],
            ))
            .implements(TypeName::importable("com.example.auth", "FirstTrait"))
            .implements(TypeName::importable("com.example.audit", "SecondTrait"))
            .add_field(
                FieldSpec::builder("ready", TypeName::primitive("Boolean"))
                    .is_readonly()
                    .initializer(CodeBlock::of("true", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let worker = TypeSpec::builder("Worker", TypeKind::Class)
            .extends(TypeName::application(
                TypeName::primitive("BaseWorker"),
                vec![
                    TypeArgument::Single(TypeName::primitive("VeryLongFirstTypeArg")),
                    TypeArgument::Single(TypeName::primitive("VeryLongSecondTypeArg")),
                ],
            ))
            .implements(TypeName::primitive("Logging"))
            .implements(TypeName::primitive("Serializable"))
            .build()
            .unwrap();

        let repo = TypeSpec::builder("Repository", TypeKind::Trait)
            .doc("Generic data repository.")
            .add_generic_param(
                GenericParamSpec::new(
                    "F",
                    GenericParamDomain::Single {
                        kind: Some(KindExpr::Constructor {
                            parameters: vec![KindExpr::Type],
                            result: Box::new(KindExpr::Type),
                        }),
                    },
                )
                .unwrap(),
            )
            .add_generic_param(
                GenericParamSpec::single("T")
                    .unwrap()
                    .with_bound(TypeName::application(
                        TypeName::primitive("Comparable"),
                        vec![TypeArgument::Single(TypeName::parameter("T"))],
                    ))
                    .unwrap(),
            )
            .extends(TypeName::application(
                TypeName::primitive("BaseRepository"),
                vec![TypeArgument::Single(TypeName::parameter("T"))],
            ))
            .extends(TypeName::primitive("Auditable"))
            .extends(TypeName::primitive("Closeable"))
            .add_method(
                FunSpec::builder("findById")
                    .add_param(ParameterSpec::new("id", TypeName::primitive("String")).unwrap())
                    .returns(vec![TypeName::optional(TypeName::parameter("T"))])
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let color = TypeSpec::builder("Color", TypeKind::Enum)
            .doc("Supported colors.")
            .add_variant(
                EnumVariantSpec::builder("Red")
                    .annotate(
                        AnnotationSpec::new("deprecated")
                            .arg("\"old\"")
                            .arg("\"1.0\""),
                    )
                    .build()
                    .unwrap(),
            )
            .add_variant(EnumVariantSpec::new("Green").unwrap())
            .add_variant(EnumVariantSpec::new("Blue").unwrap())
            .build()
            .unwrap();

        let long_alias = TypeSpec::builder("MapOfVeryLongThings", TypeKind::TypeAlias)
            .add_generic_param(GenericParamSpec::single("FirstGenericParam").unwrap())
            .add_generic_param(GenericParamSpec::single("SecondGenericParam").unwrap())
            .extends(TypeName::map(
                TypeName::parameter("FirstGenericParam"),
                TypeName::readonly_array(TypeName::parameter("SecondGenericParam")),
            ))
            .build()
            .unwrap();

        let short_alias = TypeSpec::builder("ShortAlias", TypeKind::TypeAlias)
            .visibility(Visibility::Private)
            .extends(TypeName::primitive("String"))
            .build()
            .unwrap();

        let long_newtype = TypeSpec::builder("VeryLongNewtypeName", TypeKind::Newtype)
            .add_generic_param(GenericParamSpec::single("FirstParam").unwrap())
            .add_generic_param(GenericParamSpec::single("SecondParam").unwrap())
            .extends(TypeName::map(
                TypeName::parameter("FirstParam"),
                TypeName::parameter("SecondParam"),
            ))
            .build()
            .unwrap();

        let short_newtype = TypeSpec::builder("Meters", TypeKind::Newtype)
            .extends(TypeName::primitive("Double"))
            .build()
            .unwrap();

        FileSpec::builder_with("Types.scala", lang)
            .add_type(empty_class)
            .add_type(empty_trait)
            .add_type(empty_enum)
            .add_type(empty_case)
            .add_type(generic_empty_case)
            .add_type(edge_brace_class)
            .add_type(edge_brace_generic)
            .add_type(user)
            .add_type(container)
            .add_type(worker)
            .add_type(repo)
            .add_type(color)
            .add_type(long_alias)
            .add_type(short_alias)
            .add_type(long_newtype)
            .add_type(short_newtype)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires scalafmt 3.11.5; run scripts/check-scalafmt-scala.sh"]
fn functions_methods_and_aux_constructors_are_scalafmt_fixed_points() {
    assert_scalafmt_all_styles_widths(&SPEC_WIDTHS, |lang| {
        let map_t_u = TypeName::map(TypeName::parameter("T"), TypeName::parameter("U"));
        let long_map = TypeName::map(
            TypeName::primitive("VeryLongKeyTypeName"),
            TypeName::primitive("VeryLongValueTypeName"),
        );

        let noop = FunSpec::builder("noop")
            .returns(vec![TypeName::primitive("Unit")])
            .body(CodeBlock::builder().build().unwrap())
            .build()
            .unwrap();

        let transform = FunSpec::builder("transformData")
            .doc("Transform incoming entries.")
            .annotate(
                AnnotationSpec::new("deprecated")
                    .arg("\"old\"")
                    .arg("\"1.0\""),
            )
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
                    .with_context_bound(TypeName::primitive("Ordering"))
                    .unwrap()
                    .with_context_bound(TypeName::primitive("Numeric"))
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
            .body(CodeBlock::of("Map.empty", ()).unwrap())
            .build()
            .unwrap();

        let no_params_long_ret = FunSpec::builder("noParamsLongReturn")
            .returns(vec![long_map.clone()])
            .body(CodeBlock::of("Map.empty", ()).unwrap())
            .build()
            .unwrap();

        let no_params_simple_long_ret = FunSpec::builder("veryLongZeroParamFunctionName")
            .returns(vec![TypeName::primitive("VeryLongReturnTypeNameHere")])
            .body(CodeBlock::of("???", ()).unwrap())
            .build()
            .unwrap();

        let generic_zero_param_overflow = FunSpec::builder("genericZeroParam")
            .add_generic_param(GenericParamSpec::single("VeryLongFirstTypeParam").unwrap())
            .add_generic_param(GenericParamSpec::single("VeryLongSecondTypeParam").unwrap())
            .returns(vec![TypeName::primitive(
                "VeryLongReturnTypeNameHereThatOverflows",
            )])
            .body(CodeBlock::of("???", ()).unwrap())
            .build()
            .unwrap();

        let generic_zero_param_map = FunSpec::builder("genericZeroParamMap")
            .add_generic_param(GenericParamSpec::single("VeryLongFirstTypeParam").unwrap())
            .add_generic_param(GenericParamSpec::single("VeryLongSecondTypeParam").unwrap())
            .returns(vec![long_map.clone()])
            .body(CodeBlock::of("Map.empty", ()).unwrap())
            .build()
            .unwrap();

        let single_param_long_ret = FunSpec::builder("singleParamLongReturn")
            .add_param(ParameterSpec::new("a", TypeName::primitive("Int")).unwrap())
            .returns(vec![long_map])
            .body(CodeBlock::of("Map.empty", ()).unwrap())
            .build()
            .unwrap();

        let service = TypeSpec::builder("Service", TypeKind::Class)
            .add_primary_constructor_param(
                ParameterSpec::new("first", TypeName::primitive("String")).unwrap(),
            )
            .add_primary_constructor_param(
                ParameterSpec::new("second", TypeName::primitive("String")).unwrap(),
            )
            .add_method(
                FunSpec::builder("this")
                    .add_param(
                        ParameterSpec::new("firstName", TypeName::primitive("String")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("secondName", TypeName::primitive("String")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("thirdName", TypeName::primitive("String")).unwrap(),
                    )
                    .body(CodeBlock::of("this(firstName, secondName)", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("toString")
                    .is_override()
                    .returns(vec![TypeName::primitive("String")])
                    .body(CodeBlock::of("\"Service\"", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        FileSpec::builder_with("Functions.scala", lang)
            .add_function(noop)
            .add_function(transform)
            .add_function(no_params_long_ret)
            .add_function(no_params_simple_long_ret)
            .add_function(generic_zero_param_overflow)
            .add_function(generic_zero_param_map)
            .add_function(single_param_long_ret)
            .add_type(service)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires scalafmt 3.11.5; run scripts/check-scalafmt-scala.sh"]
fn closed_sums_are_scalafmt_fixed_points() {
    assert_scalafmt_all_styles_widths(&SPEC_WIDTHS, |lang| {
        let outcome = ClosedSumSpec::builder("Outcome")
            .doc("Closed result hierarchy.")
            .doc("")
            .doc("@see Pending")
            .annotate(
                AnnotationSpec::new("deprecated")
                    .arg("\"old\"")
                    .arg("\"1.0\""),
            )
            .add_case(
                ClosedSumCaseSpec::builder("Pending")
                    .annotate(
                        AnnotationSpec::new("deprecated")
                            .arg("\"use Running\"")
                            .arg("\"1.0\""),
                    )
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
                        FieldSpec::of("using", TypeName::primitive("String")),
                        FieldSpec::of("amountCents", TypeName::primitive("Long")),
                        FieldSpec::of("currencyCode_", TypeName::primitive("String")),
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

        FileSpec::builder_with("Outcome.scala", lang)
            .add_closed_sum(outcome)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires scalafmt 3.11.5; run scripts/check-scalafmt-scala.sh"]
fn quoted_scala_statements_control_flow_operators_and_comments_are_scalafmt_fixed_points() {
    assert_scalafmt_all_styles_widths(&QUOTED_WIDTHS, |lang| {
        let dynamic_args = ["firstDynamicArg", "secondDynamicArg", "thirdDynamicArg"];
        let dynamic_params = [("firstParam", "String"), ("secondParam", "Int")];
        let type_params = ["VeryLongFirstTypeParam", "VeryLongSecondTypeParam"];
        let type_args = ["VeryLongFirstTypeArg", "VeryLongSecondTypeArg"];
        let ann = TypeName::importable("com.example.json", "JsonCodec");

        let quoted = sigil_quote!(Scala {
            import scala.collection.mutable.{ListBuffer, ArrayBuffer};

            object ScalaSample {
                private[example] val hidden: Int = 1;
                protected[example] val scoped: Int = 2;
                val x_ : Int = 1;
                type Applied = [X] =>> List[X];
                type AnyList = List[?];
                type Bounded = Map[? >: String, ? <: AnyRef];
                type Pair = (VeryLongFirstType, VeryLongSecondType);
                val pairVal: (VeryLongFirstType, VeryLongSecondType) = (firstVal, secondVal);

                def byName(block: => Int): Int = block;
                def evidence[A, B](ev1: A =:= B, ev2: A <:< AnyVal): Unit = {};
                def curried(firstArg: String, secondArg: Int)(implicit ctx: ExecutionContext): Result = {
                    runQuery(firstArg, secondArg);
                }
                def withUsing(arg: String)(using executionContext: ExecutionContext): Int = {
                    runCount(arg);
                }
                def parameterless: Int = {
                    val base = 1;
                    base + 1;
                }
                def dynamicFn($for((name, ty) in &dynamic_params; separator = ", ", trailing = true) { $N(*name): $L(*ty) }): Unit = {
                    val res = computeResult($for(arg in &dynamic_args; separator = ", ", trailing = true) { $N(*arg) });
                    println(res);
                }
                def mixedParams(head: Int, $for((name, ty) in &dynamic_params; separator = ", ", trailing = true) { $N(*name): $L(*ty) }): Unit = {
                    println(head);
                }
                def genLoop[$for(tp in &type_params; separator = ", ", trailing = true) { $N(*tp) }](x: Int): Unit = {
                    println(x);
                }
                @$T(ann)
                def annotatedDef(firstLongParam: String, secondLongParam: Int): Unit = {
                    println(firstLongParam);
                }

                val cons = 1 :: 2 :: Nil;
                val concat = xs ::: ys;
                val appended = init :+ last;
                val prepended = head +: tail;
                val spread2 = foo(xs: _*);
                val spread3 = foo(xs*);
                val spreadMid = foo(xs*, y);
                val spreadCommented = foo(xs* $comment("spread"), secondLongArgument);
                val spread2Commented = foo(xs: _* $comment("spread"));
                val wildcardAdd = (_: Int) + 1;
                val wildcardFn = (_: Int) => 1;
                val inlineLambda = list.map { x => x + 1 };
                val emptyLambda = list.map {};
                val chainedLambda = items.filter { x => x > 0 }.map { x => x * 2 };
                val multiLambda = list.map { x =>
                    val y = x + 1;
                    y * 2;
                }
                val longCall = computeVeryLongResult(firstLongArgument, secondLongArgument, thirdLongArgument);
                val longTuple = (firstLongElement, secondLongElement, thirdLongElement);
                val applied = create[VeryLongFirstType, VeryLongSecondType](firstArg, secondArg);
                val appliedLoop = create[$for(ta in &type_args; separator = ", ", trailing = true) { $N(*ta) }](firstArg, secondArg);
                val withComment = 42 $comment("trailing answer");
                val wrappedWithComment = compute(firstLongArgument $comment("first"), secondLongArgument $comment("second"));

                @tailrec
                def loop(n: Int): Int = {
                    if (n <= 0) {
                        0;
                    } else if (n == 1) {
                        1;
                    } else {
                        loop(n - 1);
                    }
                }

                def controlFlow(x: Int, xs: List[Int], any: Any): Unit = {
                    val matched = xs match {
                        case list @ head :: tail => list;
                        case Nil => Nil;
                    }

                    val label = x match {
                        case 1 => "one";
                        case n if n > 1 => "many";
                        case _ => "other";
                    }

                    val mixedMatch = any match {
                        case _: String => "str";
                        case veryLongPatternNameHere => computeVeryLongResult(firstLongArgument, secondLongArgument);
                        case 1 => if (cond) "a" else "b";
                        case _ => "other";
                    }

                    try {
                        risky();
                    } catch {
                        case e: IOException => handleIo(e);
                        case e: Exception => handleOther(e);
                    } finally {
                        cleanup();
                    }

                    val pairs = for {
                        firstItem <- fetchVeryLongFirstCollection();
                        secondItem <- fetchVeryLongSecondCollection(firstItem);
                    } yield (firstItem, secondItem);

                    val blocks = for {
                        a <- xs;
                        b <- xs;
                    } yield {
                        val sum = a + b;
                        sum * 2;
                    }

                    for (item: Int <- xs) {
                        println(item);
                    }

                    for (_: Int <- xs) {
                        step();
                    }

                    while (x > 0) {
                        step();
                    }
                }
            }
        })
        .unwrap();

        FileSpec::builder_with("Quoted.scala", lang)
            .add_code(quoted)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires scalafmt 3.11.5; run scripts/check-scalafmt-scala.sh"]
fn scalafmt_oracle_rejects_invalid_and_unformatted_scala() {
    let lang = Scala::new();
    let syntax_error = run_scalafmt("def broken( = {\n", 80, &lang);
    assert!(
        !syntax_error.status.success(),
        "scalafmt should reject invalid Scala syntax"
    );

    let unformatted = "val   x  =  1\n";
    let formatted_out = run_scalafmt(unformatted, 80, &lang);
    assert!(formatted_out.status.success());
    assert_ne!(
        String::from_utf8_lossy(&formatted_out.stdout),
        unformatted,
        "scalafmt should reformat non-canonical Scala input"
    );
}
