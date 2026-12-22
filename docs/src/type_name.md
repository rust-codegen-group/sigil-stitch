# TypeName

`TypeName` is the type reference enum at the heart of sigil-stitch's import tracking. When you use a `TypeName` with the `%T` format specifier in a `CodeBlock`, the library renders the type name in the output *and* records the import. At render time, `FileSpec` collects all recorded imports, deduplicates them, resolves naming conflicts, and emits the import header automatically.

`TypeName` carries semantic type structure and has no language generic
parameter. At `FileSpec::render()` time, the selected `RendererLang` lowers one
complete type name into structured target-language output or rejects it.
`Primitive`, qualified references and especially `Raw` values may still contain
target-specific names or syntax.

Public type rendering is always language-aware. For normal generation, place a
`TypeName` in a `CodeBlock` `%T` slot. `FileSpec` first applies the selected
adapter's source-tree rewrite, then lowers every type name, collects imports
from the lowered blocks, resolves aliases, and renders the target syntax with no
further rewrite or type lowering. Language-neutral rendering shortcuts are not
exposed because they would flatten type references before representability
checks and import resolution.

## Import tracking

The two `Importable` constructors are the primary way to create types that generate import statements:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::typescript::TypeScript;
# fn main() {
// Value import: import { User } from './models'
let user = TypeName::importable("./models", "User");

// Type-only import: import type { User } from './models'
let user = TypeName::importable_type("./models", "User");
# }
```

When these types appear in a `CodeBlock` via `%T`, the import is tracked
automatically. At file render time, all imports are collected, deduplicated,
and emitted. Imports requesting the same local name form a peer conflict set.
The default resolver uses encounter order only as a deterministic compatibility
tie-break; a custom fallible resolver can assign a different complete set.

You can also set an explicit alias:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let user = TypeName::importable("./other", "User")
    .with_alias("OtherUser");
// import { User as OtherUser } from './other'
// Rendered as: OtherUser
# }
```

## Primitives

Types that don't need imports -- built-in language types, type parameters, or any name that's already in scope:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let s = TypeName::primitive("string");
let n = TypeName::primitive("number");
let t = TypeName::primitive("T");  // type parameter
# }
```

## Qualified types

For types that should render with their full module path inline *without* generating an import statement:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
// Rust: serde_json::Value  (no `use serde_json::Value;`)
let val = TypeName::qualified("serde_json", "Value");

// Rust: super::Foo
let foo = TypeName::qualified("super", "Foo");

// Java: java.util.HashMap
let map = TypeName::qualified("java.util", "HashMap");
# }
```

The selected language lowerer owns the separator between module and name:
`"::"` for targets such as Rust and C++, and `"."` for targets such as Go,
Python, Java, Kotlin, Scala, Swift, Dart, Haskell, OCaml, and TypeScript. A
language that cannot preserve a qualified reference rejects it instead of
silently dropping the module.

Qualified types work anywhere a `TypeName` is accepted, including inside generics:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
// Rust: std::collections::HashMap<String, serde_json::Value>
let map = TypeName::application(TypeName::qualified("std::collections", "HashMap"), vec![TypeArgument::Single(TypeName::primitive("String")), TypeArgument::Single(TypeName::qualified("serde_json", "Value"))]);
# }
```

You can also convert an existing importable type to qualified rendering with `.qualify()`:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
// Equivalent to TypeName::qualified("serde_json", "Value")
let val = TypeName::importable("serde_json", "Value").qualify();
# }
```

### TypeScript namespace references

For TypeScript, the qualifier is a namespace name already in scope, such as
`globalThis` or `Domain.Nested`, not an import module specifier. Explicit
qualification can select a global utility even when a generated declaration
has the same name:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let target = TypeName::application(
    TypeName::qualified("globalThis", "Record"),
    vec![
        TypeArgument::Single(TypeName::string_literal("eventType")),
        TypeArgument::Single(TypeName::string_literal("data")),
    ],
);
let output = FileSpec::builder("record.ts")
    .add_type(
        TypeSpec::builder("Record", TypeKind::TypeAlias)
            .visibility(Visibility::Public)
            .extends(target)
            .build()
            .unwrap(),
    )
    .build()
    .unwrap()
    .render(100)
    .unwrap();
