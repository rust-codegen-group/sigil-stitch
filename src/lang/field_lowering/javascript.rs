//! JavaScript-owned class-field grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::{FieldLoweringError, SigilStitchError};
use crate::lang::capability::{FieldCapability, FieldCapabilityProfile, FieldContext};
use crate::lang::javascript::JavaScript;
use crate::lang::javascript_layout;
use crate::lang::{CodeLang, RendererLang};
use crate::spec::field_spec::{FieldSequenceIntent, ValidatedFields};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};

use super::ecmascript::{Syntax, collect_key_collisions, has_key, text_key};
use super::{collect_invalid_identifiers, emit_annotations, emit_doc};

const CAPABILITIES: &[FieldCapability] = &[
    FieldCapability::Initializer,
    FieldCapability::Attributes,
    FieldCapability::StaticField,
];

pub(crate) const PROFILES: &[FieldCapabilityProfile] = &[
    FieldCapabilityProfile::new(
        FieldContext::Direct(DeclarationContext::Member),
        CAPABILITIES,
    ),
    FieldCapabilityProfile::new(
        FieldContext::Direct(DeclarationContext::InterfaceMember),
        CAPABILITIES,
    ),
    FieldCapabilityProfile::new(FieldContext::TypeMember(TypeKind::Class), CAPABILITIES),
    FieldCapabilityProfile::new(FieldContext::TypeMember(TypeKind::Struct), CAPABILITIES),
    FieldCapabilityProfile::new(FieldContext::TypeMember(TypeKind::Interface), CAPABILITIES),
    FieldCapabilityProfile::new(FieldContext::TypeMember(TypeKind::Trait), CAPABILITIES),
    FieldCapabilityProfile::new(FieldContext::TypeMember(TypeKind::Enum), CAPABILITIES),
];

pub(crate) fn validate(
    lang: &JavaScript,
    fields: FieldSequenceIntent<'_>,
) -> Result<(), SigilStitchError> {
    crate::lang::validation::first_error(|errors| collect_validation_errors(lang, fields, errors))
}

pub(crate) fn collect_validation_errors(
    lang: &JavaScript,
    fields: FieldSequenceIntent<'_>,
    errors: &mut Vec<SigilStitchError>,
) {
    collect_invalid_identifiers(
        lang,
        fields,
        |name| Syntax::JavaScript.is_valid_property_name(name),
        errors,
    );
    collect_key_collisions(lang, Syntax::JavaScript, fields, errors);
    for field in fields.fields() {
        let private_name = field.name().starts_with('#');
        let visibility_is_valid = match field.modifiers().visibility {
            Visibility::Inherited => true,
            Visibility::Public => !private_name,
            Visibility::Private => private_name,
            Visibility::Protected | Visibility::PublicCrate | Visibility::PublicSuper => false,
        };
        if !visibility_is_valid {
            errors.push(FieldLoweringError::InvalidField {
                language: lang.file_extension().to_string(),
                field_name: field.name().to_string(),
                context: fields.context(),
                reason: "JavaScript class-field visibility is expressed in the field name, such as #private"
                    .to_string(),
            }.into());
        }
        let key = text_key(field.name());
        if has_key(&key, "constructor") {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "JavaScript class fields cannot be named constructor".to_string(),
                }
                .into(),
            );
        }
        if field.modifiers().is_static && !private_name && has_key(&key, "prototype") {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "JavaScript static class fields cannot be named prototype".to_string(),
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
    lang: &JavaScript,
    fields: ValidatedFields<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    for field in fields.fields() {
        emit_doc(&mut block, lang, field);
        emit_annotations(&mut block, field, "@", "")?;
        if field.modifiers().is_static {
            block.add("static ", ());
        }
        block.add("%L", lang.escape_field_name(field.name()));
        if let Some(initializer) = field.initializer() {
            block.push_nodes(javascript_layout::field_initializer(initializer.clone()).nodes);
        }
        let statement_end = lang.render_statement_end()?;
        if !statement_end.is_empty() {
            block.add("%L", statement_end);
        }
        block.add_line();
    }
    block.build()
}
