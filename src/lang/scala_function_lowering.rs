//! Scala-owned function declaration grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::error::{FunctionLoweringError, SigilStitchError};
use crate::lang::function_lowering::{
    SignatureBuilder, inline_default_value, tupled_parameter_list,
    type_params_with_inline_constraints,
};
use crate::lang::scala::{Scala, emit_name_and_type};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::fun_spec::ValidatedFunction;
use crate::spec::parameter_spec::ParameterSpec;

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
    emit_preamble(&mut block, lang, function)?;

    let mut signature = SignatureBuilder::new();
    signature.push_literal(lang.render_visibility(
        function.modifiers().visibility,
        function.declaration_context(),
    ));
    if function.modifiers().is_override {
        signature.push_literal("override ");
    }
    signature.push_literal("def ");
    if function.name() == "this" {
        // `def this(...)` declares an auxiliary constructor.
        signature.push_literal("this");
    } else {
        signature.push_literal(&lang.escape_reserved(function.name()));
    }
    let type_params = type_params_with_inline_constraints(function, lang.file_extension())?;
    append_type_parameters(&mut signature, type_params.as_ref())?;
    signature.push_literal("(");
    let mut first = true;
    signature.push_code(tupled_parameter_list(
        function.parameters(),
        |parameters, parameter| {
            emit_parameter(parameters, lang, parameter, first);
            first = false;
        },
    )?);
    signature.push_literal(")");
    append_suffixes(&mut signature, function);
    if let Some(returns) = function.returns() {
        let native_empty = crate::type_name::TypeName::primitive("Unit");
        let return_type = returns.first().unwrap_or(&native_empty);
        signature.push_literal(": ");
        signature.push_type(return_type);
    }

    if let Some(body) = function.body() {
        signature.push_literal(" = {");
        signature.append_to(&mut block);
        block.add_line();
        block.add("%>", ());
        block.add_code(body.clone());
        if !body.ends_with_newline_or_block_close() {
            block.add_line();
        }
        block.add("%<}", ());
        block.add_line();
    } else {
        signature.append_to(&mut block);
        block.add_line();
    }
    block.build()
}

fn append_type_parameters(
    signature: &mut SignatureBuilder,
    type_params: &[crate::spec::where_spec::GenericParamView<'_>],
) -> Result<(), SigilStitchError> {
    if type_params.is_empty() {
        return Ok(());
    }
    signature.push_literal("[");
    for (index, parameter) in type_params.iter().enumerate() {
        if index > 0 {
            signature.push_literal(", ");
        }
        signature.push_literal(parameter.name());
        if let Some(kind) = parameter.kind() {
            signature.push_literal(&scala_kind(kind));
        }
        if let crate::spec::where_spec::GenericParamDomain::Single { kind: Some(kind) } =
            parameter.domain().as_ref()
        {
            signature.push_literal(&crate::lang::scala::generic_kind_suffix(kind)?);
        }
        if !parameter.bounds().is_empty() {
            signature.push_literal(" <: ");
            for (bound_index, bound) in parameter.bounds().iter().enumerate() {
                if bound_index > 0 {
                    signature.push_literal(" with ");
                }
                signature.push_type(bound);
            }
        }
        for bound in parameter.context_bounds() {
            signature.push_literal(" : ");
            signature.push_type(bound);
        }
    }
    signature.push_literal("]");
    Ok(())
}

#[expect(
    deprecated,
    reason = "one semantic path also accepts released compatibility inputs"
)]
fn scala_kind(kind: &crate::spec::where_spec::TypeParamKind) -> String {
    match kind {
        crate::spec::where_spec::TypeParamKind::Constructor1 => "[_]".to_string(),
        crate::spec::where_spec::TypeParamKind::Constructor2 => "[_, _]".to_string(),
        crate::spec::where_spec::TypeParamKind::Raw(value) => value.clone(),
    }
}

fn emit_parameter(
    block: &mut CodeBlockBuilder,
    lang: &Scala,
    parameter: &ParameterSpec,
    first: bool,
) {
    emit_name_and_type(
        block,
        lang.escape_parameter_name(parameter.name(), first),
        parameter.param_type(),
    );
    if let Some(default) = parameter.default_value() {
        block.add(" = %L", inline_default_value(default));
    }
}

fn append_suffixes(signature: &mut SignatureBuilder, function: ValidatedFunction<'_>) {
    for suffix in function.suffixes() {
        signature.push_literal(" ");
        signature.push_literal(suffix);
    }
}

fn emit_preamble(
    block: &mut CodeBlockBuilder,
    lang: &Scala,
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
