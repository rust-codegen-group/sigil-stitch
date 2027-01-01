use sigil_stitch::lang::swift::Swift;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};

fn render_swift(block: CodeBlock, width: usize) -> String {
    FileSpec::builder_with("Sample.swift", Swift::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(width)
        .unwrap()
}

fn render_swift_2(block: CodeBlock, width: usize) -> String {
    FileSpec::builder_with("Sample.swift", Swift::new().with_indent("  "))
        .add_code(block)
        .build()
        .unwrap()
        .render(width)
        .unwrap()
}

#[test]
fn swift_import_only_file_and_trailing_blank_line_trimming() {
    let imports_only = FileSpec::builder_with("Imports.swift", Swift::new())
        .add_import(ImportSpec::named("Foundation", "URL"))
        .add_import(ImportSpec::named("UIKit", "UIView"))
        .add_import(ImportSpec::named("Alamofire", "Session"))
        .build()
        .unwrap();
    assert_eq!(
        imports_only.render(80).unwrap(),
        "import Foundation\nimport UIKit\n\nimport Alamofire\n"
    );

    let trailing_blanks = FileSpec::builder_with("Trim.swift", Swift::new())
        .add_code(CodeBlock::of("let x = 1\n\n\n", ()).unwrap())
        .build()
        .unwrap();
    assert_eq!(trailing_blanks.render(80).unwrap(), "let x = 1\n");
}

#[test]
fn swift_type_names_wrap_across_all_compound_forms() {
    let swift = Swift::new();
    let app = TypeName::application(
        TypeName::primitive("Dictionary"),
        vec![
            TypeArgument::Single(TypeName::primitive("VeryLongKeyType")),
            TypeArgument::Single(TypeName::primitive("VeryLongValueType")),
        ],
    );
    let field_app = FieldSpec::builder("table", app)
        .is_readonly()
        .build()
        .unwrap();
    let cls = TypeSpec::builder("Holder", TypeKind::Struct)
        .add_field(field_app)
        .build()
        .unwrap();
    let rendered = FileSpec::builder_with("Holder.swift", swift.clone())
        .add_type(cls)
        .build()
        .unwrap();
    assert_eq!(
        rendered.render(80).unwrap(),
        "struct Holder {\n    let table: Dictionary<VeryLongKeyType, VeryLongValueType>\n}\n"
    );
    assert_eq!(
        rendered.render(35).unwrap(),
        "struct Holder {\n    let table:\n        Dictionary<\n            VeryLongKeyType,\n            VeryLongValueType\n        >\n}\n"
    );

    // Intersection, some, any, map, array, tuple, optional intersection, callable.
    let inter = TypeName::intersection(vec![
        TypeName::primitive("AlphaProtocol"),
        TypeName::primitive("BetaProtocol"),
        TypeName::primitive("GammaProtocol"),
    ]);
    assert_eq!(
        CodeBlock::of("%T", inter.clone())
            .unwrap()
            .render_standalone(&swift, 24)
            .unwrap(),
        "AlphaProtocol\n    & BetaProtocol\n    & GammaProtocol"
    );

    let some_ty = TypeName::impl_trait(vec![
        TypeName::primitive("AlphaProtocol"),
        TypeName::primitive("BetaProtocol"),
    ]);
    assert_eq!(
        CodeBlock::of("%T", some_ty)
            .unwrap()
            .render_standalone(&swift, 24)
            .unwrap(),
        "some AlphaProtocol\n    & BetaProtocol"
    );

    let any_ty = TypeName::dyn_trait(vec![
        TypeName::primitive("AlphaProtocol"),
        TypeName::primitive("BetaProtocol"),
    ]);
    assert_eq!(
        CodeBlock::of("%T", any_ty)
            .unwrap()
            .render_standalone(&swift, 24)
            .unwrap(),
        "any AlphaProtocol\n    & BetaProtocol"
    );

    let map_ty = TypeName::map(
        TypeName::primitive("VeryLongKeyType"),
        TypeName::primitive("VeryLongValueType"),
    );
    assert_eq!(
        CodeBlock::of("%T", map_ty)
            .unwrap()
            .render_standalone(&swift, 24)
            .unwrap(),
        "[VeryLongKeyType:\n    VeryLongValueType]"
    );

    let array_of_app = TypeName::array(TypeName::application(
        TypeName::primitive("Box"),
        vec![TypeArgument::Single(TypeName::primitive(
            "VeryLongElementType",
        ))],
    ));
    assert_eq!(
        CodeBlock::of("%T", array_of_app)
            .unwrap()
            .render_standalone(&swift, 20)
            .unwrap(),
        "[Box<\n    VeryLongElementType\n>]"
    );

    let tuple_ty = TypeName::tuple(vec![
        TypeName::primitive("FirstElement"),
        TypeName::primitive("SecondElement"),
    ]);
    assert_eq!(
        CodeBlock::of("%T", tuple_ty)
            .unwrap()
            .render_standalone(&swift, 20)
            .unwrap(),
        "(\n    FirstElement,\n    SecondElement\n)"
    );

    let opt_inter = TypeName::optional(inter);
    assert_eq!(
        CodeBlock::of("%T", opt_inter)
            .unwrap()
            .render_standalone(&swift, 24)
            .unwrap(),
        "(\n    AlphaProtocol\n        & BetaProtocol\n        & GammaProtocol\n)?"
    );

    let callable = TypeName::callable(
        vec![
            CallableParam::Single {
                name: None,
                type_name: TypeName::primitive("FirstParamType"),
                presence: CallableParamPresence::Required,
            },
            CallableParam::Single {
                name: None,
                type_name: TypeName::primitive("SecondParamType"),
                presence: CallableParamPresence::Required,
            },
        ],
        vec![TypeName::primitive("ReturnType")],
    );
    assert_eq!(
        CodeBlock::of("%T", callable)
            .unwrap()
            .render_standalone(&swift, 24)
            .unwrap(),
        "(\n    FirstParamType,\n    SecondParamType\n) -> ReturnType"
    );

    let empty_callable =
        TypeName::callable(vec![], vec![TypeName::primitive("VeryLongReturnType")]);
    assert_eq!(
        CodeBlock::of("%T", empty_callable)
            .unwrap()
            .render_standalone(&swift, 18)
            .unwrap(),
        "()\n    -> VeryLongReturnType"
    );
}

#[test]
fn swift_type_declarations_heritage_where_and_empty_bodies() {
    let empty_struct = TypeSpec::builder("EmptyStruct", TypeKind::Struct)
        .visibility(Visibility::Public)
        .build()
        .unwrap();
    let empty_protocol = TypeSpec::builder("EmptyProtocol", TypeKind::Interface)
        .visibility(Visibility::Public)
        .build()
        .unwrap();
    let empty_enum = TypeSpec::builder("EmptyEnum", TypeKind::Enum)
        .visibility(Visibility::Public)
        .build()
        .unwrap();
    let empty_file = FileSpec::builder_with("Empty.swift", Swift::new())
        .add_type(empty_struct)
        .add_type(empty_protocol)
        .add_type(empty_enum)
        .build()
        .unwrap();
    assert_eq!(
        empty_file.render(80).unwrap(),
        "public struct EmptyStruct {}\n\npublic protocol EmptyProtocol {}\n\npublic enum EmptyEnum {}\n"
    );

    // Heritage moves `{` to its own line when heritage wraps.
    let class_heritage = TypeSpec::builder("AdminService", TypeKind::Class)
        .visibility(Visibility::Public)
        .extends(TypeName::primitive("BaseService"))
        .implements(TypeName::primitive("FirstProtocol"))
        .implements(TypeName::primitive("SecondProtocol"))
        .add_field(
            FieldSpec::builder("active", TypeName::primitive("Bool"))
                .is_readonly()
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    let file = FileSpec::builder_with("Service.swift", Swift::new())
        .add_type(class_heritage)
        .build()
        .unwrap();
    assert_eq!(
        file.render(100).unwrap(),
        "public class AdminService: BaseService, FirstProtocol, SecondProtocol {\n    let active: Bool\n}\n"
    );
    assert_eq!(
        file.render(45).unwrap(),
        "public class AdminService:\n    BaseService,\n    FirstProtocol,\n    SecondProtocol\n{\n    let active: Bool\n}\n"
    );

    // Single-line `where` vs multi-line `where` with `{` on its own line.
    let generic_where = TypeSpec::builder("Container", TypeKind::Struct)
        .visibility(Visibility::Public)
        .add_generic_param(GenericParamSpec::single("T").unwrap())
        .add_generic_param(GenericParamSpec::single("U").unwrap())
        .add_where_constraint(
            TypeName::parameter("T"),
            vec![TypeName::primitive("Comparable")],
        )
        .add_where_constraint(
            TypeName::parameter("U"),
            vec![TypeName::primitive("Codable")],
        )
        .add_field(
            FieldSpec::builder("first", TypeName::parameter("T"))
                .is_readonly()
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    let where_file = FileSpec::builder_with("Container.swift", Swift::new())
        .add_type(generic_where)
        .build()
        .unwrap();
    assert_eq!(
        where_file.render(80).unwrap(),
        "public struct Container<T, U> where T: Comparable, U: Codable {\n    let first: T\n}\n"
    );
    assert_eq!(
        where_file.render(45).unwrap(),
        "public struct Container<T, U>\nwhere T: Comparable, U: Codable {\n    let first: T\n}\n"
    );
    assert_eq!(
        where_file.render(30).unwrap(),
        "public struct Container<T, U>\nwhere\n    T: Comparable,\n    U: Codable\n{\n    let first: T\n}\n"
    );
    assert_eq!(
        where_file.render(25).unwrap(),
        "public struct Container<\n    T,\n    U\n>\nwhere\n    T: Comparable,\n    U: Codable\n{\n    let first: T\n}\n"
    );
}

#[test]
fn swift_functions_async_throws_order_empty_body_and_hanging_return() {
    // Regression: `async` MUST precede `throws` (never `throws async`), and empty body emits `{}`.
    let async_throws = FunSpec::builder("fetch")
        .visibility(Visibility::Public)
        .is_async()
        .suffix("throws")
        .add_param(ParameterSpec::new("id", TypeName::primitive("String")).unwrap())
        .returns(vec![TypeName::primitive("Data")])
        .body(CodeBlock::builder().build().unwrap())
        .build()
        .unwrap();
    let file = FileSpec::builder_with("Api.swift", Swift::new())
        .add_function(async_throws)
        .build()
        .unwrap();
    assert_eq!(
        file.render(80).unwrap(),
        "public func fetch(id: String) async throws -> Data {}\n"
    );

    // Narrow wrapping of params, `async throws`, and hanging `some A & B` return type.
    let opaque_fn = FunSpec::builder("makeVeryLongService")
        .visibility(Visibility::Public)
        .is_async()
        .suffix("throws")
        .returns(vec![TypeName::impl_trait(vec![
            TypeName::primitive("AlphaProtocol"),
            TypeName::primitive("BetaProtocol"),
        ])])
        .body(CodeBlock::of("return service", ()).unwrap())
        .build()
        .unwrap();
    let opaque_file = FileSpec::builder_with("Service.swift", Swift::new())
        .add_function(opaque_fn)
        .build()
        .unwrap();
    assert_eq!(
        opaque_file.render(45).unwrap(),
        "public func makeVeryLongService()\n    async throws\n    -> some AlphaProtocol\n    & BetaProtocol\n{\n    return service\n}\n"
    );
}

#[test]
fn swift_enum_variants_and_closed_sums_wrap_payloads() {
    let variants = TypeSpec::builder("NetworkResult", TypeKind::Enum)
        .add_variant(
            EnumVariantSpec::builder("failure")
                .positional_payload(TypeName::primitive("VeryLongErrorCode"))
                .positional_payload(TypeName::primitive("VeryLongErrorMessage"))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    let v_file = FileSpec::builder_with("Result.swift", Swift::new())
        .add_type(variants)
        .build()
        .unwrap();
    assert_eq!(
        v_file.render(35).unwrap(),
        "enum NetworkResult {\n    case failure(\n        VeryLongErrorCode,\n        VeryLongErrorMessage\n    )\n}\n"
    );

    let sum = ClosedSumSpec::builder("Outcome")
        .add_case(
            ClosedSumCaseSpec::record(
                "failure",
                vec![
                    FieldSpec::of("code", TypeName::primitive("Code")),
                    FieldSpec::of("message", TypeName::primitive("Message")),
                ],
            )
            .unwrap(),
        )
        .build()
        .unwrap();
    let s_file = FileSpec::builder_with("Outcome.swift", Swift::new())
        .add_closed_sum(sum)
        .build()
        .unwrap();
    assert_eq!(
        s_file.render(24).unwrap(),
        "enum Outcome {\n    case failure(\n        code: Code,\n        message: Message\n    )\n}\n"
    );
}

#[test]
fn swift_quote_collections_trailing_comma_policy_and_loops() {
    let empty: [&str; 0] = [];
    let one = ["veryLongSingleElementExpression"];
    let two = ["firstElementValue", "secondElementValue"];

    let block = sigil_quote!(Swift {
        let e = [$for(x in &empty; separator = ", ") { $L(*x) }]
        let s = [$for(x in &one; separator = ", ") { $L(*x) }]
        let m = [$for(x in &two; separator = ", ") { $L(*x) }]
        let staticOne = [veryLongSingleStaticElement]
        let staticTwo = [firstStaticElement, secondStaticElement]
        let call = compute(firstArg: firstVal, secondArg: secondVal)
    })
    .unwrap();

    let narrow = render_swift(block.clone(), 30);
    assert!(narrow.contains("let e = []\n"), "{narrow}");
    assert!(
        narrow.contains("let s = [\n    veryLongSingleElementExpression\n]\n"),
        "1-item $for collection must NOT emit trailing comma:\n{narrow}"
    );
    assert!(
        narrow.contains("let m = [\n    firstElementValue,\n    secondElementValue,\n]\n"),
        "2-item $for collection MUST emit trailing comma:\n{narrow}"
    );
    assert!(
        narrow.contains("let staticOne = [\n    veryLongSingleStaticElement\n]\n"),
        "1-item static collection must NOT emit trailing comma:\n{narrow}"
    );
    assert!(
        narrow
            .contains("let staticTwo = [\n    firstStaticElement,\n    secondStaticElement,\n]\n"),
        "2-item static collection MUST emit trailing comma:\n{narrow}"
    );
    assert!(
        narrow.contains(
            "let call = compute(\n    firstArg: firstVal,\n    secondArg: secondVal\n)\n"
        ),
        "call arguments must NOT emit trailing comma:\n{narrow}"
    );

    let indent2 = render_swift_2(block, 30);
    assert!(
        indent2.contains("let m = [\n  firstElementValue,\n  secondElementValue,\n]\n"),
        "2-space indent must apply consistently:\n{indent2}"
    );
}

#[test]
fn swift_quote_syntax_spacing_control_flow_switch_and_comments() {
    let block = sigil_quote!(Swift {
        let c: Color = .red
        let chosen = foo(bar:.baz)
        let compactDict: [String:Int] = ["a":1]
        let sel = #selector(Foo.bar(_:baz:))
        let fnRef = foo(a:b:)
        let cmp = MAX < LIMIT && FOO > BAR
        let r1 = 0..<10
        let r2 = a..<b
        let r3 = ...10
        let r4 = ..<10
        let r5 = 0...10
        let arrow: (Int) -> Int = { item in item * 2 }
        let negQ = try? -(a + b)
        let negB = try! -(a + b)
        let noted = 42 $comment("answer")
        for (k: String, v: Int) in pairs {
            print(k, v)
        }
        do {
            try run()
        } catch let e as MyError {
            handle(e)
        } catch MyError.a where cond {
            recover()
        } catch {
            fallback()
        }
        repeat {
            step()
        } while running
        switch c {
        case .red:
            return .none
        default:
            print(c)
        @unknown default:
            print(c)
        }
    })
    .unwrap();

    let rendered = render_swift(block, 80);
    for expected in [
        "let c: Color = .red",
        "let chosen = foo(bar: .baz)",
        "let compactDict: [String: Int] = [\"a\": 1]",
        "let sel = #selector(Foo.bar(_:baz:))",
        "let fnRef = foo(a:b:)",
        "let cmp = MAX < LIMIT && FOO > BAR",
        "let r1 = 0..<10",
        "let r2 = a..<b",
        "let r3 = ...10",
        "let r4 = ..<10",
        "let r5 = 0...10",
        "let arrow: (Int) -> Int = { item in item * 2 }",
        "let negQ = try? -(a + b)",
        "let negB = try! -(a + b)",
        "let noted = 42  // answer",
        "for (k: String, v: Int) in pairs {",
        "do {\n    try run()\n} catch let e as MyError {\n    handle(e)\n} catch MyError.a where cond {\n    recover()\n} catch {\n    fallback()\n}",
        "repeat {\n    step()\n} while running",
        "switch c {\ncase .red:\n    return .none\ndefault:\n    print(c)\n@unknown default:\n    print(c)\n}",
    ] {
        assert!(
            rendered.contains(expected),
            "missing expected snippet:\n  expected: {expected}\n  rendered:\n{rendered}"
        );
    }
}

#[test]
fn swift_inferred_fields_computed_properties_generic_heritage_and_intersection_returns() {
    let cls = TypeSpec::builder("Workflow", TypeKind::Class)
        .visibility(Visibility::Public)
        .add_generic_param(GenericParamSpec::single("Item").unwrap())
        .extends(TypeName::primitive("BaseWorkflow"))
        .implements(TypeName::primitive("Sendable"))
        .add_field(
            FieldSpec::builder("defaultLimit", TypeName::primitive(""))
                .is_readonly()
                .initializer(CodeBlock::of("100", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_property(
            PropertySpec::builder(
                "summary",
                TypeName::application(
                    TypeName::primitive("Dictionary"),
                    vec![
                        TypeArgument::Single(TypeName::primitive("String")),
                        TypeArgument::Single(TypeName::parameter("Item")),
                    ],
                ),
            )
            .visibility(Visibility::Public)
            .getter(CodeBlock::of("return backing", ()).unwrap())
            .setter("value", CodeBlock::of("backing = value", ()).unwrap())
            .build()
            .unwrap(),
        )
        .add_method(
            FunSpec::builder("delegate")
                .returns(vec![TypeName::intersection(vec![
                    TypeName::primitive("AlphaProtocol"),
                    TypeName::primitive("BetaProtocol"),
                ])])
                .body(CodeBlock::of("return current", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let with_where = TypeSpec::builder("ConstrainedService", TypeKind::Class)
        .visibility(Visibility::Public)
        .add_generic_param(GenericParamSpec::single("Key").unwrap())
        .extends(TypeName::primitive("BaseService"))
        .implements(TypeName::primitive("Hashable"))
        .add_where_constraint(
            TypeName::parameter("Key"),
            vec![TypeName::primitive("Comparable")],
        )
        .build()
        .unwrap();

    let file = FileSpec::builder_with("Workflow.swift", Swift::new())
        .add_type(cls)
        .add_type(with_where)
        .build()
        .unwrap();

    let wide = file.render(100).unwrap();
    assert!(wide.contains("public class Workflow<Item>: BaseWorkflow, Sendable {"));
    assert!(wide.contains("let defaultLimit = 100"));
    assert!(wide.contains("get {\n            return backing\n        }"));
    assert!(wide.contains("set(value) {\n            backing = value\n        }"));
    assert!(wide.contains("func delegate() -> AlphaProtocol & BetaProtocol {"));
    assert!(wide.contains(
        "public class ConstrainedService<Key>: BaseService, Hashable where Key: Comparable {}"
    ));

    let narrow = file.render(34).unwrap();
    assert!(
        narrow.contains(
            "    func delegate()\n        -> AlphaProtocol\n        & BetaProtocol\n    {"
        ),
        "{narrow}"
    );
    assert!(
        narrow.contains("    public var summary:\n        Dictionary<String, Item>\n    {"),
        "{narrow}"
    );
}

#[test]
fn swift_callable_hanging_composition_return_and_quote_edge_cases() {
    let comp_callable = TypeName::callable(
        vec![],
        vec![TypeName::intersection(vec![
            TypeName::primitive("AlphaProtocol"),
            TypeName::primitive("BetaProtocol"),
        ])],
    );
    let impl_callable = TypeName::callable(
        vec![CallableParam::Single {
            name: None,
            type_name: TypeName::primitive("AlphaInput"),
            presence: CallableParamPresence::Required,
        }],
        vec![TypeName::impl_trait(vec![
            TypeName::primitive("AlphaProtocol"),
            TypeName::primitive("BetaProtocol"),
        ])],
    );
    let holder = TypeSpec::builder("Callbacks", TypeKind::Struct)
        .add_field(FieldSpec::of("plain", comp_callable))
        .add_field(FieldSpec::of("opaque", impl_callable))
        .build()
        .unwrap();
    let rendered_types = FileSpec::builder_with("Callbacks.swift", Swift::new())
        .add_type(holder)
        .build()
        .unwrap()
        .render(34)
        .unwrap();
    assert!(
        rendered_types.contains(
            "    var plain:\n        ()\n            -> AlphaProtocol\n            & BetaProtocol"
        ),
        "{rendered_types}"
    );
    assert!(
        rendered_types.contains(
            "    var opaque:\n        (\n            AlphaInput\n        )\n            -> some AlphaProtocol\n            & BetaProtocol"
        ),
        "{rendered_types}"
    );

    let flag = true;
    let code = sigil_quote!(Swift {
        typealias VeryLongAliasName = [VeryLongElementTypeName]
        struct NoncopyableBox<T: ~Copyable> {
            let cb: ([VeryLongElementTypeName]) -> Void
        }
        func inspect(_ raw: Any, _ color: Color) -> String {
            let inlineIf = $if(flag) {
                1
            } $else {
                2
            }
            let urls = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)
            let range = obj.default...end
            guard let boxed = raw as? Box<Int> else {
                return $if(flag) {
                    "fallback"
                }
            }
            let closureFactory = { () -> (Int) -> Int in
                return { (x: Int) -> Int in
                    x + 1
                }
            }
            outerDo: do {
                try work()
            } catch {
                recover()
            }
            repeat $comment("loop") {
                step()
            } while running
            outerRepeat: repeat {
                step()
            } while running
            let label = switch color {
            case .red:
                "red"
            default:
                "other"
            }
            return switch color {
            case .red:
                label
            default:
                "other"
            }
        }
    })
    .unwrap();
    let rendered = FileSpec::builder_with("Edges.swift", Swift::new())
        .add_code(code)
        .build()
        .unwrap()
        .render(45)
        .unwrap();
    for expected in [
        "typealias VeryLongAliasName =\n    [VeryLongElementTypeName]",
        "struct NoncopyableBox<T: ~Copyable> {",
        "let cb: ([VeryLongElementTypeName]) -> Void",
        "let inlineIf = 1",
        "FileManager.default.urls(",
        "let range = obj.default...end",
        "guard let boxed = raw as? Box<Int> else {",
        "return \"fallback\"",
        "return { (x: Int) -> Int in\n            x + 1\n        }",
        "outerDo: do {\n        try work()\n    } catch {\n        recover()\n    }",
        "repeat {  // loop\n        step()\n    } while running",
        "outerRepeat: repeat {\n        step()\n    } while running",
        "let label = switch color {\n    case .red:\n        \"red\"\n    default:\n        \"other\"\n    }",
        "return switch color {\n    case .red:\n        label\n    default:\n        \"other\"\n    }",
    ] {
        assert!(
            rendered.contains(expected),
            "missing expected snippet:\n  expected: {expected}\n  rendered:\n{rendered}"
        );
    }
}
