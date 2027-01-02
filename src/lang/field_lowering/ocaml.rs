//! OCaml-owned record-field grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::{FieldLoweringError, SigilStitchError};
use crate::lang::capability::{FieldCapability, FieldCapabilityProfile, FieldContext};
use crate::lang::ocaml::OCaml;
use crate::lang::ocaml_layout::{self, RecordFieldParts};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::field_spec::{FieldSequenceIntent, ValidatedFields};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};
use unicode_normalization::UnicodeNormalization;

use super::{collect_invalid_identifiers, collect_name_collisions_by};

pub(crate) const CAPABILITIES: &[FieldCapability] =
    &[FieldCapability::ExplicitType, FieldCapability::ReadOnly];
pub(crate) const REQUIRED: &[FieldCapability] = &[FieldCapability::ExplicitType];

pub(crate) const PROFILES: &[FieldCapabilityProfile] = &[
    FieldCapabilityProfile::new(
        FieldContext::Direct(DeclarationContext::Member),
        CAPABILITIES,
    )
    .with_required_capabilities(REQUIRED),
    FieldCapabilityProfile::new(FieldContext::TypeMember(TypeKind::Struct), CAPABILITIES)
        .with_required_capabilities(REQUIRED),
    FieldCapabilityProfile::new(FieldContext::TypeMember(TypeKind::Class), CAPABILITIES)
        .with_required_capabilities(REQUIRED),
    FieldCapabilityProfile::new(
        FieldContext::VariantRecordPayload(TypeKind::Enum),
        CAPABILITIES,
    )
    .with_required_capabilities(REQUIRED),
];

fn is_valid_identifier(name: &str) -> bool {
    // OCaml 5.5, Lexical conventions: a limited Latin alphabet, not Unicode XID.
    fn lowercase(ch: char) -> bool {
        matches!(ch, '_' | 'a'..='z' | 'ß'..='ö' | 'ø'..='ÿ' | 'œ' | 'š' | 'ž')
    }
    fn continuation(ch: char) -> bool {
        lowercase(ch)
            || matches!(ch, '\'' | '0'..='9' | 'A'..='Z' | 'À'..='Ö' | 'Ø'..='Þ' | 'Œ' | 'Š' | 'Ž' | 'Ÿ' | 'ẞ')
    }
    // The lexer composes Latin letters with accents, but rejects e.g. K
    // even though unrestricted NFC would replace it with ASCII K.
    name.chars().next().is_some_and(lowercase)
        && name.chars().all(|ch| {
            continuation(ch)
                || matches!(
                    ch,
                    '\u{300}'..='\u{303}' | '\u{308}' | '\u{30a}' | '\u{30c}' | '\u{327}'
                )
        })
        && name.nfc().all(continuation)
}

pub(crate) fn validate(
    lang: &OCaml,
    fields: FieldSequenceIntent<'_>,
) -> Result<(), SigilStitchError> {
    crate::lang::validation::first_error(|errors| collect_validation_errors(lang, fields, errors))
}

pub(crate) fn collect_validation_errors(
    lang: &OCaml,
    fields: FieldSequenceIntent<'_>,
    errors: &mut Vec<SigilStitchError>,
) {
    collect_invalid_identifiers(lang, fields, is_valid_identifier, errors);
    collect_name_collisions_by(
        lang,
        fields,
        |name| lang.escape_field_name(name).nfc().collect(),
        errors,
    );
    for field in fields.fields() {
        if field.name() == "_" {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "OCaml record fields require a named label".to_string(),
                }
                .into(),
            );
        }
        if field.modifiers().visibility != Visibility::Inherited {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "OCaml record fields do not have declaration visibility modifiers"
                        .to_string(),
                }
                .into(),
            );
        }
        if matches!(
            fields.context(),
            FieldContext::VariantRecordPayload(_) | FieldContext::ClosedSumRecordPayload
        ) && !field.doc().is_empty()
        {
            errors.push(FieldLoweringError::InvalidField {
                language: lang.file_extension().to_string(),
                field_name: field.name().to_string(),
                context: fields.context(),
                reason:
                    "inline-record payload fields do not support standalone documentation blocks"
                        .to_string(),
            }.into());
        }
    }
}

pub(crate) fn field_parts(lang: &OCaml, fields: &ValidatedFields<'_>) -> Vec<RecordFieldParts> {
    let payload = matches!(
        fields.context(),
        FieldContext::VariantRecordPayload(_) | FieldContext::ClosedSumRecordPayload
    );
    fields
        .fields()
        .iter()
        .map(|field| {
            let doc = if !payload && !field.doc().is_empty() {
                let lines: Vec<&str> = field.doc().iter().map(String::as_str).collect();
                Some(lang.render_doc_comment(&lines))
            } else {
                None
            };
            RecordFieldParts {
                escaped_name: lang.escape_field_name(field.name()),
                field_type: field.field_type().clone(),
                doc,
            }
        })
        .collect()
}

pub(crate) fn lower(
    lang: &OCaml,
    fields: ValidatedFields<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    let payload = matches!(
        fields.context(),
        FieldContext::VariantRecordPayload(_) | FieldContext::ClosedSumRecordPayload
    );
    for (index, field) in field_parts(lang, &fields).into_iter().enumerate() {
        if index > 0 && payload {
            block.add("; ", ());
        }
        let suffix = if payload { "" } else { ";" };
        block.add_code(ocaml_layout::record_field(
            &field.escaped_name,
            field.field_type,
            suffix,
        ));
        if let Some(doc) = field.doc {
            block.add_code(ocaml_layout::item_doc_suffix(&doc));
        }
        if !payload {
            block.add_line();
        }
    }
    block.build()
}
