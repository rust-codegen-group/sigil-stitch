//! External adapters opt into declaration grammar independently of validation.
use sigil_stitch::error::{
    FieldLoweringError, PropertyLoweringError, SourcePreparationError, TypeDeclarationError,
};
use sigil_stitch::prelude::{
    AnnotationSpec, CodeBlock, CodeLang, DeclarationContext, FieldSpec, LanguageCapabilities,
    ParameterSpec, PropertySpec, RendererLang, SigilStitchError, TypeKind,
    TypeKindCapabilityProfile, TypeName, TypeSpec, Visibility,
};

#[derive(Debug)]
struct MinimalAdapter;

impl RendererLang for MinimalAdapter {
    fn file_extension(&self) -> &str {
        "minimal"
    }
    fn line_comment_prefix(&self) -> &str {
        "//"
    }
}

impl CodeLang for MinimalAdapter {}

#[test]
fn default_renderer_events_compose_a_complete_branch() {
    let mut block = CodeBlock::builder();
    block.begin_control_flow("if ready", ());
    block.add_statement("first()", ());
    block.next_control_flow("else", ());
    block.add_statement("second()", ());
    block.end_control_flow();
    let block = block.build().unwrap();
    assert_eq!(
        block.render_standalone(&MinimalAdapter, 80).unwrap(),
        "if ready {\n  first();\n} else {\n  second();\n}\n"
    );
}

#[test]
fn default_type_lowering_preserves_terminals_and_rejects_unsupported_grammar() {
    let block = CodeBlock::of(
        "%T %T %T",
        (
            TypeName::primitive("int"),
            TypeName::raw("text"),
            TypeName::importable("models", "User"),
        ),
    )
    .unwrap();
    assert_eq!(
        block.render_standalone(&MinimalAdapter, 80).unwrap(),
        "int text User"
    );
    for ty in [
        TypeName::qualified("models", "User"),
        TypeName::array(TypeName::primitive("int")),
        TypeName::structural_object(vec![
            sigil_stitch::prelude::StructuralObjectMember::property(
                "status",
                TypeName::primitive("number"),
            ),
        ]),
    ] {
        let error = CodeBlock::of("%T", ty)
            .unwrap()
            .render_standalone(&MinimalAdapter, 80)
            .unwrap_err();
        assert!(
            matches!(error.source_preparation(), Some(SourcePreparationError::UnsupportedTypeName {language, ..}) if language == "minimal")
        );
    }
}

#[test]
fn permissive_validation_does_not_supply_declaration_grammar() {
    let record = TypeSpec::builder("Record", TypeKind::Struct)
        .build()
        .unwrap();
    assert!(matches!(
        record.emit(&MinimalAdapter).unwrap_err().type_declaration(),
        Some(TypeDeclarationError::MissingTypeLowerer { .. })
    ));
    let field = FieldSpec::of("count", TypeName::primitive("int"));
    assert!(matches!(
        field.emit(&MinimalAdapter, DeclarationContext::Member),
        Err(SigilStitchError::FieldLowering {
            source: FieldLoweringError::UnsupportedFieldContext { .. }
        })
    ));
    let prop = PropertySpec::builder("count", TypeName::primitive("int"))
        .getter(CodeBlock::of("return 0", ()).unwrap())
        .build()
        .unwrap();
    assert!(matches!(
        prop.emit(&MinimalAdapter, DeclarationContext::Member),
        Err(SigilStitchError::PropertyLowering {
            source: PropertyLoweringError::UnsupportedPropertyContext { .. }
        })
    ));
}

#[derive(Debug)]
struct StrictIncompleteAdapter;

const STRICT_TYPES: &[TypeKindCapabilityProfile<'_>] =
    &[TypeKindCapabilityProfile::new(TypeKind::Struct, &[], &[])];

impl RendererLang for StrictIncompleteAdapter {
    fn file_extension(&self) -> &str {
        "strict"
    }

    fn line_comment_prefix(&self) -> &str {
        "//"
    }
}

impl CodeLang for StrictIncompleteAdapter {
    fn capabilities(&self) -> LanguageCapabilities<'_> {
        LanguageCapabilities::strict().with_types(STRICT_TYPES)
    }
}

#[test]
fn strict_family_without_complete_lowerer_fails_closed() {
    let spec = TypeSpec::builder("Record", TypeKind::Struct)
        .build()
        .unwrap();
    let error = spec.emit(&StrictIncompleteAdapter).unwrap_err();
    assert!(matches!(
        error.type_declaration(),
        Some(TypeDeclarationError::MissingTypeLowerer { .. })
    ));
}

#[test]
fn permissive_adapters_reject_storage_metadata_instead_of_dropping_it() {
    let spec = TypeSpec::builder("Record", TypeKind::Class)
        .add_primary_constructor_param(
            ParameterSpec::builder("value", TypeName::primitive("Value"))
                .is_property()
                .annotate_storage(AnnotationSpec::new("SerializedName"))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let error = spec.emit(&MinimalAdapter).unwrap_err();
    assert!(matches!(
        error.type_declaration(),
        Some(TypeDeclarationError::UnsupportedTypeCapabilities { capabilities, .. })
            if capabilities.as_slice() == [sigil_stitch::lang::capability::TypeCapability::PrimaryConstructorStorageAttributes]
    ));
}

#[test]
fn permissive_adapters_reject_storage_visibility_instead_of_dropping_it() {
    let spec = TypeSpec::builder("Record", TypeKind::Class)
        .add_primary_constructor_param(
            ParameterSpec::builder("value", TypeName::primitive("Value"))
                .is_property()
                .storage_visibility(Visibility::Private)
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let error = spec.emit(&MinimalAdapter).unwrap_err();
    assert!(matches!(
        error.type_declaration(),
        Some(TypeDeclarationError::UnsupportedTypeCapabilities { capabilities, .. })
            if capabilities.as_slice() == [sigil_stitch::lang::capability::TypeCapability::PrimaryConstructorStorageVisibility]
    ));
}

#[test]
fn only_retained_type_variants_read_their_existing_json() {
    let fixtures: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("compatibility/type-name-0.6.8.json")).unwrap();
    for fixture in fixtures {
        let decoded = serde_json::from_value::<TypeName>(fixture.clone());
        if fixture.get("Generic").is_some() || fixture.get("Function").is_some() {
            assert!(decoded.is_err());
        } else {
            assert_eq!(serde_json::to_value(decoded.unwrap()).unwrap(), fixture);
        }
    }
}
