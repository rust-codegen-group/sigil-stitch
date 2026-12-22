//! Enum-variant sequence lowering.

pub(crate) mod c;
pub(crate) mod cpp;
pub(crate) mod csharp;
pub(crate) mod dart;
pub(crate) mod haskell;
pub(crate) mod java;
pub(crate) mod javascript;
pub(crate) mod kotlin;
pub(crate) mod ocaml;
pub(crate) mod php;
pub(crate) mod python;
pub(crate) mod ruby;
pub(crate) mod rust;
pub(crate) mod scala;
pub(crate) mod swift;
pub(crate) mod typescript;

use crate::code_block::CodeBlockBuilder;
use crate::error::SigilStitchError;
use crate::lang::CodeLang;
use crate::spec::enum_variant_spec::EnumVariantSpec;

pub(crate) fn emit_doc<L: CodeLang + ?Sized>(
    block: &mut CodeBlockBuilder,
    lang: &L,
    variant: &EnumVariantSpec,
) {
    if variant.doc().is_empty() {
        return;
    }
    let lines: Vec<&str> = variant.doc().iter().map(String::as_str).collect();
    block.add("%L", lang.render_doc_comment(&lines));
    block.add_line();
}

pub(crate) fn emit_structured_annotations(
    block: &mut CodeBlockBuilder,
    variant: &EnumVariantSpec,
    prefix: &str,
    suffix: &str,
) -> Result<(), SigilStitchError> {
    for annotation in variant.annotation_specs() {
        block.add_code(annotation.emit_with_syntax(prefix, suffix)?);
        block.add_line();
    }
    Ok(())
}

pub(crate) fn emit_raw_annotations(block: &mut CodeBlockBuilder, variant: &EnumVariantSpec) {
    for annotation in variant.annotations() {
        block.add_code(annotation.clone());
        block.add_line();
    }
}
