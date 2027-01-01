//! Swift-owned complete type-declaration grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::{SigilStitchError, TypeDeclarationError};
use crate::lang::swift::Swift;
use crate::lang::swift_layout::{self, BodyEmptiness};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};
use crate::spec::type_spec::{TypeIntent, ValidatedType};

use super::common;

pub(crate) fn validate(lang: &Swift, type_: TypeIntent<'_>) -> Result<(), SigilStitchError> {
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
                reason: "this binding domain has no representation in this type declaration".into(),
            }
            .into());
        }
    }
    common::validate_declaration(
        type_,
        lang.file_extension(),
        common::is_identifier,
        &[
            Visibility::Inherited,
            Visibility::Public,
            Visibility::Private,
            Visibility::PublicCrate,
        ],
        &[],
    )?;
    if lang.reserved_words().contains(&type_.name()) {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: type_.name().to_string(),
            reason: "Swift reserves this declaration identifier".to_string(),
        }
        .into());
    }
    common::validate_ordinary_type_parameters(
        type_,
        lang.file_extension(),
        common::is_identifier,
        lang.reserved_words(),
    )?;
    for parameter in type_.type_params() {
        if !parameter.context_bounds().is_empty() {
            return Err(TypeDeclarationError::InvalidTypeParameter {
                type_name: type_.name().to_string(),
                parameter_name: parameter.name().to_string(),
                reason: "Swift type declarations do not support context bounds".to_string(),
            }
            .into());
        }
    }
    common::validate_constraint_subjects(type_, lang.file_extension(), type_.where_constraints())?;
    if type_.kind() == TypeKind::Class && type_.nominal_super_types().len() > 1 {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: type_.name().to_string(),
            reason: "Swift classes may inherit from at most one superclass".to_string(),
        }
        .into());
    }
    Ok(())
}

pub(crate) fn lower(
    lang: &Swift,
    type_: ValidatedType<'_>,
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    let mut block = CodeBlock::builder();
    common::emit_doc(&mut block, lang, &type_);
    common::emit_structured_annotations(&mut block, &type_, "@", "")?;
    common::emit_raw_annotations(&mut block, &type_);

    let mut prefix = String::new();
    prefix.push_str(
        lang.render_visibility(type_.modifiers().visibility, DeclarationContext::TopLevel),
    );
    prefix.push_str(match type_.kind() {
        TypeKind::Class => "class ",
        TypeKind::Struct => "struct ",
        TypeKind::Interface | TypeKind::Trait => "protocol ",
        TypeKind::Enum => "enum ",
        TypeKind::TypeAlias | TypeKind::Newtype => unreachable!(),
    });
    prefix.push_str(type_.name());

    let bases: Vec<_> = type_
        .nominal_super_types()
        .iter()
        .chain(type_.implemented_types())
        .cloned()
        .collect();
    let is_empty = type_
        .variants()
        .is_none_or(|variants| variants.variants().is_empty())
        && type_
            .fields()
            .is_none_or(|fields| fields.fields().is_empty())
        && type_.properties().is_empty()
        && type_.methods().is_empty()
        && type_.extra_members().is_empty();
    let emptiness = if is_empty {
        BodyEmptiness::Empty
    } else {
        BodyEmptiness::NonEmpty
    };

    block.push_nodes(
        swift_layout::type_declaration_header(
            prefix,
            &type_.type_params(),
            bases,
            type_.where_constraints(),
            emptiness,
        )
        .nodes,
    );
    block.add_line();
    if is_empty {
        return Ok(vec![block.build()?]);
    }

    block.add("%>", ());
    let variants = common::emit_variants(&mut block, lang, &type_)?;
    let fields = common::emit_fields(&mut block, lang, &type_)?;
    let properties = if (variants || fields) && !type_.properties().is_empty() {
        block.add_line();
        common::emit_properties(&mut block, lang, &type_)?
    } else {
        common::emit_properties(&mut block, lang, &type_)?
    };
    if (variants || fields || properties) && !type_.methods().is_empty() {
        block.add_line();
    }
    common::emit_methods(&mut block, lang, &type_)?;
    common::emit_extra_members(&mut block, &type_);
    block.add("%<}", ());
    block.add_line();
    Ok(vec![block.build()?])
}
