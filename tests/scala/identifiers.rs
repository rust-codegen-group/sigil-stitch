use sigil_stitch::lang::scala::Scala;
use sigil_stitch::prelude::*;

fn int() -> TypeName {
    TypeName::primitive("Int")
}

#[test]
fn macro_is_quoted_in_declarations_and_references() -> Result<(), SigilStitchError> {
    let row = TypeSpec::builder("Row", TypeKind::Class)
        .add_field(
            FieldSpec::builder("macro", int())
                .initializer(CodeBlock::of("1", ())?)
                .build()?,
        )
        .add_field(
            FieldSpec::builder("macro_", int())
                .initializer(CodeBlock::of("2", ())?)
                .build()?,
        )
        .build()?;
    let kind = TypeSpec::builder("Kind", TypeKind::Enum)
        .add_variant(EnumVariantSpec::new("macro")?)
        .build()?;
    let read =
        sigil_quote!(Scala { def total(row: Row): Int = row.$N("macro") + row.$N("macro_") })?;
    let output = FileSpec::builder_with("Row.scala", Scala::new())
        .add_type(row)
        .add_type(kind)
        .add_code(read)
        .build()?
        .render(80)?;
    assert!(output.contains("var `macro`: Int = 1"), "{output}");
    assert!(output.contains("var macro_ : Int = 2"), "{output}");
    assert!(output.contains("case `macro`"), "{output}");
    assert!(output.contains("row.`macro` + row.macro_"), "{output}");
    Ok(())
}

#[test]
fn using_is_special_only_at_the_start_of_a_parameter_clause() -> Result<(), SigilStitchError> {
    let fields = |a, b| vec![FieldSpec::of(a, int()), FieldSpec::of(b, int())];
    let result = ClosedSumSpec::builder("Result")
        .add_case(ClosedSumCaseSpec::record(
            "First",
            fields("using", "macro"),
        )?)
        .add_case(ClosedSumCaseSpec::record("Last", fields("macro", "using"))?)
        .build()?;
    let row = TypeSpec::builder("Row", TypeKind::Class)
        .add_primary_constructor_param(
            ParameterSpec::builder("using", int())
                .is_property()
                .build()?,
        )
        .add_method(
            FunSpec::builder("this")
                .body(CodeBlock::of("this(0)", ())?)
                .build()?,
        )
        .add_method(
            FunSpec::builder("macro")
                .add_param(ParameterSpec::new("using", int())?)
                .body(CodeBlock::of(
                    "this.%N + %N",
                    (NameArg("using".into()), NameArg("using".into())),
                )?)
                .build()?,
        )
        .add_method(
            FunSpec::builder("last")
                .add_param(ParameterSpec::new("n", int())?)
                .add_param(ParameterSpec::new("using", int())?)
                .body(CodeBlock::of("n + using", ())?)
                .build()?,
        )
        .build()?;
    let output = FileSpec::builder_with("Row.scala", Scala::new())
        .add_closed_sum(result)
        .add_type(row)
        .build()?
        .render(80)?;
    assert!(
        output.contains("case First(`using`: Int, `macro`: Int)"),
        "{output}"
    );
    assert!(
        output.contains("case Last(`macro`: Int, using: Int)"),
        "{output}"
    );
    assert!(output.contains("class Row(val using: Int)"), "{output}");
    assert!(output.contains("def this()"), "{output}");
    assert!(output.contains("def `macro`(`using`: Int)"), "{output}");
    assert!(output.contains("this.using + using"), "{output}");
    assert!(output.contains("def last(n: Int, using: Int)"), "{output}");
    Ok(())
}

#[test]
fn keyword_properties_have_a_single_setter_identifier() -> Result<(), SigilStitchError> {
    let cell = TypeSpec::builder("Cell", TypeKind::Class)
        .add_primary_constructor_param(ParameterSpec::new("using", int())?)
        .add_field(
            FieldSpec::builder("stored", int())
                .initializer(CodeBlock::of("using", ())?)
                .build()?,
        )
        .add_property(
            PropertySpec::builder("macro", int())
                .getter(CodeBlock::of("stored", ())?)
                .setter("using", CodeBlock::of("stored = using", ())?)
                .build()?,
        )
        .build()?;
    let output = FileSpec::builder_with("Cell.scala", Scala::new())
        .add_type(cell)
        .build()?
        .render(80)?;
    assert!(output.contains("class Cell(`using`: Int)"), "{output}");
    assert!(output.contains("def `macro`: Int"), "{output}");
    assert!(
        output.contains("def macro_=(`using`: Int): Unit"),
        "{output}"
    );
    Ok(())
}

#[test]
fn inherited_nullary_methods_conflict_with_field_getters() -> Result<(), SigilStitchError> {
    let scala = Scala::new();
    for name in [
        "clone",
        "finalize",
        "hashCode",
        "notify",
        "notifyAll",
        "toString",
        "wait",
    ] {
        let field = FieldSpec::of(name, int());
        assert!(
            matches!(field.emit(&scala, DeclarationContext::Member),
            Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, .. } }) if field_name == name),
            "{name}"
        );
        let result = ClosedSumSpec::builder("Result")
            .add_case(ClosedSumCaseSpec::record("Ok", vec![field])?)
            .build()?;
        assert!(
            matches!(result.validate(&scala),
            Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, context: FieldContext::ClosedSumRecordPayload, .. } }) if field_name == name),
            "{name}"
        );
    }
    for name in ["getClass", "equals", "wait_", "hashcode"] {
        FieldSpec::of(name, int()).emit(&scala, DeclarationContext::Member)?;
    }
    Ok(())
}

