use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use sigil_stitch::lang::csharp::CSharp;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::annotation_spec::AnnotationSpec;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::where_spec::TypeArgument;

const NARROW_AND_STANDARD_WIDTHS: [usize; 4] = [45, 60, 80, 100];

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempCSharpierDir {
    path: PathBuf,
}

impl TempCSharpierDir {
    fn new(width: usize, indent_size: usize) -> Self {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "sigil-stitch-csharpier-{}-{id}-{width}-{indent_size}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create csharpier temp directory");
        fs::write(
            path.join(".csharpierrc.json"),
            format!(
                "{{\"printWidth\": {width}, \"useTabs\": false, \"indentSize\": {indent_size}}}\n"
            ),
        )
        .expect("write .csharpierrc.json for CSharpier");
        Self { path }
    }

    fn config_path(&self) -> PathBuf {
        self.path.join(".csharpierrc.json")
    }

    fn sample_path(&self) -> PathBuf {
        self.path.join("Sample.cs")
    }
}

impl Drop for TempCSharpierDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn cache_root() -> PathBuf {
    std::env::var("XDG_CACHE_HOME")
        .ok()
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var("HOME").expect("HOME must be set")).join(".cache")
        })
        .join("sigil-stitch")
}

fn dotnet_bin_path() -> PathBuf {
    if let Ok(path) = std::env::var("SIGIL_DOTNET_BIN")
        && !path.is_empty()
    {
        return PathBuf::from(path);
    }
    let cached = cache_root().join("dotnet").join("dotnet");
    if cached.is_file() {
        return cached;
    }
    PathBuf::from("dotnet")
}

fn csharpier_dll_path() -> PathBuf {
    if let Ok(path) = std::env::var("SIGIL_CSHARPIER_DLL")
        && !path.is_empty()
    {
        return PathBuf::from(path);
    }
    cache_root()
        .join("csharpier-1.4.3")
        .join("tools")
        .join("net10.0")
        .join("any")
        .join("CSharpier.dll")
}

