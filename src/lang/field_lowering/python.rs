//! Python-owned class-field grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::code_node::{CodeNode, LayoutBreakMode, LayoutRecipe, SuffixWidthMode};
use crate::error::{FieldLoweringError, SigilStitchError};
use crate::lang::capability::{FieldCapability, FieldCapabilityProfile, FieldContext};
use crate::lang::python::Python;
use crate::lang::{CodeLang, RendererLang};
use crate::spec::field_spec::{FieldSequenceIntent, ValidatedFields};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};
use unicode_normalization::UnicodeNormalization;

use super::{collect_invalid_identifiers, collect_name_collisions_by, emit_doc};

const CAPABILITIES: &[FieldCapability] =
    &[FieldCapability::ExplicitType, FieldCapability::Initializer];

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
];

fn is_valid_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|ch| ch == '_' || unicode_ident::is_xid_start(ch))
        && chars.all(unicode_ident::is_xid_continue)
}

fn collision_identifier(lang: &Python, name: &str, owner: &str) -> String {
    let key: String = lang.escape_field_name(name).nfkc().collect();
    // Python mangles private names only inside a class, after NFKC.
    if !owner.is_empty() && key.starts_with("__") && !key.ends_with("__") {
        format!("_{owner}{key}")
    } else {
        key
    }
}

pub(crate) fn validate(
    lang: &Python,
    fields: FieldSequenceIntent<'_>,
) -> Result<(), SigilStitchError> {
    crate::lang::validation::first_error(|errors| collect_validation_errors(lang, fields, errors))
}

pub(crate) fn collect_validation_errors(
    lang: &Python,
    fields: FieldSequenceIntent<'_>,
    errors: &mut Vec<SigilStitchError>,
) {
    collect_invalid_identifiers(lang, fields, is_valid_identifier, errors);
    let owner: String = fields
        .owner_name()
        .unwrap_or_default()
        .nfkc()
        .skip_while(|&c| c == '_')
        .collect();
    collect_name_collisions_by(
        lang,
        fields,
        |name| collision_identifier(lang, name, &owner),
        errors,
    );
    for field in fields.fields() {
        // Python permits reads of __debug__ but forbids binding its normalized name.
        if field.name().nfkc().eq("__debug__".chars()) {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "Python forbids assignment to __debug__".to_string(),
                }
                .into(),
            );
        }
        let private = field.name().starts_with('_');
        let visibility_is_valid = match field.modifiers().visibility {
            Visibility::Inherited => true,
            Visibility::Public => !private,
            Visibility::Private | Visibility::Protected => private,
            Visibility::PublicCrate | Visibility::PublicSuper => false,
        };
        if !visibility_is_valid {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "Python field visibility is expressed by identifier naming conventions"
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
                    reason: "a Python class field requires a type annotation or initializer"
                        .to_string(),
                }
                .into(),
            );
        }
    }
}

pub(crate) fn lower(
    lang: &Python,
    fields: ValidatedFields<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    for field in fields.fields() {
        emit_doc(&mut block, lang, field);
        block.add("%L", lang.escape_field_name(field.name()));
        if !field.field_type().is_empty() {
            block.add(": %T", field.field_type().clone());
        }
        if let Some(initializer) = field.initializer() {
            add_initializer(&mut block, initializer);
        }
        block.add_line();
    }
    block.build()
}

fn add_initializer(block: &mut CodeBlockBuilder, initializer: &CodeBlock) {
    if initializer.contains_opaque_multiline() {
        block.add(" = %L", initializer.clone().for_inline_composition());
        return;
    }

    let mut value = initializer.clone().for_inline_composition();
    let pragma = take_inline_pragma(&mut value);
    block.add_code(crate::lang::layout::prefer_inner_choice(
        crate::lang::layout::LayoutDelimiters::asymmetric(" = ", "", " = (", ")"),
        crate::lang::layout::ChoiceSuffixBreak::NewLine,
        None,
        LayoutBreakMode::Space,
        value.nodes,
    ));
    if let Some(comment) = pragma {
        block.add_code(crate::lang::layout::line_suffix(
            SuffixWidthMode::FromCommentLayout,
            crate::code_node::SuffixBreakPolicy::KeepParent,
            vec![
                CodeNode::Literal("  ".to_owned()),
                CodeNode::Comment(comment),
            ],
        ));
    }
}

fn take_inline_pragma(initializer: &mut CodeBlock) -> Option<String> {
    take_inline_pragma_nodes(&mut initializer.nodes)
}

fn take_inline_pragma_nodes(nodes: &mut Vec<CodeNode>) -> Option<String> {
    let mut comment_index = nodes.len();
    if matches!(nodes.last(), Some(CodeNode::Newline)) {
        comment_index -= 1;
    }
    let comment_index = comment_index.checked_sub(1)?;
    match nodes.get_mut(comment_index)? {
        CodeNode::Comment(comment) if crate::lang::python::is_pragma_comment(comment) => {
            let comment = comment.clone();
            nodes.truncate(comment_index);
            trim_trailing_horizontal_ws(nodes);
            Some(comment)
        }
        CodeNode::Layout(layout) if matches!(layout.recipe(), LayoutRecipe::LineSuffix(_)) => {
            let comment = extract_pragma_from_suffix(layout.nodes())?;
            nodes.truncate(comment_index);
            trim_trailing_horizontal_ws(nodes);
            Some(comment)
        }
        CodeNode::Nested(nested) => {
            let comment = take_inline_pragma_nodes(&mut nested.nodes)?;
            if nested.nodes.is_empty() {
                nodes.truncate(comment_index);
                trim_trailing_horizontal_ws(nodes);
            }
            Some(comment)
        }
        _ => None,
    }
}

fn extract_pragma_from_suffix(nodes: &[CodeNode]) -> Option<String> {
    let mut found = None;
    for node in nodes {
        match node {
            CodeNode::Literal(text) if text.trim_matches([' ', '\t']).is_empty() => {}
            CodeNode::Comment(comment)
                if found.is_none() && crate::lang::python::is_pragma_comment(comment) =>
            {
                found = Some(comment.clone());
            }
            _ => return None,
        }
    }
    found
}

fn trim_trailing_horizontal_ws(nodes: &mut [CodeNode]) {
    if let Some(CodeNode::Literal(text)) = nodes.last_mut() {
        text.truncate(text.trim_end_matches([' ', '\t']).len());
    }
}
