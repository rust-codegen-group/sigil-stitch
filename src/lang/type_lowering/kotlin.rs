//! Kotlin-owned complete type-declaration grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::CodeNode;
use crate::error::{SigilStitchError, TypeDeclarationError};
use crate::lang::capability::FunctionForm;
use crate::lang::kotlin::Kotlin;
use crate::lang::kotlin_layout::{self, BodyEmptiness, TypeHeaderParts};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};
use crate::spec::parameter_spec::ParameterSpec;
use crate::spec::type_spec::{TypeIntent, ValidatedType};
use crate::type_name::TypeName;

use super::common;

pub(crate) fn validate(lang: &Kotlin, type_: TypeIntent<'_>) -> Result<(), SigilStitchError> {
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
        ],
        &[TypeKind::Class],
    )?;
    if lang.reserved_words().contains(&type_.name()) {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: type_.name().to_string(),
            reason: "Kotlin reserves this declaration identifier".to_string(),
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
                reason: "Kotlin type declarations do not support Scala-style context bounds"
                    .to_string(),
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
            reason: "Kotlin classes may inherit from at most one superclass".to_string(),
        }
        .into());
    }
    let mut constructor_names = std::collections::HashSet::new();
    for parameter in type_.primary_constructor_parameters() {
        if !common::is_identifier(parameter.name()) || parameter.name() == "_" {
            return Err(TypeDeclarationError::InvalidTypeDeclaration {
                type_name: type_.name().to_string(),
                reason: format!(
                    "Kotlin primary-constructor parameter {:?} must contain only an identifier; use property flags for val or var",
                    parameter.name()
                ),
            }.into());
        }
        if !constructor_names.insert(parameter.name()) {
            return Err(TypeDeclarationError::InvalidTypeDeclaration {
                type_name: type_.name().to_string(),
                reason: format!(
                    "duplicate Kotlin primary-constructor parameter {:?}",
                    parameter.name()
                ),
            }
            .into());
        }
        if parameter.param_type().is_empty() || parameter.is_variadic() {
            return Err(TypeDeclarationError::InvalidTypeDeclaration {
                type_name: type_.name().to_string(),
                reason: format!(
                    "invalid Kotlin primary-constructor parameter {:?}",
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
        if parameter.has_storage_visibility()
            && !matches!(
                parameter.storage_visibility(),
                Visibility::Public
                    | Visibility::Private
                    | Visibility::Protected
                    | Visibility::PublicCrate
            )
        {
            return Err(TypeDeclarationError::InvalidTypeDeclaration {
                type_name: type_.name().to_string(),
                reason: format!(
                    "Kotlin primary-constructor property {:?} does not support {:?} visibility",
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
                    "Kotlin primary-constructor parameter {:?} has an empty default value",
                    parameter.name()
                ),
            }
            .into());
        }
    }
    if type_.kind() == TypeKind::Struct {
        if type_.primary_constructor_parameters().is_empty() {
            return Err(TypeDeclarationError::InvalidTypeDeclaration {
                type_name: type_.name().to_string(),
                reason: "Kotlin data classes require at least one primary-constructor property"
                    .to_string(),
            }
            .into());
        }
        if let Some(parameter) = type_
            .primary_constructor_parameters()
            .iter()
            .find(|parameter| !parameter.is_property() && !parameter.is_mutable_property())
        {
            return Err(TypeDeclarationError::InvalidTypeDeclaration {
                type_name: type_.name().to_string(),
                reason: format!(
                    "Kotlin data-class parameter {:?} must declare a val or var property",
                    parameter.name()
                ),
            }
            .into());
        }
    }
    if matches!(type_.kind(), TypeKind::Class | TypeKind::Struct)
        && !type_.nominal_super_types().is_empty()
        && type_.primary_constructor_parameters().is_empty()
    {
        for constructor in type_
            .methods()
            .iter()
            .filter(|method| method.name() == "constructor")
        {
            if constructor
                .delegation
                .as_ref()
                .is_none_or(CodeBlock::is_empty)
            {
                return Err(TypeDeclarationError::InvalidTypeDeclaration {
                    type_name: type_.name().to_string(),
                    reason: "Kotlin secondary constructors in a subclass without a primary constructor must delegate to this or super"
                        .to_string(),
                }.into());
            }
        }
    }
    crate::lang::type_members_validation::kotlin::validate_accessors(type_)
}

pub(crate) fn lower(
    lang: &Kotlin,
    type_: ValidatedType<'_>,
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    if type_.kind() == TypeKind::TypeAlias {
        let mut block = CodeBlock::builder();
        common::emit_doc(&mut block, lang, &type_);
        common::emit_structured_annotations(&mut block, &type_, "@", "")?;
        common::emit_raw_annotations(&mut block, &type_);
        let (type_params, deferred_bounds) = lower_type_parameters(&type_);
        let where_constraints = collect_where_constraints(&type_, deferred_bounds);
        let prefix = format!(
            "{}typealias {}",
            lang.render_visibility(type_.modifiers().visibility, DeclarationContext::TopLevel),
            type_.name()
        );
        block.push_nodes(
            kotlin_layout::typealias_declaration(
                prefix,
                type_params,
                type_.target_type().expect("validated target").clone(),
                &where_constraints,
            )
            .nodes,
        );
        block.add_line();
        return Ok(vec![block.build()?]);
    }
    if type_.kind() == TypeKind::Newtype {
        let mut block = CodeBlock::builder();
        common::emit_doc(&mut block, lang, &type_);
        let annotations =
            kotlin_layout::collect_annotations(type_.annotation_specs(), type_.annotations(), "@")?;
        let (type_params, deferred_bounds) = lower_type_parameters(&type_);
        let where_constraints = collect_where_constraints(&type_, deferred_bounds);
        let prefix = format!(
            "{}value class {}",
            lang.render_visibility(type_.modifiers().visibility, DeclarationContext::TopLevel),
            type_.name()
        );
        let decl = kotlin_layout::value_class_declaration(
            prefix,
            type_params,
            type_.target_type().expect("validated target").clone(),
            &where_constraints,
        );
        block.push_nodes(kotlin_layout::with_inline_annotations(annotations, decl).nodes);
        block.add_line();
        return Ok(vec![block.build()?]);
    }

    let mut block = CodeBlock::builder();
    common::emit_doc(&mut block, lang, &type_);
    let annotations =
        kotlin_layout::collect_annotations(type_.annotation_specs(), type_.annotations(), "@")?;

    let mut prefix = String::new();
    prefix.push_str(
        lang.render_visibility(type_.modifiers().visibility, DeclarationContext::TopLevel),
    );
    if type_.modifiers().is_abstract {
        prefix.push_str("abstract ");
    }
    prefix.push_str(match type_.kind() {
        TypeKind::Class => "class ",
        TypeKind::Struct => "data class ",
        TypeKind::Interface | TypeKind::Trait => "interface ",
        TypeKind::Enum => "enum class ",
        TypeKind::TypeAlias | TypeKind::Newtype => unreachable!(),
    });
    prefix.push_str(type_.name());

    let (type_params, deferred_bounds) = lower_type_parameters(&type_);
    let where_constraints = collect_where_constraints(&type_, deferred_bounds);
    let primary_ctor_params =
        lower_primary_constructor(lang, type_.primary_constructor_parameters())?;
    let supertypes = lower_supertypes(&type_);

    let emptiness = if type_.variants().is_none()
        && type_.fields().is_none()
        && type_.properties().is_empty()
        && type_.methods().is_empty()
        && type_.extra_members().is_empty()
    {
        BodyEmptiness::Empty
    } else {
        BodyEmptiness::NonEmpty
    };

    let header = kotlin_layout::type_declaration_header(TypeHeaderParts {
        prefix,
        type_params,
        primary_ctor_params,
        supertypes,
        where_constraints,
        emptiness,
    });

    if emptiness == BodyEmptiness::Empty {
        block.push_nodes(kotlin_layout::with_inline_annotations(annotations, header).nodes);
        block.add_line();
        return Ok(vec![block.build()?]);
    }

    for annotation in annotations {
        block.add_code(annotation);
        block.add_line();
    }
    block.push_nodes(header.nodes);
    block.add_line();
    block.add("%>", ());
    let mut emitted_section = common::emit_variants(&mut block, lang, &type_)?;
    if type_.fields().is_some() {
        if emitted_section {
            block.add_line();
        }
        emitted_section |= common::emit_fields(&mut block, lang, &type_)?;
    }
    if !type_.properties().is_empty() {
        if emitted_section {
            block.add_line();
        }
        emitted_section |= common::emit_properties(&mut block, lang, &type_)?;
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

fn lower_type_parameters(type_: &ValidatedType<'_>) -> (Vec<CodeBlock>, Vec<(String, TypeName)>) {
    if type_.type_params().is_empty() {
        return (Vec::new(), Vec::new());
    }
    let mut items = Vec::with_capacity(type_.type_params().len());
    let mut deferred = Vec::new();
    for parameter in type_.type_params() {
        if let Some((first, rest)) = parameter.bounds().split_first() {
            items.push(kotlin_layout::type_parameter(parameter.name(), Some(first)));
            deferred.extend(
                rest.iter()
                    .cloned()
                    .map(|bound| (parameter.name().to_string(), bound)),
            );
        } else {
            items.push(kotlin_layout::type_parameter(parameter.name(), None));
        }
    }
    (items, deferred)
}

fn collect_where_constraints(
    type_: &ValidatedType<'_>,
    deferred_bounds: Vec<(String, TypeName)>,
) -> Vec<(String, TypeName)> {
    let explicit = type_.where_constraints().iter().flat_map(|constraint| {
        let subject = constraint
            .subject()
            .simple_name()
            .expect("validated Kotlin constraints target declared parameters")
            .to_string();
        constraint
            .bounds()
            .iter()
            .cloned()
            .map(move |bound| (subject.clone(), bound))
    });
    deferred_bounds.into_iter().chain(explicit).collect()
}

fn lower_supertypes(type_: &ValidatedType<'_>) -> Vec<CodeBlock> {
    if type_.nominal_super_types().is_empty() && type_.implemented_types().is_empty() {
        return Vec::new();
    }
    let secondary_constructors_own_super_initialization =
        type_.primary_constructor_parameters().is_empty()
            && type_
                .methods()
                .iter()
                .any(|method| method.form() == FunctionForm::Constructor);
    let mut supertypes =
        Vec::with_capacity(type_.nominal_super_types().len() + type_.implemented_types().len());
    for base in type_.nominal_super_types() {
        let mut nodes = vec![CodeNode::TypeRef(base.clone())];
        if matches!(type_.kind(), TypeKind::Class | TypeKind::Struct)
            && !secondary_constructors_own_super_initialization
        {
            nodes.push(CodeNode::Literal("()".to_owned()));
        }
        supertypes.push(CodeBlock { nodes });
    }
    for implemented in type_.implemented_types() {
        supertypes.push(CodeBlock {
            nodes: vec![CodeNode::TypeRef(implemented.clone())],
        });
    }
    supertypes
}

fn lower_primary_constructor(
    lang: &Kotlin,
    parameters: &[ParameterSpec],
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    let mut items = Vec::with_capacity(parameters.len());
    for parameter in parameters {
        let annotations = kotlin_layout::collect_annotations(
            parameter.storage_annotation_specs(),
            parameter.storage_annotations(),
            "@field:",
        )?;

        let mut decl_prefix = String::new();
        if parameter.has_storage_visibility() {
            decl_prefix.push_str(
                lang.render_visibility(parameter.storage_visibility(), DeclarationContext::Member),
            );
        }
        if parameter.is_mutable_property() {
            decl_prefix.push_str("var ");
        } else if parameter.is_property() {
            decl_prefix.push_str("val ");
        }
        decl_prefix.push_str(&lang.escape_reserved(parameter.name()));

        let decl = kotlin_layout::typed_binding(
            CodeBlock {
                nodes: vec![CodeNode::Literal(decl_prefix)],
            },
            Some(parameter.param_type().clone()),
            parameter.default_value().cloned(),
        );
        items.push(kotlin_layout::with_inline_annotations(annotations, decl));
    }
    Ok(items)
}
