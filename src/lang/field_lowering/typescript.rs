//! TypeScript-owned field grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::{FieldLoweringError, SigilStitchError};
use crate::lang::capability::{FieldCapability, FieldCapabilityProfile, FieldContext};
use crate::lang::typescript::TypeScript;
use crate::lang::typescript_layout;
use crate::lang::{CodeLang, RendererLang};
use crate::spec::field_spec::{FieldSequenceIntent, ValidatedFields};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};

use super::ecmascript::{Syntax, collect_key_collisions, has_key, text_key};
use super::{collect_invalid_identifiers, emit_annotations, emit_doc};

const CONCRETE_CAPABILITIES: &[FieldCapability] = &[
    FieldCapability::ExplicitType,
    FieldCapability::Initializer,
    FieldCapability::Attributes,
    FieldCapability::StaticField,
    FieldCapability::ReadOnly,
    FieldCapability::OptionalPresence,
];
const CONTRACT_CAPABILITIES: &[FieldCapability] = &[
    FieldCapability::ExplicitType,
    FieldCapability::ReadOnly,
    FieldCapability::OptionalPresence,
];
const REQUIRED: &[FieldCapability] = &[FieldCapability::ExplicitType];

pub(crate) const PROFILES: &[FieldCapabilityProfile] = &[
    FieldCapabilityProfile::new(
        FieldContext::Direct(DeclarationContext::Member),
        CONCRETE_CAPABILITIES,
    ),
    FieldCapabilityProfile::new(
        FieldContext::Direct(DeclarationContext::InterfaceMember),
        CONTRACT_CAPABILITIES,
    )
    .with_required_capabilities(REQUIRED),
    FieldCapabilityProfile::new(
        FieldContext::TypeMember(TypeKind::Class),
        CONCRETE_CAPABILITIES,
    ),
    FieldCapabilityProfile::new(
        FieldContext::TypeMember(TypeKind::Struct),
        CONCRETE_CAPABILITIES,
    ),
    FieldCapabilityProfile::new(
        FieldContext::TypeMember(TypeKind::Interface),
        CONTRACT_CAPABILITIES,
    )
    .with_required_capabilities(REQUIRED),
    FieldCapabilityProfile::new(
        FieldContext::TypeMember(TypeKind::Trait),
        CONTRACT_CAPABILITIES,
    )
    .with_required_capabilities(REQUIRED),
];

pub(crate) fn validate(
    lang: &TypeScript,
    fields: FieldSequenceIntent<'_>,
) -> Result<(), SigilStitchError> {
    crate::lang::validation::first_error(|errors| collect_validation_errors(lang, fields, errors))
}

pub(crate) fn collect_validation_errors(
    lang: &TypeScript,
    fields: FieldSequenceIntent<'_>,
    errors: &mut Vec<SigilStitchError>,
) {
    collect_invalid_identifiers(
        lang,
        fields,
        |name| Syntax::TypeScript.is_valid_property_name(name),
        errors,
    );
    collect_key_collisions(lang, Syntax::TypeScript, fields, errors);
    let contract = matches!(
        fields.context(),
        FieldContext::Direct(DeclarationContext::InterfaceMember)
            | FieldContext::TypeMember(TypeKind::Interface | TypeKind::Trait)
    );
    for field in fields.fields() {
        let private_name = field.name().starts_with('#');
        let visibility_is_valid = if private_name {
            !contract && field.modifiers().visibility == Visibility::Inherited
        } else if contract {
            field.modifiers().visibility == Visibility::Inherited
        } else {
            matches!(
                field.modifiers().visibility,
                Visibility::Inherited
                    | Visibility::Public
                    | Visibility::Private
                    | Visibility::Protected
            )
        };
        if !visibility_is_valid {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason:
                        "TypeScript does not support this field visibility in the selected context"
                            .to_string(),
                }
                .into(),
            );
        }
        let key = text_key(field.name());
        if !contract && has_key(&key, "constructor") {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "TypeScript class fields cannot be named constructor".to_string(),
                }
                .into(),
            );
        }
        if !contract && field.modifiers().is_static && !private_name && has_key(&key, "prototype") {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "TypeScript static class fields cannot be named prototype".to_string(),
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
    lang: &TypeScript,
    fields: ValidatedFields<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    let declaration_context = match fields.context() {
        FieldContext::Direct(context) => context,
        FieldContext::TypeMember(TypeKind::Interface | TypeKind::Trait) => {
            DeclarationContext::InterfaceMember
        }
        FieldContext::TypeMember(_) | FieldContext::VariantRecordPayload(_) => {
            DeclarationContext::Member
        }
        FieldContext::ClosedSumRecordPayload => {
            return Err(FieldLoweringError::UnsupportedFieldContext {
                language: lang.file_extension().to_string(),
                context: fields.context(),
                owner_name: fields.owner_name().map(str::to_string),
            }
            .into());
        }
    };
    for field in fields.fields() {
        emit_doc(&mut block, lang, field);
        emit_annotations(&mut block, field, "@", "")?;
        block.add(
            "%L",
            lang.render_visibility(field.modifiers().visibility, declaration_context),
        );
        if field.modifiers().is_static {
            block.add("static ", ());
        }
        if field.modifiers().is_readonly {
            block.add("readonly ", ());
        }
        block.add("%L", lang.escape_field_name(field.name()));
        if field.is_optional() {
            block.add("?", ());
        }
        if !field.field_type().is_empty() {
            block.push_nodes(typescript_layout::type_annotation(field.field_type()).nodes);
        }
        if let Some(initializer) = field.initializer() {
            block.push_nodes(typescript_layout::field_initializer(initializer.clone()).nodes);
        }
        let statement_end = lang.render_statement_end()?;
        if !statement_end.is_empty() {
            block.add("%L", statement_end);
        }
        block.add_line();
    }
    block.build()
}
