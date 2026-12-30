//! Complete declaration metadata, intrinsic diagnostics, and target rejection.

use sigil_stitch::lang::{ClosedSumIntent, ValidatedClosedSum};
use sigil_stitch::prelude::*;

fn unit(name: &str) -> ClosedSumSpec {
    ClosedSumSpec::builder(name)
        .add_case(ClosedSumCaseSpec::unit("Ready").unwrap())
        .build()
        .unwrap()
}

fn errors(sum: ClosedSumSpec) -> Vec<SigilStitchError> {
    let result = FileSpec::builder("outcome.rs")
        .add_closed_sum(sum)
        .build()
        .unwrap()
        .validate()
        .unwrap_err();
    let SigilStitchError::FileSpecValidation { errors, .. } = result else {
        panic!("{result}")
    };
    errors
}

#[test]
fn deserialized_intrinsic_errors_remain_ordered_and_complete() {
    let mut value = serde_json::to_value(unit("Outcome")).unwrap();
    value["name"] = "".into();
    for flag in [
        "is_static",
        "is_abstract",
        "is_readonly",
        "is_async",
        "is_override",
        "is_constructor",
    ] {
        value["modifiers"][flag] = true.into();
    }
    let sum: ClosedSumSpec = serde_json::from_value(value).unwrap();
    let issues = errors(sum);
    assert!(matches!(
        &issues[0],
        SigilStitchError::EmptyName {
            builder: "ClosedSumSpec"
        }
    ));
    assert!(
        matches!(&issues[1], SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::InvalidTypeModifiers { modifiers, .. } } if modifiers == &["static", "abstract", "readonly", "async", "override", "constructor"])
    );

    let sum = ClosedSumSpec::builder("Outcome")
        .annotation(CodeBlock::of("", ()).unwrap())
        .annotate(AnnotationSpec::new(""))
        .annotate(AnnotationSpec::importable(TypeName::raw("")))
        .add_generic_param(GenericParamSpec::single("Name").unwrap())
        .add_generic_param(
            GenericParamSpec::single("T")
                .unwrap()
                .with_bound(TypeName::raw("Bound"))
                .unwrap(),
        )
        .add_generic_param(GenericParamSpec::single("T").unwrap())
        .add_generic_param(GenericParamSpec::single("T").unwrap())
        .add_where_constraint(TypeName::raw(""), vec![])
        .add_where_constraint(TypeName::raw("T"), vec![TypeName::raw("")])
        .add_case(ClosedSumCaseSpec::unit("Ready").unwrap())
        .add_case(ClosedSumCaseSpec::unit("Ready").unwrap())
        .add_case(ClosedSumCaseSpec::unit("Ready").unwrap())
        .build()
        .unwrap();
    let mut value = serde_json::to_value(sum).unwrap();
    value["generic_entries"][0]["name"] = "".into();
    value["generic_entries"][1]["bounds"][0] = serde_json::json!(TypeName::raw(""));
    let issues = errors(serde_json::from_value(value).unwrap());
    assert_eq!(issues.iter().filter(|e| matches!(e, SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::InvalidTypeDeclaration { reason, .. } } if reason.contains("annotation"))).count(), 3);
    assert_eq!(
        issues
            .iter()
            .filter(|e| matches!(e, SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::DuplicateTypeParameterName { .. } }))
            .count(),
        1
    );
    assert_eq!(
        issues
            .iter()
            .filter(|e| matches!(
                e,
                SigilStitchError::ClosedSum {
                    source: sigil_stitch::error::ClosedSumError::DuplicateClosedSumCaseName { .. }
                }
            ))
            .count(),
        1
    );
    assert_eq!(
        issues
            .iter()
            .filter(|e| matches!(
                e,
                SigilStitchError::TypeDeclaration {
                    source: sigil_stitch::error::TypeDeclarationError::InvalidTypeParameter { .. }
                }
            ))
            .count(),
        5
    );
}

