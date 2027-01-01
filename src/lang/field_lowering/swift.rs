//! Swift-owned stored-property grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::{FieldLoweringError, SigilStitchError};
use crate::lang::capability::{FieldCapability, FieldCapabilityProfile, FieldContext};
use crate::lang::swift::Swift;
use crate::lang::swift_layout;
use crate::lang::{CodeLang, RendererLang};
use crate::spec::field_spec::{FieldSequenceIntent, ValidatedFields};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};

use super::{
    collect_escaped_name_collisions, collect_invalid_identifiers, collect_name_collisions_by,
    emit_annotations, emit_doc,
};

const CAPABILITIES: &[FieldCapability] = &[
    FieldCapability::ExplicitType,
    FieldCapability::Initializer,
    FieldCapability::Attributes,
    FieldCapability::StaticField,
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
];

pub(crate) fn is_valid_identifier(name: &str) -> bool {
    fn is_head(ch: char) -> bool {
        matches!(
            ch,
            'A'..='Z'
                | 'a'..='z'
                | '_'
                | '\u{00a8}'
                | '\u{00aa}'
                | '\u{00ad}'
                | '\u{00af}'
                | '\u{00b2}'..='\u{00b5}'
                | '\u{00b7}'..='\u{00ba}'
                | '\u{00bc}'..='\u{00be}'
                | '\u{00c0}'..='\u{00d6}'
                | '\u{00d8}'..='\u{00f6}'
                | '\u{00f8}'..='\u{00ff}'
                | '\u{0100}'..='\u{02ff}'
                | '\u{0370}'..='\u{167f}'
                | '\u{1681}'..='\u{180d}'
                | '\u{180f}'..='\u{1dbf}'
                | '\u{1e00}'..='\u{1fff}'
                | '\u{200b}'..='\u{200d}'
                | '\u{202a}'..='\u{202e}'
                | '\u{203f}'..='\u{2040}'
                | '\u{2054}'
                | '\u{2060}'..='\u{206f}'
                | '\u{2070}'..='\u{218f}'
                | '\u{2460}'..='\u{24ff}'
                | '\u{2776}'..='\u{2793}'
                | '\u{2c00}'..='\u{2dff}'
                | '\u{2e80}'..='\u{2fff}'
                | '\u{3004}'..='\u{3007}'
                | '\u{3021}'..='\u{302f}'
                | '\u{3031}'..='\u{303f}'
                | '\u{3040}'..='\u{d7ff}'
                | '\u{f900}'..='\u{fd3d}'
                | '\u{fd40}'..='\u{fdcf}'
                | '\u{fdf0}'..='\u{fe1f}'
                | '\u{fe30}'..='\u{fe44}'
                | '\u{fe47}'..='\u{fffd}'
                | '\u{10000}'..='\u{efffd}'
        )
    }

    fn is_continue(ch: char) -> bool {
        is_head(ch)
            || matches!(
                ch,
                '0'..='9'
                    | '\u{0300}'..='\u{036f}'
                    | '\u{1dc0}'..='\u{1dff}'
                    | '\u{20d0}'..='\u{20ff}'
                    | '\u{fe20}'..='\u{fe2f}'
            )
    }

    let mut chars = name.chars();
    chars.next().is_some_and(is_head) && chars.all(is_continue)
}

pub(crate) fn validate(
    lang: &Swift,
    fields: FieldSequenceIntent<'_>,
) -> Result<(), SigilStitchError> {
    crate::lang::validation::first_error(|errors| collect_validation_errors(lang, fields, errors))
}

pub(crate) fn collect_validation_errors(
    lang: &Swift,
    fields: FieldSequenceIntent<'_>,
    errors: &mut Vec<SigilStitchError>,
) {
    collect_invalid_identifiers(lang, fields, is_valid_identifier, errors);
    let case_labels = fields.context() == FieldContext::ClosedSumRecordPayload;
    if case_labels {
        collect_name_collisions_by(lang, fields, |name| lang.escape_reserved(name), errors);
    } else {
        collect_escaped_name_collisions(lang, fields, errors);
    }
    for field in fields.fields() {
        if case_labels
            && (!field.doc().is_empty() || field.modifiers().visibility != Visibility::Inherited)
        {
            errors.push(FieldLoweringError::InvalidField {
                language: lang.file_extension().to_string(),
                field_name: field.name().to_string(),
                context: fields.context(),
                reason: "Swift enum-case record payloads require undocumented inherited-visibility labels"
                    .to_string(),
            }.into());
        }
        if field.name() == "_" {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "Swift field declarations must bind a named property".to_string(),
                }
                .into(),
            );
        }
        if !matches!(
            field.modifiers().visibility,
            Visibility::Inherited
                | Visibility::Public
                | Visibility::Private
                | Visibility::PublicCrate
        ) {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "Swift stored properties do not support this visibility".to_string(),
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
                    reason: "a Swift stored property requires a type annotation or initializer"
                        .to_string(),
                }
                .into(),
            );
        }
        if field.modifiers().is_static
            && field.initializer().is_none()
            && (field.modifiers().is_readonly
                || !matches!(field.field_type(), crate::type_name::TypeName::Optional(_)))
        {
            errors.push(FieldLoweringError::InvalidField {
                language: lang.file_extension().to_string(),
                field_name: field.name().to_string(),
                context: fields.context(),
                reason: "a Swift stored type property without an initializer must be a mutable optional value"
                    .to_string(),
            }.into());
        }
    }
}

pub(crate) fn lower(
    lang: &Swift,
    fields: ValidatedFields<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    if fields.context() == FieldContext::ClosedSumRecordPayload {
        let items = fields
            .fields()
            .iter()
            .map(|field| {
                swift_layout::field_declaration(
                    &lang.escape_reserved(field.name()),
                    Some(field.field_type().clone()),
                    None,
                )
            })
            .collect();
        return Ok(swift_layout::case_payload_list(items));
    }
    let mut block = CodeBlock::builder();
    for field in fields.fields() {
        emit_doc(&mut block, lang, field);
        emit_annotations(&mut block, field, "@", "")?;
        block.add(
            "%L",
            lang.render_visibility(field.modifiers().visibility, DeclarationContext::Member),
        );
        if field.modifiers().is_static {
            block.add("static ", ());
        }
        block.add(
            if field.modifiers().is_readonly {
                "let "
            } else {
                "var "
            },
            (),
        );
        let field_type = (!field.field_type().is_empty()).then(|| field.field_type().clone());
        let initializer = field.initializer().cloned();
        block.push_nodes(
            swift_layout::field_declaration(
                &lang.escape_field_name(field.name()),
                field_type,
                initializer,
            )
            .nodes,
        );
        block.add_line();
    }
    block.build()
}
