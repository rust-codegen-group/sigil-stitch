use sigil_stitch::lang::{
    java::Java, javascript::JavaScript, kotlin::Kotlin, python::Python, typescript::TypeScript,
};
use sigil_stitch::prelude::*;

fn pair(first: &str, second: &str, ty: &str) -> TypeSpec {
    TypeSpec::builder("Sample", TypeKind::Class)
        .add_field(FieldSpec::of(first, TypeName::primitive(ty)))
        .add_field(FieldSpec::of(second, TypeName::primitive(ty)))
        .build()
        .unwrap()
}

fn record(names: &[&str], ty: &str) -> ClosedSumSpec {
    let fields = names
        .iter()
        .map(|name| FieldSpec::of(name, TypeName::primitive(ty)))
        .collect();
    ClosedSumSpec::builder("Result")
        .add_case(ClosedSumCaseSpec::record("Data", fields).unwrap())
        .build()
        .unwrap()
}

#[test]
fn java_compares_emitted_identifiers_without_ignorable_characters() {
    let java = Java::new();
    for (a, b) in [
        ("ab", "a\u{200c}b"),
        ("a\u{200d}b", "a\u{ad}b"),
        ("class", "cl\u{200c}ass_"),
    ] {
        for (first, second) in [(a, b), (b, a)] {
            assert!(matches!(
                pair(first, second, "int").validate(&java),
                Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, .. } }) if field_name == second
            ));
            assert!(matches!(
                record(&[first, second], "int").validate(&java),
                Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField {
                    field_name, context: FieldContext::ClosedSumRecordPayload, ..
                } }) if field_name == second
            ));
        }
    }
    for name in ["cl\u{200c}ass", "n\u{ad}ull", "_\u{200d}"] {
        assert!(
            FieldSpec::of(name, TypeName::primitive("int"))
                .emit(&java, DeclarationContext::Member)
                .is_err()
        );
    }
    let get_class = "getCl\u{200c}ass";
    assert!(record(&[get_class], "int").validate(&java).is_err());
    pair(get_class, "va\u{200d}r", "int")
        .validate(&java)
        .unwrap();
    pair("é", "e\u{301}", "int").validate(&java).unwrap();
}

#[test]
fn python_mangles_private_fields_with_the_normalized_owner() {
    let python = Python::new();
    let class = |owner: &str, first: &str, second: &str| {
        TypeSpec::builder(owner, TypeKind::Class)
            .add_field(FieldSpec::of(first, TypeName::primitive("int")))
            .add_field(FieldSpec::of(second, TypeName::primitive("int")))
            .build()
            .unwrap()
            .validate(&python)
    };
    for owner in ["Sample", "_Sample", "__Ｓample"] {
        for (first, second) in [("__v", "_Sample__v"), ("_Sample__v", "_＿ｖ")] {
            assert!(
                matches!(
                    class(owner, first, second),
                    Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, reason, .. } })
                        if field_name == second && reason.contains("_Sample__v")
                ),
                "{owner}, {first}, {second}"
            );
        }
    }
    class("Other", "__v", "_Sample__v").unwrap();
    class("___", "__v", "___v").unwrap();
    class("Sample", "__v__", "_Sample__v__").unwrap();
    class("Sample", "_v", "_Sample_v").unwrap();
}

#[test]
fn kotlin_quotes_combining_marks_in_declarations_and_references() -> Result<(), SigilStitchError> {
    let kt = Kotlin::new();
    for name in ["a\u{301}", "a\u{200c}b", "a·b"] {
        let field = FieldSpec::of(name, TypeName::primitive("Int"))
            .emit(&kt, DeclarationContext::Member)?
            .render_standalone(&kt, 80)?;
        let read = CodeBlock::of("row.%N", NameArg(name.into()))?.render_standalone(&kt, 80)?;
        let quoted = sigil_quote!(Kotlin {row.$N(name)})?.render_standalone(&kt, 80)?;
        assert_eq!(field.trim(), format!("var `{name}`: Int"));
        assert_eq!(read, format!("row.`{name}`"));
        assert_eq!(quoted.trim(), read);
    }
    for name in ["é", "é1", "π", "名前"] {
        assert_eq!(kt.escape_reserved(name), name);
    }
    Ok(())
}

