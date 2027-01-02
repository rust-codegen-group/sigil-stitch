//! Dart-owned enum-value grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::lang::dart::Dart;
use crate::spec::enum_variant_spec::ValidatedVariants;

use super::{emit_doc, emit_raw_annotations, emit_structured_annotations};

pub(crate) fn lower(
    lang: &Dart,
    variants: ValidatedVariants<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    let count = variants.variants().len();
    for (index, variant) in variants.variants().iter().enumerate() {
        emit_doc(&mut block, lang, variant);
        emit_structured_annotations(&mut block, variant, "@", "")?;
        emit_raw_annotations(&mut block, variant);
        block.add("%L", variant.name());
        if index + 1 != count || !variants.has_non_variant_members() {
            block.add(",", ());
        } else {
            block.add(";", ());
        }
        block.add_line();
    }
    block.build()
}
