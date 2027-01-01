use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Once;

use sigil_stitch::lang::cpp::Cpp;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::annotation_spec::AnnotationSpec;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};

const WIDTHS: [usize; 4] = [40, 60, 80, 100];

#[derive(Clone, Copy)]
struct ClangFormatStyle {
    width: usize,
    indent_width: usize,
    use_tab: bool,
}

impl ClangFormatStyle {
    const fn spaces(width: usize, indent_width: usize) -> Self {
        Self {
            width,
            indent_width,
            use_tab: false,
        }
    }

    const fn tabs(width: usize) -> Self {
        Self {
            width,
            indent_width: 4,
            use_tab: true,
        }
    }

    fn style_arg(self) -> String {
        let use_tab = if self.use_tab { "Always" } else { "Never" };
        format!(
            "--style={{\
                BasedOnStyle: LLVM, \
                Standard: Latest, \
                ColumnLimit: {width}, \
                IndentWidth: {indent}, \
                ContinuationIndentWidth: {indent}, \
                ConstructorInitializerIndentWidth: {indent}, \
                AccessModifierOffset: -{indent}, \
                UseTab: {use_tab}, \
                TabWidth: {indent}, \
                PointerAlignment: Left, \
                AlignAfterOpenBracket: false, \
                AllowAllArgumentsOnNextLine: false, \
                AllowAllParametersOfDeclarationOnNextLine: false, \
                BreakAfterOpenBracketFunction: true, \
                BreakBeforeCloseBracketFunction: true, \
                BreakAfterOpenBracketBracedList: true, \
                BreakBeforeCloseBracketBracedList: true, \
                BreakBeforeTemplateCloser: true, \
                PackParameters: {{BinPack: OnePerLine}}, \
                PackArguments: {{BinPack: OnePerLine}}, \
                BinPackLongBracedList: false, \
                BreakTemplateDeclarations: Yes, \
                BreakInheritanceList: AfterColon, \
                BreakConstructorInitializers: AfterColon, \
                PackConstructorInitializers: CurrentLine, \
                AllowShortFunctionsOnASingleLine: None, \
                AllowShortEnumsOnASingleLine: false, \
                AllowShortLambdasOnASingleLine: None, \
                AllowShortRecordOnASingleLine: Never, \
                EmptyLineBeforeAccessModifier: Leave, \
                ReflowComments: Never, \
                IncludeBlocks: Preserve\
            }}",
            width = self.width,
            indent = self.indent_width,
        )
    }
}

fn clang_format_command() -> Command {
    if std::env::var_os("SIGIL_STITCH_CLANG_FORMAT_UVX").is_some() {
        let mut command = Command::new("uvx");
        command.args(["clang-format==23.1.8"]);
        command
    } else {
        Command::new("clang-format")
    }
}

