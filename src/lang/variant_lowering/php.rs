//! PHP-owned enum-case grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::lang::php::Php;
use crate::lang::php_layout;
use crate::spec::enum_variant_spec::ValidatedVariants;

use super::{emit_doc, emit_raw_annotations};

pub(crate) fn lower(
    lang: &Php,
    variants: ValidatedVariants<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    for variant in variants.variants() {
        emit_doc(&mut block, lang, variant);
        php_layout::emit_annotations(&mut block, variant.annotation_specs());
        emit_raw_annotations(&mut block, variant);
        block.add(&format!("case {};", variant.name()), ());
        block.add_line();
    }
    block.build()
}
