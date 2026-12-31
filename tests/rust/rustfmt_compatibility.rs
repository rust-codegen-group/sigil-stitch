use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Once;
use std::sync::atomic::{AtomicUsize, Ordering};

use sigil_stitch::lang::rust::Rust;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};

const WIDTHS: [usize; 4] = [40, 60, 80, 100];

struct TempRustfmtConfig {
    dir: PathBuf,
    config_path: PathBuf,
}

impl TempRustfmtConfig {
    fn create(lang: &Rust, width: usize) -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("sigil-stitch-rustfmt-{}-{id}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create temporary rustfmt config directory");
        let config_path = dir.join("rustfmt.toml");
        let indent_line = if lang.indent == "\t" {
            // sigil-stitch counts each tab as one display column across both renderer adapters.
            "hard_tabs = true\ntab_spaces = 1".to_owned()
        } else {
            format!("tab_spaces = {}", lang.indent.len().max(1))
        };
        let config = format!(
            "edition = \"2024\"\nmax_width = {width}\nnewline_style = \"Unix\"\n{indent_line}\n"
        );
        std::fs::write(&config_path, config).expect("write temporary rustfmt.toml");
        Self { dir, config_path }
    }
}

impl Drop for TempRustfmtConfig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn assert_rustfmt_fixed_point(source: &str, filename: &str, width: usize, lang: &Rust) {
    static CHECK_VERSION: Once = Once::new();
    CHECK_VERSION.call_once(|| {
        let version = Command::new("rustfmt")
            .arg("--version")
            .output()
            .expect("rustfmt must be installed to run the Rust oracle");
        assert!(
            version.status.success(),
            "rustfmt --version failed: {version:?}"
        );
    });

    let cfg = TempRustfmtConfig::create(lang, width);
    let mut child = Command::new("rustfmt")
        .arg("--config-path")
        .arg(&cfg.config_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn rustfmt oracle");
    child
        .stdin
        .take()
        .expect("rustfmt stdin pipe")
        .write_all(source.as_bytes())
        .expect("write source to rustfmt stdin");
    let output = child.wait_with_output().expect("wait for rustfmt");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let formatted = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stderr.is_empty(),
        "rustfmt failed on {filename} at width {width} (status={:?}):\nstderr:\n{stderr}\ninput:\n{source}",
        output.status
    );
    assert_eq!(
        formatted, source,
        "rustfmt changed {filename} at width {width}:\n--- expected (generated) ---\n{source}\n--- rustfmt output ---\n{formatted}"
    );
}

fn assert_rustfmt_file(file: &FileSpec, lang: &Rust, widths: &[usize]) {
    for &width in widths {
        let rendered = file.render(width).unwrap();
        assert_rustfmt_fixed_point(&rendered, file.filename(), width, lang);
    }
}

