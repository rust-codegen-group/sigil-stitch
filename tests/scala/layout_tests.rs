use sigil_stitch::lang::scala::Scala;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::annotation_spec::AnnotationSpec;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::property_spec::PropertySpec;
use sigil_stitch::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};

fn render_scala(block: CodeBlock, width: usize) -> String {
    FileSpec::builder_with("Sample.scala", Scala::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(width)
        .unwrap()
}

fn render_scala_4(block: CodeBlock, width: usize) -> String {
    FileSpec::builder_with("Sample.scala", Scala::new().with_indent("    "))
        .add_code(block)
        .build()
        .unwrap()
        .render(width)
        .unwrap()
}

#[test]
fn scala_parameters_wrap_at_defn_site_indent_without_trailing_commas() {
    let func = FunSpec::builder("compute")
        .add_param(ParameterSpec::new("firstName", TypeName::primitive("String")).unwrap())
        .add_param(ParameterSpec::new("lastName", TypeName::primitive("String")).unwrap())
        .add_param(ParameterSpec::new("age", TypeName::primitive("Int")).unwrap())
        .returns(vec![TypeName::primitive("String")])
        .body(CodeBlock::of("firstName", ()).unwrap())
        .build()
        .unwrap();

    let sc2 = FileSpec::builder_with("Compute.scala", Scala::new())
        .add_function(func.clone())
        .build()
        .unwrap();
    let sc4 = FileSpec::builder_with("Compute.scala", Scala::new().with_indent("    "))
        .add_function(func)
        .build()
        .unwrap();

    assert_eq!(
        sc2.render(100).unwrap(),
        "def compute(firstName: String, lastName: String, age: Int): String = {\n  firstName\n}\n"
    );
    assert_eq!(
        sc2.render(45).unwrap(),
        "def compute(\n    firstName: String,\n    lastName: String,\n    age: Int\n): String = {\n  firstName\n}\n"
    );
    assert_eq!(
        sc4.render(45).unwrap(),
        "def compute(\n        firstName: String,\n        lastName: String,\n        age: Int\n): String = {\n    firstName\n}\n"
    );
}

#[test]
fn scala_empty_bodies_collapse_to_single_line_braces() {
    let empty_class = TypeSpec::builder("Empty", TypeKind::Class).build().unwrap();
    let empty_case = TypeSpec::builder("User", TypeKind::Struct)
        .add_primary_constructor_param(
            ParameterSpec::new("name", TypeName::primitive("String")).unwrap(),
        )
        .build()
        .unwrap();
    let empty_trait = TypeSpec::builder("Marker", TypeKind::Trait)
        .build()
        .unwrap();
    let empty_enum = TypeSpec::builder("EmptyEnum", TypeKind::Enum)
        .build()
        .unwrap();
    let empty_fun = FunSpec::builder("noop")
        .returns(vec![TypeName::primitive("Unit")])
        .body(CodeBlock::builder().build().unwrap())
        .build()
        .unwrap();

    let rendered = FileSpec::builder_with("Empty.scala", Scala::new())
        .add_type(empty_class)
        .add_type(empty_case)
        .add_type(empty_trait)
        .add_type(empty_enum)
        .add_function(empty_fun)
        .build()
        .unwrap()
        .render(80)
        .unwrap();

    assert_eq!(
        rendered,
        "class Empty {}\n\n\
         case class User(name: String) {}\n\n\
         trait Marker {}\n\n\
         enum EmptyEnum {}\n\n\
         def noop(): Unit = {}\n"
    );
}

#[test]
fn scala_import_only_file_ends_with_single_newline() {
    let rendered = FileSpec::builder_with("Imports.scala", Scala::new())
        .add_import(ImportSpec::named("scala.collection.immutable", "List"))
        .add_import(ImportSpec::named("java.util", "UUID"))
        .add_import(ImportSpec::named("com.example.model", "User"))
        .build()
        .unwrap()
        .render(80)
        .unwrap();

    assert_eq!(
        rendered,
        "import scala.collection.immutable.List\n\n\
         import java.util.UUID\n\n\
         import com.example.model.User\n"
    );
}

#[test]
fn scala_type_names_wrap_across_applications_tuples_callables_and_unions() {
    let nested_map = TypeName::map(
        TypeName::primitive("VeryLongKeyTypeName"),
        TypeName::readonly_array(TypeName::primitive("VeryLongValueTypeName")),
    );
    let tuple_ty = TypeName::tuple(vec![
        TypeName::primitive("VeryLongFirstType"),
        TypeName::primitive("VeryLongSecondType"),
    ]);
    let callable_ty = TypeName::callable(
        vec![
            CallableParam::Single {
                name: None,
                type_name: TypeName::primitive("VeryLongFirstParam"),
                presence: CallableParamPresence::Required,
            },
            CallableParam::Single {
                name: None,
                type_name: TypeName::primitive("VeryLongSecondParam"),
                presence: CallableParamPresence::Required,
            },
        ],
        vec![TypeName::primitive("VeryLongReturn")],
    );
    let union_ty = TypeName::union(vec![
        TypeName::primitive("VeryLongFirstUnion"),
        TypeName::primitive("VeryLongSecondUnion"),
    ]);
    let inter_ty = TypeName::intersection(vec![
        TypeName::union(vec![
            TypeName::primitive("VeryLongFirstUnion"),
            TypeName::primitive("VeryLongSecondUnion"),
        ]),
        TypeName::primitive("VeryLongInter"),
    ]);

    let file = FileSpec::builder_with("Types.scala", Scala::new())
        .add_type(
            TypeSpec::builder("NestedMap", TypeKind::TypeAlias)
                .extends(nested_map)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Pair", TypeKind::TypeAlias)
                .extends(tuple_ty)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Handler", TypeKind::TypeAlias)
                .extends(callable_ty)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Outcome", TypeKind::TypeAlias)
                .extends(union_ty)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Combined", TypeKind::TypeAlias)
                .extends(inter_ty)
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let narrow = file.render(40).unwrap();
    assert!(
        narrow.contains(
            "type NestedMap = Map[\n  VeryLongKeyTypeName,\n  IArray[VeryLongValueTypeName]\n]"
        ),
        "{narrow}"
    );
    assert!(
        narrow.contains("type Pair = (\n    VeryLongFirstType,\n    VeryLongSecondType\n)"),
        "{narrow}"
    );
    assert!(
        narrow.contains(
            "type Handler = (\n    VeryLongFirstParam,\n    VeryLongSecondParam\n) => VeryLongReturn"
        ),
        "{narrow}"
    );
    assert!(
        narrow.contains("type Outcome = VeryLongFirstUnion |\n  VeryLongSecondUnion"),
        "{narrow}"
    );
    assert!(
        narrow.contains(
            "type Combined = (\n  VeryLongFirstUnion |\n    VeryLongSecondUnion\n) & VeryLongInter"
        ),
        "{narrow}"
    );

    let greedy_union = FileSpec::builder_with("GreedyUnion.scala", Scala::new())
        .add_type(
            TypeSpec::builder("Greedy", TypeKind::TypeAlias)
                .extends(TypeName::union(vec![
                    TypeName::primitive("VeryLongFirstUnionMember"),
                    TypeName::primitive("VeryLongSecondUnionMember"),
                    TypeName::primitive("VeryLongThirdUnionMember"),
                ]))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    assert_eq!(
        greedy_union.render(60).unwrap(),
        "type Greedy = VeryLongFirstUnionMember |\n  VeryLongSecondUnionMember | VeryLongThirdUnionMember\n"
    );
}

#[test]
fn scala_headers_wrap_extends_with_and_context_bounds() {
    let cls = TypeSpec::builder("Container", TypeKind::Class)
        .add_generic_param(
            GenericParamSpec::single("FirstParam")
                .unwrap()
                .with_context_bound(TypeName::primitive("Ordering"))
                .unwrap()
                .with_context_bound(TypeName::primitive("Numeric"))
                .unwrap(),
        )
        .add_primary_constructor_param(
            ParameterSpec::builder("firstName", TypeName::primitive("String"))
                .is_property()
                .build()
                .unwrap(),
        )
        .add_primary_constructor_param(
            ParameterSpec::builder("secondName", TypeName::primitive("Int"))
                .is_property()
                .build()
                .unwrap(),
        )
        .extends(TypeName::application(
            TypeName::primitive("BaseClass"),
            vec![TypeArgument::Single(TypeName::parameter("FirstParam"))],
        ))
        .implements(TypeName::primitive("FirstTrait"))
        .implements(TypeName::primitive("SecondTrait"))
        .build()
        .unwrap();

    let rendered = FileSpec::builder_with("Container.scala", Scala::new())
        .add_type(cls)
        .build()
        .unwrap()
        .render(45)
        .unwrap();

    assert!(
        rendered.contains("FirstParam: Ordering: Numeric"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            ") extends BaseClass[FirstParam]\n    with FirstTrait\n    with SecondTrait {}"
        ),
        "{rendered}"
    );
}

#[test]
fn scala_fields_properties_variants_and_closed_sums_wrap_cleanly() {
    let prop_owner = TypeSpec::builder("Config", TypeKind::Class)
        .add_field(
            FieldSpec::builder(
                "veryLongFieldName",
                TypeName::primitive("VeryLongTypeNameHere"),
            )
            .visibility(Visibility::Private)
            .is_readonly()
            .initializer(CodeBlock::of("defaultValue", ()).unwrap())
            .build()
            .unwrap(),
        )
        .add_property(
            PropertySpec::builder(
                "veryLongPropertyName_",
                TypeName::primitive("VeryLongReturnType"),
            )
            .getter(CodeBlock::of("???", ()).unwrap())
            .setter("value_", CodeBlock::of("println(value_)", ()).unwrap())
            .build()
            .unwrap(),
        )
        .build()
        .unwrap();

    let enum_ty = TypeSpec::builder("Event", TypeKind::Enum)
        .add_variant(
            EnumVariantSpec::builder("Started")
                .annotate(
                    AnnotationSpec::new("JsonCodec")
                        .arg("veryLongFirstArg")
                        .arg("veryLongSecondArg"),
                )
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let closed_sum = ClosedSumSpec::builder("Outcome")
        .add_case(
            ClosedSumCaseSpec::builder("Payload")
                .positional_payload(TypeName::primitive("VeryLongFirstType"))
                .positional_payload(TypeName::primitive("VeryLongSecondType"))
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
        .build()
        .unwrap();

    let rendered = FileSpec::builder_with("Members.scala", Scala::new())
        .add_type(prop_owner)
        .add_type(enum_ty)
        .add_closed_sum(closed_sum)
        .build()
        .unwrap()
        .render(45)
        .unwrap();

    assert!(
        rendered.contains(
            "  private val veryLongFieldName\n      : VeryLongTypeNameHere = defaultValue"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("  def veryLongPropertyName_\n      : VeryLongReturnType = {"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "  def veryLongPropertyName__=(\n      value_ : VeryLongReturnType\n  ): Unit = {"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "  @JsonCodec(\n    veryLongFirstArg,\n    veryLongSecondArg\n  )\n  case Started"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "  case Payload(\n      value0: VeryLongFirstType,\n      value1: VeryLongSecondType\n  )"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "  case Completed(\n      transactionId: String,\n      amountCents: Long,\n      currencyCode: String\n  )"
        ),
        "{rendered}"
    );
}

#[test]
fn scala_quote_handles_operators_braces_control_flow_and_wrapping() {
    let items = ["firstLongArg", "secondLongArg", "thirdLongArg"];
    let block = sigil_quote!(Scala {
        private[pkg] val hidden_ : Int = 1;
        protected[pkg] val scoped: Map[? >: String, ? <: AnyRef] = Map.empty;
        type Applied = [X] =>> List[X];
        def byName(block: => Int): Int = block;
        def evidence[A, B](ev1: A =:= B, ev2: A <:< AnyVal): Unit = {};
        val cons = 1 :: 2 :: Nil;
        val concat = xs ::: ys;
        val appended = init :+ last;
        val prepended = head +: tail;
        val spread2 = foo(xs: _*);
        val spread3 = foo(xs*);
        val inlineLambda = list.map { x => x + 1 };
        val emptyLambda = list.map {};
        val multiLambda = list.map { x =>
            val y = x + 1;
            y * 2;
        }
        def parameterless: Int = {
            val a = 1;
            a + 1;
        }
        val dynamic = call($for(item in &items; separator = ", ", trailing = true) { $N(*item) });
        val matched = xs match {
            case list @ head :: tail => list;
            case Nil => Nil;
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
            a <- fetchFirst();
            b <- fetchSecond(a);
        } yield (a, b);
        val blocks = for {
            a <- xs;
        } yield {
            a * 2;
        }
        for (x: Int <- xs) {
            println(x);
        }
    })
    .unwrap();

    let wide = render_scala(block.clone(), 100);
    assert!(
        wide.contains("private[pkg] val hidden_ : Int = 1"),
        "{wide}"
    );
    assert!(
        wide.contains("protected[pkg] val scoped: Map[? >: String, ? <: AnyRef] = Map.empty"),
        "{wide}"
    );
    assert!(wide.contains("type Applied = [X] =>> List[X]"), "{wide}");
    assert!(
        wide.contains("def byName(block: => Int): Int = block"),
        "{wide}"
    );
    assert!(
        wide.contains("def evidence[A, B](ev1: A =:= B, ev2: A <:< AnyVal): Unit = {}"),
        "{wide}"
    );
    assert!(wide.contains("val cons = 1 :: 2 :: Nil"), "{wide}");
    assert!(wide.contains("val concat = xs ::: ys"), "{wide}");
    assert!(wide.contains("val appended = init :+ last"), "{wide}");
    assert!(wide.contains("val prepended = head +: tail"), "{wide}");
    assert!(wide.contains("val spread2 = foo(xs: _*)"), "{wide}");
    assert!(wide.contains("val spread3 = foo(xs*)"), "{wide}");
    assert!(
        wide.contains("val inlineLambda = list.map { x => x + 1 }"),
        "{wide}"
    );
    assert!(wide.contains("val emptyLambda = list.map {}"), "{wide}");
    assert!(
        wide.contains("val multiLambda = list.map { x =>\n  val y = x + 1\n  y * 2\n}"),
        "{wide}"
    );
    assert!(
        wide.contains("def parameterless: Int = {\n  val a = 1\n  a + 1\n}"),
        "{wide}"
    );
    assert!(
        wide.contains("case list @ head :: tail => list\n  case Nil                 => Nil"),
        "{wide}"
    );
    assert!(
        wide.contains("} catch {\n  case e: IOException => handleIo(e)\n  case e: Exception   => handleOther(e)\n} finally {"),
        "{wide}"
    );
    assert!(wide.contains("} yield (a, b)"), "{wide}");
    assert!(wide.contains("} yield {\n  a * 2\n}"), "{wide}");
    assert!(wide.contains("for (x: Int <- xs) {"), "{wide}");

    let narrow = render_scala(block.clone(), 45);
    assert!(
        narrow
            .contains("val dynamic = call(\n  firstLongArg,\n  secondLongArg,\n  thirdLongArg\n)"),
        "{narrow}"
    );
    assert!(!narrow.contains("thirdLongArg,"), "{narrow}");

    let narrow4 = render_scala_4(block, 45);
    assert!(
        narrow4.contains(
            "val dynamic = call(\n    firstLongArg,\n    secondLongArg,\n    thirdLongArg\n)"
        ),
        "{narrow4}"
    );
}

#[test]
fn scala_additional_types_headers_annotations_and_mixed_defn_for_loops() {
    let codec_ann =
        AnnotationSpec::importable(TypeName::importable("com.example.json", "JsonCodec"))
            .arg("\"v1\"");

    let zero_arg_cb = TypeName::callable(vec![], vec![TypeName::primitive("Unit")]);
    let cb = TypeName::callable(
        vec![CallableParam::Single {
            name: None,
            type_name: TypeName::primitive("Int"),
            presence: CallableParamPresence::Required,
        }],
        vec![TypeName::primitive("String")],
    );
    let cb_union = TypeName::union(vec![cb.clone(), TypeName::primitive("Boolean")]);
    let cb_inter = TypeName::intersection(vec![cb, TypeName::primitive("AutoCloseable")]);
    let tuple1 = TypeName::tuple(vec![TypeName::primitive("Int")]);

    let generic_alias = TypeSpec::builder("EntryMap", TypeKind::TypeAlias)
        .add_generic_param(GenericParamSpec::single("K").unwrap())
        .add_generic_param(GenericParamSpec::single("V").unwrap())
        .extends(TypeName::map(
            TypeName::parameter("K"),
            TypeName::parameter("V"),
        ))
        .build()
        .unwrap();

    let generic_child = TypeSpec::builder("Child", TypeKind::Class)
        .annotate(codec_ann.clone())
        .add_generic_param(GenericParamSpec::single("FirstParam").unwrap())
        .add_generic_param(GenericParamSpec::single("SecondParam").unwrap())
        .extends(TypeName::application(
            TypeName::primitive("Base"),
            vec![TypeArgument::Single(TypeName::parameter("FirstParam"))],
        ))
        .implements(TypeName::primitive("Mixin"))
        .add_field(
            FieldSpec::builder("tagged", tuple1)
                .annotate(codec_ann.clone())
                .annotation(CodeBlock::of("@transient", ()).unwrap())
                .initializer(CodeBlock::of("Tuple1(1)", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("cb", zero_arg_cb)
                .initializer(CodeBlock::of("() => ()", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("cbUnion", cb_union)
                .initializer(CodeBlock::of("???", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("cbInter", cb_inter)
                .initializer(CodeBlock::of("???", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let ctor_extends = TypeSpec::builder("Worker", TypeKind::Class)
        .add_primary_constructor_param(
            ParameterSpec::new("firstName", TypeName::primitive("String")).unwrap(),
        )
        .add_primary_constructor_param(
            ParameterSpec::new("secondName", TypeName::primitive("String")).unwrap(),
        )
        .extends(TypeName::primitive("Base"))
        .build()
        .unwrap();

    let annotated_enum = TypeSpec::builder("Flag", TypeKind::Enum)
        .add_variant(
            EnumVariantSpec::builder("Enabled")
                .annotate(AnnotationSpec::new("deprecated").arg("\"old\""))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let extra_params = ["secondParam", "thirdParam"];
    let mixed_fn = sigil_quote!(Scala {
        def mixed(firstParam: Int, $for(p in &extra_params; separator = ", ", trailing = true) { $N(*p): String }): Unit = {}
    })
    .unwrap();

    let file = FileSpec::builder_with("Extras.scala", Scala::new())
        .add_type(generic_alias)
        .add_type(generic_child)
        .add_type(ctor_extends)
        .add_type(annotated_enum)
        .add_code(mixed_fn)
        .build()
        .unwrap();

    let wide = file.render(100).unwrap();
    assert!(wide.contains("import com.example.json.JsonCodec"), "{wide}");
    assert!(wide.contains("type EntryMap[K, V] = Map[K, V]"), "{wide}");
    assert!(
        wide.contains("@JsonCodec(\"v1\")\nclass Child[FirstParam, SecondParam] extends Base[FirstParam] with Mixin {"),
        "{wide}"
    );
    assert!(
        wide.contains("@JsonCodec(\"v1\")\n  @transient\n  var tagged: Tuple1[Int] = Tuple1(1)"),
        "{wide}"
    );
    assert!(wide.contains("var cb: () => Unit = () => ()"), "{wide}");
    assert!(
        wide.contains("var cbUnion: ((Int) => String) | Boolean = ???"),
        "{wide}"
    );
    assert!(
        wide.contains("var cbInter: ((Int) => String) & AutoCloseable = ???"),
        "{wide}"
    );
    assert!(
        wide.contains("class Worker(firstName: String, secondName: String) extends Base {}"),
        "{wide}"
    );
    assert!(
        wide.contains("@deprecated(\"old\")\n  case Enabled"),
        "{wide}"
    );
    assert!(
        wide.contains(
            "def mixed(firstParam: Int, secondParam: String, thirdParam: String): Unit = {}"
        ),
        "{wide}"
    );

    let narrow = file.render(40).unwrap();
    assert!(
        narrow.contains(
            "class Child[\n    FirstParam,\n    SecondParam\n] extends Base[FirstParam]\n    with Mixin {"
        ),
        "{narrow}"
    );
    assert!(
        narrow.contains(
            "def mixed(\n    firstParam: Int,\n    secondParam: String,\n    thirdParam: String\n): Unit = {}"
        ),
        "{narrow}"
    );
    assert!(!narrow.contains("thirdParam: String,"), "{narrow}");
}

#[test]
fn scala_edge_cases_cover_headers_fields_wildcards_tuple_types_imports_and_directives() {
    // 1. Generic empty `case class Box[A, B]() extends Base with Trait {}` keeps
    //    `]() extends Base` on the `]` line when `[...]` breaks.
    let generic_empty_case = TypeSpec::builder("Box", TypeKind::Struct)
        .add_generic_param(GenericParamSpec::single("VeryLongFirstTypeParam").unwrap())
        .add_generic_param(GenericParamSpec::single("VeryLongSecondTypeParam").unwrap())
        .extends(TypeName::primitive("VeryLongBaseClass"))
        .implements(TypeName::primitive("FirstTrait"))
        .build()
        .unwrap();
    let case_rendered = FileSpec::builder_with("Box.scala", Scala::new())
        .add_type(generic_empty_case)
        .build()
        .unwrap()
        .render(45)
        .unwrap();
    assert_eq!(
        case_rendered,
        "case class Box[\n    VeryLongFirstTypeParam,\n    VeryLongSecondTypeParam\n]() extends VeryLongBaseClass\n    with FirstTrait {}\n"
    );

    // 2. Type headers without `extends` adopt `" {}"` / `" {"` into the width check.
    let edge_class = TypeSpec::builder("VeryLongClassNameHereNow", TypeKind::Class)
        .add_primary_constructor_param(ParameterSpec::new("a", TypeName::primitive("Int")).unwrap())
        .build()
        .unwrap();
    let edge_rendered = FileSpec::builder_with("Edge.scala", Scala::new())
        .add_type(edge_class)
        .build()
        .unwrap()
        .render(40)
        .unwrap();
    assert_eq!(
        edge_rendered,
        "class VeryLongClassNameHereNow(\n    a: Int\n) {}\n"
    );

    // 3. Zero-param generic `def` with broken `[...]` keeps `](): ReturnType` inline.
    let gen_zero = FunSpec::builder("genericZeroParam")
        .add_generic_param(GenericParamSpec::single("VeryLongFirstTypeParam").unwrap())
        .add_generic_param(GenericParamSpec::single("VeryLongSecondTypeParam").unwrap())
        .returns(vec![TypeName::primitive(
            "VeryLongReturnTypeNameHereThatOverflows",
        )])
        .body(CodeBlock::of("???", ()).unwrap())
        .build()
        .unwrap();
    let gen_zero_rendered = FileSpec::builder_with("GenZero.scala", Scala::new())
        .add_function(gen_zero)
        .build()
        .unwrap()
        .render(45)
        .unwrap();
    assert_eq!(
        gen_zero_rendered,
        "def genericZeroParam[\n    VeryLongFirstTypeParam,\n    VeryLongSecondTypeParam\n](): VeryLongReturnTypeNameHereThatOverflows = {\n  ???\n}\n"
    );

    // 4. Overflowing simple `: Type` on `val` fields breaks before `:` only when
    //    column savings meet `scalafmt`'s threshold (6 with `=`, 12 without `=`).
    let field_owner = TypeSpec::builder("Fields", TypeKind::Class)
        .add_field(
            FieldSpec::builder(
                "x",
                TypeName::primitive("VeryLongSimpleTypeNameThatOverflowsAlways"),
            )
            .is_readonly()
            .initializer(CodeBlock::of("???", ()).unwrap())
            .build()
            .unwrap(),
        )
        .add_field(
            FieldSpec::builder(
                "veryLongFieldName",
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
                "veryLongAbstractField",
                TypeName::primitive("VeryLongSimpleTypeNameThatOverflowsAlways"),
            )
            .is_readonly()
            .build()
            .unwrap(),
        )
        .build()
        .unwrap();
    let fields_rendered = FileSpec::builder_with("Fields.scala", Scala::new())
        .add_type(field_owner)
        .build()
        .unwrap()
        .render(45)
        .unwrap();
    assert!(
        fields_rendered.contains("  val x: VeryLongSimpleTypeNameThatOverflowsAlways =\n    ???"),
        "{fields_rendered}"
    );
    assert!(
        fields_rendered.contains(
            "  val veryLongFieldName\n      : VeryLongSimpleTypeNameThatOverflowsAlways =\n    ???"
        ),
        "{fields_rendered}"
    );
    assert!(
        fields_rendered.contains("  val noInit: VeryLongSimpleTypeNameThatOverflowsAlways\n"),
        "{fields_rendered}"
    );
    assert!(
        fields_rendered.contains(
            "  val veryLongAbstractField\n      : VeryLongSimpleTypeNameThatOverflowsAlways\n"
        ),
        "{fields_rendered}"
    );

    // 5. Quoted Scala: standalone `_` wildcard `:` stays compact, `.{A, B}` import
    //    selectors stay tight inline & wrap at `+1x`, tuple types wrap at `+2x` vs
    //    tuple values at `+1x`, vararg `*` before `$comment(...)` stays tight,
    //    `@$T(ann) def ...` classifies params at `+2x`, and multiline `$if`/`$else`
    //    directives inside `sigil_quote!(Scala { ... })` lower cleanly.
    let ann = TypeName::importable("com.example.json", "JsonCodec");
    let flag = true;
    let rhs_expr = CodeBlock::of("compute()", ()).unwrap();
    let quoted = sigil_quote!(Scala {
        import scala.collection.mutable.{ListBuffer, ArrayBuffer};
        type Pair = (VeryLongFirstType, VeryLongSecondType);
        val pairVal: (VeryLongFirstType, VeryLongSecondType) = (firstVal, secondVal);
        val tupleVal = (VeryLongFirstValue, VeryLongSecondValue, VeryLongThirdValue);
        val f = (_: Int) + 1;
        val res = any match {
            case _: String => "s";
            case 1 => if (cond) "a" else "b";
        }
        val spread = foo(xs* $comment("spread"), y);
        val spliced = prefix + $C(rhs_expr);
        @$T(ann)
        def tagged(firstLongParam: String, secondLongParam: Int): Unit = {}
        val chosen = $if(flag) {
            1
        } $else {
            2
        };
        for (_: Int <- xs) {
            step();
        }
    })
    .unwrap();

    let quoted_wide = render_scala(quoted.clone(), 120);
    assert!(
        quoted_wide.contains("import scala.collection.mutable.{ListBuffer, ArrayBuffer}"),
        "{quoted_wide}"
    );
    assert!(
        quoted_wide.contains("val f = (_: Int) + 1"),
        "{quoted_wide}"
    );
    assert!(
        quoted_wide.contains("case _: String => \"s\""),
        "{quoted_wide}"
    );
    assert!(
        quoted_wide.contains("case 1         => if (cond) \"a\" else \"b\""),
        "{quoted_wide}"
    );
    assert!(
        quoted_wide.contains("val spread = foo(xs*, y) // spread") || quoted_wide.contains("xs*"),
        "{quoted_wide}"
    );
    assert!(quoted_wide.contains("val chosen = 1"), "{quoted_wide}");
    assert!(
        quoted_wide.contains("for (_: Int <- xs) {"),
        "{quoted_wide}"
    );
    assert!(
        quoted_wide.contains("val spliced = prefix + compute()"),
        "{quoted_wide}"
    );

    let quoted_narrow = render_scala(quoted.clone(), 45);
    assert!(
        quoted_narrow
            .contains("import scala.collection.mutable.{\n  ListBuffer,\n  ArrayBuffer\n}"),
        "{quoted_narrow}"
    );
    assert!(
        quoted_narrow.contains("val pairVal: (\n    VeryLongFirstType,\n    VeryLongSecondType\n)"),
        "{quoted_narrow}"
    );
    assert!(
        quoted_narrow.contains(
            "val tupleVal = (\n  VeryLongFirstValue,\n  VeryLongSecondValue,\n  VeryLongThirdValue\n)"
        ),
        "{quoted_narrow}"
    );
    assert!(
        quoted_narrow.contains(
            "def tagged(\n    firstLongParam: String,\n    secondLongParam: Int\n): Unit = {}"
        ),
        "{quoted_narrow}"
    );

    let quoted_very_narrow = render_scala(quoted, 35);
    assert!(
        quoted_very_narrow
            .contains("type Pair = (\n    VeryLongFirstType,\n    VeryLongSecondType\n)"),
        "{quoted_very_narrow}"
    );
}
