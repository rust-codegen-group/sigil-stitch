//! Rust-owned complete type-declaration grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::code_node::CodeNode;
use crate::error::{SigilStitchError, TypeDeclarationError};
use crate::lang::rust::{LifetimeSubjectOutcome, Rust, classify_lifetime_subject};
use crate::lang::rust_layout::{
    self, AttachedRhsPrefix, BodyEmptiness, DeclarationHeaderKind, WhereClausePresence,
    WhereTerminator,
};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};
use crate::spec::type_spec::{TypeIntent, ValidatedType};

use super::common;

pub(crate) fn validate(lang: &Rust, type_: TypeIntent<'_>) -> Result<(), SigilStitchError> {
    for parameter in type_.generic_params() {
        if !parameter.has_kind_or_pack_domain() {
            continue;
        }
        if !matches!(
            parameter.domain().as_ref(),
            crate::spec::where_spec::GenericParamDomain::Single {
                kind: None | Some(crate::spec::where_spec::KindExpr::Type)
            } | crate::spec::where_spec::GenericParamDomain::Lifetime
        ) {
            return Err(invalid_parameter(
                type_,
                parameter.name(),
                "this binding domain has no representation in this type declaration",
            ));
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
            Visibility::PublicSuper,
        ],
        &[],
    )?;
    if matches!(type_.name(), "self" | "Self" | "super" | "crate")
        || lang.reserved_words().contains(&type_.name())
    {
        return Err(invalid(
            type_,
            "Rust reserves this identifier in type position",
        ));
    }
    for parameter in type_.type_params() {
        if parameter.is_lifetime() {
            if !crate::lang::rust::is_valid_lifetime_parameter_name(parameter.name()) {
                return Err(invalid_parameter(
                    type_,
                    parameter.name(),
                    "Rust lifetime parameters require a valid non-keyword declared name",
                ));
            }
            if parameter.bounds().iter().any(|bound| {
                !crate::lang::rust::is_valid_generic_lifetime_bound(bound, &type_.type_params())
            }) {
                return Err(invalid_parameter(
                    type_,
                    parameter.name(),
                    "Rust lifetime parameters accept only declared lifetime or 'static bounds",
                ));
            }
        } else if !common::is_identifier(parameter.name())
            || parameter.name().starts_with('\'')
            || lang.reserved_words().contains(&parameter.name())
        {
            return Err(invalid_parameter(
                type_,
                parameter.name(),
                "Rust type parameters require an ordinary non-keyword identifier",
            ));
        }
        if !parameter.context_bounds().is_empty() {
            return Err(invalid_parameter(
                type_,
                parameter.name(),
                "Rust type declarations do not support Scala-style context bounds",
            ));
        }
    }
    for constraint in type_.where_constraints() {
        let subject = match classify_lifetime_subject(constraint.subject()) {
            LifetimeSubjectOutcome::Name(subject) => subject,
            LifetimeSubjectOutcome::NotLifetime => continue,
            LifetimeSubjectOutcome::InvalidShape => {
                return Err(invalid_parameter(
                    type_,
                    &format!("{:?}", constraint.subject()),
                    "Rust lifetime constraints must use an unparameterized lifetime subject",
                ));
            }
        };
        if !type_.type_params().iter().any(|parameter| {
            parameter.is_lifetime()
                && parameter.name() == subject
                && crate::lang::rust::is_valid_lifetime_parameter_name(parameter.name())
        }) {
            return Err(invalid_parameter(
                type_,
                subject,
                "Rust lifetime constraints must target a declared lifetime",
            ));
        }
        if constraint.bounds().iter().any(|bound| {
            !crate::lang::rust::is_valid_generic_lifetime_bound(bound, &type_.type_params())
        }) {
            return Err(invalid_parameter(
                type_,
                subject,
                "Rust lifetime constraints accept only declared lifetime or 'static bounds",
            ));
        }
    }
    Ok(())
}

pub(crate) fn lower(
    lang: &Rust,
    type_: ValidatedType<'_>,
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    match type_.kind() {
        TypeKind::TypeAlias => return Ok(vec![lower_alias(lang, &type_)?]),
        TypeKind::Newtype => return Ok(vec![lower_newtype(lang, &type_)?]),
        _ => {}
    }

    let mut blocks = vec![lower_declaration(lang, &type_)?];
    if !matches!(type_.kind(), TypeKind::Trait | TypeKind::Interface)
        && (!type_.properties().is_empty() || !type_.methods().is_empty())
    {
        blocks.push(lower_impl(lang, &type_)?);
    }
    Ok(blocks)
}

