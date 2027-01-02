use sigil_stitch::code_block::CodeBlock;
use sigil_stitch::lang::csharp::CSharp;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::annotation_spec::AnnotationSpec;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::where_spec::TypeArgument;

fn render_file(file: &FileSpec, width: usize) -> String {
    file.render(width).unwrap()
}

#[test]
fn type_header_uses_allman_braces_lang_indent_where_and_collapsed_empty_bodies() {
    for (lang, indent) in [
        (CSharp::new(), "    "),
        (CSharp::new().with_indent("  "), "  "),
    ] {
        let empty = TypeSpec::builder("EmptyBox", TypeKind::Class)
            .visibility(Visibility::Public)
            .add_generic_param(GenericParamSpec::single("T").unwrap())
            .extends(TypeName::primitive("BaseBox"))
            .implements(TypeName::primitive("IFirst"))
            .implements(TypeName::primitive("ISecond"))
            .add_where_constraint(
                TypeName::parameter("T"),
                vec![
                    TypeName::primitive("IComparable"),
                    TypeName::primitive("IEquatable"),
                ],
            )
            .build()
            .unwrap();

        let file = FileSpec::builder_with("EmptyBox.cs", lang.clone())
            .add_type(empty)
            .build()
            .unwrap();

        let wide = render_file(&file, 100);
        assert_eq!(
            wide,
            format!(
                "public class EmptyBox<T> : BaseBox, IFirst, ISecond\n{indent}where T : IComparable, IEquatable {{ }}\n"
            )
        );

        let narrow = render_file(&file, 30);
        let indent2 = format!("{indent}{indent}");
        assert_eq!(
            narrow,
            format!(
                "public class EmptyBox<T>\n{indent}: BaseBox,\n{indent2}IFirst,\n{indent2}ISecond\n{indent}where T : IComparable,\n{indent2}IEquatable {{ }}\n"
            )
        );
    }
}

#[test]
fn generic_type_names_keep_single_simple_flat_and_wrap_nested_or_multi() {
    let cs = CSharp::new();
    let simple_list = TypeName::array(TypeName::primitive("VeryLongElementTypeName"));
    let nested_list = TypeName::array(TypeName::readonly_array(TypeName::primitive(
        "VeryLongElementTypeName",
    )));
    let dict = TypeName::application(
        TypeName::importable("System.Collections.Generic", "Dictionary"),
        vec![
            TypeArgument::Single(TypeName::primitive("VeryLongKeyType")),
            TypeArgument::Single(TypeName::primitive("VeryLongValueType")),
        ],
    );
    let tuple = TypeName::tuple(vec![
        TypeName::primitive("VeryLongFirst"),
        TypeName::primitive("VeryLongSecond"),
    ]);

    let ty = TypeSpec::builder("Types", TypeKind::Class)
        .visibility(Visibility::Public)
        .add_field(FieldSpec::of("_simple", simple_list))
        .add_field(FieldSpec::of("_nested", nested_list))
        .add_field(FieldSpec::of("_dict", dict))
        .add_field(FieldSpec::of("_tuple", tuple))
        .build()
        .unwrap();
    let file = FileSpec::builder_with("Types.cs", cs)
        .add_type(ty)
        .build()
        .unwrap();

    let narrow = render_file(&file, 36);
    assert!(
        narrow.contains("    List<VeryLongElementTypeName> _simple;\n"),
        "single simple generic arg must stay flat:\n{narrow}"
    );
    assert!(
        narrow.contains(
            "    List<\n        IReadOnlyList<VeryLongElementTypeName>\n    > _nested;\n"
        ),
        "single nested generic arg must break outer <>:\n{narrow}"
    );
    assert!(
        narrow.contains(
            "    Dictionary<\n        VeryLongKeyType,\n        VeryLongValueType\n    > _dict;\n"
        ),
        "multi-arg generic must wrap with zero trailing comma:\n{narrow}"
    );
    assert!(
        narrow.contains("    (\n        VeryLongFirst,\n        VeryLongSecond\n    ) _tuple;\n"),
        "tuple type must wrap with zero trailing comma:\n{narrow}"
    );
}

#[test]
fn imports_sort_system_first_contiguously_and_import_only_files_end_cleanly() {
    let cs = CSharp::new();
    let file = FileSpec::builder_with("Imports.cs", cs)
        .add_import(ImportSpec::named("MyApp.Models", "User"))
        .add_import(ImportSpec::named("System.Threading.Tasks", "Task"))
        .add_import(ImportSpec::named("System", "IDisposable"))
        .add_import(ImportSpec::named("Alpha.Core", "Node"))
        .add_import(ImportSpec::named("Microsoft.Extensions.Logging", "ILogger"))
        .add_import(ImportSpec::named("SystemX", "Custom"))
        .build()
        .unwrap();

    assert_eq!(
        render_file(&file, 80),
        concat!(
            "using System;\n",
            "using System.Threading.Tasks;\n",
            "using Alpha.Core;\n",
            "using Microsoft.Extensions.Logging;\n",
            "using MyApp.Models;\n",
            "using SystemX;\n",
        )
    );
}

