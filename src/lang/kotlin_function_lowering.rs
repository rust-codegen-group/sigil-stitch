//! Kotlin-owned function declaration grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::code_node::CodeNode;
use crate::error::{FunctionLoweringError, SigilStitchError, SourcePreparationError};
use crate::lang::capability::FunctionForm;
use crate::lang::function_lowering::type_params_with_inline_constraints;
use crate::lang::kotlin::Kotlin;
use crate::lang::kotlin_layout::{self, FunctionSignatureParts};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::fun_spec::ValidatedFunction;
use crate::spec::modifiers::Visibility;
use crate::spec::parameter_spec::ParameterSpec;
use crate::spec::where_spec::GenericParamView;
use crate::type_name::TypeName;

pub(crate) fn validate_generic_parameters(
    lang: &Kotlin,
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
    lang: &Kotlin,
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
    lang: &Kotlin,
    function: ValidatedFunction<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    validate_returns(lang, *function)?;
    let mut block = CodeBlock::builder();
    emit_doc(&mut block, lang, function);
    let annotations = kotlin_layout::collect_annotations(
        function.annotation_specs(),
        function.annotations(),
        "@",
    )?;

    let mut prefix = String::new();
    if function.modifiers().visibility != Visibility::Inherited {
        prefix.push_str(lang.render_visibility(
            function.modifiers().visibility,
            function.declaration_context(),
        ));
    }
    if function.modifiers().is_abstract {
        prefix.push_str("abstract ");
    }
    if function.modifiers().is_override {
        prefix.push_str("override ");
    }
    if function.modifiers().is_async {
        prefix.push_str("suspend ");
    }
    if function.form() != FunctionForm::Constructor {
        prefix.push_str("fun ");
    }

    let type_params = type_params_with_inline_constraints(function, lang.file_extension())?;
    let (declaration_type_params, where_bounds) = split_kotlin_bounds(type_params.as_ref());
    let lowered_type_params: Vec<CodeBlock> = declaration_type_params
        .iter()
        .map(|parameter| {
            kotlin_layout::type_parameter(parameter.name(), parameter.bounds().first())
        })
        .collect();
    let params: Vec<CodeBlock> = function
        .parameters()
        .iter()
        .map(|parameter| lower_parameter(lang, parameter))
        .collect();
    let return_type = function.returns().map(|returns| {
        returns
            .first()
            .cloned()
            .unwrap_or_else(|| TypeName::primitive("Unit"))
    });
    let delegation = function.delegation().cloned();

    let terminator = match function.body() {
        None => "",
        Some(body) if body.is_empty() => " {}",
        Some(_) => " {",
    };

    let signature = kotlin_layout::function_signature(FunctionSignatureParts {
        prefix,
        type_params: lowered_type_params,
        name: function.name(),
        params,
        suffixes: function.suffixes(),
        return_type,
        delegation,
        where_constraints: where_bounds,
        terminator,
    });

    if let Some(body) = function.body().filter(|body| !body.is_empty()) {
        for annotation in annotations {
            block.add_code(annotation);
            block.add_line();
        }
        block.push_nodes(signature.nodes);
        block.add_line();
        block.add("%>", ());
        block.add_code(body.clone());
        if !body.ends_with_newline_or_block_close() {
            block.add_line();
        }
        block.add("%<}", ());
        block.add_line();
    } else {
        block.push_nodes(kotlin_layout::with_inline_annotations(annotations, signature).nodes);
        block.add_line();
    }

    block.build()
}

fn emit_doc(block: &mut CodeBlockBuilder, lang: &Kotlin, function: ValidatedFunction<'_>) {
    if !function.doc().is_empty() {
        let lines: Vec<&str> = function.doc().iter().map(String::as_str).collect();
        block.add("%L", lang.render_doc_comment(&lines));
        block.add_line();
    }
}

fn lower_parameter(lang: &Kotlin, parameter: &ParameterSpec) -> CodeBlock {
    let property = if parameter.is_property() {
        "val "
    } else if parameter.is_mutable_property() {
        "var "
    } else {
        ""
    };
    let prefix = CodeBlock {
        nodes: vec![CodeNode::Literal(format!(
            "{property}{}",
            lang.escape_reserved(parameter.name())
        ))],
    };
    let ty = (!parameter.param_type().is_empty()).then(|| parameter.param_type().clone());
    let default = parameter.default_value().cloned();
    kotlin_layout::typed_binding(prefix, ty, default)
}

fn split_kotlin_bounds<'a>(
    type_params: &[GenericParamView<'a>],
) -> (Vec<GenericParamView<'a>>, Vec<(String, TypeName)>) {
    let mut declaration_type_params = type_params.to_vec();
    let mut where_bounds = Vec::new();

    for type_param in &mut declaration_type_params {
        let bounds = std::mem::take(&mut type_param.bounds);
        if bounds.len() <= 1 {
            type_param.bounds = bounds;
            continue;
        }
        where_bounds.extend(
            bounds
                .iter()
                .cloned()
                .map(|bound| (type_param.name().to_string(), bound)),
        );
    }

    (declaration_type_params, where_bounds)
}
