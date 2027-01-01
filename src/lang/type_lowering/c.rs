//! C-owned complete type-declaration grammar.

#![deny(deprecated)]

use crate::code_block::{Arg, CodeBlock};
use crate::code_node::CodeNode;
use crate::error::{SigilStitchError, TypeDeclarationError};
use crate::lang::RendererLang;
use crate::lang::c::C;
use crate::lang::c_layout::{self, CSignatureTail};
use crate::spec::modifiers::{TypeKind, Visibility};
use crate::spec::type_spec::{TypeIntent, ValidatedType};
use crate::spec::where_spec::{CallableParam, CallableParamPresence};
use crate::type_name::TypeName;

use super::common;

pub(crate) fn validate(lang: &C, type_: TypeIntent<'_>) -> Result<(), SigilStitchError> {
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
            reason: "C reserves this declaration identifier".to_string(),
        }
        .into());
    }
    if matches!(
        type_.kind(),
        TypeKind::Class | TypeKind::Struct | TypeKind::Interface | TypeKind::Trait
    ) && type_.fields().is_empty()
        && type_.extra_members().is_empty()
    {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: type_.name().to_string(),
            reason: "C does not permit an empty record declaration".to_string(),
        }
        .into());
    }
    if type_.kind() == TypeKind::Enum && type_.variants().is_empty() {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: type_.name().to_string(),
            reason: "C does not permit an empty enum declaration".to_string(),
        }
        .into());
    }
    if type_.kind() == TypeKind::TypeAlias
        && let Some(TypeName::Callable {
            parameters,
            returns,
        }) = type_.target_type()
    {
        callback_result(type_.name(), returns)?;
        for parameter in parameters {
            let ty = callback_parameter(type_.name(), parameter)?;
            if parameters.len() > 1
                && matches!(ty, TypeName::Primitive(name) if name.trim() == "void")
            {
                return Err(TypeDeclarationError::InvalidTypeDeclaration {
                    type_name: type_.name().to_owned(),
                    reason: "void must be the only parameter in a C function pointer alias".into(),
                }
                .into());
            }
        }
    }
    Ok(())
}

fn callback_result<'a>(
    name: &str,
    returns: &'a [TypeName],
) -> Result<&'a TypeName, SigilStitchError> {
    if let [result] = returns {
        return Ok(result);
    }
    Err(TypeDeclarationError::InvalidTypeDeclaration {
        type_name: name.to_owned(),
        reason: "C function pointer aliases require a single explicit return type".into(),
    }
    .into())
}

fn callback_parameter<'a>(
    name: &str,
    parameter: &'a CallableParam,
) -> Result<&'a TypeName, SigilStitchError> {
    if let CallableParam::Single {
        name: None,
        type_name,
        presence: CallableParamPresence::Required,
    } = parameter
    {
        return Ok(type_name);
    }
    Err(TypeDeclarationError::InvalidTypeDeclaration {
        type_name: name.to_owned(),
        reason: "C function pointer aliases require unnamed, required parameters".into(),
    }
    .into())
}

pub(crate) fn lower(
    lang: &C,
    type_: ValidatedType<'_>,
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    if type_.kind() == TypeKind::TypeAlias {
        return Ok(vec![lower_alias(lang, &type_)?]);
    }
    let mut block = CodeBlock::builder();
    common::emit_doc(&mut block, lang, &type_);
    common::emit_raw_annotations(&mut block, &type_);
    let keyword = if type_.kind() == TypeKind::Enum {
        "enum"
    } else {
        "struct"
    };
    let mut format = keyword.to_string();
    let mut arguments = Vec::new();
    for annotation in type_.annotation_specs() {
        format.push_str(" %L");
        arguments.push(Arg::Code(
            annotation.emit_with_syntax("__attribute__((", "))")?,
        ));
    }
    format.push(' ');
    format.push_str(type_.name());
    format.push_str(" {");
    block.add(&format, arguments);
    block.add_line();
    block.add("%>", ());
    if type_.kind() == TypeKind::Enum {
        common::emit_variants(&mut block, lang, &type_)?;
    } else {
        common::emit_fields(&mut block, lang, &type_)?;
    }
    common::emit_extra_members(&mut block, &type_);
    block.add("%<};", ());
    block.add_line();
    Ok(vec![block.build()?])
}

fn lower_alias(lang: &C, type_: &ValidatedType<'_>) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    common::emit_doc(&mut block, lang, type_);
    let target = type_
        .target_type()
        .expect("validated aliases have a target");
    match target {
        TypeName::Callable {
            parameters,
            returns,
        } => {
            let result = callback_result(type_.name(), returns)?;
            block.add("typedef %T (*%L)", (result.clone(), type_.name()));
            // Before C23, () leaves the argument list unspecified; keep `(void);`
            // fixed so narrow widths never wrap the nullary prototype keyword.
            if parameters.is_empty() {
                block.add("(void);", ());
            } else {
                let mut param_blocks = Vec::with_capacity(parameters.len());
                for parameter in parameters {
                    let type_name = callback_parameter(type_.name(), parameter)?;
                    param_blocks.push(CodeBlock {
                        nodes: vec![CodeNode::TypeRef(type_name.clone())],
                    });
                }
                block.add_code(c_layout::parameters_with_tail(
                    param_blocks,
                    &[],
                    CSignatureTail::Semicolon,
                ));
            }
        }
        target => {
            block.add(&format!("typedef %T {};", type_.name()), target.clone());
        }
    }
    block.add_line();
    block.build()
}
