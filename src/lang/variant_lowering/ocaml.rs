//! OCaml-owned variant-constructor grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::lang::CodeLang;
use crate::lang::ocaml::OCaml;
use crate::spec::enum_variant_spec::{ValidatedVariants, VariantIntent};

use super::{collect_legacy_value_errors, emit_doc};

pub(crate) fn validate(lang: &OCaml, variants: VariantIntent<'_>) -> Result<(), SigilStitchError> {
    crate::lang::validation::first_error(|errors| collect_validation_errors(lang, variants, errors))
}

pub(crate) fn collect_validation_errors(
    lang: &OCaml,
    variants: VariantIntent<'_>,
    errors: &mut Vec<SigilStitchError>,
) {
    collect_legacy_value_errors(
        crate::lang::RendererLang::file_extension(lang),
        &variants,
        errors,
    );
}

pub(crate) fn lower(
    lang: &OCaml,
    variants: ValidatedVariants<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    for (index, variant) in variants.variants().iter().enumerate() {
        emit_doc(&mut block, lang, variant);
        if index > 0 {
            block.add("| ", ());
        }
        block.add("%L", variant.name());
        if !variant.positional_payload().is_empty() {
            block.add(" of ", ());
            for (payload_index, payload) in variant.positional_payload().iter().enumerate() {
                if payload_index > 0 {
                    block.add(" * ", ());
                }
                if crate::type_name_render::is_compound_type(payload) {
                    block.add("(%T)", payload.clone());
                } else {
                    block.add("%T", payload.clone());
                }
            }
        } else if let Some(fields) = variants.record_payload_fields(index) {
            block.add(" of { ", ());
            block.add_code(lang.lower_fields(fields.clone())?);
            block.add(" }", ());
        }
        block.add_line();
    }
    block.build()
}
