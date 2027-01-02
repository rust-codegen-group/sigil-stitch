# Contributing to sigil-stitch

Thank you for your interest in contributing!

Read the [Rust coding standards](contributing/rust-coding-standards.md) before
writing or reviewing Rust code.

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
│   ├── type_name.rs        # Semantic TypeName expressions
│   ├── type_name_lowering/ # Shared type validation and structured source helpers
│   ├── source_preparation.rs # Rewrite and lower source before import collection
│   ├── import.rs           # Import types and complete-set conflict resolution
│   ├── import_collector.rs # Import extraction from CodeBlock trees
│   ├── error.rs            # Error types (snafu)
│   ├── lang/               # Language traits, adapters, and target grammar
│   │   ├── mod.rs          # RendererLang and CodeLang traits
│   │   ├── type_name_lowering/ # Per-language type expressions
│   │   ├── type_lowering/  # Per-language type declarations
│   │   ├── rewrite.rs      # Runtime node rewrite walker
│   │   ├── typescript.rs   # One file per language: typescript, javascript,
│   │   └── ...             # rust, go, python, java, kotlin,
│   │                       # swift, dart, scala, haskell, ocaml, c,
│   │                       # cpp, bash, zsh, lua, csharp, php, ruby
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

**Key dependencies:** `serde` + `derive` (serialization), `snafu` (errors), `unicode-width` / `unicode-ident` / `unicode-normalization` (Unicode width and identifiers), `ryu-js` (JS/TS numeric property keys). Width-aware layout is implemented directly inside `src/code_renderer/`.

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

# Oracle formatter compatibility (prebuilt linux/amd64 container)
just oracle-docker           # run all pinned oracle formatter suites in Docker
just oracle-docker dart      # filter to one language's oracle suite in Docker
just oracle-docker-build     # build the oracle formatter image locally
just oracle-image-tag        # print the content-addressed GHCR image tag

# Documentation
just doc               # cargo doc --no-deps --open
just book              # mdbook build docs
just book-test         # compile and run documentation examples
just book-serve        # mdbook serve with live reload
```

CI runs formatting, clippy, documentation, mdBook, semver, example-smoke,
oracle formatter compatibility, nextest, MSRV, and coverage jobs on every PR.
The local equivalents are the recipes listed above; the test, coverage, and
containerized oracle jobs use `cargo-nextest`.

**Oracle formatter environment:** CI builds and caches a content-addressed
`linux/amd64` container image (`ghcr.io/rust-codegen-group/sigil-stitch-oracle`)
from `.github/docker/oracle-formatters.Dockerfile` and
`scripts/verify-oracle-env.sh` in the `oracle-image` stage, then runs all
pinned oracle compatibility suites together in one `oracle-formatters` job.
To add or bump a formatter in CI, update `.github/docker/oracle-formatters.Dockerfile`
and `scripts/verify-oracle-env.sh`; external workflows can reuse the published
image directly via `container: ghcr.io/rust-codegen-group/sigil-stitch-oracle:latest`
(or a content-addressed `:sha-<hash>` tag). Per-language `just <tool>-<lang>`
recipes remain available for running a single oracle natively.

## Code Style and Error Handling

Follow the [Rust coding standards](contributing/rust-coding-standards.md) for
module layout, ownership, builder receivers, keeping private layout IR out of
language hooks, `#![deny(deprecated)]` compatibility firewalls, value-typed
[error handling](contributing/rust-coding-standards.md#error-handling), and
verification gates.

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
- **Dependencies are minimal.** `serde`, `snafu`, Unicode crates, and `ryu-js` — all well-audited, widely-used crates. No `unsafe` in sigil-stitch itself.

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
