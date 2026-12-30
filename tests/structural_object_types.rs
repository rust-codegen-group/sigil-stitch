use sigil_stitch::error::SourcePreparationError;
use sigil_stitch::lang::typescript::TypeScript;
use sigil_stitch::prelude::{
    CallableParam, CallableParamPresence, FileSpec, StructuralObjectMember,
    StructuralObjectMemberPresence, TypeArgument, TypeName, sigil_quote,
};

fn render_ts(lang: TypeScript, ty: TypeName, width: usize) -> String {
    let alias = sigil_quote!(TypeScript { export type Subject = $T(ty); }).unwrap();
    FileSpec::builder_with("subject.ts", lang)
        .add_code(alias)
        .build()
        .unwrap()
        .render(width)
        .unwrap()
}

fn render_ts_err(lang: TypeScript, ty: TypeName) -> sigil_stitch::error::SigilStitchError {
    let alias = sigil_quote!(TypeScript { export type Subject = $T(ty); }).unwrap();
    FileSpec::builder_with("subject.ts", lang)
        .add_code(alias)
        .build()
        .unwrap()
        .render(100)
        .unwrap_err()
}

#[test]
fn intersection_method_return_collects_type_only_import() {
    let member = TypeName::structural_object(vec![StructuralObjectMember::method(
        "value",
        vec![],
        vec![TypeName::application(
            TypeName::primitive("Promise"),
            vec![TypeArgument::Single(TypeName::importable_type(
                "./models", "Problem",
            ))],
        )],
    )]);
    let ty = TypeName::intersection(vec![TypeName::primitive("Response"), member]);
    let alias = sigil_quote!(TypeScript { export type Failure = $T(ty); }).unwrap();
    let rendered = FileSpec::builder_with("failure.ts", TypeScript::new().with_indent("  "))
        .add_code(alias)
        .build()
        .unwrap()
        .render(100)
        .unwrap();

    assert_eq!(
        rendered,
        "import type { Problem } from './models';\n\nexport type Failure = Response & { value(): Promise<Problem> };\n"
    );
}

#[test]
fn response_intersection_and_error_union_preserve_imports_and_aliases() {
    let created = TypeName::intersection(vec![
        TypeName::application(
            TypeName::primitive("JSONApiResponse"),
            vec![TypeArgument::Single(TypeName::importable_type(
                "./models",
                "CreatedResource",
            ))],
        ),
        TypeName::structural_object(vec![StructuralObjectMember::property(
            "status",
            TypeName::integer_literal("201"),
        )]),
    ]);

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

    let created_stmt = sigil_quote!(TypeScript { type Created = $T(created); }).unwrap();
    let detail_stmt = sigil_quote!(TypeScript { type Detail = $T(detail.clone()); }).unwrap();
    let rendered = FileSpec::builder_with("api.ts", TypeScript::new().with_indent("  "))
        .add_code(created_stmt)
        .add_code(detail_stmt)
        .build()
        .unwrap()
        .render(240)
        .unwrap();

    assert!(rendered.contains("import type { Problem as LegacyProblem } from './legacy';"));
    assert!(rendered.contains("import type { CreatedResource, Problem } from './models';"));
    assert!(
        rendered.contains("type Created = JSONApiResponse<CreatedResource> & { status: 201 };")
    );
    assert!(rendered.contains(
        "type Detail = { kind: 'serviceUnavailable'; status: 503; raw: Response; value(): Promise<Problem> } | { kind: 'unexpected'; status: number; raw: Response; value(): Promise<LegacyProblem> };"
    ));

    let narrow_detail = FileSpec::builder_with("api.ts", TypeScript::new().with_indent("  "))
        .add_code(sigil_quote!(TypeScript { type Detail = $T(detail.clone()); }).unwrap())
        .build()
        .unwrap()
        .render(70)
        .unwrap();
    assert!(narrow_detail.contains("import type { Problem as LegacyProblem } from './legacy';"));
    assert!(narrow_detail.contains("import type { Problem } from './models';"));
    assert_eq!(
        narrow_detail,
        "import type { Problem as LegacyProblem } from './legacy';\nimport type { Problem } from './models';\n\ntype Detail =\n  | {\n      kind: 'serviceUnavailable';\n      status: 503;\n      raw: Response;\n      value(): Promise<Problem>;\n    }\n  | {\n      kind: 'unexpected';\n      status: number;\n      raw: Response;\n      value(): Promise<LegacyProblem>;\n    };\n"
    );

    let structured_detail = FileSpec::builder_with("api.ts", TypeScript::new().with_indent("  "))
        .add_type(
            sigil_stitch::prelude::TypeSpec::builder(
                "Detail",
                sigil_stitch::prelude::TypeKind::TypeAlias,
            )
            .visibility(sigil_stitch::prelude::Visibility::Public)
            .extends(detail)
            .build()
            .unwrap(),
        )
        .build()
        .unwrap()
        .render(70)
        .unwrap();
    assert_eq!(
        structured_detail,
        "import type { Problem as LegacyProblem } from './legacy';\nimport type { Problem } from './models';\n\nexport type Detail =\n  | {\n      kind: 'serviceUnavailable';\n      status: 503;\n      raw: Response;\n      value(): Promise<Problem>;\n    }\n  | {\n      kind: 'unexpected';\n      status: number;\n      raw: Response;\n      value(): Promise<LegacyProblem>;\n    };\n"
    );
}

