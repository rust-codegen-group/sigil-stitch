//! OCaml-owned ClosedSum declaration grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::{ClosedSumError, SigilStitchError, TypeDeclarationError};
use crate::lang::ocaml::OCaml;
use crate::lang::ocaml_layout;
use crate::lang::type_lowering::ocaml::{is_lowercase_identifier, ocaml_parameter};
use crate::lang::variant_lowering::ocaml::lower_constructor;
use crate::lang::{RendererLang, ValidatedClosedSum};
use crate::spec::closed_sum_spec::ClosedSumIntent;
use crate::spec::modifiers::Visibility;

use super::emit_doc;

pub(crate) fn validate(lang: &OCaml, sum: ClosedSumIntent<'_>) -> Result<(), SigilStitchError> {
    for parameter in sum.generic_params() {
        if !parameter.has_kind_or_pack_domain() {
            continue;
        }
        if !matches!(
            parameter.domain().as_ref(),
            crate::spec::where_spec::GenericParamDomain::Single {
                kind: None | Some(crate::spec::where_spec::KindExpr::Type)
            }
        ) {
            return Err(TypeDeclarationError::InvalidTypeParameter {
                type_name: sum.name().into(),
                parameter_name: parameter.name().into(),
                reason: "this binding domain has no representation in this declaration".into(),
            }
            .into());
        }
    }
    if sum.visibility() != Visibility::Inherited {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: sum.name().to_string(),
            reason: "OCaml type declarations do not support explicit visibility".to_string(),
        }
        .into());
    }
    if sum.name() == "_"
        || !is_lowercase_identifier(sum.name())
        || lang.reserved_words().contains(&sum.name())
    {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: sum.name().to_string(),
            reason: "OCaml closed-sum names require a lowercase non-keyword identifier".to_string(),
        }
        .into());
    }
    let mut parameter_names = std::collections::HashSet::new();
    for parameter in sum.type_params() {
        let name = parameter
            .name()
            .strip_prefix('\'')
            .unwrap_or(parameter.name());
        if parameter.is_lifetime()
            || name == "_"
            || !is_lowercase_identifier(name)
            || lang.reserved_words().contains(&name)
        {
            return Err(TypeDeclarationError::InvalidTypeParameter {
                type_name: sum.name().to_string(),
                parameter_name: parameter.name().to_string(),
                reason: "OCaml type parameters require a lowercase type-variable identifier"
                    .to_string(),
            }
            .into());
        }
        if !parameter_names.insert(name) {
            return Err(TypeDeclarationError::InvalidTypeParameter {
                type_name: sum.name().to_string(),
                parameter_name: parameter.name().to_string(),
                reason: "OCaml type parameters must have distinct normalized names".to_string(),
            }
            .into());
        }
    }
    for case in sum.cases() {
        let mut chars = case.name().chars();
        let valid = chars.next().is_some_and(char::is_uppercase)
            && chars.all(|c| c == '_' || c == '\'' || c.is_alphanumeric());
        if !valid || lang.reserved_words().contains(&case.name()) {
            return Err(ClosedSumError::InvalidClosedSumCase {
                language: lang.file_extension().to_string(),
                type_name: sum.name().to_string(),
                case_name: case.name().to_string(),
                reason: "case name is not a valid constructor name".to_string(),
            }
            .into());
        }
        if !case.annotations().is_empty() || !case.annotation_specs().is_empty() {
            return Err(ClosedSumError::InvalidClosedSumCase {
                language: lang.file_extension().to_string(),
                type_name: sum.name().to_string(),
                case_name: case.name().to_string(),
                reason: "OCaml cases do not support annotations".to_string(),
            }
            .into());
        }
    }
    Ok(())
}

pub(crate) fn lower(
    lang: &OCaml,
    sum: ValidatedClosedSum<'_>,
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    let mut block = CodeBlock::builder();
    emit_doc(&mut block, lang, sum.intent());
    block.add("type ", ());
    let params: Vec<String> = sum
        .type_params()
        .iter()
        .map(|parameter| ocaml_parameter(parameter.name()))
        .collect();
    if !params.is_empty() {
        block.add_code(ocaml_layout::type_parameters(params));
    }
    block.add("%L =", sum.name());
    let cases: Vec<CodeBlock> = sum
        .cases()
        .map(|case| {
            lower_constructor(
                lang,
                case.name(),
                case.positional_payload(),
                case.record_payload(),
                case.doc(),
            )
        })
        .collect();
    if cases.is_empty() {
        block.add(" |", ());
        block.add_line();
        return Ok(vec![block.build()?]);
    }
    block.add_code(ocaml_layout::variant_body(cases));
    block.add_line();
    Ok(vec![block.build()?])
}
