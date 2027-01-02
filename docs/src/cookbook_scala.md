# Scala Cookbook

Practical, copy-paste-ready recipes for Scala code generation. For the full API of each spec type, see [Building Functions & Fields](functions_and_fields.md), [Building Types & Enums](types_and_enums.md), and [Files & Projects](files_and_projects.md).

## Case class

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("User", TypeKind::Struct)
    .doc("A user case class.")
    .add_primary_constructor_param(
        ParameterSpec::new("name", TypeName::primitive("String")).unwrap(),
    )
    .add_primary_constructor_param(
        ParameterSpec::new("age", TypeName::primitive("Int")).unwrap(),
    )
    .add_primary_constructor_param(
        ParameterSpec::new("email", TypeName::primitive("String")).unwrap(),
    )
    .build()
    .unwrap();
# }
```

```scala
/**
 * A user case class.
 */
case class User(name: String, age: Int, email: String) {}
```

## Read fields named `using` and `macro`

Pass the original names to the builders. Scala treats `using` as a context
parameter marker at the start of a parameter list, but not after a dot.
The reserved word `macro` needs backticks in both places.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::scala::Scala;
# fn main() -> Result<(), SigilStitchError> {
let int = TypeName::primitive("Int");
let row = TypeSpec::builder("Row", TypeKind::Struct)
    .add_primary_constructor_param(ParameterSpec::new("using", int.clone())?)
    .add_primary_constructor_param(ParameterSpec::new("macro", int)?)
    .build()?;
let read = sigil_quote!(Scala {
    def total(row: Row): Int = row.$N("using") + row.$N("macro")
})?;
let source = FileSpec::builder_with("Row.scala", Scala::new())
    .add_type(row)
    .add_code(read)
    .build()?
    .render(80)?;
assert!(source.contains("case class Row(`using`: Int, `macro`: Int)"));
assert!(source.contains("row.using + row.`macro`"));
# Ok(())
# }
```

Backticks do not resolve an inherited method conflict. For example, a field
named `wait` would generate a getter that conflicts with `Object.wait()`.
Choose a distinct field name such as `wait_` and use that same name for reads.
An ordinary method parameter named `wait` does not create a getter.

## Trait with type parameter

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("Repository", TypeKind::Trait)
    .add_generic_param(GenericParamSpec::single("T").unwrap())
    .doc("Generic data repository.")
    .add_method(
        FunSpec::builder("findById")
            .returns(vec![TypeName::primitive("Option[T]")])
            .add_param(ParameterSpec::new("id", TypeName::primitive("String")).unwrap())
            .build()
            .unwrap(),
    )
    .add_method(
        FunSpec::builder("save")
            .add_param(ParameterSpec::new("entity", TypeName::primitive("T")).unwrap())
            .build()
            .unwrap(),
    )
    .build()
    .unwrap();
# }
```

```scala
/**
 * Generic data repository.
 */
trait Repository[T] {
  def findById(id: String): Option[T]

  def save(entity: T)
}
```

## Enum

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
# fn main() {
let type_spec = TypeSpec::builder("Color", TypeKind::Enum)
    .doc("Supported colors.")
    .add_variant(EnumVariantSpec::new("Red").unwrap())
    .add_variant(EnumVariantSpec::new("Green").unwrap())
    .add_variant(EnumVariantSpec::new("Blue").unwrap())
    .build()
    .unwrap();
# }
```

```scala
/**
 * Supported colors.
 */
enum Color {
  case Red
  case Green
  case Blue
}
```

## Bounded type parameter

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let body = CodeBlock::of("if (a.compareTo(b) >= 0) a else b", ()).unwrap();

let fun = FunSpec::builder("max")
    .add_generic_param(
        GenericParamSpec::single("T").unwrap().with_bound(TypeName::primitive("Comparable[T]")).unwrap(),
    )
    .returns(vec![TypeName::primitive("T")])
    .add_param(ParameterSpec::new("a", TypeName::primitive("T")).unwrap())
    .add_param(ParameterSpec::new("b", TypeName::primitive("T")).unwrap())
    .body(body)
    .build()
    .unwrap();
