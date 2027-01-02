//! Scala-owned function declaration grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::error::{FunctionLoweringError, SigilStitchError};
use crate::lang::function_lowering::type_params_with_inline_constraints;
use crate::lang::scala::Scala;
use crate::lang::scala_layout::{self, FunctionSignatureParts};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::fun_spec::ValidatedFunction;
use crate::spec::where_spec::{GenericParamDomain, GenericParamView};
use crate::type_name::TypeName;

pub(crate) fn validate_returns(
    lang: &Scala,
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
    lang: &Scala,
    function: ValidatedFunction<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    validate_returns(lang, *function)?;
    let mut block = CodeBlock::builder();
    emit_preamble(&mut block, lang, function);

    let mut prefix = String::from(lang.render_visibility(
        function.modifiers().visibility,
        function.declaration_context(),
    ));
    if function.modifiers().is_override {
        prefix.push_str("override ");
    }
    prefix.push_str("def ");
    if function.name() == "this" {
        // `def this(...)` declares an auxiliary constructor.
        prefix.push_str("this");
    } else {
        prefix.push_str(&lang.escape_reserved(function.name()));
    }

    let raw_type_params = type_params_with_inline_constraints(function, lang.file_extension())?;
    let type_params = lower_type_parameters(raw_type_params.as_ref())?;
    let params = function
        .parameters()
        .iter()
        .enumerate()
        .map(|(index, parameter)| {
            scala_layout::parameter_item(
                "",
                lang.escape_parameter_name(parameter.name(), index == 0),
                parameter.param_type(),
                parameter.default_value().cloned(),
            )
        })
        .collect();
    let return_type = function.returns().map(|returns| {
        returns
            .first()
            .cloned()
            .unwrap_or_else(|| TypeName::primitive("Unit"))
    });
    let terminator = match function.body() {
        None => "",
        Some(body) if body.is_empty() => " = {}",
        Some(_) => " = {",
    };

    let signature = scala_layout::function_signature(
        FunctionSignatureParts {
            prefix,
            type_params,
            params,
            suffixes: function.suffixes(),
            return_type,
            terminator,
        },
        lang.indent_unit(),
    );
    block.push_nodes(signature.nodes);

    if let Some(body) = function.body()
        && !body.is_empty()
    {
        block.add_line();
        block.add("%>", ());
        block.add_code(body.clone());
        if !body.ends_with_newline_or_block_close() {
            block.add_line();
        }
        block.add("%<}", ());
        block.add_line();
    } else {
        block.add_line();
    }
    block.build()
}

fn lower_type_parameters(
    type_params: &[GenericParamView<'_>],
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    let mut items = Vec::with_capacity(type_params.len());
    for parameter in type_params {
        let kind_suffix = match parameter.domain().as_ref() {
            GenericParamDomain::Single { kind: Some(kind) } => {
                crate::lang::scala::generic_kind_suffix(kind)?
            }
            _ => String::new(),
        };
        items.push(scala_layout::type_parameter(
            parameter.name(),
            &kind_suffix,
            parameter.bounds(),
            parameter.context_bounds(),
        ));
    }
    Ok(items)
}

fn emit_preamble(block: &mut CodeBlockBuilder, lang: &Scala, function: ValidatedFunction<'_>) {
    if !function.doc().is_empty() {
        let lines: Vec<&str> = function.doc().iter().map(String::as_str).collect();
        block.add("%L", lang.render_doc_comment(&lines));
        block.add_line();
    }
    scala_layout::emit_annotations(block, function.annotation_specs());
    for annotation in function.annotations() {
        block.add_code(annotation.clone());
        block.add_line();
    }
}