#[test]
#[ignore = "requires rustfmt (Edition 2024); run scripts/check-rustfmt-rust.sh"]
fn type_names_and_type_aliases_are_rustfmt_fixed_points() {
    let lang = Rust::new();

    let map_ty = TypeName::map(
        TypeName::primitive("VeryLongKeyName"),
        TypeName::primitive("VeryLongValueName"),
    );
    let result_ty = TypeName::application(
        TypeName::primitive("Result"),
        vec![
            TypeArgument::Single(TypeName::primitive("VeryLongOkType")),
            TypeArgument::Single(TypeName::primitive("VeryLongErrType")),
        ],
    );
    let nested_generic = TypeName::array(TypeName::optional(map_ty.clone()));
    let tuple_pair = TypeName::tuple(vec![
        TypeName::primitive("VeryLongFirstElem"),
        TypeName::primitive("VeryLongSecondElem"),
    ]);
    let tuple_single = TypeName::tuple(vec![TypeName::primitive("VeryLongSingleElem")]);
    let callable_ty = TypeName::callable(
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
        vec![TypeName::primitive("VeryLongReturnType")],
    );
    let impl_trait_ty = TypeName::impl_trait(vec![
        TypeName::primitive("VeryLongFirstTrait"),
        TypeName::primitive("VeryLongSecondTrait"),
        TypeName::primitive("Send"),
        TypeName::primitive("Sync"),
    ]);
    let dyn_trait_ty = TypeName::dyn_trait(vec![
        TypeName::primitive("VeryLongFirstTrait"),
        TypeName::primitive("VeryLongSecondTrait"),
        TypeName::primitive("'static"),
    ]);

    let file = FileSpec::builder_with("aliases.rs", lang.clone())
        .add_type(
            TypeSpec::builder("Short", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(map_ty.clone())
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("VeryLongAliasNameHere", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(map_ty)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("ResultAlias", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(result_ty)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("NestedGeneric", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(nested_generic)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("ShortOpt", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::optional(TypeName::primitive(
                    "MediumInnerTypeName",
                )))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("OptUnit", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::optional(TypeName::tuple(Vec::new())))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("VecUnit", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::array(TypeName::tuple(Vec::new())))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("OptConstPtr", TypeKind::TypeAlias)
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
            TypeSpec::builder("TuplePair", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(tuple_pair)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("TupleSingle", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(tuple_single)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Fn", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(callable_ty)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("ImplBounds", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(impl_trait_ty)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("DynBounds", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(dyn_trait_ty)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("GenericAlias", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .add_generic_param(GenericParamSpec::single("VeryLongFirstParam").unwrap())
                .add_generic_param(GenericParamSpec::single("VeryLongSecondParam").unwrap())
                .extends(TypeName::map(
                    TypeName::parameter("VeryLongFirstParam"),
                    TypeName::parameter("VeryLongSecondParam"),
                ))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    assert_rustfmt_file(&file, &lang, &WIDTHS);
}

#[test]
#[ignore = "requires rustfmt (Edition 2024); run scripts/check-rustfmt-rust.sh"]
fn functions_generics_and_where_clauses_are_rustfmt_fixed_points() {
    let lang = Rust::new();
    let todo_body = CodeBlock::of("todo!()", ()).unwrap();

    let result_ty = TypeName::application(
        TypeName::primitive("Result"),
        vec![
            TypeArgument::Single(TypeName::primitive("VeryLongOkType")),
            TypeArgument::Single(TypeName::primitive("VeryLongErrType")),
        ],
    );

    let service_trait = TypeSpec::builder("Service", TypeKind::Trait)
        .visibility(Visibility::Public)
        .add_generic_param(
            GenericParamSpec::single("T")
                .unwrap()
                .with_bound(TypeName::primitive("VeryLongFirstTrait"))
                .unwrap()
                .with_bound(TypeName::primitive("VeryLongSecondTrait"))
                .unwrap(),
        )
        .add_generic_param(
            GenericParamSpec::single("U")
                .unwrap()
                .with_bound(TypeName::primitive("Clone"))
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("handle")
                .add_param(ParameterSpec::new("&self", TypeName::primitive("")).unwrap())
                .add_param(
                    ParameterSpec::new("first_req", TypeName::primitive("VeryLongFirstReq"))
                        .unwrap(),
                )
                .add_param(
                    ParameterSpec::new("second_req", TypeName::primitive("VeryLongSecondReq"))
                        .unwrap(),
                )
                .returns(vec![result_ty.clone()])
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("handle_where")
                .add_generic_param(GenericParamSpec::single("V").unwrap())
                .add_param(ParameterSpec::new("&self", TypeName::primitive("")).unwrap())
                .add_param(ParameterSpec::new("item", TypeName::parameter("V")).unwrap())
                .returns(vec![TypeName::parameter("V")])
                .add_where_constraint(
                    TypeName::parameter("V"),
                    vec![
                        TypeName::primitive("VeryLongFirstTrait"),
                        TypeName::primitive("VeryLongSecondTrait"),
                    ],
                )
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("handle_where_unit")
                .add_generic_param(
                    GenericParamSpec::single("V")
                        .unwrap()
                        .with_bound(TypeName::primitive("Clone"))
                        .unwrap(),
                )
                .add_param(ParameterSpec::new("&self", TypeName::primitive("")).unwrap())
                .add_param(ParameterSpec::new("first_item", TypeName::parameter("V")).unwrap())
                .add_param(ParameterSpec::new("second_item", TypeName::parameter("V")).unwrap())
                .add_where_constraint(TypeName::parameter("V"), vec![TypeName::primitive("Send")])
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let file = FileSpec::builder_with("functions.rs", lang.clone())
        .add_function(
            FunSpec::builder("short")
                .visibility(Visibility::Public)
                .add_param(ParameterSpec::new("a", TypeName::primitive("i32")).unwrap())
                .add_param(ParameterSpec::new("b", TypeName::primitive("i32")).unwrap())
                .returns(vec![TypeName::primitive("i32")])
                .body(CodeBlock::of("a + b", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_function(
            FunSpec::builder("one_long_param")
                .visibility(Visibility::Public)
                .add_param(
                    ParameterSpec::new("first_param", TypeName::primitive("VeryLongParamType"))
                        .unwrap(),
                )
                .returns(vec![TypeName::primitive("VeryLongReturnType")])
                .body(todo_body.clone())
                .build()
                .unwrap(),
        )
        .add_function(
            FunSpec::builder("no_params_return")
                .visibility(Visibility::Public)
                .returns(vec![result_ty.clone()])
                .body(todo_body.clone())
                .build()
                .unwrap(),
        )
        .add_function(
            FunSpec::builder("generic_no_params")
                .visibility(Visibility::Public)
                .add_generic_param(
                    GenericParamSpec::single("T")
                        .unwrap()
                        .with_bound(TypeName::primitive("VeryLongFirstTrait"))
                        .unwrap()
                        .with_bound(TypeName::primitive("VeryLongSecondTrait"))
                        .unwrap(),
                )
                .returns(vec![TypeName::primitive("VeryLongReturnType")])
                .body(todo_body.clone())
                .build()
                .unwrap(),
        )
        .add_function(
            FunSpec::builder("process_records")
                .visibility(Visibility::Public)
                .is_async()
                .add_generic_param(GenericParamSpec::lifetime("'a").unwrap())
                .add_generic_param(
                    GenericParamSpec::lifetime("'b")
                        .unwrap()
                        .with_bound(TypeName::primitive("'a"))
                        .unwrap(),
                )
                .add_generic_param(
                    GenericParamSpec::single("T")
                        .unwrap()
                        .with_bound(TypeName::primitive("VeryLongFirstTrait"))
                        .unwrap()
                        .with_bound(TypeName::primitive("VeryLongSecondTrait"))
                        .unwrap(),
                )
                .add_generic_param(
                    GenericParamSpec::single("U")
                        .unwrap()
                        .with_bound(TypeName::primitive("Clone"))
                        .unwrap()
                        .with_bound(TypeName::primitive("Debug"))
                        .unwrap(),
                )
                .add_param(
                    ParameterSpec::new(
                        "first",
                        TypeName::reference_with_lifetime(TypeName::parameter("T"), "'a"),
                    )
                    .unwrap(),
                )
                .add_param(
                    ParameterSpec::new(
                        "second",
                        TypeName::reference_with_lifetime(TypeName::parameter("U"), "'b"),
                    )
                    .unwrap(),
                )
                .returns(vec![TypeName::application(
                    TypeName::primitive("Result"),
                    vec![
                        TypeArgument::Single(TypeName::map(
                            TypeName::parameter("T"),
                            TypeName::parameter("U"),
                        )),
                        TypeArgument::Single(TypeName::primitive("VeryLongErrorType")),
                    ],
                )])
                .add_where_constraint(
                    TypeName::parameter("T"),
                    vec![
                        TypeName::primitive("VeryLongThirdTrait"),
                        TypeName::primitive("Send"),
                        TypeName::primitive("Sync"),
                    ],
                )
                .add_where_constraint(
                    TypeName::parameter("U"),
                    vec![TypeName::primitive("Default")],
                )
                .body(todo_body.clone())
                .build()
                .unwrap(),
        )
        .add_function(
            FunSpec::builder("process_without_return")
                .visibility(Visibility::Public)
                .add_generic_param(
                    GenericParamSpec::single("T")
                        .unwrap()
                        .with_bound(TypeName::primitive("Clone"))
                        .unwrap(),
                )
                .add_generic_param(
                    GenericParamSpec::single("U")
                        .unwrap()
                        .with_bound(TypeName::primitive("Debug"))
                        .unwrap(),
                )
                .add_param(ParameterSpec::new("first_item", TypeName::parameter("T")).unwrap())
                .add_param(ParameterSpec::new("second_item", TypeName::parameter("U")).unwrap())
                .add_where_constraint(TypeName::parameter("T"), vec![TypeName::primitive("Send")])
                .body(todo_body.clone())
                .build()
                .unwrap(),
        )
        .add_function(
            FunSpec::builder("process_plain_where_no_ret")
                .visibility(Visibility::Public)
                .add_param(ParameterSpec::new("first_item", TypeName::primitive("String")).unwrap())
                .add_param(
                    ParameterSpec::new("second_item", TypeName::primitive("String")).unwrap(),
                )
                .add_where_constraint(
                    TypeName::primitive("String"),
                    vec![TypeName::primitive("Clone")],
                )
                .body(todo_body)
                .build()
                .unwrap(),
        )
        .add_type(service_trait)
        .build()
        .unwrap();

    assert_rustfmt_file(&file, &lang, &WIDTHS);
}

#[test]
#[ignore = "requires rustfmt (Edition 2024); run scripts/check-rustfmt-rust.sh"]
fn structs_enums_newtypes_traits_and_impls_are_rustfmt_fixed_points() {
    let lang = Rust::new();

    let map_ty = TypeName::map(
        TypeName::primitive("VeryLongKeyName"),
        TypeName::primitive("VeryLongValueName"),
    );

    let generic_struct = TypeSpec::builder("GenericStruct", TypeKind::Struct)
        .visibility(Visibility::Public)
        .add_generic_param(GenericParamSpec::lifetime("'a").unwrap())
        .add_generic_param(
            GenericParamSpec::single("T")
                .unwrap()
                .with_bound(TypeName::primitive("VeryLongFirstTrait"))
                .unwrap()
                .with_bound(TypeName::primitive("VeryLongSecondTrait"))
                .unwrap(),
        )
        .add_generic_param(
            GenericParamSpec::single("U")
                .unwrap()
                .with_bound(TypeName::primitive("Clone"))
                .unwrap(),
        )
        .add_where_constraint(TypeName::parameter("T"), vec![TypeName::primitive("Debug")])
        .add_field(
            FieldSpec::builder(
                "opt_leaf",
                TypeName::optional(TypeName::primitive("VeryLongInnerType")),
            )
            .visibility(Visibility::Public)
            .build()
            .unwrap(),
        )
        .add_field(
            FieldSpec::builder("opt_map", TypeName::optional(map_ty.clone()))
                .visibility(Visibility::Public)
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder(
                "borrowed",
                TypeName::reference_with_lifetime(TypeName::parameter("T"), "'a"),
            )
            .visibility(Visibility::Public)
            .build()
            .unwrap(),
        )
        .add_field(
            FieldSpec::builder("extra", TypeName::parameter("U"))
                .visibility(Visibility::Public)
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("borrowed")
                .visibility(Visibility::Public)
                .add_param(ParameterSpec::new("&self", TypeName::primitive("")).unwrap())
                .returns(vec![TypeName::reference_with_lifetime(
                    TypeName::parameter("T"),
                    "'a",
                )])
                .body(CodeBlock::of("self.borrowed", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let pair_struct = TypeSpec::builder("Pair", TypeKind::Struct)
        .visibility(Visibility::Public)
        .add_generic_param(
            GenericParamSpec::single("T")
                .unwrap()
                .with_bound(TypeName::primitive("Clone"))
                .unwrap()
                .with_bound(TypeName::primitive("Send"))
                .unwrap(),
        )
        .add_generic_param(
            GenericParamSpec::single("U")
                .unwrap()
                .with_bound(TypeName::primitive("Debug"))
                .unwrap()
                .with_bound(TypeName::primitive("Sync"))
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("first", TypeName::parameter("T"))
                .visibility(Visibility::Public)
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("second", TypeName::parameter("U"))
                .visibility(Visibility::Public)
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("first")
                .visibility(Visibility::Public)
                .add_param(ParameterSpec::new("&self", TypeName::primitive("")).unwrap())
                .returns(vec![TypeName::reference(TypeName::parameter("T"))])
                .body(CodeBlock::of("&self.first", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let newtype_wrap = TypeSpec::builder("NewtypeWrap", TypeKind::Newtype)
        .visibility(Visibility::Public)
        .add_generic_param(
            GenericParamSpec::single("T")
                .unwrap()
                .with_bound(TypeName::primitive("VeryLongFirstTrait"))
                .unwrap()
                .with_bound(TypeName::primitive("VeryLongSecondTrait"))
                .unwrap(),
        )
        .extends(map_ty)
        .build()
        .unwrap();

    let newtype_where = TypeSpec::builder("NewtypeWhere", TypeKind::Newtype)
        .visibility(Visibility::Public)
        .add_generic_param(GenericParamSpec::single("T").unwrap())
        .add_generic_param(GenericParamSpec::single("U").unwrap())
        .add_where_constraint(
            TypeName::parameter("T"),
            vec![TypeName::primitive("Clone"), TypeName::primitive("Send")],
        )
        .add_where_constraint(TypeName::parameter("U"), vec![TypeName::primitive("Debug")])
        .extends(TypeName::primitive("VeryLongInnerTypeName"))
        .build()
        .unwrap();

    let message_enum = TypeSpec::builder("Message", TypeKind::Enum)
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
        .add_variant(EnumVariantSpec::new("Unit").unwrap())
        .add_variant(
            EnumVariantSpec::builder("Pair")
                .positional_payload(TypeName::primitive("FirstPayloadType"))
                .positional_payload(TypeName::primitive("SecondPayloadType"))
                .build()
                .unwrap(),
        )
        .add_variant(
            EnumVariantSpec::builder("Record")
                .record_payload_field(
                    FieldSpec::builder("very_long_first_field", TypeName::primitive("String"))
                        .build()
                        .unwrap(),
                )
                .record_payload_field(
                    FieldSpec::builder("second_field", TypeName::parameter("T"))
                        .build()
                        .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let empty_struct = TypeSpec::builder("EmptyStruct", TypeKind::Struct)
        .visibility(Visibility::Public)
        .build()
        .unwrap();
    let empty_where = TypeSpec::builder("EmptyWhere", TypeKind::Struct)
        .visibility(Visibility::Public)
        .add_generic_param(GenericParamSpec::single("T").unwrap())
        .add_where_constraint(TypeName::parameter("T"), vec![TypeName::primitive("Clone")])
        .build()
        .unwrap();
    let empty_enum = TypeSpec::builder("EmptyEnum", TypeKind::Enum)
        .visibility(Visibility::Public)
        .build()
        .unwrap();
    let empty_trait = TypeSpec::builder("EmptyTrait", TypeKind::Trait)
        .visibility(Visibility::Public)
        .build()
        .unwrap();
    let empty_trait_long_gen = TypeSpec::builder("EmptyTraitLongGen", TypeKind::Trait)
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
        .unwrap();
    let empty_trait_where = TypeSpec::builder("EmptyTraitWhere", TypeKind::Trait)
        .visibility(Visibility::Public)
        .add_generic_param(GenericParamSpec::single("T").unwrap())
        .add_where_constraint(TypeName::parameter("T"), vec![TypeName::primitive("Clone")])
        .build()
        .unwrap();
    let empty_trait_where_long_gen = TypeSpec::builder("EmptyTraitWhereLongGen", TypeKind::Trait)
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
        .add_where_constraint(TypeName::parameter("T"), vec![TypeName::primitive("Clone")])
        .build()
        .unwrap();
    let long_impl_target = TypeSpec::builder("VeryLongStructName", TypeKind::Struct)
        .visibility(Visibility::Public)
        .add_generic_param(GenericParamSpec::single("VeryLongParam1").unwrap())
        .add_generic_param(GenericParamSpec::single("VeryLongParam2").unwrap())
        .add_field(
            FieldSpec::builder("first", TypeName::parameter("VeryLongParam1"))
                .visibility(Visibility::Public)
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("second", TypeName::parameter("VeryLongParam2"))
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
    let long_impl_where_target = TypeSpec::builder("VeryLongWhereStruct", TypeKind::Struct)
        .visibility(Visibility::Public)
        .add_generic_param(GenericParamSpec::single("VeryLongParam1").unwrap())
        .add_generic_param(GenericParamSpec::single("VeryLongParam2").unwrap())
        .add_where_constraint(
            TypeName::parameter("VeryLongParam1"),
            vec![TypeName::primitive("Clone")],
        )
        .add_field(
            FieldSpec::builder("first", TypeName::parameter("VeryLongParam1"))
                .visibility(Visibility::Public)
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("second", TypeName::parameter("VeryLongParam2"))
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

    let file = FileSpec::builder_with("declarations.rs", lang.clone())
        .add_type(generic_struct)
        .add_type(pair_struct)
        .add_type(newtype_wrap)
        .add_type(newtype_where)
        .add_type(message_enum)
        .add_type(empty_struct)
        .add_type(empty_where)
        .add_type(empty_enum)
        .add_type(empty_trait)
        .add_type(empty_trait_long_gen)
        .add_type(empty_trait_where)
        .add_type(empty_trait_where_long_gen)
        .add_type(long_impl_target)
        .add_type(long_impl_where_target)
        .build()
        .unwrap();

    assert_rustfmt_file(&file, &lang, &WIDTHS);
}

#[test]
#[ignore = "requires rustfmt (Edition 2024); run scripts/check-rustfmt-rust.sh"]
fn closed_sums_are_rustfmt_fixed_points() {
    let lang = Rust::new();

    let outcome = ClosedSumSpec::builder("Outcome")
        .visibility(Visibility::Public)
        .add_generic_param(GenericParamSpec::lifetime("'a").unwrap())
        .add_generic_param(
            GenericParamSpec::single("T")
                .unwrap()
                .with_bound(TypeName::primitive("VeryLongFirstTrait"))
                .unwrap()
                .with_bound(TypeName::primitive("VeryLongSecondTrait"))
                .unwrap(),
        )
        .add_where_constraint(
            TypeName::parameter("T"),
            vec![TypeName::primitive("Send"), TypeName::primitive("Sync")],
        )
        .add_where_constraint(
            TypeName::primitive("'a"),
            vec![TypeName::primitive("'static")],
        )
        .add_case(ClosedSumCaseSpec::unit("Pending").unwrap())
        .add_case(
            ClosedSumCaseSpec::builder("Pair")
                .positional_payload(TypeName::reference_with_lifetime(
                    TypeName::parameter("T"),
                    "'a",
                ))
                .positional_payload(TypeName::primitive("SecondPayloadType"))
                .build()
                .unwrap(),
        )
        .add_case(
            ClosedSumCaseSpec::builder("Detailed")
                .record_field(
                    FieldSpec::builder("very_long_detail_message", TypeName::primitive("String"))
                        .build()
                        .unwrap(),
                )
                .record_field(
                    FieldSpec::builder("payload", TypeName::parameter("T"))
                        .build()
                        .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let empty_sum = ClosedSumSpec::builder("NeverEvent")
        .visibility(Visibility::Public)
        .build()
        .unwrap();

    let file = FileSpec::builder_with("closed_sums.rs", lang.clone())
        .add_closed_sum(outcome)
        .add_closed_sum(empty_sum)
        .build()
        .unwrap();

    assert_rustfmt_file(&file, &lang, &WIDTHS);
}

#[test]
#[ignore = "requires rustfmt (Edition 2024); run scripts/check-rustfmt-rust.sh"]
fn imports_and_indent_variants_are_rustfmt_fixed_points() {
    let configs = [
        Rust::new(),
        Rust::new().with_indent("  "),
        Rust::new().with_indent("\t"),
    ];

    for lang in configs {
        let import_only = FileSpec::builder_with("imports_only.rs", lang.clone())
            .add_import(ImportSpec::named("std::collections", "BTreeMap"))
            .add_import(ImportSpec::named("std::collections", "HashMap"))
            .add_import(ImportSpec::named("std::collections", "HashSet"))
            .add_import(ImportSpec::named("std::collections", "VecDeque"))
            .add_import(ImportSpec::named("std::fmt", "Display"))
            .add_import(ImportSpec::named("serde", "Deserialize"))
            .add_import(ImportSpec::named("serde", "Serialize"))
            .add_import(ImportSpec::named("crate", "Config"))
            .add_import(ImportSpec::named("super", "Parent"))
            .add_import(ImportSpec::named("self", "Local"))
            .add_import(ImportSpec::named("crate::mod10", "Foo"))
            .add_import(ImportSpec::named("crate::mod2", "Bar"))
            .add_import(ImportSpec::named("crate::alpha", "alpha"))
            .add_import(ImportSpec::named("crate::alpha", "Beta"))
            .add_import(ImportSpec::named("crate::alpha", "Item10"))
            .add_import(ImportSpec::named("crate::alpha", "Item2"))
            .add_import(ImportSpec::named("crate::alpha", "self"))
            .add_import(ImportSpec::named_as(
                "crate::very::long::module::path",
                "FirstVeryLongItem",
                "FirstAlias",
            ))
            .add_import(ImportSpec::named(
                "crate::very::long::module::path",
                "SecondVeryLongItem",
            ))
            .add_import(ImportSpec::named(
                "crate::very::long::module::path",
                "ThirdVeryLongItem",
            ))
            .build()
            .unwrap();
        assert_rustfmt_file(&import_only, &lang, &[40, 41, 60, 80, 100]);

        let with_items = FileSpec::builder_with("configured.rs", lang.clone())
            .add_type(
                TypeSpec::builder("Repository", TypeKind::Struct)
                    .visibility(Visibility::Public)
                    .add_generic_param(
                        GenericParamSpec::single("T")
                            .unwrap()
                            .with_bound(TypeName::primitive("VeryLongFirstTrait"))
                            .unwrap()
                            .with_bound(TypeName::primitive("VeryLongSecondTrait"))
                            .unwrap(),
                    )
                    .add_where_constraint(
                        TypeName::parameter("T"),
                        vec![TypeName::primitive("Clone")],
                    )
                    .add_field(
                        FieldSpec::builder(
                            "items",
                            TypeName::map(
                                TypeName::importable("std::string", "String"),
                                TypeName::parameter("T"),
                            ),
                        )
                        .visibility(Visibility::Public)
                        .build()
                        .unwrap(),
                    )
                    .add_method(
                        FunSpec::builder("get")
                            .visibility(Visibility::Public)
                            .add_param(
                                ParameterSpec::new("&self", TypeName::primitive("")).unwrap(),
                            )
                            .add_param(
                                ParameterSpec::new("key", TypeName::primitive("&str")).unwrap(),
                            )
                            .returns(vec![TypeName::optional(TypeName::reference(
                                TypeName::parameter("T"),
                            ))])
                            .body(CodeBlock::of("self.items.get(key)", ()).unwrap())
                            .build()
                            .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();
        assert_rustfmt_file(&with_items, &lang, &[60, 80, 100]);
    }
}

#[test]
#[ignore = "requires rustfmt (Edition 2024); run scripts/check-rustfmt-rust.sh"]
fn quoted_rust_groups_hugging_macros_generics_and_closures_are_rustfmt_fixed_points() {
    let lang = Rust::new();
    let map_ty = TypeName::map(
        TypeName::primitive("VeryLongKeyName"),
        TypeName::primitive("VeryLongValueName"),
    );
    let args = ["first_arg.clone()", "second_arg.clone()"];
    let fields = [
        ("very_long_host_name", "localhost"),
        ("very_long_port_number", "8080"),
        ("very_long_region_name", "us-east-1"),
    ];
    let items = ["very_long_first_item", "very_long_second_item"];

    let single_elem = ["only_tuple_item"];
    let body = sigil_quote!(Rust {
        call(first_arg.clone(), second_arg.clone());
        create_client(Config { very_long_host_name: "localhost", very_long_port_number: 8080, very_long_region_name: "us-east-1" });
        create_client(env, Config { very_long_host_name: "localhost", very_long_port_number: 8080, very_long_region_name: "us-east-1" });
        create_client([very_long_first_item, very_long_second_item]);
        create_client(vec![very_long_first_item, very_long_second_item]);
        create_client(std::vec![very_long_first_item, very_long_second_item]);
        let items = vec![very_long_first_item, very_long_second_item];
        let std_items = std::vec![very_long_first_item, very_long_second_item];
        let zeros = vec![0; 10];
        let msg = format!("{}: {}", very_long_first_arg, very_long_second_arg);
        assert_eq!(very_long_left_expression, very_long_right_expression);
        let pt = Pt { x: 1 };
        let cfg = Config { very_long_host_name: "localhost", very_long_port_number: 8080, very_long_region_name: "us-east-1" };
        let updated = Config { very_long_host_name: "localhost", very_long_port_number: 8080, ..very_long_default_config };
        let variant = MyEnum::<T>::StructVariant { very_long_host_name: "localhost", very_long_port_number: 8080, very_long_region_name: "us-east-1" };
        let Config { host, port, .. } = cfg;
        let pair = (very_long_first_item, very_long_second_item);
        let single = (very_long_single_tuple_element,);
        let single_loop = ($for(x in &single_elem; separator = ", ", trailing = single_elem.len() == 1) { $L(*x) });
        let pair_loop = ($for(x in &items; separator = ", ", trailing = items.len() == 1) { $L(*x) });
        let arr = [very_long_first_element, very_long_second_element];
        let single_arr = [only_element];
        let matrix = [0; 16];
        let sized = std::mem::size_of::<VeryLongFirstType, VeryLongSecondType>();
        let parsed = parse::<VeryLongSingleTypeName>(input);
        let very_long_variable_name = VeryLongTypeName::new();
        let sum = |a: i32, b: i32| a + b;
        let mapped = items.map(|x| x * 2);
        let empty = || 42;
        let curried_empty = || |x| x;
        let moved = move |x: i32| x + 1;
        let hrtb = for<'a> |x: &'a str| x;
        let flags = FLAG_A | FLAG_B;
        let cond = first_flag || second_flag;
        let ok = Alpha < Beta && Gamma > Delta;
        let matched = matches!(val, Some(1) | Some(2));
        call($for(a in &args; separator = ", ") { $L(*a) });
        call(first, $for(a in &args; separator = ", ") { $L(*a) });
        let built = vec![$for(item in &items; separator = ", ") { $L(*item) }];
        let formatted = format!($S("{}: {}"), $for(item in &items; separator = ", ", trailing = true) { $L(*item) });
        let dynamic_cfg = Config { $for((k, v) in &fields; separator = ", ") { $N(*k): $S(*v) } };
        Config { very_long_host_name: "localhost", very_long_port_number: 8080, very_long_region_name: "us-east-1" }
    })
    .unwrap();

    let quoted_alias = sigil_quote!(Rust {
        pub type QuotedAlias = $T(map_ty);
        pub type Bytes = &'static [SliceElement];
        pub type DynBox = Box<dyn VeryLongTraitName>;
        pub type ImplOpt = Option<impl VeryLongTraitName>;
    })
    .unwrap();

    let demo = FunSpec::builder("demo")
        .visibility(Visibility::Public)
        .returns(vec![TypeName::primitive("Config")])
        .body(body)
        .build()
        .unwrap();

    let file = FileSpec::builder_with("quoted_rust.rs", lang.clone())
        .add_code(quoted_alias)
        .add_function(demo)
        .build()
        .unwrap();

    assert_rustfmt_file(&file, &lang, &[40, 80, 100]);

    // Verify exact `quote_closure.rs` expressions as rustfmt fixed points at standard widths.
    let closures_body = sigil_quote!(Rust {
        let add = |a: i32, b: i32| -> i32 { a + b };
        let result: Vec<i32> = items.iter().map(|x| x * 2).collect();
    })
    .unwrap();
    let closures_file = FileSpec::builder_with("quoted_closures.rs", lang.clone())
        .add_function(
            FunSpec::builder("closures")
                .visibility(Visibility::Public)
                .body(closures_body)
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    assert_rustfmt_file(&closures_file, &lang, &[80, 100]);
}

#[test]
#[ignore = "requires rustfmt (Edition 2024); run scripts/check-rustfmt-rust.sh"]
fn quoted_rust_inline_comments_are_rustfmt_fixed_points() {
    let map_ty = TypeName::map(
        TypeName::primitive("VeryLongKeyName"),
        TypeName::primitive("VeryLongValueName"),
    );

    for lang in [
        Rust::new(),
        Rust::new().with_indent("  "),
        Rust::new().with_indent("\t"),
    ] {
        let alias = sigil_quote!(Rust {
            pub type CommentedAlias = $T(map_ty.clone()) $comment("trailing alias note");
        })
        .unwrap();

        let body = sigil_quote!(Rust {
            let x = call(first_arg, second_arg) $comment("trailing comment beyond width limit");
            let y = call(first_arg, $comment("first comment") second_arg);
            let z = call(first_arg $comment("first comment"), second_arg);
            let cfg = Config { host: "localhost", $comment("host comment") port: 8080 };
            let items = vec![first_item, $comment("first item") second_item];
            let msg = format!("{}: {}", first_arg, $comment("first arg") second_arg);
        })
        .unwrap();

        let demo = FunSpec::builder("commented")
            .visibility(Visibility::Public)
            .body(body)
            .build()
            .unwrap();

        let file = FileSpec::builder_with("quoted_comments.rs", lang.clone())
            .add_code(alias)
            .add_function(demo)
            .build()
            .unwrap();

        assert_rustfmt_file(&file, &lang, &[40, 60, 80, 100]);
    }
}
