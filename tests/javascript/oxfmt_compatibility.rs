use sigil_stitch::lang::javascript::JavaScript;
use sigil_stitch::prelude::*;

use crate::shared::oxfmt::{OxfmtOptions, assert_oxfmt_file as assert_file};

const WIDTHS: [usize; 4] = [40, 60, 80, 100];

fn assert_oxfmt_file(file: &FileSpec, lang: &JavaScript, widths: &[usize]) {
    assert_file(file, OxfmtOptions::from_javascript(lang), widths);
}

fn param(name: &str) -> ParameterSpec {
    ParameterSpec::new(name, TypeName::primitive("")).unwrap()
}

fn stmt_body(statement: &str) -> CodeBlock {
    let mut body = CodeBlock::builder();
    body.add_statement("%L", statement);
    body.build().unwrap()
}

#[test]
#[ignore = "requires oxfmt 0.85.0; run scripts/check-oxfmt-javascript.sh"]
fn classes_fields_accessors_enums_and_functions_are_oxfmt_fixed_points() {
    for lang in [JavaScript::new(), JavaScript::new().with_semicolons(false)] {
        let empty_class = TypeSpec::builder("Empty", TypeKind::Class)
            .visibility(Visibility::Public)
            .build()
            .unwrap();

        let empty_child = TypeSpec::builder("EmptyChild", TypeKind::Class)
            .visibility(Visibility::Public)
            .extends(TypeName::primitive("BaseService"))
            .build()
            .unwrap();

        let direction_enum = TypeSpec::builder("Direction", TypeKind::Enum)
            .visibility(Visibility::Public)
            .doc("Cardinal directions.")
            .add_variant(
                EnumVariantSpec::builder("Up")
                    .discriminant(CodeBlock::of("'UP'", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_variant(EnumVariantSpec::new("Down").unwrap())
            .add_variant(EnumVariantSpec::new("VeryLongDirectionVariantName").unwrap())
            .build()
            .unwrap();

        let service_class = TypeSpec::builder("Service", TypeKind::Class)
            .visibility(Visibility::Public)
            .extends(TypeName::primitive("BaseService"))
            .add_field(
                FieldSpec::builder("#count", TypeName::primitive(""))
                    .initializer(CodeBlock::of("0", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("defaultTimeout", TypeName::primitive(""))
                    .is_static()
                    .initializer(CodeBlock::of("getVeryLongDefaultTimeout()", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("endpoint", TypeName::primitive(""))
                    .initializer(CodeBlock::of("resolveDefaultEndpoint()", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_property(
                PropertySpec::builder("count", TypeName::primitive(""))
                    .getter(stmt_body("return this.#count"))
                    .setter("next", stmt_body("this.#count = next"))
                    .build()
                    .unwrap(),
            )
            .add_property(
                PropertySpec::builder("veryLongPropertyName", TypeName::primitive(""))
                    .setter(
                        "veryLongParameterName",
                        stmt_body("this.set(veryLongParameterName)"),
                    )
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("constructor")
                    .add_param(param("veryLongFirstOption"))
                    .add_param(param("veryLongSecondOption"))
                    .delegation(CodeBlock::of("super(veryLongFirstOption)", ()).unwrap())
                    .body(stmt_body("this.set(veryLongSecondOption)"))
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("collect")
                    .is_async()
                    .add_param(param("veryLongFirstParam"))
                    .add_param(
                        ParameterSpec::builder("veryLongRestParams", TypeName::primitive(""))
                            .variadic()
                            .build()
                            .unwrap(),
                    )
                    .body(stmt_body("return veryLongFirstParam"))
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let default_fn = FunSpec::builder("greet")
            .visibility(Visibility::Public)
            .add_param(
                ParameterSpec::builder("veryLongName", TypeName::primitive(""))
                    .default_value(CodeBlock::of("getVeryLongDefaultName()", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .body(stmt_body("return veryLongName"))
            .build()
            .unwrap();

        let structured_default_fn = FunSpec::builder("connect")
            .visibility(Visibility::Public)
            .add_param(
                ParameterSpec::builder("options", TypeName::primitive(""))
                    .default_value(
                        sigil_quote!(JavaScript {
                            { veryLongHostName: $S("localhost"), veryLongPortNumber: 8080 }
                        })
                        .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .body(stmt_body("return options"))
            .build()
            .unwrap();

        let rest_fn = FunSpec::builder("dispatch")
            .visibility(Visibility::Public)
            .add_param(param("veryLongTargetName"))
            .add_param(
                ParameterSpec::builder("veryLongPayloadArgs", TypeName::primitive(""))
                    .variadic()
                    .build()
                    .unwrap(),
            )
            .body(stmt_body("return veryLongTargetName"))
            .build()
            .unwrap();

        let file = FileSpec::builder_with("declarations.js", lang.clone())
            .add_type(empty_class)
            .add_type(empty_child)
            .add_type(direction_enum)
            .add_type(service_class)
            .add_function(default_fn)
            .add_function(structured_default_fn)
            .add_function(rest_fn)
            .build()
            .unwrap();

        assert_oxfmt_file(&file, &lang, &WIDTHS);
    }
}

#[test]
#[ignore = "requires oxfmt 0.85.0; run scripts/check-oxfmt-javascript.sh"]
fn imports_module_extensions_and_configuration_variants_are_oxfmt_fixed_points() {
    let configs = [
        ("imports_default.js", JavaScript::new()),
        (
            "imports_no_semi.js",
            JavaScript::new().with_semicolons(false),
        ),
        ("imports_double.js", JavaScript::new().with_double_quotes()),
        ("imports_four.js", JavaScript::new().with_indent("    ")),
        ("imports_tab.js", JavaScript::new().with_indent("\t")),
        (
            "imports_combo.mjs",
            JavaScript::esm()
                .with_semicolons(false)
                .with_double_quotes()
                .with_indent("    "),
        ),
    ];

    for (filename, lang) in configs {
        let import_only = FileSpec::builder_with(filename, lang.clone())
            .add_import(ImportSpec::named(
                "./very/long/config/path",
                "VeryLongConfigurationObject",
            ))
            .add_import(ImportSpec::named("./http", "requestHandler"))
            .add_import(ImportSpec::named("./http", "responseParser"))
            .add_import(ImportSpec::named("./runtime", "alphaHandler"))
            .add_import(ImportSpec::named("./runtime", "betaHandler"))
            .build()
            .unwrap();
        assert_oxfmt_file(&import_only, &lang, &WIDTHS);

        let with_member = FileSpec::builder_with(filename, lang.clone())
            .add_code(
                sigil_quote!(JavaScript {
                    const first = $T(TypeName::importable("./http", "requestHandler"));
                    const second = $T(TypeName::importable("./http", "responseParser"));
                    export const registry = Object.freeze({ first, second, label: $S("api") });
                })
                .unwrap(),
            )
            .build()
            .unwrap();
        assert_oxfmt_file(&with_member, &lang, &WIDTHS);
    }

    // Explicit `.cjs` CommonJS module check across semi/quote variants.
    for lang in [
        JavaScript::cjs(),
        JavaScript::cjs()
            .with_semicolons(false)
            .with_double_quotes(),
    ] {
        let cjs_file = FileSpec::builder_with("module.cjs", lang.clone())
            .add_code(
                sigil_quote!(JavaScript {
                    const { veryLongFirstExport, veryLongSecondExport } = require($S("./helpers"));
                    const Direction = Object.freeze({ Up: $S("UP"), Down: $S("DOWN"), Left: $S("LEFT") });
                    module.exports = { Direction, veryLongFirstExport, veryLongSecondExport };
                })
                .unwrap(),
            )
            .build()
            .unwrap();
        assert_oxfmt_file(&cjs_file, &lang, &WIDTHS);
    }
}

#[test]
#[ignore = "requires oxfmt 0.85.0; run scripts/check-oxfmt-javascript.sh"]
fn quoted_javascript_groups_hugging_and_expressions_are_oxfmt_fixed_points() {
    for lang in [JavaScript::new(), JavaScript::new().with_semicolons(false)] {
        let block = sigil_quote!(JavaScript {
            const config = { timeout: 5000, retries: 3, endpoint: $S("https://example.com") };
            const nested = { firstLongKey: 1, secondLongKey: { innerAlpha: 2, innerBeta: 3 } };
            const event = { type: $S("click"), id: 1, payload: veryLongPayloadValue };
            const emptyObj = {};
            const emptyArr = [];
            export const Direction = Object.freeze({ Up: $S("UP"), Down: $S("DOWN"), Left: $S("LEFT") });
            createClient({});
            createClient({ host: $S("localhost") });
            createClient({ host: $S("localhost"), port: 8080 });
            createClient({ url: $S("https://very-long-api.example.com/v1/endpoint"), timeout: 5000 });
            veryLongFunctionNameThatDefinitelyExceedsFortyColumns({ host: $S("localhost"), port: 8080 });
            createClient([firstVeryLongItem, secondVeryLongItem]);
            call(veryLongFirstArgument, ...veryLongSpreadArguments);
            const arrSpread = [firstVeryLongItem, ...veryLongRestItems];
            const objSpread = { firstVeryLongKey: 1, ...veryLongRestProps };
            const { veryLongFirstPropertyName, veryLongSecondPropertyName } = person;
            const { veryLongFirstProperty: aliasProp, ...veryLongRestProps } = person;
            const [veryLongFirstItem, ...veryLongRestItems] = items;
            const { name, age } = person;
            const t = c ? { a: 1 } : { b: 2 };
            const [firstItem, { veryLongPropertyKey, ...veryLongRestProps }] = items;
            const { defaultItems = [veryLongFirst, ...veryLongSpread] } = source;
            const flags = [veryLongKeyName in targetObject, anotherLongKeyName in targetObject];
            const ok = a < b && c > d;
            const r = Alpha < Beta && Gamma > Delta;
            const cmpCall = foo(Alpha < Beta, Gamma > Delta);
            const computed = { [computedKeyName]: computedValue, extraField: 1 };
            function connect({ veryLongHostName, veryLongPortNumber }) {
                return veryLongHostName;
            }
            function veryLongFunctionNameThatExceedsFortyColumns({ host, port }) {
                return host;
            }
            function unpack([veryLongFirst, ...veryLongRest]) {
                return veryLongFirst;
            }
            const extract = ({ veryLongFirstField, ...veryLongRestFields }) => x;
            const greet = (name) => {
                return $S("Hello, ") + name;
            };
            const fnExpr = function (veryLongFirstParam, ...veryLongRestParams) {
                return veryLongFirstParam;
            };
            function* gen(veryLongFirstParam, ...veryLongRestParams) {
                yield veryLongFirstParam;
            }
            class Collector {
                #collect(veryLongFirstParam, ...veryLongRestParams) {
                    return veryLongFirstParam;
                }
                *gen(veryLongFirstParam, ...veryLongRestParams) {
                    yield veryLongFirstParam;
                }
                collect(veryLongFirstParam, ...veryLongRestParams) {
                    return veryLongFirstParam;
                }
                emptyRest(veryLongFirstParam, ...veryLongRestParams) {}
                emptyDestr({ veryLongHostName, ...veryLongRest }) {}
            }
            const objWithMethod = { a: 1, collect(veryLongFirstParam, ...veryLongRestParams) {} };
            outer: {
                break outer;
            }
            for (const [veryLongFirst, ...veryLongRest] of items) {
                run(veryLongFirst);
            }
            for (const { veryLongFirstKey, ...veryLongRestKeys } of items) {
                run(veryLongFirstKey);
            }
            const { [computedKeyName]: computedAlias, ...veryLongRestKeys } = source;
            function veryLongFunctionNameThatExceedsFortyColumns({}) {
                return 1;
            }
            export default { host: $S("localhost"), port: 8080 };
        })
        .unwrap();

        let file = FileSpec::builder_with("quoted_groups.js", lang.clone())
            .add_code(block)
            .build()
            .unwrap();
        assert_oxfmt_file(&file, &lang, &WIDTHS);

        let default_arrow = sigil_quote!(JavaScript {
            export default (name) => {
                return name;
            };
        })
        .unwrap();
        let arrow_file = FileSpec::builder_with("default_arrow.js", lang.clone())
            .add_code(default_arrow)
            .build()
            .unwrap();
        assert_oxfmt_file(&arrow_file, &lang, &WIDTHS);
    }

    // `$for` loops across 0 / 1 / N items, including rest-parameter loop clamping.
    let lang = JavaScript::new();
    let cases: [(&str, &[&str]); 3] = [
        ("quoted_loop_empty.js", &[]),
        ("quoted_loop_one.js", &["veryLongSingleArgumentName"]),
        (
            "quoted_loop_many.js",
            &[
                "veryLongFirstArgumentName",
                "veryLongSecondArgumentName",
                "veryLongThirdArgumentName",
            ],
        ),
    ];
    for (filename, items) in cases {
        let rest_params = ["veryLongRestParam"];
        let loop_block = sigil_quote!(JavaScript {
            const arr = [$for(item in items; separator = ", ") { $N(*item) }];
            const obj = { $for(item in items; separator = ", ") { $N(*item): 1 } };
            const res = invoke($for(item in items; separator = ", ") { $N(*item) });
            function collectRest($for(p in &rest_params; separator = ", ", trailing = true) { ...$N(*p) }) {
                return res;
            }
        })
        .unwrap();
        let loop_file = FileSpec::builder_with(filename, lang.clone())
            .add_code(loop_block)
            .build()
            .unwrap();
        assert_oxfmt_file(&loop_file, &lang, &WIDTHS);
    }
}

#[test]
#[ignore = "requires oxfmt 0.85.0; run scripts/check-oxfmt-javascript.sh"]
fn quoted_javascript_inline_comments_are_oxfmt_fixed_points() {
    for lang in [JavaScript::new(), JavaScript::new().with_semicolons(false)] {
        let block = sigil_quote!(JavaScript {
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
        })
        .unwrap();

        let file = FileSpec::builder_with("quoted_comments.js", lang.clone())
            .add_code(block)
            .build()
            .unwrap();
        assert_oxfmt_file(&file, &lang, &WIDTHS);
    }
}
