//! Dart-owned function declaration grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::code_node::CodeNode;
use crate::error::{FunctionLoweringError, SigilStitchError, SourcePreparationError};
use crate::lang::dart::Dart;
use crate::lang::dart_layout::{self, FunctionSignatureParts};
use crate::lang::function_lowering::type_params_with_inline_constraints;
use crate::lang::{CodeLang, RendererLang};
use crate::spec::fun_spec::ValidatedFunction;
use crate::spec::parameter_spec::ParameterSpec;

pub(crate) fn validate_generic_parameters(
    lang: &Dart,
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

pub(crate) fn validate_returns(
    lang: &Dart,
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
    lang: &Dart,
    function: ValidatedFunction<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    validate_returns(lang, *function)?;
    let mut block = CodeBlock::builder();
    emit_preamble(&mut block, lang, function)?;

    let return_type = function.returns().map(|returns| {
        returns
            .first()
            .cloned()
            .unwrap_or_else(|| crate::type_name::TypeName::primitive("void"))
    });
    let type_params = type_params_with_inline_constraints(function, lang.file_extension())?
        .iter()
        .map(|parameter| dart_layout::type_parameter(parameter.name(), parameter.bounds().first()))
        .collect();
    let params = function
        .parameters()
        .iter()
        .map(|parameter| lower_parameter(lang, parameter))
        .collect();

    let (terminator, non_empty_body) = match function.body() {
        Some(body) if body.is_empty() => (" {}", None),
        Some(body) => (" {", Some(body)),
        None => (";", None),
    };

    let signature = dart_layout::function_signature(FunctionSignatureParts {
        is_static: function.modifiers().is_static,
        return_type,
        name: function.name(),
        type_params,
        params,
        suffixes: function.suffixes(),
        delegation: function.delegation().cloned(),
        is_async: function.modifiers().is_async,
        terminator,
    });

    block.add_code(signature);
    block.add_line();
    if let Some(body) = non_empty_body {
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

fn lower_parameter(lang: &Dart, parameter: &ParameterSpec) -> CodeBlock {
    let name = CodeBlock {
        nodes: vec![CodeNode::Literal(lang.escape_reserved(parameter.name()))],
    };
    if parameter.param_type().is_empty() {
        return name;
    }
    dart_layout::type_and_tail(
        CodeBlock {
            nodes: vec![CodeNode::TypeRef(parameter.param_type().clone())],
        },
        name,
    )
}

fn emit_preamble(
    block: &mut CodeBlockBuilder,
    lang: &Dart,
    function: ValidatedFunction<'_>,
) -> Result<(), SigilStitchError> {
    if !function.doc().is_empty() {
        let lines: Vec<&str> = function.doc().iter().map(String::as_str).collect();
        block.add("%L", lang.render_doc_comment(&lines));
        block.add_line();
    }
    if function.modifiers().is_override {
        block.add("@override", ());
        block.add_line();
    }
    for annotation in function.annotation_specs() {
        block.add_code(annotation.emit_with_syntax("@", "")?);
        block.add_line();
    }
    for annotation in function.annotations() {
        block.add_code(annotation.clone());
        block.add_line();
    }
    Ok(())
}
