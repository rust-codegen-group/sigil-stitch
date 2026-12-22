use sigil_stitch::lang::{c::C, cpp::Cpp, csharp::CSharp, dart::Dart, ocaml::OCaml};
use sigil_stitch::prelude::*;

fn field(name: &str) -> FieldSpec {
    FieldSpec::of(name, TypeName::primitive("int"))
}

#[test]
fn c_and_cpp_builtins_are_references_not_field_names() -> Result<(), SigilStitchError> {
    let common = [
        "__FILE__",
        "__LINE__",
        "__DATE__",
        "__TIME__",
        "__STDC_HOSTED__",
        "__STDC__",
        "__FILE_NAME__",
        "__BASE_FILE__",
        "__INCLUDE_LEVEL__",
        "__COUNTER__",
        "__TIMESTAMP__",
        "__func__",
        "__FUNCTION__",
        "__PRETTY_FUNCTION__",
        "_Pragma",
        "_BitInt",
        "_Decimal32",
        "_Decimal64",
        "_Decimal128",
    ];
    for (lang, extra) in [
        (&C::new() as &dyn CodeLang, &["__STDC_VERSION__"][..]),
        (
            &Cpp::new(),
            &[
                "__cplusplus",
                "_Alignas",
                "_Alignof",
                "_Atomic",
                "_Complex",
                "_Generic",
                "_Imaginary",
                "_Noreturn",
                "_Static_assert",
                "_Thread_local",
            ][..],
        ),
    ] {
        for name in common.into_iter().chain(extra.iter().copied()) {
            let owner = TypeSpec::builder("Record", TypeKind::Struct)
                .add_field(field(name))
                .build()?;
            assert!(
                matches!(owner.validate(lang), Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, .. } }) if field_name == name),
                "{name}"
            );
            assert_eq!(
                CodeBlock::of("%N", NameArg(name.into()))?.render_standalone(lang, 80)?,
                name
            );
        }
        for name in ["file_name", "_A", "__FILE___"] {
            field(name).emit(lang, DeclarationContext::Member)?;
        }
    }
    field("_Alignas").emit(&C::new(), DeclarationContext::Member)?;
    field("_Bool").emit(&Cpp::new(), DeclarationContext::Member)?;
    Ok(())
}

#[test]
fn ocaml_effect_labels_match_record_reads() -> Result<(), SigilStitchError> {
    let ml = OCaml::new();
    let sum = ClosedSumSpec::builder("outcome")
        .add_case(ClosedSumCaseSpec::record("Ok", vec![field("effect")])?)
        .build()?;
    let output = FileSpec::builder_with("outcome.ml", ml.clone())
        .add_closed_sum(sum)
        .build()?
        .render(80)?;
    assert!(output.contains("effect_ : int"), "{output}");
    let read = sigil_quote!(OCaml { record.$N("effect") })?;
    assert_eq!(read.render_standalone(&ml, 80)?.trim(), "record.effect_");
    let record = TypeSpec::builder("pair", TypeKind::Struct)
        .add_field(field("effect"))
        .add_field(field("effect_"))
        .build()?;
    assert!(
        matches!(record.validate(&ml), Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, .. } }) if field_name == "effect_")
    );
    Ok(())
}

#[test]
fn ocaml_record_labels_follow_the_lexer_alphabet() -> Result<(), SigilStitchError> {
    let ml = OCaml::new();
    for name in ["é", "e\u{301}", "š", "ž", "œ", "ß", "_ŽŒŸẞ", "row2'"] {
        let label = field(name)
            .emit(&ml, DeclarationContext::Member)?
            .render_standalone(&ml, 80)?;
        assert_eq!(label.trim(), format!("{name} : int;"));
    }
    for name in ["π", "xπ", "a\u{304}", "xK", "x١", "É", "x\u{200c}"] {
        assert!(
            matches!(field(name).emit(&ml, DeclarationContext::Member), Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, .. } }) if field_name == name),
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn ocaml_canonical_label_spellings_cannot_coexist() -> Result<(), SigilStitchError> {
    let sum = ClosedSumSpec::builder("outcome")
        .add_case(ClosedSumCaseSpec::record(
            "Ok",
            vec![field("é"), field("e\u{301}")],
        )?)
        .build()?;
    assert!(
        matches!(sum.validate(&OCaml::new()), Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, context: FieldContext::ClosedSumRecordPayload, .. } }) if field_name == "e\u{301}")
    );
    Ok(())
}

#[test]
fn csharp_intrinsics_use_verbatim_field_names_and_references() -> Result<(), SigilStitchError> {
    let cs = CSharp::new();
    for name in ["__arglist", "__makeref", "__reftype", "__refvalue"] {
        let declaration = field(name)
            .emit(&cs, DeclarationContext::Member)?
            .render_standalone(&cs, 80)?;
        assert_eq!(declaration.trim(), format!("int @{name};"));
        let read = sigil_quote!(CSharp { row.$N(name) })?;
        assert_eq!(
            read.render_standalone(&cs, 80)?.trim(),
            format!("row.@{name}")
        );
    }
    assert_eq!(cs.escape_field_name("__ordinary"), "__ordinary");
    Ok(())
}

