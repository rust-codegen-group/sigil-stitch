//! Rust-owned function declaration grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::code_node::CodeNode;
use crate::error::{FunctionLoweringError, SigilStitchError, SourcePreparationError};
use crate::lang::function_lowering::SignatureBuilder;
use crate::lang::rust::Rust;
use crate::lang::rust_layout::{self, WhereClausePresence, WhereTerminator};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::fun_spec::ValidatedFunction;
use crate::spec::parameter_spec::ParameterSpec;

pub(crate) fn validate_generic_parameters(
    lang: &Rust,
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
            } | crate::spec::where_spec::GenericParamDomain::Lifetime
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
    lang: &Rust,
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
    lang: &Rust,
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
    if function.modifiers().is_async {
        signature.push_literal("async ");
    }
    signature.push_literal("fn ");
    signature.push_literal(function.name());
    let generic_params = rust_layout::ordered_generic_params(&function.type_params());
    let lowered_params: Vec<CodeBlock> = function
        .parameters()
        .iter()
        .map(|parameter| emit_parameter(lang, parameter))
        .collect::<Result<_, _>>()?;
    let return_type = function.returns().map(|returns| {
        returns
            .first()
            .cloned()
            .unwrap_or_else(|| crate::type_name::TypeName::primitive("()"))
    });
    let has_where = !function.where_constraints().is_empty();
    let where_presence = if has_where {
        WhereClausePresence::HasWhere
    } else {
        WhereClausePresence::None
    };
    let tail = if has_where {
        CodeBlock { nodes: Vec::new() }
    } else if function.body().is_some() {
        CodeBlock {
            nodes: vec![CodeNode::Literal(" {".to_owned())],
        }
    } else {
        CodeBlock {
            nodes: vec![CodeNode::Literal(";".to_owned())],
        }
    };
    let has_params = !lowered_params.is_empty();
    let (params_and_return, emitted_where_keyword) = rust_layout::function_params_and_return(
        lowered_params,
        function.suffixes(),
        return_type,
        where_presence,
        tail,
    );
    if !generic_params.is_empty() && has_params {
        signature.push_code(rust_layout::cascade_break_to_sibling(
            rust_layout::generic_parameters(generic_params),
            params_and_return,
        ));
    } else {
        if !generic_params.is_empty() {
            signature.push_code(rust_layout::generic_parameters(generic_params));
        }
        signature.push_code(params_and_return);
    }
    signature.append_to(&mut block);

    if has_where {
        if !emitted_where_keyword {
            block.add_line();
            block.add("where", ());
        }
        let terminator = if function.body().is_some() {
            WhereTerminator::OpenBrace
        } else {
            WhereTerminator::Semicolon
        };
        block.push_nodes(
            rust_layout::where_clause_predicates(function.where_constraints(), terminator).nodes,
        );
    } else {
        block.add_line();
    }

    if let Some(body) = function.body() {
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

fn emit_parameter(lang: &Rust, parameter: &ParameterSpec) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    block.add("%L", lang.escape_reserved(parameter.name()));
    if !parameter.param_type().is_empty() {
        block.add(": %T", parameter.param_type().clone());
    }
    block.build()
}

fn emit_preamble(
    block: &mut CodeBlockBuilder,
    lang: &Rust,
    function: ValidatedFunction<'_>,
) -> Result<(), SigilStitchError> {
    if !function.doc().is_empty() {
        let lines: Vec<&str> = function.doc().iter().map(String::as_str).collect();
        block.add("%L", lang.render_doc_comment(&lines));
        block.add_line();
    }
    for annotation in function.annotation_specs() {
        block.add_code(annotation.emit_with_syntax("#[", "]")?);
        block.add_line();
    }
    for annotation in function.annotations() {
        block.add_code(annotation.clone());
        block.add_line();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code_node::CodeNode;
    use crate::lang::rust::Rust;
    use crate::spec::fun_spec::FunSpec;
    use crate::spec::modifiers::DeclarationContext;
    use crate::spec::where_spec::GenericParamSpec;
    use crate::type_name::TypeName;

    #[test]
    fn where_continuations_use_structural_indentation() {
        let function = FunSpec::builder("work")
            .add_generic_param(GenericParamSpec::single("T").unwrap())
            .add_where_constraint(TypeName::primitive("T"), vec![TypeName::primitive("Clone")])
            .body(CodeBlock::of("todo!()", ()).unwrap())
            .build()
            .unwrap();
        let block = function
            .emit(
                &Rust::with_indent(Rust::new(), "<indent>"),
                DeclarationContext::TopLevel,
            )
            .unwrap();

        assert!(block.nodes.windows(3).any(|nodes| {
            matches!(
                nodes,
                [CodeNode::Literal(where_keyword), CodeNode::Newline, CodeNode::Indent]
                    if where_keyword == "where"
            )
        }));
        assert!(
            !block
                .nodes
                .iter()
                .any(|node| matches!(node, CodeNode::Literal(text) if text.contains("<indent>")))
        );
    }
}
