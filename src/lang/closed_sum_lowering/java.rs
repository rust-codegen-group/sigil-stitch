//! Java-owned ClosedSum declaration grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::CodeNode;
use crate::error::{ClosedSumError, SigilStitchError, TypeDeclarationError};
use crate::lang::java::Java;
use crate::lang::java_layout;
use crate::lang::{CodeLang, RendererLang, ValidatedClosedSum};
use crate::spec::closed_sum_spec::ClosedSumIntent;
use crate::spec::modifiers::{DeclarationContext, Visibility};

use super::{emit_annotations, emit_case_annotations, emit_case_doc, emit_doc};

pub(crate) fn validate(lang: &Java, sum: ClosedSumIntent<'_>) -> Result<(), SigilStitchError> {
    if !matches!(sum.visibility(), Visibility::Inherited | Visibility::Public) {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: sum.name().to_string(),
            reason: format!(
                "Java does not support {:?} visibility for a top-level closed sum",
                sum.visibility()
            ),
        }
        .into());
    }
    if !crate::lang::type_lowering::java::is_identifier(sum.name())
        || lang.reserved_words().contains(&sum.name())
    {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: sum.name().to_string(),
            reason: "Java closed-sum names require a valid non-keyword identifier".to_string(),
        }
        .into());
    }
    if sum.cases().is_empty() {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: sum.name().to_string(),
            reason: "Java sealed closed sums require at least one permitted case".to_string(),
        }
        .into());
    }
    for case in sum.cases() {
        if !crate::lang::type_lowering::java::is_identifier(case.name())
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
    lang: &Java,
    sum: ValidatedClosedSum<'_>,
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    let mut block = CodeBlock::builder();
    emit_doc(&mut block, lang, sum.intent());
    emit_annotations(&mut block, sum.intent(), "@", "")?;
    block.add(
        &format!(
            "{}sealed interface {} {{",
            lang.render_visibility(sum.visibility(), DeclarationContext::TopLevel),
            sum.name()
        ),
        (),
    );
    block.add_line();
    block.add("%>", ());
    for (index, case) in sum.cases().enumerate() {
        if index > 0 {
            block.add_line();
        }
        emit_case_doc(&mut block, lang, case.intent());
        emit_case_annotations(&mut block, case.intent(), "@", "")?;
        if case.positional_payload().is_empty() && case.record_payload().is_none() {
            block.push_nodes(java_layout::closed_sum_unit_header(case.name(), sum.name()).nodes);
            block.add_line();
            block.add("%>", ());
            block.add("INSTANCE", ());
            block.add_line();
            block.add("%<}", ());
            block.add_line();
        } else if !case.positional_payload().is_empty() {
            let components: Vec<CodeBlock> = case
                .positional_payload()
                .iter()
                .enumerate()
                .map(|(payload_index, payload)| {
                    java_layout::type_and_name(
                        CodeBlock {
                            nodes: vec![CodeNode::TypeRef(payload.clone())],
                        },
                        &format!("value{payload_index}"),
                    )
                })
                .collect();
            block.push_nodes(
                java_layout::closed_sum_record_case(
                    case.name(),
                    java_layout::record_components(components),
                    sum.name(),
                )
                .nodes,
            );
            block.add_line();
        } else if let Some(fields) = case.record_payload() {
            let components = lang.lower_fields(fields.clone())?;
            block.push_nodes(
                java_layout::closed_sum_record_case(case.name(), components, sum.name()).nodes,
            );
            block.add_line();
        }
    }
    block.add("%<}", ());
    block.add_line();
    Ok(vec![block.build()?])
}
