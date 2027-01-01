//! C++-owned complete type-declaration grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::error::{SigilStitchError, TypeDeclarationError};
use crate::lang::RendererLang;
use crate::lang::cpp::Cpp;
use crate::lang::cpp_layout;
use crate::spec::modifiers::{TypeKind, Visibility};
use crate::spec::type_spec::{TypeIntent, ValidatedType};

use super::common;

pub(crate) fn validate(lang: &Cpp, type_: TypeIntent<'_>) -> Result<(), SigilStitchError> {
    let parameters = type_.generic_params().collect::<Vec<_>>();
    for (index, parameter) in parameters.iter().enumerate() {
        if !parameter.has_kind_or_pack_domain() {
            continue;
        }
        use crate::spec::where_spec::{GenericParamDomain, KindExpr};
        if !matches!(
            parameter.domain().as_ref(),
            GenericParamDomain::Single {
                kind: None | Some(KindExpr::Type)
            } | GenericParamDomain::Pack {
                element_kind: None | Some(KindExpr::Type)
            }
        ) || (matches!(parameter.domain().as_ref(), GenericParamDomain::Pack { .. })
            && index + 1 != parameters.len())
        {
            return Err(TypeDeclarationError::InvalidTypeParameter {
                type_name: type_.name().into(),
                parameter_name: parameter.name().into(),
                reason: "C++ type templates require type binders and at most one final type pack"
                    .into(),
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
    if lang.reserved_words().contains(&type_.name()) {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: type_.name().to_string(),
            reason: "C++ reserves this declaration identifier".to_string(),
        }
        .into());
    }
    common::validate_ordinary_type_parameters(
        type_,
        lang.file_extension(),
        common::is_identifier,
        lang.reserved_words(),
    )
}

pub(crate) fn lower(
    lang: &Cpp,
    type_: ValidatedType<'_>,
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    if type_.kind() == TypeKind::TypeAlias {
        let mut block = CodeBlock::builder();
        preamble(&mut block, lang, &type_)?;
        emit_template_declaration(&mut block, &type_)?;
        block.add("using %L", type_.name());
        block.add_code(cpp_layout::using_alias_rhs(
            type_.target_type().expect("validated alias target").clone(),
        ));
        block.add_line();
        return Ok(vec![block.build()?]);
    }

    let mut block = CodeBlock::builder();
    preamble(&mut block, lang, &type_)?;
    emit_template_declaration(&mut block, &type_)?;
    let keyword = match type_.kind() {
        TypeKind::Struct => "struct",
        TypeKind::Enum => "enum class",
        TypeKind::Class | TypeKind::Interface | TypeKind::Trait => "class",
        TypeKind::TypeAlias | TypeKind::Newtype => unreachable!(),
    };
    block.add(keyword, ());
    for annotation in type_.annotation_specs() {
        block.add(" %L", annotation.emit_with_syntax("[[", "]]")?);
    }
    block.add(" %L", type_.name());
    block.add_code(cpp_layout::inheritance_list(type_.nominal_super_types()));
    block.add_line();
    block.add("%>", ());
    let variants = common::emit_variants(&mut block, lang, &type_)?;
    let fields = common::emit_fields(&mut block, lang, &type_)?;
    if (variants || fields) && !type_.methods().is_empty() {
        block.add_line();
    }
    common::emit_methods(&mut block, lang, &type_)?;
    common::emit_extra_members(&mut block, &type_);
    block.add("%<};", ());
    block.add_line();
    Ok(vec![block.build()?])
}

fn emit_template_declaration(
    block: &mut CodeBlockBuilder,
    type_: &ValidatedType<'_>,
) -> Result<(), SigilStitchError> {
    if type_.type_params().is_empty() {
        return Ok(());
    }
    let params: Vec<CodeBlock> = type_
        .type_params()
        .iter()
        .map(|parameter| {
            let format = if matches!(
                parameter.domain().as_ref(),
                crate::spec::where_spec::GenericParamDomain::Pack { .. }
            ) {
                "typename... %L"
            } else {
                "typename %L"
            };
            CodeBlock::of(format, parameter.name())
        })
        .collect::<Result<_, _>>()?;
    block.add_code(cpp_layout::template_declaration(params));
    block.add_line();
    Ok(())
}

fn preamble(
    block: &mut crate::code_block::CodeBlockBuilder,
    lang: &Cpp,
    type_: &ValidatedType<'_>,
) -> Result<(), SigilStitchError> {
    common::emit_doc(block, lang, type_);
    common::emit_raw_annotations(block, type_);
    Ok(())
}
