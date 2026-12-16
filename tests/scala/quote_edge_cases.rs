use sigil_stitch::code_block::CodeBlock;
use sigil_stitch::lang::scala::Scala;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::file_spec::FileSpec;

use super::golden;

fn render(block: &CodeBlock) -> String {
    FileSpec::builder_with("test.scala", Scala::new())
        .add_code(block.clone())
        .build()
        .unwrap()
        .render(80)
        .unwrap()
}

#[test]
fn test_pattern_match() {
    let block = sigil_quote!(Scala {
        val result = x match {
            case 1 => "one"
            case _ => "other"
        }
    })
    .unwrap();
    golden::assert_golden("scala/quote_pattern_match.scala", &render(&block));
}

#[test]
fn test_implicit_param() {
    let block = sigil_quote!(Scala {
        def execute(query: String)(implicit ctx: ExecutionContext): Future[Result] = {
            Future(runQuery(query));
        }
    })
    .unwrap();
    golden::assert_golden("scala/quote_implicit.scala", &render(&block));
}

#[test]
fn test_for_comprehension() {
    let block = sigil_quote!(Scala {
        val result = for {
            x <- fetchX();
            y <- fetchY(x);
        } yield (x, y);
    })
    .unwrap();
    golden::assert_golden("scala/quote_for_comprehension.scala", &render(&block));
}

#[test]
fn test_case_class() {
    let block = sigil_quote!(Scala {
        case class Person(name: String, age: Int);
        case class Address(street: String, city: String, zip: String);
    })
    .unwrap();
    golden::assert_golden("scala/quote_case_class.scala", &render(&block));
}

#[test]
fn test_trait_mixin() {
    let block = sigil_quote!(Scala {
        trait Serializable {
            def serialize(): String;
        }
        class User(val name: String) extends Entity with Serializable {
            def serialize(): String = name;
        }
    })
    .unwrap();
    golden::assert_golden("scala/quote_trait_mixin.scala", &render(&block));
}

#[test]
fn test_name_keyword_escape_in_macro() {
    let name = "class";
    let block = sigil_quote!(Scala {
        val $N(name) = 1
    })
    .unwrap();

    let output = render(&block);
    assert!(output.contains("val `class` = 1"), "got: {output}");
}

#[test]
fn trailing_underscores_separate_fields_from_type_annotations() -> Result<(), SigilStitchError> {
    let int = TypeName::primitive("Int");
    let row = TypeSpec::builder("Row", TypeKind::Class)
        .add_field(
            FieldSpec::builder("type_", int.clone())
                .initializer(CodeBlock::of("1", ())?)
                .build()?,
        )
        .add_field(
            FieldSpec::builder("inferred_", TypeName::primitive(""))
                .initializer(CodeBlock::of("2", ())?)
                .build()?,
        )
        .build()?;
    let fields = ["__", "type", "a_b"].map(|name| FieldSpec::of(name, int.clone()));
    let outcome = ClosedSumSpec::builder("Outcome")
        .add_case(ClosedSumCaseSpec::record("Ok", fields.into())?)
        .build()?;
    let read = sigil_quote!(Scala {
        def total(row: Row, result: Outcome.Ok): Int = row.$N("type_") + result.$N("__")
    })?;
    let output = FileSpec::builder_with("Row.scala", Scala::new())
        .add_type(row)
        .add_closed_sum(outcome)
        .add_code(read)
        .build()?
        .render(80)?;
    assert!(output.contains("var type_ : Int = 1"), "{output}");
    assert!(output.contains("var inferred_ = 2"), "{output}");
    assert!(
        output.contains("case Ok(__ : Int, `type`: Int, a_b: Int)"),
        "{output}"
    );
    assert!(output.contains("row.type_ + result.__"), "{output}");
    Ok(())
}
