use sigil_stitch::code_block::CodeBlock;
use sigil_stitch::lang::php::Php;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::annotation_spec::AnnotationSpec;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::property_spec::PropertySpec;

fn render_file(file: &FileSpec, width: usize) -> String {
    file.render(width).unwrap()
}

#[test]
fn type_headers_use_allman_braces_collapsed_empty_bodies_and_independent_clauses() {
    for (lang, indent) in [(Php::new(), "    "), (Php::new().with_indent("  "), "  ")] {
        let empty = TypeSpec::builder("EmptyBox", TypeKind::Class)
            .build()
            .unwrap();
        let full = TypeSpec::builder("Box", TypeKind::Class)
            .extends(TypeName::primitive("BaseClassName"))
            .implements(TypeName::primitive("FirstInterface"))
            .implements(TypeName::primitive("SecondInterface"))
            .add_field(FieldSpec::of("x", TypeName::primitive("int")))
            .build()
            .unwrap();

        let file = FileSpec::builder_with("Box.php", lang.clone())
            .add_type(empty)
            .add_type(full)
            .build()
            .unwrap();

        let wide = render_file(&file, 80);
        assert_eq!(
            wide,
            format!(
                "class EmptyBox {{}}\n\nclass Box extends BaseClassName implements FirstInterface, SecondInterface\n{{\n{indent}public int $x;\n}}\n"
            )
        );

        let mid = render_file(&file, 42);
        assert_eq!(
            mid,
            format!(
                "class EmptyBox {{}}\n\nclass Box extends BaseClassName implements\n{indent}FirstInterface,\n{indent}SecondInterface\n{{\n{indent}public int $x;\n}}\n"
            )
        );

        let narrow = render_file(&file, 41);
        assert_eq!(
            narrow,
            format!(
                "class EmptyBox {{}}\n\nclass Box extends\n{indent}BaseClassName implements\n{indent}FirstInterface,\n{indent}SecondInterface\n{{\n{indent}public int $x;\n}}\n"
            )
        );
    }
}

#[test]
fn newtype_forces_multiline_promoted_constructor_and_types_use_compact_union_intersection_dnf() {
    let newtype = TypeSpec::builder("UserId", TypeKind::Newtype)
        .extends(TypeName::primitive("string"))
        .build()
        .unwrap();
    let typed = TypeSpec::builder("Typed", TypeKind::Class)
        .add_field(FieldSpec::of(
            "u",
            TypeName::union(vec![
                TypeName::primitive("int"),
                TypeName::primitive("string"),
            ]),
        ))
        .add_field(FieldSpec::of(
            "i",
            TypeName::intersection(vec![
                TypeName::primitive("Countable"),
                TypeName::primitive("Iterator"),
            ]),
        ))
        .add_field(FieldSpec::of(
            "d",
            TypeName::optional(TypeName::intersection(vec![
                TypeName::primitive("Countable"),
                TypeName::primitive("Iterator"),
            ])),
        ))
        .build()
        .unwrap();

    let file = FileSpec::builder_with("Types.php", Php::new())
        .add_type(newtype)
        .add_type(typed)
        .build()
        .unwrap();

    assert_eq!(
        render_file(&file, 80),
        concat!(
            "class UserId\n",
            "{\n",
            "    public function __construct(\n",
            "        private string $value,\n",
            "    ) {}\n",
            "}\n",
            "\n",
            "class Typed\n",
            "{\n",
            "    public int|string $u;\n",
            "    public Countable&Iterator $i;\n",
            "    public (Countable&Iterator)|null $d;\n",
            "}\n",
        )
    );
}

