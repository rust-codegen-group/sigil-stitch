use sigil_stitch::code_block::CodeBlock;
use sigil_stitch::error::SigilStitchError;
use sigil_stitch::lang::scala::Scala;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::file_spec::FileSpec;
use sigil_stitch::spec::fun_spec::FunSpec;
use sigil_stitch::spec::modifiers::TypeKind;
use sigil_stitch::spec::parameter_spec::ParameterSpec;
use sigil_stitch::spec::property_spec::PropertySpec;
use sigil_stitch::spec::type_spec::TypeSpec;
use sigil_stitch::spec::where_spec::{
    GenericParamDomain, GenericParamSpec, KindExpr, TypeArgument,
};
use sigil_stitch::type_name::TypeName;

use super::golden;

#[test]
fn test_case_class() {
    let ts = TypeSpec::builder("User", TypeKind::Struct)
        .doc("A user case class.")
        .add_primary_constructor_param(
            ParameterSpec::new("name", TypeName::primitive("String")).unwrap(),
        )
        .add_primary_constructor_param(
            ParameterSpec::new("age", TypeName::primitive("Int")).unwrap(),
        )
        .add_primary_constructor_param(
            ParameterSpec::new("email", TypeName::primitive("String")).unwrap(),
        )
        .build()
        .unwrap();

    let file = FileSpec::builder_with("User.scala", Scala::new())
        .add_type(ts)
        .build()
        .unwrap();
    let output = file.render(80).unwrap();

    golden::assert_golden("scala/case_class.scala", &output);
}

#[test]
fn trailing_underscores_in_parameters_and_accessors() -> Result<(), SigilStitchError> {
    let int = TypeName::primitive("Int");
    let counter = TypeSpec::builder("Counter", TypeKind::Class)
        .add_primary_constructor_param(
            ParameterSpec::builder("count_", int.clone())
                .is_mutable_property()
                .build()?,
        )
        .add_property(
            PropertySpec::builder("current_", int.clone())
                .getter(CodeBlock::of("count_", ())?)
                .setter("value_", CodeBlock::of("count_ = value_", ())?)
                .build()?,
        )
        .add_method(
            FunSpec::builder("plus")
                .add_param(ParameterSpec::new("delta_", int.clone())?)
                .returns(vec![int])
                .body(CodeBlock::of("count_ + delta_", ())?)
                .build()?,
        )
        .build()?;
    let output = FileSpec::builder_with("Counter.scala", Scala::new())
        .add_type(counter)
        .build()?
        .render(80)?;
    assert!(
        output.contains("class Counter(var count_ : Int)"),
        "{output}"
    );
    assert!(output.contains("def current_ : Int ="), "{output}");
    assert!(
        output.contains("def current__=(value_ : Int): Unit"),
        "{output}"
    );
    assert!(output.contains("def plus(delta_ : Int): Int"), "{output}");
    Ok(())
}

