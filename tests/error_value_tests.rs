use std::error::Error;

use sigil_stitch::error::{
    ClosedSumError, CustomSpecOperation, FieldLoweringError, FormatError, FunctionLoweringError,
    ImportError, IoError, IoOperation, LayoutInvariantViolation, PreferredEdgeSide,
    PropertyLoweringError, RenderCapacityOverflow, RenderError, RenderPath, SigilStitchError,
    SourcePreparationError, TypeDeclarationError, VariantLoweringError,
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
    check_domain(
        |name| RenderError::InvalidIndentUnit {
            language: name.into(),
        },
        SigilStitchError::render,
    );
}

#[test]
fn render_capacity_and_invariant_value_enums_round_trip_and_distinguish_fields() {
    let col_direct = RenderError::OutputCapacityOverflow {
        path: RenderPath::Direct,
        kind: RenderCapacityOverflow::ColumnWidth,
    };
    let col_pretty = RenderError::OutputCapacityOverflow {
        path: RenderPath::Pretty,
        kind: RenderCapacityOverflow::ColumnWidth,
    };
    let bytes_pretty = RenderError::OutputCapacityOverflow {
        path: RenderPath::Pretty,
        kind: RenderCapacityOverflow::IndentBytes,
    };
    let buffer_pretty = RenderError::OutputCapacityOverflow {
        path: RenderPath::Pretty,
        kind: RenderCapacityOverflow::OutputBuffer,
    };
    assert_ne!(col_direct, col_pretty);
    assert_ne!(col_pretty, bytes_pretty);
    assert_ne!(bytes_pretty, buffer_pretty);
    let root = SigilStitchError::from(col_pretty.clone());
    assert_eq!(root.render(), Some(&col_pretty));
    assert_eq!(root.to_string(), col_pretty.to_string());

    let incomplete = RenderError::IncompletePreferredEdges;
    assert_eq!(
        SigilStitchError::from(incomplete.clone()).render(),
        Some(&incomplete)
    );

    let before = RenderError::InternalLayoutInvariant {
        violation: LayoutInvariantViolation::SourceOutsidePreferredEdges {
            op_index: 0,
            side: PreferredEdgeSide::BeforeOpen,
        },
    };
    let after = RenderError::InternalLayoutInvariant {
        violation: LayoutInvariantViolation::SourceOutsidePreferredEdges {
            op_index: 0,
            side: PreferredEdgeSide::AfterClose,
        },
    };
    let invalid_group = RenderError::InternalLayoutInvariant {
        violation: LayoutInvariantViolation::InvalidGroupId {
            group_id: 3,
            group_count: 2,
        },
    };
    let undecided = RenderError::InternalLayoutInvariant {
        violation: LayoutInvariantViolation::UndecidedGroup {
            group_id: 0,
            op_index: 1,
        },
    };
    let coupled_direct = RenderError::InternalLayoutInvariant {
        violation: LayoutInvariantViolation::MalformedCoupledEdges {
            path: RenderPath::Direct,
        },
    };
    let coupled_pretty = RenderError::InternalLayoutInvariant {
        violation: LayoutInvariantViolation::MalformedCoupledEdges {
            path: RenderPath::Pretty,
        },
    };
    let dynamic_all = RenderError::InternalLayoutInvariant {
        violation: LayoutInvariantViolation::DynamicAllLinesCandidate {
            candidate_index: 0,
            op_index: 2,
        },
    };
    let cyclic = RenderError::InternalLayoutInvariant {
        violation: LayoutInvariantViolation::CyclicCallGraph { op_index: 4 },
    };

    let all = [
        before,
        after,
        invalid_group,
        undecided,
        coupled_direct,
        coupled_pretty,
        dynamic_all,
        cyclic,
    ];
    for (i, left) in all.iter().enumerate() {
        let wrapped = SigilStitchError::from(left.clone());
        assert_eq!(wrapped.render(), Some(left));
        assert_eq!(wrapped.to_string(), left.to_string());
        for (j, right) in all.iter().enumerate() {
            if i == j {
                assert_eq!(left, right);
            } else {
                assert_ne!(left, right);
            }
        }
    }

    // Same-variant field-level distinctions for every payload field.
    assert_ne!(
        LayoutInvariantViolation::InvalidGroupId {
            group_id: 1,
            group_count: 2,
        },
        LayoutInvariantViolation::InvalidGroupId {
            group_id: 3,
            group_count: 2,
        }
    );
    assert_ne!(
        LayoutInvariantViolation::InvalidGroupId {
            group_id: 1,
            group_count: 2,
        },
        LayoutInvariantViolation::InvalidGroupId {
            group_id: 1,
            group_count: 4,
        }
    );
    assert_ne!(
        LayoutInvariantViolation::UndecidedGroup {
            group_id: 0,
            op_index: 1,
        },
        LayoutInvariantViolation::UndecidedGroup {
            group_id: 1,
            op_index: 1,
        }
    );
    assert_ne!(
        LayoutInvariantViolation::UndecidedGroup {
            group_id: 0,
            op_index: 1,
        },
        LayoutInvariantViolation::UndecidedGroup {
            group_id: 0,
            op_index: 2,
        }
    );
    assert_ne!(
        LayoutInvariantViolation::SourceOutsidePreferredEdges {
            op_index: 0,
            side: PreferredEdgeSide::BeforeOpen,
        },
        LayoutInvariantViolation::SourceOutsidePreferredEdges {
            op_index: 1,
            side: PreferredEdgeSide::BeforeOpen,
        }
    );
    assert_ne!(
        LayoutInvariantViolation::DynamicAllLinesCandidate {
            candidate_index: 0,
            op_index: 1,
        },
        LayoutInvariantViolation::DynamicAllLinesCandidate {
            candidate_index: 1,
            op_index: 1,
        }
    );
    assert_ne!(
        LayoutInvariantViolation::DynamicAllLinesCandidate {
            candidate_index: 0,
            op_index: 1,
        },
        LayoutInvariantViolation::DynamicAllLinesCandidate {
            candidate_index: 0,
            op_index: 2,
        }
    );
    assert_ne!(
        LayoutInvariantViolation::CyclicCallGraph { op_index: 1 },
        LayoutInvariantViolation::CyclicCallGraph { op_index: 2 }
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
