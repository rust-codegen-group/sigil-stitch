//! Scala-owned complete type-declaration grammar.

#![deny(deprecated)]

use std::collections::HashMap;

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::error::{SigilStitchError, TypeDeclarationError};
use crate::lang::scala::{Scala, getter_conflict};
use crate::lang::scala_layout::{self, BodyEmptiness, EmptyCtorParens, TypeHeaderParts};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};
use crate::spec::parameter_spec::ParameterSpec;
use crate::spec::type_spec::{TypeIntent, ValidatedType};
use crate::spec::where_spec::{GenericParamDomain, GenericParamView, WhereConstraint};
use crate::type_name::TypeName;

use super::common;

pub(crate) fn validate(lang: &Scala, type_: TypeIntent<'_>) -> Result<(), SigilStitchError> {
    for parameter in type_.generic_params() {
        if !parameter.has_kind_or_pack_domain() {
            continue;
        }
        crate::lang::scala::validate_generic_domain(&parameter)?;
    }
    common::validate_declaration(
        type_,
        lang.file_extension(),
        is_identifier,
        &[
            Visibility::Inherited,
            Visibility::Public,
            Visibility::Private,
        ],
        &[TypeKind::Class],
    )?;
    if lang.reserved_words().contains(&type_.name()) {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: type_.name().to_string(),
            reason: "Scala reserves this declaration identifier".to_string(),
        }
        .into());
    }
    common::validate_ordinary_type_parameters(
        type_,
        lang.file_extension(),
        is_identifier,
        lang.reserved_words(),
    )?;
    let mut constructor_parameters = HashMap::new();
    for parameter in type_.primary_constructor_parameters() {
        if !is_identifier(parameter.name())
            || parameter.name() == "_"
            || parameter.param_type().is_empty()
            || parameter.is_variadic()
        {
            return Err(TypeDeclarationError::InvalidTypeDeclaration {
                type_name: type_.name().to_string(),
                reason: format!(
                    "invalid Scala primary-constructor parameter {:?}",
                    parameter.name()
                ),
            }
            .into());
        }
        if constructor_parameters
            .insert(parameter.name(), parameter)
            .is_some()
        {
            return Err(TypeDeclarationError::InvalidTypeDeclaration {
                type_name: type_.name().to_string(),
                reason: format!(
                    "duplicate Scala primary-constructor parameter {:?}",
                    parameter.name()
                ),
            }
            .into());
        }
        if parameter.is_property() && parameter.is_mutable_property() {
            return Err(TypeDeclarationError::InvalidTypeDeclaration {
                type_name: type_.name().to_string(),
                reason: format!(
                    "primary-constructor parameter {:?} cannot be both val and var",
                    parameter.name()
                ),
            }
            .into());
        }
        // In a case class even a plain constructor parameter is a val.
        if (type_.kind() == TypeKind::Struct
            || parameter.is_property()
            || parameter.is_mutable_property())
            && let Some(reason) = getter_conflict(parameter.name(), Some(type_.kind()))
        {
            return Err(TypeDeclarationError::InvalidTypeDeclaration {
                type_name: type_.name().to_string(),
                reason: format!(
                    "primary-constructor parameter {:?}: {reason}",
                    parameter.name()
                ),
            }
            .into());
        }
        if parameter.has_storage_visibility()
            && !matches!(
                parameter.storage_visibility(),
                Visibility::Public | Visibility::Private | Visibility::Protected
            )
        {
            return Err(TypeDeclarationError::InvalidTypeDeclaration {
                type_name: type_.name().to_string(),
                reason: format!(
                    "Scala primary-constructor property {:?} does not support {:?} visibility",
                    parameter.name(),
                    parameter.storage_visibility()
                ),
            }
            .into());
        }
        if parameter.default_value().is_some_and(CodeBlock::is_empty) {
            return Err(TypeDeclarationError::InvalidTypeDeclaration {
                type_name: type_.name().to_string(),
                reason: format!(
                    "Scala primary-constructor parameter {:?} has an empty default value",
                    parameter.name()
                ),
            }
            .into());
        }
    }
    if !constructor_parameters.is_empty() {
        validate_constructor_members(type_, &constructor_parameters)?;
    }
    common::validate_constraint_subjects(type_, lang.file_extension(), type_.where_constraints())?;
    if matches!(type_.kind(), TypeKind::Class | TypeKind::Struct)
        && type_.nominal_super_types().len() > 1
    {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: type_.name().to_string(),
            reason: "Scala classes may inherit from at most one superclass".to_string(),
        }
        .into());
    }
    Ok(())
}

fn validate_constructor_members(
    type_: TypeIntent<'_>,
    parameters: &HashMap<&str, &ParameterSpec>,
) -> Result<(), SigilStitchError> {
    let conflict = |name: &str, member: &str| SigilStitchError::TypeDeclaration {
        source: TypeDeclarationError::InvalidTypeDeclaration {
            type_name: type_.name().to_string(),
            reason: format!(
                "Scala primary-constructor parameter {name:?} conflicts with a {member}"
            ),
        },
    };
    // Even a plain class parameter occupies a private name inside the class.
    for field in type_.fields() {
        if parameters.contains_key(field.name()) {
            return Err(conflict(field.name(), "field"));
        }
    }
    for property in type_.properties() {
        let Some(parameter) = parameters.get(property.name()) else {
            continue;
        };
        if property.getter().is_some() {
            return Err(conflict(property.name(), "getter"));
        }
        if parameter.is_mutable_property() && parameter.param_type() == property.property_type() {
            return Err(conflict(
                property.name(),
                "setter with the same parameter type",
            ));
        }
    }
    for method in type_.methods() {
        if method.name() != "this"
            && method.params.is_empty()
            && parameters.contains_key(method.name())
        {
            return Err(conflict(method.name(), "zero-argument method"));
        }
    }
    Ok(())
}

