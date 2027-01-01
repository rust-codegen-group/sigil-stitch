use sigil_stitch::code_block::CodeBlock;
use sigil_stitch::lang::swift::Swift;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::file_spec::FileSpec;

use super::golden;

fn render(block: &CodeBlock) -> String {
    FileSpec::builder_with("test.swift", Swift::new())
        .add_code(block.clone())
        .build()
        .unwrap()
        .render(80)
        .unwrap()
}

#[test]
fn test_optional_chaining() {
    let block = sigil_quote!(Swift {
        let name = user?.profile?.displayName;
        let count = items?.count ?? 0;
    })
    .unwrap();
    golden::assert_golden("swift/quote_optional_chain.swift", &render(&block));
}

#[test]
fn test_guard_let() {
    let block = sigil_quote!(Swift {
        func process(value: Int?) {
            guard let unwrapped = value else {
                return;
            }
            print(unwrapped);
        }
    })
    .unwrap();
    golden::assert_golden("swift/quote_guard_let.swift", &render(&block));
}

#[test]
fn test_closure() {
    let block = sigil_quote!(Swift {
        let transform: (Int) -> Int = { (x: Int) -> Int in
            return x * 2
        };
        let sorted = items.sorted(by: { a, b in a.name < b.name });
    })
    .unwrap();
    let rendered = render(&block);
    assert!(
        rendered
            .contains("let transform: (Int) -> Int = { (x: Int) -> Int in\n    return x * 2\n}"),
        "multiline closure should preserve signature line and indent body: {rendered}"
    );
    assert!(
        rendered.contains("items.sorted(by: { a, b in a.name < b.name })"),
        "inline closure should pad braces with single spaces: {rendered}"
    );
    golden::assert_golden("swift/quote_closure.swift", &rendered);
}

#[test]
fn test_protocol_extension() {
    let block = sigil_quote!(Swift {
        protocol Drawable {
            func draw();
        }
        extension Drawable {
            func draw() {
                print($S("default draw"));
            }
        }
    })
    .unwrap();
    golden::assert_golden("swift/quote_protocol_extension.swift", &render(&block));
}

#[test]
fn test_enum_with_associated_values() {
    let block = sigil_quote!(Swift {
        enum Result<T> {
            case success(T)
            case failure(Error)
        }
    })
    .unwrap();
    golden::assert_golden("swift/quote_enum_associated.swift", &render(&block));
}

#[test]
fn test_name_keyword_escape_in_macro() {
    let name = "class";
    let block = sigil_quote!(Swift {
        let $N(name) = 1
    })
    .unwrap();

    let output = render(&block);
    assert!(output.contains("let `class` = 1"), "got: {output}");
}

#[test]
fn metatype_suffixes_are_escaped_on_properties_not_labels() -> Result<(), SigilStitchError> {
    let int = TypeName::primitive("Int");
    let row = TypeSpec::builder("Row", TypeKind::Struct)
        .add_field(FieldSpec::of("Type", int.clone()))
        .add_property(
            PropertySpec::builder("Protocol", int.clone())
                .is_static()
                .getter(CodeBlock::of("return 2", ())?)
                .build()?,
        )
        .build()?;
    let labels = ["Type", "Protocol", "protocol"].map(|name| FieldSpec::of(name, int.clone()));
    let outcome = ClosedSumSpec::builder("Outcome")
        .add_case(ClosedSumCaseSpec::record("ok", labels.into())?)
        .build()?;
    let read = sigil_quote!(Swift {
        func total(_ row: Row) -> Int {
            return row.$N("Type") + Row.self.$N("Protocol")
        }
    })?;
    let output = FileSpec::builder_with("Row.swift", Swift::new())
        .add_type(row)
        .add_closed_sum(outcome)
        .add_code(read)
        .build()?
        .render(80)?;
    assert!(output.contains("var `Type`: Int"), "{output}");
    assert!(output.contains("static var `Protocol`: Int"), "{output}");
    assert!(
        output.contains("case ok(Type: Int, Protocol: Int, `protocol`: Int)"),
        "{output}"
    );
    assert!(output.contains("row.Type + Row.self.Protocol"), "{output}");
    Ok(())
}
