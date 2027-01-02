# Rust coding standards

Use these rules when writing or reviewing Rust across the `sigil-stitch`
workspace (`sigil-stitch` and `sigil-stitch-macros`; Rust edition 2024, MSRV
1.88.0). Subsystem designs and lowering contracts live under
[docs/src/](../docs/src/SUMMARY.md).

Stable Rust is the baseline across the workspace. Formatting and linting use
default `rustfmt` and `clippy` settings; CI enforces `RUSTFLAGS=-Dwarnings` and
`RUSTDOCFLAGS=-Dwarnings`.

## Modules and imports

- **Keep `src/lib.rs` as a thin crate root.** Limit [src/lib.rs](../src/lib.rs)
  to `#![warn(missing_docs)]`, crate documentation, `mod` declarations, and
  named re-exports in `pub mod prelude` (`pub use foo::Bar`, never
  `pub use foo::*`).
- **Name imported items explicitly outside unit tests.** Reserve
  `use super::*;` for `#[cfg(test)]` modules and doctests. Avoid non-test glob
  imports beyond established narrow sites (function-scoped Unicode category
  imports).
- **Group imports as `std`, external crates, then `crate::` / `super::`**, with
  a blank line between groups and items sorted within each block.
- **Start private, widen only for a real caller.** Progress from private to
  `pub(super)` / `pub(crate)` to `pub`. Keep `sigil_quote!` runtime helpers
  behind `#[doc(hidden)]` `__sigil_*` items rather than widening them into
  ordinary public API.
- **Use standard Rust module discovery.** Restrict `#[path = "..."]` strictly
  to the established consolidated integration harness (`tests/integration.rs`)
  and split parser unit-test files under `macros/src/parse/`.
- **Avoid comments by default.** Explain non-obvious *why* (hidden invariants,
  target grammar quirks, compatibility constraints) rather than restating what
  well-named identifiers already show. Avoid premature abstractions where a few
  clear lines stay easier to trace.

## Ownership and borrowing

- **Prefer one owner and borrowed references over shared ownership.** The
  library avoids `Arc`, `Mutex`, `RwLock`, `RefCell`, and `Cell` in non-test
  code; keep sharing narrow (such as `Rc<str>` for pretty-printer `indent_unit`).
- **Restrict `Box<T>` to recursive AST types and language/spec trait objects.**
  Public types carry no language generic; languages enter at preparation or
  render time via `&dyn CodeLang` / `&dyn RendererLang` (`FileSpec` stores
  `Option<Box<dyn CodeLang>>`).
- **Preserve caller immutability during preparation.** Clone once at the entry
  of `CodeBlock::rewrite_source` before running `try_rewrite_nodes` and
  validation, then consume owned node vectors through `SourcePreparer` without
  re-cloning.
- **Borrow read-only data instead of deep-cloning.** Prefer `&str`, `&[T]`, and
  `Option<&T>` over `&String`, `&Vec<T>`, and `&Option<T>` unless the function
  depends on container ownership or capacity.

## Function inputs and outputs

- **Follow the established builder receivers.** Structural specs (`TypeSpec`,
  `ClosedSumSpec`, `ClosedSumCaseSpec`, `FunSpec`, `FieldSpec`, `PropertySpec`,
  `ParameterSpec`, `AnnotationSpec`, `FileSpec`, `ProjectSpec`) take `mut self`
  and return `Self` for fluent chaining; imperative builders
  (`CodeBlockBuilder`, `CodeTemplateApply`) take `&mut self` and return
  `&mut Self`.
- **Use `impl Into<T>` and `impl IntoIterator` intentionally.** Reserve them
  for ergonomic public constructors and setters; internal lowering helpers take
  concrete `&str`, `&TypeName`, and slice types.
- **Use a named enum for an ambiguous `bool` parameter.** Keep `bool` for
  unmistakable predicates (`is_*`, `has_*`, `supports_*`) and explicit toggles;
  model policies with enums (such as `CommentLayout`, `TrailingCommaPolicy`,
  `LayoutBreakMode`, `Visibility`, `TypeKind`, `DeclarationContext`).
- **Keep private layout IR out of language hooks.** Complete declaration
  lowerers and `lower_type_name` return structured `CodeBlock` values; only the
  final renderer (`src/code_renderer/pretty.rs`) lowers prepared blocks into
  the private layout program.

## Public API, enums, matching, and compatibility

- **Document every public item** (`#![warn(missing_docs)]` in `sigil-stitch`,
  treated as an error in CI via `RUSTDOCFLAGS=-Dwarnings`). Keep docs,
  comments, and test names in English.
- **Mark extensible public enums `#[non_exhaustive]`.** Leave closed enums
  exhaustive only when their variant set is intentionally fixed. Adding
  `#[non_exhaustive]` or changing enum discriminants on an existing public type
  is a breaking change caught by `just semver-check`; review it explicitly.
- **Name known variants when matching a `#[non_exhaustive]` enum.** Inside the
  defining crate, let the compiler flag new variants; outside it, keep the
  required wildcard arm for future variants. Prefer `if let` or `let ... else`
  for single-variant checks.