#[test]
fn csharp_ignores_format_characters_only_when_comparing_names() -> Result<(), SigilStitchError> {
    let cs = CSharp::new();
    for (first, second) in [
        ("ab", "a\u{200c}b"),
        ("cl\u{200d}ass", "class"),
        ("__arglist", "__arg\u{200c}list"),
    ] {
        let pair = TypeSpec::builder("Pair", TypeKind::Struct)
            .add_field(field(first))
            .add_field(field(second))
            .build()?;
        assert!(
            matches!(pair.validate(&cs), Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, .. } }) if field_name == second),
            "{second:?}"
        );
    }
    let single = field("cl\u{200c}ass")
        .emit(&cs, DeclarationContext::Member)?
        .render_standalone(&cs, 80)?;
    assert_eq!(single.trim(), "int cl\u{200c}ass;");
    TypeSpec::builder("Distinct", TypeKind::Class)
        .add_field(field("ab"))
        .add_field(field("Ab"))
        .add_field(field("é"))
        .add_field(field("e\u{301}"))
        .build()?
        .validate(&cs)?;
    Ok(())
}

#[test]
fn csharp_fields_cannot_redeclare_their_owner_or_type_parameters() -> Result<(), SigilStitchError> {
    let cs = CSharp::new();
    for kind in [TypeKind::Class, TypeKind::Struct] {
        for name in ["Owner", "Ow\u{200c}ner", "T", "T\u{200d}"] {
            field(name).emit(&cs, DeclarationContext::Member)?;
            let owner = TypeSpec::builder("Owner", kind)
                .add_generic_param(GenericParamSpec::single("T")?)
                .add_field(field(name))
                .build()?;
            assert!(
                matches!(owner.validate(&cs), Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, context: FieldContext::TypeMember(actual), .. } }) if actual == kind && field_name == name),
                "{kind:?} {name:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn file_validation_reports_each_type_parameter_collision() -> Result<(), SigilStitchError> {
    let ty = TypeSpec::builder("Owner", TypeKind::Class)
        .add_generic_param(GenericParamSpec::single("T")?)
        .add_generic_param(GenericParamSpec::single("U")?)
        .add_field(field("U"))
        .add_field(field("T"))
        .build()?;
    for file in [
        FileSpec::builder_with("Owner.cs", CSharp::new()),
        FileSpec::builder_with("owner.dart", Dart::new()),
    ] {
        let result = file.add_type(ty.clone()).build()?.validate();
        let Err(SigilStitchError::FileSpecValidation { errors, .. }) = result else {
            panic!("{result:?}")
        };
        assert!(
            matches!(errors.as_slice(), [SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name: first, .. } }, SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name: second, .. } }] if first == "U" && second == "T"),
            "{errors:?}"
        );
    }
    Ok(())
}

#[test]
fn csharp_field_method_collisions_use_semantic_names() -> Result<(), SigilStitchError> {
    let ty = TypeSpec::builder("Owner", TypeKind::Class)
        .add_field(field("a\u{200c}b"))
        .add_method(
            FunSpec::builder("@ab")
                .returns(vec![])
                .body(CodeBlock::of("return;", ())?)
                .build()?,
        )
        .build()?;
    let result = FileSpec::builder_with("Owner.cs", CSharp::new())
        .add_type(ty)
        .build()?
        .render(80);
    let Err(SigilStitchError::FileSpecValidation { errors, .. }) = result else {
        panic!("{result:?}")
    };
    assert!(
        matches!(errors.as_slice(), [SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::TypeMemberNameCollision { member_name, .. } }] if member_name == "ab"),
        "{errors:?}"
    );
    Ok(())
}

#[test]
fn csharp_field_letters_must_fit_one_utf16_code_unit() -> Result<(), SigilStitchError> {
    let cs = CSharp::new();
    for name in ["Δ", "表", "Ⅲ", "a\u{200c}b"] {
        field(name).emit(&cs, DeclarationContext::Member)?;
    }
    for name in ["𐐀", "a𠀀", "x\u{e0001}"] {
        assert!(
            matches!(field(name).emit(&cs, DeclarationContext::Member), Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, .. } }) if field_name == name),
            "{name:?}"
        );
    }
    Ok(())
}

#[test]
fn constructors_are_not_explicit_methods_in_field_diagnostics() -> Result<(), SigilStitchError> {
    let ty = TypeSpec::builder("Owner", TypeKind::Class)
        .add_field(field("Owner"))
        .add_method(
            FunSpec::builder("Owner")
                .is_constructor()
                .body(CodeBlock::of("", ())?)
                .build()?,
        )
        .build()?;
    let result = FileSpec::builder_with("Owner.cs", CSharp::new())
        .add_type(ty)
        .build()?
        .render(80);
    let Err(SigilStitchError::FileSpecValidation { errors, .. }) = result else {
        panic!("{result:?}")
    };
    assert!(
        matches!(errors.as_slice(), [SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, .. } }] if field_name == "Owner"),
        "{errors:?}"
    );
    Ok(())
}

