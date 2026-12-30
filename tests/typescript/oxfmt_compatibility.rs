use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;
use std::sync::atomic::{AtomicUsize, Ordering};

use sigil_stitch::lang::RendererLang;
use sigil_stitch::lang::typescript::TypeScript;
use sigil_stitch::prelude::*;

const WIDTHS: [usize; 3] = [40, 80, 100];

struct TempOxfmtCase {
    dir: PathBuf,
    config_path: PathBuf,
    source_path: PathBuf,
}

impl TempOxfmtCase {
    fn create(source: &str, filename: &str, lang: &TypeScript, width: usize) -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("sigil-stitch-oxfmt-{}-{id}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create temporary oxfmt directory");
        let file_name = Path::new(filename)
            .file_name()
            .expect("oxfmt fixture filename must have a basename");
        let config_path = dir.join("oxfmtrc.json");
        let source_path = dir.join(file_name);
        let use_tabs = lang.indent == "\t";
        let tab_width = if use_tabs {
            2
        } else {
            lang.indent.len().max(1)
        };
        let single_quote = lang.render_string_literal("a").starts_with('\'');
        let config = serde_json::json!({
            "printWidth": width,
            "tabWidth": tab_width,
            "useTabs": use_tabs,
            "semi": lang.uses_semicolons,
            "singleQuote": single_quote,
            "trailingComma": "all",
        });
        std::fs::write(&config_path, config.to_string()).expect("write temporary oxfmt config");
        std::fs::write(&source_path, source).expect("write temporary TypeScript source");
        Self {
            dir,
            config_path,
            source_path,
        }
    }
}

impl Drop for TempOxfmtCase {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn oxfmt_command() -> Command {
    match std::env::var("SIGIL_STITCH_OXFMT_RUNNER").as_deref() {
        Ok("vpx") => {
            let mut command = Command::new("vpx");
            command.args(["--silent", "oxfmt@0.85.0"]);
            command
        }
        Ok("npx") => {
            let mut command = Command::new("npx");
            command
                .env("NPM_CONFIG_LOGLEVEL", "silent")
                .args(["--quiet", "-y", "oxfmt@0.85.0"]);
            command
        }
        Ok(other) => panic!("unsupported SIGIL_STITCH_OXFMT_RUNNER value: {other:?}"),
        Err(_) => {
            if std::env::var_os("SIGIL_STITCH_OXFMT_NPX").is_some() {
                let mut command = Command::new("npx");
                command.env("NPM_CONFIG_LOGLEVEL", "silent").args([
                    "--quiet",
                    "-y",
                    "oxfmt@0.85.0",
                ]);
                command
            } else {
                Command::new("oxfmt")
            }
        }
    }
}

fn assert_oxfmt_fixed_point(source: &str, filename: &str, width: usize, lang: &TypeScript) {
    static CHECK_VERSION: Once = Once::new();
    CHECK_VERSION.call_once(|| {
        let version = oxfmt_command()
            .arg("--version")
            .output()
            .expect("the pinned Oxfmt 0.85.0 oracle must be installed");
        assert!(
            version.status.success(),
            "oxfmt --version failed: {version:?}"
        );
        let version = String::from_utf8_lossy(&version.stdout);
        assert_eq!(
            version.trim(),
            "Version: 0.85.0",
            "unexpected Oxfmt oracle version; install oxfmt 0.85.0 or set SIGIL_STITCH_OXFMT_RUNNER=vpx|npx"
        );
    });

    // Use file-based `--write` mode rather than `--stdin-filepath` so both
    // the standalone Rust binary (built without the `napi` feature) and the
    // JS-wrapped npm CLI accept the exact same invocation.
    let case = TempOxfmtCase::create(source, filename, lang, width);
    let output = oxfmt_command()
        .arg("-c")
        .arg(&case.config_path)
        .args([
            "--disable-nested-config",
            "--no-ignore",
            "--threads=1",
            "--write",
        ])
        .arg(&case.source_path)
        .output()
        .expect("the pinned Oxfmt oracle must be runnable");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stderr.is_empty() && stdout.contains("on 1 files"),
        "oxfmt failed on {filename} at width {width} (status={:?}):\nstdout:\n{stdout}\nstderr:\n{stderr}\ninput:\n{source}",
        output.status
    );
    let formatted =
        std::fs::read_to_string(&case.source_path).expect("read formatted oxfmt output");
    assert_eq!(
        formatted, source,
        "oxfmt changed {filename} at width {width}:\n--- expected (generated) ---\n{source}\n--- oxfmt output ---\n{formatted}"
    );
}

