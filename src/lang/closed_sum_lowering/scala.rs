//! Scala-owned ClosedSum declaration grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::{ClosedSumError, SigilStitchError, TypeDeclarationError};
use crate::lang::field_lowering::scala::record_payload_items;
use crate::lang::scala::Scala;
use crate::lang::scala_layout;
use crate::lang::{CodeLang, RendererLang, ValidatedClosedSum};
use crate::spec::closed_sum_spec::ClosedSumIntent;
use crate::spec::modifiers::{DeclarationContext, Visibility};

use super::{emit_case_doc, emit_doc};

pub(crate) fn validate(lang: &Scala, sum: ClosedSumIntent<'_>) -> Result<(), SigilStitchError> {
    if !matches!(
        sum.visibility(),
        Visibility::Inherited | Visibility::Public | Visibility::Private
    ) {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: sum.name().to_string(),
            reason: format!(
                "Scala does not support {:?} visibility for a top-level closed sum",
                sum.visibility()
            ),
        }
        .into());
    }
    if !crate::lang::type_lowering::scala::is_identifier(sum.name())
        || lang.reserved_words().contains(&sum.name())
    {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: sum.name().to_string(),
            reason: "Scala closed-sum names require a valid non-keyword identifier".to_string(),
        }
        .into());
    }
    if sum.cases().is_empty() {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: sum.name().to_string(),
            reason: "Scala closed sums require at least one case".to_string(),
        }
        .into());
    }
    if !sum.type_params().is_empty() {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: sum.name().to_string(),
            reason: "Scala closed sums with type parameters are unsupported until every case can preserve the root type arguments".to_string(),
        }
        .into());
    }
    if !sum.where_constraints().is_empty() {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: sum.name().to_string(),
            reason:
                "Scala closed sums do not support declaration constraints without generic cases"
                    .to_string(),
        }
        .into());
    }
    for case in sum.cases() {
        if !crate::lang::type_lowering::scala::is_identifier(case.name())
            || lang.reserved_words().contains(&case.name())
        {
            return Err(ClosedSumError::InvalidClosedSumCase {
                language: lang.file_extension().to_string(),
                type_name: sum.name().to_string(),
                case_name: case.name().to_string(),
                reason: "case name is not a valid non-keyword identifier".to_string(),
            }
            .into());
        }
    }
    Ok(())
}

pub(crate) fn lower(
    lang: &Scala,
    sum: ValidatedClosedSum<'_>,
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    let mut block = CodeBlock::builder();
    emit_doc(&mut block, lang, sum.intent());
    scala_layout::emit_annotations(&mut block, sum.intent().annotation_specs());
    for annotation in sum.intent().annotations() {
        block.add_code(annotation.clone());
        block.add_line();
    }
    block.add(
        &format!(
            "{}enum {} {{",
            lang.render_visibility(sum.visibility(), DeclarationContext::TopLevel),
            sum.name()
        ),
        (),
    );
    block.add_line();
    block.add("%>", ());
    for case in sum.cases() {
        emit_case_doc(&mut block, lang, case.intent());
        scala_layout::emit_annotations(&mut block, case.intent().annotation_specs());
        for annotation in case.intent().annotations() {
            block.add_code(annotation.clone());
            block.add_line();
        }
        block.add(&format!("case {}", case.name()), ());
        if !case.positional_payload().is_empty() {
            let items = case
                .positional_payload()
                .iter()
                .enumerate()
                .map(|(index, payload)| scala_layout::typed_name(format!("value{index}"), payload))
                .collect();
            block.push_nodes(scala_layout::case_payload(items).nodes);
        } else if let Some(fields) = case.record_payload() {
            block.push_nodes(
                scala_layout::case_payload(record_payload_items(lang, fields.clone())).nodes,
            );
        }
        block.add_line();
    }
    block.add("%<}", ());
    block.add_line();
    Ok(vec![block.build()?])
}