#[test]
fn case_builders_and_deserialized_payloads_reject_invalid_shapes() {
    assert!(matches!(
        ClosedSumSpec::builder("").build(),
        Err(SigilStitchError::EmptyName { .. })
    ));
    assert!(matches!(
        ClosedSumCaseSpec::unit(""),
        Err(SigilStitchError::EmptyName { .. })
    ));
    assert!(matches!(
        ClosedSumCaseSpec::positional("Value", vec![]),
        Err(SigilStitchError::ClosedSum {
            source: sigil_stitch::error::ClosedSumError::InvalidClosedSumCasePayload {
                form: ClosedSumCaseForm::PositionalPayload,
                ..
            }
        })
    ));
    assert!(matches!(
        ClosedSumCaseSpec::record("Value", vec![]),
        Err(SigilStitchError::ClosedSum {
            source: sigil_stitch::error::ClosedSumError::InvalidClosedSumCasePayload {
                form: ClosedSumCaseForm::RecordPayload,
                ..
            }
        })
    ));
    for reverse in [false, true] {
        let builder = ClosedSumCaseSpec::builder("Value");
        let field = FieldSpec::of("value", TypeName::raw("Value"));
        let builder = if reverse {
            builder
                .record_field(field)
                .positional_payload(TypeName::raw("Value"))
        } else {
            builder
                .positional_payload(TypeName::raw("Value"))
                .record_field(field)
        };
        assert!(
            matches!(builder.build(), Err(SigilStitchError::ClosedSum { source: sigil_stitch::error::ClosedSumError::InvalidClosedSumCasePayload { reason, .. } }) if reason.contains("cannot combine"))
        );
    }
    for annotation in [
        AnnotationSpec::new(""),
        AnnotationSpec::importable(TypeName::raw("")),
    ] {
        assert!(
            matches!(ClosedSumCaseSpec::builder("Value").annotate(annotation).build(), Err(SigilStitchError::ClosedSum { source: sigil_stitch::error::ClosedSumError::InvalidClosedSumCasePayload { reason, .. } }) if reason.contains("empty name"))
        );
    }
    assert!(
        matches!(ClosedSumCaseSpec::builder("Value").annotation(CodeBlock::of("", ()).unwrap()).build(), Err(SigilStitchError::ClosedSum { source: sigil_stitch::error::ClosedSumError::InvalidClosedSumCasePayload { reason, .. } }) if reason.contains("opaque annotation"))
    );
    let mut value = serde_json::to_value(unit("Outcome")).unwrap();
    value["cases"][0]["name"] = "".into();
    value["cases"][0]["data"] = serde_json::json!({"Record": []});
    let issues = errors(serde_json::from_value(value).unwrap());
    assert!(matches!(
        issues[0],
        SigilStitchError::EmptyName {
            builder: "ClosedSumCaseSpec"
        }
    ));
    assert!(matches!(
        issues[1],
        SigilStitchError::ClosedSum {
            source: sigil_stitch::error::ClosedSumError::InvalidClosedSumCasePayload {
                form: ClosedSumCaseForm::RecordPayload,
                ..
            }
        }
    ));
    let mut field = serde_json::to_value(FieldSpec::of("value", TypeName::raw("Value"))).unwrap();
    field["field_type"] = serde_json::json!({"Raw": ""});
    let mut value = serde_json::to_value(unit("Outcome")).unwrap();
    value["cases"][0]["data"] = serde_json::json!({"Record": [field]});
    assert!(errors(serde_json::from_value(value).unwrap()).iter().any(|e| matches!(e, SigilStitchError::ClosedSum { source: sigil_stitch::error::ClosedSumError::InvalidClosedSumCasePayload { reason, .. } } if reason.contains("empty type"))));
}

#[test]
fn root_names_visibility_and_case_metadata_are_target_local() {
    for extension in ["rs", "swift", "hs", "ml", "scala", "java", "kt", "dart"] {
        let lang = sigil_stitch::lang::lang_from_extension(extension).unwrap();
        assert!(
            matches!(unit("bad-name").validate(lang.as_ref()), Err(SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::InvalidTypeDeclaration { reason, .. } }) if reason.contains("identifier")),
            "{extension}"
        );
        let name = if extension == "ml" {
            "outcome"
        } else {
            "Outcome"
        };
        let sum = ClosedSumSpec::builder(name)
            .visibility(Visibility::Protected)
            .add_case(ClosedSumCaseSpec::unit("Ready").unwrap())
            .build()
            .unwrap();
        assert!(
            matches!(sum.validate(lang.as_ref()), Err(SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::InvalidTypeDeclaration { reason, .. } }) if reason.contains("visibility")),
            "{extension}"
        );
        for opaque in [false, true] {
            let case = ClosedSumCaseSpec::builder("Ready").doc("Case documentation");
            let case = if opaque {
                case.annotation(CodeBlock::of("OpaqueMarker", ()).unwrap())
            } else {
                case.annotate(AnnotationSpec::new("StructuredMarker"))
            };
            let sum = ClosedSumSpec::builder(name)
                .doc("Root documentation")
                .add_case(case.build().unwrap())
                .build()
                .unwrap();
            if matches!(extension, "hs" | "ml") {
                assert!(
                    matches!(sum.validate(lang.as_ref()), Err(SigilStitchError::ClosedSum { source: sigil_stitch::error::ClosedSumError::InvalidClosedSumCase { reason, .. } }) if reason.contains("annotations"))
                );
            } else {
                let source = FileSpec::builder(&format!("outcome.{extension}"))
                    .add_closed_sum(sum)
                    .build()
                    .unwrap()
                    .render(80)
                    .unwrap();
                assert!(
                    source.contains("Root documentation") && source.contains("Case documentation"),
                    "{source}"
                );
                assert!(
                    source.contains(if opaque {
                        "OpaqueMarker"
                    } else {
                        "StructuredMarker"
                    }),
                    "{source}"
                );
            }
        }
    }
}