#[test]
fn properties_preserve_readonly_optional_presence_and_nullability() {
    let ty = TypeName::structural_object(vec![
        StructuralObjectMember::property("required", TypeName::primitive("string")),
        StructuralObjectMember::property("optional", TypeName::primitive("string")).optional(),
        StructuralObjectMember::readonly_property("id", TypeName::primitive("number")),
        StructuralObjectMember::readonly_property(
            "nullable",
            TypeName::optional(TypeName::primitive("string")),
        )
        .with_presence(StructuralObjectMemberPresence::Optional),
    ]);

    assert_eq!(
        render_ts(TypeScript::new(), ty, 120),
        "export type Subject = { required: string; optional?: string; readonly id: number; readonly nullable?: string | null };\n"
    );
}

#[test]
fn methods_preserve_signatures_optional_presence_and_callable_property_distinction() {
    let ty = TypeName::structural_object(vec![
        StructuralObjectMember::method("reset", vec![], vec![]),
        StructuralObjectMember::method(
            "send",
            vec![
                CallableParam::Single {
                    name: Some("payload".to_string()),
                    type_name: TypeName::importable_type("./models", "Payload"),
                    presence: CallableParamPresence::Required,
                },
                CallableParam::Single {
                    name: None,
                    type_name: TypeName::primitive("number"),
                    presence: CallableParamPresence::Optional,
                },
                CallableParam::Repeated {
                    name: Some("tags".to_string()),
                    element_type: TypeName::primitive("string"),
                },
            ],
            vec![TypeName::primitive("boolean")],
        )
        .optional(),
        StructuralObjectMember::method(
            "forward",
            vec![CallableParam::Expansion {
                name: Some("args".to_string()),
                pattern: TypeName::parameter("Args"),
            }],
            vec![TypeName::primitive("void")],
        ),
        StructuralObjectMember::property(
            "onClick",
            TypeName::callable(vec![], vec![TypeName::primitive("void")]),
        ),
        StructuralObjectMember::method("onClose", vec![], vec![]),
    ]);

    let rendered = render_ts(TypeScript::new(), ty, 240);
    assert_eq!(
        rendered,
        "import type { Payload } from './models';\n\nexport type Subject = { reset(): void; send?(payload: Payload, arg1?: number, ...tags: string[]): boolean; forward(...args: Args): void; onClick: () => void; onClose(): void };\n"
    );
}

