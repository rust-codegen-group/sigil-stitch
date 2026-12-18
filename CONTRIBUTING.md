# Contributing to sigil-stitch

Thank you for your interest in contributing!

## Project Overview

sigil-stitch is a structured, language-aware Rust code generation toolkit. It
keeps semantic declarations and type references structured until a selected
language adapter validates and lowers them, then prepares imports and renders
width-aware output for the target language.

**Workspace layout:**

```
sigil-stitch/
├── src/                    # Main library crate
│   ├── code_block.rs       # CodeBlock and format string parsing
│   ├── code_node.rs        # Structured source-tree nodes for CodeBlock
│   ├── code_renderer.rs    # Prepared-tree semantic renderer
│   ├── code_template.rs    # Named-parameter templates
│   ├── type_name.rs        # Semantic TypeName enum + legacy presentation data
│   ├── type_name_render.rs # TypeName renderer retiring to the 0.6.8 bridge
│   ├── import.rs           # Import types and complete-set conflict resolution
│   ├── import_collector.rs # Import extraction from CodeBlock trees
│   ├── error.rs            # Error types (snafu)
│   ├── lang/               # Language traits, adapters, and compatibility seams
│   │   ├── mod.rs          # RendererLang and CodeLang traits
│   │   ├── config.rs       # Shared grammar types retiring to compatibility
│   │   ├── rewrite.rs      # Runtime node rewrite walker
│   │   ├── typescript.rs   # One file per language: typescript, javascript,
│   │   └── ...             # rust, go, python, java, kotlin,
│   │                       # swift, dart, scala, haskell, ocaml, c,
│   │                       # cpp, bash, zsh, lua, csharp
│   └── spec/               # Structural builders (emit CodeBlocks)
│       ├── type_spec.rs    # Class, struct, interface, trait, enum, type alias, newtype
│       ├── closed_sum_spec.rs      # Complete closed-sum declarations
│       ├── closed_sum_case_spec.rs # Unit, positional, and record cases
│       ├── fun_spec.rs     # Functions and methods
│       ├── field_spec.rs   # Struct fields / class properties
│       ├── file_spec.rs    # Top-level file orchestrator
│       ├── project_spec.rs # Multi-file generation
│       └── ...             # ParameterSpec, PropertySpec, AnnotationSpec, etc.
├── macros/                 # sigil_quote! proc macro crate
│   └── src/parse/          # Tokenizer: lang.rs (MacroLang), format.rs, statements.rs
├── tests/                  # Integration tests (one directory per language)
│   ├── <lang>/             # main.rs + quote_*.rs + builder_*.rs submodules
│   └── shared/golden.rs    # Golden test assertion helper
├── test-goldens/           # Golden test output files (one directory per language)
└── docs/                   # mdbook documentation and Cargo doctest harness
    ├── Cargo.toml          # standalone documentation test crate
    └── book_tests.rs       # chapters included as Rust doc modules
```

**Key dependencies:** `pretty` (Wadler-Lindig formatting), `serde` + `derive` (serialization), `snafu` (errors).

For a deeper dive, see the [Architecture](docs/src/architecture.md) chapter.

## Build and Test Commands