#[derive(Debug)]
struct InspectIntent;
impl RendererLang for InspectIntent {
    fn file_extension(&self) -> &str {
        "inspect"
    }
    fn line_comment_prefix(&self) -> &str {
        "//"
    }
}
impl CodeLang for InspectIntent {
    fn capabilities(&self) -> LanguageCapabilities<'_> {
        let declaration = &[
            TypeDeclarationCapability::ParametricPolymorphism,
            TypeDeclarationCapability::BoundedPolymorphism,
            TypeDeclarationCapability::Attributes,
        ];
        let profile = ClosedSumCapabilityProfile::new(
            declaration,
            &[ClosedSumCaseForm::RecordPayload],
            false,
        )
        .with_record_fields(FieldCapabilityProfile::new(
            FieldContext::ClosedSumRecordPayload,
            &[FieldCapability::ExplicitType],
        ));
        LanguageCapabilities::permissive().with_closed_sum(profile)
    }
    fn validate_closed_sum(&self, intent: ClosedSumIntent<'_>) -> Result<(), SigilStitchError> {
        assert_eq!(intent.name(), "Outcome");
        assert!(!intent.is_empty());
        assert_eq!(intent.modifiers().visibility, Visibility::Public);
        assert_eq!(intent.doc(), &["Root"]);
        assert_eq!(intent.generic_params().next().unwrap().name(), "T");
        assert_eq!(intent.where_constraints().len(), 1);
        assert_eq!(intent.annotations().len(), 1);
        assert_eq!(intent.annotation_specs().len(), 1);
        Ok(())
    }
    fn lower_closed_sum(
        &self,
        sum: ValidatedClosedSum<'_>,
    ) -> Result<Vec<CodeBlock>, SigilStitchError> {
        assert_eq!(sum.name(), "Outcome");
        assert_eq!(sum.modifiers().visibility, Visibility::Public);
        assert_eq!(sum.visibility(), Visibility::Public);
        assert_eq!(sum.doc(), &["Root"]);
        assert_eq!(sum.generic_params().count(), 1);
        assert_eq!(sum.where_constraints().len(), 1);
        assert_eq!(sum.annotations().len(), 1);
        assert_eq!(sum.annotation_specs().len(), 1);
        let case = sum.cases().next().unwrap();
        assert_eq!(case.form(), ClosedSumCaseForm::RecordPayload);
        assert_eq!(case.doc(), &["Case"]);
        assert_eq!(case.annotations().len(), 1);
        assert_eq!(case.annotation_specs().len(), 1);
        assert_eq!(case.record_payload().unwrap().fields()[0].name(), "value");
        Ok(vec![CodeBlock::of("%L", case.name())?])
    }
}