assert_eq!(
    output,
    "export type Record = globalThis.Record<'eventType', 'data'>;\n",
);
# }
```

The namespace path contains dot-separated, decoded identifiers and the member
is one decoded identifier name. Unicode, `$`, and `_` are supported. Contextual
namespace names such as `type.Value` and keyword members such as
`Models.default` retain their spelling. Tokens that start other type forms,
such as `typeof` or `keyof`, cannot start the namespace path. The adapter does
not resolve namespace visibility, type existence, or generic arity; those
remain the caller's and TypeScript compiler's responsibility.

Relative or package paths such as `./models` and `@scope/models`, empty path
segments, and names containing type syntax are rejected with
`SigilStitchError`. `.qualify()` preserves its supplied module string; it does
not convert an import path into a namespace. Use `importable()` or
`importable_type()` when an import is needed. Names are decoded spellings,
not escaped source snippets or `import('./models').Item` expressions.

Only the qualified reference skips imports. Its structured application
arguments still collect imports, resolve aliases, and wrap at the requested
width. Qualification does not automatically change unqualified references or
the existing `TypeName::Map` spelling `Record<K, V>`.

## Collections

### Arrays

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
// TypeScript: string[]
// Rust:       Vec<String>
// Go:         []string
let arr = TypeName::array(TypeName::primitive("string"));

// TypeScript: readonly number[]
let ro = TypeName::readonly_array(TypeName::primitive("number"));
# }
```

### Maps

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
// Go:         map[string]User
// TypeScript: Record<string, User>
let m = TypeName::map(
    TypeName::primitive("string"),
    TypeName::importable("./models", "User"),
);
# }
```

### Tuples

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
// Rust:   (String, i32)
// TS:     [string, number]
// Python: tuple[str, int]
// C++:    std::tuple<string, int>
let t = TypeName::tuple(vec![
    TypeName::primitive("string"),
    TypeName::primitive("number"),
]);

// Unit type (empty tuple): Rust ()
let unit = TypeName::unit();
# }
```

### Slices

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
// Go: []User
let s = TypeName::slice(TypeName::primitive("User"));
# }
```

## Generics

For structured applications, use `TypeName::application`. A declaration's
bindings are separate `GenericParamSpec` values; a use refers to one by
`TypeName::parameter`. Expansions preserve a complete pattern, not just a
special final argument:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
let tuple = TypeName::application(
    TypeName::primitive("std::tuple"),
    vec![TypeArgument::Expansion { pattern: TypeName::parameter("Ts") }],
);
// C++: std::tuple<Ts...>
```

An empty application argument sequence is valid shared data. A language may
express it, as C++ does with `Bundle<>`, or reject it. The library performs no
arity inference or pack evaluation.

Wrap a base type with type parameters:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
// TypeScript: Promise<User>
let promise = TypeName::application(TypeName::primitive("Promise"), vec![TypeArgument::Single(TypeName::importable("./models", "User"))]);

// Rust: HashMap<String, Vec<User>>
let map = TypeName::application(TypeName::primitive("HashMap"), vec![TypeArgument::Single(TypeName::primitive("String")), TypeArgument::Single(TypeName::application(TypeName::primitive("Vec"), vec![TypeArgument::Single(TypeName::primitive("User"))]))]);
# }
```

Nesting works to any depth. Imports are collected recursively -- every `Importable` type anywhere in the tree gets tracked.

## Union and intersection types

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
// TypeScript: string | number | boolean
let u = TypeName::union(vec![
    TypeName::primitive("string"),
    TypeName::primitive("number"),
    TypeName::primitive("boolean"),
]);

// TypeScript: Serializable & Loggable
let i = TypeName::intersection(vec![
    TypeName::primitive("Serializable"),
    TypeName::primitive("Loggable"),
]);
# }
```

These are primarily useful for languages with union or intersection type
syntax. Each adapter must preserve the requested meaning exactly or reject the
complete type; it cannot substitute a merely similar construct.

## Optional types

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
// TypeScript: string | null
// Rust:       Option<String>
// Go:         *string
// Kotlin:     String?
// Swift:      String?
let opt = TypeName::optional(TypeName::primitive("string"));
# }
```

The selected language lowerer owns the complete optional-type grammar and
rejects the variant when the target has no exact representation.

## Pointer and reference types

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
// Go: *User
let ptr = TypeName::pointer(TypeName::primitive("User"));

// Rust: &str
let r = TypeName::reference(TypeName::primitive("str"));

// Rust: &mut Vec<i32>
let rm = TypeName::reference_mut(TypeName::primitive("Vec<i32>"));
# }
```

Reference rendering is language-aware:
- Rust: `&T` / `&mut T`
- C++: `const T&` / `T&`
- C: `const T*` / `T*`
- Go: shared reference is a no-op, mutable reference renders as `*T`
- TypeScript: references are a no-op (everything is by reference)

## Function types

