//! OCaml-owned complete type-declaration grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::code_node::CodeNode;
use crate::error::{SigilStitchError, TypeDeclarationError};
use crate::lang::ocaml::{OCaml, OcamlAttachedRhsKind};
use crate::lang::ocaml_layout;
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{TypeKind, Visibility};
use crate::spec::type_spec::{TypeIntent, ValidatedType};

use super::common;

pub(crate) fn validate(lang: &OCaml, type_: TypeIntent<'_>) -> Result<(), SigilStitchError> {
    for parameter in type_.generic_params() {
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
                type_name: type_.name().into(),
                parameter_name: parameter.name().into(),
                reason: "this binding domain has no representation in this declaration".into(),
            }
            .into());
        }
    }
    common::validate_declaration(
        type_,
        lang.file_extension(),
        common::is_identifier,
        &[Visibility::Inherited],
        &[],
    )?;
    if type_.name() == "_"
        || !is_lowercase_identifier(type_.name())
        || lang.reserved_words().contains(&type_.name())
    {
        return Err(invalid(
            type_,
            "OCaml type declarations require a lowercase non-keyword identifier",
        ));
    }
    for parameter in type_.type_params() {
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
                type_name: type_.name().to_string(),
                parameter_name: parameter.name().to_string(),
                reason: "OCaml type parameters require a lowercase type-variable identifier"
                    .to_string(),
            }
            .into());
        }
    }
    if matches!(type_.kind(), TypeKind::Struct | TypeKind::Class)
        && type_.fields().is_empty()
        && type_.extra_members().is_empty()
    {
        return Err(invalid(type_, "OCaml does not permit an empty record type"));
    }
    if type_.kind() == TypeKind::Enum
        && type_.variants().is_empty()
        && type_.extra_members().is_empty()
    {
        return Err(invalid(
            type_,
            "OCaml does not permit an empty variant type",
        ));
    }
    Ok(())
}

pub(crate) fn lower(
    lang: &OCaml,
    type_: ValidatedType<'_>,
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    let mut block = CodeBlock::builder();
    let doc_before = type_.kind() == TypeKind::Enum;
    if doc_before {
        common::emit_doc(&mut block, lang, &type_);
    }

    block.add("type ", ());
    emit_parameters(&mut block, &type_);
    block.add("%L", type_.name());

    match type_.kind() {
        TypeKind::TypeAlias => {
            let Some(target) = type_.target_type() else {
                return Err(TypeDeclarationError::InvalidTypeDeclaration {
                    type_name: type_.name().to_string(),
                    reason: "OCaml type aliases require a target type".to_string(),
                }
                .into());
            };
            let rhs = CodeBlock {
                nodes: vec![CodeNode::TypeRef(target.clone())],
            };
            block.add_code(ocaml_layout::attached_rhs(
                rhs,
                OcamlAttachedRhsKind::Equals,
            ));
            block.add_line();
        }
        TypeKind::Struct | TypeKind::Class => {
            block.add(" =", ());
            let fields = type_
                .fields()
                .map(|validated| crate::lang::field_lowering::ocaml::field_parts(lang, validated))
                .unwrap_or_default();
            let extra_members = type_.extra_members().to_vec();
            block.add_code(ocaml_layout::record_type_body(
                fields,
                extra_members,
                lang.indent_unit(),
            ));
            block.add_line();
        }
        TypeKind::Enum => {
            block.add(" =", ());
            if let Some(variants) = type_.variants() {
                block.add_code(lang.lower_variants(variants.clone())?);
            }
            if !type_.extra_members().is_empty() {
                block.add_line();
                block.add("%>", ());
                common::emit_extra_members(&mut block, &type_);
                block.add("%<", ());
            } else {
                block.add_line();
            }
        }
        TypeKind::Interface | TypeKind::Trait | TypeKind::Newtype => {
            return Err(TypeDeclarationError::UnsupportedTypeKind {
                language: lang.file_extension().to_string(),
                kind: type_.kind(),
                type_name: type_.name().to_string(),
            }
            .into());
        }
    }

    if !doc_before {
        common::emit_doc(&mut block, lang, &type_);
    }
    Ok(vec![block.build()?])
}

fn emit_parameters(block: &mut CodeBlockBuilder, type_: &ValidatedType<'_>) {
    let params: Vec<String> = type_
        .type_params()
        .iter()
        .map(|parameter| ocaml_parameter(parameter.name()))
        .collect();
    if !params.is_empty() {
        block.add_code(ocaml_layout::type_parameters(params));
    }
}

pub(crate) fn ocaml_parameter(name: &str) -> String {
    if name.starts_with('\'') {
        name.to_string()
    } else {
        format!("'{name}")
    }
}

pub(crate) fn is_lowercase_identifier(name: &str) -> bool {
    name.chars()
        .next()
        .is_some_and(|character| character == '_' || character.is_lowercase())
        && name
            .chars()
            .all(|character| character == '_' || character == '\'' || character.is_alphanumeric())
}

fn invalid(type_: TypeIntent<'_>, reason: &str) -> SigilStitchError {
    TypeDeclarationError::InvalidTypeDeclaration {
        type_name: type_.name().to_string(),
        reason: reason.to_string(),
    }
    .into()
}
