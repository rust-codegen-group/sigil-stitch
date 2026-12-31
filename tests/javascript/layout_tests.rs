use sigil_stitch::lang::javascript::JavaScript;
use sigil_stitch::prelude::*;

fn param(name: &str) -> ParameterSpec {
    ParameterSpec::new(name, TypeName::primitive("")).unwrap()
}

fn stmt_body(statement: &str) -> CodeBlock {
    let mut body = CodeBlock::builder();
    body.add_statement("%L", statement);
    body.build().unwrap()
}

#[test]
fn semicolons_false_omits_semicolons_across_fields_enums_imports_and_arrow_expressions() {
    let lang = JavaScript::new().with_semicolons(false);

    let file = FileSpec::builder_with("no_semi.js", lang)
        .add_import(ImportSpec::named("./http", "requestHandler"))
        .add_import(ImportSpec::named("./http", "responseParser"))
        .add_type(
            TypeSpec::builder("Direction", TypeKind::Enum)
                .visibility(Visibility::Public)
                .add_variant(
                    EnumVariantSpec::builder("Up")
                        .discriminant(CodeBlock::of("'UP'", ()).unwrap())
                        .build()
                        .unwrap(),
                )
                .add_variant(EnumVariantSpec::new("Down").unwrap())
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Counter", TypeKind::Class)
                .visibility(Visibility::Public)
                .add_field(
                    FieldSpec::builder("#count", TypeName::primitive(""))
                        .initializer(CodeBlock::of("0", ()).unwrap())
                        .build()
                        .unwrap(),
                )
                .add_field(
                    FieldSpec::builder("label", TypeName::primitive(""))
                        .is_static()
                        .initializer(CodeBlock::of("'counter'", ()).unwrap())
                        .build()
                        .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .add_code(
            sigil_quote!(JavaScript {
                const greet = (name) => {
                    return $S("Hello, ") + name;
                };
                const fnExpr = function (value) {
                    return value;
                };
            })
            .unwrap(),
        )
        .build()
        .unwrap();

    let wide = file.render(120).unwrap();
    assert!(
        wide.contains("import { requestHandler, responseParser } from './http'\n"),
        "{wide}"
    );
    assert!(wide.contains("  static Up = 'UP'\n"), "{wide}");
    assert!(wide.contains("  static Down = 'Down'\n"), "{wide}");
    assert!(wide.contains("  #count = 0\n"), "{wide}");
    assert!(wide.contains("  static label = 'counter'\n"), "{wide}");
    assert!(
        wide.contains("const greet = (name) => {\n  return 'Hello, ' + name\n}\n"),
        "{wide}"
    );
    assert!(
        wide.contains("const fnExpr = function (value) {\n  return value\n}\n"),
        "{wide}"
    );
    assert!(!wide.contains(';'), "{wide}");

    let narrow = file.render(30).unwrap();
    assert!(
        narrow.contains("import {\n  requestHandler,\n  responseParser,\n} from './http'\n"),
        "{narrow}"
    );
    assert!(!narrow.contains(';'), "{narrow}");
}

#[test]
fn width_aware_imports_preserve_single_name_and_wrap_multi_name_with_config() {
    let single_long = FileSpec::builder_with("single.js", JavaScript::new())
        .add_import(ImportSpec::named(
            "./very/long/configuration/module/path",
            "VeryLongConfigurationObject",
        ))
        .build()
        .unwrap();
    // Single-name imports stay single-line and import-only files end with one newline.
    assert_eq!(
        single_long.render(40).unwrap(),
        "import { VeryLongConfigurationObject } from './very/long/configuration/module/path';\n"
    );

    let multi = |lang: JavaScript| {
        FileSpec::builder_with("multi.mjs", lang)
            .add_import(ImportSpec::named("./http", "requestHandler"))
            .add_import(ImportSpec::named("./http", "responseParser"))
            .build()
            .unwrap()
    };

    assert_eq!(
        multi(JavaScript::esm()).render(80).unwrap(),
        "import { requestHandler, responseParser } from './http';\n"
    );
    assert_eq!(
        multi(JavaScript::esm()).render(40).unwrap(),
        "import {\n  requestHandler,\n  responseParser,\n} from './http';\n"
    );
    assert_eq!(
        multi(JavaScript::esm().with_double_quotes().with_indent("    "))
            .render(40)
            .unwrap(),
        "import {\n    requestHandler,\n    responseParser,\n} from \"./http\";\n"
    );
    assert_eq!(
        multi(JavaScript::esm().with_indent("\t").with_semicolons(false))
            .render(40)
            .unwrap(),
        "import {\n\trequestHandler,\n\tresponseParser,\n} from './http'\n"
    );
}

#[test]
fn empty_and_non_empty_classes_fields_setters_and_functions_wrap_cleanly() {
    let file = FileSpec::builder_with("declarations.js", JavaScript::new())
        .add_type(
            TypeSpec::builder("Empty", TypeKind::Class)
                .visibility(Visibility::Public)
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("EmptyChild", TypeKind::Class)
                .visibility(Visibility::Public)
                .extends(TypeName::primitive("Base"))
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Service", TypeKind::Class)
                .visibility(Visibility::Public)
                .add_field(
                    FieldSpec::builder("#timeout", TypeName::primitive(""))
                        .initializer(CodeBlock::of("getVeryLongDefaultTimeout()", ()).unwrap())
                        .build()
                        .unwrap(),
                )
                .add_property(
                    PropertySpec::builder("veryLongPropertyName", TypeName::primitive(""))
                        .getter(stmt_body("return this.#timeout"))
                        .setter(
                            "veryLongParameterName",
                            stmt_body("this.#timeout = veryLongParameterName"),
                        )
                        .build()
                        .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .add_type(
            TypeSpec::builder("Direction", TypeKind::Enum)
                .visibility(Visibility::Public)
                .add_variant(EnumVariantSpec::new("VeryLongDirectionVariantName").unwrap())
                .build()
                .unwrap(),
        )
        .add_function(
            FunSpec::builder("collect")
                .visibility(Visibility::Public)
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
        .add_function(
            FunSpec::builder("greet")
                .visibility(Visibility::Public)
                .add_param(
                    ParameterSpec::builder("veryLongName", TypeName::primitive(""))
                        .default_value(CodeBlock::of("getVeryLongDefaultName()", ()).unwrap())
                        .build()
                        .unwrap(),
                )
                .body(stmt_body("return veryLongName"))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let rendered = file.render(40).unwrap();
    assert!(rendered.contains("export class Empty {}\n"), "{rendered}");
    assert!(
        rendered.contains("export class EmptyChild extends Base {}\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("  #timeout =\n    getVeryLongDefaultTimeout();\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("  set veryLongPropertyName(\n    veryLongParameterName,\n  ) {\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "  static VeryLongDirectionVariantName =\n    'VeryLongDirectionVariantName';\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "export function collect(\n  veryLongFirstParam,\n  ...veryLongRestParams\n) {\n"
        ),
        "{rendered}"
    );
    // Parameter defaults stay inline with `=` (matching oxfmt 0.85.0).
    assert!(
        rendered
            .contains("export function greet(\n  veryLongName = getVeryLongDefaultName(),\n) {\n"),
        "{rendered}"
    );
}

#[test]
fn quoted_javascript_hugging_and_single_destructured_parameters() {
    let block = sigil_quote!(JavaScript {
        export const Direction = Object.freeze({ Up: $S("UP"), Down: $S("DOWN"), Left: $S("LEFT") });
        createClient({ url: $S("https://very-long-api.example.com/v1/endpoint"), timeout: 5000 });
        veryLongFunctionNameThatDefinitelyExceedsFortyColumns({ host: $S("localhost"), port: 8080 });
        createClient([firstVeryLongItem, secondVeryLongItem]);
        createClient({});
        function connect({ veryLongHostName, veryLongPortNumber }) {
            return veryLongHostName;
        }
        function veryLongFunctionNameThatExceedsFortyColumns({ host, port }) {
            return host;
        }
        function unpack([veryLongFirstItem, ...veryLongRestItems]) {
            return veryLongFirstItem;
        }
        const extract = ({ veryLongFirst, ...veryLongRest }) => veryLongFirst;
        function connectWithDefault({ veryLongHost, veryLongPort } = {}) {
            return veryLongHost;
        }
    })
    .unwrap();

    let rendered = FileSpec::builder_with("hugging.js", JavaScript::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(40)
        .unwrap();

    assert!(
        rendered.contains(
            "export const Direction = Object.freeze({\n  Up: 'UP',\n  Down: 'DOWN',\n  Left: 'LEFT',\n});"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "createClient({\n  url: 'https://very-long-api.example.com/v1/endpoint',\n  timeout: 5000,\n});"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "veryLongFunctionNameThatDefinitelyExceedsFortyColumns(\n  { host: 'localhost', port: 8080 },\n);"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("createClient([\n  firstVeryLongItem,\n  secondVeryLongItem,\n]);"),
        "{rendered}"
    );
    assert!(rendered.contains("createClient({});"), "{rendered}");
    assert!(
        rendered.contains("function connect({\n  veryLongHostName,\n  veryLongPortNumber,\n}) {"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "function veryLongFunctionNameThatExceedsFortyColumns({\n  host,\n  port,\n}) {"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("function unpack([\n  veryLongFirstItem,\n  ...veryLongRestItems\n]) {"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "const extract = ({\n  veryLongFirst,\n  ...veryLongRest\n}) => veryLongFirst;"
        ),
        "{rendered}"
    );
    assert!(
        rendered
            .contains("function connectWithDefault(\n  { veryLongHost, veryLongPort } = {},\n) {"),
        "{rendered}"
    );
}

#[test]
fn quoted_javascript_dialect_gates_methods_keywords_comparisons_and_comments() {
    let rest_params = ["veryLongRestArgumentNameThatExceedsWidth"];
    let block = sigil_quote!(JavaScript {
        $comment("Module header");
        const event = { type: $S("click"), id: 1, payload: veryLongPayloadValue };
        const flags = [veryLongKeyName in targetObject, anotherLongKeyName in targetObject];
        const cmpLower = a < b && c > d;
        const cmpUpper = Alpha < Beta && Gamma > Delta;
        const callCmp = foo(Alpha < Beta, Gamma > Delta);
        const computed = { [veryLongComputedPropertyKey]: value, other: 1 };
        const ternaryObj = cond ? { a: 1 } : { b: 2 };
        const nullishObj = getDefault() ?? { host: $S("localhost") } $comment("fallback");
        export default { host: $S("localhost"), port: 8080 };
        class Collector {
            #collect(veryLongFirstParam, ...veryLongRestParams) {
                return veryLongFirstParam;
            }
            *gen(veryLongFirstParam, ...veryLongRestParams) {
                yield veryLongFirstParam;
            }
        }
        function restLoop($for(p in &rest_params; separator = ", ", trailing = true) { ...$N(*p) }) {
            return;
        }
        const result = computeValue(firstArg, secondArg) $comment("trailing note that is definitely longer than eighty columns total");
        const callA = f(a, $comment("A") b);
        const callB = f(a $comment("A"), b);
        const callLast = f(a, b $comment("last"));
        if (ready) $comment("enter branch") {
            start();
        } else $comment("fallback branch") {
            stop();
        }
    })
    .unwrap();

    let rendered = FileSpec::builder_with("dialect.js", JavaScript::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(40)
        .unwrap();

    assert!(
        rendered.contains(
            "const event = {\n  type: 'click',\n  id: 1,\n  payload: veryLongPayloadValue,\n};"
        ),
        "`type:` property must classify as ObjectLiteral:\n{rendered}"
    );
    assert!(
        rendered.contains(
            "const flags = [\n  veryLongKeyName in targetObject,\n  anotherLongKeyName in targetObject,\n];"
        ),
        "`in` inside JS array literal must not trigger TS mapped-type guard:\n{rendered}"
    );
    assert!(
        rendered.contains("const cmpLower = a < b && c > d;"),
        "{rendered}"
    );
    assert!(
        rendered.contains("const cmpUpper = Alpha < Beta && Gamma > Delta;"),
        "JavaScript must never treat uppercase `<`/`>` as generics:\n{rendered}"
    );
    assert!(
        rendered.contains("const callCmp = foo(\n  Alpha < Beta,\n  Gamma > Delta,\n);"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "const computed = {\n  [veryLongComputedPropertyKey]: value,\n  other: 1,\n};"
        ),
        "{rendered}"
    );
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
        rendered.contains("export default {\n  host: 'localhost',\n  port: 8080,\n};"),
        "{rendered}"
    );
    assert!(
        rendered.contains("#collect(\n    veryLongFirstParam,\n    ...veryLongRestParams\n  ) {"),
        "private method rest parameter forbids trailing comma:\n{rendered}"
    );
    assert!(
        rendered.contains("*gen(\n    veryLongFirstParam,\n    ...veryLongRestParams\n  ) {"),
        "generator method rest parameter forbids trailing comma:\n{rendered}"
    );
    assert!(
        rendered.contains("function restLoop(\n  ...veryLongRestArgumentNameThatExceedsWidth\n) {"),
        "$for rest loop forbids trailing comma even with trailing = true:\n{rendered}"
    );
    assert!(
        rendered.contains(
            "const result = computeValue(\n  firstArg,\n  secondArg,\n); // trailing note that is definitely longer than eighty columns total"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("const callA = f(\n  a, // A\n  b,\n);"),
        "{rendered}"
    );
    assert!(
        rendered.contains("const callB = f(\n  a, // A\n  b,\n);"),
        "{rendered}"
    );
    assert!(
        rendered.contains("const callLast = f(\n  a,\n  b, // last\n);"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "if (ready) { // enter branch\n  start();\n} else { // fallback branch\n  stop();\n}"
        ),
        "{rendered}"
    );
}

#[test]
fn quoted_javascript_regression_counterexamples_stay_syntactically_valid() {
    let labeled_block = sigil_quote!(JavaScript {
        { label: veryLongFunctionCall() }
    })
    .unwrap();
    assert_eq!(
        FileSpec::builder_with("labeled.js", JavaScript::new())
            .add_code(labeled_block)
            .build()
            .unwrap()
            .render(40)
            .unwrap(),
        "{label: veryLongFunctionCall()}\n"
    );

    let ternary_block = sigil_quote!(JavaScript {
        { cond ? veryLongFirstBranch() : veryLongSecondBranch() }
    })
    .unwrap();
    assert_eq!(
        FileSpec::builder_with("ternary_block.js", JavaScript::new())
            .add_code(ternary_block)
            .build()
            .unwrap()
            .render(40)
            .unwrap(),
        "{cond ? veryLongFirstBranch() : veryLongSecondBranch()}\n"
    );

    let loop_label_block = sigil_quote!(JavaScript {
        { loopLabel: for (const x of xs) { run(x); } }
    })
    .unwrap();
    let loop_label_rendered = FileSpec::builder_with("loop_label.js", JavaScript::new())
        .add_code(loop_label_block)
        .build()
        .unwrap()
        .render(40)
        .unwrap();
    assert!(
        !loop_label_rendered.contains(",\n}"),
        "labeled loop block must never receive object trailing comma:\n{loop_label_rendered}"
    );

    let block = sigil_quote!(JavaScript {
        outer: {
            break outer;
        }
        export default (name) => {
            return name;
        };
        export default async (name) => {
            return name;
        };
        (name) => {
            return name;
        };
        x => {
            return x;
        };
        throw () => {
            return err;
        };
        class EmptyMethods {
            collect(veryLongFirstParam, ...veryLongRestParams) {}
            connect({ veryLongHostName, ...veryLongRest }) {}
        }
        const obj = { a: 1, collect(veryLongFirstParam, ...veryLongRestParams) { return veryLongFirstParam; } };
        for (const [veryLongFirst, ...veryLongRest] of items) {
            run(veryLongFirst);
        }
        for (const { veryLongFirstKey, ...veryLongRestKeys } of items) {
            run(veryLongFirstKey);
        }
        const { [veryLongComputedPropertyKeyName]: alias, ...rest } = source;
        function veryLongFunctionNameThatExceedsFortyColumns({}) {
            return 1;
        }
    })
    .unwrap();

    let rendered = FileSpec::builder_with("regressions.js", JavaScript::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(40)
        .unwrap();

    assert!(
        rendered.contains("outer: {\n  break outer;\n}\n"),
        "labeled block must remain ControlFlow:\n{rendered}"
    );
    assert!(
        rendered.contains("export default (name) => {\n  return name;\n};\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("export default async (name) => {\n  return name;\n};\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("(name) => {\n  return name;\n};\n"),
        "{rendered}"
    );
    assert!(rendered.contains("x => {\n  return x;\n};\n"), "{rendered}");
    assert!(
        rendered.contains("throw () => {\n  return err;\n};\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("collect(\n    veryLongFirstParam,\n    ...veryLongRestParams\n  ) {}"),
        "empty-body class method rest param must forbid trailing comma:\n{rendered}"
    );
    assert!(
        rendered.contains("connect({\n    veryLongHostName,\n    ...veryLongRest\n  }) {}"),
        "empty-body class method single destructured param must hug:\n{rendered}"
    );
    assert!(
        rendered.contains(
            "  collect(\n    veryLongFirstParam,\n    ...veryLongRestParams\n  ) {return veryLongFirstParam;},"
        ),
        "object-literal method rest param must forbid trailing comma:\n{rendered}"
    );
    assert!(
        rendered.contains("for (const [\n  veryLongFirst,\n  ...veryLongRest\n] of items) {"),
        "for-of array destructuring rest must forbid trailing comma:\n{rendered}"
    );
    assert!(
        rendered
            .contains("for (const {\n  veryLongFirstKey,\n  ...veryLongRestKeys\n} of items) {"),
        "for-of object destructuring rest must forbid trailing comma:\n{rendered}"
    );
    assert!(
        rendered.contains(
            "const {\n  [veryLongComputedPropertyKeyName]: alias,\n  ...rest\n} = source;"
        ),
        "computed key in object destructuring must not receive array trailing comma:\n{rendered}"
    );
    assert!(
        rendered.contains("function veryLongFunctionNameThatExceedsFortyColumns({}) {\n"),
        "empty destructured parameter must stay hugged:\n{rendered}"
    );

    // Standalone object literal with trailing inline comment still classifies as ObjectLiteral.
    let standalone = sigil_quote!(JavaScript {
        { veryLongFirstKey: 1, veryLongSecondKey: 2 } $comment("standalone")
    })
    .unwrap();
    let standalone_rendered = FileSpec::builder_with("standalone.js", JavaScript::new())
        .add_code(standalone)
        .build()
        .unwrap()
        .render(40)
        .unwrap();
    assert_eq!(
        standalone_rendered,
        "{\n  veryLongFirstKey: 1,\n  veryLongSecondKey: 2,\n} // standalone\n"
    );
}
