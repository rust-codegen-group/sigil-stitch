//! TypeScript-owned complete type-declaration grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::CodeNode;
use crate::error::{SigilStitchError, TypeDeclarationError};
use crate::lang::RendererLang;
use crate::lang::typescript::TypeScript;
use crate::lang::typescript_layout::{self, DeclarationHeritageKind};
use crate::spec::modifiers::{TypeKind, Visibility};
use crate::spec::type_spec::{TypeIntent, ValidatedType};
use crate::spec::where_spec::{GenericParamView, WhereConstraint};
use crate::type_name::TypeName;

use super::common;

pub(crate) fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|ch| ch == '_' || ch == '$' || unicode_id_start::is_id_start(ch))
        && chars.all(|ch| {
            ch == '$'
                || ch == '\u{200c}'
                || ch == '\u{200d}'
                || unicode_id_start::is_id_continue(ch)
        })
}

pub(crate) fn validate(lang: &TypeScript, type_: TypeIntent<'_>) -> Result<(), SigilStitchError> {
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
        is_identifier,
        &[Visibility::Inherited, Visibility::Public],
        &[TypeKind::Class, TypeKind::Struct],
    )?;
    if lang.reserved_words().contains(&type_.name()) {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: type_.name().to_string(),
            reason: "TypeScript reserves this declaration identifier".to_string(),
        }
        .into());
    }
    common::validate_ordinary_type_parameters(
        type_,
        lang.file_extension(),
        is_identifier,
        lang.reserved_words(),
    )?;
    for parameter in type_.type_params() {
        if !parameter.context_bounds().is_empty() {
            return Err(TypeDeclarationError::InvalidTypeParameter {
                type_name: type_.name().to_string(),
                parameter_name: parameter.name().to_string(),
                reason: "TypeScript type declarations do not support context bounds".to_string(),
            }
            .into());
        }
    }
    common::validate_constraint_subjects(type_, lang.file_extension(), type_.where_constraints())?;
    if matches!(type_.kind(), TypeKind::Class | TypeKind::Struct)
        && type_.nominal_super_types().len() > 1
    {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: type_.name().to_string(),
            reason: "TypeScript classes may extend at most one base class".to_string(),
        }
        .into());
    }
    Ok(())
}

pub(crate) fn lower(
    lang: &TypeScript,
    type_: ValidatedType<'_>,
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    if type_.kind() == TypeKind::TypeAlias {
        let mut block = CodeBlock::builder();
        preamble(&mut block, lang, &type_)?;
        let export = if type_.modifiers().visibility == Visibility::Public {
            "export "
        } else {
            ""
        };
        block.add("%L", format!("{export}type {}", type_.name()));
        if let Some(params) = lower_type_parameters(&type_) {
            block.push_nodes(params.nodes);
        }
        let target = type_.target_type().expect("validated target");
        block.push_nodes(typescript_layout::type_alias_rhs(target).nodes);
        let statement_end = lang.render_statement_end()?;
        if !statement_end.is_empty() {
            block.add("%L", statement_end);
        }
        block.add_line();
        return Ok(vec![block.build()?]);
    }
    let mut block = CodeBlock::builder();
    preamble(&mut block, lang, &type_)?;
    let mut prefix = String::new();
    if type_.modifiers().visibility == Visibility::Public {
        prefix.push_str("export ");
    }
    if type_.modifiers().is_abstract {
        prefix.push_str("abstract ");
    }
    let (keyword, heritage_kind) = match type_.kind() {
        TypeKind::Interface | TypeKind::Trait => {
            ("interface ", Some(DeclarationHeritageKind::Interface))
        }
        TypeKind::Enum => ("enum ", None),
        TypeKind::Class | TypeKind::Struct => ("class ", Some(DeclarationHeritageKind::Class)),
        TypeKind::TypeAlias | TypeKind::Newtype => unreachable!(),
    };
    prefix.push_str(keyword);
    prefix.push_str(type_.name());

    if let Some(kind) = heritage_kind {
        let extends = type_
            .nominal_super_types()
            .iter()
            .map(|base| CodeBlock {
                nodes: vec![CodeNode::TypeRef(base.clone())],
            })
            .collect();
        let implements = type_
            .implemented_types()
            .iter()
            .map(|implemented| CodeBlock {
                nodes: vec![CodeNode::TypeRef(implemented.clone())],
            })
            .collect();
        block.push_nodes(
            typescript_layout::declaration_header(
                kind,
                CodeBlock {
                    nodes: vec![CodeNode::Literal(prefix)],
                },
                lower_type_parameters(&type_),
                extends,
                implements,
            )
            .nodes,
        );
    } else {
        block.add("%L {", prefix);
    }
    block.add_line();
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

fn lower_type_parameters(type_: &ValidatedType<'_>) -> Option<CodeBlock> {
    if type_.type_params().is_empty() {
        return None;
    }
    let items = type_
        .type_params()
        .iter()
        .map(|parameter| {
            let bounds = parameter_bounds(parameter, type_.where_constraints());
            typescript_layout::type_parameter(parameter.name(), &bounds)
        })
        .collect();
    Some(typescript_layout::type_parameters(items))
}

fn parameter_bounds<'a>(
    parameter: &'a GenericParamView<'_>,
    constraints: &'a [WhereConstraint],
) -> Vec<&'a TypeName> {
    let mut bounds = parameter.bounds().iter().collect::<Vec<_>>();
    for bound in constraints
        .iter()
        .filter(|constraint| constraint.parameter_subject_name() == Some(parameter.name()))
        .flat_map(WhereConstraint::bounds)
    {
        if !bounds.contains(&bound) {
            bounds.push(bound);
        }
    }
    bounds
}

fn preamble(
    block: &mut crate::code_block::CodeBlockBuilder,
    lang: &TypeScript,
    type_: &ValidatedType<'_>,
) -> Result<(), SigilStitchError> {
    common::emit_doc(block, lang, type_);
    common::emit_structured_annotations(block, type_, "@", "")?;
    common::emit_raw_annotations(block, type_);
    Ok(())
}