pub(crate) fn lower(
    lang: &Scala,
    type_: ValidatedType<'_>,
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    let visibility =
        lang.render_visibility(type_.modifiers().visibility, DeclarationContext::TopLevel);
    if type_.kind() == TypeKind::TypeAlias {
        let mut block = CodeBlock::builder();
        preamble(&mut block, lang, &type_);
        let params = type_parameters(&type_)?;
        let target = type_.target_type().expect("validated target").clone();
        let decl = scala_layout::type_alias_declaration(
            format!("{visibility}type {}", type_.name()),
            params,
            target,
        );
        block.push_nodes(decl.nodes);
        block.add_line();
        return Ok(vec![block.build()?]);
    }
    if type_.kind() == TypeKind::Newtype {
        let mut block = CodeBlock::builder();
        preamble(&mut block, lang, &type_);
        let params = type_parameters(&type_)?;
        let target = type_.target_type().expect("validated target").clone();
        let decl = scala_layout::newtype_declaration(
            format!("{visibility}class {}", type_.name()),
            params,
            target,
        );
        block.push_nodes(decl.nodes);
        block.add_line();
        return Ok(vec![block.build()?]);
    }

    let mut block = CodeBlock::builder();
    preamble(&mut block, lang, &type_);
    let mut prefix = String::from(visibility);
    if type_.modifiers().is_abstract {
        prefix.push_str("abstract ");
    }
    prefix.push_str(match type_.kind() {
        TypeKind::Class => "class ",
        TypeKind::Struct => "case class ",
        TypeKind::Interface | TypeKind::Trait => "trait ",
        TypeKind::Enum => "enum ",
        TypeKind::TypeAlias | TypeKind::Newtype => unreachable!(),
    });
    prefix.push_str(type_.name());

    let type_params = type_parameters(&type_)?;
    let primary_ctor_params =
        primary_constructor_items(lang, type_.primary_constructor_parameters());
    let empty_ctor_parens = if type_.kind() == TypeKind::Struct {
        EmptyCtorParens::Emit
    } else {
        EmptyCtorParens::Omit
    };
    let bases: Vec<TypeName> = type_
        .nominal_super_types()
        .iter()
        .chain(type_.implemented_types())
        .cloned()
        .collect();
    let is_empty = type_.variants().is_none()
        && type_.fields().is_none()
        && type_.properties().is_empty()
        && type_.methods().is_empty()
        && type_.extra_members().is_empty();
    let emptiness = if is_empty {
        BodyEmptiness::Empty
    } else {
        BodyEmptiness::NonEmpty
    };

    let header = scala_layout::type_declaration_header(
        TypeHeaderParts {
            prefix,
            type_params,
            primary_ctor_params,
            empty_ctor_parens,
            bases,
            emptiness,
        },
        lang.indent_unit(),
    );
    block.push_nodes(header.nodes);
    block.add_line();
    if emptiness == BodyEmptiness::Empty {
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

fn type_parameters(type_: &ValidatedType<'_>) -> Result<Vec<CodeBlock>, SigilStitchError> {
    let mut items = Vec::with_capacity(type_.type_params().len());
    for parameter in type_.type_params() {
        let kind_suffix = match parameter.domain().as_ref() {
            GenericParamDomain::Single { kind: Some(kind) } => {
                crate::lang::scala::generic_kind_suffix(kind)?
            }
            _ => String::new(),
        };
        let bounds: Vec<TypeName> = parameter_bounds(&parameter, type_.where_constraints())
            .into_iter()
            .cloned()
            .collect();
        items.push(scala_layout::type_parameter(
            parameter.name(),
            &kind_suffix,
            &bounds,
            parameter.context_bounds(),
        ));
    }
    Ok(items)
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

fn preamble(block: &mut CodeBlockBuilder, lang: &Scala, type_: &ValidatedType<'_>) {
    common::emit_doc(block, lang, type_);
    scala_layout::emit_annotations(block, type_.annotation_specs());
    common::emit_raw_annotations(block, type_);
}

fn primary_constructor_items(lang: &Scala, parameters: &[ParameterSpec]) -> Vec<CodeBlock> {
    parameters
        .iter()
        .enumerate()
        .map(|(index, parameter)| {
            let mut prefix = String::new();
            if parameter.has_storage_visibility() {
                prefix.push_str(
                    lang.render_visibility(
                        parameter.storage_visibility(),
                        DeclarationContext::Member,
                    ),
                );
            }
            if parameter.is_mutable_property() {
                prefix.push_str("var ");
            } else if parameter.is_property() {
                prefix.push_str("val ");
            }
            let starts_clause =
                index == 0 && !parameter.is_property() && !parameter.is_mutable_property();
            scala_layout::parameter_item(
                &prefix,
                lang.escape_parameter_name(parameter.name(), starts_clause),
                parameter.param_type(),
                parameter.default_value().cloned(),
            )
        })
        .collect()
}

pub(crate) fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|character| {
        character == '_' || character == '$' || unicode_ident::is_xid_start(character)
    }) && chars.all(|character| character == '$' || unicode_ident::is_xid_continue(character))
}
