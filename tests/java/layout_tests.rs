use sigil_stitch::lang::java::Java;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::where_spec::TypeArgument;

fn render_java(block: CodeBlock, width: usize) -> String {
    FileSpec::builder_with("Sample.java", Java::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(width)
        .unwrap()
}

fn render_java_google(block: CodeBlock, width: usize) -> String {
    FileSpec::builder_with("Sample.java", Java::new().with_indent("  "))
        .add_code(block)
        .build()
        .unwrap()
        .render(width)
        .unwrap()
}

#[test]
fn java_three_tier_parameters_and_google_style_indent() {
    let method = FunSpec::builder("compute")
        .visibility(Visibility::Public)
        .returns(vec![TypeName::primitive("void")])
        .add_param(ParameterSpec::new("firstName", TypeName::primitive("String")).unwrap())
        .add_param(ParameterSpec::new("lastName", TypeName::primitive("String")).unwrap())
        .add_param(ParameterSpec::new("age", TypeName::primitive("int")).unwrap())
        .body(CodeBlock::of("return;", ()).unwrap())
        .build()
        .unwrap();

    let cls = TypeSpec::builder("Service", TypeKind::Class)
        .visibility(Visibility::Public)
        .add_method(method)
        .build()
        .unwrap();

    let aosp = FileSpec::builder_with("Service.java", Java::new())
        .add_type(cls.clone())
        .build()
        .unwrap();
    let google = FileSpec::builder_with("Service.java", Java::new().with_indent("  "))
        .add_type(cls)
        .build()
        .unwrap();

    // Tier 1: flat.
    assert_eq!(
        aosp.render(100).unwrap(),
        "public class Service {\n    public void compute(String firstName, String lastName, int age) {\n        return;\n    }\n}\n"
    );
    // Tier 2: AllLinesFlat at +2x (8 spaces in AOSP, 4 spaces in Google style).
    assert_eq!(
        aosp.render(60).unwrap(),
        "public class Service {\n    public void compute(\n            String firstName, String lastName, int age) {\n        return;\n    }\n}\n"
    );
    assert_eq!(
        google.render(60).unwrap(),
        "public class Service {\n  public void compute(\n      String firstName, String lastName, int age) {\n    return;\n  }\n}\n"
    );
    // Tier 3: Fallback one per line at +2x, zero trailing comma, `)` attached to last item.
    assert_eq!(
        aosp.render(45).unwrap(),
        "public class Service {\n    public void compute(\n            String firstName,\n            String lastName,\n            int age) {\n        return;\n    }\n}\n"
    );
    assert_eq!(
        google.render(45).unwrap(),
        "public class Service {\n  public void compute(\n      String firstName,\n      String lastName,\n      int age) {\n    return;\n  }\n}\n"
    );
}

#[test]
fn java_type_headers_empty_bodies_and_heritage_wrapping() {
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

    let empty_file = FileSpec::builder_with("Empty.java", Java::new())
        .add_type(empty_class)
        .add_type(empty_interface)
        .add_type(empty_enum)
        .build()
        .unwrap();
    assert_eq!(
        empty_file.render(80).unwrap(),
        "public class EmptyClass {}\n\npublic interface EmptyInterface {}\n\npublic enum EmptyEnum {}\n"
    );

    let service = TypeSpec::builder("AdminService", TypeKind::Class)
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
            TypeName::primitive("BaseService"),
            vec![TypeArgument::Single(TypeName::parameter("T"))],
        ))
        .implements(TypeName::primitive("Authenticatable"))
        .implements(TypeName::primitive("AuditTarget"))
        .implements(TypeName::primitive("MetricsProvider"))
        .build()
        .unwrap();

    let rendered = FileSpec::builder_with("AdminService.java", Java::new())
        .add_type(service)
        .build()
        .unwrap()
        .render(60)
        .unwrap();
    assert_eq!(
        rendered,
        "public class AdminService<\n                T extends Comparable<T> & Serializable,\n                U extends Closeable>\n        extends BaseService<T>\n        implements Authenticatable,\n                AuditTarget,\n                MetricsProvider {}\n"
    );

    // Multi-interface enum uses +4x line-filled implements wrapping.
    let status = TypeSpec::builder("Status", TypeKind::Enum)
        .visibility(Visibility::Public)
        .implements(TypeName::primitive("FirstInterfaceName"))
        .implements(TypeName::primitive("SecondInterfaceName"))
        .implements(TypeName::primitive("ThirdInterfaceName"))
        .add_variant(EnumVariantSpec::new("ALPHA").unwrap())
        .add_variant(EnumVariantSpec::new("BETA").unwrap())
        .build()
        .unwrap();
    let enum_rendered = FileSpec::builder_with("Status.java", Java::new())
        .add_type(status)
        .build()
        .unwrap()
        .render(60)
        .unwrap();
    assert_eq!(
        enum_rendered,
        "public enum Status\n        implements\n                FirstInterfaceName, SecondInterfaceName,\n                ThirdInterfaceName {\n    ALPHA,\n    BETA\n}\n"
    );
}

