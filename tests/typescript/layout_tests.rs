use sigil_stitch::lang::typescript::TypeScript;
use sigil_stitch::prelude::*;

#[test]
fn uses_semicolons_false_omits_semicolons_across_declarations_objects_and_imports() {
    let lang = TypeScript::new().with_semicolons(false);
    let payload = TypeName::structural_object(vec![
        StructuralObjectMember::property("status", TypeName::primitive("number")),
        StructuralObjectMember::property("message", TypeName::primitive("string")),
    ]);

    let file = FileSpec::builder_with("no_semi.ts", lang)
        .add_import(ImportSpec::named_type("./http", "RequestInit"))
        .add_import(ImportSpec::named_type("./http", "ResponseBody"))
        .add_type(
            TypeSpec::builder("Payload", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(payload.clone())
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Envelope", TypeKind::Interface)
                .visibility(Visibility::Public)
                .add_field(FieldSpec::builder("payload", payload).build().unwrap())
                .add_method(
                    FunSpec::builder("reset")
                        .returns(vec![TypeName::primitive("void")])
                        .build()
                        .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let wide = file.render(120).unwrap();
    assert!(
        wide.contains("import type { RequestInit, ResponseBody } from './http'\n"),
        "{wide}"
    );
    // Flat single-line structural objects still separate members with "; " for valid TS syntax.
    assert!(
        wide.contains("export type Payload = { status: number; message: string }\n"),
        "{wide}"
    );
    assert!(
        wide.contains("  payload: { status: number; message: string }\n"),
        "{wide}"
    );
    assert!(wide.contains("  reset(): void\n"), "{wide}");

    let narrow = file.render(30).unwrap();
    assert!(
        narrow.contains("import type {\n  RequestInit,\n  ResponseBody,\n} from './http'\n"),
        "{narrow}"
    );
    assert!(
        narrow.contains("export type Payload = {\n  status: number\n  message: string\n}\n"),
        "{narrow}"
    );
    assert!(
        narrow.contains("  payload: {\n    status: number\n    message: string\n  }\n"),
        "{narrow}"
    );
    assert!(!narrow.contains(';'), "{narrow}");
}

#[test]
fn width_aware_imports_preserve_single_name_and_wrap_multi_name_with_config() {
    let single_long = FileSpec::builder_with("single.ts", TypeScript::new())
        .add_import(ImportSpec::named_type(
            "./very/long/configuration/module/path",
            "VeryLongConfigurationObject",
        ))
        .build()
        .unwrap();
    // Single-name imports stay single-line and import-only files end with one newline.
    assert_eq!(
        single_long.render(40).unwrap(),
        "import type { VeryLongConfigurationObject } from './very/long/configuration/module/path';\n"
    );

    let multi = |lang: TypeScript| {
        FileSpec::builder_with("multi.ts", lang)
            .add_import(ImportSpec::named_type("./http", "RequestInit"))
            .add_import(ImportSpec::named_type("./http", "ResponseBody"))
            .build()
            .unwrap()
    };

    assert_eq!(
        multi(TypeScript::new()).render(80).unwrap(),
        "import type { RequestInit, ResponseBody } from './http';\n"
    );
    assert_eq!(
        multi(TypeScript::new()).render(40).unwrap(),
        "import type {\n  RequestInit,\n  ResponseBody,\n} from './http';\n"
    );
    assert_eq!(
        multi(TypeScript::new().with_double_quotes().with_indent("    "))
            .render(40)
            .unwrap(),
        "import type {\n    RequestInit,\n    ResponseBody,\n} from \"./http\";\n"
    );
    assert_eq!(
        multi(TypeScript::new().with_indent("\t").with_semicolons(false))
            .render(40)
            .unwrap(),
        "import type {\n\tRequestInit,\n\tResponseBody,\n} from './http'\n"
    );
}

#[test]
fn flattened_unions_and_adopted_vs_delimited_slot_grouping() {
    let nested = TypeName::union(vec![
        TypeName::primitive("VeryLongAlpha"),
        TypeName::union(vec![
            TypeName::primitive("VeryLongBeta"),
            TypeName::optional(TypeName::primitive("VeryLongGamma")),
        ]),
    ]);
    let nested_file = FileSpec::builder_with("nested.ts", TypeScript::new())
        .add_type(
            TypeSpec::builder("Nested", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(nested)
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    let nested_narrow = nested_file.render(35).unwrap();
    assert!(!nested_narrow.contains("| |"), "{nested_narrow}");
    assert_eq!(
        nested_narrow,
        "export type Nested =\n  | VeryLongAlpha\n  | VeryLongBeta\n  | VeryLongGamma\n  | null;\n"
    );

    // Adopted alias RHS breaks `=` and union together at width 50.
    let adopted = FileSpec::builder_with("adopted.ts", TypeScript::new())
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
    assert_eq!(
        adopted.render(50).unwrap(),
        "export type VeryLongTypeAliasName =\n  | ShortA\n  | ShortB;\n"
    );
    assert_eq!(
        adopted.render(55).unwrap(),
        "export type VeryLongTypeAliasName = ShortA | ShortB;\n"
    );

    // Delimited slot union keeps its own group inside Record<string, ...>.
    let record_union = FileSpec::builder_with("record.ts", TypeScript::new())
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
    assert_eq!(
        record_union.render(80).unwrap(),
        "export type Accounts = Record<\n  string,\n  VeryLongUserAccount | VeryLongAdminAccount\n>;\n"
    );
    assert_eq!(
        record_union.render(40).unwrap(),
        "export type Accounts = Record<\n  string,\n  | VeryLongUserAccount\n  | VeryLongAdminAccount\n>;\n"
    );

    // Parenthesized union operands wrap cleanly inside array / intersection.
    let paren_union = FileSpec::builder_with("paren.ts", TypeScript::new())
        .add_type(
            TypeSpec::builder("Items", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::readonly_array(TypeName::union(vec![
                    TypeName::primitive("VeryLongAlpha"),
                    TypeName::primitive("VeryLongBeta"),
                ])))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    assert_eq!(
        paren_union.render(30).unwrap(),
        "export type Items = readonly (\n  | VeryLongAlpha\n  | VeryLongBeta\n)[];\n"
    );
}

#[test]
fn trailing_comma_rules_forbid_type_arguments_and_rest_parameters() {
    let file = FileSpec::builder_with("commas.ts", TypeScript::new())
        .add_type(
            TypeSpec::builder("Mapped", TypeKind::TypeAlias)
                .visibility(Visibility::Public)
                .extends(TypeName::map(
                    TypeName::primitive("VeryLongKeyType"),
                    TypeName::primitive("VeryLongValueType"),
                ))
                .build()
                .unwrap(),
        )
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
                    vec![TypeName::primitive("void")],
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
                .body(CodeBlock::of("return;\n", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let rendered = file.render(40).unwrap();
    assert!(
        rendered.contains("Record<\n  VeryLongKeyType,\n  VeryLongValueType\n>;"),
        "{rendered}"
    );
    assert!(
        rendered.contains("(\n  first: VeryLongFirst,\n  ...rest: VeryLongRest[]\n) => void;"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "export function collect(\n  first: VeryLongFirst,\n  ...rest: VeryLongRest[]\n): void {"
        ),
        "{rendered}"
    );
}

#[test]
fn single_object_hugging_respects_defaults_and_constructor_properties() {
    let options = TypeName::structural_object(vec![
        StructuralObjectMember::property("host", TypeName::primitive("string")),
        StructuralObjectMember::property("port", TypeName::primitive("number")),
    ]);

    let file = FileSpec::builder_with("hugging.ts", TypeScript::new())
        .add_function(
            FunSpec::builder("connect")
                .visibility(Visibility::Public)
                .add_param(ParameterSpec::new("options", options.clone()).unwrap())
                .returns(vec![TypeName::primitive("void")])
                .body(CodeBlock::of("return;\n", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_function(
            FunSpec::builder("connectDefault")
                .visibility(Visibility::Public)
                .add_param(
                    ParameterSpec::builder("options", options.clone())
                        .default_value(CodeBlock::of("{}", ()).unwrap())
                        .build()
                        .unwrap(),
                )
                .returns(vec![TypeName::primitive("void")])
                .body(CodeBlock::of("return;\n", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Client", TypeKind::Class)
                .visibility(Visibility::Public)
                .add_method(
                    FunSpec::builder("constructor")
                        .add_param(
                            ParameterSpec::builder("options", options.clone())
                                .is_property()
                                .build()
                                .unwrap(),
                        )
                        .body(CodeBlock::of("return;\n", ()).unwrap())
                        .build()
                        .unwrap(),
                )
                .add_property(
                    PropertySpec::builder("config", options)
                        .setter("next", CodeBlock::of("this.options = next;\n", ()).unwrap())
                        .build()
                        .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let rendered = file.render(35).unwrap();
    assert!(
        rendered.contains(
            "export function connect(options: {\n  host: string;\n  port: number;\n}): void {"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "export function connectDefault(\n  options: {\n    host: string;\n    port: number;\n  } = {},\n): void {"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "  constructor(\n    readonly options: {\n      host: string;\n      port: number;\n    },\n  ) {"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("  set config(next: {\n    host: string;\n    port: number;\n  }) {"),
        "{rendered}"
    );
}

#[test]
fn multi_bound_and_union_bound_type_parameters_preserve_precedence() {
    let iface = TypeSpec::builder("Box", TypeKind::Interface)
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
                .with_bound(TypeName::union(vec![
                    TypeName::primitive("VeryLongLeftBound"),
                    TypeName::primitive("VeryLongRightBound"),
                ]))
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("value")
                .returns(vec![TypeName::parameter("T")])
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let output = FileSpec::builder_with("bounds.ts", TypeScript::new())
        .add_type(iface)
        .build()
        .unwrap()
        .render(40)
        .unwrap();
    assert_eq!(
        output,
        "export interface Box<\n  T extends (Alpha | Beta) & Gamma,\n  U extends\n    | VeryLongLeftBound\n    | VeryLongRightBound,\n> {\n  value(): T;\n}\n"
    );
}
