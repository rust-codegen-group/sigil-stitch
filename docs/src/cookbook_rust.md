# Rust Cookbook

Practical, copy-paste-ready recipes for Rust code generation. For the full API of each spec type, see [Building Functions & Fields](functions_and_fields.md), [Building Types & Enums](types_and_enums.md), and [Files & Projects](files_and_projects.md).

## Struct with impl

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let body = CodeBlock::of("Self { name: name.into(), port }", ()).unwrap();

let type_spec = TypeSpec::builder("Config", TypeKind::Struct)
    .visibility(Visibility::Public)
    .add_field(
        FieldSpec::builder("name", TypeName::primitive("String"))
            .visibility(Visibility::Public)
            .build()
            .unwrap(),
    )
    .add_field(
        FieldSpec::builder("port", TypeName::primitive("u16"))
            .visibility(Visibility::Public)
            .build()
            .unwrap(),
    )
    .add_method(
        FunSpec::builder("new")
            .visibility(Visibility::Public)
            .add_param(ParameterSpec::new("name", TypeName::primitive("&str")).unwrap())
            .add_param(ParameterSpec::new("port", TypeName::primitive("u16")).unwrap())
            .returns(vec![TypeName::primitive("Self")])
            .body(body)
            .build()
            .unwrap(),
    )
    .build()
    .unwrap();
# }
```

```rust,ignore
pub struct Config {
    pub name: String,
    pub port: u16,
}

impl Config {
    pub fn new(name: &str, port: u16) -> Self {
        Self { name: name.into(), port }
    }
}
```

## Choose a field name before building a declaration

Use `Rust::is_usable_field_name` to decide whether to keep a candidate. A keyword
like `box` can be written as `r#box`, but Rust forbids `r#self`. Pass **`box`, not
`r#box`**, to `FieldSpec` and `$N`. Both will supply the `r#` prefix when needed.

```rust
# extern crate sigil_stitch;
use sigil_stitch::lang::rust::Rust;
use sigil_stitch::prelude::*;

fn first_usable<'a>(lang: &Rust, candidates: &[&'a str]) -> Option<&'a str> {
    candidates.iter().copied().find(|name| lang.is_usable_field_name(name))
}

# fn main() -> Result<(), SigilStitchError> {
let lang = Rust::new();
assert_eq!(first_usable(&lang, &["self", "self_"]), Some("self_"));
assert_eq!(first_usable(&lang, &["self", "_"]), None);

let name = first_usable(&lang, &["box", "box_"]).unwrap();
assert_eq!(name, "box");
let field = FieldSpec::new(name, TypeName::primitive("u8"))?;
let access = sigil_quote!(Rust { item.$N(name) })?;

let declaration = field.emit(&lang, DeclarationContext::Member)?;
assert_eq!(declaration.render_standalone(&lang, 80)?.trim(), "r#box: u8,");
assert_eq!(access.render_standalone(&lang, 80)?.trim(), "item.r#box");
# Ok(())
# }
```

The caller supplies alternatives such as `self_` and resolves collisions with
other fields. Reuse the chosen name for struct fields, enum record fields, and
references. Keep the original JSON key separate from the Rust name.

## Enum with variants

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
# fn main() {
let type_spec = TypeSpec::builder("Expr", TypeKind::Enum)
    .visibility(Visibility::Public)
    .add_variant(EnumVariantSpec::new("Nil").unwrap())
    .add_variant(
        EnumVariantSpec::builder("Literal")
            .positional_payload(TypeName::primitive("i64"))
            .build()
            .unwrap(),
    )
    .add_variant(
        EnumVariantSpec::builder("Binary")
            .record_payload_field(FieldSpec::builder("left", TypeName::primitive("Box<Expr>")).build().unwrap())
            .record_payload_field(FieldSpec::builder("op", TypeName::primitive("Op")).build().unwrap())
            .record_payload_field(FieldSpec::builder("right", TypeName::primitive("Box<Expr>")).build().unwrap())
            .build()
            .unwrap(),
    )
    .build()
    .unwrap();
# }
```

```rust,ignore
pub enum Expr {
    Nil,
    Literal(i64),
    Binary {
        left: Box<Expr>,
        op: Op,
        right: Box<Expr>,
    },
}
```

## Newtype

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("Meters", TypeKind::Newtype)
    .visibility(Visibility::Public)
    .extends(TypeName::primitive("f64"))
    .build()
    .unwrap();
# }
```

