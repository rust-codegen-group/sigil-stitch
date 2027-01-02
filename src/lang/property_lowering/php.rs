//! PHP-owned accessor-method property grammar.

#![deny(deprecated)]

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::error::{PropertyLoweringError, SigilStitchError};
use crate::lang::capability::{PropertyCapability, PropertyCapabilityProfile, PropertyContext};
use crate::lang::field_lowering::php::is_valid_identifier;
use crate::lang::php::Php;
use crate::lang::php_layout::{
    self, FunctionBodyShape, FunctionSignatureParts, ParameterListBreak,
};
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
    PropertyCapabilityProfile::new(PropertyContext::TypeMember(TypeKind::Trait), CAPABILITIES),
];

pub(crate) fn validate(lang: &Php, property: PropertyIntent<'_>) -> Result<(), SigilStitchError> {
    crate::lang::validation::first_error(|errors| collect_validation_errors(lang, property, errors))
}

pub(crate) fn collect_validation_errors(
    lang: &Php,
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
    if !is_valid_identifier(property.name()) {
        invalid("property name is not a valid PHP identifier", errors);
    }
    if let Some(setter) = property.setter()
        && !is_valid_identifier(setter.param_name())
    {
        invalid("setter parameter is not a valid PHP identifier", errors);
    }
    if matches!(
        property.modifiers().visibility,
        Visibility::PublicCrate | Visibility::PublicSuper
    ) {
        invalid(
            "PHP accessors do not support crate- or superclass-scoped visibility",
            errors,
        );
    }
}

pub(crate) fn lower(
    lang: &Php,
    intent: ValidatedProperty<'_>,
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    let property = intent.property();
    let mut blocks = Vec::new();
    if let Some(body) = property.getter() {
        let mut block = CodeBlock::builder();
        emit_preamble(&mut block, lang, property);
        let getter_name = accessor_name("get", property.name());
        let return_type =
            (!property.property_type().is_empty()).then(|| property.property_type().clone());
        let signature = php_layout::function_signature(FunctionSignatureParts {
            prefix: format!("{}function ", accessor_prefix(property)),
            name: &getter_name,
            params: Vec::new(),
            suffixes: &[],
            return_type,
            param_break: ParameterListBreak::Automatic,
            body: FunctionBodyShape::NonEmptyBody,
        });
        block.push_nodes(signature.nodes);
        block.add_line();
        emit_non_empty_body(&mut block, body);
        blocks.push(block.build()?);
    }
    if let Some(setter) = property.setter() {
        let mut block = CodeBlock::builder();
        if property.getter().is_none() {
            emit_preamble(&mut block, lang, property);
        }
        let setter_name = accessor_name("set", property.name());
        let param_type =
            (!property.property_type().is_empty()).then(|| property.property_type().clone());
        let param = php_layout::parameter_declaration(
            param_type,
            &lang.escape_reserved(setter.param_name()),
            None,
        );
        let body = setter.body();
        let signature = php_layout::function_signature(FunctionSignatureParts {
            prefix: format!("{}function ", accessor_prefix(property)),
            name: &setter_name,
            params: vec![param],
            suffixes: &[],
            return_type: None,
            param_break: ParameterListBreak::Automatic,
            body: FunctionBodyShape::NonEmptyBody,
        });
        block.push_nodes(signature.nodes);
        block.add_line();
        emit_non_empty_body(&mut block, body);
        blocks.push(block.build()?);
    }
    Ok(blocks)
}

pub(crate) fn accessor_name(prefix: &str, property_name: &str) -> String {
    let mut chars = property_name.chars();
    let Some(first) = chars.next() else {
        return prefix.to_string();
    };
    format!(
        "{prefix}{}{rest}",
        first.to_uppercase(),
        rest = chars.as_str()
    )
}

fn accessor_prefix(property: &PropertySpec) -> String {
    let visibility = match property.modifiers().visibility {
        Visibility::Inherited
        | Visibility::Public
        | Visibility::PublicCrate
        | Visibility::PublicSuper => "public ",
        Visibility::Private => "private ",
        Visibility::Protected => "protected ",
    };
    if property.modifiers().is_static {
        format!("{visibility}static ")
    } else {
        visibility.to_owned()
    }
}

fn emit_non_empty_body(block: &mut CodeBlockBuilder, body: &CodeBlock) {
    block.add("%>", ());
    block.add_code(body.clone());
    if !body.ends_with_newline_or_block_close() {
        block.add_line();
    }
    block.add("%<}", ());
    block.add_line();
}

fn emit_preamble(block: &mut CodeBlockBuilder, lang: &Php, property: &PropertySpec) {
    if !property.doc().is_empty() {
        let lines: Vec<&str> = property.doc().iter().map(String::as_str).collect();
        block.add("%L", lang.render_doc_comment(&lines));
        block.add_line();
    }
    php_layout::emit_annotations(block, property.annotation_specs());
    for annotation in property.annotations() {
        block.add_code(annotation.clone());
        block.add_line();
    }
}