- **Keep modern lowering modules behind `#![deny(deprecated)]`.** Place
  `#![deny(deprecated)]` at the top of modern lowering modules and
  `#[deny(deprecated)]` on `impl CodeLang` blocks. Migrate callers instead of
  adding lint exceptions for deprecated grammar.

## Error handling

- **Choose the return type by caller contract.** Return `Option<T>` for
  expected absence when no reason is needed, `T` directly when an operation is
  infallible by construction, and `Result<T, SigilStitchError>` for fallible
  public library operations. Documented boundary exceptions stay confined to
  their seams: `ImportAliasConflictResolver::resolve` returns
  `Result<Vec<ImportAliasAssignment>, ImportAliasRejection>` (translated into
  `SigilStitchError` at the import-resolution boundary), `std::fmt::Display`
  returns `std::fmt::Result`, and the `sigil-stitch-macros` proc-macro crate
  uses `syn::Error` / `syn::Result` at compile time while emitted runtime code
  returns `Result<CodeBlock, SigilStitchError>`.
- **Spell `Result<T, Error>` directly.** Never define or re-export a crate-local
  `Result` alias (inside `sigil-stitch-macros`, spell `syn::Result<T>`
  directly).
- **Keep `SigilStitchError` value-typed (`Clone + Debug + PartialEq + Eq`).**
  Every public error type in `sigil-stitch` (`SigilStitchError` and any public
  payload sub-enum) targets `Debug`, `Clone`, `PartialEq`, `Eq`, and
  `snafu::Snafu` with `#[non_exhaustive]` and `#[snafu(visibility(pub(crate)))]`.
  Represent failures with owned structured payloads rather than overloaded
  string buckets (`Render { context, message }`), catch-all `Other` variants,
  erased `Box<dyn std::error::Error>` wrappers, or `Arc` wrappers added solely
  to imitate `Clone`; callers avoiding clones borrow `&SigilStitchError`. Use
  `PartialEq` to keep the taxonomy honest: if two semantically distinct failures
  compare equal, refine the structured taxonomy.
- **Extract foreign errors at crate boundaries.** Convert dependency and
  standard-library errors (`std::io::Error`, `TryReserveError`,
  `ParseIntError`) into crate-owned value-typed payloads where they enter
  `sigil-stitch` so third-party error types stay out of public error signatures
  and callers never rely on `downcast_ref`. Use explicit structured variants
  for pre-write path/symlink/collision validation instead of synthesizing
  `std::io::Error::new(...)`.
- **Keep public subsystem sub-enums rare, self-contained, and payload-only.**
  Introduce `pub enum <Subsystem>Error` only when a subsystem (1) owns a
  self-contained language-lowering or rendering domain, (2) requires 5 or more
  distinct structured variants (1–4 variant failures live directly on
  `SigilStitchError`), and (3) stays strictly payload-only—reachable through a
  `SigilStitchError` variant and accessor, never as a standalone `pub fn` return
  type—while following the same value-typed contract. Small structured payload
  helpers (like `TypeMemberNameOrigin`) derive `Debug`, `Clone`, `PartialEq`,
  `Eq`, and `#[non_exhaustive]` without implementing `std::error::Error`.
- **Use the same error hierarchy internally, and separate control-flow
  outcomes.** Internal fallible functions in `sigil-stitch` return
  `Result<T, SigilStitchError>` (or `Result<T, <PublicSubEnum>>` within a
  subsystem) rather than primitive `Result<_, &'static str>`, `Result<_, String>`,
  or `Result<_, ()>` carriers. Name module-private rewrite, recovery, or
  classification control-flow results `*Outcome`, `*Disposition`, or
  `*Rejection`—never `*Error` and never `impl std::error::Error`. Only when a
  foreign trait signature requires `std::error::Error`, keep a minimal
  file-private adapter and convert it to a structured `SigilStitchError` before
  leaving that file.
- **Use `snafu` consistently across non-test library code.** Derive
  `snafu::Snafu` for error types instead of hand-writing `Display` and
  `std::error::Error`.
- **Fail closed without panicking in library code.** Invalid specs, type-name
  lowering errors, import conflicts, and rendering failures propagate as
  `SigilStitchError`. Reserve panics strictly for tests and violated programmer
  invariants, documented under `# Panics`.

**Domain errors are a breaking change from the `0.7.x` flat enum.** Do not
backport the hierarchy to the patch line. Use `#[snafu(transparent)]` on
named `source` variants, `.into()` for construction, and borrowed domain
accessors for inspection. Preserve typed causes when adding diagnostic context.

## Unsafe code and security

- **Do not introduce `unsafe`.** The workspace contains zero `unsafe` blocks;
  any future exception requires explicit design review and a `// SAFETY:`
  comment stating the invariant and why surrounding code upholds it.
- **Keep dependencies minimal and audited.** Avoid adding new runtime crates
  without clear justification.
