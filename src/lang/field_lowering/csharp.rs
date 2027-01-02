//! C#-owned field grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::{FieldLoweringError, SigilStitchError};
use crate::lang::capability::{FieldCapability, FieldCapabilityProfile, FieldContext};
use crate::lang::csharp::{CSharp, identifier_key};
use crate::lang::csharp_layout::{self, EqualsInlineBreak};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::field_spec::{FieldSequenceIntent, ValidatedFields};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};

use super::{collect_invalid_identifiers, collect_name_collisions_by, emit_annotations, emit_doc};

const CAPABILITIES: &[FieldCapability] = &[
    FieldCapability::ExplicitType,
    FieldCapability::Initializer,
    FieldCapability::Attributes,
    FieldCapability::StaticField,
    FieldCapability::ReadOnly,
];
const REQUIRED: &[FieldCapability] = &[FieldCapability::ExplicitType];

pub(crate) const PROFILES: &[FieldCapabilityProfile] = &[
    FieldCapabilityProfile::new(
        FieldContext::Direct(DeclarationContext::Member),
        CAPABILITIES,
    )
    .with_required_capabilities(REQUIRED),
    FieldCapabilityProfile::new(FieldContext::TypeMember(TypeKind::Class), CAPABILITIES)
        .with_required_capabilities(REQUIRED),
    FieldCapabilityProfile::new(FieldContext::TypeMember(TypeKind::Struct), CAPABILITIES)
        .with_required_capabilities(REQUIRED),
];

fn is_valid_identifier(name: &str) -> bool {
    use unicode_general_category::{GeneralCategory, get_general_category};

    fn is_start(ch: char) -> bool {
        use GeneralCategory::*;
        matches!(
            get_general_category(ch),
            UppercaseLetter
                | LowercaseLetter
                | TitlecaseLetter
                | ModifierLetter
                | OtherLetter
                | LetterNumber
        )
    }

    fn is_continue(ch: char) -> bool {
        use GeneralCategory::*;
        is_start(ch)
            || matches!(
                get_general_category(ch),
                NonspacingMark | SpacingMark | DecimalNumber | ConnectorPunctuation | Format
            )
    }

    // Roslyn classifies individual UTF-16 code units in source identifiers.
    // Neither half of a surrogate pair can be an identifier character.
    if name.chars().any(|ch| ch.len_utf16() != 1) {
        return false;
    }
    let mut chars = name.chars();
    chars.next().is_some_and(|ch| ch == '_' || is_start(ch)) && chars.all(is_continue)
}

pub(crate) fn validate(
    lang: &CSharp,
    fields: FieldSequenceIntent<'_>,
) -> Result<(), SigilStitchError> {
    crate::lang::validation::first_error(|errors| collect_validation_errors(lang, fields, errors))
}

pub(crate) fn collect_validation_errors(
    lang: &CSharp,
    fields: FieldSequenceIntent<'_>,
    errors: &mut Vec<SigilStitchError>,
) {
    collect_invalid_identifiers(lang, fields, is_valid_identifier, errors);
    collect_name_collisions_by(lang, fields, identifier_key, errors);
    let owner = fields.owner_name().map(identifier_key);
    for field in fields.fields() {
        if owner
            .as_ref()
            .is_some_and(|name| *name == identifier_key(field.name()))
        {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "a C# field cannot have the same name as its enclosing type"
                        .to_string(),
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
                    reason: "C# fields do not support superclass-scoped visibility".to_string(),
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

fn visibility(visibility: Visibility) -> &'static str {
    match visibility {
        Visibility::Inherited => "",
        Visibility::Public => "public ",
        Visibility::Private => "private ",
        Visibility::Protected => "protected ",
        Visibility::PublicCrate => "internal ",
        Visibility::PublicSuper => unreachable!(),
    }
}

pub(crate) fn lower(
    lang: &CSharp,
    fields: ValidatedFields<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    for (index, field) in fields.fields().iter().enumerate() {
        let has_leading_metadata = !field.doc().is_empty()
            || !field.annotation_specs().is_empty()
            || !field.annotations().is_empty();
        if index > 0 && has_leading_metadata {
            block.add_line();
        }
        emit_doc(&mut block, lang, field);
        emit_annotations(&mut block, field, "[", "]")?;
        block.add("%L", visibility(field.modifiers().visibility));
        if field.modifiers().is_static {
            block.add("static ", ());
        }
        if field.modifiers().is_readonly {
            block.add("readonly ", ());
        }
        block.add(
            "%T %L",
            (
                field.field_type().clone(),
                lang.escape_field_name(field.name()),
            ),
        );
        if let Some(initializer) = field.initializer() {
            block.push_nodes(
                csharp_layout::attached_equals_rhs(
                    initializer.clone(),
                    EqualsInlineBreak::AllowFirstLine,
                )
                .nodes,
            );
        }
        block.add(";", ());
        block.add_line();
    }
    block.build()
}