#[test]
fn decoded_member_names_use_bare_identifiers_or_escaped_string_keys() {
    let ty = TypeName::structural_object(vec![
        StructuralObjectMember::property("plain", TypeName::primitive("number")),
        StructuralObjectMember::property("default", TypeName::primitive("boolean")),
        StructuralObjectMember::property("type", TypeName::primitive("string")),
        StructuralObjectMember::method("delete", vec![], vec![]),
        StructuralObjectMember::property("", TypeName::primitive("never")),
        StructuralObjectMember::property("content-type", TypeName::primitive("string")),
        StructuralObjectMember::property("0", TypeName::primitive("number")),
        StructuralObjectMember::property("a'\\\n\0\u{2028}雪", TypeName::primitive("string")),
    ]);

    let single = render_ts(TypeScript::new().with_single_quotes(), ty.clone(), 240);
    assert!(single.contains(
        "{ plain: number; default: boolean; type: string; delete(): void; '': never; 'content-type': string; '0': number; 'a\\'\\\\\\n\\x00\\u2028雪': string }"
    ));

    let double = render_ts(TypeScript::new().with_double_quotes(), ty, 240);
    assert!(double.contains(
        "{ plain: number; default: boolean; type: string; delete(): void; \"\": never; \"content-type\": string; \"0\": number; \"a'\\\\\\n\\x00\\u2028雪\": string }"
    ));
}

#[test]
fn empty_object_and_primary_precedence_omit_spurious_parentheses() {
    let empty = TypeName::structural_object(vec![]);
    let obj = TypeName::structural_object(vec![StructuralObjectMember::property(
        "status",
        TypeName::integer_literal("201"),
    )]);

    assert_eq!(
        render_ts(TypeScript::new(), empty.clone(), 80),
        "export type Subject = {};\n"
    );
    assert_eq!(
        render_ts(TypeScript::new(), TypeName::array(obj.clone()), 80),
        "export type Subject = { status: 201 }[];\n"
    );
    assert_eq!(
        render_ts(TypeScript::new(), TypeName::readonly_array(obj.clone()), 80),
        "export type Subject = readonly { status: 201 }[];\n"
    );
    assert_eq!(
        render_ts(
            TypeScript::new(),
            TypeName::application(
                TypeName::primitive("Promise"),
                vec![TypeArgument::Single(obj.clone())],
            ),
            80,
        ),
        "export type Subject = Promise<{ status: 201 }>;\n"
    );
    assert_eq!(
        render_ts(TypeScript::new(), TypeName::optional(obj.clone()), 80),
        "export type Subject = { status: 201 } | null;\n"
    );
    assert_eq!(
        render_ts(
            TypeScript::new(),
            TypeName::intersection(vec![empty, obj]),
            80,
        ),
        "export type Subject = {} & { status: 201 };\n"
    );
}

#[test]
fn width_aware_wrapping_handles_single_nested_and_indented_objects() {
    let detail_member = TypeName::structural_object(vec![
        StructuralObjectMember::property("kind", TypeName::string_literal("serviceUnavailable")),
        StructuralObjectMember::property("status", TypeName::integer_literal("503")),
        StructuralObjectMember::property("raw", TypeName::primitive("Response")),
        StructuralObjectMember::method(
            "value",
            vec![],
            vec![TypeName::application(
                TypeName::primitive("Promise"),
                vec![TypeArgument::Single(TypeName::primitive("ServerError"))],
            )],
        ),
    ]);

    assert_eq!(
        render_ts(TypeScript::new(), detail_member.clone(), 140),
        "export type Subject = { kind: 'serviceUnavailable'; status: 503; raw: Response; value(): Promise<ServerError> };\n"
    );
    assert_eq!(
        render_ts(TypeScript::new(), detail_member, 60),
        "export type Subject = {\n  kind: 'serviceUnavailable';\n  status: 503;\n  raw: Response;\n  value(): Promise<ServerError>;\n};\n"
    );

    let nested = TypeName::structural_object(vec![
        StructuralObjectMember::property(
            "meta",
            TypeName::structural_object(vec![
                StructuralObjectMember::property("status", TypeName::integer_literal("201")),
                StructuralObjectMember::property("ok", TypeName::primitive("boolean")),
            ]),
        ),
        StructuralObjectMember::property("body", TypeName::primitive("User")),
    ]);

    assert_eq!(
        render_ts(TypeScript::new(), nested.clone(), 100),
        "export type Subject = { meta: { status: 201; ok: boolean }; body: User };\n"
    );
    assert_eq!(
        render_ts(TypeScript::new(), nested.clone(), 50),
        "export type Subject = {\n  meta: { status: 201; ok: boolean };\n  body: User;\n};\n"
    );
    assert_eq!(
        render_ts(TypeScript::new(), nested, 25),
        "export type Subject = {\n  meta: {\n    status: 201;\n    ok: boolean;\n  };\n  body: User;\n};\n"
    );

    let indented_block = sigil_quote!(TypeScript {
        interface Wrapper {
            payload: $T(TypeName::structural_object(vec![
                StructuralObjectMember::property("status", TypeName::integer_literal("201")),
                StructuralObjectMember::property("message", TypeName::primitive("string")),
            ]));
        }
    })
    .unwrap();
    let rendered = FileSpec::builder_with("wrapper.ts", TypeScript::new().with_indent("  "))
        .add_code(indented_block)
        .build()
        .unwrap()
        .render(30)
        .unwrap();
    assert_eq!(
        rendered,
        "interface Wrapper {\n  payload: {\n    status: 201;\n    message: string;\n  };\n}\n"
    );
}

