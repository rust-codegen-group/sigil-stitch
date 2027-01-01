//! Kotlin-owned enum-entry grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::CodeNode;
use crate::error::{SigilStitchError, VariantLoweringError};
use crate::lang::kotlin::Kotlin;
use crate::lang::kotlin_layout;
use crate::spec::enum_variant_spec::{ValidatedVariants, VariantIntent};

use super::emit_doc;

pub(crate) fn validate(lang: &Kotlin, variants: VariantIntent<'_>) -> Result<(), SigilStitchError> {
    crate::lang::validation::first_error(|errors| collect_validation_errors(lang, variants, errors))
}

pub(crate) fn collect_validation_errors(
    lang: &Kotlin,
    variants: VariantIntent<'_>,
    errors: &mut Vec<SigilStitchError>,
) {
    if variants.has_opaque_members() {
        return;
    }

    for variant in variants.variants() {
        let argument_count = variant.constructor_arguments().len();
        if !variants.has_declared_constructor() {
            if argument_count != 0 {
                errors.push(
                    VariantLoweringError::MissingVariantConstructor {
                        language: crate::lang::RendererLang::file_extension(lang).to_string(),
                        type_name: variants.owner_name().to_string(),
                        variant_name: variant.name().to_string(),
                    }
                    .into(),
                );
            }
        } else if !variants.has_compatible_constructor(argument_count) {
            errors.push(
                VariantLoweringError::IncompatibleVariantConstructorArguments {
                    language: crate::lang::RendererLang::file_extension(lang).to_string(),
                    type_name: variants.owner_name().to_string(),
                    variant_name: variant.name().to_string(),
                    argument_count,
                }
                .into(),
            );
        }
    }
}

pub(crate) fn lower(
    lang: &Kotlin,
    variants: ValidatedVariants<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    let count = variants.variants().len();
    for (index, variant) in variants.variants().iter().enumerate() {
        emit_doc(&mut block, lang, variant);
        let annotations = kotlin_layout::collect_annotations(
            variant.annotation_specs(),
            variant.annotations(),
            "@",
        )?;

        let mut nodes = vec![CodeNode::Literal(variant.name().to_owned())];
        if !variant.constructor_arguments().is_empty() {
            let args: Vec<CodeBlock> = variant
                .constructor_arguments()
                .iter()
                .cloned()
                .map(CodeBlock::for_inline_composition)
                .collect();
            nodes.extend(kotlin_layout::arguments(args).nodes);
        }
        if index + 1 != count || !variants.has_non_variant_members() {
            nodes.push(CodeNode::Literal(",".to_owned()));
        } else {
            nodes.push(CodeNode::Literal(";".to_owned()));
        }
        block.push_nodes(
            kotlin_layout::with_inline_annotations(annotations, CodeBlock { nodes }).nodes,
        );
        block.add_line();
    }
    block.build()
}