#[test]
fn dart_field_method_collisions_use_escaped_field_names() -> Result<(), SigilStitchError> {
    let ty = TypeSpec::builder("Owner", TypeKind::Class)
        .add_field(field("class"))
        .add_method(
            FunSpec::builder("class_")
                .is_static()
                .returns(vec![])
                .body(CodeBlock::of("return;", ())?)
                .build()?,
        )
        .build()?;
    assert!(
        matches!(ty.validate(&Dart::new()), Err(SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::TypeMemberNameCollision { member_name, .. } }) if member_name == "class_")
    );
    Ok(())
}

#[test]
fn dart_fields_and_owners_use_ascii_identifiers() -> Result<(), SigilStitchError> {
    let dart = Dart::new();
    for name in ["é", "xπ", "e\u{301}", "i١"] {
        assert!(
            matches!(field(name).emit(&dart, DeclarationContext::Member), Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, .. } }) if field_name == name)
        );
        let class = TypeSpec::builder(name, TypeKind::Class)
            .add_field(field("x"))
            .build()?;
        assert!(matches!(
            class.validate(&dart),
            Err(SigilStitchError::TypeDeclaration {
                source: sigil_stitch::error::TypeDeclarationError::InvalidTypeDeclaration { .. }
            })
        ));
    }
    for name in ["$", "_", "$0", "name_1$", "class"] {
        field(name).emit(&dart, DeclarationContext::Member)?;
    }
    Ok(())
}

#[test]
fn dart_uses_the_emitted_class_name_for_member_checks() -> Result<(), SigilStitchError> {
    let dart = Dart::new();
    for (owner, name) in [("Owner", "Owner"), ("class_", "class")] {
        let ty = TypeSpec::builder(owner, TypeKind::Class)
            .add_field(field(name))
            .build()?;
        assert!(
            matches!(ty.validate(&dart), Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, .. } }) if field_name == name)
        );
    }
    let sum = |fields| -> Result<_, SigilStitchError> {
        ClosedSumSpec::builder("Result")
            .add_case(ClosedSumCaseSpec::record("Ok", fields)?)
            .build()
    };
    assert!(matches!(
        sum(vec![field("ResultOk")])?.validate(&dart),
        Err(SigilStitchError::FieldLowering {
            source: sigil_stitch::error::FieldLoweringError::InvalidField {
                context: FieldContext::ClosedSumRecordPayload,
                ..
            }
        })
    ));
    sum(vec![field("Result"), field("Ok")])?.validate(&dart)?;
    Ok(())
}

#[test]
fn dart_fields_cannot_shadow_named_type_parameters() -> Result<(), SigilStitchError> {
    let ty = |parameter, name| -> Result<_, SigilStitchError> {
        TypeSpec::builder("C", TypeKind::Class)
            .add_generic_param(GenericParamSpec::single(parameter)?)
            .add_field(field(name))
            .build()
    };
    for (parameter, name) in [("T", "T"), ("class_", "class"), ("__", "__")] {
        assert!(
            matches!(ty(parameter, name)?.validate(&Dart::new()), Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, .. } }) if field_name == name)
        );
    }
    ty("_", "_")?.validate(&Dart::new())?;
    Ok(())
}

#[test]
fn dart_object_getters_can_be_overridden_but_not_hidden() -> Result<(), SigilStitchError> {
    let dart = Dart::new();
    for (name, ty) in [
        ("hashCode", "int"),
        ("runtimeType", "Type"),
        ("toString", "int"),
        ("noSuchMethod", "int"),
    ] {
        let value = TypeName::primitive(ty);
        let instance = FieldSpec::of(name, value.clone()).emit(&dart, DeclarationContext::Member);
        if matches!(name, "hashCode" | "runtimeType") {
            instance?;
        } else {
            assert!(matches!(
                instance,
                Err(SigilStitchError::FieldLowering {
                    source: sigil_stitch::error::FieldLoweringError::InvalidField { .. }
                })
            ));
        }
        let static_field = FieldSpec::builder(name, value)
            .is_static()
            .initializer(CodeBlock::of(
                if ty == "Type" { "String" } else { "0" },
                (),
            )?)
            .build()?;
        assert!(
            matches!(static_field.emit(&dart, DeclarationContext::Member), Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, .. } }) if field_name == name),
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn dart_members_must_not_hide_their_field_type() -> Result<(), SigilStitchError> {
    let dart = Dart::new();
    let named_int = FieldSpec::of("int", TypeName::primitive("String"));
    named_int.emit(&dart, DeclarationContext::Member)?;
    for fields in [
        vec![field("int")],
        vec![field("other"), named_int],
        vec![FieldSpec::of(
            "String",
            TypeName::optional(TypeName::primitive("String")),
        )],
    ] {
        let sum = ClosedSumSpec::builder("Result")
            .add_case(ClosedSumCaseSpec::record("Ok", fields)?)
            .build()?;
        assert!(
            matches!(sum.validate(&dart), Err(SigilStitchError::FieldLowering { source: sigil_stitch::error::FieldLoweringError::InvalidField { field_name, .. } }) if matches!(field_name.as_str(), "int" | "String"))
        );
    }
    Ok(())
}
