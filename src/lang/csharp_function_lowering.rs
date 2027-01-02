//! C#-owned function declaration grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::error::{FunctionLoweringError, SigilStitchError, SourcePreparationError};
use crate::lang::capability::FunctionForm;
use crate::lang::csharp::CSharp;
use crate::lang::csharp_constraints;
use crate::lang::csharp_layout::{self, FunctionBodyShape, FunctionSignatureParts};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::fun_spec::ValidatedFunction;
use crate::spec::modifiers::{DeclarationContext, Visibility};
use crate::spec::parameter_spec::ParameterSpec;
use crate::type_name::TypeName;

pub(crate) fn validate_generic_parameters(
    lang: &CSharp,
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
    lang: &CSharp,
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
    lang: &CSharp,
    function: ValidatedFunction<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    validate_returns(lang, *function)?;
    let mut block = CodeBlock::builder();
    emit_preamble(&mut block, lang, function)?;

    let mut prefix = String::new();
    let is_static_constructor = function.form() == FunctionForm::Constructor
        && function.modifiers().is_static
        && function.declaration_context() == DeclarationContext::Member;
    if !is_static_constructor && function.modifiers().visibility != Visibility::Inherited {
        prefix.push_str(lang.render_visibility(
            function.modifiers().visibility,
            function.declaration_context(),
        ));
    }
    if function.modifiers().is_abstract {
        prefix.push_str("abstract ");
    }
    if function.modifiers().is_static {
        prefix.push_str("static ");
    }
    if function.modifiers().is_override {
        prefix.push_str("override ");
    }
    if function.modifiers().is_async
        && function.declaration_context() != DeclarationContext::InterfaceMember
    {
        prefix.push_str("async ");
    }

    let return_type = function.returns().map(|returns| {
        returns
            .first()
            .cloned()
            .unwrap_or_else(|| TypeName::primitive("void"))
    });
    let type_params = function.type_params();
    let type_param_names: Vec<&str> = type_params
        .iter()
        .map(|parameter| parameter.name())
        .collect();
    let params: Vec<CodeBlock> = function
        .parameters()
        .iter()
        .map(|parameter| lower_parameter(lang, parameter))
        .collect();
    let where_constraints =
        csharp_constraints::collect_where_constraints(&type_params, function.where_constraints());

    let body_shape = match function.body() {
        None => FunctionBodyShape::SignatureOnly,
        Some(body) if body.is_empty() => FunctionBodyShape::EmptyBody,
        Some(_) => FunctionBodyShape::NonEmptyBody,
    };

    let signature = csharp_layout::function_signature(FunctionSignatureParts {
        prefix,
        return_type,
        name: function.name(),
        type_params: &type_param_names,
        params,
        suffixes: function.suffixes(),
        where_constraints,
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

fn emit_preamble(
    block: &mut CodeBlockBuilder,
    lang: &CSharp,
    function: ValidatedFunction<'_>,
) -> Result<(), SigilStitchError> {
    if !function.doc().is_empty() {
        let lines: Vec<&str> = function.doc().iter().map(String::as_str).collect();
        block.add("%L", lang.render_doc_comment(&lines));
        block.add_line();
    }
    for annotation in function.annotation_specs() {
        block.add_code(annotation.emit_with_syntax("[", "]")?);
        block.add_line();
    }
    for annotation in function.annotations() {
        block.add_code(annotation.clone());
        block.add_line();
    }
    Ok(())
}

fn lower_parameter(lang: &CSharp, parameter: &ParameterSpec) -> CodeBlock {
    let param_type = (!parameter.param_type().is_empty()).then(|| parameter.param_type().clone());
    csharp_layout::parameter_declaration(
        param_type,
        parameter.is_property(),
        &lang.escape_reserved(parameter.name()),
        parameter.default_value().cloned(),
    )
}