#[test]
fn validated_views_preserve_complete_semantic_metadata() {
    let case = ClosedSumCaseSpec::builder("Value")
        .doc("Case")
        .annotation(CodeBlock::of("OpaqueCase", ()).unwrap())
        .annotate(AnnotationSpec::new("CaseMarker"))
        .record_field(FieldSpec::of("value", TypeName::raw("T")))
        .build()
        .unwrap();
    let sum = ClosedSumSpec::builder("Outcome")
        .visibility(Visibility::Public)
        .doc("Root")
        .add_generic_param(GenericParamSpec::single("T").unwrap())
        .add_where_constraint(TypeName::raw("T"), vec![TypeName::raw("Bound")])
        .annotation(CodeBlock::of("OpaqueRoot", ()).unwrap())
        .annotate(AnnotationSpec::new("RootMarker"))
        .add_case(case)
        .build()
        .unwrap();
    assert_eq!(sum.intent().cases()[0].name(), "Value");
    assert_eq!(
        sum.emit(&InspectIntent).unwrap()[0]
            .render_standalone(&InspectIntent, 80)
            .unwrap(),
        "Value"
    );
    let capabilities = InspectIntent.capabilities();
    assert!(capabilities.supports_closed_sum_form(ClosedSumCaseForm::RecordPayload));
    assert!(!capabilities.supports_closed_sum_form(ClosedSumCaseForm::Unit));
    assert!(capabilities.supports_closed_sum_capability(TypeDeclarationCapability::Attributes));
    assert!(
        !capabilities
            .supports_closed_sum_capability(TypeDeclarationCapability::HigherKindedPolymorphism)
    );
    let profile = capabilities.closed_sum_profile().unwrap();
    assert_eq!(profile.case_forms(), &[ClosedSumCaseForm::RecordPayload]);
    assert_eq!(profile.declaration_capabilities().len(), 3);
    assert!(!profile.supports_empty_sum());
    assert!(!LanguageCapabilities::permissive().supports_closed_sum_form(ClosedSumCaseForm::Unit));
    assert!(
        !LanguageCapabilities::permissive()
            .supports_closed_sum_capability(TypeDeclarationCapability::Attributes)
    );
}

#[test]
fn rust_lifetime_constraints_reject_invalid_subjects_and_preserve_valid_bounds() {
    use sigil_stitch::lang::rust::Rust;
    for parameter in [
        GenericParamSpec::lifetime("'9bad").unwrap(),
        GenericParamSpec::single("bad-name").unwrap(),
        GenericParamSpec::single("T")
            .unwrap()
            .with_context_bound(TypeName::raw("Show"))
            .unwrap(),
    ] {
        let sum = ClosedSumSpec::builder("Outcome")
            .add_generic_param(parameter)
            .add_case(ClosedSumCaseSpec::unit("Ready").unwrap())
            .build()
            .unwrap();
        assert!(matches!(
            sum.validate(&Rust::new()),
            Err(SigilStitchError::TypeDeclaration {
                source: sigil_stitch::error::TypeDeclarationError::InvalidTypeParameter { .. }
            })
        ));
    }
    for (subject, bound) in [
        (
            TypeName::application(
                TypeName::raw("'a"),
                vec![TypeArgument::Single(TypeName::raw("T"))],
            ),
            TypeName::raw("'static"),
        ),
        (TypeName::raw("'b"), TypeName::raw("'static")),
        (TypeName::raw("'a"), TypeName::raw("Clone")),
    ] {
        let sum = ClosedSumSpec::builder("Outcome")
            .add_generic_param(GenericParamSpec::lifetime("'a").unwrap())
            .add_where_constraint(subject, vec![bound])
            .add_case(
                ClosedSumCaseSpec::positional(
                    "Value",
                    vec![TypeName::reference_with_lifetime(
                        TypeName::raw("str"),
                        "'a",
                    )],
                )
                .unwrap(),
            )
            .build()
            .unwrap();
        assert!(matches!(
            sum.validate(&Rust::new()),
            Err(SigilStitchError::TypeDeclaration {
                source: sigil_stitch::error::TypeDeclarationError::InvalidTypeParameter { .. }
            })
        ));
    }
    let sum = ClosedSumSpec::builder("Outcome")
        .add_generic_param(
            GenericParamSpec::single("T")
                .unwrap()
                .with_bound(TypeName::raw("Clone"))
                .unwrap()
                .with_bound(TypeName::raw("Send"))
                .unwrap(),
        )
        .add_generic_param(
            GenericParamSpec::lifetime("'a")
                .unwrap()
                .with_bound(TypeName::raw("'static"))
                .unwrap(),
        )
        .add_where_constraint(
            TypeName::raw("T"),
            vec![TypeName::raw("Sync"), TypeName::raw("Sized")],
        )
        .add_where_constraint(TypeName::raw("'a"), vec![TypeName::raw("'static")])
        .add_case(
            ClosedSumCaseSpec::positional(
                "Value",
                vec![
                    TypeName::reference_with_lifetime(TypeName::raw("T"), "'a"),
                    TypeName::raw("T"),
                ],
            )
            .unwrap(),
        )
        .build()
        .unwrap();
    let source = FileSpec::builder("outcome.rs")
        .add_closed_sum(sum)
        .build()
        .unwrap()
        .render(100)
        .unwrap();
    assert!(
        source.contains(
            "enum Outcome<'a: 'static, T: Clone + Send>\nwhere\n    T: Sync + Sized,\n    'a: 'static,\n{"
        ),
        "{source}"
    );
}

