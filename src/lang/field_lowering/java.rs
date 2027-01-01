//! Java-owned field grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::CodeNode;
use crate::error::{FieldLoweringError, SigilStitchError};
use crate::lang::capability::{FieldCapability, FieldCapabilityProfile, FieldContext};
use crate::lang::java::Java;
use crate::lang::java_layout;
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
pub(crate) const REQUIRED: &[FieldCapability] = &[FieldCapability::ExplicitType];
pub(crate) const PAYLOAD_CAPABILITIES: &[FieldCapability] =
    &[FieldCapability::ExplicitType, FieldCapability::ReadOnly];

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
    FieldCapabilityProfile::new(FieldContext::TypeMember(TypeKind::Enum), CAPABILITIES)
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
                | CurrencySymbol
                | ConnectorPunctuation
        )
    }

    fn is_continue(ch: char) -> bool {
        use GeneralCategory::*;
        is_start(ch)
            || matches!(
                get_general_category(ch),
                NonspacingMark | SpacingMark | DecimalNumber | Format
            )
    }

    let mut chars = name.chars();
    chars.next().is_some_and(|ch| ch == '$' || is_start(ch))
        && chars.all(|ch| ch == '$' || is_continue(ch))
}

fn identifier_key(lang: &Java, name: &str) -> String {
    use unicode_general_category::{GeneralCategory, get_general_category};

    // JLS §3.8 ignores format characters when comparing identifiers. The
    // other ignorable characters (ISO controls) already fail the grammar.
    let mut key = lang.escape_field_name(name);
    key.retain(|c| get_general_category(c) != GeneralCategory::Format);
    key
}

pub(crate) fn validate(
    lang: &Java,
    fields: FieldSequenceIntent<'_>,
) -> Result<(), SigilStitchError> {
    crate::lang::validation::first_error(|errors| collect_validation_errors(lang, fields, errors))
}

pub(crate) fn collect_validation_errors(
    lang: &Java,
    fields: FieldSequenceIntent<'_>,
    errors: &mut Vec<SigilStitchError>,
) {
    collect_invalid_identifiers(lang, fields, is_valid_identifier, errors);
    collect_name_collisions_by(lang, fields, |name| identifier_key(lang, name), errors);
    for field in fields.fields() {
        let key = identifier_key(lang, field.name());
        // Raw keywords have already been suffixed. A keyword exposed only
        // after stripping format characters would still reach javac bare.
        if !matches!(key.as_str(), "var" | "yield") && lang.reserved_words().contains(&key.as_str())
        {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: format!(
                        "Java ignores format characters and treats this name as {key:?}"
                    ),
                }
                .into(),
            );
        }
        if fields.context() == FieldContext::ClosedSumRecordPayload
            && matches!(
                key.as_str(),
                "clone"
                    | "finalize"
                    | "getClass"
                    | "hashCode"
                    | "notify"
                    | "notifyAll"
                    | "toString"
                    | "wait"
            )
        {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "Java forbids this record component name".to_string(),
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
                    reason: "Java record-case components require undocumented inherited visibility"
                        .to_string(),
                }
                .into(),
            );
        }
        if key == "_" {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "Java reserves the single underscore identifier".to_string(),
                }
                .into(),
            );
        }
        if matches!(
            field.modifiers().visibility,
            Visibility::PublicCrate | Visibility::PublicSuper
        ) {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "Java fields do not support crate- or superclass-scoped visibility"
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
    lang: &Java,
    fields: ValidatedFields<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    if fields.context() == FieldContext::ClosedSumRecordPayload {
        let components: Vec<CodeBlock> = fields
            .fields()
            .iter()
            .map(|field| {
                java_layout::type_and_name(
                    CodeBlock {
                        nodes: vec![CodeNode::TypeRef(field.field_type().clone())],
                    },
                    &lang.escape_field_name(field.name()),
                )
            })
            .collect();
        return Ok(java_layout::record_components(components));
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
        if field.modifiers().is_readonly {
            block.add("final ", ());
        }
        block.push_nodes(
            java_layout::field_declaration(
                field.field_type().clone(),
                &lang.escape_field_name(field.name()),
                field.initializer().cloned(),
            )
            .nodes,
        );
        block.add(";", ());
        block.add_line();
    }
    block.build()
}