fn assert_oxfmt_file(file: &FileSpec, lang: &TypeScript, widths: &[usize]) {
    for &width in widths {
        let rendered = file.render(width).unwrap();
        assert_oxfmt_fixed_point(&rendered, file.filename(), width, lang);
    }
}

fn stmt_body(statement: &str) -> CodeBlock {
    let mut body = CodeBlock::builder();
    body.add_statement("%L", statement);
    body.build().unwrap()
}

#[test]
#[ignore = "requires the pinned Oxfmt 0.85.0 oracle; run scripts/check-oxfmt-typescript.sh"]
fn flattened_nested_unions_and_optionals_are_oxfmt_fixed_points() {
    let lang = TypeScript::new();

    let nested_union = TypeName::union(vec![
        TypeName::primitive("VeryLongAlphaAccount"),
        TypeName::union(vec![
            TypeName::primitive("VeryLongBetaAccount"),
            TypeName::primitive("VeryLongGammaAccount"),
        ]),
    ]);
    let optional_union = TypeName::optional(TypeName::union(vec![
        TypeName::primitive("VeryLongUserAccount"),
        TypeName::primitive("VeryLongAdminAccount"),
    ]));
    let parenthesized_array = TypeName::array(TypeName::union(vec![
        TypeName::primitive("VeryLongAlpha"),
        TypeName::primitive("VeryLongBeta"),
    ]));
    let parenthesized_readonly_array = TypeName::readonly_array(TypeName::union(vec![
        TypeName::primitive("VeryLongAlpha"),
        TypeName::primitive("VeryLongBeta"),
    ]));
    let parenthesized_intersection = TypeName::intersection(vec![
        TypeName::union(vec![
            TypeName::primitive("VeryLongAlpha"),
            TypeName::primitive("VeryLongBeta"),
        ]),
        TypeName::primitive("VeryLongGamma"),
    ]);

    let file = FileSpec::builder_with("unions.ts", lang.clone())
        .add_type(
            TypeSpec::builder("NestedUnion", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(nested_union)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("OptionalUnion", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(optional_union)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Items", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(parenthesized_array)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("ReadonlyItems", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(parenthesized_readonly_array)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("CombinedUnion", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(parenthesized_intersection)
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    for &width in &[25, 35, 40, 80] {
        let rendered = file.render(width).unwrap();
        assert!(!rendered.contains("| |"), "{rendered}");
        assert_oxfmt_fixed_point(&rendered, file.filename(), width, &lang);
    }

    // Adopted RHS vs independent delimited-slot union group.
    let adopted_alias = FileSpec::builder_with("adopted_union.ts", lang.clone())
        .add_type(
            TypeSpec::builder("VeryLongTypeAliasName", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::union(vec![
                    TypeName::primitive("ShortA"),
                    TypeName::primitive("ShortB"),
                ]))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    assert_oxfmt_file(&adopted_alias, &lang, &[40, 50, 55, 80]);

    let record_union = FileSpec::builder_with("record_union.ts", lang.clone())
        .add_type(
            TypeSpec::builder("Accounts", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::map(
                    TypeName::primitive("string"),
                    TypeName::union(vec![
                        TypeName::primitive("VeryLongUserAccount"),
                        TypeName::primitive("VeryLongAdminAccount"),
                    ]),
                ))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    assert_oxfmt_file(&record_union, &lang, &[40, 60, 80, 100]);

    // Union of structural objects (aligned at 2/4/6 columns).
    let detail = TypeName::union(vec![
        TypeName::structural_object(vec![
            StructuralObjectMember::property(
                "kind",
                TypeName::string_literal("serviceUnavailable"),
            ),
            StructuralObjectMember::property("status", TypeName::integer_literal("503")),
            StructuralObjectMember::property("raw", TypeName::primitive("Response")),
            StructuralObjectMember::method(
                "value",
                vec![],
                vec![TypeName::application(
                    TypeName::primitive("Promise"),
                    vec![TypeArgument::Single(TypeName::importable_type(
                        "./models", "Problem",
                    ))],
                )],
            ),
        ]),
        TypeName::structural_object(vec![
            StructuralObjectMember::property("kind", TypeName::string_literal("unexpected")),
            StructuralObjectMember::property("status", TypeName::primitive("number")),
            StructuralObjectMember::property("raw", TypeName::primitive("Response")),
            StructuralObjectMember::method(
                "value",
                vec![],
                vec![TypeName::application(
                    TypeName::primitive("Promise"),
                    vec![TypeArgument::Single(TypeName::importable_type(
                        "./legacy", "Problem",
                    ))],
                )],
            ),
        ]),
    ]);
    let detail_file = FileSpec::builder_with("detail.ts", lang.clone())
        .add_type(
            TypeSpec::builder("Detail", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(detail)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Result", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::union(vec![
                    TypeName::structural_object(vec![
                        StructuralObjectMember::property("ok", TypeName::primitive("true")),
                        StructuralObjectMember::property(
                            "value",
                            TypeName::primitive("VeryLongPayloadTypeName"),
                        ),
                    ]),
                    TypeName::structural_object(vec![
                        StructuralObjectMember::property("ok", TypeName::primitive("false")),
                        StructuralObjectMember::property(
                            "error",
                            TypeName::primitive("ErrorDetail"),
                        ),
                    ]),
                ]))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    assert_oxfmt_file(&detail_file, &lang, &[40, 55, 60, 70, 100, 160]);
}

#[test]
#[ignore = "requires the pinned Oxfmt 0.85.0 oracle; run scripts/check-oxfmt-typescript.sh"]
fn intersections_and_type_aliases_are_oxfmt_fixed_points() {
    let lang = TypeScript::new();

    let file = FileSpec::builder_with("aliases.ts", lang.clone())
        .add_type(
            TypeSpec::builder("Combined", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::intersection(vec![
                    TypeName::primitive("VeryLongAlpha"),
                    TypeName::primitive("VeryLongBeta"),
                    TypeName::primitive("VeryLongGamma"),
                ]))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("VeryLongCombinedName", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::intersection(vec![
                    TypeName::primitive("VeryLongAlpha"),
                    TypeName::primitive("VeryLongBeta"),
                ]))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("VeryLongTypeAliasName", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::map(
                    TypeName::primitive("Key"),
                    TypeName::primitive("Val"),
                ))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("VeryLongPromiseAlias", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::application(
                    TypeName::primitive("Promise"),
                    vec![TypeArgument::Single(TypeName::primitive(
                        "VeryLongResponsePayload",
                    ))],
                ))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("NestedGeneric", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::application(
                    TypeName::primitive("Promise"),
                    vec![TypeArgument::Single(TypeName::map(
                        TypeName::primitive("VeryLongKey"),
                        TypeName::primitive("VeryLongVal"),
                    ))],
                ))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("VeryLongSimpleAliasName", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::primitive("VeryLongSimpleType"))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("VeryLongCallbackName", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::callable(
                    vec![
                        CallableParam::Single {
                            name: Some("first".to_owned()),
                            type_name: TypeName::primitive("string"),
                            presence: CallableParamPresence::Required,
                        },
                        CallableParam::Single {
                            name: Some("second".to_owned()),
                            type_name: TypeName::primitive("number"),
                            presence: CallableParamPresence::Required,
                        },
                    ],
                    vec![TypeName::primitive("boolean")],
                ))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("MapIntersection", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::map(
                    TypeName::primitive("string"),
                    TypeName::intersection(vec![
                        TypeName::primitive("VeryLongAlpha"),
                        TypeName::primitive("VeryLongBeta"),
                    ]),
                ))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("OverwideMap", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::map(
                    TypeName::primitive("string"),
                    TypeName::primitive("VeryLongValueTypeNameThatExceedsFiftyColumnsHere"),
                ))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("PromiseUnionArray", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::application(
                    TypeName::primitive("Promise"),
                    vec![TypeArgument::Single(TypeName::array(TypeName::union(
                        vec![
                            TypeName::primitive("VeryLongAlpha"),
                            TypeName::primitive("VeryLongBeta"),
                        ],
                    )))],
                ))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("PromiseRecordArray", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::application(
                    TypeName::primitive("Promise"),
                    vec![TypeArgument::Single(TypeName::array(TypeName::map(
                        TypeName::primitive("VeryLongKey"),
                        TypeName::primitive("VeryLongVal"),
                    )))],
                ))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    assert_oxfmt_file(&file, &lang, &[30, 35, 40, 45, 50, 55, 80]);
}

#[test]
#[ignore = "requires the pinned Oxfmt 0.85.0 oracle; run scripts/check-oxfmt-typescript.sh"]
fn structural_objects_and_single_object_hugging_are_oxfmt_fixed_points() {
    let payload_object = TypeName::structural_object(vec![
        StructuralObjectMember::property("status", TypeName::primitive("number")),
        StructuralObjectMember::property("body", TypeName::primitive("string")),
    ]);

    for lang in [TypeScript::new(), TypeScript::new().with_semicolons(false)] {
        let types_file = FileSpec::builder_with("objects.ts", lang.clone())
            .add_type(
                TypeSpec::builder("Res", TypeKind::TypeAlias)
                    .visibility(Visibility::Public)
                    .extends(TypeName::application(
                        TypeName::primitive("Promise"),
                        vec![TypeArgument::Single(payload_object.clone())],
                    ))
                    .build()
                    .unwrap(),
            )
            .add_type(
                TypeSpec::builder("VeryLongTypeAliasName", TypeKind::TypeAlias)
                    .visibility(Visibility::Public)
                    .extends(TypeName::application(
                        TypeName::primitive("Promise"),
                        vec![TypeArgument::Single(payload_object.clone())],
                    ))
                    .build()
                    .unwrap(),
            )
            .add_type(
                TypeSpec::builder("VeryLongAliasNameForObj", TypeKind::TypeAlias)
                    .visibility(Visibility::Public)
                    .extends(payload_object.clone())
                    .build()
                    .unwrap(),
            )
            .add_type(
                TypeSpec::builder("MappedObject", TypeKind::TypeAlias)
                    .visibility(Visibility::Public)
                    .extends(TypeName::map(
                        TypeName::primitive("string"),
                        payload_object.clone(),
                    ))
                    .build()
                    .unwrap(),
            )
            .add_type(
                TypeSpec::builder("TupleObject", TypeKind::TypeAlias)
                    .visibility(Visibility::Public)
                    .extends(TypeName::tuple(vec![
                        TypeName::primitive("string"),
                        payload_object.clone(),
                    ]))
                    .build()
                    .unwrap(),
            )
            .add_type(
                TypeSpec::builder("SingletonTupleObject", TypeKind::TypeAlias)
                    .visibility(Visibility::Public)
                    .extends(TypeName::tuple(vec![payload_object.clone()]))
                    .build()
                    .unwrap(),
            )
            .add_type(
                TypeSpec::builder("ObjectCallable", TypeKind::TypeAlias)
                    .visibility(Visibility::Public)
                    .extends(TypeName::callable(
                        vec![CallableParam::Single {
                            name: Some("options".to_owned()),
                            type_name: payload_object.clone(),
                            presence: CallableParamPresence::Required,
                        }],
                        vec![TypeName::primitive("void")],
                    ))
                    .build()
                    .unwrap(),
            )
            .add_type(
                TypeSpec::builder("OverwideMemberObject", TypeKind::TypeAlias)
                    .visibility(Visibility::Public)
                    .extends(TypeName::structural_object(vec![
                        StructuralObjectMember::property(
                            "veryLongResponseStatusFieldName",
                            TypeName::primitive("VeryLongStatusLiteralUnion"),
                        ),
                    ]))
                    .build()
                    .unwrap(),
            )
            .add_type(
                TypeSpec::builder("OverwidePromiseObject", TypeKind::TypeAlias)
                    .visibility(Visibility::Public)
                    .extends(TypeName::application(
                        TypeName::primitive("Promise"),
                        vec![TypeArgument::Single(TypeName::structural_object(vec![
                            StructuralObjectMember::property(
                                "veryLongResponseStatusFieldName",
                                TypeName::primitive("VeryLongStatusLiteralUnion"),
                            ),
                        ]))],
                    ))
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();
        assert_oxfmt_file(&types_file, &lang, &[20, 25, 35, 40, 50, 80]);
    }

    let lang = TypeScript::new();
    let options_obj = TypeName::structural_object(vec![
        StructuralObjectMember::property("host", TypeName::primitive("string")),
        StructuralObjectMember::property("port", TypeName::primitive("number")),
    ]);

    let fn_file = FileSpec::builder_with("hugging_functions.ts", lang.clone())
        .add_function(
            FunSpec::builder("fetchUser")
                .visibility(Visibility::Public)
                .add_param(
                    ParameterSpec::new(
                        "options",
                        TypeName::structural_object(vec![
                            StructuralObjectMember::property(
                                "userId",
                                TypeName::primitive("string"),
                            ),
                            StructuralObjectMember::property(
                                "includeDeleted",
                                TypeName::primitive("boolean"),
                            ),
                        ]),
                    )
                    .unwrap(),
                )
                .returns(vec![TypeName::application(
                    TypeName::primitive("Promise"),
                    vec![TypeArgument::Single(TypeName::primitive("User"))],
                )])
                .body(stmt_body("return load(options)"))
                .build()
                .unwrap(),
        )
        .add_function(
            FunSpec::builder("connect")
                .visibility(Visibility::Public)
                .add_param(
                    ParameterSpec::builder("options", options_obj.clone())
                        .default_value(CodeBlock::of("{}", ()).unwrap())
                        .build()
                        .unwrap(),
                )
                .returns(vec![TypeName::primitive("void")])
                .body(stmt_body("return"))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("PlainClient", TypeKind::Class)
                .visibility(Visibility::Public)
                .add_method(
                    FunSpec::builder("constructor")
                        .add_param(ParameterSpec::new("options", options_obj.clone()).unwrap())
                        .body(stmt_body("this.init(options)"))
                        .build()
                        .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("PropertyClient", TypeKind::Class)
                .visibility(Visibility::Public)
                .add_method(
                    FunSpec::builder("constructor")
                        .add_param(
                            ParameterSpec::builder("options", options_obj)
                                .is_property()
                                .build()
                                .unwrap(),
                        )
                        .body(stmt_body("this.init()"))
                        .build()
                        .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    assert_oxfmt_file(&fn_file, &lang, &[35, 40, 80]);
}

#[test]
#[ignore = "requires the pinned Oxfmt 0.85.0 oracle; run scripts/check-oxfmt-typescript.sh"]
fn trailing_commas_and_function_signatures_are_oxfmt_fixed_points() {
    let lang = TypeScript::new();
    let union_account = TypeName::union(vec![
        TypeName::primitive("VeryLongUserAccount"),
        TypeName::primitive("VeryLongAdminAccount"),
    ]);

    let file = FileSpec::builder_with("functions.ts", lang.clone())
        .add_type(
            TypeSpec::builder("Handler", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::callable(
                    vec![
                        CallableParam::Single {
                            name: Some("first".to_owned()),
                            type_name: TypeName::primitive("VeryLongFirst"),
                            presence: CallableParamPresence::Required,
                        },
                        CallableParam::Repeated {
                            name: Some("rest".to_owned()),
                            element_type: TypeName::primitive("VeryLongRest"),
                        },
                    ],
                    vec![TypeName::application(
                        TypeName::primitive("Promise"),
                        vec![TypeArgument::Single(TypeName::primitive("Response"))],
                    )],
                ))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Loader", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::callable(
                    vec![CallableParam::Single {
                        name: Some("id".to_owned()),
                        type_name: TypeName::primitive("string"),
                        presence: CallableParamPresence::Required,
                    }],
                    vec![union_account.clone()],
                ))
                .build()
                .unwrap(),
        )
        .add_function(
            FunSpec::builder("collect")
                .visibility(Visibility::Public)
                .add_param(
                    ParameterSpec::new("first", TypeName::primitive("VeryLongFirst")).unwrap(),
                )
                .add_param(
                    ParameterSpec::builder(
                        "rest",
                        TypeName::array(TypeName::primitive("VeryLongRest")),
                    )
                    .variadic()
                    .build()
                    .unwrap(),
                )
                .returns(vec![TypeName::primitive("void")])
                .body(stmt_body("return"))
                .build()
                .unwrap(),
        )
        .add_function(
            FunSpec::builder("handle")
                .visibility(Visibility::Public)
                .add_param(ParameterSpec::new("account", union_account.clone()).unwrap())
                .returns(vec![TypeName::primitive("void")])
                .body(stmt_body("return"))
                .build()
                .unwrap(),
        )
        .add_function(
            FunSpec::builder("load")
                .visibility(Visibility::Public)
                .add_param(ParameterSpec::new("id", TypeName::primitive("string")).unwrap())
                .returns(vec![union_account])
                .body(stmt_body("return get(id)"))
                .build()
                .unwrap(),
        )
        .add_function(
            FunSpec::builder("buildResponse")
                .visibility(Visibility::Public)
                .add_param(ParameterSpec::new("id", TypeName::primitive("string")).unwrap())
                .returns(vec![TypeName::application(
                    TypeName::primitive("Promise"),
                    vec![TypeArgument::Single(TypeName::primitive(
                        "VeryLongResponsePayload",
                    ))],
                )])
                .body(stmt_body("return load(id)"))
                .build()
                .unwrap(),
        )
        .add_function(
            FunSpec::builder("buildVeryLongResponse")
                .visibility(Visibility::Public)
                .returns(vec![TypeName::application(
                    TypeName::primitive("Promise"),
                    vec![TypeArgument::Single(TypeName::primitive(
                        "VeryLongResponsePayload",
                    ))],
                )])
                .body(stmt_body("return load()"))
                .build()
                .unwrap(),
        )
        .add_function(
            FunSpec::builder("transform")
                .visibility(Visibility::Public)
                .add_generic_param(
                    GenericParamSpec::single("T")
                        .unwrap()
                        .with_bound(TypeName::union(vec![
                            TypeName::primitive("Alpha"),
                            TypeName::primitive("Beta"),
                        ]))
                        .unwrap()
                        .with_bound(TypeName::primitive("Gamma"))
                        .unwrap(),
                )
                .add_generic_param(
                    GenericParamSpec::single("U")
                        .unwrap()
                        .with_bound(TypeName::primitive("BaseEntity"))
                        .unwrap(),
                )
                .add_param(ParameterSpec::new("first", TypeName::parameter("T")).unwrap())
                .add_param(ParameterSpec::new("second", TypeName::parameter("U")).unwrap())
                .returns(vec![TypeName::parameter("T")])
                .body(stmt_body("return first"))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    assert_oxfmt_file(&file, &lang, &WIDTHS);
}

#[test]
#[ignore = "requires the pinned Oxfmt 0.85.0 oracle; run scripts/check-oxfmt-typescript.sh"]
fn interfaces_classes_fields_and_accessors_are_oxfmt_fixed_points() {
    let union_account = TypeName::union(vec![
        TypeName::primitive("VeryLongUserAccount"),
        TypeName::primitive("VeryLongAdminAccount"),
    ]);

    for lang in [TypeScript::new(), TypeScript::new().with_semicolons(false)] {
        let iface_multi_bound = TypeSpec::builder("Repo", TypeKind::Interface)
            .visibility(Visibility::Public)
            .add_generic_param(
                GenericParamSpec::single("T")
                    .unwrap()
                    .with_bound(TypeName::union(vec![
                        TypeName::primitive("Alpha"),
                        TypeName::primitive("Beta"),
                    ]))
                    .unwrap()
                    .with_bound(TypeName::primitive("Gamma"))
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("get")
                    .returns(vec![TypeName::parameter("T")])
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let iface_extends = TypeSpec::builder("AdminRepo", TypeKind::Interface)
            .visibility(Visibility::Public)
            .add_generic_param(
                GenericParamSpec::single("TEntity")
                    .unwrap()
                    .with_bound(TypeName::primitive("BaseEntity"))
                    .unwrap(),
            )
            .add_generic_param(
                GenericParamSpec::single("TKey")
                    .unwrap()
                    .with_bound(TypeName::primitive("string"))
                    .unwrap(),
            )
            .extends(TypeName::application(
                TypeName::primitive("BaseRepo"),
                vec![TypeArgument::Single(TypeName::parameter("TEntity"))],
            ))
            .extends(TypeName::primitive("Auditable"))
            .add_field(
                FieldSpec::builder("account", union_account.clone())
                    .is_optional()
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder(
                    "veryLongPropertyFieldName",
                    TypeName::union(vec![
                        TypeName::primitive("ShortA"),
                        TypeName::primitive("ShortB"),
                    ]),
                )
                .build()
                .unwrap(),
            )
            .add_field(
                FieldSpec::builder(
                    "combined",
                    TypeName::intersection(vec![
                        TypeName::primitive("VeryLongAlpha"),
                        TypeName::primitive("VeryLongBeta"),
                        TypeName::primitive("VeryLongGamma"),
                    ]),
                )
                .build()
                .unwrap(),
            )
            .add_method(
                FunSpec::builder("load")
                    .add_param(ParameterSpec::new("id", TypeName::primitive("string")).unwrap())
                    .returns(vec![union_account.clone()])
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let class_heritage = TypeSpec::builder("AdminService", TypeKind::Class)
            .visibility(Visibility::Public)
            .add_generic_param(
                GenericParamSpec::single("TEntity")
                    .unwrap()
                    .with_bound(TypeName::primitive("BaseEntity"))
                    .unwrap(),
            )
            .add_generic_param(
                GenericParamSpec::single("TKey")
                    .unwrap()
                    .with_bound(TypeName::primitive("string"))
                    .unwrap(),
            )
            .extends(TypeName::application(
                TypeName::primitive("BaseService"),
                vec![TypeArgument::Single(TypeName::parameter("TEntity"))],
            ))
            .implements(TypeName::primitive("Authenticatable"))
            .implements(TypeName::primitive("Serializable"))
            .add_field(
                FieldSpec::builder("account", union_account.clone())
                    .initializer(CodeBlock::of("getDefaultAccount()", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("value", TypeName::primitive("string"))
                    .initializer(CodeBlock::of("getVeryLongDefaultValue()", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_property(
                PropertySpec::builder("current", union_account.clone())
                    .getter(stmt_body("return this.account"))
                    .setter("next", stmt_body("this.account = next"))
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("ok")
                    .returns(vec![TypeName::primitive("boolean")])
                    .body(stmt_body("return true"))
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let single_ext_class = TypeSpec::builder("Service", TypeKind::Class)
            .visibility(Visibility::Public)
            .extends(TypeName::application(
                TypeName::primitive("BaseService"),
                vec![
                    TypeArgument::Single(TypeName::primitive("VeryLongFirst")),
                    TypeArgument::Single(TypeName::primitive("VeryLongSecond")),
                ],
            ))
            .add_method(
                FunSpec::builder("ok")
                    .returns(vec![TypeName::primitive("void")])
                    .body(stmt_body("return"))
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let file = FileSpec::builder_with("declarations.ts", lang.clone())
            .add_type(iface_multi_bound)
            .add_type(iface_extends)
            .add_type(class_heritage)
            .add_type(single_ext_class)
            .build()
            .unwrap();

        assert_oxfmt_file(&file, &lang, &[40, 60, 80, 120]);
    }
}

#[test]
#[ignore = "requires the pinned Oxfmt 0.85.0 oracle; run scripts/check-oxfmt-typescript.sh"]
fn imports_and_configuration_variants_are_oxfmt_fixed_points() {
    let configs = [
        TypeScript::new(),
        TypeScript::new().with_semicolons(false),
        TypeScript::new().with_double_quotes(),
        TypeScript::new().with_indent("    "),
        TypeScript::new().with_indent("\t"),
        TypeScript::new()
            .with_semicolons(false)
            .with_double_quotes()
            .with_indent("    "),
    ];

    for lang in configs {
        let import_only = FileSpec::builder_with("imports_only.ts", lang.clone())
            .add_import(ImportSpec::named_type(
                "./very/long/config/path",
                "VeryLongConfigurationObject",
            ))
            .add_import(ImportSpec::named_type("./http", "RequestInit"))
            .add_import(ImportSpec::named_type("./http", "ResponseBody"))
            .add_import(ImportSpec::named("./runtime", "alphaHandler"))
            .add_import(ImportSpec::named("./runtime", "betaHandler"))
            .build()
            .unwrap();
        assert_oxfmt_file(&import_only, &lang, &[40, 80]);

        let with_member = FileSpec::builder_with("configured.ts", lang.clone())
            .add_type(
                TypeSpec::builder("ApiEnvelope", TypeKind::TypeAlias)
                    .visibility(Visibility::Public)
                    .extends(TypeName::union(vec![
                        TypeName::importable_type("./http", "RequestInit"),
                        TypeName::importable_type("./http", "ResponseBody"),
                    ]))
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();
        assert_oxfmt_file(&with_member, &lang, &[40, 80]);
    }
}

#[test]
#[ignore = "requires the pinned Oxfmt 0.85.0 oracle; run scripts/check-oxfmt-typescript.sh"]
fn quoted_typescript_groups_and_hugging_are_oxfmt_fixed_points() {
    let lang = TypeScript::new();

    let union_ty = TypeName::union(vec![
        TypeName::primitive("VeryLongUserAccount"),
        TypeName::primitive("VeryLongAdminAccount"),
    ]);
    let record_ty = TypeName::map(
        TypeName::primitive("VeryLongFirstKey"),
        TypeName::primitive("VeryLongSecondValue"),
    );

    let block = sigil_quote!(TypeScript {
        const config = { timeout: 5000, retries: 3, endpoint: $S("https://example.com") };
        const nested = { firstLongKey: 1, secondLongKey: { innerAlpha: 2, innerBeta: 3 } };
        const emptyObj = {};
        const emptyArr = [];
        createClient({});
        createClient({ host: $S("localhost") });
        createClient({ host: $S("localhost"), port: 8080 });
        createClient({ url: $S("https://very-long-api.example.com/v1/endpoint"), timeout: 5000 });
        veryLongFunctionNameThatDefinitelyExceedsFortyColumns({ host: $S("localhost"), port: 8080 });
        createClient([firstVeryLongItem, secondVeryLongItem]);
        call(veryLongFirstArgument, ...veryLongSpreadArguments);
        const arrSpread = [firstVeryLongItem, ...veryLongRestItems];
        const objSpread = { firstVeryLongKey: 1, ...veryLongRestProps };
        const { veryLongFirstProperty, veryLongSecondProperty } = person;
        const { veryLongFirstProperty: aliasProp, ...veryLongRestProps } = person;
        const [veryLongFirstItem, ...veryLongRestItems] = items;
        const { name, age } = person;
        const t = c ? { a: 1 } : { b: 2 };
        const [firstItem, { veryLongKey, ...veryLongRestProps }] = items;
        const { defaultItems = [veryLongFirst, ...veryLongSpread] } = source;
        function unpack(tag: string, [veryLongFirst, ...veryLongRest]: string[]): void {
            return;
        }
        function* gen<VeryLongFirstParam, VeryLongSecondParam>(first: VeryLongFirstParam): void {
            return;
        }
        class Collector {
            collect(veryLongFirstParam, ...veryLongRestParams) {
                return;
            }
        }
        export default { host: $S("localhost"), port: 8080 };
        const ok = a < b && c > d;
        const cmpCall = foo(Alpha < Beta, Gamma > Delta);
        const result = identity<VeryLongFirstTypeArg, VeryLongSecondTypeArg>(value);
        const nestedGeneric = makeMap<string, Record<VeryLongKeyName, VeryLongValueName>>();
        function pair<VeryLongFirstParam, VeryLongSecondParam>(first: VeryLongFirstParam, second: VeryLongSecondParam): void {
            return;
        }
        function collect(veryLongFirstParam: string, ...veryLongRestParams: string[]): void {
            return;
        }
        const computed = { [computedKeyName]: computedValue, extraField: 1 };
        type Account = $T(union_ty);
        export type Pair<T, U> = $T(record_ty);
    })
    .unwrap();

    let file = FileSpec::builder_with("quoted_groups.ts", lang.clone())
        .add_code(block)
        .build()
        .unwrap();
    assert_oxfmt_file(&file, &lang, &WIDTHS);

    // `$for` loops across 0 / 1 / N items, including verifying that `TypeArguments`
    // never emit an illegal trailing comma even when `trailing = true`.
    let cases: [(&str, &[&str], &[&str]); 3] = [
        ("quoted_loop_empty.ts", &[], &[]),
        (
            "quoted_loop_one.ts",
            &["veryLongSingleArgumentName"],
            &["OnlyTypeArg"],
        ),
        (
            "quoted_loop_many.ts",
            &[
                "veryLongFirstArgumentName",
                "veryLongSecondArgumentName",
                "veryLongThirdArgumentName",
            ],
            &["VeryLongFirstTypeArg", "VeryLongSecondTypeArg"],
        ),
    ];
    for (filename, items, type_args) in cases {
        let loop_block = sigil_quote!(TypeScript {
            const arr = [$for(item in items; separator = ", ") { $N(*item) }];
            const obj = { $for(item in items; separator = ", ") { $N(*item): 1 } };
            const res = invoke($for(item in items; separator = ", ") { $N(*item) });
            $if(!type_args.is_empty()) {
                const typed = pick<$for(arg in type_args; separator = ", ", trailing = true) { $N(*arg) }>(res);
                function genericFn<$for(arg in type_args; separator = ", ") { $N(*arg) }>(): void {
                    return;
                }
            }
        })
        .unwrap();
        let loop_file = FileSpec::builder_with(filename, lang.clone())
            .add_code(loop_block)
            .build()
            .unwrap();
        assert_oxfmt_file(&loop_file, &lang, &[40, 80, 100]);
    }
}

#[test]
#[ignore = "requires the pinned Oxfmt 0.85.0 oracle; run scripts/check-oxfmt-typescript.sh"]
fn quoted_typescript_inline_comments_are_oxfmt_fixed_points() {
    let lang = TypeScript::new();

    let block = sigil_quote!(TypeScript {
        $comment("Initialize the service configuration");
        const result = computeValue(firstArg, secondArg) $comment("trailing note that is definitely longer than eighty columns total");
        const config = { host: $S("localhost"), $comment("primary host") port: 8080 };
        const altConfig = { host: $S("localhost") $comment("primary host"), port: 8080 };
        const hugged = createClient({ host: $S("localhost"), $comment("primary host") port: 8080 });
        const callA = invoke(firstArg, $comment("first") secondArg);
        const callB = invoke(firstArg $comment("first"), secondArg);
        const callLast = invoke(firstArg, secondArg $comment("last"));
        const callLastExplicit = invoke(firstArg, secondArg, $comment("last"));
        const list = [firstItem, $comment("first") secondItem, $comment("second")];
        const fallback = getDefault() ?? { host: $S("localhost") } $comment("fallback");
        type Account = $T(TypeName::union(vec![
            TypeName::primitive("VeryLongUserAccount"),
            TypeName::primitive("VeryLongAdminAccount"),
        ])) $comment("union note");
    })
    .unwrap();

    let file = FileSpec::builder_with("quoted_comments.ts", lang.clone())
        .add_code(block)
        .build()
        .unwrap();
    assert_oxfmt_file(&file, &lang, &WIDTHS);
}