#[test]
fn algebraic_parameters_contexts_and_compound_payloads_keep_local_grammar() {
    use sigil_stitch::lang::{haskell::Haskell, ocaml::OCaml};
    for (extension, parameter) in [("hs", "A"), ("ml", "A")] {
        let lang = sigil_stitch::lang::lang_from_extension(extension).unwrap();
        let name = if extension == "ml" {
            "outcome"
        } else {
            "Outcome"
        };
        let sum = ClosedSumSpec::builder(name)
            .add_generic_param(GenericParamSpec::single(parameter).unwrap())
            .add_case(ClosedSumCaseSpec::unit("Ready").unwrap())
            .build()
            .unwrap();
        assert!(matches!(
            sum.validate(lang.as_ref()),
            Err(SigilStitchError::TypeDeclaration {
                source: sigil_stitch::error::TypeDeclarationError::InvalidTypeParameter { .. }
            })
        ));
    }
    let invalid_constraint = ClosedSumSpec::builder("Outcome")
        .add_generic_param(GenericParamSpec::single("a").unwrap())
        .add_where_constraint(TypeName::raw("b"), vec![TypeName::raw("Show")])
        .add_case(ClosedSumCaseSpec::unit("Ready").unwrap())
        .build()
        .unwrap();
    assert!(matches!(
        invalid_constraint.validate(&Haskell::new()),
        Err(SigilStitchError::TypeDeclaration {
            source: sigil_stitch::error::TypeDeclarationError::InvalidTypeParameter { .. }
        })
    ));
    let haskell = ClosedSumSpec::builder("Outcome")
        .add_generic_param(
            GenericParamSpec::single("a")
                .unwrap()
                .with_bound(TypeName::raw("Show"))
                .unwrap()
                .with_context_bound(TypeName::raw("Eq"))
                .unwrap(),
        )
        .add_where_constraint(TypeName::primitive("a"), vec![TypeName::raw("Ord")])
        .add_case(
            ClosedSumCaseSpec::positional(
                "Value",
                vec![TypeName::application(
                    TypeName::raw("Maybe"),
                    vec![TypeArgument::Single(TypeName::raw("a"))],
                )],
            )
            .unwrap(),
        )
        .build()
        .unwrap();
    let source = FileSpec::builder("Outcome.hs")
        .add_closed_sum(haskell)
        .build()
        .unwrap()
        .render(100)
        .unwrap();
    assert!(
        source.contains("data (Show a, Eq a, Ord a) => Outcome a"),
        "{source}"
    );
    assert!(source.contains("Value (Maybe a)"), "{source}");
    let ocaml = ClosedSumSpec::builder("outcome")
        .doc("Root documentation")
        .add_generic_param(GenericParamSpec::single("a").unwrap())
        .add_generic_param(GenericParamSpec::single("'b").unwrap())
        .add_case(
            ClosedSumCaseSpec::builder("Value")
                .doc("Case documentation")
                .positional_payload(TypeName::tuple(vec![
                    TypeName::raw("'a"),
                    TypeName::raw("'b"),
                ]))
                .positional_payload(TypeName::raw("int"))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    ocaml.validate(&OCaml::new()).unwrap();
    let source = FileSpec::builder("outcome.ml")
        .add_closed_sum(ocaml)
        .build()
        .unwrap()
        .render(100)
        .unwrap();
    assert!(source.contains("type ('a, 'b) outcome"), "{source}");
    assert!(
        source.contains("Case documentation") && source.contains("Root documentation"),
        "{source}"
    );
    assert!(source.contains("Value of ('a * 'b) * int"), "{source}");
}

#[test]
fn root_annotations_and_multiple_positional_values_are_not_dropped() {
    for extension in ["rs", "swift", "scala", "java", "kt"] {
        let sum = ClosedSumSpec::builder("Outcome")
            .doc("Root")
            .annotation(CodeBlock::of("OpaqueRoot", ()).unwrap())
            .annotate(AnnotationSpec::new("RootMarker"))
            .add_case(
                ClosedSumCaseSpec::positional(
                    "Value",
                    vec![TypeName::raw("First"), TypeName::raw("Second")],
                )
                .unwrap(),
            )
            .build()
            .unwrap();
        let source = FileSpec::builder(&format!("outcome.{extension}"))
            .add_closed_sum(sum)
            .build()
            .unwrap()
            .render(100)
            .unwrap();
        for fragment in ["OpaqueRoot", "RootMarker", "First", "Second"] {
            assert!(source.contains(fragment), "{extension}: {source}");
        }
    }
}
