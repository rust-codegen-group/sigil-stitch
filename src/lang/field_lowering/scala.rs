//! Scala-owned field grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::{FieldLoweringError, SigilStitchError};
use crate::lang::capability::{FieldCapability, FieldCapabilityProfile, FieldContext};
use crate::lang::scala::{Scala, getter_conflict};
use crate::lang::scala_layout;
use crate::lang::{CodeLang, RendererLang};
use crate::spec::field_spec::{FieldSequenceIntent, ValidatedFields};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};

use super::{collect_escaped_name_collisions, collect_invalid_identifiers, emit_doc};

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

pub(crate) fn record_payload_items(lang: &Scala, fields: ValidatedFields<'_>) -> Vec<CodeBlock> {
    fields
        .fields()
        .iter()
        .enumerate()
        .map(|(index, field)| {
            scala_layout::typed_name(
                lang.escape_parameter_name(field.name(), index == 0),
                field.field_type(),
            )
        })
        .collect()
}

pub(crate) fn lower(
    lang: &Scala,
    fields: ValidatedFields<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    if fields.context() == FieldContext::ClosedSumRecordPayload {
        for (index, item) in record_payload_items(lang, fields).into_iter().enumerate() {
            if index > 0 {
                block.add(", ", ());
            }
            block.push_nodes(item.nodes);
        }
        return block.build();
    }
    for field in fields.fields() {
        emit_doc(&mut block, lang, field);
        scala_layout::emit_annotations(&mut block, field.annotation_specs());
        for annotation in field.annotations() {
            block.add_code(annotation.clone());
            block.add_line();
        }
        let prefix = format!(
            "{}{}",
            lang.render_visibility(field.modifiers().visibility, DeclarationContext::Member),
            if field.modifiers().is_readonly {
                "val "
            } else {
                "var "
            }
        );
        let decl = scala_layout::field_declaration(
            prefix,
            lang.escape_field_name(field.name()),
            field.field_type(),
            field.initializer().cloned(),
            lang.indent_unit(),
        );
        block.push_nodes(decl.nodes);
        block.add_line();
    }
    block.build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::CodeLang;
    use crate::spec::field_spec::{FieldSequenceIntent, FieldSpec};
    use crate::type_name::TypeName;

    #[test]
    fn lower_closed_sum_record_payload_joins_items_inline() {
        let lang = Scala::new();
        let fields = vec![
            FieldSpec::of("using", TypeName::primitive("String")),
            FieldSpec::of("count_", TypeName::primitive("Int")),
        ];
        let intent = FieldSequenceIntent::closed_sum_record_payload(&fields, "Event", "Scored");
        lang.validate_fields(intent).unwrap();
        let validated = ValidatedFields::new(intent);
        let block = lang.lower_fields(validated).unwrap();
        assert_eq!(
            block.render_standalone(&lang, 80).unwrap(),
            "`using`: String, count_ : Int"
        );
    }
}
