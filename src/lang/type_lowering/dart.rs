//! Dart-owned complete type-declaration grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::{SigilStitchError, TypeDeclarationError};
use crate::lang::RendererLang;
use crate::lang::dart::Dart;
use crate::lang::dart_layout::{self, BodyEmptiness, TypeHeaderParts};
use crate::spec::modifiers::{TypeKind, Visibility};
use crate::spec::type_spec::{TypeIntent, ValidatedType};
use crate::spec::where_spec::{GenericParamView, WhereConstraint};
use crate::type_name::TypeName;

use super::common;

pub(crate) fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|ch| ch == '_' || ch == '$' || ch.is_ascii_alphabetic())
        && chars.all(|ch| ch == '_' || ch == '$' || ch.is_ascii_alphanumeric())
}

pub(crate) fn validate(lang: &Dart, type_: TypeIntent<'_>) -> Result<(), SigilStitchError> {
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
        &[Visibility::Inherited],
        &[TypeKind::Class, TypeKind::Struct],
    )?;
    if lang.reserved_words().contains(&type_.name()) {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: type_.name().to_string(),
            reason: "Dart reserves this declaration identifier".to_string(),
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
                reason: "Dart type declarations do not support context bounds".to_string(),
            }
            .into());
        }
        if parameter_bounds(&parameter, type_.where_constraints()).len() > 1 {
            return Err(TypeDeclarationError::InvalidTypeParameter {
                type_name: type_.name().to_string(),
                parameter_name: parameter.name().to_string(),
                reason: "Dart type parameters accept at most one upper bound".to_string(),
            }
            .into());
        }
    }
    common::validate_constraint_subjects(type_, lang.file_extension(), type_.where_constraints())?;
    if type_.nominal_super_types().len() > 1 {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: type_.name().to_string(),
            reason: "Dart declarations may extend at most one superclass".to_string(),
        }
        .into());
    }
    if type_.kind() == TypeKind::Enum && type_.variants().is_empty() {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: type_.name().to_string(),
            reason: "Dart enum declarations require at least one value".to_string(),
        }
        .into());
    }
    Ok(())
}

pub(crate) fn lower(
    lang: &Dart,
    type_: ValidatedType<'_>,
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    let mut block = CodeBlock::builder();
    common::emit_doc(&mut block, lang, &type_);
    common::emit_structured_annotations(&mut block, &type_, "@", "")?;
    common::emit_raw_annotations(&mut block, &type_);

    if type_.kind() == TypeKind::TypeAlias {
        let target = type_.target_type().expect("validated target").clone();
        block.add_code(dart_layout::typedef_declaration(
            type_.name(),
            lower_type_parameters(&type_),
            target,
        ));
        block.add_line();
        return Ok(vec![block.build()?]);
    }

    let has_non_variant_members = type_.fields().is_some()
        || !type_.methods().is_empty()
        || !type_.extra_members().is_empty();

    if type_.kind() == TypeKind::Enum
        && !has_non_variant_members
        && let Some(validated_variants) = type_.variants()
        && validated_variants.variants().iter().all(|variant| {
            variant.doc().is_empty()
                && variant.annotation_specs().is_empty()
                && variant.annotations().is_empty()
        })
    {
        let variants = validated_variants
            .variants()
            .iter()
            .map(|variant| CodeBlock::of("%L", variant.name()))
            .collect::<Result<Vec<_>, _>>()?;
        block.add("enum %L", type_.name());
        block.add_code(dart_layout::enum_inline_body(variants));
        block.add_line();
        return Ok(vec![block.build()?]);
    }

    let mut prefix = String::new();
    if type_.modifiers().is_abstract
        || matches!(type_.kind(), TypeKind::Interface | TypeKind::Trait)
    {
        prefix.push_str("abstract ");
    }
    prefix.push_str(if type_.kind() == TypeKind::Enum {
        "enum "
    } else {
        "class "
    });
    prefix.push_str(type_.name());

    let is_empty_body = type_.variants().is_none() && !has_non_variant_members;
    let header = dart_layout::type_declaration_header(TypeHeaderParts {
        prefix,
        type_params: lower_type_parameters(&type_),
        extends: type_.nominal_super_types().first().cloned(),
        implements: type_.implemented_types().to_vec(),
        emptiness: if is_empty_body {
            BodyEmptiness::Empty
        } else {
            BodyEmptiness::NonEmpty
        },
    });
    block.add_code(header);
    block.add_line();
    if is_empty_body {
        return Ok(vec![block.build()?]);
    }

    block.add("%>", ());
    let variants = common::emit_variants(&mut block, lang, &type_)?;
    if variants && has_non_variant_members {
        block.add_line();
    }
    let fields = common::emit_fields(&mut block, lang, &type_)?;
    if fields && !type_.methods().is_empty() {
        block.add_line();
    }
    common::emit_methods(&mut block, lang, &type_)?;
    common::emit_extra_members(&mut block, &type_);
    block.add("%<}", ());
    block.add_line();
    Ok(vec![block.build()?])
}

fn lower_type_parameters(type_: &ValidatedType<'_>) -> Vec<CodeBlock> {
    type_
        .type_params()
        .iter()
        .map(|parameter| {
            let bound = parameter_bounds(parameter, type_.where_constraints())
                .into_iter()
                .next();
            dart_layout::type_parameter(parameter.name(), bound)
        })
        .collect()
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
