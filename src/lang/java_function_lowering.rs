//! Java-owned function declaration grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::code_node::CodeNode;
use crate::error::{FunctionLoweringError, SigilStitchError, SourcePreparationError};
use crate::lang::function_lowering::{SignatureBuilder, type_params_with_inline_constraints};
use crate::lang::java::Java;
use crate::lang::java_layout;
use crate::lang::{CodeLang, RendererLang};
use crate::spec::fun_spec::ValidatedFunction;
use crate::spec::parameter_spec::ParameterSpec;

pub(crate) fn validate_generic_parameters(
    lang: &Java,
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
    lang: &Java,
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
    lang: &Java,
    function: ValidatedFunction<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    validate_returns(lang, *function)?;
    let mut block = CodeBlock::builder();
    emit_preamble(&mut block, lang, function)?;

    let mut signature = SignatureBuilder::new();
    signature.push_literal(lang.render_visibility(
        function.modifiers().visibility,
        function.declaration_context(),
    ));
    if function.modifiers().is_abstract {
        signature.push_literal("abstract ");
    }
    if function.modifiers().is_static {
        signature.push_literal("static ");
    }

    let type_params_view = type_params_with_inline_constraints(function, lang.file_extension())?;
    let type_params: Vec<CodeBlock> = type_params_view
        .iter()
        .map(|parameter| {
            let bounds = crate::lang::java::deduplicated_bounds(parameter.bounds());
            java_layout::type_parameter(parameter.name(), &bounds)
        })
        .collect();
    let return_type = function.returns().map(|returns| {
        returns
            .first()
            .cloned()
            .unwrap_or_else(|| crate::type_name::TypeName::primitive("void"))
    });
    let params: Vec<CodeBlock> = function
        .parameters()
        .iter()
        .map(|parameter| lower_parameter(lang, parameter))
        .collect();
    let throws: Vec<CodeBlock> = function
        .throws()
        .iter()
        .map(|exception| CodeBlock {
            nodes: vec![CodeNode::TypeRef(exception.clone())],
        })
        .collect();

    let is_empty_body = function
        .body()
        .is_some_and(|body| body.is_empty() && function.delegation().is_none());
    let terminator = if is_empty_body {
        " {}"
    } else if function.body().is_some() {
        " {"
    } else {
        ";"
    };

    signature.push_code(java_layout::function_signature_tail(
        java_layout::FunctionSignatureParts {
            type_params,
            return_type,
            name: function.name(),
            params,
            throws,
            suffixes: function.suffixes(),
            terminator,
        },
    ));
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

fn lower_parameter(lang: &Java, parameter: &ParameterSpec) -> CodeBlock {
    java_layout::type_and_name(
        CodeBlock {
            nodes: vec![CodeNode::TypeRef(parameter.param_type().clone())],
        },
        &lang.escape_reserved(parameter.name()),
    )
}

fn emit_preamble(
    block: &mut CodeBlockBuilder,
    lang: &Java,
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
    if function.modifiers().is_override {
        block.add("@Override", ());
        block.add_line();
    }
    Ok(())
}
