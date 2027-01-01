//! Lua-owned function declaration grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::code_node::{CodeNode, SuffixBreakPolicy, SuffixWidthMode};
use crate::error::SigilStitchError;
use crate::lang::function_lowering::SignatureBuilder;
use crate::lang::layout::line_suffix;
use crate::lang::lua::Lua;
use crate::lang::lua_layout;
use crate::lang::{CodeLang, RendererLang};
use crate::spec::fun_spec::ValidatedFunction;
use crate::spec::parameter_spec::ParameterSpec;

pub(crate) fn lower(
    lang: &Lua,
    function: ValidatedFunction<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    emit_preamble(&mut block, lang, function);

    let mut signature = SignatureBuilder::new();
    signature.push_literal("function ");
    signature.push_literal(function.name());
    let parameter_items = function
        .parameters()
        .iter()
        .map(|parameter| lower_parameter(lang, parameter))
        .collect();
    signature.push_nodes(lua_layout::parameters(parameter_items).nodes);
    append_suffixes(&mut signature, function);
    signature.append_to(&mut block);
    block.add_line();
    block.add("%>", ());
    let body = function
        .body()
        .expect("Lua function validation requires a body");
    block.add_code(body.clone());
    if !body.ends_with_newline_or_block_close() {
        block.add_line();
    }
    block.add("%<end", ());
    block.add_line();
    block.build()
}

fn append_suffixes(signature: &mut SignatureBuilder, function: ValidatedFunction<'_>) {
    for suffix in function.suffixes() {
        if suffix.trim_start().starts_with("--") {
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

fn lower_parameter(lang: &Lua, parameter: &ParameterSpec) -> CodeBlock {
    CodeBlock {
        nodes: vec![CodeNode::Literal(lang.escape_reserved(parameter.name()))],
    }
}

fn emit_preamble(block: &mut CodeBlockBuilder, lang: &Lua, function: ValidatedFunction<'_>) {
    if !function.doc().is_empty() {
        let lines: Vec<&str> = function.doc().iter().map(String::as_str).collect();
        let doc = lang.render_doc_comment(&lines);
        block.add("%L", doc);
    }
}
