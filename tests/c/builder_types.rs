use sigil_stitch::code_block::CodeBlock;
use sigil_stitch::error::{SigilStitchError, TypeDeclarationError};
use sigil_stitch::lang::c::C;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::field_spec::FieldSpec;
use sigil_stitch::spec::file_spec::FileSpec;
use sigil_stitch::spec::modifiers::TypeKind;
use sigil_stitch::spec::type_spec::TypeSpec;
use sigil_stitch::spec::where_spec::{CallableParam, CallableParamPresence};
use sigil_stitch::type_name::TypeName;

use super::golden;

#[test]
fn test_struct_with_fields() {
    let ts = TypeSpec::builder("Config", TypeKind::Struct)
        .doc("Application configuration.")
        .add_field(
            FieldSpec::builder("timeout", TypeName::primitive("int"))
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("name", TypeName::primitive("char*"))
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("verbose", TypeName::primitive("int"))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let file = FileSpec::builder_with("config.h", C::header())
        .header(CodeBlock::of("#pragma once", ()).unwrap())
        .add_type(ts)
        .build()
        .unwrap();
    let output = file.render(80).unwrap();

    golden::assert_golden("c/struct_with_fields.c", &output);
}

#[test]
fn test_enum() {
    let ts = TypeSpec::builder("Direction", TypeKind::Enum)
        .doc("Cardinal directions.")
        .add_variant(EnumVariantSpec::new("UP").unwrap())
        .add_variant(EnumVariantSpec::new("DOWN").unwrap())
        .add_variant(EnumVariantSpec::new("LEFT").unwrap())
        .add_variant(EnumVariantSpec::new("RIGHT").unwrap())
        .build()
        .unwrap();

    let file = FileSpec::builder_with("direction.h", C::header())
        .add_type(ts)
        .build()
        .unwrap();
    let output = file.render(80).unwrap();

    golden::assert_golden("c/enum.c", &output);
}

fn parameter(name: &str) -> CallableParam {
    CallableParam::Single {
        name: None,
        type_name: TypeName::primitive(name),
        presence: CallableParamPresence::Required,
    }
}

#[test]
fn test_typedef_function_pointer() {
    let callback = TypeSpec::builder("Callback", TypeKind::TypeAlias)
        .extends(TypeName::callable(
            vec![parameter("int"), parameter("const char*")],
            vec![TypeName::primitive("void")],
        ))
        .build()
        .unwrap();

    let file = FileSpec::builder_with("callback.h", C::header())
        .add_type(callback)
        .build()
        .unwrap();
    let output = file.render(80).unwrap();

    golden::assert_golden("c/builder_typedef_function_pointer.c", &output);
}

#[test]
fn nullary_callback_has_a_prototype_before_c23() {
    for parameters in [vec![], vec![parameter("void")]] {
        let callback = TypeSpec::builder("Callback", TypeKind::TypeAlias)
            .extends(TypeName::callable(
                parameters,
                vec![TypeName::primitive("void")],
            ))
            .build()
            .unwrap();
        let file = FileSpec::builder_with("callback.h", C::header())
            .add_type(callback)
            .build()
            .unwrap();
        assert_eq!(
            file.render(80).unwrap(),
            "typedef void (*Callback)(void);\n"
        );
    }
}

#[test]
fn typedef_rejects_unsupported_callable_shapes() {
    let named = CallableParam::Single {
        name: Some("value".into()),
        type_name: TypeName::primitive("int"),
        presence: CallableParamPresence::Required,
    };
    for (target, expected) in [
        (
            TypeName::callable(
                vec![],
                vec![TypeName::primitive("int"), TypeName::primitive("double")],
            ),
            "single explicit return type",
        ),
        (
            TypeName::callable(vec![named], vec![TypeName::primitive("void")]),
            "unnamed, required parameters",
        ),
        (
            TypeName::callable(
                vec![parameter("void"), parameter("int")],
                vec![TypeName::primitive("void")],
            ),
            "void must be the only parameter",
        ),
        (
            TypeName::callable(
                vec![parameter("int"), parameter("void")],
                vec![TypeName::primitive("int")],
            ),
            "void must be the only parameter",
        ),
    ] {
        let callback = TypeSpec::builder("Callback", TypeKind::TypeAlias)
            .extends(target)
            .build()
            .unwrap();
        let error = callback.validate(&C::header()).unwrap_err();
        assert_eq!(callback.emit(&C::header()).unwrap_err(), error);
        assert!(
            matches!(
                &error,
                SigilStitchError::TypeDeclaration {
                    source: TypeDeclarationError::InvalidTypeDeclaration { type_name, reason },
                } if type_name == "Callback" && reason.contains(expected)
            ),
            "{error:?}"
        );
    }
}

#[test]
fn test_typedef_non_function() {
    let size = TypeSpec::builder("Size", TypeKind::TypeAlias)
        .extends(TypeName::primitive("unsigned long"))
        .build()
        .unwrap();

    let file = FileSpec::builder_with("types.h", C::header())
        .add_type(size)
        .build()
        .unwrap();
    let output = file.render(80).unwrap();

    golden::assert_golden("c/builder_typedef_non_function.c", &output);
}
