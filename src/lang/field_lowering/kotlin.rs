//! Kotlin-owned property grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::CodeNode;
use crate::error::{FieldLoweringError, SigilStitchError};
use crate::lang::capability::{FieldCapability, FieldCapabilityProfile, FieldContext};
use crate::lang::kotlin::Kotlin;
use crate::lang::kotlin_layout;
use crate::lang::type_members_validation::kotlin::Accessors;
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
        .is_some_and(|ch| ch == '_' || unicode_ident::is_xid_start(ch))
        && chars.all(unicode_ident::is_xid_continue)
}

pub(crate) fn validate(
    lang: &Kotlin,
    fields: FieldSequenceIntent<'_>,
) -> Result<(), SigilStitchError> {
    crate::lang::validation::first_error(|errors| collect_validation_errors(lang, fields, errors))
}

pub(crate) fn collect_validation_errors(
    lang: &Kotlin,
    fields: FieldSequenceIntent<'_>,
    errors: &mut Vec<SigilStitchError>,
) {
    collect_invalid_identifiers(lang, fields, is_valid_identifier, errors);
    collect_escaped_name_collisions(lang, fields, errors);
    let mut accessors = Accessors::default();
    for field in fields.fields() {
        if fields.fields().len() > 1
            && let Some(reason) = accessors.field(
                field,
                fields.context() == FieldContext::ClosedSumRecordPayload,
            )
        {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason,
                }
                .into(),
            );
        }
        if fields.context() == FieldContext::ClosedSumRecordPayload
            && (!field.doc().is_empty() || field.modifiers().visibility != Visibility::Inherited)
        {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "Kotlin data-case properties require undocumented inherited visibility"
                        .to_string(),
                }
                .into(),
            );
        }
        if fields.context() == FieldContext::TypeMember(TypeKind::Enum)
            && Kotlin::inherited_enum_property(field.name())
        {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "Kotlin enums already inherit this property from Enum".to_string(),
                }
                .into(),
            );
        }
        if field.name() == "_" {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "Kotlin reserves the single underscore identifier".to_string(),
                }
                .into(),
            );
        }
        if field.modifiers().visibility == Visibility::PublicSuper {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "Kotlin properties do not support superclass-scoped visibility"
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
                    reason: "a Kotlin property requires a type annotation or initializer"
                        .to_string(),
                }
                .into(),
            );
        }
    }
}

fn visibility(visibility: Visibility) -> &'static str {
    match visibility {
        Visibility::Inherited | Visibility::Public => "",
        Visibility::Private => "private ",
        Visibility::Protected => "protected ",
        Visibility::PublicCrate => "internal ",
        Visibility::PublicSuper => unreachable!(),
    }
}

pub(crate) fn record_payload_items(lang: &Kotlin, fields: ValidatedFields<'_>) -> Vec<CodeBlock> {
    fields
        .fields()
        .iter()
        .map(|field| {
            kotlin_layout::typed_binding(
                CodeBlock {
                    nodes: vec![CodeNode::Literal(format!(
                        "val {}",
                        lang.escape_field_name(field.name())
                    ))],
                },
                Some(field.field_type().clone()),
                None,
            )
        })
        .collect()
}

pub(crate) fn lower(
    lang: &Kotlin,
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
        let annotations =
            kotlin_layout::collect_annotations(field.annotation_specs(), field.annotations(), "@")?;
        let decl_prefix = format!(
            "{}{}{}",
            visibility(field.modifiers().visibility),
            if field.modifiers().is_readonly {
                "val "
            } else {
                "var "
            },
            lang.escape_field_name(field.name()),
        );
        let ty = (!field.field_type().is_empty()).then(|| field.field_type().clone());
        let decl = kotlin_layout::typed_binding(
            CodeBlock {
                nodes: vec![CodeNode::Literal(decl_prefix)],
            },
            ty,
            field.initializer().cloned(),
        );
        block.push_nodes(kotlin_layout::with_inline_annotations(annotations, decl).nodes);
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
        let lang = Kotlin::new();
        let fields = vec![
            FieldSpec::builder("id", TypeName::primitive("String"))
                .is_readonly()
                .build()
                .unwrap(),
            FieldSpec::builder("score", TypeName::primitive("Int"))
                .is_readonly()
                .build()
                .unwrap(),
        ];
        let intent = FieldSequenceIntent::closed_sum_record_payload(&fields, "Event", "Scored");
        lang.validate_fields(intent).unwrap();
        let validated = ValidatedFields::new(intent);
        let block = lang.lower_fields(validated).unwrap();
        assert_eq!(
            block.render_standalone(&lang, 80).unwrap(),
            "val id: String, val score: Int"
        );
    }
}
