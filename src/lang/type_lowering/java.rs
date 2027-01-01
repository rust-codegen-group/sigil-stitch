//! Java-owned complete type-declaration grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::CodeNode;
use crate::error::{SigilStitchError, TypeDeclarationError};
use crate::lang::java::Java;
use crate::lang::java_layout;
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};
use crate::spec::type_spec::{TypeIntent, ValidatedType};
use crate::spec::where_spec::{GenericParamView, WhereConstraint};
use crate::type_name::TypeName;

use super::common;

pub(crate) fn is_identifier(name: &str) -> bool {
    use unicode_general_category::{GeneralCategory, get_general_category};

    fn is_start(ch: char) -> bool {
        use GeneralCategory::*;
        matches!(
            get_general_category(ch),
            UppercaseLetter
                | LowercaseLetter
                | TitlecaseLetter
                | ModifierLetter
                | OtherLetter
                | LetterNumber
                | CurrencySymbol
                | ConnectorPunctuation
        )
    }

    fn is_continue(ch: char) -> bool {
        use GeneralCategory::*;
        is_start(ch)
            || matches!(
                get_general_category(ch),
                NonspacingMark | SpacingMark | DecimalNumber | Format
            )
    }

    let mut chars = name.chars();
    chars.next().is_some_and(|ch| ch == '$' || is_start(ch))
        && chars.all(|ch| ch == '$' || is_continue(ch))
}

pub(crate) fn validate(lang: &Java, type_: TypeIntent<'_>) -> Result<(), SigilStitchError> {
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
        &[
            TypeKind::Class,
            TypeKind::Struct,
            TypeKind::Interface,
            TypeKind::Trait,
        ],
    )?;
    if lang.reserved_words().contains(&type_.name()) {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: type_.name().to_string(),
            reason: "Java reserves this declaration identifier".to_string(),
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
                reason: "Java type declarations do not support context bounds".to_string(),
            }
            .into());
        }
    }
    common::validate_constraint_subjects(type_, lang.file_extension(), type_.where_constraints())?;
    if let Some((parameter_name, first, second)) = crate::lang::java::conflicting_bound_erasures(
        &type_.type_params(),
        type_.where_constraints(),
    ) {
        return Err(TypeDeclarationError::InvalidTypeParameter {
            type_name: type_.name().to_string(),
            parameter_name: parameter_name.to_string(),
            reason: format!(
                "Java bounds {first:?} and {second:?} have the same erased type; distinct bounds require pairwise-distinct erasures"
            ),
        }.into());
    }
    if matches!(type_.kind(), TypeKind::Class | TypeKind::Struct)
        && type_.nominal_super_types().len() > 1
    {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: type_.name().to_string(),
            reason: "Java classes may extend at most one superclass".to_string(),
        }
        .into());
    }
    Ok(())
}

pub(crate) fn lower(
    lang: &Java,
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
    if type_.modifiers().is_abstract {
        prefix.push_str("abstract ");
    }
    let kind = match type_.kind() {
        TypeKind::Class | TypeKind::Struct => {
            prefix.push_str("class ");
            java_layout::JavaTypeDeclKind::ClassOrInterface
        }
        TypeKind::Interface | TypeKind::Trait => {
            prefix.push_str("interface ");
            java_layout::JavaTypeDeclKind::ClassOrInterface
        }
        TypeKind::Enum => {
            prefix.push_str("enum ");
            java_layout::JavaTypeDeclKind::Enum
        }
        TypeKind::TypeAlias | TypeKind::Newtype => unreachable!(),
    };
    prefix.push_str(type_.name());

    let type_params: Vec<CodeBlock> = type_
        .type_params()
        .iter()
        .map(|parameter| {
            let bounds = parameter_bounds(parameter, type_.where_constraints());
            java_layout::type_parameter(parameter.name(), &bounds)
        })
        .collect();
    let extends: Vec<CodeBlock> = type_
        .nominal_super_types()
        .iter()
        .map(|base| CodeBlock {
            nodes: vec![CodeNode::TypeRef(base.clone())],
        })
        .collect();
    let implements: Vec<CodeBlock> = type_
        .implemented_types()
        .iter()
        .map(|implemented| CodeBlock {
            nodes: vec![CodeNode::TypeRef(implemented.clone())],
        })
        .collect();
    let emptiness = if type_.variants().is_none()
        && type_.fields().is_none()
        && type_.properties().is_empty()
        && type_.methods().is_empty()
        && type_.extra_members().is_empty()
    {
        java_layout::BodyEmptiness::Empty
    } else {
        java_layout::BodyEmptiness::NonEmpty
    };

    block.push_nodes(
        java_layout::type_declaration_header(
            prefix,
            type_params,
            extends,
            implements,
            kind,
            emptiness,
        )
        .nodes,
    );
    block.add_line();
    if emptiness == java_layout::BodyEmptiness::Empty {
        return Ok(vec![block.build()?]);
    }
    block.add("%>", ());
    let mut emitted_section = common::emit_variants(&mut block, lang, &type_)?;
    if type_.fields().is_some() {
        if emitted_section {
            block.add_line();
        }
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

fn parameter_bounds<'a>(
    parameter: &'a GenericParamView<'_>,
    constraints: &'a [WhereConstraint],
) -> Vec<&'a TypeName> {
    let explicit_bounds = constraints
        .iter()
        .filter(|constraint| constraint.parameter_subject_name() == Some(parameter.name()))
        .flat_map(WhereConstraint::bounds);
    crate::lang::java::deduplicated_bounds(parameter.bounds().iter().chain(explicit_bounds))
}