#[test]
fn test_trait_with_type_param() {
    let tp = GenericParamSpec::single("T").unwrap();

    let ts = TypeSpec::builder("Repository", TypeKind::Trait)
        .add_generic_param(tp)
        .doc("Generic data repository.")
        .add_method(
            FunSpec::builder("findById")
                .returns(vec![TypeName::primitive("Option[T]")])
                .add_param(ParameterSpec::new("id", TypeName::primitive("String")).unwrap())
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("save")
                .add_param(ParameterSpec::new("entity", TypeName::primitive("T")).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let file = FileSpec::builder_with("Repository.scala", Scala::new())
        .add_type(ts)
        .build()
        .unwrap();
    let output = file.render(80).unwrap();

    golden::assert_golden("scala/trait_with_type_param.scala", &output);
}

#[test]
fn test_class_extends() {
    let base = TypeName::importable("com.example.base", "BaseService");
    let serial = TypeName::importable("com.example.serial", "Serializable");

    let body = CodeBlock::of("true", ()).unwrap();
    let ts = TypeSpec::builder("AdminService", TypeKind::Class)
        .extends(base)
        .implements(serial)
        .add_method(
            FunSpec::builder("isAdmin")
                .returns(vec![TypeName::primitive("Boolean")])
                .body(body)
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let file = FileSpec::builder_with("AdminService.scala", Scala::new())
        .add_type(ts)
        .build()
        .unwrap();
    let output = file.render(80).unwrap();

    golden::assert_golden("scala/class_extends.scala", &output);
}

#[test]
fn test_class_extends_multiple() {
    let ts = TypeSpec::builder("Worker", TypeKind::Class)
        .extends(TypeName::primitive("Actor"))
        .implements(TypeName::primitive("Logging"))
        .implements(TypeName::primitive("Serializable"))
        .build()
        .unwrap();

    let file = FileSpec::builder_with("Worker.scala", Scala::new())
        .add_type(ts)
        .build()
        .unwrap();
    let output = file.render(80).unwrap();

    golden::assert_golden("scala/class_extends_multiple.scala", &output);
}

#[test]
fn test_enum() {
    let ts = TypeSpec::builder("Color", TypeKind::Enum)
        .doc("Supported colors.")
        .add_variant(EnumVariantSpec::new("Red").unwrap())
        .add_variant(EnumVariantSpec::new("Green").unwrap())
        .add_variant(EnumVariantSpec::new("Blue").unwrap())
        .build()
        .unwrap();

    let file = FileSpec::builder_with("Color.scala", Scala::new())
        .add_type(ts)
        .build()
        .unwrap();
    let output = file.render(80).unwrap();

    assert!(output.contains("case Red"));
    assert!(!output.contains("\n  Red,"));
    golden::assert_golden("scala/enum.scala", &output);
}

#[test]
fn test_hkt_type_param() {
    let tp_f = GenericParamSpec::new(
        "F",
        GenericParamDomain::Single {
            kind: Some(KindExpr::Constructor {
                parameters: vec![KindExpr::Type],
                result: Box::new(KindExpr::Type),
            }),
        },
    )
    .unwrap();
    let tp_a = GenericParamSpec::single("A").unwrap();

    let body = CodeBlock::of("???", ()).unwrap();
    let fun = FunSpec::builder("traverse")
        .add_generic_param(tp_f)
        .add_generic_param(tp_a)
        .returns(vec![TypeName::primitive("F[List[A]]")])
        .add_param(ParameterSpec::new("list", TypeName::primitive("List[A]")).unwrap())
        .add_param(ParameterSpec::new("f", TypeName::primitive("A => F[A]")).unwrap())
        .body(body)
        .build()
        .unwrap();

    let file = FileSpec::builder_with("Traverse.scala", Scala::new())
        .add_function(fun)
        .build()
        .unwrap();
    let output = file.render(80).unwrap();

    golden::assert_golden("scala/hkt_type_param.scala", &output);
}

#[test]
fn test_bounded_type_param() {
    let tp = GenericParamSpec::single("T")
        .unwrap()
        .with_bound(TypeName::primitive("Comparable[T]"))
        .unwrap();

    let body = CodeBlock::of("if (a.compareTo(b) >= 0) a else b", ()).unwrap();
    let fun = FunSpec::builder("max")
        .add_generic_param(tp)
        .returns(vec![TypeName::primitive("T")])
        .add_param(ParameterSpec::new("a", TypeName::primitive("T")).unwrap())
        .add_param(ParameterSpec::new("b", TypeName::primitive("T")).unwrap())
        .body(body)
        .build()
        .unwrap();

    let file = FileSpec::builder_with("Max.scala", Scala::new())
        .add_function(fun)
        .build()
        .unwrap();
    let output = file.render(80).unwrap();

    golden::assert_golden("scala/bounded_type_param.scala", &output);
}

#[test]
fn test_abstract_class() {
    let desc_body = CodeBlock::of("getClass.getSimpleName", ()).unwrap();

    let ts = TypeSpec::builder("Shape", TypeKind::Class)
        .doc("Abstract shape.")
        .is_abstract()
        .add_method(
            FunSpec::builder("describe")
                .returns(vec![TypeName::primitive("String")])
                .body(desc_body)
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("area")
                .is_abstract()
                .returns(vec![TypeName::primitive("Double")])
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let file = FileSpec::builder_with("Shape.scala", Scala::new())
        .add_type(ts)
        .build()
        .unwrap();
    let output = file.render(80).unwrap();

    golden::assert_golden("scala/abstract_class.scala", &output);
}

#[test]
fn test_context_bound() {
    let body = CodeBlock::of("implicitly[Ordering[T]].compare(a, b)", ()).unwrap();
    let fun = FunSpec::builder("sortedPair")
        .add_generic_param(
            GenericParamSpec::single("T")
                .unwrap()
                .with_context_bound(TypeName::primitive("Ordering"))
                .unwrap(),
        )
        .add_param(ParameterSpec::new("a", TypeName::primitive("T")).unwrap())
        .add_param(ParameterSpec::new("b", TypeName::primitive("T")).unwrap())
        .returns(vec![TypeName::application(
            TypeName::primitive("Tuple2"),
            vec![
                TypeArgument::Single(TypeName::parameter("T")),
                TypeArgument::Single(TypeName::parameter("T")),
            ],
        )])
        .body(body)
        .build()
        .unwrap();

    let file = FileSpec::builder_with("sorted.scala", Scala::new())
        .add_function(fun)
        .build()
        .unwrap();
    let output = file.render(80).unwrap();

    golden::assert_golden("scala/context_bound.scala", &output);
}

#[test]
fn test_newtype() {
    let ts = TypeSpec::builder("Meters", TypeKind::Newtype)
        .extends(TypeName::primitive("Double"))
        .build()
        .unwrap();

    let file = FileSpec::builder_with("meters.scala", Scala::new())
        .add_type(ts)
        .build()
        .unwrap();
    let output = file.render(80).unwrap();

    golden::assert_golden("scala/newtype.scala", &output);
}

#[test]
fn test_multiple_context_bounds() {
    let body = CodeBlock::of("implicitly[Ordering[T]].compare(a, b)", ()).unwrap();
    let fun = FunSpec::builder("compare")
        .add_generic_param(
            GenericParamSpec::builder("T", GenericParamDomain::Single { kind: None })
                .with_context_bound(TypeName::primitive("Ordering"))
                .with_context_bound(TypeName::primitive("Numeric"))
                .build()
                .unwrap(),
        )
        .add_param(ParameterSpec::new("a", TypeName::primitive("T")).unwrap())
        .add_param(ParameterSpec::new("b", TypeName::primitive("T")).unwrap())
        .returns(vec![TypeName::primitive("Int")])
        .body(body)
        .build()
        .unwrap();

    let file = FileSpec::builder_with("compare.scala", Scala::new())
        .add_function(fun)
        .build()
        .unwrap();
    let output = file.render(80).unwrap();

    golden::assert_golden("scala/multiple_context_bounds.scala", &output);
}