fn run_csharpier(source: &str, width: usize, lang: &CSharp) -> Output {
    let dotnet = dotnet_bin_path();
    let dll = csharpier_dll_path();
    assert!(
        dll.is_file(),
        "CSharpier 1.4.3 DLL not found at {}; run scripts/check-csharpier-csharp.sh",
        dll.display()
    );
    let indent_size = match lang.indent.as_str() {
        "    " => 4,
        "  " => 2,
        other => panic!("unsupported C# indent for CSharpier oracle: {other:?}"),
    };
    let tmp = TempCSharpierDir::new(width, indent_size);
    let mut child = Command::new(&dotnet)
        .arg(&dll)
        .arg("format")
        .arg("--config-path")
        .arg(tmp.config_path())
        .arg("--write-stdout")
        .arg("--no-cache")
        .arg("--no-msbuild-check")
        .arg("--log-level")
        .arg("Error")
        .arg("--stdin-path")
        .arg(tmp.sample_path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn dotnet for CSharpier 1.4.3");
    child
        .stdin
        .take()
        .expect("CSharpier stdin pipe")
        .write_all(source.as_bytes())
        .expect("write C# source to CSharpier stdin");
    child.wait_with_output().expect("wait for CSharpier")
}

fn assert_csharpier_fixed_point(source: &str, filename: &str, width: usize, lang: &CSharp) {
    let output = run_csharpier(source, width, lang);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let formatted = String::from_utf8_lossy(&output.stdout);
    let style_name = if lang.indent == "  " {
        "2-space"
    } else {
        "4-space"
    };
    assert!(
        output.status.success() && stderr.is_empty(),
        "CSharpier ({style_name}) failed on {filename} at width {width} (status={:?}):\nstderr:\n{stderr}\ninput:\n{source}",
        output.status
    );
    assert_eq!(
        formatted, source,
        "CSharpier ({style_name}) changed {filename} at width {width}:\n--- expected (generated) ---\n{source}\n--- CSharpier output ---\n{formatted}"
    );
}

fn assert_csharpier_all_styles_widths(widths: &[usize], build_file: impl Fn(CSharp) -> FileSpec) {
    for lang in [CSharp::new(), CSharp::new().with_indent("  ")] {
        let file = build_file(lang.clone());
        for &width in widths {
            let rendered = file.render(width).unwrap();
            assert_csharpier_fixed_point(&rendered, file.filename(), width, &lang);
        }
    }
}

#[test]
#[ignore = "requires CSharpier 1.4.3 and .NET 10 runtime; run scripts/check-csharpier-csharp.sh"]
fn type_names_and_fields_are_csharpier_fixed_points() {
    assert_csharpier_all_styles_widths(&NARROW_AND_STANDARD_WIDTHS, |lang| {
        let dict_nested = TypeName::application(
            TypeName::importable("System.Collections.Generic", "Dictionary"),
            vec![
                TypeArgument::Single(TypeName::primitive("VeryLongKeyTypeName")),
                TypeArgument::Single(TypeName::readonly_array(TypeName::primitive(
                    "VeryLongValueTypeName",
                ))),
            ],
        );
        let list_simple = TypeName::array(TypeName::primitive("VeryLongElementTypeName"));
        let list_nested = TypeName::array(TypeName::readonly_array(TypeName::primitive(
            "VeryLongElementTypeName",
        )));
        let long_tuple = TypeName::tuple(vec![
            TypeName::primitive("VeryLongFirstTupleType"),
            TypeName::primitive("VeryLongSecondTupleType"),
            TypeName::primitive("VeryLongThirdTupleType"),
        ]);
        let short_tuple = TypeName::tuple(vec![
            TypeName::primitive("int"),
            TypeName::primitive("string"),
        ]);
        let optional_list = TypeName::optional(list_simple.clone());
        let qualified_list = TypeName::application(
            TypeName::qualified("System.Collections.Generic", "List"),
            vec![TypeArgument::Single(TypeName::primitive("string"))],
        );
        let nested_assoc = TypeName::associated_type(TypeName::primitive("Outer"), None, "Inner");
        let task_nullable_list = TypeName::application(
            TypeName::importable("System.Threading.Tasks", "Task"),
            vec![TypeArgument::Single(TypeName::optional(
                TypeName::readonly_array(TypeName::primitive("VeryLongElementTypeName")),
            ))],
        );
        let list_outer_inner = TypeName::array(TypeName::associated_type(
            TypeName::application(
                TypeName::primitive("Outer"),
                vec![TypeArgument::Single(TypeName::primitive(
                    "VeryLongElementTypeName",
                ))],
            ),
            None,
            "Inner",
        ));

        let config = TypeSpec::builder("Config", TypeKind::Class)
            .visibility(Visibility::Public)
            .add_field(
                FieldSpec::builder("_dict", dict_nested)
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("_items", list_simple)
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .initializer(
                        sigil_quote!(CSharp {
                            BuildVeryLongList(firstArg, secondArg, thirdArg)
                        })
                        .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("_nested", list_nested)
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("_longTuple", long_tuple)
                    .visibility(Visibility::Private)
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("_shortTuple", short_tuple)
                    .visibility(Visibility::Private)
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("_optional", optional_list)
                    .visibility(Visibility::Private)
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("_qualified", qualified_list)
                    .visibility(Visibility::Private)
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("_assoc", nested_assoc)
                    .visibility(Visibility::Private)
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("_taskNullableList", task_nullable_list)
                    .visibility(Visibility::Private)
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("_listOuterInner", list_outer_inner)
                    .visibility(Visibility::Private)
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("_colors", TypeName::primitive("Color[]"))
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .initializer(
                        sigil_quote!(CSharp {
                            [Color.Red, Color.Green, Color.Blue]
                        })
                        .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("_created", TypeName::primitive("Item[]"))
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .initializer(
                        sigil_quote!(CSharp {
                            [Create(1), Create(2), Create(3)]
                        })
                        .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("_longString", TypeName::primitive("string"))
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .initializer(
                        CodeBlock::of(
                            "\"a_very_long_string_literal_value_that_exceeds_width\"",
                            (),
                        )
                        .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("_numbers", TypeName::primitive("int[]"))
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .initializer(
                        sigil_quote!(CSharp {
                            [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
                        })
                        .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("_injected", TypeName::primitive("int"))
                    .visibility(Visibility::Private)
                    .annotate(AnnotationSpec::new("Inject"))
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("_documented", TypeName::primitive("string"))
                    .visibility(Visibility::Private)
                    .doc("<summary>Documented field.</summary>")
                    .initializer(CodeBlock::of("\"ok\"", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("class", TypeName::primitive("int"))
                    .visibility(Visibility::Private)
                    .is_static()
                    .initializer(CodeBlock::of("42", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        FileSpec::builder_with("Config.cs", lang)
            .add_type(config)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires CSharpier 1.4.3 and .NET 10 runtime; run scripts/check-csharpier-csharp.sh"]
fn classes_structs_interfaces_enums_and_imports_are_csharpier_fixed_points() {
    assert_csharpier_all_styles_widths(&NARROW_AND_STANDARD_WIDTHS, |lang| {
        let empty_class = TypeSpec::builder("EmptyClass", TypeKind::Class)
            .visibility(Visibility::Public)
            .doc("<summary>Empty class.</summary>")
            .annotate(AnnotationSpec::new("Serializable"))
            .build()
            .unwrap();
        let empty_struct = TypeSpec::builder("EmptyStruct", TypeKind::Struct)
            .visibility(Visibility::Public)
            .build()
            .unwrap();
        let empty_interface = TypeSpec::builder("IEmpty", TypeKind::Interface)
            .visibility(Visibility::Public)
            .build()
            .unwrap();
        let empty_enum = TypeSpec::builder("EmptyEnum", TypeKind::Enum)
            .visibility(Visibility::Public)
            .build()
            .unwrap();
        let empty_constrained = TypeSpec::builder("EmptyConstrained", TypeKind::Class)
            .visibility(Visibility::Public)
            .add_generic_param(GenericParamSpec::single("T").unwrap())
            .extends(TypeName::primitive("VeryLongBaseClassName"))
            .implements(TypeName::primitive("IFirstInterface"))
            .implements(TypeName::primitive("ISecondInterface"))
            .add_where_constraint(
                TypeName::parameter("T"),
                vec![
                    TypeName::primitive("VeryLongFirstConstraintInterface"),
                    TypeName::primitive("VeryLongSecondConstraintInterface"),
                    TypeName::primitive("new()"),
                ],
            )
            .build()
            .unwrap();

        let container = TypeSpec::builder("VeryLongContainer", TypeKind::Class)
            .visibility(Visibility::Public)
            .add_generic_param(
                GenericParamSpec::single("FirstGenericParam")
                    .unwrap()
                    .with_bound(TypeName::application(
                        TypeName::importable("System", "IComparable"),
                        vec![TypeArgument::Single(TypeName::parameter(
                            "FirstGenericParam",
                        ))],
                    ))
                    .unwrap()
                    .with_bound(TypeName::application(
                        TypeName::importable("System", "IEquatable"),
                        vec![TypeArgument::Single(TypeName::parameter(
                            "FirstGenericParam",
                        ))],
                    ))
                    .unwrap()
                    .with_bound(TypeName::primitive("new()"))
                    .unwrap(),
            )
            .add_generic_param(
                GenericParamSpec::single("SecondGenericParam")
                    .unwrap()
                    .with_bound(TypeName::primitive("class"))
                    .unwrap()
                    .with_bound(TypeName::importable("System", "IDisposable"))
                    .unwrap(),
            )
            .extends(TypeName::application(
                TypeName::importable("Alpha.Core", "BaseClass"),
                vec![TypeArgument::Single(TypeName::parameter(
                    "FirstGenericParam",
                ))],
            ))
            .implements(TypeName::importable(
                "Microsoft.Extensions.Logging",
                "ILogger",
            ))
            .implements(TypeName::importable("MyApp.Models", "IAuditable"))
            .add_field(
                FieldSpec::builder("_value", TypeName::parameter("FirstGenericParam"))
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let abstract_base = TypeSpec::builder("AbstractHandler", TypeKind::Class)
            .visibility(Visibility::Public)
            .is_abstract()
            .add_method(
                FunSpec::builder("Handle")
                    .visibility(Visibility::Public)
                    .is_abstract()
                    .returns(vec![TypeName::primitive("void")])
                    .add_param(ParameterSpec::new("input", TypeName::primitive("string")).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("Reset")
                    .visibility(Visibility::Public)
                    .returns(vec![TypeName::primitive("void")])
                    .body(CodeBlock::builder().build().unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let repo = TypeSpec::builder("IService", TypeKind::Interface)
            .visibility(Visibility::Public)
            .add_generic_param(GenericParamSpec::single("TKey").unwrap())
            .add_generic_param(GenericParamSpec::single("TValue").unwrap())
            .add_where_constraint(
                TypeName::parameter("TKey"),
                vec![TypeName::application(
                    TypeName::importable("System", "IComparable"),
                    vec![TypeArgument::Single(TypeName::parameter("TKey"))],
                )],
            )
            .add_method(
                FunSpec::builder("FetchItemsAsync")
                    .returns(vec![TypeName::application(
                        TypeName::importable("System.Threading.Tasks", "Task"),
                        vec![TypeArgument::Single(TypeName::readonly_array(
                            TypeName::parameter("TValue"),
                        ))],
                    )])
                    .add_param(ParameterSpec::new("key", TypeName::parameter("TKey")).unwrap())
                    .add_param(
                        ParameterSpec::builder(
                            "cancellationToken",
                            TypeName::importable("System.Threading", "CancellationToken"),
                        )
                        .default_value(CodeBlock::of("default", ()).unwrap())
                        .build()
                        .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("Parse")
                    .add_generic_param(GenericParamSpec::single("TOut").unwrap())
                    .add_where_constraint(
                        TypeName::parameter("TOut"),
                        vec![TypeName::primitive("new()")],
                    )
                    .returns(vec![TypeName::parameter("TOut")])
                    .add_param(ParameterSpec::new("raw", TypeName::primitive("string")).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let point = TypeSpec::builder("Point", TypeKind::Struct)
            .visibility(Visibility::Public)
            .add_field(
                FieldSpec::builder("X", TypeName::primitive("double"))
                    .visibility(Visibility::Public)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("Y", TypeName::primitive("double"))
                    .visibility(Visibility::Public)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let color = TypeSpec::builder("Color", TypeKind::Enum)
            .visibility(Visibility::Public)
            .add_variant(
                EnumVariantSpec::builder("Red")
                    .annotate(AnnotationSpec::new("Description").arg("\"red\""))
                    .discriminant(CodeBlock::of("1", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_variant(
                EnumVariantSpec::builder("Green")
                    .doc("<summary>Green color.</summary>")
                    .discriminant(CodeBlock::of("2", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_variant(
                EnumVariantSpec::builder("VeryLongVariantName")
                    .discriminant(
                        CodeBlock::of("VeryLongNamespace.VeryLongConstantIdentifierName", ())
                            .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let overflowing_where_bounds = TypeSpec::builder("Bounds", TypeKind::Class)
            .visibility(Visibility::Public)
            .add_generic_param(
                GenericParamSpec::single("T")
                    .unwrap()
                    .with_bound(TypeName::application(
                        TypeName::importable("System", "IComparable"),
                        vec![
                            TypeArgument::Single(TypeName::primitive("VeryLongFirst")),
                            TypeArgument::Single(TypeName::primitive("VeryLongSecond")),
                            TypeArgument::Single(TypeName::primitive("VeryLongThird")),
                        ],
                    ))
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("Check")
                    .visibility(Visibility::Public)
                    .add_generic_param(
                        GenericParamSpec::single("U")
                            .unwrap()
                            .with_bound(TypeName::application(
                                TypeName::importable("System", "IComparable"),
                                vec![
                                    TypeArgument::Single(TypeName::primitive("VeryLongFirst")),
                                    TypeArgument::Single(TypeName::primitive("VeryLongSecond")),
                                    TypeArgument::Single(TypeName::primitive("VeryLongThird")),
                                ],
                            ))
                            .unwrap()
                            .with_bound(TypeName::application(
                                TypeName::importable("System", "IEquatable"),
                                vec![TypeArgument::Single(TypeName::parameter("U"))],
                            ))
                            .unwrap(),
                    )
                    .returns(vec![TypeName::primitive("void")])
                    .body(CodeBlock::builder().build().unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        FileSpec::builder_with("Types.cs", lang)
            .add_type(empty_class)
            .add_type(empty_struct)
            .add_type(empty_interface)
            .add_type(empty_enum)
            .add_type(empty_constrained)
            .add_type(container)
            .add_type(abstract_base)
            .add_type(repo)
            .add_type(point)
            .add_type(color)
            .add_type(overflowing_where_bounds)
            .build()
            .unwrap()
    });

    // Import-only file emits a clean single trailing newline, sorting `_` before `.`.
    assert_csharpier_all_styles_widths(&[80], |lang| {
        FileSpec::builder_with("ImportsOnly.cs", lang)
            .add_import(ImportSpec::named("MyApp.Models", "User"))
            .add_import(ImportSpec::named("Foo.Bar", "Dot"))
            .add_import(ImportSpec::named("Foo_Bar", "Under"))
            .add_import(ImportSpec::named("System.Collections.Generic", "List"))
            .add_import(ImportSpec::named("System", "IDisposable"))
            .add_import(ImportSpec::named("Microsoft.Extensions.Logging", "ILogger"))
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires CSharpier 1.4.3 and .NET 10 runtime; run scripts/check-csharpier-csharp.sh"]
fn methods_and_constructors_are_csharpier_fixed_points() {
    assert_csharpier_all_styles_widths(&NARROW_AND_STANDARD_WIDTHS, |lang| {
        let dict_t_u = TypeName::application(
            TypeName::importable("System.Collections.Generic", "Dictionary"),
            vec![
                TypeArgument::Single(TypeName::parameter("TKey")),
                TypeArgument::Single(TypeName::parameter("TValue")),
            ],
        );
        let nullable_dict = TypeName::optional(TypeName::application(
            TypeName::importable("System.Collections.Generic", "Dictionary"),
            vec![
                TypeArgument::Single(TypeName::primitive("VeryLongKeyTypeName")),
                TypeArgument::Single(TypeName::primitive("VeryLongValueTypeName")),
            ],
        ));

        let service = TypeSpec::builder("Service", TypeKind::Class)
            .visibility(Visibility::Public)
            .add_method(
                FunSpec::builder("Service")
                    .is_constructor()
                    .is_static()
                    .body(CodeBlock::of("Initialize();", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("Service")
                    .is_constructor()
                    .visibility(Visibility::Public)
                    .add_param(
                        ParameterSpec::new("firstName", TypeName::primitive("string")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("secondName", TypeName::primitive("string")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::builder("retryCount", TypeName::primitive("int"))
                            .default_value(CodeBlock::of("3", ()).unwrap())
                            .build()
                            .unwrap(),
                    )
                    .body(CodeBlock::builder().build().unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("TransformData")
                    .visibility(Visibility::Public)
                    .is_static()
                    .add_generic_param(
                        GenericParamSpec::single("TKey")
                            .unwrap()
                            .with_bound(TypeName::application(
                                TypeName::importable("System", "IComparable"),
                                vec![TypeArgument::Single(TypeName::parameter("TKey"))],
                            ))
                            .unwrap()
                            .with_bound(TypeName::application(
                                TypeName::importable("System", "IEquatable"),
                                vec![TypeArgument::Single(TypeName::parameter("TKey"))],
                            ))
                            .unwrap(),
                    )
                    .add_generic_param(
                        GenericParamSpec::single("TValue")
                            .unwrap()
                            .with_bound(TypeName::primitive("class"))
                            .unwrap()
                            .with_bound(TypeName::primitive("new()"))
                            .unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new(
                            "firstArgument",
                            TypeName::application(
                                TypeName::importable("System.Collections.Generic", "Dictionary"),
                                vec![
                                    TypeArgument::Single(TypeName::primitive("string")),
                                    TypeArgument::Single(TypeName::parameter("TKey")),
                                ],
                            ),
                        )
                        .unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new(
                            "secondArgument",
                            TypeName::readonly_array(TypeName::parameter("TValue")),
                        )
                        .unwrap(),
                    )
                    .add_param(
                        ParameterSpec::builder("defaultFlag", TypeName::primitive("bool"))
                            .default_value(CodeBlock::of("true", ()).unwrap())
                            .build()
                            .unwrap(),
                    )
                    .returns(vec![dict_t_u])
                    .body(
                        sigil_quote!(CSharp {
                            return new Dictionary<TKey, TValue>();
                        })
                        .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("GetMap")
                    .visibility(Visibility::Public)
                    .returns(vec![nullable_dict])
                    .body(CodeBlock::of("return null;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("RunAsync")
                    .visibility(Visibility::Public)
                    .is_async()
                    .annotate(AnnotationSpec::new("Obsolete").arg("\"use RunV2Async\""))
                    .add_param(
                        ParameterSpec::builder("name", TypeName::primitive("string"))
                            .default_value(
                                sigil_quote!(CSharp {
                                    ComputeDefault(firstArg, secondArg)
                                })
                                .unwrap(),
                            )
                            .build()
                            .unwrap(),
                    )
                    .returns(vec![TypeName::importable("System.Threading.Tasks", "Task")])
                    .body(CodeBlock::of("await Task.Yield();", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("ToString")
                    .visibility(Visibility::Public)
                    .is_override()
                    .returns(vec![TypeName::primitive("string")])
                    .body(CodeBlock::of("return \"Service\";", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("NoopGeneric")
                    .visibility(Visibility::Public)
                    .add_generic_param(
                        GenericParamSpec::single("T")
                            .unwrap()
                            .with_bound(TypeName::primitive("class"))
                            .unwrap(),
                    )
                    .returns(vec![TypeName::primitive("void")])
                    .body(CodeBlock::builder().build().unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        FileSpec::builder_with("Functions.cs", lang)
            .add_type(service)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires CSharpier 1.4.3 and .NET 10 runtime; run scripts/check-csharpier-csharp.sh"]
fn quoted_control_flow_and_switch_are_csharpier_fixed_points() {
    assert_csharpier_all_styles_widths(&NARROW_AND_STANDARD_WIDTHS, |lang| {
        let cases = ["10", "20"];
        let include_extra = true;
        let flow_body = sigil_quote!(CSharp {
            if (x > 0) {
                Work();
            } else if (x < 0) {
                Other();
            } else {
                Fallback();
            }

            if (cond) { } else if (!cond) { } else { }

            if (cond) {
                Work();
            } else { }

            if (cond) { } else {
                Work();
            }

            if (CheckSomethingVeryLong(firstArg, secondArg, thirdArg)) {
                Work();
            }

            for (var i = 0; i < items.Length; i++) {
                Process(items[i]);
            }

            for (;;) { }

            for (var i = 0; i < 10; ) { }

            foreach (var item in GetItems(firstArg, secondArg, thirdArg)) {
                Process(item);
            }

            while (cond) {
                Step();
            }

            do {
                Step();
            } while (cond);

            do { } while (cond);

            try {
                Risky();
            } catch (InvalidOperationException ex) when (ex.Message.Length > 0) {
                Log(ex);
            } catch (Exception ex) {
                Log(ex);
            } catch {
                Rethrow();
            } finally {
                Cleanup();
            }

            try {
                Risky();
            } catch { } finally {
                Cleanup();
            }

            try {
                Risky();
            } catch (InvalidOperationException ex) when (ex.Message.Length > 0) { }

            using (var res = OpenResource(firstArg, secondArg, thirdArg)) {
                Use(res);
            }

            lock (syncRoot) {
                Critical();
            }

            fixed (int* p = items) {
                Read(p);
            }
            checked {
                x++;
            }
            unchecked {
                x--;
            }

            unsafe {
                int* q = null;
            }

            switch (x) {
                $comment("first branch")
                case 1:
                    DoOne();
                    $if(include_extra) {
                        DoExtra();
                    }
                    break;
                case 2:
                case 3:
                    DoTwoOrThree();
                    break;
                case 4: {
                    var local = 4;
                    Use(local);
                    break;
                }
                $for(&code in &cases) {
                    case $L(code):
                        Handle($L(code));
                        break;
                }
                $comment("fallback")
                default:
                    DoDefault();
                    break;
            }

            var area = shape switch {
                Circle c => c.Radius * c.Radius,
                Rect r => r.Width * r.Height,
                _ => 0,
            };
        })
        .unwrap();

        let flow = TypeSpec::builder("Flow", TypeKind::Class)
            .visibility(Visibility::Public)
            .add_method(
                FunSpec::builder("Run")
                    .visibility(Visibility::Public)
                    .returns(vec![TypeName::primitive("void")])
                    .add_param(ParameterSpec::new("x", TypeName::primitive("int")).unwrap())
                    .add_param(ParameterSpec::new("cond", TypeName::primitive("bool")).unwrap())
                    .add_param(ParameterSpec::new("items", TypeName::primitive("int[]")).unwrap())
                    .add_param(ParameterSpec::new("shape", TypeName::primitive("object")).unwrap())
                    .body(flow_body)
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        FileSpec::builder_with("ControlFlow.cs", lang)
            .add_type(flow)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires CSharpier 1.4.3 and .NET 10 runtime; run scripts/check-csharpier-csharp.sh"]
fn quoted_expressions_properties_initializers_and_operators_are_csharpier_fixed_points() {
    assert_csharpier_all_styles_widths(&NARROW_AND_STANDARD_WIDTHS, |lang| {
        let dynamic_args = ["firstDynamicArg", "secondDynamicArg", "thirdDynamicArg"];
        let dynamic_items = ["alphaItem", "betaItem", "gammaItem"];
        let dynamic_props = ["First = 1", "Second = 2"];
        let empty_entries: &[(&str, &str)] = &[];
        let three_entries = &[("A", "1"), ("B", "2"), ("C", "3")];

        let model_members = sigil_quote!(CSharp {
            public string Name { get; set; }
            public string Title { get; init; } = "";
            public string LongInit { get; init; } = "very_long_default_initializer_value_here";
            public string CallInit { get; init; } = ComputeVeryLong(firstArg, secondArg);
            public int Count { get; private set; }
            public int Computed {
                get { return _count; }
                set { _count = value; }
            }
            public int MultilineProp {
                get {
                    Log();
                    return _count;
                }
            }

            public int ArrowShort(int x) => x + 1;

            public int ArrowLong(int x) => ComputeSomethingVeryLong(firstArg, secondArg, thirdArg);

            public string ArrowSimple => VeryLongPropertyExpressionIdentifierName;

            public int[] ArrowCol => [firstItemName, secondItemName, thirdItemName];

            public Dictionary<VeryLongKey, VeryLongVal> ArrowDict => new Dictionary<VeryLongKey, VeryLongVal> { { "a", 1 }, { "b", 2 } };

            public Dictionary<VeryLongKey, VeryLongVal> ReturnDict() {
                return new Dictionary<VeryLongKey, VeryLongVal> { { "a", 1 }, { "b", 2 } };
            }

            public bool TryGet([NotNullWhen(true)] out string? value, [MyAttr("firstVeryLongArg", "secondVeryLongArg", "thirdVeryLongArg")] string name) {
                value = null;
                return false;
            }
        })
        .unwrap();

        let expr_body = sigil_quote!(CSharp {
            var a = new User { Name = "Ada", Age = 30 };
            var b = new User { Name = "Ada Lovelace", Email = "ada@example.com", Role = "Admin" };
            var c = new User { };
            var d = new[] { 1, 2, 3 };
            var e = new int[] { 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12 };
            var f = u with { Name = "Grace", Age = 40 };
            var f3 = u with { A = 1, B = 2, C = 3 };
            var g = new { Name = "Ada", Age = 30 };
            var g3 = new { A = 1, B = 2, C = 3 };
            var dynInit = new User { $for(&prop in &dynamic_props; separator = ", ") { $L(prop) } };
            var emptyDyn = new User { $for(&(k, v) in empty_entries; separator = ", ") { $N(k) = $L(v) } };
            var threeDyn = new User { $for(&(k, v) in three_entries; separator = ", ") { $N(k) = $L(v) } };
            var dict1 = new Dictionary<string, int> { { "a", 1 }, { "b", 2 } };
            var dict2 = new Dictionary<string, int> { ["alpha"] = 1, ["beta"] = 2, ["gamma"] = 3 };
            var fresh = new Dictionary<string, List<VeryLongValueTypeName>>();
            Task<IReadOnlyList<VeryLongTypeName>?> q1 = null;
            List<Outer<VeryLongTypeName>.Inner> q2 = null;
            int[] emptyCol = [];
            int[] shortCol = [1, 2, 3];
            int[] spreadCol = [.. first, .. second, third];
            int[] longCol = [firstItemName, secondItemName, thirdItemName, fourthItemName];
            int[] dynCol = [$for(item in &dynamic_items; separator = ", ") { $N(item) }];
            Process([firstItem, secondItem, thirdItem, fourthItem]);
            Foo(1, [firstItem, secondItem, thirdItem]);
            CallMany($for(arg in &dynamic_args; separator = ", ") { $N(arg) });
            int[,] grid = new int[2, 3];
            int[,,] cube = new int[1, 2, 3];
            var cell = grid[row, col];
            var longCell = matrix[veryLongRowIndexName, veryLongColumnIndexName, veryLongDepthIndexName];
            var openType = typeof(Dictionary<,>);
            var openType3 = typeof(ValueTuple<,,>);
            var sz = sizeof(int);
            var nm = nameof(Demo);
            var df = default(int);
            Action act = () => { Work(); };
            Action emptyAct = () => { };
            Func<int, int, int> add = (firstParam, secondParam) => firstParam + secondParam;
            var last = arr[^1];
            var slice = arr[1..^1];
            var headRange = ..5;
            var name = user?.Profile?.Name;
            var elem = arr?[0];
            var forced = user!.Name;
            var def = default!;
            var coalesced = name ?? "fallback";
            name ??= "assigned";
            global::System.Console.WriteLine(name);
            var ptrVal = ptr->Value;
            var verbatimCall = @using(x);
            var ptrCall = ptr->@lock(x);
            var @class = 1;
            var verbatim = @"C:\\temp\\file.txt";
            var interp = $V("Hello, {name}!");
            var named = Connect(host: "localhost", port: 8080, useTls: true);
            var pat = obj is { Length: > 0 };
            var cmp = MAX < LIMIT && FOO > BAR;
            var x = 1 $comment("trailing comment");
            if (x > 0) $comment("after if") {
                Work(a, $comment("first arg") b $comment("second arg"));
            } else $comment("after else") {
                Fallback();
            }
            return [firstElementName, secondElementName, thirdElementName, fourthElementName];
        })
        .unwrap();

        let model = TypeSpec::builder("Expressions", TypeKind::Class)
            .visibility(Visibility::Public)
            .add_field(
                FieldSpec::builder("_count", TypeName::primitive("int"))
                    .visibility(Visibility::Private)
                    .build()
                    .unwrap(),
            )
            .extra_member(model_members)
            .add_method(
                FunSpec::builder("Demo")
                    .visibility(Visibility::Public)
                    .returns(vec![TypeName::primitive("int[]")])
                    .add_param(ParameterSpec::new("u", TypeName::primitive("User")).unwrap())
                    .add_param(ParameterSpec::new("arr", TypeName::primitive("int[]")).unwrap())
                    .add_param(ParameterSpec::new("user", TypeName::primitive("User?")).unwrap())
                    .add_param(ParameterSpec::new("ptr", TypeName::primitive("Node*")).unwrap())
                    .add_param(ParameterSpec::new("obj", TypeName::primitive("object")).unwrap())
                    .body(expr_body)
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let attr_member = sigil_quote!(CSharp {
            public Attributed(int value) : this(value.ToString()) { }

            public Attributed(char c) : base(c) => Init(c);

            public Attributed(int a, int b) : base(a, b) => ComputeVeryLongInitialization(a, b, thirdArg);

            public Attributed(string label) : base(label) {
                Init(label);
            }

            [return: NotNull]
            [JsonProperty("user_id", NullValueHandling = NullValueHandling.Ignore)]
            public string AttrMethod<in TIn, out TOut>(TIn input) {
                return "";
            }
        })
        .unwrap();

        let factory_block = sigil_quote!(CSharp {
            public class Factory<T> where T : new() {
                public T Make() {
                    return new T();
                }

                public void Create<U>() where U : new() {
                    if (ok) {
                        Work();
                    }
                }

                public new void Work() {
                    if (ok) {
                        DoWork();
                    }
                }

                public new int Value {
                    get { return _v; }
                    set { _v = value; }
                }
            }
        })
        .unwrap();

        let attributed = TypeSpec::builder("Attributed", TypeKind::Class)
            .visibility(Visibility::Public)
            .extends(TypeName::primitive("BaseAttributed"))
            .extra_member(attr_member)
            .build()
            .unwrap();

        FileSpec::builder_with("Expressions.cs", lang)
            .add_type(model)
            .add_type(attributed)
            .add_code(factory_block)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires CSharpier 1.4.3 and .NET 10 runtime; run scripts/check-csharpier-csharp.sh"]
fn csharpier_oracle_fails_closed_on_malformed_and_unformatted_csharp() {
    let cs = CSharp::new();
    let malformed = "public class Broken { public void M( }\n";
    let bad_output = run_csharpier(malformed, 80, &cs);
    assert!(
        !bad_output.status.success() || !bad_output.stderr.is_empty(),
        "expected CSharpier to reject malformed C#, got stdout:\n{}",
        String::from_utf8_lossy(&bad_output.stdout)
    );

    let unformatted =
        "public class Unformatted {\n    public void M() {\n        Work();\n    }\n}\n";
    let fmt_output = run_csharpier(unformatted, 80, &cs);
    assert!(fmt_output.status.success());
    let formatted = String::from_utf8_lossy(&fmt_output.stdout);
    assert_ne!(
        formatted, unformatted,
        "expected CSharpier to rewrite K&R braces to Allman braces"
    );
}
