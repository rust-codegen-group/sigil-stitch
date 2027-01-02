//! Dart-owned ClosedSum declaration grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::CodeNode;
use crate::error::{ClosedSumError, SigilStitchError, TypeDeclarationError};
use crate::lang::dart::Dart;
use crate::lang::dart_layout::{
    self, AttachedRhsOp, BodyEmptiness, FunctionSignatureParts, RhsWrapStyle, TypeHeaderParts,
};
use crate::lang::{CodeLang, RendererLang, ValidatedClosedSum};
use crate::spec::closed_sum_spec::ClosedSumIntent;
use crate::spec::modifiers::Visibility;
use crate::type_name::TypeName;

use super::{emit_annotations, emit_case_annotations, emit_case_doc, emit_doc};

pub(crate) fn case_class_name(root: &str, case: &str) -> String {
    format!("{root}{case}")
}

pub(crate) fn validate(lang: &Dart, sum: ClosedSumIntent<'_>) -> Result<(), SigilStitchError> {
    if sum.visibility() != Visibility::Inherited {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: sum.name().to_string(),
            reason: "Dart type declarations do not support explicit visibility".to_string(),
        }
        .into());
    }
    if !crate::lang::type_lowering::dart::is_identifier(sum.name())
        || lang.reserved_words().contains(&sum.name())
    {
        return Err(TypeDeclarationError::InvalidTypeDeclaration {
            type_name: sum.name().to_string(),
            reason: "Dart closed-sum names require a valid non-keyword identifier".to_string(),
        }
        .into());
    }
    for case in sum.cases() {
        let generated = case_class_name(sum.name(), case.name());
        if !crate::lang::type_lowering::dart::is_identifier(case.name())
            || lang.reserved_words().contains(&case.name())
            || !crate::lang::type_lowering::dart::is_identifier(&generated)
            || lang.reserved_words().contains(&generated.as_str())
        {
            return Err(ClosedSumError::InvalidClosedSumCase {
                language: lang.file_extension().to_string(),
                type_name: sum.name().to_string(),
                case_name: case.name().to_string(),
                reason: "case does not produce a valid root-qualified type name".to_string(),
            }
            .into());
        }
    }
    Ok(())
}

pub(crate) fn lower(
    lang: &Dart,
    sum: ValidatedClosedSum<'_>,
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    let mut blocks = Vec::with_capacity(sum.cases().count() + 1);
    let mut root = CodeBlock::builder();
    emit_doc(&mut root, lang, sum.intent());
    emit_annotations(&mut root, sum.intent(), "@", "")?;
    root.add(&format!("sealed class {} {{", sum.name()), ());
    root.add_line();
    root.add("%>const ", ());
    root.add(&format!("{}._();", sum.name()), ());
    root.add_line();
    root.add("%<}", ());
    root.add_line();
    blocks.push(root.build()?);

    for case in sum.cases() {
        let generated = case_class_name(sum.name(), case.name());
        let mut block = CodeBlock::builder();
        emit_case_doc(&mut block, lang, case.intent());
        emit_case_annotations(&mut block, case.intent(), "@", "")?;
        let header = dart_layout::type_declaration_header(TypeHeaderParts {
            prefix: format!("final class {generated}"),
            type_params: Vec::new(),
            extends: Some(TypeName::primitive(sum.name())),
            implements: Vec::new(),
            emptiness: BodyEmptiness::NonEmpty,
        });
        block.add_code(header);
        block.add_line();
        block.add("%>", ());
        if !case.positional_payload().is_empty() {
            let params: Vec<CodeBlock> = (0..case.positional_payload().len())
                .map(|index| CodeBlock {
                    nodes: vec![CodeNode::Literal(format!("this.value{index}"))],
                })
                .collect();
            let ctor = dart_layout::function_signature(FunctionSignatureParts {
                is_static: false,
                return_type: None,
                name: &format!("const {generated}"),
                type_params: Vec::new(),
                params,
                suffixes: &[],
                delegation: Some(CodeBlock {
                    nodes: vec![CodeNode::Literal("super._()".to_owned())],
                }),
                is_async: false,
                terminator: ";",
            });
            block.add_code(ctor);
            block.add_line();

            for (index, ty) in case.positional_payload().iter().enumerate() {
                let type_prefix = CodeBlock {
                    nodes: vec![
                        CodeNode::Literal("final ".to_owned()),
                        CodeNode::TypeRef(ty.clone()),
                    ],
                };
                let tail = CodeBlock {
                    nodes: vec![CodeNode::Literal(format!("value{index};"))],
                };
                block.add_code(dart_layout::type_and_tail(type_prefix, tail));
                block.add_line();
            }
        } else if let Some(fields) = case.record_payload() {
            let params: Vec<CodeBlock> = fields
                .fields()
                .iter()
                .map(|field| CodeBlock {
                    nodes: vec![CodeNode::Literal(format!(
                        "this.{}",
                        lang.escape_field_name(field.name())
                    ))],
                })
                .collect();
            let ctor = dart_layout::function_signature(FunctionSignatureParts {
                is_static: false,
                return_type: None,
                name: &format!("const {generated}"),
                type_params: Vec::new(),
                params,
                suffixes: &[],
                delegation: Some(CodeBlock {
                    nodes: vec![CodeNode::Literal("super._()".to_owned())],
                }),
                is_async: false,
                terminator: ";",
            });
            block.add_code(ctor);
            block.add_line();
            block.add_code(lang.lower_fields(fields.clone())?);
        } else {
            let unit_ctor = dart_layout::function_signature(FunctionSignatureParts {
                is_static: false,
                return_type: None,
                name: &format!("const {generated}._"),
                type_params: Vec::new(),
                params: Vec::new(),
                suffixes: &[],
                delegation: Some(CodeBlock {
                    nodes: vec![CodeNode::Literal("super._()".to_owned())],
                }),
                is_async: false,
                terminator: ";",
            });
            block.add_code(unit_ctor);
            block.add_line();

            let instance_prefix = CodeBlock {
                nodes: vec![CodeNode::Literal(format!("static const {generated}"))],
            };
            let mut instance_tail = vec![CodeNode::Literal("instance".to_owned())];
            instance_tail.extend(
                dart_layout::attached_rhs(
                    AttachedRhsOp::Equals,
                    RhsWrapStyle::Standard,
                    CodeBlock {
                        nodes: vec![CodeNode::Literal(format!("{generated}._();"))],
                    },
                )
                .nodes,
            );
            block.add_code(dart_layout::type_and_tail(
                instance_prefix,
                CodeBlock {
                    nodes: instance_tail,
                },
            ));
            block.add_line();
        }
        block.add("%<}", ());
        block.add_line();
        blocks.push(block.build()?);
    }
    Ok(blocks)
}
