//! Owner-wide validation across semantic member families.

pub(crate) mod ecmascript;
pub(crate) mod kotlin;
pub(crate) mod php;
pub(crate) mod scala;
pub(crate) mod swift;

use crate::error::{FieldLoweringError, SigilStitchError, TypeDeclarationError};

/// Use the target's field and parameter names; the latter are only available
/// on the complete type, not the stand-alone field sequence.
pub(crate) fn collect_field_parameter_collisions(
    language: &str,
    owner: crate::lang::TypeIntent<'_>,
    parameters: impl Iterator<Item = String>,
    field_key: impl Fn(&str) -> String,
    errors: &mut Vec<SigilStitchError>,
) {
    let parameters: std::collections::HashSet<_> = parameters.collect();
    if parameters.is_empty() {
        return;
    }
    for field in owner.fields() {
        if parameters.contains(&field_key(field.name())) {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: language.to_string(),
                    field_name: field.name().to_string(),
                    context: crate::lang::capability::FieldContext::TypeMember(owner.kind()),
                    reason: "a field cannot redeclare a type parameter of its enclosing type"
                        .to_string(),
                }
                .into(),
            );
        }
    }
}

/// Report a field/method conflict once per shared key, not once per overload.
pub(crate) fn collect_field_method_collisions(
    language: &str,
    members: crate::lang::TypeMembersIntent<'_>,
    field_key: impl Fn(&str) -> String,
    method_key: impl Fn(&str) -> String,
    errors: &mut Vec<SigilStitchError>,
) {
    use crate::error::TypeMemberNameOrigin;

    if members.fields().is_empty() || members.methods().is_empty() {
        return;
    }
    let mut fields = std::collections::HashMap::new();
    for field in members.fields() {
        fields
            .entry(field_key(field.name()))
            .or_insert(field.name());
    }
    for method in members.methods() {
        if method.modifiers.is_constructor {
            continue;
        }
        let member_name = method_key(method.name());
        if let Some(field_name) = fields.remove(&member_name) {
            errors.push(
                TypeDeclarationError::TypeMemberNameCollision {
                    language: language.to_string(),
                    type_name: members.owner_name().to_string(),
                    member_name,
                    first_member: Box::new(TypeMemberNameOrigin::StoredField {
                        field_name: field_name.to_string(),
                    }),
                    second_member: Box::new(TypeMemberNameOrigin::ExplicitMethod {
                        method_name: method.name().to_string(),
                    }),
                }
                .into(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::code_block::CodeBlock;
    use crate::error::SigilStitchError;
    use crate::lang::{CodeLang, TypeMembersIntent};
    use crate::spec::field_spec::FieldSpec;
    use crate::spec::modifiers::TypeKind;
    use crate::spec::property_spec::PropertySpec;
    use crate::type_name::TypeName;

    #[test]
    fn direct_builtin_hooks_report_owner_wide_collisions() {
        let fields = [FieldSpec::of("value", TypeName::primitive("Value"))];
        let properties = [PropertySpec::builder("value", TypeName::primitive("Value"))
            .getter(CodeBlock::of("return value", ()).unwrap())
            .build()
            .unwrap()];
        let methods = [];
        let members =
            TypeMembersIntent::new("Values", TypeKind::Class, &fields, &properties, &methods);

        for lang in [
            Box::new(crate::lang::kotlin::Kotlin::new()) as Box<dyn CodeLang>,
            Box::new(crate::lang::scala::Scala::new()),
            Box::new(crate::lang::swift::Swift::new()),
            Box::new(crate::lang::typescript::TypeScript::new()),
        ] {
            assert!(matches!(
                lang.validate_type_members(members),
                Err(SigilStitchError::TypeDeclaration { source: crate::error::TypeDeclarationError::TypeMemberNameCollision {
                    member_name,
                    ..
                } }) if member_name == "value"
            ));
        }
    }

    #[test]
    fn direct_member_checks_compare_fields_with_methods_not_method_overloads() {
        use crate::spec::fun_spec::FunSpec;
        use crate::spec::parameter_spec::ParameterSpec;

        let fields = [FieldSpec::of("read", TypeName::primitive("int"))];
        let methods = [
            FunSpec::builder("Read").returns(vec![]).build().unwrap(),
            FunSpec::builder("Read")
                .add_param(ParameterSpec::of("n", TypeName::primitive("int")))
                .returns(vec![])
                .build()
                .unwrap(),
        ];
        let members =
            |methods| TypeMembersIntent::new("Row", TypeKind::Class, &fields, &[], methods);
        let conflict = [FunSpec::builder("read").returns(vec![]).build().unwrap()];
        for lang in [
            &crate::lang::csharp::CSharp::new() as &dyn CodeLang,
            &crate::lang::dart::Dart::new(),
        ] {
            assert!(matches!(lang.validate_type_members(members(&conflict)),
                Err(SigilStitchError::TypeDeclaration { source: crate::error::TypeDeclarationError::TypeMemberNameCollision { member_name, .. } }) if member_name == "read"));
        }
        crate::lang::csharp::CSharp::new()
            .validate_type_members(members(&methods))
            .unwrap();
    }
}