`TypeName::callable` carries an ordered sequence whose scalar slots can be
required or optional. Repetition supplies an element type; expansion supplies
a complete pattern. Labels and ordering rules belong to the target adapter:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
let callback = TypeName::callable(
    vec![CallableParam::Single {
        name: Some("value".into()),
        type_name: TypeName::primitive("string"),
        presence: CallableParamPresence::Optional,
    }],
    vec![TypeName::primitive("void")],
);
// TypeScript: (value?: string) => void
```

Optional presence differs from `TypeName::Optional`, which describes the
value in a supplied slot. A target must preserve all supplied labels and
segment intent or reject the complete expression; it cannot silently drop
them. TypeScript supplies names for unnamed parameters:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
// TypeScript: (arg0: string, arg1: number) => boolean
let required = |ty: &str| CallableParam::Single {
    name: None,
    type_name: TypeName::primitive(ty),
    presence: CallableParamPresence::Required,
};
let f = TypeName::callable(
    vec![required("string"), required("number")],
    vec![TypeName::primitive("boolean")],
);
# }
```

Function type grammar varies significantly across languages. The selected
adapter owns the complete construct, including parameter order, delimiters,
arrows or keywords, wrapping, and any target-derived imports.

`callable(parameters, returns)` takes an ordered `Vec<TypeName>` of return
slots. Empty returns use the language's native no-payload convention. Go
supports multiple slots, for example
`TypeName::callable(vec![], vec![TypeName::primitive("int"), TypeName::primitive("bool")])`
lowers to `func() (int, bool)`. Other supported callable targets reject multiple
slots rather than turning them into a tuple. A tuple type supplied as one
entry remains one result. Existing parameter and nullary restrictions still
apply, and targets without callable support remain unsupported.

## String literal types

Use a string singleton type to represent one specific string:

```text
TypeName::StringLiteral("active".to_owned())
```

The stored string is the decoded semantic value, not source text with quotes
or escapes. Use `TypeName::string_literal(...)` when constructing one.
TypeScript lowers it to a string literal type, Python lowers it through
structured `typing.Literal`, and targets without an exact string singleton
type reject it.

Python lowers one singleton as `typing.Literal["active"]`. A non-empty direct
union containing only string singletons becomes one `typing.Literal[...]` in
the original order, including duplicate members. A mixed union or a union
nested inside another type lowers recursively through ordinary Python union
grammar; this special case does not flatten nested unions.

Several accepted values use ordinary union composition:

```text
TypeName::union(vec![
    TypeName::StringLiteral("active".to_owned()),
    TypeName::StringLiteral("inactive".to_owned()),
])
```

There is no separate string-enum or literal-set type.

## Integer literal types

