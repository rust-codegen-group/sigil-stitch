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

#[test]
fn rust_quote_layout_covers_calls_macros_structs_tuples_arrays_generics_and_hugging() {
    let lang = Rust::new();
    let map_ty = TypeName::map(
        TypeName::primitive("VeryLongKeyName"),
        TypeName::primitive("VeryLongValueName"),
    );
    let args = ["very_long_first_arg", "very_long_second_arg"];

    let block = sigil_quote!(Rust {
        pub type QuotedAlias = $T(map_ty);
        fn demo() {
            create_client(Config { very_long_host_name: "localhost", very_long_port_number: 8080 });
            create_client([very_long_first_item, very_long_second_item]);
            create_client(vec![very_long_first_item, very_long_second_item]);
            let items = vec![very_long_first_item, very_long_second_item];
            let zeros = vec![0; 10];
            let msg = format!("{}: {}", very_long_first_arg, very_long_second_arg);
            let updated = Config { very_long_host_name: "localhost", ..default_config };
            let Config { host, port }: Config = cfg;
            let single = (very_long_single_tuple_element,);
            let sized = std::mem::size_of::<VeryLongFirstType, VeryLongSecondType>();
            let parsed = parse::<VeryLongSingleTypeName>(input);
            let ok = Alpha < Beta && Gamma > Delta;
            let manual = call($W very_long_first_arg, $W very_long_second_arg);
            let looped_vec = vec![$for(a in &args; separator = ", ") { $L(*a) }];
            let looped_fmt = format!($S("{}: {}"), $for(a in &args; separator = ", ") { $L(*a) });
            Config { very_long_host_name: "localhost", very_long_port_number: 8080 }
        }
    })
    .unwrap();

    let file = FileSpec::builder_with("quoted.rs", lang)
        .add_code(block)
        .build()
        .unwrap();

    let rendered_40 = file.render(40).unwrap();
    assert!(
        rendered_40.contains(
            "pub type QuotedAlias = HashMap<\n    VeryLongKeyName,\n    VeryLongValueName,\n>;"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    create_client(Config {\n        very_long_host_name: \"localhost\",\n        very_long_port_number: 8080,\n    });"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    create_client([\n        very_long_first_item,\n        very_long_second_item,\n    ]);"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    create_client(vec![\n        very_long_first_item,\n        very_long_second_item,\n    ]);"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    let items = vec![\n        very_long_first_item,\n        very_long_second_item,\n    ];"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains("    let zeros = vec![0; 10];"),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    let msg = format!(\n        \"{}: {}\",\n        very_long_first_arg,\n        very_long_second_arg\n    );"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    let updated = Config {\n        very_long_host_name: \"localhost\",\n        ..default_config\n    };"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains("    let Config { host, port }: Config =\n        cfg;"),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains("    let single = (\n        very_long_single_tuple_element,\n    );"),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    let sized = std::mem::size_of::<\n        VeryLongFirstType,\n        VeryLongSecondType,\n    >();"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40
            .contains("    let parsed = parse::<\n        VeryLongSingleTypeName,\n    >(input);"),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains("Alpha < Beta && Gamma > Delta;"),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    let looped_vec = vec![\n        very_long_first_arg,\n        very_long_second_arg,\n    ];"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    let looped_fmt = format!(\n        \"{}: {}\",\n        very_long_first_arg,\n        very_long_second_arg\n    );"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    Config {\n        very_long_host_name: \"localhost\",\n        very_long_port_number: 8080,\n    }\n}"
        ),
        "{rendered_40}"
    );

    // At width 80, single-element tuple stays inline with its required trailing comma,
    // and manual `$W` keeps its explicit soft-break behavior without auto trailing comma.
    let rendered_80 = file.render(80).unwrap();
    assert!(
        rendered_80.contains("    let single = (very_long_single_tuple_element,);"),
        "{rendered_80}"
    );
    assert!(
        rendered_80.contains("    let manual = call( very_long_first_arg, very_long_second_arg);"),
        "{rendered_80}"
    );
}

#[test]
fn rust_quote_inline_comments_place_separators_before_suffixes_and_break_enclosing_groups() {
    let lang = Rust::new();
    let map_ty = TypeName::map(
        TypeName::primitive("VeryLongKeyName"),
        TypeName::primitive("VeryLongValueName"),
    );

    let after_comma = sigil_quote!(Rust {
        call(first_arg, $comment("first") second_arg);
    })
    .unwrap();
    let before_comma = sigil_quote!(Rust {
        call(first_arg $comment("first"), second_arg);
    })
    .unwrap();
    let rendered_after = after_comma.render_standalone(&lang, 80).unwrap();
    let rendered_before = before_comma.render_standalone(&lang, 80).unwrap();
    assert_eq!(rendered_after, rendered_before);
    assert_eq!(
        rendered_after,
        "call(\n    first_arg, // first\n    second_arg,\n);\n"
    );

    // Statement-level trailing comment ignores width and lands after `;`.
    let stmt = sigil_quote!(Rust {
        pub type Alias = $T(map_ty) $comment("very long trailing comment beyond width limit");
        let cfg = Config { host: "localhost", port: 8080 } $comment("struct note");
        let x = call(a, b) $comment("trailing comment well beyond forty columns");
        if ready {
            run();
        } else $comment("fallback") {
            stop();
        }
    })
    .unwrap();
    let rendered_stmt = FileSpec::builder_with("comments.rs", lang)
        .add_code(stmt)
        .build()
        .unwrap()
        .render(80)
        .unwrap();
    assert!(
        rendered_stmt.contains(
            "pub type Alias = HashMap<VeryLongKeyName, VeryLongValueName>; // very long trailing comment beyond width limit"
        ),
        "{rendered_stmt}"
    );
    assert!(
        rendered_stmt
            .contains("let cfg = Config { host: \"localhost\", port: 8080 }; // struct note"),
        "{rendered_stmt}"
    );
    assert!(
        rendered_stmt.contains("let x = call(a, b); // trailing comment well beyond forty columns"),
        "{rendered_stmt}"
    );
    assert!(
        rendered_stmt.contains("} else { // fallback"),
        "{rendered_stmt}"
    );
}

#[test]
fn rust_quote_closures_and_inline_braces_preserve_operators_and_match_arms() {
    let lang = Rust::new();
    let param = "item";
    let block = sigil_quote!(Rust {
        use std::collections::{BTreeMap, HashMap};
        let add = |a: i32, b: i32| -> i32 { a + b };
        let doubled: Vec<i32> = items.iter().map(|x| x * 2).collect();
        let moved = move |x: i32| x + 1;
        let empty = || 42;
        let curried = |x| |y| x + y;
        let interp = |$N(param)| $N(param) + 1;
        let flags = FLAG_A | FLAG_B | FLAG_C;
        let cond = first_flag || second_flag;
        let empty_cfg = Config {};
        match value {
            Some(1) | Some(2) => run(),
            | Some(3) | Some(4) => other(),
            _ => unreachable!(),
        }
    })
    .unwrap();

    let rendered = block.render_standalone(&lang, 100).unwrap();
    assert!(
        rendered.contains("use std::collections::{BTreeMap, HashMap};"),
        "{rendered}"
    );
    assert!(
        rendered.contains("let add = |a: i32, b: i32| -> i32 { a + b };"),
        "{rendered}"
    );
    assert!(
        rendered.contains("items.iter().map(|x| x * 2).collect();"),
        "{rendered}"
    );
    assert!(
        rendered.contains("let moved = move |x: i32| x + 1;"),
        "{rendered}"
    );
    assert!(rendered.contains("let empty = || 42;"), "{rendered}");
    assert!(
        rendered.contains("let curried = |x| |y| x + y;"),
        "{rendered}"
    );
    assert!(
        rendered.contains("let interp = |item| item + 1;"),
        "{rendered}"
    );
    assert!(
        rendered.contains("let flags = FLAG_A | FLAG_B | FLAG_C;"),
        "{rendered}"
    );
    assert!(
        rendered.contains("let cond = first_flag || second_flag;"),
        "{rendered}"
    );
    assert!(
        rendered.contains("let empty_cfg = Config {};"),
        "{rendered}"
    );
    assert!(
        rendered.contains("Some(1) | Some(2) => run(),"),
        "{rendered}"
    );
    assert!(
        rendered.contains("| Some(3) | Some(4) => other(),"),
        "{rendered}"
    );
}

#[test]
fn rust_quote_edge_cases_cover_multi_arg_slices_control_flow_patterns_attributes_and_mixed_loops() {
    let lang = Rust::new();
    let single_elem = ["only_tuple_item"];
    let items = ["very_long_first_item", "very_long_second_item"];

    let block = sigil_quote!(Rust {
        pub type Bytes = &'static [VeryLongSliceElementTypeName];
        pub type BoxedBytes = Box<[VeryLongSliceElementTypeName]>;
        pub type DynBox = Box<dyn VeryLongTraitName>;
        pub type ImplOpt = Option<impl VeryLongTraitName>;
        #[allow(very_long_lint_one, very_long_lint_two)]
        #[cfg(all(feature = "very_long_a", feature = "very_long_b"))]
        fn edge_cases() {
            create_client(env, Config { very_long_host_name: "localhost", very_long_port_number: 8080 });
            create_client(std::vec![very_long_first_item, very_long_second_item]);
            let std_items = std::vec![very_long_first_item, very_long_second_item];
            let single_arr = [very_long_single_array_element];
            let flag_expr = if a == FLAG { very_long_expression_name } else { 0 };
            let neg_expr = if !READY { very_long_call_name() } else { 0 };
            let variant = MyEnum::<T>::StructVariant { very_long_host_name: "localhost", very_long_port_number: 8080 };
            let single_tup = ($for(x in &single_elem; separator = ", ", trailing = single_elem.len() == 1) { $L(*x) });
            let pair_tup = ($for(x in &items; separator = ", ", trailing = items.len() == 1) { $L(*x) });
            call(very_long_first_arg, $for(a in &items; separator = ", ") { $L(*a) });
            let capped_fmt = format!($S("{}: {}"), $for(a in &items; separator = ", ", trailing = true) { $L(*a) });
            let curried_empty = || |x| x;
            let moved_curried_empty = move || |x| x;
            let hrtb = for<'a> |x: &'a str| x;
            let is_matched = matches!(value, | Some(1) | Some(2));
            let manual_cfg = Config { $W host: "localhost" };
            match value {
                | Config { host, port } => run(),
                Foo { a } | Bar { a } => other(),
                _ => unreachable!(),
            }
            MyEnum::<T>::StructVariant { very_long_host_name: "localhost", very_long_port_number: 8080 }
        }
    })
    .unwrap();

    let file = FileSpec::builder_with("edge_quote.rs", lang)
        .add_code(block)
        .build()
        .unwrap();

    let rendered_30 = file.render(30).unwrap();
    assert!(
        rendered_30.contains("pub type Bytes =\n    &'static [VeryLongSliceElementTypeName];"),
        "{rendered_30}"
    );
    assert!(
        rendered_30.contains("pub type BoxedBytes = Box<\n    [VeryLongSliceElementTypeName],\n>;"),
        "{rendered_30}"
    );
    assert!(
        rendered_30.contains("pub type DynBox = Box<\n    dyn VeryLongTraitName,\n>;"),
        "{rendered_30}"
    );
    assert!(
        rendered_30.contains("pub type ImplOpt = Option<\n    impl VeryLongTraitName,\n>;"),
        "{rendered_30}"
    );

    let rendered_40 = file.render(40).unwrap();
    assert!(
        rendered_40.contains("#[allow(very_long_lint_one, very_long_lint_two)]"),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains("#[cfg(all(feature = \"very_long_a\", feature = \"very_long_b\"))]"),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    create_client(\n        env,\n        Config {\n            very_long_host_name: \"localhost\",\n            very_long_port_number: 8080,\n        },\n    );"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    create_client(std::vec![\n        very_long_first_item,\n        very_long_second_item\n    ]);"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    let std_items = std::vec![\n        very_long_first_item,\n        very_long_second_item\n    ];"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains("    let single_arr =\n        [very_long_single_array_element];"),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    let flag_expr = if a == FLAG {\n        very_long_expression_name\n    } else {\n        0\n    };"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    let neg_expr = if !READY {\n        very_long_call_name()\n    } else {\n        0\n    };"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    let variant =\n        MyEnum::<T>::StructVariant {\n            very_long_host_name: \"localhost\",\n            very_long_port_number: 8080,\n        };"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains("    let single_tup = (only_tuple_item,);"),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    let pair_tup = (\n        very_long_first_item,\n        very_long_second_item,\n    );"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    call(\n        very_long_first_arg,\n        very_long_first_item,\n        very_long_second_item,\n    );"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    let capped_fmt = format!(\n        \"{}: {}\",\n        very_long_first_item,\n        very_long_second_item\n    );"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains("    let curried_empty = || |x| x;"),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains("    let moved_curried_empty = move || |x| x;"),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains("    let hrtb = for<'a> |x: &'a str| x;"),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    let is_matched = matches!(\n        value,\n        | Some(1) | Some(2)\n    );"
        ),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains("    let manual_cfg =\n        Config { host: \"localhost\"};"),
        "{rendered_40}"
    );
    assert!(
        rendered_40.contains(
            "    MyEnum::<T>::StructVariant {\n        very_long_host_name: \"localhost\",\n        very_long_port_number: 8080,\n    }\n}"
        ),
        "{rendered_40}"
    );

    let rendered_60 = file.render(60).unwrap();
    assert!(
        rendered_60.contains("        | Config { host, port } => run(),"),
        "{rendered_60}"
    );
    assert!(
        rendered_60.contains("        Foo { a } | Bar { a } => other(),"),
        "{rendered_60}"
    );
    assert!(
        rendered_60.contains("    let is_matched = matches!(value, | Some(1) | Some(2));"),
        "{rendered_60}"
    );
    assert!(
        rendered_60.contains("    let manual_cfg = Config { host: \"localhost\"};"),
        "{rendered_60}"
    );
}