```rust,ignore
pub struct Meters(f64);
```

## Trait

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("Summary", TypeKind::Trait)
    .visibility(Visibility::Public)
    .add_method(
        FunSpec::builder("summarize")
            .add_param(ParameterSpec::new("&self", TypeName::primitive("")).unwrap())
            .returns(vec![TypeName::primitive("String")])
            .build()
            .unwrap(),
    )
    .add_method(
        FunSpec::builder("preview")
            .add_param(ParameterSpec::new("&self", TypeName::primitive("")).unwrap())
            .returns(vec![TypeName::primitive("String")])
            .body(CodeBlock::of("self.summarize()[..50].to_string()", ()).unwrap())
            .build()
            .unwrap(),
    )
    .build()
    .unwrap();
# }
```

```rust,ignore
pub trait Summary {
    fn summarize(&self) -> String;

    fn preview(&self) -> String {
        self.summarize()[..50].to_string()
    }
}
```

## Type alias

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("Result", TypeKind::TypeAlias)
    .visibility(Visibility::Public)
    .add_generic_param(GenericParamSpec::single("T").unwrap())
    .extends(TypeName::application(TypeName::primitive("std::result::Result"), vec![TypeArgument::Single(TypeName::primitive("T")), TypeArgument::Single(TypeName::primitive("MyError"))]))
    .build()
    .unwrap();
# }
```

```rust,ignore
pub type Result<T> = std::result::Result<T, MyError>;
```

## Qualified paths (no import)

Use `TypeName::qualified()` to render types with their full module path inline without generating a `use` statement:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let field = FieldSpec::builder("data", TypeName::qualified("serde_json", "Value"))
    .visibility(Visibility::Public)
    .build()
    .unwrap();

// In a generic:
let map_type = TypeName::application(TypeName::qualified("std::collections", "HashMap"), vec![TypeArgument::Single(TypeName::primitive("String")), TypeArgument::Single(TypeName::qualified("serde_json", "Value"))]);
# }
```

```rust,ignore
pub data: serde_json::Value

std::collections::HashMap<String, serde_json::Value>
```

## Width-aware layout and `rustfmt` compatibility

`FileSpec::render(width)` wraps Rust generic parameters, trait bounds (`+`),
`where` clauses, function signatures, type aliases, fields, enum/closed-sum
payloads, and grouped `use` imports to match `rustfmt` (Edition 2024):

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::rust::Rust;
# use sigil_stitch::prelude::*;
# use sigil_stitch::spec::where_spec::TypeArgument;
# fn main() -> Result<(), SigilStitchError> {
let result = TypeName::application(
    TypeName::primitive("Result"),
    vec![
        TypeArgument::Single(TypeName::primitive("VeryLongOkTypeName")),
        TypeArgument::Single(TypeName::primitive("VeryLongErrorTypeName")),
    ],
);
let func = FunSpec::builder("fetch")
    .visibility(Visibility::Public)
    .returns(vec![result])
    .body(CodeBlock::of("todo!()", ())?)
    .build()?;
let file = FileSpec::builder_with("client.rs", Rust::new())
    .add_import(ImportSpec::named("std::collections", "BTreeMap"))
    .add_import(ImportSpec::named("std::collections", "HashMap"))
    .add_import(ImportSpec::named("std::collections", "HashSet"))
    .add_import(ImportSpec::named("std::collections", "VecDeque"))
    .add_function(func)
    .build()?;

let narrow = file.render(60)?;
assert!(narrow.contains("use std::collections::{\n    BTreeMap, HashMap, HashSet, VecDeque,\n};"));
assert!(narrow.contains("pub fn fetch()\n-> Result<VeryLongOkTypeName, VeryLongErrorTypeName> {"));
# Ok(())
# }
```

`sigil_quote!(Rust { ... })` applies matching Edition 2024 wrapping for calls,
struct literals and patterns, arrays, tuples, `vec![...]`, generics/turbofish,
single-argument call hugging, `let`/`const`/`static`/`type` `=` right-hand sides,
tight closure spacing (`|a: i32, b: i32| -> i32 { a + b }`), and deferred inline
`$comment(...)` suffixes (while keeping `..defaults` and non-`vec!` macro calls
free of trailing commas). Verify structured Rust fixtures with `just rustfmt-rust`.
