//! Kotlin owner-wide member validation.

use std::collections::{HashMap, HashSet};

use crate::error::{SigilStitchError, TypeMemberNameOrigin};
use crate::lang::RendererLang;
use crate::lang::kotlin::Kotlin;
use crate::spec::field_spec::FieldSpec;
use crate::spec::modifiers::Visibility;
use crate::spec::type_members_intent::TypeMembersIntent;
use crate::spec::type_spec::TypeIntent;
use crate::type_name::TypeName;

/// Default Kotlin/JVM accessors with a known declared type. Do not infer
/// erased types, annotation effects, or the type of an initializer.
#[derive(Default)]
pub(crate) struct Accessors<'a> {
    signatures: HashMap<(String, &'a TypeName, bool), &'a str>,
}

impl<'a> Accessors<'a> {
    pub(crate) fn field(&mut self, field: &'a FieldSpec, record: bool) -> Option<String> {
        if field.modifiers().visibility == Visibility::Private
            || !field.annotations().is_empty()
            || !field.annotation_specs().is_empty()
        {
            return None;
        }
        self.property(
            field.name(),
            field.field_type(),
            field.modifiers().visibility,
            !record && !field.modifiers().is_readonly,
        )
    }

    fn property(
        &mut self,
        name: &'a str,
        ty: &'a TypeName,
        visibility: Visibility,
        mutable: bool,
    ) -> Option<String> {
        if ty.is_empty() {
            return None;
        }
        let mut stem = name.to_string();
        if let Some(initial) = stem.get_mut(..1) {
            initial.make_ascii_uppercase();
        }
        let is_name = name.strip_prefix("is").filter(|s| {
            s.as_bytes()
                .first()
                .is_some_and(|ch| !ch.is_ascii_lowercase())
        });
        let getter = if is_name.is_some() {
            name.to_string()
        } else {
            format!("get{stem}")
        };
        let setter = mutable.then(|| format!("set{}", is_name.unwrap_or(&stem)));
        // Internal members use a module suffix, so they cannot collide
        // with public accessors that otherwise have the same signature.
        let mut conflict = None;
        for accessor in std::iter::once(getter).chain(setter) {
            let entry =
                self.signatures
                    .entry((accessor, ty, visibility == Visibility::PublicCrate));
            if let std::collections::hash_map::Entry::Occupied(first) = &entry
                && *first.get() != name
                && conflict.is_none()
            {
                conflict = Some(format!(
                    "Kotlin/JVM accessor {} conflicts with property {:?}",
                    first.key().0,
                    first.get()
                ));
            }
            entry.or_insert(name);
        }
        conflict
    }
}

pub(crate) fn validate_accessors(ty: TypeIntent<'_>) -> Result<(), SigilStitchError> {
    if ty.primary_constructor_parameters().is_empty() && ty.properties().is_empty() {
        return Ok(());
    }
    let mut accessors = Accessors::default();
    // Duplicate fields have their own diagnostics in field validation.
    for field in ty.fields() {
        accessors.field(field, false);
    }
    let conflict = |name: &str, reason: String| SigilStitchError::TypeDeclaration {
        source: crate::error::TypeDeclarationError::InvalidTypeDeclaration {
            type_name: ty.name().to_string(),
            reason: format!("property {name:?}: {reason}"),
        },
    };
    let body_names: HashSet<_> = ty
        .fields()
        .iter()
        .map(FieldSpec::name)
        .chain(ty.properties().iter().map(|property| property.name()))
        .collect();
    for parameter in ty.primary_constructor_parameters() {
        if !parameter.is_property() && !parameter.is_mutable_property() {
            continue;
        }
        // A val/var parameter declares a property even when it does not
        // generate a JVM accessor. Plain parameters may be shadowed.
        if body_names.contains(parameter.name()) {
            return Err(conflict(
                parameter.name(),
                "also declared in the Kotlin class body".into(),
            ));
        }
        if parameter.storage_visibility() != Visibility::Private
            && parameter.storage_annotation_specs().is_empty()
            && parameter.storage_annotations().is_empty()
            && let Some(reason) = accessors.property(
                parameter.name(),
                parameter.param_type(),
                parameter.storage_visibility(),
                parameter.is_mutable_property(),
            )
        {
            return Err(conflict(parameter.name(), reason));
        }
    }
    for property in ty.properties() {
        if property.annotation_specs().is_empty()
            && property.annotations().is_empty()
            && let Some(reason) = accessors.property(
                property.name(),
                property.property_type(),
                property.modifiers().visibility,
                property.setter().is_some(),
            )
        {
            return Err(conflict(property.name(), reason));
        }
    }
    Ok(())
}

pub(crate) fn validate(
    lang: &Kotlin,
    members: TypeMembersIntent<'_>,
) -> Result<(), SigilStitchError> {
    crate::lang::validation::first_error(|errors| collect_validation_errors(lang, members, errors))
}

pub(crate) fn collect_validation_errors(
    lang: &Kotlin,
    members: TypeMembersIntent<'_>,
    errors: &mut Vec<SigilStitchError>,
) {
    let fields: HashMap<_, _> = members
        .fields()
        .iter()
        .map(|field| (field.name(), field.name()))
        .collect();
    let mut seen_properties = HashSet::new();
    for property in members.properties() {
        if !seen_properties.insert(property.name()) {
            continue;
        }
        let Some(field_name) = fields.get(property.name()) else {
            continue;
        };
        errors.push(
            crate::error::TypeDeclarationError::TypeMemberNameCollision {
                language: lang.file_extension().to_string(),
                type_name: members.owner_name().to_string(),
                member_name: property.name().to_string(),
                first_member: Box::new(TypeMemberNameOrigin::StoredField {
                    field_name: (*field_name).to_string(),
                }),
                second_member: Box::new(property_origin(property)),
            }
            .into(),
        );
    }
}

fn property_origin(property: &crate::spec::property_spec::PropertySpec) -> TypeMemberNameOrigin {
    TypeMemberNameOrigin::PropertyReadAccessor {
        property_name: property.name().to_string(),
    }
}