#[test]
fn functions_switch_between_allman_knr_and_collapsed_empty_and_properties_separate_methods() {
    let cls = TypeSpec::builder("Worker", TypeKind::Class)
        .add_property(
            PropertySpec::builder("name", TypeName::primitive("string"))
                .getter(CodeBlock::of("return $this->name;", ()).unwrap())
                .setter("name", CodeBlock::of("$this->name = $name;", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("emptyMethod")
                .visibility(Visibility::Public)
                .add_param(ParameterSpec::new("a", TypeName::primitive("int")).unwrap())
                .returns(vec![TypeName::primitive("void")])
                .body(CodeBlock::builder().build().unwrap())
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("compute")
                .visibility(Visibility::Public)
                .add_param(ParameterSpec::new("first", TypeName::primitive("int")).unwrap())
                .add_param(ParameterSpec::new("second", TypeName::primitive("int")).unwrap())
                .returns(vec![TypeName::primitive("int")])
                .body(CodeBlock::of("return $first + $second;", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let file = FileSpec::builder_with("Worker.php", Php::new())
        .add_type(cls)
        .build()
        .unwrap();

    let wide = render_file(&file, 80);
    assert!(
        wide.contains("    public function getName(): string\n    {\n        return $this->name;\n    }\n\n    public function setName(string $name)\n    {\n        $this->name = $name;\n    }\n\n    public function emptyMethod(int $a): void {}\n\n    public function compute(int $first, int $second): int\n    {\n        return $first + $second;\n    }\n"),
        "wide output mismatch:\n{wide}"
    );

    let narrow = render_file(&file, 40);
    assert!(
        narrow.contains(
            "    public function compute(\n        int $first,\n        int $second,\n    ): int {\n        return $first + $second;\n    }\n"
        ),
        "broken params must use K&R opening brace:\n{narrow}"
    );
}

#[test]
fn imports_sort_case_insensitively_and_import_only_files_end_with_single_newline() {
    let file = FileSpec::builder_with("Imports.php", Php::new())
        .header(CodeBlock::of("<?php", ()).unwrap())
        .add_import(ImportSpec::named("z", "Foo"))
        .add_import(ImportSpec::named("App_Extra", "Bar"))
        .add_import(ImportSpec::named_as(
            "App\\Models",
            "Account",
            "AccountModel",
        ))
        .add_import(ImportSpec::named("App\\Models", "User"))
        .add_import(ImportSpec::named("App10", "Ten"))
        .add_import(ImportSpec::named("App1", "One"))
        .add_import(ImportSpec::named("alpha", "Beta"))
        .build()
        .unwrap();

    assert_eq!(
        render_file(&file, 80),
        concat!(
            "<?php\n",
            "\n",
            "use alpha\\Beta;\n",
            "use App10\\Ten;\n",
            "use App1\\One;\n",
            "use App\\Models\\Account as AccountModel;\n",
            "use App\\Models\\User;\n",
            "use App_Extra\\Bar;\n",
            "use z\\Foo;\n",
        )
    );
}

#[test]
fn structured_attributes_and_enum_variants_wrap_cleanly() {
    let enm = TypeSpec::builder("Status", TypeKind::Enum)
        .annotate(
            AnnotationSpec::new("Route")
                .arg("\"/api/v1/status\"")
                .arg("methods: [\"GET\"]"),
        )
        .add_variant(
            EnumVariantSpec::builder("Active")
                .annotate(
                    AnnotationSpec::new("Label")
                        .arg("\"very_long_active_label\"")
                        .arg("weight: 10"),
                )
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let file = FileSpec::builder_with("Status.php", Php::new())
        .add_type(enm)
        .build()
        .unwrap();

    let narrow = render_file(&file, 36);
    assert_eq!(
        narrow,
        concat!(
            "#[Route(\n",
            "    \"/api/v1/status\",\n",
            "    methods: [\"GET\"],\n",
            ")]\n",
            "enum Status\n",
            "{\n",
            "    #[Label(\n",
            "        \"very_long_active_label\",\n",
            "        weight: 10,\n",
            "    )]\n",
            "    case Active;\n",
            "}\n",
        )
    );
}

#[test]
fn quoted_php_operators_control_flow_switch_match_closures_and_arrays() {
    let block = sigil_quote!(Php {
        declare(strict_types=1);
        $$s = $$a.$$b;
        $$s .= $$c;
        $$v = $$a?->b();
        $$c = (int)$$x;
        $$r = &$$y;
        $$sup = @fn();
        $$co = $$a ?? $$b;
        $$co ??= $$c;
        $$cmp = $$a <=> $$b;
        $$bit = $$a | $$b;
        $$mask = $$a & $$b;
        $$cb = strlen(...);
        $$un = call($$a, ...$$rest);
        for ($$i = init(start: 0); $$i < 10; $$i++) {
            echo $$i;
        }
        try {
            work();
        } catch (FooException|BarException $$e) {
            logError($$e);
        } finally {
            done();
        }
        do {
            step();
        } while ($$ok);
        switch ($$x) {
            case 1:
                one();
                break;
            default:
                other();
                break;
        }
        $$m = match ($$x) {
            1 => "a",
            default => "b",
        };
        $$f = function (int|string $$a) use ($$b): (Countable&Iterator)|null {
            return null;
        };
        $$g = fn(int $$x): int => $$x + 1;
        $$o = new class {
            public int $$n = 1;
        };
        $$x = 1 $comment("note");
    })
    .unwrap();

    let file = FileSpec::builder_with("Quoted.php", Php::new())
        .add_code(block)
        .build()
        .unwrap();

    let out = render_file(&file, 100);
    for expected in [
        "declare(strict_types=1);\n",
        "$s = $a . $b;\n",
        "$s .= $c;\n",
        "$v = $a?->b();\n",
        "$c = (int) $x;\n",
        "$r = &$y;\n",
        "$sup = @fn();\n",
        "$co = $a ?? $b;\n",
        "$co ??= $c;\n",
        "$cmp = $a <=> $b;\n",
        "$bit = $a | $b;\n",
        "$mask = $a & $b;\n",
        "$cb = strlen(...);\n",
        "$un = call($a, ...$rest);\n",
        "for ($i = init(start: 0); $i < 10; $i++) {\n",
        "} catch (FooException|BarException $e) {\n",
        "} finally {\n",
        "} while ($ok);\n",
        "switch ($x) {\n    case 1:\n        one();\n        break;\n    default:\n        other();\n        break;\n}\n",
        "$m = match ($x) {\n    1 => \"a\",\n    default => \"b\",\n};\n",
        "$f = function (int|string $a) use ($b): (Countable&Iterator)|null {\n    return null;\n};\n",
        "$g = fn(int $x): int => $x + 1;\n",
        "$o = new class {\n    public int $n = 1;\n};\n",
        "$x = 1; // note\n",
    ] {
        assert!(out.contains(expected), "missing {expected:?} in:\n{out}");
    }
}

#[test]
fn abstract_class_fields_properties_extra_members_and_quoted_meta_clauses() {
    // Exercises field annotations + initializers, empty getter/setter bodies,
    // abstract class prefix, section separators (fields -> properties -> extra),
    // and import case-insensitive + alias tie-breakers.
    let abstract_cls = TypeSpec::builder("AbstractBase", TypeKind::Class)
        .is_abstract()
        .add_field(
            FieldSpec::builder("count", TypeName::primitive("int"))
                .visibility(Visibility::Protected)
                .annotate(AnnotationSpec::new("Column").arg("\"count\""))
                .annotation(CodeBlock::of("#[NonNegative]", ()).unwrap())
                .initializer(CodeBlock::of("0", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_property(
            PropertySpec::builder("tag", TypeName::primitive("string"))
                .visibility(Visibility::Public)
                .getter(CodeBlock::of("return $this->tag;", ()).unwrap())
                .setter("tag", CodeBlock::of("$this->tag = $tag;", ()).unwrap())
                .build()
                .unwrap(),
        )
        .extra_member(CodeBlock::of("public const VERSION = 1;\n", ()).unwrap())
        .build()
        .unwrap();

    let file = FileSpec::builder_with("AbstractBase.php", Php::new())
        .add_type(abstract_cls)
        .build()
        .unwrap();
    let rendered = render_file(&file, 80);
    assert_eq!(
        rendered,
        concat!(
            "abstract class AbstractBase\n",
            "{\n",
            "    #[Column(\"count\")]\n",
            "    #[NonNegative]\n",
            "    protected int $count = 0;\n\n",
            "    public function getTag(): string\n",
            "    {\n",
            "        return $this->tag;\n",
            "    }\n\n",
            "    public function setTag(string $tag)\n",
            "    {\n",
            "        $this->tag = $tag;\n",
            "    }\n\n",
            "    public const VERSION = 1;\n",
            "}\n",
        )
    );

    // Direct `render_imports` tie-break on case-only difference (`App\Item` vs `app\item`).
    let php = Php::new();
    let group = sigil_stitch::import::ImportGroup::try_resolve(
        &[],
        vec![
            sigil_stitch::import::ImportEntry {
                module: "app".to_owned(),
                name: "item".to_owned(),
                alias: Some("LowerItem".to_owned()),
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            sigil_stitch::import::ImportEntry {
                module: "App".to_owned(),
                name: "Item".to_owned(),
                alias: Some("UpperItem".to_owned()),
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ],
    )
    .unwrap();
    let imports_out = sigil_stitch::lang::CodeLang::render_imports(&php, &group);
    assert_eq!(
        imports_out,
        concat!(
            "use App\\Item as UpperItem;\n",
            "use app\\item as LowerItem;",
        )
    );

    // Quoted PHP with `$for` inside function params, signature params, header
    // clauses, promoted non-empty constructor, and `match` arm wrapping.
    let param_names = ["firstParam", "secondParam"];
    let ifaces = [
        TypeName::primitive("FirstLongInterface"),
        TypeName::primitive("SecondLongInterface"),
    ];
    let quoted = sigil_quote!(Php {
        class Service extends BaseService implements $for(iface in &ifaces; separator = ", ") { $T(iface.clone()) } {
            public function __construct(public readonly string $$host) {
                init($$host);
            }
        }

        interface Handler {
            public function handle($for(p in &param_names; separator = ", ") { int $$$N(p) }): void;
        }

        function dispatch($for(p in &param_names; separator = ", ") { int $$$N(p) }): string {
            return match ($$firstParam) {
                1 => $$veryLongReturnedResultVariableName,
                default => "fallback",
            };
        }
    })
    .unwrap();
    let quoted_file = FileSpec::builder_with("Meta.php", Php::new())
        .add_code(quoted)
        .build()
        .unwrap();
    let narrow = render_file(&quoted_file, 45);
    assert!(narrow.contains("class Service extends BaseService implements\n    FirstLongInterface,\n    SecondLongInterface\n{"));
    assert!(
        narrow.contains(
            "public function __construct(\n        public readonly string $host,\n    ) {"
        )
    );
    assert!(narrow.contains(
        "public function handle(\n        int $firstParam,\n        int $secondParam,\n    ): void;"
    ));
    assert!(narrow.contains("1\n            => $veryLongReturnedResultVariableName,"));
}

#[test]
fn quoted_php_regression_guards_cover_trailing_commas_bitwise_ternary_dnf_and_hugging() {
    let param_names = ["firstVeryLongParam", "secondVeryLongParam"];
    let empty_params: [&str; 0] = [];
    let ifaces = [
        TypeName::primitive("FirstLongInterface"),
        TypeName::primitive("SecondLongInterface"),
    ];
    let a = TypeName::primitive("Countable");
    let b = TypeName::primitive("Iterator");

    let quoted = sigil_quote!(Php {
        class GuardDemo implements $for(i in &ifaces; separator = ", ", trailing = true) { $T(i.clone()) } {
            public ($T(a.clone())&$T(b.clone()))|null $$cursor;

            public function withDefaultOpts(array $$opts = ["alpha", "beta", "gamma", "delta"]): void {
                return;
            }

            public function trailingComment(int $$firstVeryLongParam, int $$secondVeryLongParam, $comment("note")): void {
                return;
            }

            public function forParams($for(&p in &param_names; separator = ", ", trailing = true) { int $$$N(p) }): void {
                return;
            }

            public function mixedForParams(string $$ctx, $for(&p in &param_names; separator = ", ", trailing = true) { int $$$N(p) }): void {
                return;
            }

            public function emptyForParams($for(&p in &empty_params; separator = ", ") { int $$$N(p) }): void {
                return;
            }
        }

        $$bit1 = FLAG_A & $$mask;
        $$bit2 = self::MASK & $$flags;
        $$bit3 = $$this->flags & $$mask;
        $$bit4 = $$obj?->flags & $$mask;
        $$tern1 = $$cond ? getA() : $$b | $$c;
        $$tern2 = $$cond ? ($$a) : $$b & $$c;
        $$tern3 = $$cond ? getA() : (FLAG_A & FLAG_B) | FLAG_C;
        $$refArrow = fn&(int $$x): int => $$x;
        $$refFn = function &(int $$x): int {
            return $$x;
        };
        $$fEmpty = function (){};
        $$oEmpty = new class($$a){};
        $$oClauses = new class($$a, $$b) extends VeryLongBaseClass implements FirstInterface, SecondInterface {};
        class MixedImplements implements BaseInterface, $for(i in &ifaces; separator = ", ") { $T(i.clone()) } {}
        $$hugNew = outer(new Box($$firstArg, $$secondArg, $$thirdArg));
        $$noHugSub = outer($$a - inner($$firstArg, $$secondArg, $$thirdArg));
        $$noHugCoalesce = outer($$a ?? inner($$firstArg, $$secondArg, $$thirdArg));
        $$assignSub = $$a - veryLongCall($$firstArg, $$secondArg);
        $$m = match ($$x) {
            1 => "a_very_long_string_value_here_exceeding_width",
            default => $$veryLongVariableNameThatOverflowsWidth,
        };
    })
    .unwrap();

    let file = FileSpec::builder_with("GuardDemo.php", Php::new())
        .add_code(quoted)
        .build()
        .unwrap();

    let narrow = render_file(&file, 45);
    let med = render_file(&file, 60);
    let wide = render_file(&file, 100);

    // No double trailing commas (`,,`) and no trailing comma on `implements`.
    assert!(!narrow.contains(",,"), "unexpected `,,` in:\n{narrow}");
    assert!(!wide.contains(",,"), "unexpected `,,` in:\n{wide}");
    assert!(
        narrow.contains(
            "class GuardDemo implements\n    FirstLongInterface,\n    SecondLongInterface\n{"
        ),
        "implements must not have trailing comma:\n{narrow}"
    );
    // Compact DNF with `$T(...)` interpolation.
    assert!(narrow.contains("public (Countable&Iterator)|null $cursor;\n"));
    // Single-compound-param switches from K&R `{` at width 45 to Allman `\n{` at width 60.
    assert!(
        narrow.contains(
            "    public function withDefaultOpts(\n        array $opts = [\n            \"alpha\",\n            \"beta\",\n            \"gamma\",\n            \"delta\",\n        ],\n    ): void {\n"
        ),
        "expected K&R brace on overflowing single compound param:\n{narrow}"
    );
    assert!(
        med.contains(
            "    public function withDefaultOpts(array $opts = [\n        \"alpha\",\n        \"beta\",\n        \"gamma\",\n        \"delta\",\n    ]): void\n    {\n"
        ),
        "expected hugged Allman brace at width 60:\n{med}"
    );
    // Trailing comment after `,` keeps single `, // note`.
    assert!(narrow.contains("        int $secondVeryLongParam, // note\n    ): void {\n"));
    // `$for` in params collapses cleanly when wide and uses one trailing comma when narrow.
    assert!(wide.contains(
        "    public function forParams(int $firstVeryLongParam, int $secondVeryLongParam): void\n    {\n"
    ));
    assert!(narrow.contains(
        "    public function forParams(\n        int $firstVeryLongParam,\n        int $secondVeryLongParam,\n    ): void {\n"
    ));
    assert!(wide.contains("    public function emptyForParams(): void\n    {\n"));
    // Bitwise `&`/`|` preserved after constants/properties/ternaries.
    for expected in [
        "$bit1 = FLAG_A & $mask;\n",
        "$bit2 = self::MASK & $flags;\n",
        "$bit3 = $this->flags & $mask;\n",
        "$bit4 = $obj?->flags & $mask;\n",
        "$tern1 = $cond ? getA() : $b | $c;\n",
        "$tern2 = $cond ? ($a) : $b & $c;\n",
        "$tern3 = $cond ? getA() : (FLAG_A & FLAG_B) | FLAG_C;\n",
        "$refArrow = fn&(int $x): int => $x;\n",
        "$refFn = function &(int $x): int {\n",
        "$fEmpty = function () {};\n",
        "$oEmpty = new class($a) {};\n",
    ] {
        assert!(wide.contains(expected), "missing {expected:?} in:\n{wide}");
    }
    // Empty anonymous class clauses, hugging `new`, non-hugging binary/coalesce, and `match` arms.
    assert!(narrow.contains(
        "$oClauses = new class($a, $b) extends\n    VeryLongBaseClass implements\n    FirstInterface,\n    SecondInterface {};\n"
    ));
    assert!(narrow.contains(
        "$hugNew = outer(new Box(\n    $firstArg,\n    $secondArg,\n    $thirdArg,\n));\n"
    ));
    assert!(narrow.contains("$noHugSub = outer(\n    $a - inner(\n"));
    assert!(narrow.contains("$noHugCoalesce = outer(\n    $a ?? inner(\n"));
    assert!(narrow.contains("$assignSub =\n    $a - veryLongCall($firstArg, $secondArg);\n"));
    assert!(narrow.contains("1\n        => \"a_very_long_string_value_here_exceeding_width\",\n"));
    assert!(narrow.contains("    default => $veryLongVariableNameThatOverflowsWidth,\n"));
}
