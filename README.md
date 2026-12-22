# sigil-stitch

[![Crates.io](https://img.shields.io/crates/v/sigil-stitch.svg)](https://crates.io/crates/sigil-stitch)
[![docs.rs](https://docs.rs/sigil-stitch/badge.svg)](https://docs.rs/sigil-stitch)
[![CI](https://github.com/rust-codegen-group/sigil-stitch/actions/workflows/ci.yml/badge.svg)](https://github.com/rust-codegen-group/sigil-stitch/actions/workflows/ci.yml)

Type-safe, import-aware, width-aware code generation for multiple languages.

sigil-stitch is a structured, language-aware code generation toolkit for Rust. Build source
with composable `CodeBlock`s, declaration specs, or the `sigil_quote!` macro. Semantic types,
functions, properties, enums, closed sums, annotations, and imports stay structured until a
selected language adapter validates the intent and lowers it to target syntax. File and project
rendering then rewrites and validates the prepared source tree, resolves import aliases and
naming conflicts, and applies Wadler-Lindig layout for width-aware output across the supported
languages.

## Quick Start

```bash
cargo add sigil-stitch
```

sigil-stitch uses Rust edition 2024 and requires Rust 1.88.0 or newer. Cargo
installs the macros and other dependencies automatically. No feature flags are needed.

Serializable specs and source values support same-version round-trips in a
Serde format you choose, such as JSON or YAML. `FileSpec::add_spec()` extension
members are not serializable. After deserialization, configure a language on
each `FileSpec` before rendering, including files in a `ProjectSpec`. These
representations are not a versioned wire protocol.

## Builder vs Macro

sigil-stitch offers two ways to build code. Both produce the same `CodeBlock` with
the same import tracking and rendering.

**Builder API** -- programmatic, good for dynamic code generation:

```rust
use sigil_stitch::prelude::*;
use sigil_stitch::code_block::StringLitArg;

let user_type = TypeName::importable_type("./models", "User");

let mut cb = CodeBlock::builder();
cb.add_statement(
    "const user: %T = await getUser(%S)",
    (user_type.clone(), StringLitArg("id".into())),
);
cb.add_statement("return user", ());
let body = cb.build().unwrap();

let file = FileSpec::builder("user.ts")
    .add_code(body)
    .build()
    .unwrap();

let output = file.render(80).unwrap();
assert!(output.contains("import type { User } from './models'"));
assert!(output.contains("const user: User = await getUser('id');"));
```

**`sigil_quote!` macro** -- inline target-language code, less ceremony:

```rust
use sigil_stitch::prelude::*;
use sigil_stitch::lang::typescript::TypeScript;

let user_type = TypeName::importable_type("./models", "User");

let body = sigil_quote!(TypeScript {
    const user: $T(user_type) = await getUser($S("id"));
    if (!user) {
        throw new Error($S("not found"));
    }
    return user;
}).unwrap();
```

The macro uses `$T`/`$S`/`$N`/`$L`/`$C`/`$V`/`$W` interpolation markers that expand to
the equivalent `%T`/`%S`/`%N`/`%L`/`%V` format specifiers at compile time. It also
supports `$V("@{expr}")` for compile-time interpolation in verbatim strings,
`$attr("text")` for structural annotations with language-specific rendering,
`$T_join(sep, iter)` for type-name joins with per-item import tracking,
`$C_each` for splicing iterables of code blocks, `$if`/`$else_if`/`$else`
for meta-conditionals, `$for` for compile-time iteration, `$let` for Rust-level
variable bindings, `$join` for separator-joined lists, and `$+` for line
continuation in multi-line expressions. Go `const (`, `var (`, `import (`, and
`type (` paren-delimited blocks are recognized as structural blocks so `$for`,
`$if`, and `$C_each` expand inside them.

## Format Specifiers

| Specifier | Name | Argument Type | Purpose |
|-----------|------|---------------|---------|
| `%T` | Type | `TypeName` | Emit type reference, track import |
| `%N` | Name | `NameArg` | Emit identifier name, escape reserved words |
| `%S` | String | `StringLitArg` | Emit escaped string literal |
| `%V` | Verbatim | `VerbatimStrArg` | Emit string with interpolation preserved |
| `%L` | Literal | `&str`, `String`, `CodeBlock`, `CodeFragment`, `FloatValue` | Compose raw source, nested code, or an exact floating value |
| `%W` | Wrap | (none) | Soft line break point |
| `%>` | Indent | (none) | Increase indent level |
| `%<` | Dedent | (none) | Decrease indent level |
| `%[` | Statement begin | (none) | Start of statement |
| `%]` | Statement end | (none) | End of statement (appends `;` if needed) |

Bare `&str` maps to `%L`. Use `NameArg` for `%N`, `StringLitArg` for `%S`, and `VerbatimStrArg` for `%V`.
See the [Format Specifiers](docs/src/format_specifiers.md) chapter for the full deep dive.

For bit-exact Rust floating values, `FloatValue::from_f32(value)` and
`FloatValue::from_f64(value)` capture the original bits. Pass a `FloatValue`
directly through `%L` or macro `$L`; the file or renderer's selected language
constructs the expression during source preparation. Rust emits `from_bits`,
while other built-in targets explicitly reject the request at render time.
This is value construction, not a singleton type or quantization API. See
[Floating Values](docs/src/float_values.md) for raw bit constructors and scope.

## Declaration Specs

Build structured declarations with the spec builders:

| Spec | Purpose |
|------|---------|
| **ParameterSpec** | Function parameter (name + type + default + variadic + property + storage metadata) |
| **FieldSpec** | Struct field / class property (visibility, static, readonly) |
| **FunSpec** | Function or method (params, ordered return slots, body, async, abstract) |
| **TypeSpec** | Class, struct, interface, trait, enum, type alias, newtype, embedded types |
| **ClosedSumSpec** | A complete named set of unit, positional, or record cases |
| **PropertySpec** | Computed property with getter/setter |
| **AnnotationSpec** | `@Override`, `#[derive(...)]`, `[[nodiscard]]` |
| **EnumVariantSpec** | Enum variant with a discriminant, constructor arguments, or positional/record payload |
| **ImportSpec** | Explicit imports (aliased, side-effect, wildcard) |
| **FileSpec** | Top-level file with automatic import resolution |
| **ProjectSpec** | Multi-file project generation with pre-write validation |
| **CodeTemplate** | Reusable parameterized templates with named parameters |

Specs record declaration intent. At render time the selected language validates
that intent and lowers it to structured `CodeBlock`s, so type references remain
available to import tracking and alias resolution.
`FileSpec` rewrites and validates each source tree, lowers every complete
`TypeName`, then collects and resolves the resulting imports before emitting
any source. Callers that need project-specific conflict naming can supply a
borrowed `ImportAliasConflictResolver` for one file or project render.
See [Building Functions & Fields](docs/src/functions_and_fields.md), [Building Types & Enums](docs/src/types_and_enums.md), and [Files & Projects](docs/src/files_and_projects.md) for examples and the full API.

## Supported Languages

| Language   | Extension | Semicolons | Import Style       |
|------------|-----------|------------|--------------------|
| TypeScript | `.ts`     | yes        | ES modules         |
| JavaScript | `.js`     | yes        | ES modules         |
| Rust       | `.rs`     | yes        | `use` paths        |
| Go         | `.go`     | no         | package imports    |
| Python     | `.py`     | no         | `import`/`from`    |
| Java       | `.java`   | yes        | package imports    |
| Kotlin     | `.kt`     | no         | package imports    |
| Swift      | `.swift`  | no         | `import` module    |
| Dart       | `.dart`   | yes        | package imports    |
| Scala      | `.scala`  | no         | `import` paths     |
| Haskell    | `.hs`     | no         | `import` module    |
| OCaml      | `.ml`     | no         | `open` module      |
| C          | `.c`      | yes        | `#include`         |
| C++        | `.cpp`    | yes        | `#include`/`using` |
| C#         | `.cs`     | yes        | `using` namespace  |
| Lua        | `.lua`    | no         | `require()`        |
| Bash       | `.bash`   | no         | `source`           |
| Zsh        | `.zsh`    | no         | `source`           |

## Documentation

The [sigil-stitch book](docs/src/SUMMARY.md) covers everything in depth:

**User Guide:**

- [Introduction](docs/src/introduction.md) -- what it is and how the pieces fit together
- [Getting Started](docs/src/getting_started.md) -- first CodeBlock, first FileSpec, first output
- [Format Specifiers](docs/src/format_specifiers.md) -- deep dive on `%T`, `%N`, `%S`, `%V`, `%L`, `%W`, and friends
- [TypeName](docs/src/type_name.md) -- semantic type references, import tracking, and language-owned lowering
- [Building Functions & Fields](docs/src/functions_and_fields.md) -- ParameterSpec, FieldSpec, FunSpec
- [Building Types & Enums](docs/src/types_and_enums.md) -- TypeSpec, ClosedSumSpec, ClosedSumCaseSpec, PropertySpec, AnnotationSpec, EnumVariantSpec
- [Files & Projects](docs/src/files_and_projects.md) -- ImportSpec, FileSpec, ProjectSpec
- [sigil_quote! Macro](docs/src/sigil_quote.md) -- inline code with `$T`/`$S`/`$N`/`$L`/`$V`/`$C_each`/`$if`/`$for`/`$let`/`$join`/`$+`/`$attr`/`$T_join` interpolation, plus Go paren-block support
- [Code Templates](docs/src/code_templates.md) -- reusable `#{name:K}` templates
- [Language Cookbook](docs/src/language_cookbook.md) -- idiomatic recipes per language

**Development Guide:**

- [Architecture](docs/src/architecture.md) -- ownership, source preparation, rendering, and import resolution
- [Design](docs/src/design.md) -- accepted seams and design invariants
- [Declaration Specs and Language Lowering](docs/src/declaration_lowering.md) -- declaration intent, capabilities, and language-owned grammar
- [TypeName Validation and Lowering](docs/src/type_name_lowering.md) -- fallible language-owned type-expression lowering
- [Adding a Language](docs/src/adding_a_language.md) -- implementing the CodeLang trait step by step
- [Migrating to 0.8](docs/src/migration.md) -- updating generators and external language adapters

## MSRV

The minimum supported Rust version is **1.88.0** (edition 2024, let-chains).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT License ([LICENSE-MIT](LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option.

### Contribution

See the [contributing guide](CONTRIBUTING.md) for the workspace layout,
[Rust coding standards](contributing/rust-coding-standards.md), golden testing
workflow, and verification commands.

Unless you explicitly state otherwise, any contribution intentionally submitted for
inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual
licensed as above, without any additional terms or conditions.
