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

#[test]
fn quoted_object_hugging_rolls_back_only_when_first_line_overflows() {
    let block = sigil_quote!(TypeScript {
        createClient({ url: $S("https://very-long-api.example.com/v1/endpoint"), timeout: 5000 });
        veryLongFunctionNameThatDefinitelyExceedsFortyColumns({ host: $S("localhost"), port: 8080 });
        createClient([firstVeryLongItem, secondVeryLongItem]);
        createClient({});
    })
    .unwrap();

    let rendered = FileSpec::builder_with("hugging.ts", TypeScript::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(40)
        .unwrap();

    assert_eq!(
        rendered,
        concat!(
            "createClient({\n",
            "  url: 'https://very-long-api.example.com/v1/endpoint',\n",
            "  timeout: 5000,\n",
            "});\n",
            "veryLongFunctionNameThatDefinitelyExceedsFortyColumns(\n",
            "  { host: 'localhost', port: 8080 },\n",
            ");\n",
            "createClient([\n",
            "  firstVeryLongItem,\n",
            "  secondVeryLongItem,\n",
            "]);\n",
            "createClient({});\n",
        )
    );
}

#[test]
fn quoted_trailing_comma_policy_separates_type_args_rest_and_spread() {
    let type_args = ["VeryLongFirstTypeArg", "VeryLongSecondTypeArg"];
    let block = sigil_quote!(TypeScript {
        const res = call(veryLongFirstArgument, ...veryLongSpreadArguments);
        function collect(veryLongFirstParam: string, ...veryLongRestParams: string[]): void {
            return;
        }
        const { veryLongFirstProperty, ...veryLongRestProps } = person;
        const [veryLongFirstItem, ...veryLongRestItems] = items;
        const { typedAlpha, typedBeta }: Props = source;
        const picked = pick<$for(arg in &type_args; separator = ", ", trailing = true) { $N(*arg) }>(res);
        function pair<VeryLongFirstParam, VeryLongSecondParam>(first: VeryLongFirstParam): void {
            return;
        }
    })
    .unwrap();

    let rendered = FileSpec::builder_with("roles.ts", TypeScript::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(40)
        .unwrap();

    assert!(
        rendered.contains("call(\n  veryLongFirstArgument,\n  ...veryLongSpreadArguments,\n);"),
        "call spread keeps trailing comma:\n{rendered}"
    );
    assert!(
        rendered.contains(
            "function collect(\n  veryLongFirstParam: string,\n  ...veryLongRestParams: string[]\n): void {"
        ),
        "rest parameter forbids trailing comma:\n{rendered}"
    );
    assert!(
        rendered.contains("const {\n  veryLongFirstProperty,\n  ...veryLongRestProps\n} = person;"),
        "object rest destructuring forbids trailing comma:\n{rendered}"
    );
    assert!(
        rendered.contains("const [\n  veryLongFirstItem,\n  ...veryLongRestItems\n] = items;"),
        "array rest destructuring forbids trailing comma:\n{rendered}"
    );
    assert!(
        rendered.contains("const {\n  typedAlpha,\n  typedBeta,\n}: Props = source;"),
        "typed object destructuring stays a statement and wraps cleanly:\n{rendered}"
    );
    assert!(
        rendered.contains(
            "const picked = pick<\n  VeryLongFirstTypeArg,\n  VeryLongSecondTypeArg\n>(res);"
        ),
        "TypeArguments clamp even trailing = true loops to Never:\n{rendered}"
    );
    assert!(
        rendered.contains("function pair<\n  VeryLongFirstParam,\n  VeryLongSecondParam,\n>("),
        "TypeParameters emit IfBroken trailing comma:\n{rendered}"
    );
}

#[test]
fn quoted_comparisons_nested_generics_and_mapped_types_stay_accurate() {
    let block = sigil_quote!(TypeScript {
        const cmpLower = a < b && c > d;
        const cmpUpper = Alpha < Beta && Gamma > Delta;
        const nested = makeMap<string, Record<VeryLongKeyName, VeryLongValueName>>();
        type Readonly<T> = { readonly [K in keyof T]: T[K]; };
        type LongMapped<T> = { readonly [VeryLongMappedKeyName in keyof T]: T[VeryLongMappedKeyName]; };
        const computed = { [veryLongComputedPropertyKey]: value, other: 1 };
    })
    .unwrap();

    let rendered = FileSpec::builder_with("generics_and_cmp.ts", TypeScript::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(40)
        .unwrap();

    assert!(
        rendered.contains("const cmpLower = a < b && c > d;"),
        "{rendered}"
    );
    assert!(
        rendered.contains("const cmpUpper = Alpha < Beta && Gamma > Delta;"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "const nested = makeMap<\n  string,\n  Record<\n    VeryLongKeyName,\n    VeryLongValueName\n  >\n>();"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("{readonly [K in keyof T]: T[K];};"),
        "{rendered}"
    );
    assert!(
        rendered
            .contains("{readonly [VeryLongMappedKeyName in keyof T]: T[VeryLongMappedKeyName];};"),
        "mapped-type key bracket must never receive an array trailing comma:\n{rendered}"
    );
    assert!(
        rendered.contains(
            "const computed = {\n  [veryLongComputedPropertyKey]: value,\n  other: 1,\n};"
        ),
        "computed property key bracket must never receive an array trailing comma:\n{rendered}"
    );
}

#[test]
fn quoted_typescript_inline_comments_place_separators_before_suffix_without_drift() {
    let block = sigil_quote!(TypeScript {
        $comment("Standalone header comment");
        const result = computeValue(firstArg, secondArg) $comment("trailing note that is definitely longer than eighty columns total");
        const callA = f(a, $comment("A") b);
        const callB = f(a $comment("A"), b);
        const callLast = f(a, b $comment("last"));
        const callLastExplicit = f(a, b, $comment("last"));
        const hugged = createClient({ host: $S("localhost"), $comment("primary host") port: 8080 });
        if (ready) $comment("enter branch") {
            start();
        }
    })
    .unwrap();

    let wide = FileSpec::builder_with("comments.ts", TypeScript::new())
        .add_code(block.clone())
        .build()
        .unwrap()
        .render(80)
        .unwrap();
    assert!(
        wide.contains(
            "// Standalone header comment\nconst result = computeValue(firstArg, secondArg); // trailing note that is definitely longer than eighty columns total\n"
        ),
        "statement-trailing comment ignores width and renders after semicolon:\n{wide}"
    );
    assert!(
        wide.contains("const callA = f(\n  a, // A\n  b,\n);\n"),
        "comma-then-comment attaches to first item without drifting:\n{wide}"
    );
    assert!(
        wide.contains("const callB = f(\n  a, // A\n  b,\n);\n"),
        "comment-then-comma produces identical layout:\n{wide}"
    );
    assert!(
        wide.contains("const callLast = f(\n  a,\n  b, // last\n);\n"),
        "last item comment places trailing comma before suffix:\n{wide}"
    );
    assert!(
        wide.contains("const callLastExplicit = f(\n  a,\n  b, // last\n);\n"),
        "explicit trailing comma before last comment avoids double comma:\n{wide}"
    );
    assert!(
        wide.contains(
            "const hugged = createClient({\n  host: 'localhost', // primary host\n  port: 8080,\n});\n"
        ),
        "list comment breaks inner object while keeping outer hugging call intact:\n{wide}"
    );
    assert!(
        wide.contains("if (ready) { // enter branch\n  start();\n}\n"),
        "control-header comment renders after opening brace:\n{wide}"
    );

    let narrow = FileSpec::builder_with("comments.ts", TypeScript::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(40)
        .unwrap();
    assert!(
        narrow.contains(
            "const result = computeValue(\n  firstArg,\n  secondArg,\n); // trailing note that is definitely longer than eighty columns total\n"
        ),
        "narrow width wraps code while keeping semicolon before trailing comment:\n{narrow}"
    );
}

#[test]
fn quoted_typescript_edge_cases_preserve_braces_comparisons_rest_and_comments() {
    let union_ty = TypeName::union(vec![
        TypeName::primitive("VeryLongUserAccount"),
        TypeName::primitive("VeryLongAdminAccount"),
    ]);
    let rest_params = ["veryLongRestArg: string[]"];

    let block = sigil_quote!(TypeScript {
        const ternaryObj = cond ? { a: 1 } : { b: 2 };
        const nullishObj = getDefault() ?? { host: $S("localhost") } $comment("fallback");
        const typedObj: () => Obj = { a: $S("x") } $comment("typed");
        export type UnionObj = { a: string; } | { b: number; };
        const { alpha, beta }: { alpha: number } | null = source;
        const map: { [K in keyof T]: T[K] } = obj;
        const typedLit: { a: number } = val;
        type Rec = Record<string, { a: string, b: number }>;
        export default { host: $S("localhost"), port: 8080 };
        function unpack([veryLongFirst, ...veryLongRest]: string[]): void {
            return;
        }
        const [first, { veryLongPropertyKey, ...veryLongRestProps }] = items;
        const [{ veryLongOnlyKey, ...veryLongOnlyRest }] = items;
        const { items = [veryLongFirst, ...veryLongSpread] } = obj;
        class Service {
            constructor(veryLongFirst, ...veryLongRest) {
                return;
            }
            collect(veryLongFirst, ...veryLongRest) {
                return;
            }
        }
        function restLoop($for(p in &rest_params; separator = ", ", trailing = true) { ...$L(*p) }): void {
            return;
        }
        const callCmp = foo(Alpha < Beta, Gamma > Delta);
        const arrCmp = [Alpha < Beta, Gamma > Delta];
        const singleCmp = Alpha < Beta;
        const ternaryCmp = Alpha < 10 ? true : Beta > 20;
        const anon = function<VeryLongFirstParam, VeryLongSecondParam>(x: VeryLongFirstParam): void {
            return;
        };
        function* gen<VeryLongFirstParam, VeryLongSecondParam>(x: VeryLongFirstParam): void {
            return;
        }
        type Account = $T(union_ty) $comment("union note");
        if (ready) $comment("enter") {
            start();
        } else $comment("fallback") {
            stop();
        }
        const leadComment = f($comment("A") a, b);
        const parenComment = ($comment("note") value);
        const unaryComment = -$comment("neg")1;
    })
    .unwrap();

    let rendered = FileSpec::builder_with("edge_cases.ts", TypeScript::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(40)
        .unwrap();

    assert!(
        rendered.contains("const ternaryObj = cond ? { a: 1 } : {\n  b: 2,\n};"),
        "{rendered}"
    );
    assert!(
        rendered
            .contains("const nullishObj = getDefault() ?? {\n  host: 'localhost',\n}; // fallback"),
        "{rendered}"
    );
    assert!(
        rendered.contains("const typedObj: () => Obj = { a: 'x' }; // typed"),
        "{rendered}"
    );
    assert!(
        rendered.contains("export type UnionObj = {a: string;} | {b: number;};"),
        "{rendered}"
    );
    assert!(
        rendered.contains("const {\n  alpha,\n  beta,\n}: {alpha: number} | null = source;"),
        "{rendered}"
    );
    assert!(
        rendered.contains("const map: {[K in keyof T]: T[K]} = obj;"),
        "mapped type annotation must stay unstructured:\n{rendered}"
    );
    assert!(
        rendered.contains("const typedLit: {a: number} = val;"),
        "type literal before = must not become destructuring:\n{rendered}"
    );
    assert!(
        rendered.contains("type Rec = Record<\n  string,\n  {a: string, b: number}\n>;"),
        "type literal inside TypeArguments must stay unstructured:\n{rendered}"
    );
    assert!(
        rendered.contains("export default {\n  host: 'localhost',\n  port: 8080,\n};"),
        "{rendered}"
    );
    assert!(
        rendered.contains("function unpack(\n  [\n    veryLongFirst,\n    ...veryLongRest\n  ]: string[],\n): void {"),
        "array destructuring parameter must forbid trailing comma after rest:\n{rendered}"
    );
    assert!(
        rendered.contains(
            "const [\n  first,\n  {\n    veryLongPropertyKey,\n    ...veryLongRestProps\n  },\n] = items;"
        ),
        "nested object destructuring in array destructuring forbids rest trailing comma:\n{rendered}"
    );
    assert!(
        rendered.contains(
            "const [\n  {\n    veryLongOnlyKey,\n    ...veryLongOnlyRest\n  },\n] = items;"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "const {\n  items = [\n    veryLongFirst,\n    ...veryLongSpread,\n  ],\n} = obj;"
        ),
        "default spread array inside destructuring keeps trailing comma:\n{rendered}"
    );
    assert!(
        rendered.contains("constructor(\n    veryLongFirst,\n    ...veryLongRest\n  ) {"),
        "constructor rest parameter forbids trailing comma:\n{rendered}"
    );
    assert!(
        rendered.contains("collect(\n    veryLongFirst,\n    ...veryLongRest\n  ) {"),
        "untyped method rest parameter forbids trailing comma:\n{rendered}"
    );
    assert!(
        rendered.contains("function restLoop(\n  ...veryLongRestArg: string[]\n): void {"),
        "$for rest loop forbids trailing comma even with trailing = true:\n{rendered}"
    );
    assert!(
        rendered.contains("const callCmp = foo(\n  Alpha < Beta,\n  Gamma > Delta,\n);"),
        "uppercase comparison args must not fuse into a generic:\n{rendered}"
    );
    assert!(
        rendered.contains("const arrCmp = [\n  Alpha < Beta,\n  Gamma > Delta,\n];"),
        "{rendered}"
    );
    assert!(
        rendered.contains("const singleCmp = Alpha < Beta;"),
        "unmatched uppercase comparison must keep spaces:\n{rendered}"
    );
    assert!(
        rendered.contains("const ternaryCmp = Alpha < 10 ? true : Beta > 20;"),
        "{rendered}"
    );
    assert!(
        rendered
            .contains("const anon = function<\n  VeryLongFirstParam,\n  VeryLongSecondParam,\n>("),
        "anonymous generic function gets TypeParameters trailing comma:\n{rendered}"
    );
    assert!(
        rendered.contains("function* gen<\n  VeryLongFirstParam,\n  VeryLongSecondParam,\n>("),
        "generator generic function gets TypeParameters trailing comma:\n{rendered}"
    );
    assert!(
        rendered.contains(
            "type Account =\n  | VeryLongUserAccount\n  | VeryLongAdminAccount; // union note\n"
        ),
        "type alias trailing comment keeps leading space:\n{rendered}"
    );
    assert!(
        rendered.contains("if (ready) { // enter\n  start();\n} else { // fallback\n  stop();\n}"),
        "else branch inline comment preserves BranchIntent::Else and clean spacing:\n{rendered}"
    );
    assert!(
        rendered.contains("const leadComment = f(\n  a, // A\n  b,\n);"),
        "{rendered}"
    );
    assert!(
        rendered.contains("const parenComment = (value); // note"),
        "{rendered}"
    );
    assert!(
        rendered.contains("const unaryComment = -1; // neg"),
        "{rendered}"
    );
}

#[test]
fn quoted_typescript_default_type_params_commented_type_key_and_export_default_arrow() {
    let block = sigil_quote!(TypeScript {
        interface Foo<T = string> {
            value: T;
        };
        class Box {
            map<T = string>(x: T) {
                return x;
            };
        }
        const ev = { type $comment("kind") };
        export default (name: string): string => {
            return name;
        };
    })
    .unwrap();

    let rendered = FileSpec::builder_with("ts_regressions.ts", TypeScript::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(80)
        .unwrap();

    assert!(
        rendered.contains("interface Foo<T = string> {\n  value: T;\n}\n"),
        "interface with default type parameter must not emit trailing semicolon:\n{rendered}"
    );
    assert!(
        rendered.contains("  map<T = string>(x: T) {\n    return x;\n  }\n"),
        "generic method with default type parameter must not emit trailing semicolon:\n{rendered}"
    );
    assert!(
        rendered.contains("const ev = {\n  type, // kind\n};\n"),
        "`{{ type $comment(\"kind\") }}` must stay an ObjectLiteral in TypeScript:\n{rendered}"
    );
    assert!(
        rendered.contains("export default (name: string): string => {\n  return name;\n};\n"),
        "export default arrow expression must preserve StatementEnd:\n{rendered}"
    );
}
