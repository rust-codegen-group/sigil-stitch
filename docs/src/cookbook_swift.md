# Swift Cookbook

Practical, copy-paste-ready recipes for Swift code generation. For the full API of each spec type, see [Building Functions & Fields](functions_and_fields.md), [Building Types & Enums](types_and_enums.md), and [Files & Projects](files_and_projects.md).

## Struct with protocol conformance

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("Point", TypeKind::Struct)
    .implements(TypeName::primitive("Codable"))
    .add_field(FieldSpec::builder("x", TypeName::primitive("Double")).build().unwrap())
    .add_field(FieldSpec::builder("y", TypeName::primitive("Double")).build().unwrap())
    .build()
    .unwrap();
# }
```

```swift
struct Point: Codable {
    var x: Double
    var y: Double
}
```

## Properties named `Type` or `Protocol`

Pass the original name to `FieldSpec` or `PropertySpec`. The Swift adapter
adds backticks to property declarations, but not to these names when they
label enum associated values.

```swift
struct Row {
    var `Type`: Int
    static let `Protocol`: Int = 2
}
```

Use `row.Type` for the instance property and `Row.self.Protocol` for the
static property. The `.self` matters: Swift interprets `Row.Type` and
`Row.Protocol` as metatype syntax even if the last name is backticked.
Neither `%N` nor `$N` changes the receiver.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::swift::Swift;
# fn main() {
let read = sigil_quote!(Swift { row.$N("Type") + Row.self.$N("Protocol") }).unwrap();
assert_eq!(read.render_standalone(&Swift::new(), 80).unwrap().trim(),
           "row.Type + Row.self.Protocol");
# }
```

## Enum

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("Color", TypeKind::Enum)
    .visibility(Visibility::Public)
    .doc("Supported colors.")
    .add_variant(EnumVariantSpec::new("red").unwrap())
    .add_variant(EnumVariantSpec::new("green").unwrap())
    .add_variant(EnumVariantSpec::new("blue").unwrap())
    .build()
    .unwrap();
# }
```

```swift
/// Supported colors.
public enum Color {
    case red
    case green
    case blue
}
```

## Enum with associated values

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("NetworkResult", TypeKind::Enum)
    .visibility(Visibility::Public)
    .doc("Result of a network request.")
    .add_variant(
        EnumVariantSpec::builder("success")
            .positional_payload(TypeName::primitive("Data"))
            .build()
            .unwrap(),
    )
    .add_variant(
        EnumVariantSpec::builder("failure")
            .positional_payload(TypeName::primitive("Error"))
            .positional_payload(TypeName::primitive("Int"))
            .build()
            .unwrap(),
    )
    .add_variant(EnumVariantSpec::new("loading").unwrap())
    .build()
    .unwrap();
# }
```

```swift
/// Result of a network request.
public enum NetworkResult {
    case success(Data)
    case failure(Error, Int)
    case loading
}
```

## Protocol

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("Repository", TypeKind::Interface)
    .add_generic_param(GenericParamSpec::single("T").unwrap())
    .doc("Generic data repository.")
    .add_method(
        FunSpec::builder("findById")
            .returns(vec![TypeName::primitive("T?")])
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
    .add_method(
        FunSpec::builder("delete")
            .add_param(ParameterSpec::new("id", TypeName::primitive("String")).unwrap())
            .build()
            .unwrap(),
    )
    .build()
    .unwrap();
# }
```

```swift
/// Generic data repository.
protocol Repository<T> {
    func findById(id: String) -> T?

    func save(entity: T)

    func delete(id: String)
}
```

## Structured `sigil_quote!(Swift { ... })`, closures, control flow, and KeyPaths

`sigil_quote!(Swift { ... })` applies Swift formatting policies compatible with
`swift format 6.3.0` (`just swift-format-swift`), including leading-dot implicit
members, range operators (`0..<10`, `0...10`, `...10`, `..<10`), padded inline
closures, multiline closures, `do`/`catch`, `repeat`/`while`, dedented `switch`
labels (`case`, `default`, `@unknown default`), multi-element collection
trailing commas, and two-space deferred inline `$comment(...)` suffixes.

Because Rust's macro lexer rejects raw `\` tokens inside `sigil_quote!`, pass
Swift KeyPaths such as `\.name` through `$L("\\.name")`:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::swift::Swift;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let block = sigil_quote!(Swift {
    let names = users.map($L("\\.name"))
    let sorted = items.sorted(by: { a, b in a.name < b.name })
    do {
        try sync(range: 0..<limit)
    } catch {
        handleFallback()
    }
})?;

let rendered = block.render_standalone(&Swift::new(), 80)?;
assert!(rendered.contains("let names = users.map(\\.name)"));
assert!(rendered.contains("items.sorted(by: { a, b in a.name < b.name })"));
assert!(rendered.contains("try sync(range: 0..<limit)"));
assert!(rendered.contains("} catch {"));
# Ok(())
# }
```
