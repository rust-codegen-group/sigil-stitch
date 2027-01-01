//! Kotlin-owned ClosedSum declaration grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::CodeNode;
use crate::error::{ClosedSumError, SigilStitchError, TypeDeclarationError};
use crate::lang::field_lowering::kotlin::record_payload_items;
use crate::lang::kotlin::Kotlin;
use crate::lang::kotlin_layout::{self, BodyEmptiness};
use crate::lang::{CodeLang, RendererLang, ValidatedClosedSum};
use crate::spec::closed_sum_spec::ClosedSumIntent;
use crate::spec::modifiers::{DeclarationContext, Visibility};

use super::{emit_case_doc, emit_doc};

pub(crate) fn validate(lang: &Kotlin, sum: ClosedSumIntent<'_>) -> Result<(), SigilStitchError> {
    if !matches!(
        sum.visibility(),
        Visibility::Inherited | Visibility::Public | Visibility::Private
    ) {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: sum.name().to_string(),
            reason: format!(
                "Kotlin does not support {:?} visibility for a top-level closed sum",
                sum.visibility()
            ),
        }
        .into());
    }
    if !crate::lang::field_lowering::kotlin::is_valid_identifier(sum.name())
        || lang.reserved_words().contains(&sum.name())
    {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: sum.name().to_string(),
            reason: "Kotlin closed-sum names require a valid non-keyword identifier".to_string(),
        }
        .into());
    }
    for case in sum.cases() {
        if !crate::lang::field_lowering::kotlin::is_valid_identifier(case.name())
            || lang.reserved_words().contains(&case.name())
            || case.name() == sum.name()
        {
            return Err(ClosedSumError::InvalidClosedSumCase {
                language: lang.file_extension().to_string(),
                type_name: sum.name().to_string(),
                case_name: case.name().to_string(),
                reason: "case name is not a valid distinct nested type name".to_string(),
            }
            .into());
        }
    }
    Ok(())
}

pub(crate) fn lower(
    lang: &Kotlin,
    sum: ValidatedClosedSum<'_>,
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    let mut block = CodeBlock::builder();
    emit_doc(&mut block, lang, sum.intent());
    let root_annotations = kotlin_layout::collect_annotations(
        sum.intent().annotation_specs(),
        sum.intent().annotations(),
        "@",
    )?;

    let visibility = lang.render_visibility(sum.visibility(), DeclarationContext::TopLevel);
    let cases: Vec<_> = sum.cases().collect();
    if cases.is_empty() {
        let header = kotlin_layout::closed_sum_header(visibility, sum.name(), BodyEmptiness::Empty);
        block.push_nodes(kotlin_layout::with_inline_annotations(root_annotations, header).nodes);
        block.add_line();
        return Ok(vec![block.build()?]);
    }

    for annotation in root_annotations {
        block.add_code(annotation);
        block.add_line();
    }
    block.push_nodes(
        kotlin_layout::closed_sum_header(visibility, sum.name(), BodyEmptiness::NonEmpty).nodes,
    );
    block.add_line();
    block.add("%>", ());
    for (index, case) in cases.into_iter().enumerate() {
        if index > 0 {
            block.add_line();
        }
        emit_case_doc(&mut block, lang, case.intent());
        let case_annotations = kotlin_layout::collect_annotations(
            case.intent().annotation_specs(),
            case.intent().annotations(),
            "@",
        )?;

        let payload_params = if !case.positional_payload().is_empty() {
            Some(
                case.positional_payload()
                    .iter()
                    .enumerate()
                    .map(|(payload_index, payload)| {
                        kotlin_layout::typed_binding(
                            CodeBlock {
                                nodes: vec![CodeNode::Literal(format!("val value{payload_index}"))],
                            },
                            Some(payload.clone()),
                            None,
                        )
                    })
                    .collect(),
            )
        } else {
            case.record_payload()
                .map(|fields| record_payload_items(lang, fields.clone()))
        };

        let case_block = kotlin_layout::closed_sum_case(case.name(), payload_params, sum.name());
        block
            .push_nodes(kotlin_layout::with_inline_annotations(case_annotations, case_block).nodes);
        block.add_line();
    }
    block.add("%<}", ());
    block.add_line();
    Ok(vec![block.build()?])
}
