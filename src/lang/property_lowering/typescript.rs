//! TypeScript-owned computed-property grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::code_node::CodeNode;
use crate::error::{PropertyLoweringError, SigilStitchError};
use crate::lang::capability::{PropertyCapability, PropertyCapabilityProfile, PropertyContext};
use crate::lang::field_lowering::ecmascript::{Syntax, has_key, text_key};
use crate::lang::typescript::TypeScript;
use crate::lang::typescript_layout::{self, ParameterList, RestParameterTail, SingleObjectHug};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};
use crate::spec::property_spec::{PropertyIntent, PropertySpec, ValidatedProperty};

const CAPABILITIES: &[PropertyCapability] = &[
    PropertyCapability::ExplicitType,
    PropertyCapability::ReadAccessor,
    PropertyCapability::WriteAccessor,
    PropertyCapability::Attributes,
    PropertyCapability::StaticProperty,
];

pub(crate) const PROFILES: &[PropertyCapabilityProfile] = &[
    PropertyCapabilityProfile::new(
        PropertyContext::Direct(DeclarationContext::Member),
        CAPABILITIES,
    ),
    PropertyCapabilityProfile::new(PropertyContext::TypeMember(TypeKind::Class), CAPABILITIES),
    PropertyCapabilityProfile::new(PropertyContext::TypeMember(TypeKind::Struct), CAPABILITIES),
];

pub(crate) fn validate(
    lang: &TypeScript,
    property: PropertyIntent<'_>,
) -> Result<(), SigilStitchError> {
    crate::lang::validation::first_error(|errors| collect_validation_errors(lang, property, errors))
}

pub(crate) fn collect_validation_errors(
    lang: &TypeScript,
    intent: PropertyIntent<'_>,
    errors: &mut Vec<SigilStitchError>,
) {
    let property = intent.property();
    let invalid = |reason: &str, errors: &mut Vec<SigilStitchError>| {
        errors.push(
            PropertyLoweringError::InvalidProperty {
                language: lang.file_extension().to_string(),
                property_name: property.name().to_string(),
                context: intent.context(),
                reason: reason.to_string(),
            }
            .into(),
        );
    };

    let key = text_key(property.name());
    if !Syntax::TypeScript.is_valid_property_name(property.name()) {
        invalid(
            "property name is not a valid TypeScript property name",
            errors,
        );
    }
    let private_name = property.name().starts_with('#');
    let valid_visibility = if private_name {
        property.modifiers().visibility == Visibility::Inherited
    } else {
        matches!(
            property.modifiers().visibility,
            Visibility::Inherited
                | Visibility::Public
                | Visibility::Private
                | Visibility::Protected
        )
    };
    if !valid_visibility {
        invalid(
            "TypeScript does not support this property visibility in a concrete type",
            errors,
        );
    }
    if has_key(&key, "constructor") {
        invalid("TypeScript accessors cannot be named constructor", errors);
    }
    if property.modifiers().is_static && !private_name && has_key(&key, "prototype") {
        invalid(
            "TypeScript static accessors cannot be named prototype",
            errors,
        );
    }
    if let Some(setter) = property.setter()
        && !is_valid_parameter_name(setter.param_name())
    {
        invalid(
            "setter parameter is not a valid TypeScript binding identifier",
            errors,
        );
    }
}

pub(crate) fn lower(
    lang: &TypeScript,
    intent: ValidatedProperty<'_>,
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    let property = intent.property();
    let mut blocks = Vec::new();
    if let Some(body) = property.getter() {
        let mut block = CodeBlock::builder();
        emit_preamble(&mut block, lang, property)?;
        emit_prefix(&mut block, lang, property);
        block.add("get %L()", lang.escape_field_name(property.name()));
        if !property.property_type().is_empty() {
            block.push_nodes(typescript_layout::type_annotation(property.property_type()).nodes);
        }
        emit_body(&mut block, body);
        blocks.push(block.build()?);
    }
    if let Some(setter) = property.setter() {
        let mut block = CodeBlock::builder();
        if property.getter().is_none() {
            emit_preamble(&mut block, lang, property)?;
        }
        emit_prefix(&mut block, lang, property);
        block.add("set %L", lang.escape_field_name(property.name()));
        let mut param_nodes = vec![CodeNode::Literal(lang.escape_reserved(setter.param_name()))];
        if !property.property_type().is_empty() {
            param_nodes.extend(typescript_layout::type_annotation(property.property_type()).nodes);
        }
        let hug = if typescript_layout::is_non_empty_structural_object(property.property_type()) {
            SingleObjectHug::Enabled
        } else {
            SingleObjectHug::Disabled
        };
        block.push_nodes(
            typescript_layout::parameters(ParameterList {
                items: vec![CodeBlock { nodes: param_nodes }],
                rest: RestParameterTail::None,
                hug,
            })
            .nodes,
        );
        emit_body(&mut block, setter.body());
        blocks.push(block.build()?);
    }
    Ok(blocks)
}

fn is_valid_parameter_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|ch| ch == '_' || ch == '$' || unicode_id_start::is_id_start(ch))
        && chars.all(|ch| {
            ch == '$'
                || ch == '\u{200c}'
                || ch == '\u{200d}'
                || unicode_id_start::is_id_continue(ch)
        })
}

fn emit_prefix(block: &mut CodeBlockBuilder, lang: &TypeScript, property: &PropertySpec) {
    block.add(
        "%L",
        lang.render_visibility(property.modifiers().visibility, DeclarationContext::Member),
    );
    if property.modifiers().is_static {
        block.add("static ", ());
    }
}

fn emit_body(block: &mut CodeBlockBuilder, body: &CodeBlock) {
    block.add(" {", ());
    block.add_line();
    block.add("%>", ());
    block.add_code(body.clone());
    if !body.ends_with_newline_or_block_close() {
        block.add_line();
    }
    block.add("%<}", ());
    block.add_line();
}

fn emit_preamble(
    block: &mut CodeBlockBuilder,
    lang: &TypeScript,
    property: &PropertySpec,
) -> Result<(), SigilStitchError> {
    if !property.doc().is_empty() {
        let lines: Vec<&str> = property.doc().iter().map(String::as_str).collect();
        block.add("%L", lang.render_doc_comment(&lines));
        block.add_line();
    }
    for annotation in property.annotation_specs() {
        block.add_code(annotation.emit_with_syntax("@", "")?);
        block.add_line();
    }
    for annotation in property.annotations() {
        block.add_code(annotation.clone());
        block.add_line();
    }
    Ok(())
}
