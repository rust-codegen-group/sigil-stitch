//! OCaml-owned variant-constructor grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::CodeNode;
use crate::error::SigilStitchError;
use crate::lang::ocaml::OCaml;
use crate::lang::ocaml_layout;
use crate::lang::{CodeLang, RendererLang};
use crate::spec::enum_variant_spec::ValidatedVariants;
use crate::spec::field_spec::ValidatedFields;
use crate::type_name::TypeName;

pub(crate) fn lower_constructor(
    lang: &OCaml,
    name: &str,
    positional_payload: &[TypeName],
    record_payload: Option<&ValidatedFields<'_>>,
    doc: &[String],
) -> CodeBlock {
    let mut nodes = vec![CodeNode::Literal(name.to_owned())];
    if !positional_payload.is_empty() {
        let payloads: Vec<CodeBlock> = positional_payload
            .iter()
            .map(lower_positional_slot)
            .collect();
        nodes.extend(ocaml_layout::variant_positional_payload(payloads).nodes);
    } else if let Some(fields) = record_payload {
        let parts = crate::lang::field_lowering::ocaml::field_parts(lang, fields);
        nodes.extend(ocaml_layout::variant_record_payload(parts, lang.indent_unit()).nodes);
    }
    if !doc.is_empty() {
        let lines: Vec<&str> = doc.iter().map(String::as_str).collect();
        let rendered = lang.render_doc_comment(&lines);
        nodes.extend(ocaml_layout::item_doc_suffix(&rendered).nodes);
    }
    CodeBlock { nodes }
}

fn lower_positional_slot(payload: &TypeName) -> CodeBlock {
    if ocaml_layout::needs_compound_parens(payload) {
        CodeBlock {
            nodes: vec![
                CodeNode::Literal("(".to_owned()),
                CodeNode::TypeRef(payload.clone()),
                CodeNode::Literal(")".to_owned()),
            ],
        }
    } else {
        CodeBlock {
            nodes: vec![CodeNode::TypeRef(payload.clone())],
        }
    }
}

pub(crate) fn lower(
    lang: &OCaml,
    variants: ValidatedVariants<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let cases: Vec<CodeBlock> = variants
        .variants()
        .iter()
        .enumerate()
        .map(|(index, variant)| {
            lower_constructor(
                lang,
                variant.name(),
                variant.positional_payload(),
                variants.record_payload_fields(index),
                variant.doc(),
            )
        })
        .collect();
    Ok(ocaml_layout::variant_body(cases))
}
