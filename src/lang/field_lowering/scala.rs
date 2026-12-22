//! Scala-owned field grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::{FieldLoweringError, SigilStitchError};
use crate::lang::capability::{FieldCapability, FieldCapabilityProfile, FieldContext};
use crate::lang::scala::{Scala, emit_name_and_type, getter_conflict};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::field_spec::{FieldSequenceIntent, ValidatedFields};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};

use super::{
    collect_escaped_name_collisions, collect_invalid_identifiers, emit_annotations, emit_doc,
};

const CAPABILITIES: &[FieldCapability] = &[
    FieldCapability::ExplicitType,
    FieldCapability::Initializer,
    FieldCapability::Attributes,
    FieldCapability::ReadOnly,
];
pub(crate) const PAYLOAD_CAPABILITIES: &[FieldCapability] =
    &[FieldCapability::ExplicitType, FieldCapability::ReadOnly];
pub(crate) const PAYLOAD_REQUIRED: &[FieldCapability] = &[FieldCapability::ExplicitType];
pub(crate) const PROFILES: &[FieldCapabilityProfile] = &[
    FieldCapabilityProfile::new(
        FieldContext::Direct(DeclarationContext::Member),
        CAPABILITIES,
    ),
    FieldCapabilityProfile::new(FieldContext::TypeMember(TypeKind::Class), CAPABILITIES),
    FieldCapabilityProfile::new(FieldContext::TypeMember(TypeKind::Struct), CAPABILITIES),
    FieldCapabilityProfile::new(FieldContext::TypeMember(TypeKind::Enum), CAPABILITIES),
];

pub(crate) fn is_valid_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|ch| ch == '_' || ch == '$' || unicode_ident::is_xid_start(ch))
        && chars.all(|ch| ch == '$' || unicode_ident::is_xid_continue(ch))
}

pub(crate) fn validate(
    lang: &Scala,
    fields: FieldSequenceIntent<'_>,
) -> Result<(), SigilStitchError> {
    crate::lang::validation::first_error(|errors| collect_validation_errors(lang, fields, errors))
}

pub(crate) fn collect_validation_errors(
    lang: &Scala,
    fields: FieldSequenceIntent<'_>,
    errors: &mut Vec<SigilStitchError>,
) {
    collect_invalid_identifiers(lang, fields, is_valid_identifier, errors);
    collect_escaped_name_collisions(lang, fields, errors);
    let owner = match fields.context() {
        FieldContext::TypeMember(kind) => Some(kind),
        FieldContext::ClosedSumRecordPayload => Some(TypeKind::Enum),
        _ => None,
    };
    for field in fields.fields() {
        if fields.context() == FieldContext::ClosedSumRecordPayload
            && (!field.doc().is_empty() || field.modifiers().visibility != Visibility::Inherited)
        {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "Scala enum-case fields require undocumented inherited visibility"
                        .to_string(),
                }
                .into(),
            );
        }
        let invalid_name = match field.name() {
            "_" => Some("Scala reserves the single underscore identifier"),
            name => getter_conflict(name, owner),
        };
        if let Some(reason) = invalid_name {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: reason.to_string(),
                }
                .into(),
            );
        }
        if !matches!(
            field.modifiers().visibility,
            Visibility::Inherited
                | Visibility::Public
                | Visibility::Private
                | Visibility::Protected
        ) {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "Scala fields do not support crate- or superclass-scoped visibility"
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
        if field.field_type().is_empty() && field.initializer().is_none() {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "a Scala field requires a type annotation or initializer".to_string(),
                }
                .into(),
            );
        }
    }
}

pub(crate) fn lower(
    lang: &Scala,
    fields: ValidatedFields<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    if fields.context() == FieldContext::ClosedSumRecordPayload {
        for (index, field) in fields.fields().iter().enumerate() {
            if index > 0 {
                block.add(", ", ());
            }
            emit_name_and_type(
                &mut block,
                lang.escape_parameter_name(field.name(), index == 0),
                field.field_type(),
            );
        }
        return block.build();
    }
    for field in fields.fields() {
        emit_doc(&mut block, lang, field);
        emit_annotations(&mut block, field, "@", "")?;
        block.add(
            "%L",
            lang.render_visibility(field.modifiers().visibility, DeclarationContext::Member),
        );
        block.add(
            if field.modifiers().is_readonly {
                "val "
            } else {
                "var "
            },
            (),
        );
        emit_name_and_type(
            &mut block,
            lang.escape_field_name(field.name()),
            field.field_type(),
        );
        if let Some(initializer) = field.initializer() {
            block.add(" = %L", initializer.clone());
        }
        block.add_line();
    }
    block.build()
}
