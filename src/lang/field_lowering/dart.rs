//! Dart-owned field grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::{FieldLoweringError, SigilStitchError};
use crate::lang::capability::{FieldCapability, FieldCapabilityProfile, FieldContext};
use crate::lang::closed_sum_lowering::dart::case_class_name;
use crate::lang::dart::Dart;
use crate::lang::type_lowering::dart::is_identifier;
use crate::lang::{CodeLang, RendererLang};
use crate::spec::field_spec::{FieldSequenceIntent, ValidatedFields};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};
use crate::type_name::TypeName;

use super::{
    collect_escaped_name_collisions, collect_invalid_identifiers, emit_annotations, emit_doc,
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

fn has_implicit_null_initializer(field_type: &TypeName) -> bool {
    match field_type {
        TypeName::Optional(_) => true,
        TypeName::Primitive(name) | TypeName::Raw(name) => name.is_empty() || name == "dynamic",
        _ => false,
    }
}

// The member scope includes its own type annotation. Restrict this check to
// plain type names: no import resolution or parsing of raw type expressions.
fn primitive_name(ty: &TypeName) -> Option<&str> {
    match ty {
        TypeName::Primitive(name) => Some(name),
        TypeName::Optional(inner) => primitive_name(inner),
        _ => None,
    }
}

pub(crate) fn validate(
    lang: &Dart,
    fields: FieldSequenceIntent<'_>,
) -> Result<(), SigilStitchError> {
    crate::lang::validation::first_error(|errors| collect_validation_errors(lang, fields, errors))
}

pub(crate) fn collect_validation_errors(
    lang: &Dart,
    fields: FieldSequenceIntent<'_>,
    errors: &mut Vec<SigilStitchError>,
) {
    collect_invalid_identifiers(lang, fields, is_identifier, errors);
    collect_escaped_name_collisions(lang, fields, errors);
    let case_owner = fields
        .owner_name()
        .zip(fields.variant_name())
        .map(|(root, case)| case_class_name(root, case));
    let owner = case_owner.as_deref().or(fields.owner_name());
    let type_names: std::collections::HashSet<_> = fields
        .fields()
        .iter()
        .filter_map(|field| primitive_name(field.field_type()))
        .collect();
    for field in fields.fields() {
        let name = lang.escape_field_name(field.name());
        let conflict = match name.as_str() {
            name if owner == Some(name) => {
                Some("a Dart field cannot have the same name as its enclosing class")
            }
            "toString" | "noSuchMethod" => Some("a Dart field cannot override an Object method"),
            "hashCode" | "runtimeType" if field.modifiers().is_static => {
                Some("a Dart static field cannot hide an Object getter")
            }
            name if type_names.contains(name) => {
                Some("a Dart field cannot hide a type used in a field declaration")
            }
            _ => None,
        };
        if let Some(reason) = conflict {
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
        if fields.context() == FieldContext::ClosedSumRecordPayload
            && (!field.doc().is_empty() || field.modifiers().visibility != Visibility::Inherited)
        {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "Dart closed-sum case fields require undocumented inherited visibility"
                        .to_string(),
                }
                .into(),
            );
        }
        let private = field.name().starts_with('_');
        let valid = match field.modifiers().visibility {
            Visibility::Inherited => true,
            Visibility::Public => !private,
            Visibility::Private => private,
            Visibility::Protected | Visibility::PublicCrate | Visibility::PublicSuper => false,
        };
        if !valid {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "Dart field privacy is determined by a leading underscore".to_string(),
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
        if field.modifiers().is_static
            && field.initializer().is_none()
            && (field.modifiers().is_readonly || !has_implicit_null_initializer(field.field_type()))
        {
            errors.push(FieldLoweringError::InvalidField {
                language: lang.file_extension().to_string(),
                field_name: field.name().to_string(),
                context: fields.context(),
                reason: "a Dart static field without an initializer must be mutable and nullable, dynamic, or untyped when late fields cannot be expressed".to_string(),
            }.into());
        }
    }
}

pub(crate) fn lower(
    lang: &Dart,
    fields: ValidatedFields<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    if fields.context() == FieldContext::ClosedSumRecordPayload {
        for field in fields.fields() {
            block.add(
                "final %T %L;",
                (
                    field.field_type().clone(),
                    lang.escape_field_name(field.name()),
                ),
            );
            block.add_line();
        }
        return block.build();
    }
    for field in fields.fields() {
        emit_doc(&mut block, lang, field);
        emit_annotations(&mut block, field, "@", "")?;
        if field.modifiers().is_static {
            block.add("static ", ());
        }
        if field.modifiers().is_readonly {
            block.add("final ", ());
        } else if field.field_type().is_empty() {
            block.add("var ", ());
        }
        if !field.field_type().is_empty() {
            block.add("%T ", field.field_type().clone());
        }
        block.add("%L", lang.escape_field_name(field.name()));
        if let Some(initializer) = field.initializer() {
            block.add(" = %L", initializer.clone());
        }
        block.add(";", ());
        block.add_line();
    }
    block.build()
}
