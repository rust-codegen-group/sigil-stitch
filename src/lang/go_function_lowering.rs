//! Go-owned function declaration grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::code_node::CodeNode;
use crate::error::{SigilStitchError, SourcePreparationError};
use crate::lang::function_lowering::{SignatureBuilder, type_params_with_inline_constraints};
use crate::lang::go::Go;
use crate::lang::go_layout::{self, GoSignatureTail, GoTypeParamContext};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::fun_spec::ValidatedFunction;
use crate::spec::modifiers::DeclarationContext;
use crate::spec::parameter_spec::ParameterSpec;

pub(crate) fn validate_generic_parameters(
    lang: &Go,
    function: crate::lang::FunctionIntent<'_>,
) -> Result<(), SigilStitchError> {
    for parameter in function.generic_params() {
        if !parameter.has_kind_or_pack_domain() {
            continue;
        }
        if !matches!(
            parameter.domain().as_ref(),
            crate::spec::where_spec::GenericParamDomain::Single {
                kind: None | Some(crate::spec::where_spec::KindExpr::Type)
            }
        ) {
            return Err(SourcePreparationError::UnsupportedTypeName {
                language: lang.file_extension().into(),
                context: format!("generic_param.{}", parameter.name()),
                reason: "this binding domain has no representation in this function declaration"
                    .into(),
            }
            .into());
        }
    }
    Ok(())
}

pub(crate) fn lower(
    lang: &Go,
    function: ValidatedFunction<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    emit_preamble(&mut block, lang, function);

    let mut signature = SignatureBuilder::new();
    if function.receiver().is_some()
        || function.declaration_context() == DeclarationContext::TopLevel
    {
        signature.push_literal("func ");
    }
    if let Some(receiver) = function.receiver() {
        signature.push_literal("(");
        signature.push_literal(&lang.escape_reserved(receiver.name()));
        signature.push_literal(" ");
        signature.push_type(receiver.param_type());
        signature.push_literal(") ");
    }
    signature.push_literal(function.name());

    let type_params = type_params_with_inline_constraints(function, lang.file_extension())?;
    let type_param_block =
        go_layout::lower_type_parameters(&type_params, &[], GoTypeParamContext::FuncDecl);
    if !type_param_block.is_empty() {
        signature.push_nodes(type_param_block.nodes);
    }

    let params: Vec<CodeBlock> = function
        .parameters()
        .iter()
        .map(|parameter| lower_parameter(lang, parameter))
        .collect();
    let returns: Vec<CodeBlock> = function
        .returns()
        .unwrap_or(&[])
        .iter()
        .map(|return_type| CodeBlock {
            nodes: vec![CodeNode::TypeRef(return_type.clone())],
        })
        .collect();
    let tail = if function.body().is_some() {
        GoSignatureTail::OpenBrace
    } else {
        GoSignatureTail::None
    };
    signature.push_nodes(
        go_layout::parameters_with_tail(params, function.suffixes(), returns, tail).nodes,
    );
    signature.append_to(&mut block);
    block.add_line();

    if let Some(body) = function.body() {
        if !body.is_empty() {
            block.add("%>", ());
            block.add_code(body.clone());
            if !body.ends_with_newline_or_block_close() {
                block.add_line();
            }
            block.add("%<", ());
        }
        block.add("}", ());
        block.add_line();
    }
    block.build()
}

fn lower_parameter(lang: &Go, parameter: &ParameterSpec) -> CodeBlock {
    let mut nodes = vec![CodeNode::Literal(lang.escape_reserved(parameter.name()))];
    if !parameter.param_type().is_empty() {
        nodes.push(CodeNode::Literal(" ".to_owned()));
        nodes.push(CodeNode::TypeRef(parameter.param_type().clone()));
    }
    CodeBlock { nodes }
}

fn emit_preamble(block: &mut CodeBlockBuilder, lang: &Go, function: ValidatedFunction<'_>) {
    if !function.doc().is_empty() {
        let lines: Vec<&str> = function.doc().iter().map(String::as_str).collect();
        block.add("%L", lang.render_doc_comment(&lines));
        block.add_line();
    }
}
