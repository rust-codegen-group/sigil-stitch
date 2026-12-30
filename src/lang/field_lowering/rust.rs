//! Rust-owned field grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::CodeNode;
use crate::error::{FieldLoweringError, SigilStitchError};
use crate::lang::capability::{FieldCapability, FieldCapabilityProfile, FieldContext};
use crate::lang::rust::Rust;
use crate::lang::rust_layout::{self, AttachedRhsPrefix};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::field_spec::{FieldSequenceIntent, ValidatedFields};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};
use unicode_normalization::UnicodeNormalization;

use super::{collect_invalid_identifiers, collect_name_collisions_by, emit_annotations, emit_doc};

const CAPABILITIES: &[FieldCapability] =
    &[FieldCapability::ExplicitType, FieldCapability::Attributes];
pub(crate) const REQUIRED: &[FieldCapability] = &[FieldCapability::ExplicitType];
pub(crate) const PAYLOAD_CAPABILITIES: &[FieldCapability] =
    &[FieldCapability::ExplicitType, FieldCapability::Attributes];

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
        PAYLOAD_CAPABILITIES,
    )
    .with_required_capabilities(REQUIRED),
];

fn is_valid_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|ch| ch == '_' || unicode_ident::is_xid_start(ch))
        && chars.all(unicode_ident::is_xid_continue)
}

fn is_forbidden_field_name(name: &str) -> bool {
    matches!(name, "_" | "self" | "Self" | "super" | "crate")
}

pub(in crate::lang) fn is_usable_field_name(name: &str) -> bool {
    is_valid_identifier(name) && !is_forbidden_field_name(name)
}

pub(crate) fn validate(
    lang: &Rust,
    fields: FieldSequenceIntent<'_>,
) -> Result<(), SigilStitchError> {
    crate::lang::validation::first_error(|errors| collect_validation_errors(lang, fields, errors))
}

pub(crate) fn collect_validation_errors(
    lang: &Rust,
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
        if is_forbidden_field_name(field.name()) {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "Rust reserves this identifier in field position".to_string(),
                }
                .into(),
            );
        }
        let visibility_is_valid = if matches!(
            fields.context(),
            FieldContext::VariantRecordPayload(_) | FieldContext::ClosedSumRecordPayload
        ) {
            field.modifiers().visibility == Visibility::Inherited
        } else {
            !matches!(field.modifiers().visibility, Visibility::Protected)
        };
        if !visibility_is_valid {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "Rust fields do not support this visibility in the selected context"
                        .to_string(),
                }
                .into(),
            );
        }
        if field.tag().is_some() {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "the legacy tag escape hatch is only valid for Go struct fields"
                        .to_string(),
                }
                .into(),
            );
        }
    }
}

pub(crate) fn lower(
    lang: &Rust,
    fields: ValidatedFields<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    let payload = matches!(
        fields.context(),
        FieldContext::VariantRecordPayload(_) | FieldContext::ClosedSumRecordPayload
    );
    let declaration_context = match fields.context() {
        FieldContext::Direct(context) => context,
        FieldContext::TypeMember(_)
        | FieldContext::VariantRecordPayload(_)
        | FieldContext::ClosedSumRecordPayload => DeclarationContext::Member,
    };
    for field in fields.fields() {
        emit_doc(&mut block, lang, field);
        emit_annotations(&mut block, field, "#[", "]")?;
        if !payload {
            block.add(
                "%L",
                lang.render_visibility(field.modifiers().visibility, declaration_context),
            );
        }
        block.add("%L", lang.escape_field_name(field.name()));
        block.add_code(rust_layout::attached_rhs(
            AttachedRhsPrefix::Colon,
            CodeBlock {
                nodes: vec![CodeNode::TypeRef(field.field_type().clone())],
            },
        ));
        block.add(",", ());
        block.add_line();
    }
    block.build()
}
