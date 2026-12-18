# AGENTS.md

`sigil-stitch` is a structured, language-aware Rust code generation toolkit
(edition 2024, MSRV 1.88.0).

## Standards and guardrails

- Read and follow the
  [Rust coding standards](contributing/rust-coding-standards.md) before
  writing, planning, or reviewing Rust changes.
- Before editing code or reviewing a PR, check
  [.agents/defensive-patterns.md](.agents/defensive-patterns.md) for the change
  surface you touch.
- Before adding, changing, or reviewing error types, foreign-error boundary
  conversions, or failure-recovery control flow, read
  [.agents/error-architecture.md](.agents/error-architecture.md).
- Keep type-bearing values as `TypeName` until complete language-owned lowering
  before import collection; language hooks return structured `CodeBlock` values
  and never `BoxDoc`.
- Propagate hook, builder, format, and render failures through
  `SigilStitchError`; generated code fails closed rather than silently dropping
  syntax.

## Route by change surface

Read the owning contract page before changing behavior, and update it in the
same PR when observable behavior changes:

| Changing | Read first |
| --- | --- |
| Pipeline, specs, lowering, imports, renderer | [docs/src/architecture.md](docs/src/architecture.md) |
| Public concepts and declaration terminology | [docs/src/code_generation_vocabulary.md](docs/src/code_generation_vocabulary.md) |
| Declaration specs and language lowering | [docs/src/declaration_lowering.md](docs/src/declaration_lowering.md) |
| `TypeName` validation and lowering | [docs/src/type_name_lowering.md](docs/src/type_name_lowering.md) |
| `sigil_quote!` tokenizer and `MacroLang` | [docs/src/macrolang.md](docs/src/macrolang.md) |
| Adding or updating a language adapter | [docs/src/adding_a_language.md](docs/src/adding_a_language.md) |
| 0.6.8 compatibility bridge | [docs/src/legacy_compatibility_and_migration.md](docs/src/legacy_compatibility_and_migration.md) |

## Workspace layout

```text
src/               Core library crate (specs, lowering, imports, renderer, 20 languages)
macros/            `sigil_quote!` proc-macro crate (`sigil-stitch-macros`)
tests/             Consolidated integration harness (`tests/integration.rs`) and compatibility suites
test-goldens/      Per-language golden output fixtures
examples/          Runnable examples and multi-compiler acceptance harnesses
benches/           Criterion benchmarks
CONTRIBUTING.md    Contributor guide
contributing/      Workspace coding standards
docs/              mdBook documentation (`docs/src/`) and isolated doctest crate (`docs/Cargo.toml`)
.agents/           Agent-only checklists and workflow references
```

## Verification gates

Run focused tests while iterating, then verify the gates relevant to your
change before handing off:

- Formatting, lints, and tests: `just check`, `just example-smoke`
- Patch semver compatibility: `just semver-check`
- Rustdoc and mdBook: `RUSTDOCFLAGS=-Dwarnings cargo doc --workspace --no-deps`,
  `just book`, `just book-test` (keep `docs/book_tests.rs` synchronized with
  `docs/src/SUMMARY.md`)
- Coverage: `just coverage-nextest`