- **Respect escaping and path-validation boundaries.** Route user-controlled
  string literals through `%S` / `StringLitArg`, treat `%N`/`%L`/`Raw` as
  verbatim escape hatches for trusted or pre-validated inputs, and validate
  every `ProjectSpec` relative path, collision, and pre-existing symlink before
  touching disk.

## Testing, goldens, doctests, and semver

- **Register integration tests in the consolidated harness.** `Cargo.toml` sets
  `autotests = false`; wire new integration suites into
  [tests/integration.rs](../tests/integration.rs) rather than adding standalone
  `[[test]]` binaries (keep `compatibility_semver_script.rs` separate).
- **Cover all affected languages.** Shared renderer, import, or lowering
  changes must account for every language in `tests/shared/languages.rs`
  (`BUILT_IN_LANGUAGES`) and both `DirectAdapter` and `PrettyAdapter` paths in
  `tests/renderer_parity_tests.rs`.
- **Pair golden updates with semantic assertions.** Regenerate intentional
  golden changes with `just bless`, inspect `git diff test-goldens/`, and rerun
  `just test` without `BLESS`.
- **Keep crate and book doctests synchronized.** `cargo nextest` skips
  doctests; run `just test` (nextest + `cargo test --doc --workspace`) and
  `just book-test` (`cargo test --locked --manifest-path docs/Cargo.toml --doc`),
  keeping [docs/book_tests.rs](../docs/book_tests.rs) aligned with
  [docs/src/SUMMARY.md](../docs/src/SUMMARY.md).
- **Keep UI, Python, JavaScript, TypeScript, Rust, Go, C, C++, Java, Lua, Ruby, Swift, Kotlin, Scala, C#, Dart, Bash/Zsh, PHP, OCaml, and semver gates green.** Update `trybuild` fixtures under
  `tests/ui/` for macro or deprecation diagnostics, verify Python formatting
  changes with `just ruff-python`, verify JavaScript formatting changes with
  `just oxfmt-javascript`, verify TypeScript formatting changes with
  `just oxfmt-typescript`, verify Rust formatting changes with
  `just rustfmt-rust`, verify Go formatting changes with `just gofmt-go`, verify
  C formatting changes with `just clang-format-c`, verify C++ formatting
  changes with `just clang-format-cpp`, verify Java formatting changes with
  `just google-java-format-java`, verify Lua formatting changes with
  `just stylua-lua`, verify Ruby formatting changes with `just rubyfmt-ruby`,
  verify Swift formatting changes with
  `just swift-format-swift`, verify Kotlin formatting changes with
  `just ktfmt-kotlin`, verify Scala formatting changes with
  `just scalafmt-scala`, verify C# formatting changes with
  `just csharpier-csharp`, verify Dart formatting changes with
  `just dart-format-dart`, verify Bash and Zsh formatting changes with
  `just shfmt-shell`, verify PHP formatting changes with
  `just mago-php`, verify OCaml formatting changes with
  `just ocamlformat-ocaml`, and
  verify public API changes against `just semver-check`.

## Enforcement and verification

| Area | Gate / Review |
| --- | --- |
| Formatting (default `rustfmt`) | `just fmt-check` |
| Lints and warnings (`-D warnings`) | `just lint` |
| Rustdoc warnings, links, and `missing_docs` | `RUSTDOCFLAGS=-Dwarnings cargo doc --workspace --no-deps` |
| Unit, integration, and crate doctests | `just test` / `just test-ci` |
| mdBook build and chapter doctests | `just book`, `just book-test` |
| Patch semver compatibility (`0.7.x`) | `just semver-check` |
| Ordinary runnable examples | `just example-smoke` |
| Python syntax and Ruff compatibility | `just ruff-python` |
| JavaScript Oxfmt compatibility | `just oxfmt-javascript` |
| TypeScript Oxfmt compatibility | `just oxfmt-typescript` |
| Rust Rustfmt compatibility | `just rustfmt-rust` |
| Go Gofmt compatibility | `just gofmt-go` |
| C Clang-format compatibility | `just clang-format-c` |
| C++ Clang-format compatibility | `just clang-format-cpp` |
| Java Google-java-format compatibility | `just google-java-format-java` |
| Lua StyLua compatibility | `just stylua-lua` |
| Ruby rubyfmt compatibility | `just rubyfmt-ruby` |
| Swift `swift format` compatibility | `just swift-format-swift` |
| Kotlin Ktfmt compatibility | `just ktfmt-kotlin` |
| Scala Scalafmt compatibility | `just scalafmt-scala` |
| C# CSharpier compatibility | `just csharpier-csharp` |
| Dart `dart format` compatibility | `just dart-format-dart` |
| Bash and Zsh `shfmt` compatibility | `just shfmt-shell` |
| PHP Mago compatibility | `just mago-php` |
| OCaml `ocamlformat` compatibility | `just ocamlformat-ocaml` |
| Minimum supported Rust version (`1.88.0`) | `cargo check --workspace` on Rust 1.88.0 |
| Coverage (pooled profraw cleanup) | `just coverage-nextest` |
| Ownership, API shape, error & lowering design | Code review against this document |

When a review settles a durable workspace convention not covered here, update
this document in the same change.