fn lower_declaration(
    lang: &Rust,
    type_: &ValidatedType<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    preamble(&mut block, lang, type_)?;
    let (keyword, header_kind, is_empty) = match type_.kind() {
        TypeKind::Struct | TypeKind::Class => (
            "struct",
            DeclarationHeaderKind::StructOrEnum,
            type_.fields().is_none() && type_.extra_members().is_empty(),
        ),
        TypeKind::Trait | TypeKind::Interface => (
            "trait",
            DeclarationHeaderKind::Trait,
            type_.methods().is_empty() && type_.extra_members().is_empty(),
        ),
        TypeKind::Enum => (
            "enum",
            DeclarationHeaderKind::StructOrEnum,
            type_.variants().is_none() && type_.extra_members().is_empty(),
        ),
        TypeKind::TypeAlias | TypeKind::Newtype => unreachable!(),
    };
    let emptiness = if is_empty {
        BodyEmptiness::Empty
    } else {
        BodyEmptiness::NonEmpty
    };

    block.add(
        "%L",
        format!(
            "{}{keyword} {}",
            lang.render_visibility(type_.modifiers().visibility, DeclarationContext::TopLevel),
            lang.escape_reserved(type_.name())
        ),
    );
    block.add_code(rust_layout::declaration_header_and_where(
        header_kind,
        emptiness,
        &type_.type_params(),
        type_.where_constraints(),
    ));

    if is_empty {
        return block.build();
    }

    block.add("%>", ());
    match type_.kind() {
        TypeKind::Struct | TypeKind::Class => {
            common::emit_fields(&mut block, lang, type_)?;
        }
        TypeKind::Trait | TypeKind::Interface => {
            common::emit_methods(&mut block, lang, type_)?;
        }
        TypeKind::Enum => {
            common::emit_variants(&mut block, lang, type_)?;
        }
        TypeKind::TypeAlias | TypeKind::Newtype => unreachable!(),
    }
    common::emit_extra_members(&mut block, type_);
    block.add("%<}", ());
    block.add_line();
    block.build()
}

fn lower_impl(lang: &Rust, type_: &ValidatedType<'_>) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    let target_name = lang.escape_reserved(type_.name());
    let has_where = !type_.where_constraints().is_empty();
    let where_presence = if has_where {
        WhereClausePresence::HasWhere
    } else {
        WhereClausePresence::None
    };

    block.add_code(rust_layout::impl_header(
        &type_.type_params(),
        &target_name,
        where_presence,
    ));
    if has_where {
        block.add_code(rust_layout::where_clause_predicates(
            type_.where_constraints(),
            WhereTerminator::OpenBrace,
        ));
    } else {
        block.add_line();
    }
    block.add("%>", ());
    common::emit_properties(&mut block, lang, type_)?;
    if !type_.properties().is_empty() && !type_.methods().is_empty() {
        block.add_line();
    }
    common::emit_methods(&mut block, lang, type_)?;
    block.add("%<}", ());
    block.add_line();
    block.build()
}

fn lower_alias(lang: &Rust, type_: &ValidatedType<'_>) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    preamble(&mut block, lang, type_)?;
    block.add(
        "%L",
        format!(
            "{}type {}",
            lang.render_visibility(type_.modifiers().visibility, DeclarationContext::TopLevel),
            lang.escape_reserved(type_.name())
        ),
    );
    let generic_params = rust_layout::ordered_generic_params(&type_.type_params());
    if !generic_params.is_empty() {
        block.add_code(rust_layout::generic_parameters(generic_params));
    }
    let target = type_
        .target_type()
        .expect("validated aliases have a target")
        .clone();
    block.add_code(rust_layout::attached_rhs(
        AttachedRhsPrefix::Equals,
        CodeBlock {
            nodes: vec![CodeNode::TypeRef(target)],
        },
    ));
    block.add(";", ());
    block.add_line();
    block.build()
}

fn lower_newtype(lang: &Rust, type_: &ValidatedType<'_>) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    preamble(&mut block, lang, type_)?;
    block.add(
        "%L",
        format!(
            "{}struct {}",
            lang.render_visibility(type_.modifiers().visibility, DeclarationContext::TopLevel),
            lang.escape_reserved(type_.name())
        ),
    );
    let generic_params = rust_layout::ordered_generic_params(&type_.type_params());
    if !generic_params.is_empty() {
        block.add_code(rust_layout::generic_parameters(generic_params));
    }
    let target = type_
        .target_type()
        .expect("validated newtypes have a target");
    block.add_code(rust_layout::tuple_payload(std::slice::from_ref(target)));
    if type_.where_constraints().is_empty() {
        block.add(";", ());
        block.add_line();
    } else {
        block.add_line();
        block.add("where", ());
        block.add_code(rust_layout::where_clause_predicates(
            type_.where_constraints(),
            WhereTerminator::Semicolon,
        ));
    }
    block.build()
}

fn preamble(
    block: &mut CodeBlockBuilder,
    lang: &Rust,
    type_: &ValidatedType<'_>,
) -> Result<(), SigilStitchError> {
    common::emit_doc(block, lang, type_);
    common::emit_structured_annotations(block, type_, "#[", "]")?;
    common::emit_raw_annotations(block, type_);
    Ok(())
}

fn invalid(type_: TypeIntent<'_>, reason: &str) -> SigilStitchError {
    TypeDeclarationError::InvalidTypeDeclaration {
        type_name: type_.name().to_string(),
        reason: reason.to_string(),
    }
    .into()
}

fn invalid_parameter(type_: TypeIntent<'_>, parameter: &str, reason: &str) -> SigilStitchError {
    TypeDeclarationError::InvalidTypeParameter {
        type_name: type_.name().to_string(),
        parameter_name: parameter.to_string(),
        reason: reason.to_string(),
    }
    .into()
}
