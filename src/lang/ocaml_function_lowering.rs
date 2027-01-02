//! OCaml-owned function declaration grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::code_node::CodeNode;
use crate::error::{FunctionLoweringError, SigilStitchError};
use crate::lang::ocaml::OCaml;
use crate::lang::ocaml_layout::{self, FunctionParts};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::fun_spec::ValidatedFunction;
use crate::spec::parameter_spec::ParameterSpec;
use crate::type_name::TypeName;

pub(crate) fn validate_returns(
    lang: &OCaml,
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
    lang: &OCaml,
    function: ValidatedFunction<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    validate_returns(lang, *function)?;
    let Some(body) = function.body() else {
        return Err(FunctionLoweringError::FunctionBodyRequired {
            language: lang.file_extension().into(),
            function_name: function.name().into(),
            context: function.function_context(),
            form: function.form(),
        }
        .into());
    };

    let mut block = CodeBlock::builder();
    emit_preamble(&mut block, lang, function);

    let params: Vec<CodeBlock> = function
        .parameters()
        .iter()
        .map(|parameter| lower_parameter(lang, parameter))
        .collect();
    let return_type = function.returns().map(|returns| {
        returns
            .first()
            .cloned()
            .unwrap_or_else(|| TypeName::primitive("unit"))
    });

    block.add_code(ocaml_layout::function_declaration(FunctionParts {
        name: function.name(),
        params,
        suffixes: function.suffixes(),
        return_type,
        body: body.clone(),
    }));
    block.build()
}

fn lower_parameter(lang: &OCaml, parameter: &ParameterSpec) -> CodeBlock {
    let escaped = lang.escape_reserved(parameter.name());
    if parameter.param_type().is_empty() {
        CodeBlock {
            nodes: vec![CodeNode::Literal(escaped)],
        }
    } else {
        CodeBlock {
            nodes: vec![
                CodeNode::Literal(format!("({escaped} : ")),
                CodeNode::TypeRef(parameter.param_type().clone()),
                CodeNode::Literal(")".to_owned()),
            ],
        }
    }
}

fn emit_preamble(block: &mut CodeBlockBuilder, lang: &OCaml, function: ValidatedFunction<'_>) {
    if !function.doc().is_empty() {
        let lines: Vec<&str> = function.doc().iter().map(String::as_str).collect();
        block.add("%L", lang.render_doc_comment(&lines));
        block.add_line();
    }
}
