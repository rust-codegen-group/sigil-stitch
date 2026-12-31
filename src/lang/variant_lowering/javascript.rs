//! JavaScript-owned enum-like class-member grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, StringLitArg};
use crate::error::SigilStitchError;
use crate::lang::RendererLang;
use crate::lang::javascript::JavaScript;
use crate::lang::javascript_layout;
use crate::spec::enum_variant_spec::ValidatedVariants;

use super::emit_doc;

pub(crate) fn lower(
    lang: &JavaScript,
    variants: ValidatedVariants<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    for variant in variants.variants() {
        emit_doc(&mut block, lang, variant);
        block.add("static %L", variant.name());
        let init_block = if let Some(discriminant) = variant.discriminant() {
            discriminant.clone()
        } else {
            CodeBlock::of("%S", (StringLitArg(variant.name().to_string()),))?
        };
        block.push_nodes(javascript_layout::field_initializer(init_block).nodes);
        let statement_end = lang.render_statement_end()?;
        if !statement_end.is_empty() {
            block.add("%L", statement_end);
        }
        block.add_line();
    }
    block.build()
}
