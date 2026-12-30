use sigil_stitch::lang::rust::Rust;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};

#[test]
fn rust_type_alias_four_tier_wrapping_and_single_arg_generic_rules() {
    let lang = Rust::new();
    let map_ty = TypeName::map(
        TypeName::primitive("VeryLongKeyName"),
        TypeName::primitive("VeryLongValueName"),
    );

    let medium = FileSpec::builder_with("alias.rs", lang.clone())
        .add_type(
            TypeSpec::builder("MediumAliasName", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(map_ty.clone())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    // Width 100: Flat single line.
    assert!(
        medium
            .render(100)
            .unwrap()
            .contains("pub type MediumAliasName = HashMap<VeryLongKeyName, VeryLongValueName>;")
    );
    // Width 60: AllLinesFlat breaks after `=` while keeping HashMap<...> flat.
    assert!(
        medium.render(60).unwrap().contains(
            "pub type MediumAliasName =\n    HashMap<VeryLongKeyName, VeryLongValueName>;"
        )
    );
    // Width 40: AdaptiveFirstLine keeps `= HashMap<` on line 1 and breaks arguments with trailing comma.
    assert!(medium.render(40).unwrap().contains(
        "pub type MediumAliasName = HashMap<\n    VeryLongKeyName,\n    VeryLongValueName,\n>;"
    ));

    // Very long alias name overflows line 1 at width 40 and falls back to breaking after `=` AND inside HashMap.
    let long_alias = FileSpec::builder_with("long_alias.rs", lang.clone())
        .add_type(
            TypeSpec::builder("VeryLongAliasNameHere", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(map_ty.clone())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    assert!(long_alias.render(40).unwrap().contains(
        "pub type VeryLongAliasNameHere =\n    HashMap<\n        VeryLongKeyName,\n        VeryLongValueName,\n    >;"
    ));

    // Single-element tuple preserves required trailing comma both flat and broken;
    // leaf Option<T> stays inline while compound Option<HashMap<K, V>> wraps.
    let shapes = FileSpec::builder_with("shapes.rs", lang)
        .add_type(
            TypeSpec::builder("OneTuple", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::tuple(vec![TypeName::primitive(
                    "VeryLongSingleTupleElem",
                )]))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("OptMap", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::optional(map_ty))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("OptLeaf", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::optional(TypeName::primitive(
                    "VeryLongInnerTypeName",
                )))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("H", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::impl_trait(vec![
                    TypeName::primitive("VeryLongFirstTrait"),
                    TypeName::primitive("VeryLongSecondTrait"),
                    TypeName::primitive("Send"),
                ]))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Callback", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::callable(
                    vec![
                        CallableParam::Single {
                            name: None,
                            type_name: TypeName::primitive("VeryLongFirstParam"),
                            presence: CallableParamPresence::Required,
                        },
                        CallableParam::Single {
                            name: None,
                            type_name: TypeName::primitive("VeryLongSecondParam"),
                            presence: CallableParamPresence::Required,
                        },
                    ],
                    vec![TypeName::primitive("VeryLongReturn")],
                ))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let rendered_40 = shapes.render(40).unwrap();
    assert!(
        rendered_40.contains("pub type OneTuple =\n    (VeryLongSingleTupleElem,);"),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "pub type OptMap = Option<\n    HashMap<\n        VeryLongKeyName,\n        VeryLongValueName,\n    >,\n>;"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains("pub type OptLeaf =\n    Option<VeryLongInnerTypeName>;"),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "pub type H = impl VeryLongFirstTrait\n    + VeryLongSecondTrait\n    + Send;"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "pub type Callback = fn(\n    VeryLongFirstParam,\n    VeryLongSecondParam,\n) -> VeryLongReturn;"
        ),
        "{rendered_40}"
    );
}

#[test]
fn rust_declaration_headers_where_clauses_and_function_signatures_wrap_structurally() {
    let lang = Rust::new();

    // Empty-parameter function uses Rust 2024 `\n-> Return` at intermediate widths
    // and hugs `-> Result<` when even line 2 overflows.
    let no_params = FileSpec::builder_with("ret.rs", lang.clone())
        .add_function(
            FunSpec::builder("fetch")
                .visibility(Visibility::Public)
                .returns(vec![TypeName::application(
                    TypeName::primitive("Result"),
                    vec![
                        TypeArgument::Single(TypeName::primitive("VeryLongOkTypeName")),
                        TypeArgument::Single(TypeName::primitive("VeryLongErrorTypeName")),
                    ],
                )])
                .body(CodeBlock::of("todo!()", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    assert_eq!(
        no_params.render(60).unwrap(),
        "pub fn fetch()\n-> Result<VeryLongOkTypeName, VeryLongErrorTypeName> {\n    todo!()\n}\n"
    );
    assert_eq!(
        no_params.render(40).unwrap(),
        "pub fn fetch() -> Result<\n    VeryLongOkTypeName,\n    VeryLongErrorTypeName,\n> {\n    todo!()\n}\n"
    );

    // Trait without where moves `{` to its own line when generics wrap;
    // struct with where switches from `>\nwhere` (flat) to `> where` (broken).
    let headers = FileSpec::builder_with("headers.rs", lang.clone())
        .add_type(
            TypeSpec::builder("Repo", TypeKind::Trait)
                .visibility(Visibility::Public)
                .add_generic_param(
                    GenericParamSpec::single("T")
                        .unwrap()
                        .with_bound(TypeName::primitive("VeryLongFirstTrait"))
                        .unwrap()
                        .with_bound(TypeName::primitive("VeryLongSecondTrait"))
                        .unwrap(),
                )
                .add_method(
                    FunSpec::builder("get")
                        .add_param(ParameterSpec::new("&self", TypeName::primitive("")).unwrap())
                        .add_where_constraint(
                            TypeName::parameter("T"),
                            vec![TypeName::primitive("Clone")],
                        )
                        .build()
                        .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Holder", TypeKind::Struct)
                .visibility(Visibility::Public)
                .add_generic_param(
                    GenericParamSpec::single("T")
                        .unwrap()
                        .with_bound(TypeName::primitive("VeryLongFirstTrait"))
                        .unwrap()
                        .with_bound(TypeName::primitive("VeryLongSecondTrait"))
                        .unwrap(),
                )
                .add_where_constraint(TypeName::parameter("T"), vec![TypeName::primitive("Clone")])
                .add_field(
                    FieldSpec::builder("item", TypeName::parameter("T"))
                        .visibility(Visibility::Public)
                        .build()
                        .unwrap(),
                )
                .add_method(
                    FunSpec::builder("get")
                        .visibility(Visibility::Public)
                        .add_param(ParameterSpec::new("&self", TypeName::primitive("")).unwrap())
                        .returns(vec![TypeName::reference(TypeName::parameter("T"))])
                        .body(CodeBlock::of("&self.item", ()).unwrap())
                        .build()
                        .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Wrapper", TypeKind::Newtype)
                .visibility(Visibility::Public)
                .add_generic_param(GenericParamSpec::single("T").unwrap())
                .add_where_constraint(TypeName::parameter("T"), vec![TypeName::primitive("Clone")])
                .extends(TypeName::primitive("VeryLongInnerTypeName"))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Choice", TypeKind::Enum)
                .visibility(Visibility::Public)
                .add_variant(
                    EnumVariantSpec::builder("Pair")
                        .positional_payload(TypeName::primitive("VeryLongFirstPayload"))
                        .positional_payload(TypeName::primitive("VeryLongSecondPayload"))
                        .build()
                        .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .add_closed_sum(
            ClosedSumSpec::builder("Closed")
                .visibility(Visibility::Public)
                .add_generic_param(GenericParamSpec::single("T").unwrap())
                .add_where_constraint(TypeName::parameter("T"), vec![TypeName::primitive("Clone")])
                .add_case(
                    ClosedSumCaseSpec::builder("Item")
                        .positional_payload(TypeName::parameter("T"))
                        .build()
                        .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let rendered_45 = headers.render(45).unwrap();
    assert!(
        rendered_45.contains(
            "impl<\n    T: VeryLongFirstTrait\n        + VeryLongSecondTrait,\n> Holder<T>\nwhere\n    T: Clone,\n{"
        ),
        "{rendered_45}"
    );

    let rendered_50 = headers.render(50).unwrap();
    assert!(
        rendered_50.contains(
            "pub trait Repo<\n    T: VeryLongFirstTrait + VeryLongSecondTrait,\n>\n{\n    fn get(&self)\n    where\n        T: Clone;\n}"
        ),
        "{rendered_50}"
    );
    assert!(
        rendered_50.contains(
            "pub struct Holder<\n    T: VeryLongFirstTrait + VeryLongSecondTrait,\n> where\n    T: Clone,\n{"
        ),
        "{rendered_50}"
    );
    assert!(
        rendered_50.contains(
            "impl<T: VeryLongFirstTrait + VeryLongSecondTrait>\n    Holder<T>\nwhere\n    T: Clone,\n{"
        ),
        "{rendered_50}"
    );
    assert!(
        rendered_50.contains("pub struct Wrapper<T>(VeryLongInnerTypeName)\nwhere\n    T: Clone;"),
        "{rendered_50}"
    );
    assert!(
        rendered_50.contains(
            "    Pair(\n        VeryLongFirstPayload,\n        VeryLongSecondPayload,\n    ),"
        ),
        "{rendered_50}"
    );
    assert!(
        rendered_50.contains("pub enum Closed<T>\nwhere\n    T: Clone,\n{"),
        "{rendered_50}"
    );

    // At width 55, `impl<T: ...>\n    Holder<T>\nwhere` picks the intermediate AllLinesFlat tier.
    let rendered_55 = headers.render(55).unwrap();
    assert!(
        rendered_55.contains(
            "impl<T: VeryLongFirstTrait + VeryLongSecondTrait>\n    Holder<T>\nwhere\n    T: Clone,\n{"
        ),
        "{rendered_55}"
    );

    // At width 100, flat `>\nwhere` wins on Holder.
    let rendered_100 = headers.render(100).unwrap();
    assert!(
        rendered_100.contains(
            "pub struct Holder<T: VeryLongFirstTrait + VeryLongSecondTrait>\nwhere\n    T: Clone,\n{"
        ),
        "{rendered_100}"
    );
}

#[test]
fn rust_width_aware_imports_pack_mixed_lines_and_order_self_super_crate() {
    let lang = Rust::new();
    let file = FileSpec::builder_with("imports.rs", lang)
        .add_import(ImportSpec::named("std::collections", "BTreeMap"))
        .add_import(ImportSpec::named("std::collections", "HashMap"))
        .add_import(ImportSpec::named("std::collections", "HashSet"))
        .add_import(ImportSpec::named("std::collections", "VecDeque"))
        .add_import(ImportSpec::named("crate", "Config"))
        .add_import(ImportSpec::named("super", "Parent"))
        .add_import(ImportSpec::named("self", "Local"))
        .build()
        .unwrap();

    assert_eq!(
        file.render(40).unwrap(),
        "use std::collections::{\n    BTreeMap, HashMap, HashSet,\n    VecDeque,\n};\n\nuse self::Local;\nuse super::Parent;\nuse crate::Config;\n"
    );
    assert_eq!(
        file.render(60).unwrap(),
        "use std::collections::{\n    BTreeMap, HashMap, HashSet, VecDeque,\n};\n\nuse self::Local;\nuse super::Parent;\nuse crate::Config;\n"
    );
    assert_eq!(
        file.render(80).unwrap(),
        "use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};\n\nuse self::Local;\nuse super::Parent;\nuse crate::Config;\n"
    );

    // Exact last-item boundary: `    BTreeMap, HashMap, HashSet, VecDeque,` is 41 cols.
    assert_eq!(
        file.render(41).unwrap(),
        "use std::collections::{\n    BTreeMap, HashMap, HashSet, VecDeque,\n};\n\nuse self::Local;\nuse super::Parent;\nuse crate::Config;\n"
    );

    // Rust 2024 version sort and `self`-first ordering inside braces.
    let version_sorted = FileSpec::builder_with("version_sort.rs", Rust::new())
        .add_import(ImportSpec::named("crate::mod10", "Foo"))
        .add_import(ImportSpec::named("crate::mod2", "Bar"))
        .add_import(ImportSpec::named("crate::alpha", "alpha"))
        .add_import(ImportSpec::named("crate::alpha", "Beta"))
        .add_import(ImportSpec::named("crate::alpha", "Item10"))
        .add_import(ImportSpec::named("crate::alpha", "Item2"))
        .add_import(ImportSpec::named("crate::alpha", "self"))
        .build()
        .unwrap();
    assert_eq!(
        version_sorted.render(100).unwrap(),
        "use crate::alpha::{self, Beta, Item2, Item10, alpha};\nuse crate::mod2::Bar;\nuse crate::mod10::Foo;\n"
    );
}

#[test]
fn rust_impl_header_uses_structural_indentation_and_wraps_long_targets() {
    let custom = Rust::new().with_indent("%>");
    let spec = TypeSpec::builder("VeryLongStructName", TypeKind::Struct)
        .visibility(Visibility::Public)
        .add_generic_param(GenericParamSpec::single("VeryLongParam1").unwrap())
        .add_generic_param(GenericParamSpec::single("VeryLongParam2").unwrap())
        .add_field(
            FieldSpec::builder("first", TypeName::parameter("VeryLongParam1"))
                .visibility(Visibility::Public)
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("first")
                .visibility(Visibility::Public)
                .add_param(ParameterSpec::new("&self", TypeName::primitive("")).unwrap())
                .returns(vec![TypeName::reference(TypeName::parameter(
                    "VeryLongParam1",
                ))])
                .body(CodeBlock::of("&self.first", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    // Custom `%>` indent must not trigger format/structure violations in impl_header.
    let custom_file = FileSpec::builder_with("custom_indent.rs", custom)
        .add_type(spec.clone())
        .build()
        .unwrap();
    let rendered_custom = custom_file.render(60).unwrap();
    assert!(
        rendered_custom.contains(
            "impl<VeryLongParam1, VeryLongParam2>\n%>VeryLongStructName<VeryLongParam1, VeryLongParam2>\n{"
        ),
        "{rendered_custom}"
    );

    // At width 40, the target type arguments wrap structurally under 4-space indent.
    let default_file = FileSpec::builder_with("long_target.rs", Rust::new())
        .add_type(spec)
        .build()
        .unwrap();
    let rendered_40 = default_file.render(40).unwrap();
    assert!(
        rendered_40.contains(
            "impl<VeryLongParam1, VeryLongParam2>\n    VeryLongStructName<\n        VeryLongParam1,\n        VeryLongParam2,\n    >\n{"
        ),
        "{rendered_40}"
    );
}

#[test]
fn rust_edge_cases_cover_where_no_return_empty_traits_unit_and_pointer_generics() {
    let lang = Rust::new();
    let file = FileSpec::builder_with("edge_cases.rs", lang)
        .add_type(
            TypeSpec::builder("OptUnit", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::optional(TypeName::tuple(Vec::new())))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("OptPtr", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::optional(TypeName::pointer(TypeName::primitive(
                    "VeryLongInnerTypeName",
                ))))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("CompoundHeadBound", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::impl_trait(vec![
                    TypeName::application(
                        TypeName::primitive("GenericTrait"),
                        vec![
                            TypeArgument::Single(TypeName::primitive("A")),
                            TypeArgument::Single(TypeName::primitive("B")),
                        ],
                    ),
                    TypeName::primitive("VeryLongSecondTrait"),
                    TypeName::primitive("Send"),
                ]))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("EmptyWhere", TypeKind::Trait)
                .visibility(Visibility::Public)
                .add_generic_param(GenericParamSpec::single("T").unwrap())
                .add_where_constraint(TypeName::parameter("T"), vec![TypeName::primitive("Clone")])
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("EmptyLongGen", TypeKind::Trait)
                .visibility(Visibility::Public)
                .add_generic_param(
                    GenericParamSpec::single("T")
                        .unwrap()
                        .with_bound(TypeName::primitive("VeryLongFirstTrait"))
                        .unwrap(),
                )
                .add_generic_param(
                    GenericParamSpec::single("U")
                        .unwrap()
                        .with_bound(TypeName::primitive("VeryLongSecondTrait"))
                        .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .add_function(
            FunSpec::builder("process")
                .visibility(Visibility::Public)
                .add_generic_param(
                    GenericParamSpec::single("T")
                        .unwrap()
                        .with_bound(TypeName::primitive("Clone"))
                        .unwrap(),
                )
                .add_param(ParameterSpec::new("first_item", TypeName::parameter("T")).unwrap())
                .add_param(ParameterSpec::new("second_item", TypeName::parameter("T")).unwrap())
                .add_where_constraint(TypeName::parameter("T"), vec![TypeName::primitive("Send")])
                .body(CodeBlock::of("todo!()", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let rendered_40 = file.render(40).unwrap();
    assert!(
        rendered_40.contains("pub type OptUnit = Option<()>;"),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains("pub type OptPtr = Option<\n    *const VeryLongInnerTypeName,\n>;"),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "pub type CompoundHeadBound =\n    impl GenericTrait<A, B>\n        + VeryLongSecondTrait\n        + Send;"
        ),
        "{rendered_40}"
    );
    let rendered_60 = file.render(60).unwrap();
    assert!(
        rendered_60.contains(
            "pub type CompoundHeadBound =\n    impl GenericTrait<A, B> + VeryLongSecondTrait + Send;"
        ),
        "{rendered_60}"
    );
    assert!(
        rendered_60.contains(
            "pub fn process<T: Clone>(first_item: T, second_item: T)\nwhere\n    T: Send,\n{"
        ),
        "{rendered_60}"
    );
    assert!(
        rendered_40.contains("pub trait EmptyWhere<T>\nwhere\n    T: Clone,\n{\n}"),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "pub trait EmptyLongGen<\n    T: VeryLongFirstTrait,\n    U: VeryLongSecondTrait,\n>\n{\n}"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "pub fn process<T: Clone>(\n    first_item: T,\n    second_item: T,\n) where\n    T: Send,\n{"
        ),
        "{rendered_40}"
    );
}
