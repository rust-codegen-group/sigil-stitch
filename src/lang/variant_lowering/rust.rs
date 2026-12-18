//! Rust-owned enum-variant grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::lang::CodeLang;
use crate::lang::rust::Rust;
use crate::spec::enum_variant_spec::ValidatedVariants;

use super::{emit_doc, emit_raw_annotations, emit_structured_annotations};

pub(crate) fn lower(
    lang: &Rust,
    variants: ValidatedVariants<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    for (index, variant) in variants.variants().iter().enumerate() {
        emit_doc(&mut block, lang, variant);
        emit_structured_annotations(&mut block, variant, "#[", "]")?;
        emit_raw_annotations(&mut block, variant);
        block.add("%L", variant.name());
        if !variant.positional_payload().is_empty() {
            block.add("(", ());
            for (payload_index, payload) in variant.positional_payload().iter().enumerate() {
                if payload_index > 0 {
                    block.add(", ", ());
                }
                block.add("%T", payload.clone());
            }
            block.add(")", ());
        } else if let Some(fields) = variants.record_payload_fields(index) {
            block.add(" {", ());
            block.add_line();
            block.add("%>", ());
            block.add_code(lang.lower_fields(fields.clone())?);
            block.add("%<}", ());
        } else if let Some(discriminant) = variant.discriminant().or_else(|| variant.legacy_value())
        {
            block.add(" = %L", discriminant.clone());
        }
        block.add(",", ());
        block.add_line();
    }
    block.build()
}