#[test]
fn fields_and_enum_variants_separate_annotated_or_documented_entries() {
    let cs = CSharp::new();
    let cls = TypeSpec::builder("Model", TypeKind::Class)
        .visibility(Visibility::Public)
        .add_field(
            FieldSpec::builder("_a", TypeName::primitive("int"))
                .visibility(Visibility::Private)
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("_b", TypeName::primitive("int"))
                .visibility(Visibility::Private)
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("_c", TypeName::primitive("int"))
                .visibility(Visibility::Private)
                .annotate(AnnotationSpec::new("Inject"))
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("_d", TypeName::primitive("string"))
                .visibility(Visibility::Private)
                .doc("<summary>D</summary>")
                .initializer(
                    sigil_quote!(CSharp {
                        BuildValue(firstArgument, secondArgument)
                    })
                    .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let enm = TypeSpec::builder("Status", TypeKind::Enum)
        .visibility(Visibility::Public)
        .add_variant(EnumVariantSpec::new("Idle").unwrap())
        .add_variant(
            EnumVariantSpec::builder("Active")
                .annotate(AnnotationSpec::new("Description").arg("\"active\""))
                .discriminant(CodeBlock::of("1", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_variant(
            EnumVariantSpec::builder("Done")
                .discriminant(CodeBlock::of("2", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let file = FileSpec::builder_with("Model.cs", cs)
        .add_type(cls)
        .add_type(enm)
        .build()
        .unwrap();

    assert_eq!(
        render_file(&file, 80),
        concat!(
            "public class Model\n",
            "{\n",
            "    private int _a;\n",
            "    private int _b;\n",
            "\n",
            "    [Inject]\n",
            "    private int _c;\n",
            "\n",
            "    /// <summary>D</summary>\n",
            "    private string _d = BuildValue(firstArgument, secondArgument);\n",
            "}\n",
            "\n",
            "public enum Status\n",
            "{\n",
            "    Idle,\n",
            "\n",
            "    [Description(\"active\")]\n",
            "    Active = 1,\n",
            "    Done = 2,\n",
            "}\n",
        )
    );
}

#[test]
fn methods_collapse_empty_bodies_and_respect_indent_unit_for_where() {
    let cs = CSharp::new().with_indent("  ");
    let ty = TypeSpec::builder("Worker", TypeKind::Class)
        .visibility(Visibility::Public)
        .add_method(
            FunSpec::builder("Worker")
                .is_constructor()
                .is_static()
                .body(CodeBlock::builder().build().unwrap())
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("Run")
                .visibility(Visibility::Public)
                .add_generic_param(GenericParamSpec::single("T").unwrap())
                .add_where_constraint(
                    TypeName::parameter("T"),
                    vec![
                        TypeName::primitive("IComparable"),
                        TypeName::primitive("new()"),
                    ],
                )
                .returns(vec![TypeName::primitive("void")])
                .body(CodeBlock::builder().build().unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let file = FileSpec::builder_with("Worker.cs", cs)
        .add_type(ty)
        .build()
        .unwrap();

    assert_eq!(
        render_file(&file, 80),
        concat!(
            "public class Worker\n",
            "{\n",
            "  static Worker() { }\n",
            "\n",
            "  public void Run<T>()\n",
            "    where T : IComparable, new() { }\n",
            "}\n",
        )
    );
}

#[test]
fn quote_covers_allman_control_flow_switch_and_catch_when() {
    let block = sigil_quote!(CSharp {
        if (cond) { } else if (!cond) { } else { }
        try {
            Work();
        } catch (InvalidOperationException ex) when (ex.Message.Length > 0) {
            Log(ex);
        } catch { } finally {
            Clean();
        }
        do {
            Step();
        } while (cond);
        switch (x) {
            case 1:
                DoOne();
                break;
            case 2: {
                var inner = 2;
                break;
            }
            default:
                DoDefault();
                break;
        }
    })
    .unwrap();

    let file = FileSpec::builder_with("Flow.cs", CSharp::new())
        .add_code(block)
        .build()
        .unwrap();

    assert_eq!(
        render_file(&file, 45),
        concat!(
            "if (cond) { }\n",
            "else if (!cond) { }\n",
            "else { }\n",
            "try\n",
            "{\n",
            "    Work();\n",
            "}\n",
            "catch (InvalidOperationException ex)\n",
            "    when (ex.Message.Length > 0)\n",
            "{\n",
            "    Log(ex);\n",
            "}\n",
            "catch { }\n",
            "finally\n",
            "{\n",
            "    Clean();\n",
            "}\n",
            "do\n",
            "{\n",
            "    Step();\n",
            "} while (cond);\n",
            "switch (x)\n",
            "{\n",
            "    case 1:\n",
            "        DoOne();\n",
            "        break;\n",
            "    case 2:\n",
            "    {\n",
            "        var inner = 2;\n",
            "        break;\n",
            "    }\n",
            "    default:\n",
            "        DoDefault();\n",
            "        break;\n",
            "}\n",
        )
    );
}

#[test]
fn quote_covers_initializers_collections_operators_and_inline_comments() {
    let props = ["Name = \"Ada\"", "Age = 30"];
    let block = sigil_quote!(CSharp {
        public string Name { get; set; }
        public int Count { get; private set; }
        var obj3 = new User { A = 1, B = 2, C = 3 };
        var dynInit = new User { $for(&prop in &props; separator = ", ") { $L(prop) } };
        var dict = new Dictionary<string, int> { { "a", 1 }, { "b", 2 } };
        int[] xs = [firstItem, secondItem, thirdItem];
        Process([firstItem, secondItem, thirdItem]);
        int[,] grid = new int[2, 3];
        var open = typeof(Dictionary<,>);
        var idx = arr[^1];
        var range = arr[1..^1];
        var tail = ..5;
        name ??= "default";
        var ptrVal = ptr->Value;
        var named = Connect(host: "localhost", port: 8080);
        var pat = obj is { Length: > 0 };
        var cmp = MAX < LIMIT && FOO > BAR;
        var x = 1 $comment("note");
    })
    .unwrap();

    let file = FileSpec::builder_with("Expr.cs", CSharp::new())
        .add_code(block)
        .build()
        .unwrap();

    let wide = render_file(&file, 100);
    assert!(
        wide.contains("public string Name { get; set; }\n"),
        "{wide}"
    );
    assert!(
        wide.contains("var obj3 = new User\n{\n    A = 1,\n    B = 2,\n    C = 3,\n};\n"),
        "3+ property initializer must always break:\n{wide}"
    );
    assert!(
        wide.contains("var dynInit = new User { Name = \"Ada\", Age = 30 };\n"),
        "{wide}"
    );
    assert!(wide.contains("int[,] grid = new int[2, 3];\n"), "{wide}");
    assert!(
        wide.contains("var open = typeof(Dictionary<,>);\n"),
        "{wide}"
    );
    assert!(wide.contains("var idx = arr[^1];\n"), "{wide}");
    assert!(wide.contains("var range = arr[1..^1];\n"), "{wide}");
    assert!(wide.contains("var tail = ..5;\n"), "{wide}");
    assert!(wide.contains("name ??= \"default\";\n"), "{wide}");
    assert!(wide.contains("var ptrVal = ptr->Value;\n"), "{wide}");
    assert!(
        wide.contains("var named = Connect(host: \"localhost\", port: 8080);\n"),
        "{wide}"
    );
    assert!(
        wide.contains("var pat = obj is { Length: > 0 };\n"),
        "{wide}"
    );
    assert!(
        wide.contains("var cmp = MAX < LIMIT && FOO > BAR;\n"),
        "{wide}"
    );
    assert!(wide.contains("var x = 1; // note\n"), "{wide}");

    let narrow = render_file(&file, 36);
    assert!(
        narrow.contains(
            "var dict = new Dictionary<\n    string,\n    int\n>\n{\n    { \"a\", 1 },\n    { \"b\", 2 },\n};\n"
        ),
        "broken generic new must cascade into attached initializer:\n{narrow}"
    );
    assert!(
        narrow.contains("int[] xs =\n[\n    firstItem,\n    secondItem,\n    thirdItem,\n];\n"),
        "{narrow}"
    );
    assert!(
        narrow.contains("Process([\n    firstItem,\n    secondItem,\n    thirdItem,\n]);\n"),
        "{narrow}"
    );
}

#[test]
fn abstract_type_extra_members_and_case_tiebreak_imports_render_cleanly() {
    let extra_prop = CodeBlock::of("public string Extra { get; set; }\n", ()).unwrap();
    let ty = TypeSpec::builder("AbstractBase", TypeKind::Class)
        .visibility(Visibility::Public)
        .is_abstract()
        .add_field(
            FieldSpec::builder("_a", TypeName::importable("alpha", "Lower"))
                .visibility(Visibility::Private)
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("_b", TypeName::importable("Alpha", "Upper"))
                .visibility(Visibility::Private)
                .build()
                .unwrap(),
        )
        .extra_member(extra_prop)
        .build()
        .unwrap();

    let extra_only = TypeSpec::builder("ExtraOnly", TypeKind::Class)
        .visibility(Visibility::Public)
        .extra_member(CodeBlock::of("public int Id { get; init; }\n", ()).unwrap())
        .build()
        .unwrap();

    let file = FileSpec::builder_with("AbstractBase.cs", CSharp::new())
        .add_type(ty)
        .add_type(extra_only)
        .build()
        .unwrap();

    assert_eq!(
        render_file(&file, 80),
        concat!(
            "using Alpha;\n",
            "using alpha;\n",
            "\n",
            "public abstract class AbstractBase\n",
            "{\n",
            "    private Lower _a;\n",
            "    private Upper _b;\n",
            "\n",
            "    public string Extra { get; set; }\n",
            "}\n",
            "\n",
            "public class ExtraOnly\n",
            "{\n",
            "    public int Id { get; init; }\n",
            "}\n",
        )
    );
}

#[test]
fn review_regressions_where_new_spreads_dynamic_initializers_and_import_underscore_order() {
    let empty_entries: &[(&str, &str)] = &[];
    let three_entries = &[("A", "1"), ("B", "2"), ("C", "3")];

    let body = sigil_quote!(CSharp {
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

            public int[] ArrowCol => [firstItem, secondItem, thirdItem];
            public string LongInit { get; init; } = ComputeVeryLong(firstArg, secondArg);

            public Dictionary<VeryLongKey, VeryLongVal> Demo() {
                for (;;) { }
                for (var i = 0; i < 10; ) { }
                int[] spread = [.. first, .. second, third];
                var emptyDyn = new User { $for(&(k, v) in empty_entries; separator = ", ") { $N(k) = $L(v) } };
                var threeDyn = new User { $for(&(k, v) in three_entries; separator = ", ") { $N(k) = $L(v) } };
                var u = @using(x);
                var p = ptr->@lock(x);
                return new Dictionary<VeryLongKey, VeryLongVal> { { "a", 1 }, { "b", 2 } };
            }
        }
    })
    .unwrap();

    let file = FileSpec::builder_with("Regressions.cs", CSharp::new())
        .add_import(ImportSpec::named("Foo.Bar", "Dot"))
        .add_import(ImportSpec::named("Foo_Bar", "Under"))
        .add_code(body)
        .build()
        .unwrap();

    let wide = render_file(&file, 100);
    assert!(
        wide.starts_with("using Foo_Bar;\nusing Foo.Bar;\n\n"),
        "Foo_Bar must sort before Foo.Bar:\n{wide}"
    );
    assert!(
        wide.contains("public class Factory<T>\n    where T : new()\n{\n"),
        "where T : new() must stay ControlFlow with +1x where:\n{wide}"
    );
    assert!(
        wide.contains("public new void Work()\n    {\n"),
        "new hiding method must stay ControlFlow:\n{wide}"
    );
    assert!(
        wide.contains("public new int Value\n    {\n"),
        "new hiding property must stay ControlFlow:\n{wide}"
    );
    assert!(wide.contains("for (; ; ) { }\n"), "for (;;): {wide}");
    assert!(
        wide.contains("for (var i = 0; i < 10; ) { }\n"),
        "for omitted post: {wide}"
    );
    assert!(
        wide.contains("int[] spread = [.. first, .. second, third];\n"),
        "spread spacing: {wide}"
    );
    assert!(
        wide.contains("var emptyDyn = new User { };\n"),
        "0-item $for initializer must emit single-space {{ }}:\n{wide}"
    );
    assert!(
        wide.contains("var threeDyn = new User\n        {\n            A = 1,\n            B = 2,\n            C = 3,\n        };\n"),
        "3-item $for assignment initializer must force break:\n{wide}"
    );
    assert!(wide.contains("var u = @using(x);\n"), "{wide}");
    assert!(wide.contains("var p = ptr->@lock(x);\n"), "{wide}");

    let narrow = render_file(&file, 45);
    assert!(
        narrow.contains("public int[] ArrowCol =>\n        [firstItem, secondItem, thirdItem];\n"),
        "=> [...] must indent at +1x:\n{narrow}"
    );
    assert!(
        narrow.contains(
            "public string LongInit { get; init; } =\n        ComputeVeryLong(firstArg, secondArg);\n"
        ),
        "auto-property = Call must break after = first:\n{narrow}"
    );
    let very_narrow = render_file(&file, 38);
    assert!(
        very_narrow.contains(
            "public string LongInit { get; init; } =\n        ComputeVeryLong(\n            firstArg,\n            secondArg\n        );\n"
        ),
        "auto-property = Call must wrap args when line 2 overflows:\n{very_narrow}"
    );
}
