//! Scala-owned complete type-declaration grammar.

#![deny(deprecated)]

use std::collections::HashMap;

use crate::code_block::{Arg, CodeBlock, CodeBlockBuilder};
use crate::error::{SigilStitchError, TypeDeclarationError};
use crate::lang::function_lowering::inline_default_value;
use crate::lang::scala::{Scala, emit_name_and_type, getter_conflict};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};
use crate::spec::parameter_spec::ParameterSpec;
use crate::spec::type_spec::{TypeIntent, ValidatedType};
use crate::spec::where_spec::{GenericParamView, WhereConstraint};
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
    if let Some(parameter) = crate::lang::scala::invalid_raw_type_parameter(&type_.type_params()) {
        return Err(TypeDeclarationError::InvalidTypeParameter {
            type_name: type_.name().to_string(),
            parameter_name: parameter.name().to_string(),
            reason:
                "Scala higher-kinded parameter syntax must be a non-empty balanced bracket suffix"
                    .to_string(),
        }
        .into());
    }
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
    if type_.kind() == TypeKind::TypeAlias {
        let mut block = CodeBlock::builder();
        preamble(&mut block, lang, &type_)?;
        let mut arguments = Vec::new();
        let params = type_parameters(&type_, &mut arguments)?;
        arguments.push(Arg::TypeName(
            type_.target_type().expect("validated target").clone(),
        ));
        block.add(
            &format!(
                "{}type {}{params} = %T",
                lang.render_visibility(type_.modifiers().visibility, DeclarationContext::TopLevel),
                type_.name()
            ),
            arguments,
        );
        block.add_line();
        return Ok(vec![block.build()?]);
    }
    if type_.kind() == TypeKind::Newtype {
        let mut block = CodeBlock::builder();
        preamble(&mut block, lang, &type_)?;
        let mut arguments = Vec::new();
        let params = type_parameters(&type_, &mut arguments)?;
        arguments.push(Arg::TypeName(
            type_.target_type().expect("validated target").clone(),
        ));
        block.add(
            &format!(
                "{}class {}{params}(val value: %T)",
                lang.render_visibility(type_.modifiers().visibility, DeclarationContext::TopLevel),
                type_.name()
            ),
            arguments,
        );
        block.add_line();
        return Ok(vec![block.build()?]);
    }
    let mut block = CodeBlock::builder();
    preamble(&mut block, lang, &type_)?;
    let mut format = String::new();
    format.push_str(
        lang.render_visibility(type_.modifiers().visibility, DeclarationContext::TopLevel),
    );
    if type_.modifiers().is_abstract {
        format.push_str("abstract ");
    }
    format.push_str(match type_.kind() {
        TypeKind::Class => "class ",
        TypeKind::Struct => "case class ",
        TypeKind::Interface | TypeKind::Trait => "trait ",
        TypeKind::Enum => "enum ",
        TypeKind::TypeAlias | TypeKind::Newtype => unreachable!(),
    });
    format.push_str(type_.name());
    let mut arguments = Vec::new();
    format.push_str(&type_parameters(&type_, &mut arguments)?);
    if !type_.primary_constructor_parameters().is_empty() {
        format.push_str("(%L)");
        arguments.push(Arg::Code(primary_constructor(
            lang,
            type_.primary_constructor_parameters(),
        )?));
    } else if type_.kind() == TypeKind::Struct {
        format.push_str("()");
    }
    let bases: Vec<_> = type_
        .nominal_super_types()
        .iter()
        .chain(type_.implemented_types())
        .collect();
    for (index, base) in bases.into_iter().enumerate() {
        format.push_str(if index == 0 { " extends " } else { " with " });
        format.push_str("%T");
        arguments.push(Arg::TypeName(base.clone()));
    }
    format.push_str(" {");
    block.add(&format, arguments);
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

fn type_parameters(
    type_: &ValidatedType<'_>,
    arguments: &mut Vec<Arg>,
) -> Result<String, SigilStitchError> {
    if type_.type_params().is_empty() {
        return Ok(String::new());
    }
    let mut format = String::from("[");
    for (index, parameter) in type_.type_params().iter().enumerate() {
        if index > 0 {
            format.push_str(", ");
        }
        format.push_str(parameter.name());
        if let Some(kind) = parameter.kind() {
            format.push_str(&scala_kind(kind));
        }
        if let crate::spec::where_spec::GenericParamDomain::Single { kind: Some(kind) } =
            parameter.domain().as_ref()
        {
            format.push_str(&crate::lang::scala::generic_kind_suffix(kind)?);
        }
        let bounds = parameter_bounds(parameter, type_.where_constraints());
        if !bounds.is_empty() {
            format.push_str(" <: ");
            for (bound_index, bound) in bounds.into_iter().enumerate() {
                if bound_index > 0 {
                    format.push_str(" with ");
                }
                format.push_str("%T");
                arguments.push(Arg::TypeName(bound.clone()));
            }
        }
        for bound in parameter.context_bounds() {
            format.push_str(" : %T");
            arguments.push(Arg::TypeName(bound.clone()));
        }
    }
    format.push(']');
    Ok(format)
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

#[expect(
    deprecated,
    reason = "one semantic path also accepts released compatibility inputs"
)]
fn scala_kind(kind: &crate::spec::where_spec::TypeParamKind) -> String {
    match kind {
        crate::spec::where_spec::TypeParamKind::Constructor1 => "[_]".to_string(),
        crate::spec::where_spec::TypeParamKind::Constructor2 => "[_, _]".to_string(),
        crate::spec::where_spec::TypeParamKind::Raw(value) => value.clone(),
    }
}

fn preamble(
    block: &mut CodeBlockBuilder,
    lang: &Scala,
    type_: &ValidatedType<'_>,
) -> Result<(), SigilStitchError> {
    common::emit_doc(block, lang, type_);
    common::emit_structured_annotations(block, type_, "@", "")?;
    common::emit_raw_annotations(block, type_);
    Ok(())
}

fn primary_constructor(
    lang: &Scala,
    parameters: &[ParameterSpec],
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    for (index, parameter) in parameters.iter().enumerate() {
        if index > 0 {
            block.add(",%W", ());
        }
        if parameter.has_storage_visibility() {
            block.add(
                lang.render_visibility(parameter.storage_visibility(), DeclarationContext::Member),
                (),
            );
        }
        if parameter.is_mutable_property() {
            block.add("var ", ());
        } else if parameter.is_property() {
            block.add("val ", ());
        }
        let starts_clause =
            index == 0 && !parameter.is_property() && !parameter.is_mutable_property();
        emit_name_and_type(
            &mut block,
            lang.escape_parameter_name(parameter.name(), starts_clause),
            parameter.param_type(),
        );
        if let Some(default) = parameter.default_value() {
            block.add(" = %L", inline_default_value(default));
        }
    }
    block.build()
}

pub(crate) fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|character| {
        character == '_' || character == '$' || unicode_ident::is_xid_start(character)
    }) && chars.all(|character| character == '$' || unicode_ident::is_xid_continue(character))
}