#[test]
fn duplicate_member_names_fail_closed() {
    for members in [
        vec![
            StructuralObjectMember::property("id", TypeName::primitive("string")),
            StructuralObjectMember::property("id", TypeName::primitive("number")),
        ],
        vec![
            StructuralObjectMember::method("run", vec![], vec![]),
            StructuralObjectMember::method("run", vec![], vec![TypeName::primitive("number")]),
        ],
        vec![
            StructuralObjectMember::property("value", TypeName::primitive("string")),
            StructuralObjectMember::method("value", vec![], vec![]),
        ],
    ] {
        let error = render_ts_err(TypeScript::new(), TypeName::structural_object(members));
        assert!(
            matches!(
                error.source_preparation(),
                Some(SourcePreparationError::UnsupportedTypeName { language, reason, .. })
                    if language == "ts" && reason.contains("distinct names")
            ),
            "{error}"
        );
    }
}

#[test]
fn invalid_nested_types_report_member_diagnostic_paths() {
    let invalid_prop = TypeName::structural_object(vec![StructuralObjectMember::property(
        "status",
        TypeName::integer_literal("01"),
    )]);
    let error = render_ts_err(TypeScript::new(), invalid_prop);
    assert!(
        matches!(
            error.source_preparation(),
            Some(SourcePreparationError::InvalidTypeName { context, .. })
                if context.contains("structural_object.members[0].type")
        ),
        "{error}"
    );

    let invalid_method = TypeName::structural_object(vec![StructuralObjectMember::method(
        "value",
        vec![],
        vec![TypeName::primitive("   ")],
    )]);
    let error = render_ts_err(TypeScript::new(), invalid_method);
    assert!(
        matches!(
            error.source_preparation(),
            Some(SourcePreparationError::InvalidTypeName { context, .. })
                if context.contains("structural_object.members[0].callable.returns[0]")
        ),
        "{error}"
    );
}

