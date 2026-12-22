//! C++-owned data-member grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::{FieldLoweringError, SigilStitchError};
use crate::lang::capability::{FieldCapability, FieldCapabilityProfile, FieldContext};
use crate::lang::cpp::Cpp;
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
const REQUIRED: &[FieldCapability] = &[FieldCapability::ExplicitType];

pub(crate) const PROFILES: &[FieldCapabilityProfile] = &[
    FieldCapabilityProfile::new(
        FieldContext::Direct(DeclarationContext::TopLevel),
        CAPABILITIES,
    )
    .with_required_capabilities(REQUIRED),
    FieldCapabilityProfile::new(
        FieldContext::Direct(DeclarationContext::Member),
        CAPABILITIES,
    )
    .with_required_capabilities(REQUIRED),
    FieldCapabilityProfile::new(
        FieldContext::Direct(DeclarationContext::InterfaceMember),
        CAPABILITIES,
    )
    .with_required_capabilities(REQUIRED),
    FieldCapabilityProfile::new(FieldContext::TypeMember(TypeKind::Class), CAPABILITIES)
        .with_required_capabilities(REQUIRED),
    FieldCapabilityProfile::new(FieldContext::TypeMember(TypeKind::Struct), CAPABILITIES)
        .with_required_capabilities(REQUIRED),
    FieldCapabilityProfile::new(FieldContext::TypeMember(TypeKind::Interface), CAPABILITIES)
        .with_required_capabilities(REQUIRED),
    FieldCapabilityProfile::new(FieldContext::TypeMember(TypeKind::Trait), CAPABILITIES)
        .with_required_capabilities(REQUIRED),
];

// Restrict declarations, not ordinary references to the built-ins. The C-style
// extensions in this list are not C++ keywords and must not be auto-suffixed.
#[rustfmt::skip]
const FIELD_BUILTINS: &[&str] = &[
    "__FILE__", "__LINE__", "__DATE__", "__TIME__", "__STDC_HOSTED__", "__cplusplus", "__func__",
    // Conditional macros and implementation-reserved names in Clang C++14 and C++20.
    "__STDC__", "__FILE_NAME__", "__BASE_FILE__", "__INCLUDE_LEVEL__", "__TIMESTAMP__", "__COUNTER__",
    "__FUNCTION__", "__PRETTY_FUNCTION__", "_Pragma", "_BitInt", "_Decimal32", "_Decimal64", "_Decimal128",
    "_Alignas", "_Alignof", "_Atomic", "_Complex", "_Generic", "_Imaginary", "_Noreturn",
    "_Static_assert", "_Thread_local",
];

fn is_valid_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|ch| ch == '_' || unicode_ident::is_xid_start(ch))
        && chars.all(unicode_ident::is_xid_continue)
}

fn supports_pre_cpp17_in_class_initializer(field_type: &TypeName) -> bool {
    let TypeName::Primitive(name) = field_type else {
        return false;
    };
    matches!(
        name.split_whitespace().collect::<Vec<_>>().as_slice(),
        ["bool"]
            | ["char"]
            | ["signed", "char"]
            | ["unsigned", "char"]
            | ["wchar_t"]
            | ["char16_t"]
            | ["char32_t"]
            | ["short"]
            | ["short", "int"]
            | ["signed", "short"]
            | ["signed", "short", "int"]
            | ["unsigned", "short"]
            | ["unsigned", "short", "int"]
            | ["int"]
            | ["signed"]
            | ["signed", "int"]
            | ["unsigned"]
            | ["unsigned", "int"]
            | ["long"]
            | ["long", "int"]
            | ["signed", "long"]
            | ["signed", "long", "int"]
            | ["unsigned", "long"]
            | ["unsigned", "long", "int"]
            | ["long", "long"]
            | ["long", "long", "int"]
            | ["signed", "long", "long"]
            | ["signed", "long", "long", "int"]
            | ["unsigned", "long", "long"]
            | ["unsigned", "long", "long", "int"]
    )
}

pub(crate) fn validate(
    lang: &Cpp,
    fields: FieldSequenceIntent<'_>,
) -> Result<(), SigilStitchError> {
    crate::lang::validation::first_error(|errors| collect_validation_errors(lang, fields, errors))
}