#[test]
fn only_parameters_and_properties_that_create_getters_conflict() -> Result<(), SigilStitchError> {
    let scala = Scala::new();
    let plain = ParameterSpec::new("wait", int())?;
    let row = TypeSpec::builder("Row", TypeKind::Class)
        .add_primary_constructor_param(plain.clone())
        .add_property(
            PropertySpec::builder("notify", int())
                .setter("value", CodeBlock::of("()", ())?)
                .build()?,
        )
        .add_method(
            FunSpec::builder("wait")
                .add_param(plain.clone())
                .body(CodeBlock::of("wait", ())?)
                .build()?,
        )
        .build()?;
    row.emit(&scala)?;
    for (kind, parameter) in [
        (TypeKind::Struct, plain),
        (
            TypeKind::Class,
            ParameterSpec::builder("wait", int())
                .is_property()
                .build()?,
        ),
        (
            TypeKind::Class,
            ParameterSpec::builder("wait", int())
                .is_mutable_property()
                .build()?,
        ),
    ] {
        let ty = TypeSpec::builder("Row", kind)
            .add_primary_constructor_param(parameter)
            .build()?;
        assert!(
            matches!(ty.emit(&scala), Err(SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::InvalidTypeDeclaration { reason, .. } }) if reason.contains("wait"))
        );
    }
    let getter = PropertySpec::builder("notify", int())
        .getter(CodeBlock::of("1", ())?)
        .build()?;
    assert!(
        matches!(getter.emit(&scala, DeclarationContext::Member), Err(SigilStitchError::PropertyLowering { source: sigil_stitch::error::PropertyLoweringError::InvalidProperty { property_name, .. } }) if property_name == "notify")
    );
    Ok(())
}

#[test]
fn constructor_parameters_cannot_be_redeclared_as_members() -> Result<(), SigilStitchError> {
    let scala = Scala::new();
    let row = || -> Result<_, SigilStitchError> {
        Ok(TypeSpec::builder("Row", TypeKind::Class)
            .add_primary_constructor_param(ParameterSpec::new("using", int())?))
    };
    let getter = PropertySpec::builder("using", int())
        .getter(CodeBlock::of("1", ())?)
        .build()?;
    let method = FunSpec::builder("using")
        .body(CodeBlock::of("1", ())?)
        .build()?;
    for ty in [
        row()?.add_field(FieldSpec::of("using", int())).build()?,
        row()?.add_property(getter).build()?,
        row()?.add_method(method).build()?,
    ] {
        assert!(
            matches!(ty.emit(&scala), Err(SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::InvalidTypeDeclaration { reason, .. } }) if reason.contains("using"))
        );
    }
    Ok(())
}

#[test]
fn a_constructor_var_reserves_only_its_own_setter_signature() -> Result<(), SigilStitchError> {
    let cell = |ty| -> Result<_, SigilStitchError> {
        TypeSpec::builder("Cell", TypeKind::Class)
            .add_primary_constructor_param(
                ParameterSpec::builder("value", int())
                    .is_mutable_property()
                    .build()?,
            )
            .add_property(
                PropertySpec::builder("value", ty)
                    .setter("v", CodeBlock::of("()", ())?)
                    .build()?,
            )
            .build()
    };
    assert!(
        matches!(cell(int())?.emit(&Scala::new()), Err(SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::InvalidTypeDeclaration { reason, .. } }) if reason.contains("value"))
    );
    cell(TypeName::primitive("String"))?.emit(&Scala::new())?;
    Ok(())
}

#[test]
fn product_and_enum_members_depend_on_the_owner() -> Result<(), SigilStitchError> {
    let scala = Scala::new();
    for name in [
        "productPrefix",
        "productIterator",
        "productElementNames",
        "ordinal",
    ] {
        let field = FieldSpec::of(name, int());
        TypeSpec::builder("Plain", TypeKind::Class)
            .add_field(field.clone())
            .build()?
            .emit(&scala)?;
        let product = TypeSpec::builder("Pair", TypeKind::Struct)
            .add_primary_constructor_param(ParameterSpec::new(name, int())?)
            .build()?;
        if name == "ordinal" {
            product.emit(&scala)?;
        } else {
            assert!(
                matches!(
                    product.emit(&scala),
                    Err(SigilStitchError::TypeDeclaration {
                        source: sigil_stitch::error::TypeDeclarationError::InvalidTypeDeclaration { .. }
                    })
                ),
                "{name}"
            );
        }
        let result = ClosedSumSpec::builder("Result")
            .add_case(ClosedSumCaseSpec::record("Ok", vec![field])?)
            .build()?;
        assert!(
            matches!(result.validate(&scala), Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, .. } }) if field_name == name),
            "{name}"
        );
        let kind = TypeSpec::builder("Kind", TypeKind::Enum)
            .add_variant(EnumVariantSpec::new("Item")?)
            .add_property(
                PropertySpec::builder(name, int())
                    .getter(CodeBlock::of("1", ())?)
                    .build()?,
            )
            .build()?;
        assert!(
            matches!(kind.emit(&scala), Err(SigilStitchError::PropertyLowering { source: sigil_stitch::error::PropertyLoweringError::InvalidProperty { property_name, .. } }) if property_name == name),
            "{name}"
        );
    }
    Ok(())
}