#[test]
fn invalid_typescript_method_signatures_fail_closed() {
    let cases = [
        StructuralObjectMember::method(
            "multiReturn",
            vec![],
            vec![TypeName::primitive("string"), TypeName::primitive("number")],
        ),
        StructuralObjectMember::method(
            "reservedParam",
            vec![CallableParam::Single {
                name: Some("return".to_string()),
                type_name: TypeName::primitive("string"),
                presence: CallableParamPresence::Required,
            }],
            vec![],
        ),
        StructuralObjectMember::method(
            "dupParam",
            vec![
                CallableParam::Single {
                    name: Some("x".to_string()),
                    type_name: TypeName::primitive("string"),
                    presence: CallableParamPresence::Required,
                },
                CallableParam::Single {
                    name: Some("x".to_string()),
                    type_name: TypeName::primitive("number"),
                    presence: CallableParamPresence::Required,
                },
            ],
            vec![],
        ),
        StructuralObjectMember::method(
            "badOrder",
            vec![
                CallableParam::Single {
                    name: Some("a".to_string()),
                    type_name: TypeName::primitive("string"),
                    presence: CallableParamPresence::Optional,
                },
                CallableParam::Single {
                    name: Some("b".to_string()),
                    type_name: TypeName::primitive("number"),
                    presence: CallableParamPresence::Required,
                },
            ],
            vec![],
        ),
        StructuralObjectMember::method(
            "nonFinalRest",
            vec![
                CallableParam::Repeated {
                    name: Some("xs".to_string()),
                    element_type: TypeName::primitive("string"),
                },
                CallableParam::Single {
                    name: Some("last".to_string()),
                    type_name: TypeName::primitive("number"),
                    presence: CallableParamPresence::Required,
                },
            ],
            vec![],
        ),
        StructuralObjectMember::method(
            "unsupportedParamType",
            vec![CallableParam::Single {
                name: Some("ptr".to_string()),
                type_name: TypeName::pointer(TypeName::primitive("number")),
                presence: CallableParamPresence::Required,
            }],
            vec![],
        ),
    ];

    for member in cases {
        let error = render_ts_err(TypeScript::new(), TypeName::structural_object(vec![member]));
        assert!(
            matches!(
                error.source_preparation(),
                Some(SourcePreparationError::UnsupportedTypeName { language, .. })
                    if language == "ts"
            ),
            "{error}"
        );
    }
}

#[test]
fn serde_json_round_trip_preserves_structural_object_members() {
    let original = TypeName::structural_object(vec![
        StructuralObjectMember::readonly_property("status", TypeName::integer_literal("201")),
        StructuralObjectMember::property("note", TypeName::primitive("string")).optional(),
        StructuralObjectMember::method(
            "value",
            vec![CallableParam::Single {
                name: Some("signal".to_string()),
                type_name: TypeName::primitive("AbortSignal"),
                presence: CallableParamPresence::Optional,
            }],
            vec![TypeName::importable_type("./models", "Problem")],
        )
        .optional(),
    ]);

    let encoded = serde_json::to_value(&original).unwrap();
    let decoded: TypeName = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded, original);
}

#[test]
fn new_method_is_quoted_while_new_property_and_contextual_keywords_stay_bare() {
    let required_new = TypeName::structural_object(vec![
        StructuralObjectMember::method("new", vec![], vec![TypeName::primitive("Instance")]),
        StructuralObjectMember::property("get", TypeName::primitive("string")),
        StructuralObjectMember::method("set", vec![], vec![]),
        StructuralObjectMember::readonly_property("readonly", TypeName::primitive("boolean")),
        StructuralObjectMember::method("constructor", vec![], vec![]),
        StructuralObjectMember::method("async", vec![], vec![]),
        StructuralObjectMember::method("static", vec![], vec![]),
        StructuralObjectMember::method("abstract", vec![], vec![]),
        StructuralObjectMember::property("__proto__", TypeName::primitive("object")),
    ]);
    assert_eq!(
        render_ts(
            TypeScript::new().with_single_quotes(),
            required_new.clone(),
            240
        ),
        "export type Subject = { 'new'(): Instance; get: string; set(): void; readonly readonly: boolean; constructor(): void; async(): void; static(): void; abstract(): void; __proto__: object };\n"
    );
    assert_eq!(
        render_ts(TypeScript::new().with_double_quotes(), required_new, 240),
        "export type Subject = { \"new\"(): Instance; get: string; set(): void; readonly readonly: boolean; constructor(): void; async(): void; static(): void; abstract(): void; __proto__: object };\n"
    );

    let optional_new_method = TypeName::structural_object(vec![
        StructuralObjectMember::method("new", vec![], vec![TypeName::primitive("Instance")])
            .optional(),
    ]);
    assert_eq!(
        render_ts(TypeScript::new(), optional_new_method, 80),
        "export type Subject = { 'new'?(): Instance };\n"
    );

    let new_property = TypeName::structural_object(vec![
        StructuralObjectMember::readonly_property("new", TypeName::primitive("string")).optional(),
    ]);
    assert_eq!(
        render_ts(TypeScript::new(), new_property, 80),
        "export type Subject = { readonly new?: string };\n"
    );
}