fn run_clang_format(
    source: &str,
    filename: &str,
    style: ClangFormatStyle,
) -> (bool, String, String) {
    static CHECK_VERSION: Once = Once::new();
    CHECK_VERSION.call_once(|| {
        let output = clang_format_command()
            .arg("--version")
            .output()
            .expect("the pinned clang-format 23.1.8 oracle must be installed");
        assert!(
            output.status.success(),
            "clang-format --version failed: {output:?}"
        );
        let version = String::from_utf8_lossy(&output.stdout);
        assert!(
            version.contains("23.1.8"),
            "unexpected clang-format oracle version: {version}"
        );
    });

    let mut child = clang_format_command()
        .args([style.style_arg(), format!("--assume-filename={filename}")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn clang-format oracle");
    child
        .stdin
        .take()
        .expect("clang-format stdin pipe")
        .write_all(source.as_bytes())
        .expect("write source to clang-format stdin");
    let output = child.wait_with_output().expect("wait for clang-format");
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn assert_clang_format_fixed_point(source: &str, filename: &str, style: ClangFormatStyle) {
    let (success, formatted, stderr) = run_clang_format(source, filename, style);
    assert!(
        success && stderr.is_empty(),
        "clang-format failed on {filename} at width {} (use_tab={}):\nstderr:\n{stderr}\ninput:\n{source}",
        style.width,
        style.use_tab
    );
    assert_eq!(
        formatted, source,
        "clang-format changed {filename} at width {} (indent={}, use_tab={}):\n--- expected (generated) ---\n{source}\n--- clang-format output ---\n{formatted}",
        style.width, style.indent_width, style.use_tab
    );
}

fn assert_clang_format_file(file: &FileSpec, widths: &[usize]) {
    for &width in widths {
        let rendered = file.render(width).unwrap();
        assert_clang_format_fixed_point(
            &rendered,
            file.filename(),
            ClangFormatStyle::spaces(width, 4),
        );
    }
}

fn emit_member_fun(lang: &Cpp, fun: &FunSpec) -> CodeBlock {
    fun.emit(lang, DeclarationContext::Member).unwrap()
}

fn emit_member_field(lang: &Cpp, field: &FieldSpec) -> CodeBlock {
    field.emit(lang, DeclarationContext::Member).unwrap()
}

#[test]
#[ignore = "requires pinned clang-format 23.1.8; run scripts/check-clang-format-cpp.sh"]
fn types_templates_inheritance_and_aliases_are_clang_format_fixed_points() {
    let lang = Cpp::header();

    let tuple_alias = TypeName::tuple(vec![
        TypeName::primitive("FirstColumn"),
        TypeName::primitive("SecondColumn"),
        TypeName::primitive("ThirdColumn"),
    ]);
    let nested_vector = TypeName::array(TypeName::application(
        TypeName::primitive("Pair"),
        vec![
            TypeArgument::Single(TypeName::primitive("VeryLongFirstKeyType")),
            TypeArgument::Single(TypeName::primitive("VeryLongSecondValueType")),
        ],
    ));
    let callable_short_ret = TypeName::callable(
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
    let callable_long_ret = TypeName::callable(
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

    let map_entry = TypeSpec::builder("MapEntry", TypeKind::Class)
        .doc("Generic entry implementing multiple interfaces.")
        .add_generic_param(GenericParamSpec::single("FirstKey").unwrap())
        .add_generic_param(GenericParamSpec::single("SecondValue").unwrap())
        .extends(TypeName::primitive("BaseEntity"))
        .extends(TypeName::primitive("Serializable"))
        .add_field(
            FieldSpec::builder("key_", TypeName::parameter("FirstKey"))
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("value_", TypeName::parameter("SecondValue"))
                .visibility(Visibility::Public)
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("raw_ptr_", TypeName::pointer(TypeName::primitive("int")))
                .is_readonly()
                .initializer(CodeBlock::of("nullptr", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let empty_class = TypeSpec::builder("EmptyMarker", TypeKind::Class)
        .build()
        .unwrap();

    let color_enum = TypeSpec::builder("Color", TypeKind::Enum)
        .add_variant(
            EnumVariantSpec::builder("Red")
                .discriminant(CodeBlock::of("1", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_variant(
            EnumVariantSpec::builder("Green")
                .discriminant(CodeBlock::of("2", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_variant(
            EnumVariantSpec::builder("Blue")
                .discriminant(CodeBlock::of("3", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let pack_bundle = TypeSpec::builder("Bundle", TypeKind::Class)
        .add_generic_param(GenericParamSpec::pack("Ts").unwrap())
        .build()
        .unwrap();

    let file = FileSpec::builder_with("types.hpp", lang)
        .header(CodeBlock::of("#pragma once", ()).unwrap())
        .add_type(
            TypeSpec::builder("VeryLongAliasIdentifierName", TypeKind::TypeAlias)
                .extends(TypeName::primitive("VeryLongTargetTypeName"))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("ShortMapAlias", TypeKind::TypeAlias)
                .extends(TypeName::map(
                    TypeName::primitive("FirstKey"),
                    TypeName::primitive("SecondVal"),
                ))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Row", TypeKind::TypeAlias)
                .extends(tuple_alias)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Nested", TypeKind::TypeAlias)
                .extends(nested_vector)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Handler", TypeKind::TypeAlias)
                .extends(callable_short_ret)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("LongHandler", TypeKind::TypeAlias)
                .extends(callable_long_ret)
                .build()
                .unwrap(),
        )
        .add_type(map_entry)
        .add_type(empty_class)
        .add_type(color_enum)
        .add_type(pack_bundle)
        .build()
        .unwrap();

    assert_clang_format_file(&file, &WIDTHS);
}

#[test]
#[ignore = "requires pinned clang-format 23.1.8; run scripts/check-clang-format-cpp.sh"]
fn functions_constructors_destructors_and_packs_are_clang_format_fixed_points() {
    let lang = Cpp::header();

    let mut pub_section = CodeBlock::builder();
    pub_section.add("%<", ());
    pub_section.add("public:", ());
    pub_section.add_line();
    pub_section.add("%>", ());

    let ctor = FunSpec::builder("Hound")
        .is_constructor()
        .add_param(
            ParameterSpec::new(
                "first_name",
                TypeName::reference(TypeName::importable("string", "std::string")),
            )
            .unwrap(),
        )
        .add_param(ParameterSpec::new("current_age", TypeName::primitive("int")).unwrap())
        .delegation(CodeBlock::of("Animal(first_name), age_(current_age)", ()).unwrap())
        .body(CodeBlock::of("", ()).unwrap())
        .build()
        .unwrap();
    pub_section.add_code(emit_member_fun(&lang, &ctor));

    pub_section.add_line();
    let compute = FunSpec::builder("compute_result")
        .annotate(AnnotationSpec::new("nodiscard"))
        .add_param(
            ParameterSpec::new(
                "first_name",
                TypeName::reference(TypeName::importable("string", "std::string")),
            )
            .unwrap(),
        )
        .add_param(ParameterSpec::new("second_value", TypeName::primitive("int")).unwrap())
        .returns(vec![TypeName::primitive("int")])
        .suffix("const")
        .suffix("noexcept")
        .body(CodeBlock::of("return second_value;", ()).unwrap())
        .build()
        .unwrap();
    pub_section.add_code(emit_member_fun(&lang, &compute));

    pub_section.add_line();
    let dtor = FunSpec::builder("~Hound")
        .is_abstract()
        .suffix("= default")
        .build()
        .unwrap();
    pub_section.add_code(emit_member_fun(&lang, &dtor));

    let hound = TypeSpec::builder("Hound", TypeKind::Class)
        .extends(TypeName::primitive("Animal"))
        .extra_member(pub_section.build().unwrap())
        .build()
        .unwrap();

    let tuple_pack = |name| {
        TypeName::application(
            TypeName::importable("tuple", "std::tuple"),
            vec![TypeArgument::Expansion {
                pattern: TypeName::parameter(name),
            }],
        )
    };
    let combine_packs = FunSpec::builder("combine")
        .add_generic_param(GenericParamSpec::pack("As").unwrap())
        .add_generic_param(GenericParamSpec::pack("Bs").unwrap())
        .add_param(ParameterSpec::new("left", tuple_pack("As")).unwrap())
        .add_param(ParameterSpec::new("right", tuple_pack("Bs")).unwrap())
        .returns(vec![TypeName::primitive("void")])
        .build()
        .unwrap();

    let template_fn = FunSpec::builder("dispatch")
        .add_generic_param(GenericParamSpec::single("FirstKey").unwrap())
        .add_generic_param(GenericParamSpec::single("SecondValue").unwrap())
        .add_param(ParameterSpec::new("first_arg", TypeName::parameter("FirstKey")).unwrap())
        .add_param(ParameterSpec::new("second_arg", TypeName::parameter("SecondValue")).unwrap())
        .returns(vec![TypeName::primitive("void")])
        .body(CodeBlock::of("", ()).unwrap())
        .build()
        .unwrap();

    let file = FileSpec::builder_with("functions.hpp", lang)
        .header(CodeBlock::of("#pragma once", ()).unwrap())
        .add_type(hound)
        .add_function(combine_packs)
        .add_function(template_fn)
        .build()
        .unwrap();

    assert_clang_format_file(&file, &WIDTHS);
}

#[test]
#[ignore = "requires pinned clang-format 23.1.8; run scripts/check-clang-format-cpp.sh"]
fn imports_and_import_only_files_are_clang_format_fixed_points() {
    let import_only = FileSpec::builder_with("includes_only.hpp", Cpp::header())
        .add_import(ImportSpec::named("vector", "std::vector"))
        .add_import(ImportSpec::named("iostream", "std::cout"))
        .add_import(ImportSpec::named("./zeta.hpp", "Zeta"))
        .add_import(ImportSpec::named("./alpha.hpp", "Alpha"))
        .add_import(ImportSpec::named("../parent.hpp", "Parent"))
        .build()
        .unwrap();

    assert_clang_format_file(&import_only, &WIDTHS);
}

#[test]
#[ignore = "requires pinned clang-format 23.1.8; run scripts/check-clang-format-cpp.sh"]
fn quoted_calls_braced_initializers_control_flow_and_comments_are_clang_format_fixed_points() {
    let cfg_ty = TypeName::primitive("Config");
    let fields = [
        ("host_name", "\"localhost\""),
        ("port_number", "8080"),
        ("enable_tls", "true"),
    ];
    let body = sigil_quote!(Cpp {
        send_request(first_argument, second_argument, third_argument);
        auto cfg = $T(cfg_ty){$for((k, v) in fields; separator = ", ") { .$N(k) = $L(v) }};
        auto explicit_trailing = Config{.host = "a", .port = 80,};
        auto multi_plain = Config{
            .host_name = "localhost",
            .port_number = 8080
        };
        auto multi_forced = Config{
            .host_name = "localhost",
            .port_number = 8080,
        };
        auto multi_commented = Config{
            .host = "a", $comment("host")
            .port_number = 8080 $comment("port")
        };
        auto items = std::vector<int>{first_value, second_value, third_value};
        int arr[]{1, 2, 3};
        int grid[2][3]{1, 2, 3};
        configure(Config{.host_name = "localhost", .port_number = 8080});
        auto empty_cfg = Config{};
        auto a = ok() && Config{.a = 1};
        auto b = c ? f() : Config{.a = 1};
        auto d = p()->v + Config{.a = 1};

        int short_val = 1 $comment("short");
        int longer_name = 2 $comment("aligned");
        int plain = 3;
        int separate = 4 $comment("separate");

        process(first_arg, $comment("first") longer_second_arg $comment("second"));
        auto annotated = Config{.host = "a", $comment("host") .port_number = 8080 $comment("port")};

        if (MAX < LIMIT && FOO > BAR) {
            return;
        }
        do {
            step();
        } while (running);
        try {
            risky();
        } catch (const std::exception& e) {
            handle(e);
        }

        auto add = [&](int a, int b) {
            return a + b;
        };
        auto bare = [&] {
            return 1;
        };
        auto id = [&]<typename T>(T x) {
            return x;
        };
        auto m = [&] [[nodiscard]] mutable {};
        auto s = [] static {};
        auto match = [&](int x) {
            return x + 1;
        };
        delete *raw_ptr;
        delete **raw_pp;
        delete[] *raw_arr;
    })
    .unwrap();

    let runner = FunSpec::builder("run_pipeline")
        .returns(vec![TypeName::primitive("void")])
        .body(body)
        .build()
        .unwrap();

    let quote_types = sigil_quote!(Cpp {
        struct Point {
            int x;
            int y;
        } $comment("point");
        struct alignas(16) Aligned {
            int x;
        };
        union Value {
            int i;
            double d;
        };
        enum class Mode {
            Fast,
            Safe
        };
        enum : uint8_t {
            Low,
            High
        };
        template <typename... Args>
        size_t count_args(Args... args) {
            return sizeof...(Args);
        }
    })
    .unwrap();

    let file = FileSpec::builder_with("quoted.cpp", Cpp::new())
        .add_function(runner)
        .add_code(quote_types)
        .build()
        .unwrap();

    assert_clang_format_file(&file, &WIDTHS);
}

#[test]
#[ignore = "requires pinned clang-format 23.1.8; run scripts/check-clang-format-cpp.sh"]
fn two_space_and_tab_indents_are_clang_format_fixed_points() {
    let build_file = |lang: Cpp| {
        let mut pub_section = CodeBlock::builder();
        pub_section.add("%<", ());
        pub_section.add("public:", ());
        pub_section.add_line();
        pub_section.add("%>", ());
        pub_section.add_code(emit_member_field(
            &lang,
            &FieldSpec::builder("count_", TypeName::primitive("int"))
                .build()
                .unwrap(),
        ));
        pub_section.add_line();
        pub_section.add_code(emit_member_fun(
            &lang,
            &FunSpec::builder("compute")
                .add_param(
                    ParameterSpec::new(
                        "first_name",
                        TypeName::reference(TypeName::importable("string", "std::string")),
                    )
                    .unwrap(),
                )
                .add_param(ParameterSpec::new("second_value", TypeName::primitive("int")).unwrap())
                .returns(vec![TypeName::primitive("int")])
                .suffix("const")
                .body(CodeBlock::of("return second_value;", ()).unwrap())
                .build()
                .unwrap(),
        ));

        let box_type = TypeSpec::builder("Container", TypeKind::Class)
            .add_generic_param(GenericParamSpec::single("FirstKey").unwrap())
            .add_generic_param(GenericParamSpec::single("SecondValue").unwrap())
            .extends(TypeName::primitive("BaseEntity"))
            .extends(TypeName::primitive("Serializable"))
            .extra_member(pub_section.build().unwrap())
            .build()
            .unwrap();

        FileSpec::builder_with("indents.hpp", lang)
            .header(CodeBlock::of("#pragma once", ()).unwrap())
            .add_type(box_type)
            .build()
            .unwrap()
    };

    // 2-space indent across all widths, plus std::map wrapping cleanly at 2-space indent.
    let two_space = build_file(Cpp::header().with_indent("  "));
    for &width in &WIDTHS {
        let rendered = two_space.render(width).unwrap();
        assert_clang_format_fixed_point(
            &rendered,
            two_space.filename(),
            ClangFormatStyle::spaces(width, 2),
        );
    }

    let two_space_map =
        FileSpec::builder_with("map_two_space.hpp", Cpp::header().with_indent("  "))
            .add_type(
                TypeSpec::builder("Table", TypeKind::TypeAlias)
                    .extends(TypeName::map(
                        TypeName::primitive("VeryLongFirstKeyType"),
                        TypeName::primitive("VeryLongSecondValueType"),
                    ))
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();
    for &width in &WIDTHS {
        let rendered = two_space_map.render(width).unwrap();
        assert_clang_format_fixed_point(
            &rendered,
            two_space_map.filename(),
            ClangFormatStyle::spaces(width, 2),
        );
    }

    // Tab indent across all widths (40, 60, 80, 100).
    let tabbed = build_file(Cpp::header().with_indent("\t"));
    for &width in &WIDTHS {
        let rendered = tabbed.render(width).unwrap();
        assert_clang_format_fixed_point(
            &rendered,
            tabbed.filename(),
            ClangFormatStyle::tabs(width),
        );
    }
}

#[test]
#[ignore = "requires pinned clang-format 23.1.8; run scripts/check-clang-format-cpp.sh"]
fn clang_format_oracle_fails_closed_on_misformatted_cpp() {
    let style = ClangFormatStyle::spaces(80, 4);
    for (label, bad_source) in [
        (
            "missing space after template",
            "template<typename T>\nclass Box {\n};\n",
        ),
        (
            "wrong indentation",
            "int add(int a, int b) {\n  return a + b;\n}\n",
        ),
        (
            "space before braced init",
            "void f() {\n    auto c = Config {.a = 1};\n}\n",
        ),
    ] {
        let (success, formatted, _stderr) = run_clang_format(bad_source, "bad.cpp", style);
        assert!(success, "clang-format should format {label}");
        assert_ne!(
            formatted, bad_source,
            "oracle must reject misformatted fixture `{label}`"
        );
    }
}