`TypeName::IntegerLiteral(String)` describes one exact mathematical integer,
not a fixed-width carrier or an opaque target-language token:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), SigilStitchError> {
let status = TypeName::integer_literal("200");
let block = CodeBlock::of("value: %T", (status,))?;
assert_eq!(
    block.render_standalone(&sigil_stitch::lang::typescript::TypeScript::new(), 80)?,
    "value: 200",
);
assert_eq!(
    block.render_standalone(&sigil_stitch::lang::python::Python::new(), 80)?,
    "value: Literal[200]",
);
assert_eq!(
    block.render_standalone(&sigil_stitch::lang::scala::Scala::new(), 80)?,
    "value: 200",
);
# Ok(())
# }
```

The payload must be canonical ASCII decimal: `0` or `-?[1-9][0-9]*`. Negative
integers are supported; plus signs, leading zeros, `-0`, whitespace, radix
prefixes, separators, fractions, exponents and `n` suffixes are rejected.
Zero has one valid spelling, `0`. The constructor only stores text, without
parsing or normalization. Direct variant construction and derived Serde decoding
follow the same intrinsic-validation rule before language lowering.

The shared value has no machine-word limit. TypeScript accepts a value only if
its finite `number` representation preserves the integer exactly: `2^53` is
accepted, while `2^53 + 1` is rejected. It never rounds, widens to `number`, or
switches to `bigint`. Python emits an integer `typing.Literal` and collects its
import structurally. Scala emits an unsuffixed `Int` singleton for
`-2147483648..=2147483647`, or an `L`-suffixed `Long` singleton for the remaining
values in `-9223372036854775808..=9223372036854775807`. For example, the payload
`2147483648` becomes `2147483648L`; values outside that native range are rejected.
The input remains suffix-free, and the shared API does not select a fixed-width
carrier. Other built-in adapters reject integer literal types. Ordinary
allocation and target resource limits still apply.

Several values compose through ordinary `TypeName::Union`. In Python, integer
and mixed literal unions use recursive union syntax, such as
`Literal[200] | Literal[201]`; the string-only union optimization is unchanged.

The derived JSON representation is `{"IntegerLiteral":"200"}`. Decoding a
string does not validate it: `{"IntegerLiteral":"-0"}` decodes unchanged but
fails intrinsic validation. `Eq`/`Hash` remain structural comparisons, not a
general type-equivalence check. There is no separate public integer-value type,
parser, implicit numeric conversion or custom Serde implementation, and no new
cross-version wire or binary-serialization guarantee.

## Structural object types

`TypeName::StructuralObject(Vec<StructuralObjectMember>)` models an anonymous
object type with ordered named property and method members. Unlike
`TypeName::raw()`, every nested property type, method parameter, and method
return slot participates in validation, import collection, and alias resolution.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::typescript::TypeScript;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), SigilStitchError> {
let member = TypeName::structural_object(vec![
    StructuralObjectMember::readonly_property("status", TypeName::integer_literal("201")),
    StructuralObjectMember::method(
        "value",
        vec![],
        vec![TypeName::application(
            TypeName::primitive("Promise"),
            vec![TypeArgument::Single(TypeName::importable_type(
                "./models", "Problem",
            ))],
        )],
    ),
]);
let ty = TypeName::intersection(vec![TypeName::primitive("Response"), member]);
let output = FileSpec::builder_with("failure.ts", TypeScript::new())
    .add_code(CodeBlock::of("export type Failure = %T;", (ty,))?)
    .build()?
    .render(100)?;
assert!(output.contains("import type { Problem } from './models';"));
assert!(output.contains("export type Failure = Response & { readonly status: 201; value(): Promise<Problem> };"));
# Ok(())
# }
```

- Member names are decoded strings rather than pre-quoted target syntax.
  TypeScript emits valid ECMAScript identifiers bare (including member keywords
  such as `default`, `type`, and `delete`), quotes `new` in method position
  (using the adapter's quote style, e.g. `'new'()` or `"new"()`) so it is not
  parsed as a construct signature, and quotes/escapes all other keys via
  `CodeNode::StringLit`.
- `StructuralObjectMemberPresence::Optional` expresses optional key presence
  (`?`), distinct from `TypeName::Optional` (a nullable value type).
- Methods reuse `CallableParam` segments and return slots and stay distinct
  from properties whose value type is `TypeName::Callable`.
- An empty member list renders as `{}` in TypeScript. Non-empty objects render
  inline without a trailing semicolon when they fit, and wrap consistently with
  a trailing semicolon on the final member when broken.
- All other built-in adapters and the default `RendererLang::lower_type_name()`
  reject `StructuralObject` with `UnsupportedTypeName`. See
  [Structural Object Types](type_name_lowering.md#structural-object-types) for
  the complete validation and lowering contract.

## Raw escape hatch

For type expressions not covered by the built-in variants:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let t = TypeName::raw("keyof User");
# }
```

`Raw` emits the string verbatim with no import tracking. Use it sparingly -- prefer the structured variants when possible.

## Language-owned lowering across targets

The same `TypeName` variant lowers differently per language. Each adapter
constructs a non-empty `CodeBlock` for the complete accepted type expression;
the core validates that block, collects its imports, resolves aliases, and then
uses the ordinary direct or pretty renderer. Type blocks are produced after
source rewrite and are not rewritten a second time.

| TypeName | TypeScript | Rust | Go | C++ |
|----------|-----------|------|-----|-----|
| `array(T)` | `T[]` | `Vec<T>` | `[]T` | `std::vector<T>` |
| `optional(T)` | `T \| null` | `Option<T>` | `*T` | `std::optional<T>` |
| `tuple(A, B)` | `[A, B]` | `(A, B)` | n/a | `std::tuple<A, B>` |
| `reference(T)` | `T` | `&T` | `T` | `const T&` |
| `reference_mut(T)` | `T` | `&mut T` | `*T` | `T&` |
| `map(K, V)` | `Record<K, V>` | `HashMap<K, V>` | `map[K]V` | `std::map<K, V>` |
| `callable` with one unnamed required `A` and one result `R` | `(arg0: A) => R` | `fn(A) -> R` | `func(A) R` | `std::function<R(A)>` |

See [TypeName Validation and Lowering](type_name_lowering.md) for ownership,
output validation and import behavior.

## Inspection methods

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
// Check if a type renders to empty string (used internally by ParameterSpec)
let empty = TypeName::primitive("");
assert!(empty.is_empty());

// Get the simple name (for import resolution lookups)
let t = TypeName::importable("./models", "User");
assert_eq!(t.simple_name(), Some("User"));
# }
```