#[test]
fn kotlin_enum_properties_cannot_hide_name_or_ordinal() -> Result<(), SigilStitchError> {
    let kt = Kotlin::new();
    for name in ["name", "ordinal"] {
        let kind = TypeSpec::builder("Kind", TypeKind::Enum)
            .add_variant(EnumVariantSpec::new("Item")?)
            .add_field(FieldSpec::of(name, TypeName::primitive("Int")))
            .build()?;
        assert!(matches!(
            kind.validate(&kt),
            Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, .. } }) if field_name == name
        ));
        let kind = TypeSpec::builder("Kind", TypeKind::Enum)
            .add_variant(EnumVariantSpec::new("Item")?)
            .add_property(
                PropertySpec::builder(name, TypeName::primitive("Int"))
                    .getter(CodeBlock::of("return 1", ())?)
                    .build()?,
            )
            .build()?;
        assert!(matches!(
            kind.validate(&kt),
            Err(SigilStitchError::PropertyLowering { source: sigil_stitch::error::PropertyLoweringError::InvalidProperty { property_name, .. } }) if property_name == name
        ));
    }
    pair("name", "ordinal", "Int").validate(&kt)?;
    record(&["name", "ordinal"], "Int").validate(&kt)?;
    TypeSpec::builder("Kind", TypeKind::Enum)
        .add_variant(EnumVariantSpec::new("Item")?)
        .add_method(
            FunSpec::builder("take")
                .add_param(ParameterSpec::new("name", TypeName::primitive("Int"))?)
                .body(CodeBlock::of("println(name)", ())?)
                .build()?,
        )
        .build()?
        .validate(&kt)
}

#[test]
fn kotlin_default_accessors_compare_signatures_not_just_names() -> Result<(), SigilStitchError> {
    let kt = Kotlin::new();
    let int = || TypeName::primitive("Int");
    for (a, b, accessor) in [
        ("foo", "Foo", "getFoo"),
        ("Foo", "foo", "getFoo"),
        ("foo", "isFoo", "setFoo"),
    ] {
        assert!(
            matches!(
                pair(a, b, "Int").validate(&kt),
                Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, reason, .. } })
                    if field_name == b && reason.contains(accessor)
            ),
            "{a} and {b}"
        );
    }
    assert!(matches!(
        record(&["foo", "Foo"], "Int").validate(&kt),
        Err(SigilStitchError::FieldLowering {
            source: sigil_stitch::error::FieldLoweringError::InvalidField {
                context: FieldContext::ClosedSumRecordPayload,
                ..
            }
        })
    ));
    record(&["foo", "isFoo"], "Int").validate(&kt)?;
    for second in [
        FieldSpec::of("Foo", TypeName::primitive("String")),
        FieldSpec::builder("Foo", int())
            .visibility(Visibility::Private)
            .build()?,
        FieldSpec::builder("Foo", int())
            .visibility(Visibility::PublicCrate)
            .build()?,
        FieldSpec::builder("isFoo", int()).is_readonly().build()?,
        FieldSpec::builder("Foo", int())
            .annotate(AnnotationSpec::new("JvmField"))
            .build()?,
    ] {
        TypeSpec::builder("Sample", TypeKind::Class)
            .add_field(FieldSpec::of("foo", int()))
            .add_field(second)
            .build()?
            .validate(&kt)?;
    }
    pair("é", "É", "Int").validate(&kt)?;
    pair("isFoo", "IsFoo", "Int").validate(&kt)?;
    // The two inferred return types differ; the adapter cannot determine
    // JVM descriptors by comparing the two empty type annotations.
    let inferred = |name: &str, expression: &str| -> Result<_, SigilStitchError> {
        FieldSpec::builder(name, TypeName::primitive(""))
            .initializer(CodeBlock::of("%L", expression.to_owned())?)
            .build()
    };
    TypeSpec::builder("Inferred", TypeKind::Class)
        .add_field(inferred("foo", "1")?)
        .add_field(inferred("Foo", "2L")?)
        .build()?
        .validate(&kt)?;
    Ok(())
}

