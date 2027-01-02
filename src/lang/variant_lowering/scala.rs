//! Scala-owned enum-case grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::lang::RendererLang;
use crate::lang::scala::Scala;
use crate::lang::scala_layout;
use crate::spec::enum_variant_spec::ValidatedVariants;

use super::{emit_doc, emit_raw_annotations};

pub(crate) fn lower(
    lang: &Scala,
    variants: ValidatedVariants<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    for variant in variants.variants() {
        emit_doc(&mut block, lang, variant);
        scala_layout::emit_annotations(&mut block, variant.annotation_specs());
        emit_raw_annotations(&mut block, variant);
        block.add("case %L", lang.escape_reserved(variant.name()));
        block.add_line();
    }
    block.build()
}