pub(crate) fn collect_validation_errors(
    lang: &Cpp,
    fields: FieldSequenceIntent<'_>,
    errors: &mut Vec<SigilStitchError>,
) {
    collect_invalid_identifiers(lang, fields, is_valid_identifier, errors);
    collect_escaped_name_collisions(lang, fields, errors);
    for field in fields.fields() {
        if FIELD_BUILTINS.contains(&field.name()) {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "this name conflicts with a predefined C++ macro or built-in"
                        .to_string(),
                }
                .into(),
            );
        }
        if fields.context() == FieldContext::Direct(DeclarationContext::TopLevel)
            && field.modifiers().visibility != Visibility::Inherited
        {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: "C++ namespace-scope fields do not use access-section visibility"
                        .to_string(),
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
                    reason:
                        "C++ data members do not support crate- or superclass-scoped visibility"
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
        if fields.context() != FieldContext::Direct(DeclarationContext::TopLevel)
            && field.modifiers().is_static
            && field.initializer().is_some()
        {
            let reason = if !field.modifiers().is_readonly {
                Some(
                    "a mutable C++ static member initializer needs an inline C++17 declaration or an out-of-class definition, neither of which FieldSpec models",
                )
            } else if !supports_pre_cpp17_in_class_initializer(field.field_type()) {
                Some(
                    "an in-class C++ static const initializer requires a proven integral type; use TypeSpecBuilder::extra_member(CodeBlock) for an enumeration constant or provide an out-of-class definition",
                )
            } else {
                None
            };
            if let Some(reason) = reason {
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
        }
    }
}

fn default_visibility(context: FieldContext) -> Option<Visibility> {
    match context {
        FieldContext::TypeMember(TypeKind::Struct) => Some(Visibility::Public),
        FieldContext::TypeMember(TypeKind::Class | TypeKind::Interface | TypeKind::Trait) => {
            Some(Visibility::Private)
        }
        _ => None,
    }
}

fn emit_access_section(
    block: &mut crate::code_block::CodeBlockBuilder,
    visibility: Visibility,
    owner_aware: bool,
) {
    if owner_aware {
        block.add("%<", ());
    }
    block.add(
        match visibility {
            Visibility::Public => "public:",
            Visibility::Private | Visibility::Inherited => "private:",
            Visibility::Protected => "protected:",
            Visibility::PublicCrate | Visibility::PublicSuper => unreachable!(),
        },
        (),
    );
    block.add_line();
    if owner_aware {
        block.add("%>", ());
    }
}

pub(crate) fn lower(
    lang: &Cpp,
    fields: ValidatedFields<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    let default = default_visibility(fields.context());
    let mut current = default;
    for field in fields.fields() {
        let desired = match field.modifiers().visibility {
            Visibility::Inherited => default,
            explicit => Some(explicit),
        };
        if desired != current {
            emit_access_section(
                &mut block,
                desired.unwrap_or(Visibility::Private),
                default.is_some(),
            );
            current = desired;
        }
        emit_doc(&mut block, lang, field);
        emit_annotations(&mut block, field, "[[", "]]")?;
        if field.modifiers().is_static {
            block.add("static ", ());
        }
        let const_after_type = field.modifiers().is_readonly
            && matches!(field.field_type(), crate::type_name::TypeName::Pointer(_));
        let reference_is_binding_readonly = field.modifiers().is_readonly
            && matches!(
                field.field_type(),
                crate::type_name::TypeName::Reference { .. }
            );
        if field.modifiers().is_readonly && !const_after_type && !reference_is_binding_readonly {
            block.add("const ", ());
        }
        block.add("%T", field.field_type().clone());
        if const_after_type {
            block.add(" const", ());
        }
        block.add(" %L", lang.escape_field_name(field.name()));
        if let Some(initializer) = field.initializer() {
            block.add(" = %L", initializer.clone());
        }
        block.add(";", ());
        block.add_line();
    }
    if let Some(default) = default
        && current != Some(default)
    {
        emit_access_section(&mut block, default, true);
    }
    block.build()
}