#[test]
fn kotlin_constructor_and_computed_properties_contribute_accessors() -> Result<(), SigilStitchError>
{
    let kt = Kotlin::new();
    let int = || TypeName::primitive("Int");
    let class = || TypeSpec::builder("Sample", TypeKind::Class);
    let property = || ParameterSpec::builder("Foo", int()).is_property().build();
    let computed = || -> Result<_, SigilStitchError> {
        PropertySpec::builder("foo", int())
            .getter(CodeBlock::of("return 1", ())?)
            .build()
    };
    for row in [
        class()
            .add_primary_constructor_param(property()?)
            .add_field(FieldSpec::of("foo", int()))
            .build()?,
        class()
            .add_primary_constructor_param(property()?)
            .add_property(computed()?)
            .build()?,
        class()
            .add_field(FieldSpec::of("Foo", int()))
            .add_property(computed()?)
            .build()?,
        class()
            .add_primary_constructor_param(property()?)
            .add_primary_constructor_param(
                ParameterSpec::builder("foo", int()).is_property().build()?,
            )
            .build()?,
    ] {
        assert!(matches!(
            row.validate(&kt),
            Err(SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::InvalidTypeDeclaration { reason, .. } }) if reason.contains("getFoo")
        ));
    }
    class()
        .add_primary_constructor_param(ParameterSpec::new("Foo", int())?)
        .add_property(computed()?)
        .build()?
        .validate(&kt)?;
    class()
        .add_primary_constructor_param(
            ParameterSpec::builder("Foo", int())
                .is_property()
                .storage_visibility(Visibility::Private)
                .build()?,
        )
        .add_property(computed()?)
        .build()?
        .validate(&kt)
}

#[test]
fn kotlin_constructor_properties_but_not_plain_parameters_own_names() -> Result<(), SigilStitchError>
{
    let kt = Kotlin::new();
    let class = || TypeSpec::builder("Row", TypeKind::Class);
    let param = || ParameterSpec::builder("value", TypeName::primitive("Int"));
    let field = FieldSpec::builder("value", TypeName::primitive("String"))
        .visibility(Visibility::Private)
        .initializer(CodeBlock::of("value.toString()", ())?)
        .build()?;
    class()
        .add_primary_constructor_param(param().build()?)
        .add_field(field.clone())
        .build()?
        .validate(&kt)?;
    for row in [
        class()
            .add_primary_constructor_param(param().is_property().build()?)
            .add_field(field)
            .build()?,
        class()
            .add_primary_constructor_param(param().is_mutable_property().build()?)
            .add_property(
                PropertySpec::builder("value", TypeName::primitive("Int"))
                    .getter(CodeBlock::of("return 1", ())?)
                    .build()?,
            )
            .build()?,
    ] {
        assert!(matches!(
            row.validate(&kt),
            Err(SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::InvalidTypeDeclaration { reason, .. } }) if reason.contains("value")
        ));
    }
    Ok(())
}

#[test]
fn ecmascript_fields_reject_equivalent_property_keys() {
    for (lang, ty) in [
        (&JavaScript::new() as &dyn CodeLang, ""),
        (&TypeScript::new() as &dyn CodeLang, "number"),
    ] {
        for (first, second) in [
            ("x", "\"x\""),
            ("'x'", r#""\x78""#),
            (r#""\u0078""#, r#""\u{00000078}""#),
            ("'😀'", r#""\uD83D\uDE00""#),
            ("'😀'", r#""\u{1f600}""#),
        ] {
            let row = pair(first, second, ty);
            assert!(
                matches!(
                    row.validate(lang),
                    Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, reason, .. } })
                        if field_name == second && reason.contains("same property key")
                ),
                ".{}: {first}, {second}",
                lang.file_extension()
            );
        }
        for (first, second) in [
            (r#""\uD800""#, r#""\uD801""#),
            (r#""\uD800""#, "'�'"),
            ("x", "#x"),
            ("'#x'", "#x"),
        ] {
            pair(first, second, ty).validate(lang).unwrap();
        }
        for bad in [r#""\u{110000}""#, r#""\x+1""#, r#""\u+123""#] {
            let field = FieldSpec::of(bad, TypeName::primitive(ty));
            assert!(matches!(
                field.emit(lang, DeclarationContext::Member),
                Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, .. } }) if field_name == bad
            ));
        }
    }
}

