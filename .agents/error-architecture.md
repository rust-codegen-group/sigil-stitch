# Error architecture for agents

Implementation and review reference for `sigil-stitch`'s value-typed error
model. Normative crate rules live in the
[Rust coding standards](../contributing/rust-coding-standards.md#error-handling);
this document maps where each failure lives, how foreign errors convert at
crate boundaries, which legacy shapes are frozen on `0.7.x` versus retiring on
the next breaking line, and what reviewers must verify.

## Placement decision table

Choose the representation from the role of the failure:

| Role | Representation | Naming | `std::error::Error` |
| --- | --- | --- | --- |
| General or small domain failure (1–4 variants) | Direct variant on `SigilStitchError` (e.g., `EmptyName`, `DuplicateFileName`, `MissingLang`, `Io(IoError)`) | Variant on `SigilStitchError` | Via `SigilStitchError` |
| Self-contained lowering/rendering subsystem (5+ structured variants) | Public `#[non_exhaustive]` payload-only sub-enum on `SigilStitchError` + accessor (internal helpers within that subsystem may return `Result<T, <Subsystem>Error>`) | `pub enum <Subsystem>Error` | Yes (`snafu::Snafu`) |
| Small structured value payload (1–4 variants, e.g., `TypeMemberNameOrigin`) | Public `#[non_exhaustive]` value enum (`Debug + Clone + PartialEq + Eq`) carried inside a `SigilStitchError` variant | Domain noun (not `*Error`) | No |
| Execution-time callback rejection (`ImportAliasConflictResolver::resolve`) | Public value-typed rejection carrier, translated into `SigilStitchError` at the import-resolution boundary | `*Rejection` (`ImportAliasRejection`) | No |
| Module-private rewrite, classification, or macro parse-recovery control flow | Module-private enum/struct pairing `SigilStitchError` or `syn::Error` with cursor/state metadata (e.g., `Recovered<T>`) | `*Outcome`, `*Disposition`, `*Rejection` | No |
| Compile-time proc-macro diagnostics (`sigil-stitch-macros`) | `syn::Error` / `syn::Result` emitted via `into_compile_error()` at the `#[proc_macro]` boundary | `syn::Error` | Via `syn` |
| External trait requiring `std::error::Error` | Minimal file-private adapter marker, converted to structured `SigilStitchError` before leaving that file | File-private adapter type | Yes (file-local only) |

## Target public sub-enum map and `0.8+` consolidation

`just semver-check` enforces zero breaking changes on the `0.7.x` patch line,
so the existing 104 variants on `SigilStitchError` stay intact until `0.8+`.
Apply the 3-criterion payload-only sub-enum rule to any new self-contained
domain immediately, and target these domain sub-enums when consolidating
`SigilStitchError` on the next breaking line:

| Sub-enum | Owning domain boundary | Accessor | Current flat variants |
| --- | --- | --- | --- |
| `FunctionLoweringError` | Function placement, visibility, receivers, capabilities, parameters, returns, constructors/destructors | `function_lowering()` | 27 |
| `TypeDeclarationError` | Type kinds, aliases, enums, type parameters, modifiers, abstract types, cross-member collisions (`TypeMemberNameOrigin`) | `type_declaration()` | 14 |
| `VariantLoweringError` | Enum variant owners, capabilities, record fields, constructors, operands, annotations | `variant_lowering()` | 12 |
| `ClosedSumError` | Closed-sum support, duplicate cases/fields, payload forms, lowering | `closed_sum()` | 9 |
| `PropertyLoweringError` | Property contexts, capabilities, accessors, setter params, modifiers | `property_lowering()` | 9 |
| `FormatError` | Format string parsing, specifier/argument counts and kinds, indent balance, templates, control-flow blocks | `format()` | 8 |
| `TypeNameLoweringError` | Source rewrite validation, `TypeName` lowering/validation, `FloatValue` lowering | `type_name_lowering()` | 7 |
| `FieldLoweringError` | Field contexts, capabilities, modifiers, operands | `field_lowering()` | 6 |
| `ImportError` | Module path validation, alias conflicts, resolver rejections, resolved import validation | `import()` | 5 |

Small value carriers without a large variant tree (`IoError { kind, os_code, message }`
replacing raw `std::io::Error`, `TypeMemberNameOrigin`, `EmptyName`,
`DuplicateFileName`, `MissingLang`, `FileSpecValidation`, `ProjectSpecValidation`)
live directly as payloads on `SigilStitchError` variants.

## Foreign-error boundary extraction

Extract every policy- and diagnostic-relevant signal where a foreign error
enters `sigil-stitch` so `SigilStitchError` achieves `Clone + PartialEq + Eq`
and callers match structured fields directly:

| Foreign source | Signals extracted at boundary | Target destination |
| --- | --- | --- |
| `std::io::Error` | Extract `kind: io::ErrorKind`, `os_code: raw_os_error()`, operation/path context, and `message`; replace synthesized `io::Error::new(...)` pre-write checks (symlinks, parent non-directory, target directory, unsafe relative path) with explicit structured project-path variants | `SigilStitchError::Io(IoError)` or explicit project-path variant (`0.8+`; preserve `Io` shape on `0.7.x`) |
| `pretty::BoxDoc::render` (`std::io::Error`) & `String::from_utf8` (`FromUtf8Error`) | Extract structured renderer write vs UTF-8 failure kind instead of formatting into catch-all `Render { context, message }` | Structured renderer failure variant on `SigilStitchError` |
| `std::num::ParseIntError` | Map directly to structured type-name lowering variant (as in `src/lang/type_name_lowering/scala.rs`) | `TypeNameLoweringError` / `UnsupportedTypeName` |
| `ImportAliasRejection` | Preserve rejection reason across the `ImportAliasConflictResolver::resolve` seam (`src/import.rs`) | `SigilStitchError::ImportAliasResolverRejected` |
| `syn::Error` | Confined strictly to `sigil-stitch-macros`, converted to compile errors at the proc-macro boundary; runtime generated code returns `Result<CodeBlock, SigilStitchError>` | `proc_macro::TokenStream` (`compile_error!`) |

## Legacy surfaces being retired during convergence

Pre-existing modules still contain legacy shapes (frozen on `0.7.x` where
covered by `cargo-semver-checks`). Keep edits clean by routing new failure
paths through structured value types rather than extending these legacy items:

- **Blocking non-value field on `SigilStitchError` (retiring in `0.8+`):**
  `SigilStitchError::Io { source: std::io::Error, context: String }`
  (`src/error.rs`)—the sole field preventing `SigilStitchError` from deriving
  `Clone`, `PartialEq`, and `Eq`—along with synthesized `std::io::Error::new(...)`
  pre-write validation in `src/spec/project_spec.rs`.
- **Overloaded catch-all `SigilStitchError::Render` (retiring):** currently
  reused across five unrelated domains: `DirectAdapter`/`PrettyAdapter`
  invariants (`src/code_renderer/`), `type_name_render::render_canonical`
  (`src/type_name_render.rs`), missing/unrecognized extensions in
  `FileSpecBuilder::build` (`src/spec/file_spec.rs`), invalid project paths in
  `ProjectSpecBuilder::build` (`src/spec/project_spec.rs`), and 0.6.8
  `LegacyTypeMarkers` failures (`src/lang/compatibility_markers.rs`).
- **Single-string buckets and flat 104-variant root (retiring in `0.8+`):**
  `SigilStitchError::Template { message }` and
  `SigilStitchError::InvalidModulePath { message }`, plus the 104-variant flat
  `SigilStitchError` awaiting domain sub-enum consolidation.
- **Primitive internal `Result` carriers and misnamed macro carrier (retiring):**
  `validate_edge_structure -> Result<(), &'static str>` (`src/code_node.rs`),
  `csharp_constraints::validate_* -> Result<(), &'static str>`
  (`src/lang/csharp_constraints.rs`),
  `normalize_project_path -> Result<NormalizedProjectPath, String>`
  (`src/spec/project_spec.rs`),
  `lifetime_constraint_subject_name -> Result<Option<&str>, ()>`
  (`src/lang/rust.rs`—a tri-state control-flow classification), and
  `StatementParseError` (`macros/src/parse/statements.rs`—parse-recovery
  control carrier alongside `Recovered<T>`).

## Review checklist

Verify every item before approving any PR that adds, modifies, or classifies
errors:

- [ ] Every added or modified fallible public API in `sigil-stitch` returns
      `Result<T, SigilStitchError>` (or `T` directly when infallible), excluding
      only `ImportAliasConflictResolver::resolve` (`ImportAliasRejection`),
      `std::fmt::Display`, and compile-time `syn::Error` in `sigil-stitch-macros`.
- [ ] Zero crate-local `Result` aliases are introduced.
- [ ] Every newly added error type or payload enum derives `Clone`, `Debug`,
      `PartialEq`, `Eq` (plus `snafu::Snafu` and
      `#[snafu(visibility(pub(crate)))]` when it is an error enum) and carries
      `#[non_exhaustive]`, with owned structured fields (zero `Arc` clone
      wrappers, `Box<dyn std::error::Error>`, or raw foreign error fields).
      Mid-convergence additions to `SigilStitchError` on `0.7.x` keep every new
      variant's payload fields strictly `Clone + PartialEq + Eq`.
- [ ] Every new public sub-enum owns a self-contained domain boundary, carries
      5+ structured variants, stays payload-only with a `SigilStitchError`
      accessor, and is marked `#[non_exhaustive]`.
- [ ] New failure paths use explicit domain variants on `SigilStitchError` (or
      its owning sub-enum)—zero new catch-all `Render { context, message }`
      reuse, synthesized `std::io::Error::new(...)` validation, primitive
      internal `Result<_, &'static str>` / `Result<_, String>` / `Result<_, ()>`
      carriers, or `downcast_ref` lookups.
- [ ] Module-private rewrite, recovery, and classification carriers are named
      `*Outcome`, `*Disposition`, or `*Rejection` and do not implement
      `std::error::Error`.
- [ ] Patch compatibility and documentation gates pass: `just semver-check`,
      `RUSTDOCFLAGS=-Dwarnings cargo doc --workspace --no-deps`, `just book`,
      and `just book-test` (keeping `docs/book_tests.rs` synchronized if any
      book chapter changes).
- [ ] Unit tests cover `Clone` and `PartialEq` for every newly value-typed
      error or payload type, asserting that semantically distinct failures
      compare unequal.
