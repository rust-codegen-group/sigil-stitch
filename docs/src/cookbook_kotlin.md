# Kotlin Cookbook

Practical, copy-paste-ready recipes for Kotlin code generation. For the full API of each spec type, see [Building Functions & Fields](functions_and_fields.md), [Building Types & Enums](types_and_enums.md), and [Files & Projects](files_and_projects.md).

## Data class

```rust,ignore
let type_spec = TypeSpec::builder("User", TypeKind::Class)
    .visibility(Visibility::Public)
    .add_modifier("data")
    .add_field(FieldSpec::builder("name", TypeName::primitive("String")).build().unwrap())
    .add_field(FieldSpec::builder("email", TypeName::primitive("String")).build().unwrap())
    .build()
    .unwrap();
```

```kotlin
data class User(
    val name: String,
    val email: String,
)
```

When targeting Kotlin/JVM, `val foo: Int` and `val Foo: Int` would both
declare `getFoo()`. Validation checks default accessors on unannotated
properties with the same explicit type, including primary-constructor
properties. It does not infer initializer types or resolve JVM type erasure.
Use `%N` or `$N` to read fields so names containing combining marks get
the same backticks as their declarations.

## Enum

Kotlin enums inherit `name` and `ordinal` from `Enum`. Use a different
name for a field or computed property in the enum body.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("Color", TypeKind::Enum)
    .doc("Supported colors.")
    .add_variant(EnumVariantSpec::new("RED").unwrap())
    .add_variant(EnumVariantSpec::new("GREEN").unwrap())
    .add_variant(EnumVariantSpec::new("BLUE").unwrap())
    .build()
    .unwrap();
# }
```

```kotlin
/**
 * Supported colors.
 */
internal enum class Color {
    RED,
    GREEN,
    BLUE,
}
```

## Interface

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

```kotlin
/**
 * Generic data repository.
 */
internal interface Repository<T> {
    internal fun findById(id: String): T?

    internal fun save(entity: T)

    internal fun delete(id: String)
}
```

## Suspend function

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let user = TypeName::importable("com.example.model", "User");

let body = CodeBlock::of("return api.fetchUser(id)", ()).unwrap();

let fun = FunSpec::builder("fetchUser")
    .is_async()
    .returns(vec![user])
    .add_param(ParameterSpec::new("id", TypeName::primitive("String")).unwrap())
    .body(body)
    .build()
    .unwrap();

let file = FileSpec::builder("Api.kt")
    .add_function(fun)
    .build()
    .unwrap();
let output = file.render(80).unwrap();
# }
```

```kotlin
import com.example.model.User

internal suspend fun fetchUser(id: String): User {
    return api.fetchUser(id)
}
```

## Width-aware layout and `ktfmt` compatibility

Kotlin declarations, type expressions, properties, sealed closed sums, imports,
and `sigil_quote!(Kotlin { ... })` structured forms lower into grammar-neutral
layout capsules so rendered Kotlin code matches `ktfmt 0.65.1` in both
`--kotlinlang-style` (`Kotlin::new()`, 4-space indent) and `--google-style`
(`Kotlin::new().with_indent("  ")`, 2-space indent), verified as fixed points
across widths 45, 60, 80, and 100 for builder/import suites and widths 60, 80,
and 100 for quoted statements and control flow:

- **Coupled lists with `IfBroken` trailing commas**: Function, method,
  constructor, primary-constructor, and closed-sum parameters, generic type
  arguments/parameters, callable `(A, B) -> Ret` parameters, enum constructor
  arguments, and quoted calls/annotations wrap cleanly at `+1x` indent with a
  trailing comma only when broken.
- **Headers, clauses, annotations, and empty bodies**: Supertype lists
  (`: Base(), Iface`), `where` clauses, `: Type`, and `= init` use three-tier
  `+1x` wrapping; empty `class`/`data class`/`interface`/`enum`/`fun`/`sealed class`
  bodies collapse to `{}`; single-line-capable annotations (`@field:...`,
  `@JvmInline`, annotated fields/variants) stay inline when they fit and break
  cleanly on overflow; and imports emit one alphabetically sorted, deduplicated
  block.
- **Quoted Kotlin syntax**: `sigil_quote!(Kotlin { ... })` handles `[...]`
  subscripts (zero trailing comma, `]` attached to the last item), tight `!!`
  and `0..<n`, spaced `->` and supertype/bound/`where`/delegation/`object :`
  spacing (while keeping typed `for (item: String in items)` and
  `val where: String` compact), `@field:$T(...)`, `return@forEach` / `loop@` /
  `lit@{ ... }` labels, `::$N(...)` callable references, trailing lambdas and
  expression-body `fun`/`get` lambdas with inline brace padding, multiline
  `with(b) { ... }` / `get() { ... }` / `set(v) { ... }` / `constructor(...) { ... }` /
  `val f = { ... }` / `when` branch blocks, `try`/`catch`/`finally` and
  `do`/`while` (including `loop@ do { ... } while (...)`) chaining, attached
  `= rhs` (including generic `typealias` cascading), and deferred inline
  `$comment(...)` suffixes.
- **Intentional boundaries**: `Kotlin::render_doc_comment` preserves multi-line
  KDoc (`/**\n * ...\n */`, matching `Java::render_doc_comment`) because
  `CodeLang::render_doc_comment` is width-agnostic; deeply nested generic return
  types inside narrow callable types, dot-chain wrapping, inline lambda body
  reformatting, and opaque `$L` / raw blocks remain caller-owned.

Verify structured Kotlin fixtures against the pinned `ktfmt 0.65.1` oracle with
`just ktfmt-kotlin`. Opaque `$L` fragments and raw blocks remain caller-owned
escape hatches and are never reparsed or reformatted.