#[test]
fn ecmascript_distinguishes_public_scopes_but_shares_private_names() -> Result<(), SigilStitchError>
{
    for (lang, ty) in [
        (&JavaScript::new() as &dyn CodeLang, ""),
        (&TypeScript::new() as &dyn CodeLang, "number"),
    ] {
        let class = || TypeSpec::builder("Sample", TypeKind::Class);
        let field = |name: &str| FieldSpec::builder(name, TypeName::primitive(ty));
        class()
            .add_field(field("x").build()?)
            .add_field(field("'x'").is_static().build()?)
            .build()?
            .validate(lang)?;
        let repeated = class()
            .add_field(field("x").is_static().build()?)
            .add_field(field("'x'").is_static().build()?)
            .build()?;
        assert!(matches!(
            repeated.validate(lang),
            Err(SigilStitchError::FieldLowering {
                source: sigil_stitch::error::FieldLoweringError::InvalidField { .. }
            })
        ));
        let getter = |name: &str| -> Result<_, SigilStitchError> {
            PropertySpec::builder(name, TypeName::primitive(ty))
                .is_static()
                .getter(CodeBlock::of("return 1", ())?)
                .build()
        };
        class()
            .add_field(field("'#x'").build()?)
            .add_property(getter("#x")?)
            .build()?
            .validate(lang)?;
        let repeated = class()
            .add_field(field("#x").build()?)
            .add_property(getter("#x")?)
            .build()?;
        assert!(
            matches!(
                repeated.validate(lang),
                Err(SigilStitchError::TypeDeclaration {
                    source: sigil_stitch::error::TypeDeclarationError::TypeMemberNameCollision { .. }
                })
            ),
            ".{}",
            lang.file_extension()
        );
    }
    // A JavaScript public field may shadow a prototype getter.
    TypeSpec::builder("Shadow", TypeKind::Class)
        .add_field(FieldSpec::of("x", TypeName::primitive("")))
        .add_property(
            PropertySpec::builder("'x'", TypeName::primitive(""))
                .getter(CodeBlock::of("return 1", ())?)
                .build()?,
        )
        .build()?
        .validate(&JavaScript::new())
}

#[test]
fn ecmascript_continuations_do_not_capture_indentation() -> Result<(), SigilStitchError> {
    for (lang, ty) in [
        (&JavaScript::new() as &dyn CodeLang, ""),
        (&TypeScript::new() as &dyn CodeLang, "number"),
    ] {
        // This spelling hook must not turn invalid input into a valid name.
        for invalid in ["x\\\ny", "'x\\\ny\\", "'x\\0\\\n"] {
            assert_eq!(lang.escape_field_name(invalid), invalid);
            assert!(
                FieldSpec::of(invalid, TypeName::primitive(ty))
                    .emit(lang, DeclarationContext::Member)
                    .is_err()
            );
        }
        for (source, flat) in [
            ("'a\\\nb'", "'ab'"),
            ("'a\\\\\\\r\nb'", r"'a\\b'"),
            ("'a\\0\\\n1'", r"'a\x001'"),
        ] {
            assert!(pair(source, flat, ty).validate(lang).is_err());
            let row = pair(source, "'a  b'", ty).emit(lang)?[0].render_standalone(lang, 80)?;
            assert!(row.contains(flat), "{row}");
            let property = PropertySpec::builder(source, TypeName::primitive(ty))
                .getter(CodeBlock::of("return 1", ())?)
                .setter("value", CodeBlock::of("log(value)", ())?)
                .build()?;
            let row = TypeSpec::builder("Example", TypeKind::Class)
                .add_property(property)
                .build()?
                .emit(lang)?[0]
                .render_standalone(lang, 80)?;
            assert_eq!(row.matches(flat).count(), 2, "{row}");
        }
    }
    Ok(())
}

