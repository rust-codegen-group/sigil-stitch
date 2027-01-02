//! C#-owned complete type-declaration grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::CodeNode;
use crate::error::{SigilStitchError, TypeDeclarationError};
use crate::lang::csharp::CSharp;
use crate::lang::csharp_constraints;
use crate::lang::csharp_layout::{self, BodyEmptiness, TypeHeaderParts};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};
use crate::spec::type_spec::{TypeIntent, ValidatedType};

use super::common;

pub(crate) fn validate(lang: &CSharp, type_: TypeIntent<'_>) -> Result<(), SigilStitchError> {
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
        &[Visibility::Inherited, Visibility::Public],
        &[TypeKind::Class],
    )?;
    if lang.reserved_words().contains(&type_.name()) {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: type_.name().to_string(),
            reason: "C# reserves this declaration identifier".to_string(),
        }
        .into());
    }
    common::validate_ordinary_type_parameters(
        type_,
        lang.file_extension(),
        common::is_identifier,
        lang.reserved_words(),
    )?;
    common::validate_constraint_subjects(type_, lang.file_extension(), type_.where_constraints())?;
    for parameter in type_.type_params() {
        csharp_constraints::validate_type_constraint_bounds(type_, &parameter)?;
    }
    if type_.kind() == TypeKind::Class && type_.nominal_super_types().len() > 1 {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: type_.name().to_string(),
            reason: "C# classes may inherit from at most one base class".to_string(),
        }
        .into());
    }
    Ok(())
}

pub(crate) fn lower(
    lang: &CSharp,
    type_: ValidatedType<'_>,
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    let mut block = CodeBlock::builder();
    common::emit_doc(&mut block, lang, &type_);
    common::emit_structured_annotations(&mut block, &type_, "[", "]")?;
    common::emit_raw_annotations(&mut block, &type_);

    let mut prefix = String::new();
    prefix.push_str(
        lang.render_visibility(type_.modifiers().visibility, DeclarationContext::TopLevel),
    );
    if type_.modifiers().is_abstract {
        prefix.push_str("abstract ");
    }
    prefix.push_str(match type_.kind() {
        TypeKind::Class => "class ",
        TypeKind::Struct => "struct ",
        TypeKind::Interface | TypeKind::Trait => "interface ",
        TypeKind::Enum => "enum ",
        TypeKind::TypeAlias | TypeKind::Newtype => unreachable!(),
    });
    prefix.push_str(type_.name());

    let type_param_views = type_.type_params();
    let type_params: Vec<&str> = type_param_views
        .iter()
        .map(|parameter| parameter.name())
        .collect();
    let bases: Vec<CodeBlock> = type_
        .nominal_super_types()
        .iter()
        .chain(type_.implemented_types())
        .map(|base| CodeBlock {
            nodes: vec![CodeNode::TypeRef(base.clone())],
        })
        .collect();
    let where_constraints =
        csharp_constraints::collect_where_constraints(&type_param_views, type_.where_constraints());

    let emptiness = if type_.variants().is_none()
        && type_.fields().is_none()
        && type_.methods().is_empty()
        && type_.extra_members().is_empty()
    {
        BodyEmptiness::Empty
    } else {
        BodyEmptiness::NonEmpty
    };

    let header = csharp_layout::type_declaration_header(TypeHeaderParts {
        prefix,
        type_params: &type_params,
        bases,
        where_constraints,
        emptiness,
    });
    block.push_nodes(header.nodes);
    block.add_line();
    if emptiness == BodyEmptiness::Empty {
        return Ok(vec![block.build()?]);
    }

    block.add("%>", ());
    let mut emitted_section = common::emit_variants(&mut block, lang, &type_)?;
    if type_.fields().is_some() {
        emitted_section |= common::emit_fields(&mut block, lang, &type_)?;
    }
    if !type_.methods().is_empty() {
        if emitted_section {
            block.add_line();
        }
        emitted_section |= common::emit_methods(&mut block, lang, &type_)?;
    }
    if !type_.extra_members().is_empty() {
        if emitted_section {
            block.add_line();
        }
        common::emit_extra_members(&mut block, &type_);
    }
    block.add("%<}", ());
    block.add_line();
    Ok(vec![block.build()?])
}
