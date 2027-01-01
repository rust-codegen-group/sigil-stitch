//! C++-owned function declaration grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::error::{FunctionLoweringError, SigilStitchError};
use crate::lang::cpp::Cpp;
use crate::lang::cpp_layout;
use crate::lang::function_lowering::{SignatureBuilder, inline_default_value};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::fun_spec::ValidatedFunction;
use crate::spec::parameter_spec::ParameterSpec;

pub(crate) fn validate_returns(
    lang: &Cpp,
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
    lang: &Cpp,
    function: ValidatedFunction<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    validate_returns(lang, *function)?;
    let mut block = CodeBlock::builder();
    emit_preamble(&mut block, lang, function)?;
    let template_params: Vec<CodeBlock> = function
        .generic_params()
        .map(|parameter| {
            let pack = matches!(
                parameter.domain().as_ref(),
                crate::spec::where_spec::GenericParamDomain::Pack { .. }
            );
            CodeBlock::of(
                if pack { "class... %L" } else { "class %L" },
                parameter.name(),
            )
        })
        .collect::<Result<_, _>>()?;
    if !template_params.is_empty() {
        block.add_code(cpp_layout::template_declaration(template_params));
        block.add_line();
    }

    let mut signature = SignatureBuilder::new();
    if function.modifiers().is_abstract {
        signature.push_literal("virtual ");
    }
    if function.modifiers().is_static {
        signature.push_literal("static ");
    }
    if function.modifiers().is_async {
        signature.push_literal("async ");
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
        .map(|parameter| emit_parameter(lang, parameter))
        .collect::<Result<_, _>>()?;
    let suffixes = collect_suffixes(function);
    let (tail, has_body) = match function.delegation() {
        Some(delegation) => (
            cpp_layout::CppSignatureTail::ConstructorInitializers(delegation.clone()),
            true,
        ),
        None if function.body().is_some() => (cpp_layout::CppSignatureTail::OpenBrace, true),
        None => (cpp_layout::CppSignatureTail::Semicolon, false),
    };
    signature.push_code(cpp_layout::parameters_with_tail(params, &suffixes, tail));

    finish(&mut block, signature, function, has_body);
    block.build()
}

fn emit_preamble(
    block: &mut CodeBlockBuilder,
    lang: &Cpp,
    function: ValidatedFunction<'_>,
) -> Result<(), SigilStitchError> {
    if !function.doc().is_empty() {
        let lines: Vec<&str> = function.doc().iter().map(String::as_str).collect();
        block.add("%L", lang.render_doc_comment(&lines));
        block.add_line();
    }
    for annotation in function.annotation_specs() {
        block.add_code(annotation.emit_with_syntax("[[", "]]")?);
        block.add_line();
    }
    for annotation in function.annotations() {
        block.add_code(annotation.clone());
        block.add_line();
    }
    Ok(())
}

fn emit_parameter(lang: &Cpp, parameter: &ParameterSpec) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    if !parameter.param_type().is_empty() {
        block.add("%T ", parameter.param_type().clone());
    }
    block.add("%L", lang.escape_reserved(parameter.name()));
    if let Some(default) = parameter.default_value() {
        block.add(" = %L", inline_default_value(default));
    }
    block.build()
}

fn collect_suffixes(function: ValidatedFunction<'_>) -> Vec<String> {
    let mut suffixes = Vec::new();
    let mut override_pending = function.modifiers().is_override
        && !function
            .suffixes()
            .iter()
            .any(|suffix| suffix.trim() == "override");
    for suffix in function.suffixes() {
        if override_pending && suffix.trim_start().starts_with('=') {
            suffixes.push("override".to_owned());
            override_pending = false;
        }
        suffixes.push(suffix.clone());
    }
    if override_pending {
        suffixes.push("override".to_owned());
    }
    suffixes
}

fn finish(
    block: &mut CodeBlockBuilder,
    signature: SignatureBuilder,
    function: ValidatedFunction<'_>,
    has_body: bool,
) {
    signature.append_to(block);
    block.add_line();
    if !has_body {
        return;
    }

    block.add("%>", ());
    if let Some(body) = function.body()
        && !body.is_empty()
    {
        block.add_code(body.clone());
        if !body.ends_with_newline_or_block_close() {
            block.add_line();
        }
    }
    block.add("%<}", ());
    block.add_line();
}
