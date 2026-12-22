//! ECMAScript owner-wide member validation.

use std::collections::{HashMap, HashSet};

use crate::error::{SigilStitchError, TypeMemberNameOrigin};
use crate::lang::RendererLang;
use crate::lang::field_lowering::ecmascript::{MemberKey, Syntax};
use crate::spec::type_members_intent::TypeMembersIntent;

#[derive(Debug, Clone)]
struct SeenMember {
    emitted_name: String,
    origin: TypeMemberNameOrigin,
}

pub(crate) fn validate(
    lang: &dyn RendererLang,
    syntax: Syntax,
    members: TypeMembersIntent<'_>,
) -> Result<(), SigilStitchError> {
    crate::lang::validation::first_error(|errors| {
        collect_validation_errors(lang, syntax, members, errors)
    })
}

pub(crate) fn collect_validation_errors(
    lang: &dyn RendererLang,
    syntax: Syntax,
    members: TypeMembersIntent<'_>,
    errors: &mut Vec<SigilStitchError>,
) {
    if members.properties().is_empty() && members.methods().is_empty() {
        return;
    }
    // JavaScript allows public fields to shadow prototype members, but
    // private names are always unique across storage and accessors.
    let member_key = |name: &str, is_static| {
        if syntax == Syntax::JavaScript && !name.starts_with('#') {
            return None;
        }
        syntax.member_key(name, is_static)
    };
    let mut seen = HashMap::new();
    for field in members.fields() {
        let Some(key) = member_key(field.name(), field.modifiers().is_static) else {
            continue;
        };
        seen.entry(key).or_insert_with(|| SeenMember {
            emitted_name: field.name().to_string(),
            origin: TypeMemberNameOrigin::StoredField {
                field_name: field.name().to_string(),
            },
        });
    }

    let mut seen_properties = HashSet::new();
    for property in members.properties() {
        let Some(key) = member_key(property.name(), property.modifiers().is_static) else {
            continue;
        };
        if !seen_properties.insert((key.clone(), property.name())) {
            continue;
        }
        insert_or_report(
            lang,
            members,
            &mut seen,
            key,
            property.name(),
            property_origin(property),
            errors,
        );
    }

    for method in members.methods() {
        let Some(key) = member_key(method.name(), method.modifiers.is_static) else {
            continue;
        };
        if let Some(first) = seen.get(&key) {
            report(
                lang,
                members,
                first,
                TypeMemberNameOrigin::ExplicitMethod {
                    method_name: method.name().to_string(),
                },
                errors,
            );
        }
    }
}

fn insert_or_report(
    lang: &dyn RendererLang,
    members: TypeMembersIntent<'_>,
    seen: &mut HashMap<MemberKey, SeenMember>,
    key: MemberKey,
    emitted_name: &str,
    origin: TypeMemberNameOrigin,
    errors: &mut Vec<SigilStitchError>,
) {
    if let Some(first) = seen.get(&key) {
        report(lang, members, first, origin, errors);
    } else {
        seen.insert(
            key,
            SeenMember {
                emitted_name: emitted_name.to_string(),
                origin,
            },
        );
    }
}

fn report(
    lang: &dyn RendererLang,
    members: TypeMembersIntent<'_>,
    first: &SeenMember,
    second: TypeMemberNameOrigin,
    errors: &mut Vec<SigilStitchError>,
) {
    errors.push(
        crate::error::TypeDeclarationError::TypeMemberNameCollision {
            language: lang.file_extension().to_string(),
            type_name: members.owner_name().to_string(),
            member_name: first.emitted_name.clone(),
            first_member: Box::new(first.origin.clone()),
            second_member: Box::new(second),
        }
        .into(),
    );
}

fn property_origin(property: &crate::spec::property_spec::PropertySpec) -> TypeMemberNameOrigin {
    if property.getter().is_some() {
        TypeMemberNameOrigin::PropertyReadAccessor {
            property_name: property.name().to_string(),
        }
    } else {
        TypeMemberNameOrigin::PropertyWriteAccessor {
            property_name: property.name().to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::javascript::JavaScript;
    use crate::prelude::*;

    #[test]
    fn javascript_hook_rejects_shared_private_names_but_allows_public_shadowing() {
        let js = JavaScript::new();
        for name in ["x", "#x"] {
            let fields = [FieldSpec::of(name, TypeName::primitive(""))];
            let properties = [PropertySpec::builder(name, TypeName::primitive(""))
                .getter(CodeBlock::of("return 1", ()).unwrap())
                .build()
                .unwrap()];
            let members = TypeMembersIntent::new("Row", TypeKind::Class, &fields, &properties, &[]);
            let result = js.validate_type_members(members);
            if name == "x" {
                result.unwrap();
            } else {
                assert!(
                    matches!(result, Err(SigilStitchError::TypeDeclaration { source: crate::error::TypeDeclarationError::TypeMemberNameCollision { member_name, .. } }) if member_name == "#x")
                );
            }
        }
    }
}
