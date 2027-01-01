use sigil_stitch::lang::kotlin::Kotlin;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::annotation_spec::AnnotationSpec;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::property_spec::PropertySpec;
use sigil_stitch::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};

fn render_kotlin(block: CodeBlock, width: usize) -> String {
    FileSpec::builder_with("Sample.kt", Kotlin::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(width)
        .unwrap()
}

fn render_kotlin_google(block: CodeBlock, width: usize) -> String {
    FileSpec::builder_with("Sample.kt", Kotlin::new().with_indent("  "))
        .add_code(block)
        .build()
        .unwrap()
        .render(width)
        .unwrap()
}

#[test]
fn kotlin_parameters_wrap_with_trailing_commas_in_both_indent_styles() {
    let func = FunSpec::builder("compute")
        .add_param(ParameterSpec::new("firstName", TypeName::primitive("String")).unwrap())
        .add_param(ParameterSpec::new("lastName", TypeName::primitive("String")).unwrap())
        .add_param(ParameterSpec::new("age", TypeName::primitive("Int")).unwrap())
        .returns(vec![TypeName::primitive("String")])
        .body(CodeBlock::of("return firstName", ()).unwrap())
        .build()
        .unwrap();

    let kt4 = FileSpec::builder_with("Compute.kt", Kotlin::new())
        .add_function(func.clone())
        .build()
        .unwrap();
    let kt2 = FileSpec::builder_with("Compute.kt", Kotlin::new().with_indent("  "))
        .add_function(func)
        .build()
        .unwrap();

    assert_eq!(
        kt4.render(100).unwrap(),
        "fun compute(firstName: String, lastName: String, age: Int): String {\n    return firstName\n}\n"
    );
    assert_eq!(
        kt4.render(50).unwrap(),
        "fun compute(\n    firstName: String,\n    lastName: String,\n    age: Int,\n): String {\n    return firstName\n}\n"
    );
    assert_eq!(
        kt2.render(50).unwrap(),
        "fun compute(\n  firstName: String,\n  lastName: String,\n  age: Int,\n): String {\n  return firstName\n}\n"
    );
}

#[test]
fn kotlin_empty_bodies_collapse_to_single_line_braces() {
    let empty_class = TypeSpec::builder("Empty", TypeKind::Class)
        .visibility(Visibility::Public)
        .build()
        .unwrap();
    let empty_data = TypeSpec::builder("User", TypeKind::Struct)
        .visibility(Visibility::Public)
        .add_primary_constructor_param(
            ParameterSpec::builder("name", TypeName::primitive("String"))
                .is_property()
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    let empty_interface = TypeSpec::builder("Marker", TypeKind::Interface)
        .visibility(Visibility::Public)
        .build()
        .unwrap();
    let empty_enum = TypeSpec::builder("EmptyEnum", TypeKind::Enum)
        .visibility(Visibility::Public)
        .build()
        .unwrap();
    let empty_fun = FunSpec::builder("noop")
        .body(CodeBlock::builder().build().unwrap())
        .build()
        .unwrap();
    let empty_sum = ClosedSumSpec::builder("EmptySum")
        .visibility(Visibility::Public)
        .build()
        .unwrap();

    let rendered = FileSpec::builder_with("Empty.kt", Kotlin::new())
        .add_type(empty_class)
        .add_type(empty_data)
        .add_type(empty_interface)
        .add_type(empty_enum)
        .add_function(empty_fun)
        .add_closed_sum(empty_sum)
        .build()
        .unwrap()
        .render(80)
        .unwrap();

    assert_eq!(
        rendered,
        "class Empty {}\n\n\
         data class User(val name: String) {}\n\n\
         interface Marker {}\n\n\
         enum class EmptyEnum {}\n\n\
         fun noop() {}\n\n\
         sealed class EmptySum private constructor() {}\n"
    );
}

#[test]
fn kotlin_generic_type_args_and_callable_types_wrap_cleanly() {
    let nested_map = TypeName::map(
        TypeName::primitive("VeryLongKeyTypeName"),
        TypeName::readonly_array(TypeName::primitive("VeryLongValueTypeName")),
    );
    let callable = TypeName::callable(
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
    let opt_callable = TypeName::optional(callable.clone());

    let holder = TypeSpec::builder("Box", TypeKind::Class)
        .visibility(Visibility::Public)
        .add_field(
            FieldSpec::builder("nested", nested_map)
                .is_readonly()
                .initializer(CodeBlock::of("TODO()", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("fn", callable)
                .is_readonly()
                .initializer(CodeBlock::of("TODO()", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("optFn", opt_callable)
                .is_readonly()
                .initializer(CodeBlock::of("null", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let file = FileSpec::builder_with("Box.kt", Kotlin::new())
        .add_type(holder)
        .build()
        .unwrap();

    assert_eq!(
        file.render(60).unwrap(),
        "class Box {\n\
         \x20   val nested:\n\
         \x20       Map<\n\
         \x20           VeryLongKeyTypeName,\n\
         \x20           List<VeryLongValueTypeName>,\n\
         \x20       > =\n\
         \x20       TODO()\n\
         \x20   val fn:\n\
         \x20       (\n\
         \x20           VeryLongFirstParameterType,\n\
         \x20           VeryLongSecondParameterType,\n\
         \x20       ) -> VeryLongReturnTypeName =\n\
         \x20       TODO()\n\
         \x20   val optFn:\n\
         \x20       ((\n\
         \x20           VeryLongFirstParameterType,\n\
         \x20           VeryLongSecondParameterType,\n\
         \x20       ) -> VeryLongReturnTypeName)? =\n\
         \x20       null\n\
         }\n"
    );
}

#[test]
fn kotlin_supertypes_and_where_clauses_follow_three_tier_wrapping() {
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
            TypeName::primitive("BaseClass"),
            vec![TypeArgument::Single(TypeName::parameter("FirstTypeParam"))],
        ))
        .implements(TypeName::primitive("FirstInterface"))
        .implements(TypeName::primitive("SecondInterface"))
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

    let file = FileSpec::builder_with("Container.kt", Kotlin::new())
        .add_type(container)
        .add_type(single_where)
        .build()
        .unwrap();

    assert_eq!(
        file.render(80).unwrap(),
        "class Container<\n\
         \x20   FirstTypeParam : Comparable<FirstTypeParam>,\n\
         \x20   SecondTypeParam : Closeable,\n\
         > : BaseClass<FirstTypeParam>(), FirstInterface, SecondInterface\n\
         \x20   where FirstTypeParam : Serializable, SecondTypeParam : AutoCloseable {\n\
         \x20   val x: Int = 1\n\
         }\n\n\
         class SingleWhere<T> where T : A, T : B {}\n"
    );

    assert_eq!(
        file.render(60).unwrap(),
        "class Container<\n\
         \x20   FirstTypeParam : Comparable<FirstTypeParam>,\n\
         \x20   SecondTypeParam : Closeable,\n\
         > :\n\
         \x20   BaseClass<FirstTypeParam>(),\n\
         \x20   FirstInterface,\n\
         \x20   SecondInterface\n\
         \x20   where\n\
         \x20       FirstTypeParam : Serializable,\n\
         \x20       SecondTypeParam : AutoCloseable {\n\
         \x20   val x: Int = 1\n\
         }\n\n\
         class SingleWhere<T> where T : A, T : B {}\n"
    );
}

#[test]
fn kotlin_primary_constructor_storage_annotations_wrap_per_parameter() {
    let user = TypeSpec::builder("AnnotatedUser", TypeKind::Struct)
        .visibility(Visibility::Public)
        .add_primary_constructor_param(
            ParameterSpec::builder("id", TypeName::primitive("String"))
                .is_property()
                .annotate_storage(AnnotationSpec::new("JsonProperty").arg("\"user_id\""))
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
        .build()
        .unwrap();

    let file = FileSpec::builder_with("AnnotatedUser.kt", Kotlin::new())
        .add_type(user)
        .build()
        .unwrap();

    assert_eq!(
        file.render(80).unwrap(),
        "data class AnnotatedUser(\n\
         \x20   @field:JsonProperty(\"user_id\") val id: String,\n\
         \x20   @field:NotBlank private val name: String,\n\
         ) {}\n"
    );
    assert_eq!(
        file.render(45).unwrap(),
        "data class AnnotatedUser(\n\
         \x20   @field:JsonProperty(\"user_id\")\n\
         \x20   val id: String,\n\
         \x20   @field:NotBlank private val name: String,\n\
         ) {}\n"
    );
}

#[test]
fn kotlin_typealias_value_class_and_property_layout() {
    let alias = TypeSpec::builder("MapOfVeryLongThings", TypeKind::TypeAlias)
        .visibility(Visibility::Public)
        .add_generic_param(GenericParamSpec::single("FirstGenericParam").unwrap())
        .add_generic_param(GenericParamSpec::single("SecondGenericParam").unwrap())
        .extends(TypeName::map(
            TypeName::parameter("FirstGenericParam"),
            TypeName::readonly_array(TypeName::parameter("SecondGenericParam")),
        ))
        .build()
        .unwrap();

    let value_cls = TypeSpec::builder("ShortValue", TypeKind::Newtype)
        .visibility(Visibility::Public)
        .annotate(AnnotationSpec::new("JvmInline"))
        .extends(TypeName::primitive("Int"))
        .build()
        .unwrap();

    let long_value_cls = TypeSpec::builder("VeryLongValueClassName", TypeKind::Newtype)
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

    let holder = TypeSpec::builder("Props", TypeKind::Class)
        .visibility(Visibility::Public)
        .add_property(
            PropertySpec::builder(
                "entries",
                TypeName::map(
                    TypeName::primitive("VeryLongKeyTypeName"),
                    TypeName::primitive("VeryLongValueTypeName"),
                ),
            )
            .visibility(Visibility::Public)
            .getter(CodeBlock::of("return emptyMap()", ()).unwrap())
            .build()
            .unwrap(),
        )
        .build()
        .unwrap();

    let file = FileSpec::builder_with("Decls.kt", Kotlin::new())
        .add_type(alias)
        .add_type(value_cls)
        .add_type(long_value_cls)
        .add_type(holder)
        .build()
        .unwrap();

    assert_eq!(
        file.render(60).unwrap(),
        "typealias MapOfVeryLongThings<\n\
         \x20   FirstGenericParam,\n\
         \x20   SecondGenericParam,\n\
         > =\n\
         \x20   Map<FirstGenericParam, List<SecondGenericParam>>\n\n\
         @JvmInline value class ShortValue(val value: Int)\n\n\
         @JvmInline\n\
         value class VeryLongValueClassName<T : Comparable<T>>(\n\
         \x20   val value: Map<String, T>,\n\
         ) where T : Serializable\n\n\
         class Props {\n\
         \x20   val entries:\n\
         \x20       Map<VeryLongKeyTypeName, VeryLongValueTypeName>\n\
         \x20       get() {\n\
         \x20           return emptyMap()\n\
         \x20       }\n\
         }\n"
    );
}

#[test]
fn kotlin_enum_variants_and_closed_sum_layout() {
    let mut arg_with_newline = CodeBlock::builder();
    arg_with_newline.add("\"Internal Server Error With Long Message\"", ());
    arg_with_newline.add_line();
    let arg_with_newline = arg_with_newline.build().unwrap();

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
        .add_variant(
            EnumVariantSpec::builder("OK")
                .constructor_argument(CodeBlock::of("200", ()).unwrap())
                .constructor_argument(CodeBlock::of("\"OK\"", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_variant(
            EnumVariantSpec::builder("ERR")
                .constructor_argument(CodeBlock::of("500", ()).unwrap())
                .constructor_argument(arg_with_newline)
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
        .build()
        .unwrap();

    let outcome = ClosedSumSpec::builder("Outcome")
        .visibility(Visibility::Public)
        .add_case(ClosedSumCaseSpec::unit("Pending").unwrap())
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

    let rendered = FileSpec::builder_with("Enums.kt", Kotlin::new())
        .add_type(http_enum)
        .add_closed_sum(outcome)
        .build()
        .unwrap()
        .render(50)
        .unwrap();

    assert_eq!(
        rendered,
        "enum class HttpCode(\n\
         \x20   val code: Int,\n\
         \x20   val reason: String,\n\
         ) {\n\
         \x20   OK(200, \"OK\"),\n\
         \x20   ERR(\n\
         \x20       500,\n\
         \x20       \"Internal Server Error With Long Message\",\n\
         \x20   );\n\n\
         \x20   val extra: Int = 0\n\
         }\n\n\
         sealed class Outcome private constructor() {\n\
         \x20   data object Pending : Outcome()\n\n\
         \x20   data class Completed(\n\
         \x20       val transactionId: String,\n\
         \x20       val amountCents: Long,\n\
         \x20       val currencyCode: String,\n\
         \x20   ) : Outcome()\n\
         }\n"
    );
}

#[test]
fn kotlin_imports_are_single_sorted_block_without_trailing_blank_line() {
    let rendered = FileSpec::builder_with("Imports.kt", Kotlin::new())
        .add_import(ImportSpec::named("kotlin.collections", "List"))
        .add_import(ImportSpec::named("java.util", "UUID"))
        .add_import(ImportSpec::named("com.example.model", "User"))
        .build()
        .unwrap()
        .render(80)
        .unwrap();

    assert_eq!(
        rendered,
        "import com.example.model.User\nimport java.util.UUID\nimport kotlin.collections.List\n"
    );
}

#[test]
fn kotlin_quote_structured_layout_subscripts_labels_ranges_and_control_flow() {
    let indices = ["firstIndex", "secondIndex", "thirdIndex"];
    let args = ["firstLongArg", "secondLongArg", "thirdLongArg"];
    let ann = TypeName::importable("com.example.json", "JsonProperty");
    let helper = "transform";

    let block = sigil_quote!(Kotlin {
        val looped = computeValue($for(arg in &args; separator = ", ") { $N(*arg) })
        val sub = items[$for(i in &indices; separator = ", ", trailing = true) { $N(*i) }]
        val bang = name!!.length + x!! + foo()!!.bar
        val range = 0..<limit
        val ref = ::$N(helper)
        val evens = items.filter { it > 0 }.map { it * 2 }
        val lambda = { x: Int -> x + 1 }
        val cmp = MAX < LIMIT && FOO > BAR
        with(builder) {
            append(1)
        }
        loop@ for (item in items) {
            if (item == 0) return@forEach
            break@loop
        }
        try {
            work()
        } catch (e: IOException) {
            recover(e)
        } finally {
            cleanup()
        }
        do {
            step()
        } while (hasNext())
        call(firstArg, $comment("first") secondArg)
        val noted = compute(a, b) $comment("tail")
        data class Box(@field:$T(ann)("k") val v: Int) : Base()
    })
    .unwrap();

    let rendered60 = render_kotlin(block.clone(), 60);
    assert!(
        rendered60.contains(
            "val looped =\n    computeValue(firstLongArg, secondLongArg, thirdLongArg)\n"
        ),
        "{rendered60}"
    );
    assert!(
        rendered60.contains("val sub = items[firstIndex, secondIndex, thirdIndex]\n"),
        "{rendered60}"
    );
    assert!(
        rendered60.contains("val bang = name!!.length + x!! + foo()!!.bar\n"),
        "{rendered60}"
    );
    assert!(
        rendered60.contains("val range = 0..<limit\n"),
        "{rendered60}"
    );
    assert!(
        rendered60.contains("val ref = ::transform\n"),
        "{rendered60}"
    );
    assert!(
        rendered60.contains("val evens = items.filter { it > 0 }.map { it * 2 }\n"),
        "{rendered60}"
    );
    assert!(
        rendered60.contains("val lambda = { x: Int -> x + 1 }\n"),
        "{rendered60}"
    );
    assert!(
        rendered60.contains("val cmp = MAX < LIMIT && FOO > BAR\n"),
        "{rendered60}"
    );
    assert!(
        rendered60.contains("with(builder) {\n    append(1)\n}\n"),
        "{rendered60}"
    );
    assert!(
        rendered60.contains(
            "loop@ for (item in items) {\n    if (item == 0) return@forEach\n    break@loop\n}\n"
        ),
        "{rendered60}"
    );
    assert!(
        rendered60.contains(
            "try {\n    work()\n} catch (e: IOException) {\n    recover(e)\n} finally {\n    cleanup()\n}\n"
        ),
        "{rendered60}"
    );
    assert!(
        rendered60.contains("do {\n    step()\n} while (hasNext())\n"),
        "{rendered60}"
    );
    assert!(
        rendered60.contains("call(\n    firstArg, // first\n    secondArg,\n)\n"),
        "{rendered60}"
    );
    assert!(
        rendered60.contains("val noted = compute(a, b) // tail\n"),
        "{rendered60}"
    );
    assert!(
        rendered60.contains("data class Box(@field:JsonProperty(\"k\") val v: Int) : Base()\n"),
        "{rendered60}"
    );

    // Narrow width exercises subscript wrapping (zero trailing comma, attached `]`)
    // and 2-space `--google-style` indentation.
    let rendered30_google = render_kotlin_google(block, 30);
    assert!(
        rendered30_google
            .contains("val sub =\n  items[\n    firstIndex,\n    secondIndex,\n    thirdIndex]\n"),
        "{rendered30_google}"
    );
    assert!(
        rendered30_google.contains(
            "val looped =\n  computeValue(\n    firstLongArg,\n    secondLongArg,\n    thirdLongArg,\n  )\n"
        ),
        "{rendered30_google}"
    );

    // Mixed static item + `$for` loop inside Kotlin `[...]` subscript.
    let extra_indices = ["secondIndex", "thirdIndex"];
    let mixed_sub = sigil_quote!(Kotlin {
        val mixed = items[firstIndex, $for(idx in &extra_indices; separator = ", ") { $N(*idx) }]
    })
    .unwrap();
    assert_eq!(
        render_kotlin(mixed_sub.clone(), 80),
        "val mixed = items[firstIndex, secondIndex, thirdIndex]\n"
    );
    assert_eq!(
        render_kotlin(mixed_sub, 30),
        "val mixed =\n    items[\n        firstIndex,\n        secondIndex,\n        thirdIndex]\n"
    );
}

#[test]
fn kotlin_annotated_members_and_zero_arg_callable() {
    let rich = TypeSpec::builder("RichService", TypeKind::Class)
        .visibility(Visibility::Public)
        .annotate(AnnotationSpec::new("Service"))
        .annotation(CodeBlock::of("@Suppress(\"ALL\")", ()).unwrap())
        .add_field(
            FieldSpec::builder("count", TypeName::primitive("Int"))
                .visibility(Visibility::Public)
                .is_readonly()
                .annotate(AnnotationSpec::new("JvmField"))
                .annotation(CodeBlock::of("@CustomTag", ()).unwrap())
                .initializer(CodeBlock::of("0", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_property(
            PropertySpec::builder(
                "callback",
                TypeName::callable(vec![], vec![TypeName::primitive("Unit")]),
            )
            .visibility(Visibility::Public)
            .getter(CodeBlock::of("return {}", ()).unwrap())
            .build()
            .unwrap(),
        )
        .add_method(
            FunSpec::builder("constructor")
                .is_constructor()
                .visibility(Visibility::Public)
                .delegation(CodeBlock::of("this()", ()).unwrap())
                .body(CodeBlock::builder().build().unwrap())
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("run")
                .visibility(Visibility::Public)
                .annotation(CodeBlock::of("@JvmStatic", ()).unwrap())
                .body(CodeBlock::of("callback()", ()).unwrap())
                .build()
                .unwrap(),
        )
        .extra_member(CodeBlock::of("companion object {}\n", ()).unwrap())
        .build()
        .unwrap();

    let annotated_enum = TypeSpec::builder("TaggedStatus", TypeKind::Enum)
        .visibility(Visibility::Public)
        .add_variant(
            EnumVariantSpec::builder("OK")
                .annotate(AnnotationSpec::new("SerialName").arg("\"ok\""))
                .annotation(CodeBlock::of("@CustomVariant", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let file = FileSpec::builder_with("Rich.kt", Kotlin::new())
        .add_type(rich)
        .add_type(annotated_enum)
        .build()
        .unwrap();

    let rendered = file.render(100).unwrap();
    assert!(
        rendered.contains("@Service\n@Suppress(\"ALL\")\nclass RichService {\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("    @JvmField @CustomTag val count: Int = 0\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("    val callback: () -> Unit\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("    constructor() : this() {}\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("    @JvmStatic\n    fun run() {\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("\n\n    companion object {}\n}\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("@SerialName(\"ok\") @CustomVariant OK,"),
        "{rendered}"
    );
}

#[test]
fn kotlin_quote_labeled_lambdas_typed_for_expr_bodies_when_and_typealias_cascade() {
    let block = sigil_quote!(Kotlin {
        items.forEach lit@{ if (it == 0) return@lit }
        items.forEach lit@{
            if (it == 0) return@lit
            println(it)
        }
        for (item: String in items) {
            println(item)
        }
        loop@ do {
            step()
        } while (hasNext())
        fun getEvens(items: List<Int>) = items.filter { it > 0 }.map { it * 2 }
        fun makeAdder() = { x: Int -> x + 1 }
        get() = items.filter { it > 0 }
        val where: String = "here"
        register(object : Listener {})
        fun interface Predicate<T> : Base<T> {
            fun test(x: T): Boolean
        }
        when (x) {
            1 -> { log("one") }
            2 -> log("two")
            else -> { log("other") }
        }
        typealias VeryLongTypeAliasName<FirstLongParam, SecondLongParam> = Int
    })
    .unwrap();

    let rendered80 = render_kotlin(block.clone(), 80);
    assert!(
        rendered80.contains("items.forEach lit@{ if (it == 0) return@lit }\n"),
        "{rendered80}"
    );
    assert!(
        rendered80
            .contains("items.forEach lit@{\n    if (it == 0) return@lit\n    println(it)\n}\n"),
        "{rendered80}"
    );
    assert!(
        rendered80.contains("for (item: String in items) {\n    println(item)\n}\n"),
        "{rendered80}"
    );
    assert!(
        rendered80.contains("loop@ do {\n    step()\n} while (hasNext())\n"),
        "{rendered80}"
    );
    assert!(
        rendered80
            .contains("fun getEvens(items: List<Int>) = items.filter { it > 0 }.map { it * 2 }\n"),
        "{rendered80}"
    );
    assert!(
        rendered80.contains("fun makeAdder() = { x: Int -> x + 1 }\n"),
        "{rendered80}"
    );
    assert!(
        rendered80.contains("get() = items.filter { it > 0 }\n"),
        "{rendered80}"
    );
    assert!(
        rendered80.contains("val where: String = \"here\"\n"),
        "{rendered80}"
    );
    assert!(
        rendered80.contains("register(object : Listener {})\n"),
        "{rendered80}"
    );
    assert!(
        rendered80.contains("fun interface Predicate<T> : Base<T> {\n"),
        "{rendered80}"
    );
    assert!(
        rendered80.contains(
            "when (x) {\n    1 -> {\n        log(\"one\")\n    }\n    2 -> log(\"two\")\n    else -> {\n        log(\"other\")\n    }\n}\n"
        ),
        "{rendered80}"
    );

    let rendered60 = render_kotlin(block, 60);
    assert!(
        rendered60.contains(
            "typealias VeryLongTypeAliasName<\n    FirstLongParam,\n    SecondLongParam,\n> =\n    Int\n"
        ),
        "{rendered60}"
    );
}