Requires Rust edition 2024, MSRV 1.88.0. Install [just](https://github.com/casey/just) for the task runner.
Book commands require mdBook. `book-test` builds the documentation test crate
with Cargo; its manifest uses a relative path dependency on this crate. Keep
`docs/book_tests.rs` synchronized with the chapters listed in
`docs/src/SUMMARY.md`.

```bash
# Core workflow
just test              # cargo nextest + doctests
just lint              # cargo clippy -- -D warnings
just check             # fmt + test + lint
just example-smoke     # run every ordinary example

# Golden tests
just bless             # BLESS=1 cargo test — regenerate golden files

# Coverage
just coverage          # summary table
just coverage-html     # HTML report, opens in browser
just coverage-lcov     # LCOV output for CI/editors
just coverage-nextest  # LCOV from the nextest test suite
just semver-check      # verify the active patch compatibility delta

# Documentation
just doc               # cargo doc --no-deps --open
just book              # mdbook build docs
just book-test         # compile and run documentation examples
just book-serve        # mdbook serve with live reload
```

CI runs formatting, clippy, documentation, mdBook, semver, example-smoke,
nextest, MSRV, and coverage jobs on every PR. The local equivalents are the
recipes listed above; the test and coverage jobs use `cargo-nextest`.

## Code Style

- **Formatting:** `cargo fmt` with default rustfmt settings. CI enforces `cargo fmt --check`.
- **Linting:** `cargo clippy -- -D warnings`. All warnings are errors in CI (`RUSTFLAGS=-Dwarnings`).
- **No comments by default.** Only add a comment when the _why_ is non-obvious — a hidden constraint, a workaround, a surprising invariant. Don't explain what the code does; well-named identifiers do that.
- **No unnecessary abstractions.** Three similar lines are better than a premature helper. Don't add features, refactoring, or error handling beyond what the task requires.
- **Builder pattern:** Spec builders (`TypeSpec`, `ClosedSumSpec`, `ClosedSumCaseSpec`, `FunSpec`, `FieldSpec`, `FileSpec`, etc.) take `mut self` and return `Self` for every setter -- chain them fluently: `FunSpec::builder("f").returns(vec![t]).body(b).build()`. `CodeBlockBuilder` takes `&mut self` -- use a `let mut` binding and call methods on it.
- **Trait objects for language:** Public types no longer carry a language generic. The language enters at render time as `&dyn CodeLang`. `FileSpec` stores the language internally. `CodeBlock`, `TypeName`, and all specs have language-agnostic Rust types, but literal `CodeBlock` content is target-associated rather than automatically portable.
- **`BoxDoc` never appears in a language hook:** Current complete declaration
  lowerers and the accepted type-name seam return structured `CodeBlock`
  values. `type_name_render.rs` is being retired to the frozen 0.6.8 bridge;
  only the final renderer interprets prepared blocks into `BoxDoc` values.

## Error Handling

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
  standard-library errors (`std::io::Error`, `pretty::BoxDoc::render`,
  `FromUtf8Error`, `ParseIntError`) into crate-owned value-typed payloads where
  they enter `sigil-stitch` so third-party error types stay out of public error
  signatures and callers never rely on `downcast_ref`. Use explicit structured
  variants for pre-write path/symlink/collision validation instead of
  synthesizing `std::io::Error::new(...)`.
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

*Transitional note:* While `0.7.x` preserves patch-level semver compatibility
enforced by `just semver-check`, `SigilStitchError::Io { source: std::io::Error, context }`
(the sole field currently blocking `Clone + PartialEq + Eq` on
`SigilStitchError`), the flat 104-variant layout, and legacy `Render` /
`Template` / `InvalidModulePath` call sites remain in `src/error.rs` until the
next breaking line (`0.8+`). Every newly added variant, payload enum, and call
site on `0.7.x` must keep its payloads strictly value-typed (`Clone + PartialEq + Eq`)
without embedding new foreign error types, expanding catch-all `Render` reuse,
or introducing primitive internal `Result` carriers.

## Testing

**Unit tests** live alongside source code in `#[cfg(test)]` modules.

**Integration tests** are in `tests/`, organized by language directory:
- `tests/<lang>/main.rs` — test harness entry point with submodules
- `tests/<lang>/quote_*.rs` — `sigil_quote!` macro tests
- `tests/<lang>/builder_*.rs` — builder API tests

**Golden tests** compare rendered output against files in `test-goldens/<lang>/`. The workflow:

1. Tests call `golden::assert_golden("lang/test_name.ext", &output)`
2. On normal runs, the assertion compares output against the golden file and fails on mismatch
3. `BLESS=1 cargo test` (or `just bless`) writes actual output to the golden files
4. Review the diffs in `test-goldens/` manually, then commit

When your change affects rendered output:
1. Run `just bless` to update golden files
2. `git diff test-goldens/` to review what changed
3. Commit the updated golden files together with your code change

**Adding a language:** See [Adding a Language](docs/src/adding_a_language.md) for the full walkthrough — implement `CodeLang`, add tests, run `just bless`, review golden files.

## Security Considerations

sigil-stitch generates source code. Malformed or malicious input to the code generator could produce dangerous output (injection, path traversal, etc.). Keep these principles in mind:

- **String literals are escaped.** `%S` / `StringLitArg` passes through `lang.render_string_literal()`, which escapes quotes, backslashes, and control characters per language. Never bypass this by using `%L` for user-supplied strings.
- **Identifiers from `%N` / `NameArg` are not escaped.** If an identifier comes from untrusted input, validate it before passing it to the code generator.
- **`%L` and `Raw` are escape hatches.** They emit content verbatim with no sanitization. Only use them for trusted, developer-controlled values.
- **Project file paths are validated before building and writing.** `ProjectSpecBuilder::build()` normalizes relative paths and rejects empty or directory-only paths, absolute paths, drive prefixes, `..` traversal, control characters, duplicate targets, and file-versus-directory collisions. `ProjectSpec::write_to()` and `write_to_with_import_alias_resolver()` re-check those invariants and reject pre-existing symlinks or conflicting directory/file entries under `base_dir` before writing to disk. Standalone `FileSpec` filenames check only non-emptiness and extension detection in memory until added to a `ProjectSpec`.
- **No network access.** The library is purely in-memory. `ProjectSpec::write_to()` writes to local disk but never makes network calls.
- **Dependencies are minimal.** `pretty`, `serde`, `snafu` — all well-audited, widely-used crates. No `unsafe` in sigil-stitch itself.

## Development Guide

The [sigil-stitch book](docs/src/SUMMARY.md) covers the internals:

- [Architecture](docs/src/architecture.md) — ownership, source preparation, import resolution, and rendering
- [TypeName Validation and Lowering](docs/src/type_name_lowering.md) — fallible language-owned type-expression lowering
- [Language-Aware Tokenizer](docs/src/macrolang.md) — `MacroLang` enum, annotation heuristics, runtime rewrite passes
- [Adding a Language](docs/src/adding_a_language.md) — implementing the CodeLang trait step by step

Build the book locally:

```bash
just book          # build the book
just book-serve    # live-reload
```

## License

Licensed under either of Apache License 2.0 or MIT License at your option. Any contribution intentionally submitted for inclusion in the work shall be dual licensed as above, without any additional terms or conditions.
