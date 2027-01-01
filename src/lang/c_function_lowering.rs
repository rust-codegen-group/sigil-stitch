//! C-owned function declaration grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::code_node::CodeNode;
use crate::error::{FunctionLoweringError, SigilStitchError};
use crate::lang::c::C;
use crate::lang::c_layout::{self, CSignatureTail};
use crate::lang::function_lowering::SignatureBuilder;
use crate::lang::{CodeLang, RendererLang};
use crate::spec::fun_spec::ValidatedFunction;
use crate::spec::parameter_spec::ParameterSpec;

pub(crate) fn validate_returns(
    lang: &C,
    function: crate::lang::FunctionIntent<'_>,
) -> Result<(), SigilStitchError> {
    if let Some(returns) = function.returns()
        && returns.len() > 1
    {
        return Err(FunctionLoweringError::UnsupportedFunctionReturns {
            language: lang.file_extension().into(),
            function_name: function.name().into(),
            context: function.function_context(),
            form: function.form(),
            actual: returns.len(),
            reason: "this language supports at most one return slot".into(),
        }
        .into());
    }
    Ok(())
}

pub(crate) fn lower(
    lang: &C,
    function: ValidatedFunction<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    validate_returns(lang, *function)?;
    let mut block = CodeBlock::builder();
    emit_preamble(&mut block, lang, function)?;

    let mut signature = SignatureBuilder::new();
    if function.modifiers().is_static {
        signature.push_literal("static ");
    }
    if let Some(returns) = function.returns() {
        let native_empty = crate::type_name::TypeName::primitive("void");
        let return_type = returns.first().unwrap_or(&native_empty);
        signature.push_type(return_type);
        signature.push_literal(" ");
    }
    signature.push_literal(function.name());

    let params: Vec<CodeBlock> = function
        .parameters()
        .iter()
        .map(|parameter| lower_parameter(lang, parameter))
        .collect();
    let tail = if function.body().is_some() {
        CSignatureTail::OpenBrace
    } else {
        CSignatureTail::Semicolon
    };
    signature.push_nodes(c_layout::parameters_with_tail(params, function.suffixes(), tail).nodes);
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

fn lower_parameter(lang: &C, parameter: &ParameterSpec) -> CodeBlock {
    let mut nodes = Vec::new();
    if !parameter.param_type().is_empty() {
        nodes.push(CodeNode::TypeRef(parameter.param_type().clone()));
        nodes.push(CodeNode::Literal(" ".to_owned()));
    }
    nodes.push(CodeNode::Literal(lang.escape_reserved(parameter.name())));
    CodeBlock { nodes }
}

fn emit_preamble(
    block: &mut CodeBlockBuilder,
    lang: &C,
    function: ValidatedFunction<'_>,
) -> Result<(), SigilStitchError> {
    if !function.doc().is_empty() {
        let lines: Vec<&str> = function.doc().iter().map(String::as_str).collect();
        block.add("%L", lang.render_doc_comment(&lines));
        block.add_line();
    }
    for annotation in function.annotation_specs() {
        block.add_code(annotation.emit_with_syntax("__attribute__((", "))")?);
        block.add_line();
    }
    for annotation in function.annotations() {
        block.add_code(annotation.clone());
        block.add_line();
    }
    Ok(())
}
