//! PHP-owned function declaration grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::error::{FunctionLoweringError, SigilStitchError};
use crate::lang::php::Php;
use crate::lang::php_layout::{
    self, FunctionBodyShape, FunctionSignatureParts, ParameterListBreak,
};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::fun_spec::ValidatedFunction;
use crate::spec::parameter_spec::ParameterSpec;
use crate::type_name::TypeName;

pub(crate) fn validate_returns(
    lang: &Php,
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
    lang: &Php,
    function: ValidatedFunction<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    validate_returns(lang, *function)?;
    let mut block = CodeBlock::builder();
    emit_preamble(&mut block, lang, function);

    let mut prefix = String::new();
    if function.modifiers().is_abstract {
        prefix.push_str("abstract ");
    }
    prefix.push_str(lang.render_visibility(
        function.modifiers().visibility,
        function.declaration_context(),
    ));
    if function.modifiers().is_static {
        prefix.push_str("static ");
    }
    prefix.push_str("function ");

    let params: Vec<CodeBlock> = function
        .parameters()
        .iter()
        .map(|parameter| lower_parameter(lang, parameter))
        .collect();
    let return_type = function.returns().map(|returns| {
        returns
            .first()
            .cloned()
            .unwrap_or_else(|| TypeName::primitive("void"))
    });
    let body_shape = match function.body() {
        None => FunctionBodyShape::SignatureOnly,
        Some(body) if body.is_empty() => FunctionBodyShape::EmptyBody,
        Some(_) => FunctionBodyShape::NonEmptyBody,
    };

    let signature = php_layout::function_signature(FunctionSignatureParts {
        prefix,
        name: function.name(),
        params,
        suffixes: function.suffixes(),
        return_type,
        param_break: ParameterListBreak::Automatic,
        body: body_shape,
    });
    block.push_nodes(signature.nodes);
    block.add_line();

    if let Some(body) = function.body().filter(|body| !body.is_empty()) {
        block.add("%>", ());
        block.add_code(body.clone());
        if !body.ends_with_newline_or_block_close() {
            block.add_line();
        }
        block.add("%<}", ());
        block.add_line();
    }

    block.build()
}

fn lower_parameter(lang: &Php, parameter: &ParameterSpec) -> CodeBlock {
    let param_type = (!parameter.param_type().is_empty()).then(|| parameter.param_type().clone());
    php_layout::parameter_declaration(
        param_type,
        &lang.escape_reserved(parameter.name()),
        parameter.default_value().cloned(),
    )
}

fn emit_preamble(block: &mut CodeBlockBuilder, lang: &Php, function: ValidatedFunction<'_>) {
    if !function.doc().is_empty() {
        let lines: Vec<&str> = function.doc().iter().map(String::as_str).collect();
        block.add("%L", lang.render_doc_comment(&lines));
        block.add_line();
    }
    php_layout::emit_annotations(block, function.annotation_specs());
    for annotation in function.annotations() {
        block.add_code(annotation.clone());
        block.add_line();
    }
    if function.modifiers().is_override {
        block.add("#[Override]", ());
        block.add_line();
    }
}
