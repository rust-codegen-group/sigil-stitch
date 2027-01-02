//! Ruby-owned function declaration grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::code_node::{CodeNode, SuffixBreakPolicy, SuffixWidthMode};
use crate::error::SigilStitchError;
use crate::lang::function_lowering::{SignatureBuilder, inline_default_value};
use crate::lang::layout::line_suffix;
use crate::lang::ruby::Ruby;
use crate::lang::ruby_layout;
use crate::lang::{CodeLang, RendererLang};
use crate::spec::fun_spec::ValidatedFunction;
use crate::spec::parameter_spec::ParameterSpec;

pub(crate) fn lower(
    lang: &Ruby,
    function: ValidatedFunction<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();

    let visibility = lang.render_visibility(
        function.modifiers().visibility,
        function.declaration_context(),
    );
    if !visibility.is_empty() {
        block.add("%L", visibility.to_string());
    }
    emit_preamble(&mut block, lang, function);

    let mut signature = SignatureBuilder::new();
    signature.push_literal("def ");
    signature.push_literal(function.name());
    let parameter_items = function
        .parameters()
        .iter()
        .map(|parameter| lower_parameter(lang, parameter))
        .collect();
    signature.push_nodes(ruby_layout::parameters(parameter_items).nodes);
    append_suffixes(&mut signature, function);
    signature.append_to(&mut block);
    block.add_line();
    block.add("%>", ());
    let body = function
        .body()
        .expect("Ruby function validation requires a body");
    block.add_code(body.clone());
    if !body.is_empty() && !body.ends_with_newline_or_block_close() {
        block.add_line();
    }
    block.add("%<end", ());
    block.add_line();
    block.build()
}

fn lower_parameter(lang: &Ruby, parameter: &ParameterSpec) -> CodeBlock {
    let mut nodes = vec![CodeNode::Literal(lang.escape_reserved(parameter.name()))];
    if let Some(default) = parameter.default_value() {
        nodes.push(CodeNode::Literal(" = ".to_owned()));
        nodes.push(CodeNode::Nested(inline_default_value(default)));
    }
    CodeBlock { nodes }
}

fn append_suffixes(signature: &mut SignatureBuilder, function: ValidatedFunction<'_>) {
    for suffix in function.suffixes() {
        if suffix.trim_start().starts_with('#') {
            signature.push_nodes(
                line_suffix(
                    SuffixWidthMode::IgnoreWidth,
                    SuffixBreakPolicy::KeepParent,
                    vec![CodeNode::Literal(format!(" {suffix}"))],
                )
                .nodes,
            );
        } else {
            signature.push_literal(" ");
            signature.push_literal(suffix);
        }
    }
}

fn emit_preamble(block: &mut CodeBlockBuilder, lang: &Ruby, function: ValidatedFunction<'_>) {
    if !function.doc().is_empty() {
        let lines: Vec<&str> = function.doc().iter().map(String::as_str).collect();
        block.add("%L", lang.render_doc_comment(&lines));
        block.add_line();
    }
}