#[test]
fn java_generic_method_throws_and_empty_method_bodies() {
    let map_t_list_u = TypeName::map(
        TypeName::parameter("T"),
        TypeName::array(TypeName::parameter("U")),
    );
    let cls = TypeSpec::builder("Service", TypeKind::Class)
        .visibility(Visibility::Public)
        .add_method(
            FunSpec::builder("noop")
                .visibility(Visibility::Public)
                .returns(vec![TypeName::primitive("void")])
                .body(CodeBlock::builder().build().unwrap())
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("Service")
                .is_constructor()
                .visibility(Visibility::Public)
                .add_generic_param(GenericParamSpec::single("T").unwrap())
                .add_param(ParameterSpec::new("firstName", TypeName::primitive("String")).unwrap())
                .add_param(ParameterSpec::new("lastName", TypeName::primitive("String")).unwrap())
                .add_param(ParameterSpec::new("accountAge", TypeName::primitive("int")).unwrap())
                .throws(vec![
                    TypeName::primitive("FirstCheckedException"),
                    TypeName::primitive("SecondCheckedException"),
                ])
                .body(CodeBlock::builder().build().unwrap())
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
                .returns(vec![map_t_list_u])
                .add_param(ParameterSpec::new("firstName", TypeName::primitive("String")).unwrap())
                .add_param(ParameterSpec::new("lastName", TypeName::primitive("String")).unwrap())
                .add_param(ParameterSpec::new("accountAge", TypeName::primitive("int")).unwrap())
                .throws(vec![
                    TypeName::primitive("FirstCheckedException"),
                    TypeName::primitive("SecondCheckedException"),
                ])
                .body(CodeBlock::of("return null;", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let rendered = FileSpec::builder_with("Service.java", Java::new())
        .add_type(cls)
        .build()
        .unwrap()
        .render(60)
        .unwrap();
    assert!(
        rendered.contains("    public void noop() {}\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "    public <T> Service(\n            String firstName,\n            String lastName,\n            int accountAge)\n            throws FirstCheckedException,\n                    SecondCheckedException {}\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "    public <T extends Comparable<T> & Serializable, U>\n            Map<T, List<U>> computeValue(\n                    String firstName,\n                    String lastName,\n                    int accountAge)\n                    throws FirstCheckedException,\n                            SecondCheckedException {\n"
        ),
        "{rendered}"
    );
}

#[test]
fn java_fields_variants_closed_sums_and_import_only_eof() {
    let config = TypeSpec::builder("Config", TypeKind::Class)
        .visibility(Visibility::Public)
        .add_field(
            FieldSpec::builder(
                "configuredEntries",
                TypeName::map(
                    TypeName::primitive("VeryLongKeyTypeName"),
                    TypeName::array(TypeName::primitive("VeryLongValueTypeName")),
                ),
            )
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
        .build()
        .unwrap();

    let field_rendered = FileSpec::builder_with("Config.java", Java::new())
        .add_type(config)
        .build()
        .unwrap()
        .render(60)
        .unwrap();
    assert!(
        field_rendered.contains(
            "    private final Map<\n                    VeryLongKeyTypeName,\n                    List<VeryLongValueTypeName>>\n            configuredEntries =\n                    buildDefaultConfiguredEntries(\n                            firstArg, secondArg, thirdArg);\n"
        ),
        "{field_rendered}"
    );
    assert!(
        field_rendered.contains(
            "    private final Map<String, String> entries =\n            computeDefaultEntries(firstName, secondName);\n"
        ),
        "{field_rendered}"
    );

    let sum = ClosedSumSpec::builder("Outcome")
        .visibility(Visibility::Public)
        .add_case(ClosedSumCaseSpec::unit("Empty").unwrap())
        .add_case(
            ClosedSumCaseSpec::record(
                "Pair",
                vec![
                    FieldSpec::of("firstValue", TypeName::primitive("String")),
                    FieldSpec::of("secondValue", TypeName::primitive("int")),
                    FieldSpec::of("activeFlag", TypeName::primitive("boolean")),
                ],
            )
            .unwrap(),
        )
        .build()
        .unwrap();
    let sum_rendered = FileSpec::builder_with("Outcome.java", Java::new())
        .add_closed_sum(sum)
        .build()
        .unwrap()
        .render(60)
        .unwrap();
    assert_eq!(
        sum_rendered,
        "public sealed interface Outcome {\n    enum Empty implements Outcome {\n        INSTANCE\n    }\n\n    record Pair(\n            String firstValue,\n            int secondValue,\n            boolean activeFlag)\n            implements Outcome {}\n}\n"
    );

    let import_only = FileSpec::builder_with("Imports.java", Java::new())
        .add_import(ImportSpec::named("java.util", "List"))
        .add_import(ImportSpec::named("com.example", "User"))
        .build()
        .unwrap()
        .render(80)
        .unwrap();
    assert_eq!(
        import_only,
        "import java.util.List;\n\nimport com.example.User;\n"
    );
}

#[test]
fn java_quote_layout_varargs_lambdas_witnesses_arrays_and_control_flow() {
    let args = ["firstLongArg", "secondLongArg", "thirdLongArg"];
    let param_name = "items";
    let block = sigil_quote!(Java {
        @RequestMapping(path = "/api/v1/users", method = RequestMethod.GET, produces = "application/json")
        public void run(String... $N(param_name)) {
            var r = computeValue(firstLongArg, secondLongArg, thirdLongArg);
            var loop = computeValue($for(arg in &args; separator = ", ", trailing = true) { $N(*arg) });
            var mixed = computeValue(headArg, $for(arg in &args; separator = ", ", trailing = true) { $N(*arg) });
            int[] xs = {1, 2, 3};
            String[] longNames = {"veryLongFirstElementNameHere", "veryLongSecondElementNameHere"};
            String[] created = new String[] {"veryLongFirstElementNameHere", "veryLongSecondElementNameHere"};
            int[][] grid = new int[][] {{1, 2}, {3, 4}};
            int cmp = MAX < LIMIT && FOO > BAR ? 1 : 0;
            var empty = Collections.<String, Integer>emptyMap();
            var lambda = filter(u->u.isActive());
            var biLambda = combine((firstParam, secondParam)->firstParam + secondParam);
            Runnable cb = () -> {
                System.out.println("hi");
            };
            Runnable anon = new Runnable() {
                @Override
                public void run() {
                    System.out.println("hi");
                }
            };
            try {
                work();
            } catch (IOException e) {
                handle(e);
            } catch (IllegalStateException e) {
                recover(e);
            } finally {
                cleanup();
            }
            do {
                step();
            } while (running);
            call(firstArg, $comment("one") secondArg);
            compute(a, b) $comment("long note");
        }
    })
    .unwrap();

    let rendered = render_java(block.clone(), 60);
    assert!(
        rendered.contains(
            "@RequestMapping(\n        path = \"/api/v1/users\",\n        method = RequestMethod.GET,\n        produces = \"application/json\")\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("public void run(String... items) {\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "    var r =\n            computeValue(\n                    firstLongArg,\n                    secondLongArg,\n                    thirdLongArg);\n"
        ),
        "{rendered}"
    );
    // `$for` with `trailing = true` must NEVER emit trailing commas in Java.
    assert!(
        rendered.contains(
            "    var loop =\n            computeValue(\n                    firstLongArg,\n                    secondLongArg,\n                    thirdLongArg);\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "    var mixed =\n            computeValue(\n                    headArg,\n                    firstLongArg,\n                    secondLongArg,\n                    thirdLongArg);\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("    int[] xs = {1, 2, 3};\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "    String[] longNames = {\n        \"veryLongFirstElementNameHere\",\n        \"veryLongSecondElementNameHere\"\n    };\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "    String[] created =\n            new String[] {\n                \"veryLongFirstElementNameHere\",\n                \"veryLongSecondElementNameHere\"\n            };\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("    int[][] grid = new int[][] {{1, 2}, {3, 4}};\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("    int cmp = MAX < LIMIT && FOO > BAR ? 1 : 0;\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("    var empty = Collections.<String, Integer>emptyMap();\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("    var lambda = filter(u -> u.isActive());\n"),
        "{rendered}"
    );
    assert!(
        rendered
            .contains("    Runnable cb = () -> {\n        System.out.println(\"hi\");\n    };\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "    Runnable anon = new Runnable() {\n        @Override\n        public void run() {\n            System.out.println(\"hi\");\n        }\n    };\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "    try {\n        work();\n    } catch (IOException e) {\n        handle(e);\n    } catch (IllegalStateException e) {\n        recover(e);\n    } finally {\n        cleanup();\n    }\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("    do {\n        step();\n    } while (running);\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("    call(\n            firstArg, // one\n            secondArg);\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("    compute(a, b); // long note\n"),
        "{rendered}"
    );

    // Google style (2-space block / 4-space continuation) scales automatically.
    let google_rendered = render_java_google(block, 60);
    assert!(
        google_rendered.contains("  call(\n      firstArg, // one\n      secondArg);\n"),
        "{google_rendered}"
    );
}

#[test]
fn java_quote_multiline_array_initializers_and_annotation_arrays_stay_literal() {
    let block = sigil_quote!(Java {
        @Roles({"admin", "operator"})
        public void check() {
            int[] xs = {
                1,
                2
            };
            int[] ys = new int[] {
                3,
                4
            };
            @SuppressWarnings({"unchecked", "deprecation"})
            var map = new HashMap<>();
        }
    })
    .unwrap();

    let rendered = render_java(block, 80);
    assert!(
        rendered.contains("@Roles({\"admin\", \"operator\"})\n"),
        "{rendered}"
    );
    assert!(rendered.contains("    int[] xs = {1, 2};\n"), "{rendered}");
    assert!(
        rendered.contains("    int[] ys = new int[] {3, 4};\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("    @SuppressWarnings({\"unchecked\", \"deprecation\"})\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("    var map = new HashMap<>();\n"),
        "{rendered}"
    );
}

#[test]
fn java_quote_covers_conditional_call_splice_generic_anon_and_unterminated_do_while() {
    let include_arg = true;
    let block = sigil_quote!(Java {
        call($if(include_arg) { value });
        Comparable<String> cmp = new Comparable<String>() {
            @Override
            public int compareTo(String other) {
                return 0;
            }
        };
        do {
            step();
        } while (running)
        finish();
    })
    .unwrap();

    let rendered = render_java(block, 80);
    assert!(rendered.contains("call(value);\n"), "{rendered}");
    assert!(
        rendered.contains(
            "Comparable<String> cmp = new Comparable<String>() {\n    @Override\n    public int compareTo(String other) {\n        return 0;\n    }\n};\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("do {\n    step();\n} while (running)\nfinish();\n"),
        "{rendered}"
    );
}

#[test]
fn java_compound_assignments_generic_forms_and_sole_array_annotations() {
    let empty_args: [&str; 0] = [];
    let mut evaluated_trailing_on_empty = false;
    let block = sigil_quote!(Java {
        @Roles({"veryLongFirstRoleNameHere", "veryLongSecondRoleNameHere"})
        @Roles(value = {"veryLongFirstRoleNameHere", "veryLongSecondRoleNameHere"})
        @Roles(value = {"admin", "user"}, required = true)
        public void demo() {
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
            flags <<= 2;
            flags >>= 1;
            flags >>>= 1;
            String[] multilineBare = {
                "veryLongFirstElementNameHere",
                "veryLongSecondElementNameHere"
            };
            String[] multilineTyped = new String[] {
                "veryLongFirstElementNameHere",
                "veryLongSecondElementNameHere"
            };
            var emptyLoop = call($for(arg in &empty_args; separator = ", ", trailing = { evaluated_trailing_on_empty = true; true }) { $N(*arg) });
            var refFn = Collections::<String>singletonList;
        }
    })
    .unwrap();

    let rendered = render_java(block, 60);
    assert!(
        rendered.contains(
            "@Roles({\n    \"veryLongFirstRoleNameHere\",\n    \"veryLongSecondRoleNameHere\"\n})\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "@Roles(\n        value = {\n            \"veryLongFirstRoleNameHere\",\n            \"veryLongSecondRoleNameHere\"\n        })\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "@Roles(\n        value = {\"admin\", \"user\"},\n        required = true)\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "    total +=\n            computeValue(\n                    firstLongArg,\n                    secondLongArg,\n                    thirdLongArg);\n"
        ),
        "{rendered}"
    );
    for op_stmt in [
        "    total -= 1;\n",
        "    total *= 2;\n",
        "    total /= 2;\n",
        "    total %= 5;\n",
        "    flags &= mask;\n",
        "    flags |= mask;\n",
        "    flags ^= mask;\n",
        "    flags <<= 2;\n",
        "    flags >>= 1;\n",
        "    flags >>>= 1;\n",
    ] {
        assert!(
            rendered.contains(op_stmt),
            "missing {op_stmt:?} in:\n{rendered}"
        );
    }
    assert!(
        rendered.contains(
            "    String[] multilineBare = {\n        \"veryLongFirstElementNameHere\",\n        \"veryLongSecondElementNameHere\"\n    };\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "    String[] multilineTyped =\n            new String[] {\n                \"veryLongFirstElementNameHere\",\n                \"veryLongSecondElementNameHere\"\n            };\n"
        ),
        "{rendered}"
    );
    assert!(
        !evaluated_trailing_on_empty,
        "trailing expression must short-circuit when $for yields zero items"
    );
    assert!(
        rendered.contains("    var emptyLoop = call();\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("    var refFn = Collections::<String>singletonList;\n"),
        "{rendered}"
    );

    let generics = sigil_quote!(Java {
        <T> T work(T x) {
            return x;
        }
        default <T> T map(T x) {
            return x;
        }
        synchronized <T> void sync(T x) {
            consume(x);
        }
        native <T> T nativeWork(T x);
        strictfp <T> void strictWork(T x) {
            consume(x);
        }
        @Override <T> T overridden(T x) {
            return x;
        }
        public @Ann(1) <T> T annotated(T x) {
            return x;
        }
    })
    .unwrap();
    let generics_rendered = render_java(generics, 80);
    for expected in [
        "<T> T work(T x) {\n",
        "default <T> T map(T x) {\n",
        "synchronized <T> void sync(T x) {\n",
        "native <T> T nativeWork(T x);\n",
        "strictfp <T> void strictWork(T x) {\n",
        "@Override <T> T overridden(T x) {\n",
        "public @Ann(1) <T> T annotated(T x) {\n",
    ] {
        assert!(
            generics_rendered.contains(expected),
            "missing {expected:?} in:\n{generics_rendered}"
        );
    }
}

#[test]
fn java_cascading_indent_throws_extends_closed_sum_and_enum_extra_members() {
    let long_map = TypeName::map(
        TypeName::primitive("VeryLongKeyTypeName"),
        TypeName::primitive("VeryLongValueTypeName"),
    );
    let cls = TypeSpec::builder("CascadeDemo", TypeKind::Class)
        .visibility(Visibility::Public)
        .extends(TypeName::application(
            TypeName::primitive("VeryLongBaseClassNameHere"),
            vec![
                TypeArgument::Single(TypeName::primitive("VeryLongFirstTypeArg")),
                TypeArgument::Single(TypeName::primitive("VeryLongSecondTypeArgName")),
            ],
        ))
        .implements(TypeName::primitive("Auditable"))
        .add_method(
            FunSpec::builder("genericLongRet")
                .visibility(Visibility::Public)
                .add_generic_param(GenericParamSpec::single("T").unwrap())
                .returns(vec![long_map])
                .add_param(ParameterSpec::new("firstParam", TypeName::primitive("String")).unwrap())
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
            FunSpec::builder("tier2ParamsInlineThrows")
                .visibility(Visibility::Public)
                .returns(vec![TypeName::primitive("void")])
                .add_param(ParameterSpec::new("firstName", TypeName::primitive("String")).unwrap())
                .add_param(ParameterSpec::new("lastName", TypeName::primitive("String")).unwrap())
                .throws(vec![TypeName::primitive("E")])
                .body(CodeBlock::of("return;", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let rendered = FileSpec::builder_with("CascadeDemo.java", Java::new())
        .add_type(cls)
        .build()
        .unwrap()
        .render(60)
        .unwrap();
    // Multiline extends cascades into implements.
    assert!(
        rendered.contains(
            "public class CascadeDemo\n        extends VeryLongBaseClassNameHere<\n                VeryLongFirstTypeArg,\n                VeryLongSecondTypeArgName>\n        implements Auditable {\n"
        ),
        "{rendered}"
    );
    // Double-broken <T> + Ret name stacks +6x parameter continuation.
    assert!(
        rendered.contains(
            "    public <T>\n            Map<VeryLongKeyTypeName, VeryLongValueTypeName>\n                    genericLongRet(\n                            String firstParam,\n                            String secondParam) {\n"
        ),
        "{rendered}"
    );
    // Tier-3 broken params cascade into throws E.
    assert!(
        rendered.contains(
            "    public void brokenParamsCascadeThrows(\n            String firstLongParamName,\n            String secondLongParamName)\n            throws E {\n"
        ),
        "{rendered}"
    );
    // Tier-2 AllLinesFlat params keep throws E inline when it fits.
    assert!(
        rendered.contains(
            "    public void tier2ParamsInlineThrows(\n            String firstName, String lastName) throws E {\n"
        ),
        "{rendered}"
    );

    // Enum with variants + extra_member only (no fields/methods) has exactly one blank line.
    let mode_enum = TypeSpec::builder("Mode", TypeKind::Enum)
        .visibility(Visibility::Public)
        .add_variant(
            EnumVariantSpec::builder("FAST")
                .constructor_argument(sigil_quote!(Java { 1 }).unwrap())
                .build()
                .unwrap(),
        )
        .add_variant(
            EnumVariantSpec::builder("SAFE")
                .constructor_argument(sigil_quote!(Java { 2 }).unwrap())
                .build()
                .unwrap(),
        )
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
    let mode_rendered = FileSpec::builder_with("Mode.java", Java::new())
        .add_type(mode_enum)
        .build()
        .unwrap()
        .render(80)
        .unwrap();
    assert_eq!(
        mode_rendered,
        "public enum Mode {\n    FAST(1),\n    SAFE(2);\n\n    public boolean isSafe() {\n        return this == SAFE;\n    }\n}\n"
    );

    // Interface with only an `extra_member` emits no stray leading blank line.
    let helper_iface = TypeSpec::builder("GenericHelper", TypeKind::Interface)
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
    let helper_rendered = FileSpec::builder_with("GenericHelper.java", Java::new())
        .add_type(helper_iface)
        .build()
        .unwrap()
        .render(80)
        .unwrap();
    assert_eq!(
        helper_rendered,
        "public interface GenericHelper {\n    default <T> T identity(T value) {\n        return value;\n    }\n}\n"
    );

    // Closed-sum record case keeps `implements` inline on Tier-2 AllLinesFlat and breaks on Tier-3.
    let sum = ClosedSumSpec::builder("Outcome")
        .visibility(Visibility::Public)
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
        .build()
        .unwrap();
    let sum_rendered = FileSpec::builder_with("Outcome.java", Java::new())
        .add_closed_sum(sum)
        .build()
        .unwrap()
        .render(60)
        .unwrap();
    assert_eq!(
        sum_rendered,
        "public sealed interface Outcome {\n    record VeryVeryLongTierTwoRecordCaseName(\n            String a, int b) implements Outcome {}\n}\n"
    );
}