#[test]
fn structural_object_composes_in_nested_type_positions_and_raw_content_imports() {
    let status = TypeName::structural_object(vec![StructuralObjectMember::property(
        "status",
        TypeName::integer_literal("201"),
    )]);

    assert_eq!(
        render_ts(
            TypeScript::new(),
            TypeName::associated_type(status.clone(), None, "status"),
            80,
        ),
        "export type Subject = { status: 201 }['status'];\n"
    );
    assert_eq!(
        render_ts(
            TypeScript::new(),
            TypeName::map(TypeName::primitive("string"), status.clone()),
            80,
        ),
        "export type Subject = Record<string, { status: 201 }>;\n"
    );
    assert_eq!(
        render_ts(
            TypeScript::new(),
            TypeName::tuple(vec![status.clone(), TypeName::primitive("string")]),
            80,
        ),
        "export type Subject = [{ status: 201 }, string];\n"
    );
    assert_eq!(
        render_ts(
            TypeScript::new(),
            TypeName::callable(vec![], vec![status.clone()]),
            80,
        ),
        "export type Subject = () => { status: 201 };\n"
    );
    assert_eq!(
        render_ts(
            TypeScript::new(),
            TypeName::intersection(vec![
                TypeName::callable(vec![], vec![TypeName::primitive("void")]),
                status,
            ]),
            80,
        ),
        "export type Subject = (() => void) & { status: 201 };\n"
    );

    let with_import = TypeName::structural_object(vec![StructuralObjectMember::method(
        "value",
        vec![],
        vec![TypeName::importable_type("./models", "Problem")],
    )]);
    let raw_file = FileSpec::builder_with("raw.ts", TypeScript::new())
        .add_raw_with_imports(
            "export type RawAlias = { value(): Problem };\n",
            vec![with_import],
        )
        .build()
        .unwrap()
        .render(80)
        .unwrap();
    assert_eq!(
        raw_file,
        "import type { Problem } from './models';\n\nexport type RawAlias = { value(): Problem };\n"
    );
}

#[test]
fn single_long_member_and_wrapping_method_parameters_keep_valid_layout() {
    let single_member = TypeName::structural_object(vec![StructuralObjectMember::property(
        "veryLongResponseStatusFieldName",
        TypeName::primitive("VeryLongStatusLiteralUnion"),
    )]);
    assert_eq!(
        render_ts(TypeScript::new(), single_member, 50),
        "export type Subject = {\n  veryLongResponseStatusFieldName: VeryLongStatusLiteralUnion;\n};\n"
    );

    let long_method = TypeName::structural_object(vec![
        StructuralObjectMember::property("status", TypeName::integer_literal("200")),
        StructuralObjectMember::method(
            "transform",
            vec![
                CallableParam::Single {
                    name: Some("firstPayload".to_string()),
                    type_name: TypeName::primitive("FirstRequestPayload"),
                    presence: CallableParamPresence::Required,
                },
                CallableParam::Single {
                    name: Some("secondPayload".to_string()),
                    type_name: TypeName::primitive("SecondRequestPayload"),
                    presence: CallableParamPresence::Required,
                },
            ],
            vec![TypeName::primitive("TransformResult")],
        ),
    ]);
    let wrapped = render_ts(TypeScript::new(), long_method, 60);
    assert_eq!(
        wrapped,
        "export type Subject = {\n  status: 200;\n  transform(\n    firstPayload: FirstRequestPayload,\n    secondPayload: SecondRequestPayload,\n  ): TransformResult;\n};\n"
    );
}