#[test]
fn typescript_does_not_allow_bigint_property_literals() -> Result<(), SigilStitchError> {
    let ts = TypeScript::new();
    for name in ["1n", "0x10n"] {
        let field = FieldSpec::of(name, TypeName::primitive("number"));
        assert!(matches!(
            field.emit(&ts, DeclarationContext::Member),
            Err(SigilStitchError::FieldLowering {
                source: sigil_stitch::error::FieldLoweringError::InvalidField { .. }
            })
        ));
        let property = PropertySpec::builder(name, TypeName::primitive("number"))
            .getter(CodeBlock::of("return 1", ())?)
            .build()?;
        assert!(matches!(
            property.emit(&ts, DeclarationContext::Member),
            Err(SigilStitchError::PropertyLowering {
                source: sigil_stitch::error::PropertyLoweringError::InvalidProperty { .. }
            })
        ));
    }
    pair("'1n'", "n", "number").validate(&ts)?;
    let file = FileSpec::builder_with("invalid.ts", ts)
        .add_type(pair("1n", "'1'", "number"))
        .add_type(
            TypeSpec::builder("Other", TypeKind::Class)
                .add_field(FieldSpec::of("2n", TypeName::primitive("number")))
                .add_property(
                    PropertySpec::builder("'2'", TypeName::primitive("number"))
                        .getter(CodeBlock::of("return 1", ())?)
                        .build()?,
                )
                .build()?,
        )
        .build()?;
    let SigilStitchError::FileSpecValidation { errors, .. } = file.validate().unwrap_err() else {
        panic!("expected field validation errors")
    };
    assert!(
        matches!(errors.as_slice(), [
        SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name: first, .. } },
        SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name: second, .. } }
    ] if first == "1n" && second == "2n"),
        "{errors:#?}"
    );
    pair("1n", "'1n'", "").validate(&JavaScript::new())
}

#[test]
fn ecmascript_numeric_keys_compare_by_value_without_rewriting_source() {
    for (lang, ty) in [
        (&JavaScript::new() as &dyn CodeLang, ""),
        (&TypeScript::new() as &dyn CodeLang, "number"),
    ] {
        for (number, key) in [
            ("0xF_F", "'255'"),
            ("0b101", "0o5"),
            ("1_000", "1e3"),
            (".5", "'0.5'"),
            ("1e-7", "'1e-7'"),
            ("1e21", "'1e+21'"),
            ("1e400", "Infinity"),
            ("9007199254740993", "'9007199254740992'"),
            ("123145302310912.125", "'123145302310912.12'"),
            ("1e-6", "'0.000001'"),
            ("1e20", "'100000000000000000000'"),
            ("0x20000000000001", "'9007199254740992'"),
        ] {
            assert!(
                matches!(
                    pair(number, key, ty).validate(lang),
                    Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, .. } }) if field_name == key
                ),
                "{number} and {key}"
            );
        }
        for name in ["00e0", "00.1"] {
            assert!(
                FieldSpec::of(name, TypeName::primitive(ty))
                    .emit(lang, DeclarationContext::Member)
                    .is_err()
            );
        }
        pair("1.0", "'1.0'", ty).validate(lang).unwrap();
        pair("0x1", "'0x1'", ty).validate(lang).unwrap();
        pair("123145302310912.125", "'123145302310912.13'", ty)
            .validate(lang)
            .unwrap();
        for (radix, digits) in [("0x", 257), ("0o", 343), ("0b", 1025)] {
            let huge = format!("{radix}{}", "1".repeat(digits));
            assert!(pair(&huge, "'Infinity'", ty).validate(lang).is_err());
            let small = format!("{radix}{}1", "0".repeat(digits));
            assert!(pair(&small, "'1'", ty).validate(lang).is_err());
        }
    }
    let js = JavaScript::new();
    assert!(pair("0x10n", "'16'", "").validate(&js).is_err());
    assert!(
        pair(
            "0xffffffffffffffffffffffffffffffffn",
            "'340282366920938463463374607431768211455'",
            ""
        )
        .validate(&js)
        .is_err()
    );
    pair("9007199254740993n", "9007199254740993", "")
        .validate(&js)
        .unwrap();
}