# }
```

```scala
def max[T <: Comparable[T]](a: T, b: T): T = {
  if (a.compareTo(b) >= 0) a else b
}
```

## Newtype

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("Meters", TypeKind::Newtype)
    .extends(TypeName::primitive("Double"))
    .build()
    .unwrap();
# }
```

```scala
class Meters(val value: Double)
```

## Integer literal types

Use the shared integer-singleton leaf and ordinary union composition:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), SigilStitchError> {
let file = FileSpec::builder_with("Status.scala", sigil_stitch::lang::scala::Scala::new())
    .add_type(
        TypeSpec::builder("Status", TypeKind::TypeAlias)
            .extends(TypeName::union(vec![
                TypeName::integer_literal("200"),
                TypeName::integer_literal("201"),
            ]))
            .build()?,
    )
    .add_type(
        TypeSpec::builder("Large", TypeKind::TypeAlias)
            .extends(TypeName::integer_literal("2147483648"))
            .build()?,
    )
    .build()?;
let output = file.render(80)?;
assert!(output.contains("type Status = 200 | 201"));
assert!(output.contains("type Large = 2147483648L"));
# Ok(())
# }
```

```scala
type Status = 200 | 201
type Large = 2147483648L
```

Values in the signed `Int` range use unsuffixed syntax; larger magnitudes use
`Long` singleton syntax through the signed Long boundaries. Inputs remain
canonical decimal text without an `L` suffix. Values outside the native range
return `UnsupportedTypeName`, not a primitive or BigInt fallback. See
[integer literal types](type_name.md#integer-literal-types) for the shared
validation and exact-value contract.

## Context bounds and structured layout

Scala declarations, type expressions, and `sigil_quote!(Scala { ... })` blocks
wrap automatically at narrow widths following `scalafmt 3.11.5` (`+1x`
call-site indentation, `+2x` definition-site and `extends`/`with` indentation,
compact `[T: Ordering]` context bounds, and collapsed `{}` empty bodies):

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::scala::Scala;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), SigilStitchError> {
let fun = FunSpec::builder("sortedPair")
    .add_generic_param(
        GenericParamSpec::single("T")?
            .with_context_bound(TypeName::primitive("Ordering"))?,
    )
    .add_param(ParameterSpec::new("firstValue", TypeName::parameter("T"))?)
    .add_param(ParameterSpec::new("secondValue", TypeName::parameter("T"))?)
    .returns(vec![TypeName::tuple(vec![
        TypeName::parameter("T"),
        TypeName::parameter("T"),
    ])])
    .body(CodeBlock::of("(firstValue, secondValue)", ())?)
    .build()?;

let narrow = FileSpec::builder_with("Sorted.scala", Scala::new())
    .add_function(fun)
    .build()?
    .render(45)?;
assert!(narrow.contains("def sortedPair[T: Ordering]("));
assert!(narrow.contains("\n    firstValue: T,\n    secondValue: T\n): (T, T) = {"));
# Ok(())
# }
```

## Quoted `for`/`yield`, `try`/`catch`/`finally`, and `match`

`sigil_quote!(Scala { ... })` chains `try`/`catch`/`finally` and `for { ... }
yield ...` / `yield { ... }`, aligns consecutive `case ... =>` arrows inside
`match` and `catch` blocks, and preserves Scala operators (`::`, `:::`, `:+`,
`+:`, `@`, `_*`, `xs*`, `private[pkg]`, `name_ : Type`):

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::scala::Scala;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), SigilStitchError> {
let block = sigil_quote!(Scala {
    val pairs = for {
        x <- fetchX();
        y <- fetchY(x);
    } yield (x, y);

    val label = x match {
        case list @ head :: tail => list;
        case Nil => Nil;
    }
})?;

let rendered = FileSpec::builder_with("Flow.scala", Scala::new())
    .add_code(block)
    .build()?
    .render(80)?;
assert!(rendered.contains("} yield (x, y)"));
assert!(rendered.contains("case Nil                 => Nil"));
# Ok(())
# }
```
