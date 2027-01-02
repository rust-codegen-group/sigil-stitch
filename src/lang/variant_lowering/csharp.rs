//! C#-owned enum-member grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::lang::csharp::CSharp;
use crate::lang::csharp_layout::{self, EqualsInlineBreak};
use crate::spec::enum_variant_spec::ValidatedVariants;

use super::{emit_doc, emit_raw_annotations, emit_structured_annotations};

pub(crate) fn lower(
    lang: &CSharp,
    variants: ValidatedVariants<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    for (index, variant) in variants.variants().iter().enumerate() {
        let has_leading_metadata = !variant.doc().is_empty()
            || !variant.annotation_specs().is_empty()
            || !variant.annotations().is_empty();
        if index > 0 && has_leading_metadata {
            block.add_line();
        }
        emit_doc(&mut block, lang, variant);
        emit_structured_annotations(&mut block, variant, "[", "]")?;
        emit_raw_annotations(&mut block, variant);
        block.add("%L", variant.name());
        if let Some(discriminant) = variant.discriminant() {
            block.push_nodes(
                csharp_layout::attached_equals_rhs(
                    discriminant.clone(),
                    EqualsInlineBreak::AllowFirstLine,
                )
                .nodes,
            );
        }
        block.add(",", ());
        block.add_line();
    }
    block.build()
}
