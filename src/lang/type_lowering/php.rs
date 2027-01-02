//! PHP-owned complete type-declaration grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::code_node::CodeNode;
use crate::error::{SigilStitchError, TypeDeclarationError};
use crate::lang::php::Php;
use crate::lang::php_layout::{
    self, BodyEmptiness, FunctionBodyShape, FunctionSignatureParts, ParameterListBreak,
    TypeHeaderParts,
};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{TypeKind, Visibility};
use crate::spec::type_spec::{TypeIntent, ValidatedType};

use super::common;

pub(crate) fn validate(lang: &Php, type_: TypeIntent<'_>) -> Result<(), SigilStitchError> {
    common::validate_declaration(
        type_,
        lang.file_extension(),
        common::is_identifier,
        &[Visibility::Inherited, Visibility::Public],
        &[TypeKind::Class, TypeKind::Struct],
    )?;
    if lang
        .reserved_words()
        .iter()
        .any(|word| word.eq_ignore_ascii_case(type_.name()))
    {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: type_.name().to_string(),
            reason: "PHP reserves this declaration identifier".to_string(),
        }
        .into());
    }
    if matches!(type_.kind(), TypeKind::Class | TypeKind::Struct)
        && type_.nominal_super_types().len() > 1
    {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: type_.name().to_string(),
            reason: "PHP classes may extend at most one base class".to_string(),
        }
        .into());
    }
    Ok(())
}

pub(crate) fn lower(
    lang: &Php,
    type_: ValidatedType<'_>,
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    if type_.kind() == TypeKind::Newtype {
        let mut block = CodeBlock::builder();
        preamble(&mut block, lang, &type_);
        let Some(target) = type_.target_type().cloned() else {
            return Err(TypeDeclarationError::InvalidTypeDeclaration {
                type_name: type_.name().to_string(),
                reason: "PHP newtype requires a wrapped target type".to_string(),
            }
            .into());
        };
        let header = php_layout::type_declaration_header(TypeHeaderParts {
            prefix: format!("class {}", type_.name()),
            extends: Vec::new(),
            implements: Vec::new(),
            emptiness: BodyEmptiness::NonEmpty,
        });
        block.push_nodes(header.nodes);
        block.add_line();
        block.add("%>", ());
        let promoted_param = CodeBlock {
            nodes: vec![
                CodeNode::Literal("private ".to_owned()),
                CodeNode::TypeRef(target),
                CodeNode::Literal(" $value".to_owned()),
            ],
        };
        let ctor = php_layout::function_signature(FunctionSignatureParts {
            prefix: "public function ".to_owned(),
            name: "__construct",
            params: vec![promoted_param],
            suffixes: &[],
            return_type: None,
            param_break: ParameterListBreak::Forced,
            body: FunctionBodyShape::EmptyBody,
        });
        block.push_nodes(ctor.nodes);
        block.add_line();
        block.add("%<}", ());
        block.add_line();
        return Ok(vec![block.build()?]);
    }

    let mut block = CodeBlock::builder();
    preamble(&mut block, lang, &type_);

    let mut prefix = String::new();
    if type_.modifiers().is_abstract {
        prefix.push_str("abstract ");
    }
    let keyword = match type_.kind() {
        TypeKind::Class | TypeKind::Struct => "class ",
        TypeKind::Interface => "interface ",
        TypeKind::Trait => "trait ",
        TypeKind::Enum => "enum ",
        TypeKind::TypeAlias | TypeKind::Newtype => {
            return Err(TypeDeclarationError::InvalidTypeDeclaration {
                type_name: type_.name().to_string(),
                reason: "unsupported PHP type declaration kind".to_string(),
            }
            .into());
        }
    };
    prefix.push_str(keyword);
    prefix.push_str(type_.name());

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

    let header = php_layout::type_declaration_header(TypeHeaderParts {
        prefix,
        extends: type_.nominal_super_types().to_vec(),
        implements: type_.implemented_types().to_vec(),
        emptiness,
    });
    block.push_nodes(header.nodes);
    block.add_line();
    if emptiness == BodyEmptiness::Empty {
        return Ok(vec![block.build()?]);
    }

    block.add("%>", ());
    let variants = common::emit_variants(&mut block, lang, &type_)?;
    let fields = common::emit_fields(&mut block, lang, &type_)?;
    let mut emitted_section = variants || fields;

    if !type_.properties().is_empty() {
        if emitted_section {
            block.add_line();
        }
        emit_properties(&mut block, lang, &type_)?;
        emitted_section = true;
    }

    if !type_.methods().is_empty() {
        if emitted_section {
            block.add_line();
        }
        common::emit_methods(&mut block, lang, &type_)?;
        emitted_section = true;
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

fn emit_properties(
    block: &mut CodeBlockBuilder,
    lang: &Php,
    type_: &ValidatedType<'_>,
) -> Result<(), SigilStitchError> {
    let mut emitted_any = false;
    for property in type_.properties() {
        for accessor_block in lang.lower_property(property.clone())? {
            if emitted_any {
                block.add_line();
            }
            block.add_code(accessor_block);
            emitted_any = true;
        }
    }
    Ok(())
}

fn preamble(block: &mut CodeBlockBuilder, lang: &Php, type_: &ValidatedType<'_>) {
    common::emit_doc(block, lang, type_);
    php_layout::emit_annotations(block, type_.annotation_specs());
    common::emit_raw_annotations(block, type_);
}
