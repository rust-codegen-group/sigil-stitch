//! Swift-owned function declaration grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::error::{FunctionLoweringError, SigilStitchError, SourcePreparationError};
use crate::lang::capability::FunctionForm;
use crate::lang::function_lowering::{
    SignatureBuilder, inline_default_value, type_params_with_inline_constraints,
};
use crate::lang::swift::Swift;
use crate::lang::swift_layout::{self, BodyEmptiness, FunctionSignatureParts};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::fun_spec::ValidatedFunction;
use crate::spec::parameter_spec::ParameterSpec;

pub(crate) fn validate_generic_parameters(
    lang: &Swift,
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
    lang: &Swift,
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
    lang: &Swift,
    function: ValidatedFunction<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    validate_returns(lang, *function)?;
    let mut block = CodeBlock::builder();
    emit_preamble(&mut block, lang, function)?;

    let mut prefix = String::new();
    prefix.push_str(lang.render_visibility(
        function.modifiers().visibility,
        function.declaration_context(),
    ));
    if function.modifiers().is_static {
        prefix.push_str("static ");
    }
    if function.modifiers().is_override {
        prefix.push_str("override ");
    }
    if function.form() != FunctionForm::Constructor {
        prefix.push_str("func ");
    }
    prefix.push_str(function.name());

    let type_params = type_params_with_inline_constraints(function, lang.file_extension())?;
    let params: Vec<CodeBlock> = function
        .parameters()
        .iter()
        .map(|parameter| lower_parameter(lang, parameter))
        .collect();
    let return_type = function.returns().map(|returns| {
        returns
            .first()
            .cloned()
            .unwrap_or_else(|| crate::type_name::TypeName::primitive("Void"))
    });
    let is_empty_body = function
        .body()
        .is_some_and(|body| body.is_empty() && function.delegation().is_none());
    let body_emptiness = function.body().map(|_| {
        if is_empty_body {
            BodyEmptiness::Empty
        } else {
            BodyEmptiness::NonEmpty
        }
    });

    let mut signature = SignatureBuilder::new();
    signature.push_code(swift_layout::function_signature(FunctionSignatureParts {
        prefix,
        type_params: type_params.as_ref(),
        params,
        is_async: function.modifiers().is_async,
        suffixes: function.suffixes(),
        return_type,
        body: body_emptiness,
    }));
    signature.append_to(&mut block);
    block.add_line();

    if let Some(body) = function.body()
        && !is_empty_body
    {
        block.add("%>", ());
        if let Some(delegation) = function.delegation() {
            block.add_statement("%L", delegation.clone());
        }
        if !body.is_empty() {
            block.add_code(body.clone());
            if !body.ends_with_newline_or_block_close() {
                block.add_line();
            }
        }
        block.add("%<}", ());
        block.add_line();
    }
    block.build()
}

fn lower_parameter(lang: &Swift, parameter: &ParameterSpec) -> CodeBlock {
    let param_type = (!parameter.param_type().is_empty()).then(|| parameter.param_type().clone());
    let default_value = parameter.default_value().map(inline_default_value);
    swift_layout::parameter_declaration(
        &lang.escape_reserved(parameter.name()),
        param_type,
        default_value,
    )
}

fn emit_preamble(
    block: &mut CodeBlockBuilder,
    lang: &Swift,
    function: ValidatedFunction<'_>,
) -> Result<(), SigilStitchError> {
    if !function.doc().is_empty() {
        let lines: Vec<&str> = function.doc().iter().map(String::as_str).collect();
        block.add("%L", lang.render_doc_comment(&lines));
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
