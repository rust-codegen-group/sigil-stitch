use std::error::Error;

use sigil_stitch::error::{
    ClosedSumError, CustomSpecOperation, FieldLoweringError, FormatError, FunctionLoweringError,
    ImportError, IoError, IoOperation, PropertyLoweringError, RenderError, RenderPath,
    SigilStitchError, SourcePreparationError, TypeDeclarationError, VariantLoweringError,
};
use sigil_stitch::prelude::{FieldContext, FloatValue, TypeKind};

fn check_domain<T>(make: impl Fn(&str) -> T, inspect: fn(&SigilStitchError) -> Option<&T>)
where
    T: Error + Clone + PartialEq + Eq + Into<SigilStitchError>,
{
    let cause = make("first");
    let other = make("second");
    assert_ne!(cause, other);
    let root = cause.clone().into();
    assert_eq!(root.to_string(), cause.to_string());
    assert_eq!(inspect(&root), Some(&cause));
    assert_ne!(root, other.into());
    let aggregate = SigilStitchError::ProjectSpecValidation {
        errors: vec![SigilStitchError::FileSpecValidation {
            filename: "model.rs".into(),
            errors: vec![root],
        }],
    };
    assert_eq!(aggregate.clone(), aggregate);
    assert_eq!(inspect(&aggregate), None);
}

#[test]
fn declaration_errors_round_trip_through_the_public_root() {
    check_domain(
        |name| FunctionLoweringError::AbstractFunctionWithBody {
            function_name: name.into(),
        },
        SigilStitchError::function_lowering,
    );
    check_domain(
        |name| TypeDeclarationError::DuplicateFieldName {
            type_name: "Model".into(),
            field_name: name.into(),
        },
        SigilStitchError::type_declaration,
    );
    check_domain(
        |name| VariantLoweringError::DuplicateVariantName {
            type_name: "Color".into(),
            variant_name: name.into(),
        },
        SigilStitchError::variant_lowering,
    );
    check_domain(
        |name| ClosedSumError::DuplicateClosedSumCaseName {
            type_name: "Result".into(),
            case_name: name.into(),
        },
        SigilStitchError::closed_sum,
    );
    check_domain(
        |name| FieldLoweringError::EmptyFieldOperand {
            field_name: name.into(),
            context: FieldContext::TypeMember(TypeKind::Class),
            operand: "initializer",
        },
        SigilStitchError::field_lowering,
    );
    check_domain(
        |name| PropertyLoweringError::DuplicatePropertyName {
            type_name: "Model".into(),
            property_name: name.into(),
        },
        SigilStitchError::property_lowering,
    );
}

#[test]
fn source_errors_round_trip_through_the_public_root() {
    check_domain(
        |name| FormatError::TrailingFormatMarker {
            format: format!("{name}%"),
            offset: name.len(),
        },
        SigilStitchError::format,
    );
    check_domain(
        |name| SourcePreparationError::UnsupportedFloatValue {
            language: name.into(),
            value: FloatValue::from_f64(f64::NAN),
            reason: "unsupported".into(),
        },
        SigilStitchError::source_preparation,
    );
    check_domain(
        |name| ImportError::ImportAliasConflict {
            requested_name: name.into(),
            reason: "two exact claims".into(),
        },
        SigilStitchError::import,
    );
    check_domain(
        |name| RenderError::UnexpectedFloatValue {
            path: RenderPath::Direct,
            language: name.into(),
            value: FloatValue::from_f32(-0.0),
        },
        SigilStitchError::render,
    );
}

#[test]
fn nested_errors_compare_operations_paths_and_order() {
    fn require_value_error<T: Error + Clone + PartialEq + Eq>() {}
    require_value_error::<SigilStitchError>();
    require_value_error::<IoError>();
    let io = |path: &str, operation| SigilStitchError::Io {
        path: path.into(),
        operation,
        source: std::io::Error::from(std::io::ErrorKind::PermissionDenied).into(),
    };
    let first = io("a.rs", IoOperation::WriteFile);
    assert_ne!(first, io("a.rs", IoOperation::InspectTarget));
    assert_ne!(first, io("b.rs", IoOperation::WriteFile));
    let reject = |operation| SigilStitchError::CustomSpecRejected {
        spec: "model".into(),
        operation,
        reason: "unsupported".into(),
    };
    assert_ne!(
        reject(CustomSpecOperation::Validate),
        reject(CustomSpecOperation::Emit)
    );
    let mut aggregate = SigilStitchError::FileSpecValidation {
        filename: "a.rs".into(),
        errors: vec![first, reject(CustomSpecOperation::Validate)],
    };
    let original = aggregate.clone();
    assert_eq!(original, aggregate);
    let SigilStitchError::FileSpecValidation { errors, .. } = &mut aggregate else {
        unreachable!()
    };
    errors.reverse();
    assert_ne!(original, aggregate);
    assert!(original.to_string().contains("2 validation error(s)"));
}
