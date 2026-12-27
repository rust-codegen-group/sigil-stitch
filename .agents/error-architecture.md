# Error architecture for agents

Read the [Rust coding standards](../contributing/rust-coding-standards.md#error-handling)
for the workspace rules. The [public error module](../src/error.rs) defines the
root and re-exports the domain types; [Inspecting failures](../docs/src/architecture.md#inspecting-failures)
shows how callers migrate from the flat enum.

## Choose the owner

- Return `Result<T, SigilStitchError>` from fallible public generation
  operations. Keep the root and each domain error `Debug + Clone + PartialEq +
  Eq + Snafu`, `#[non_exhaustive]`, with crate-visible context selectors.
- Put general failures, file/project checks and validation aggregates directly
  on the root. Preserve order and nested causes; derive counts from the lists.
  Accessors inspect a single error, never the first matching descendant.
- Use an existing domain when the caller can identify the operation that
  failed. Introduce a new public domain only for a self-contained lowering or
  rendering family with at least five distinct structured failures. Expose it
  through a `#[snafu(transparent)]` named `source` variant and a borrowed
  accessor. Use `.into()` at construction. Domain types are payloads, not
  separate public operation return types.
- Use small value enums such as `TypeMemberNameOrigin` or `StructureViolation`
  for details shared across failures. A value enum is not an error. Keep
  implementation-only classification and recovery in private `*Outcome`,
  `*Disposition` or `*Rejection` types.

## Preserve information at conversions

| Operation | What to preserve |
| --- | --- |
| File build and project write | Distinguish language inference from `MissingLang`. Normalize and check all paths before writing. Use `InvalidProjectPath`, `ProjectPathConflict`, `DuplicateFileName` or `InvalidWriteTarget` for policy violations, not manufactured I/O errors. |
| Filesystem call | Capture the actual operation and `PathBuf` in `Io`; convert `std::io::Error` once to `IoError` with kind, optional OS code and message. Do not infer policy from localized diagnostic text. |
| Document output | Use `RenderError` with `RenderPath` and structured value enums (`RenderCapacityOverflow`, `LayoutInvariantViolation`, `PreferredEdgeSide`). Keep rendering invariants distinct from invalid input, capacity overflow, and rejected hooks. |
| Rewriting and lowering | Propagate hook failures. Keep `StructureViolation` or `ModulePathViolation` when adding source location or language. Preserve the original `FloatValue` bits. Map parser failures at target-specific conversions to domain errors. |
| Import resolution | Keep `ImportAliasConflictResolver::resolve` returning `ImportAliasRejection` on rejection. Preserve it in `ImportError::ImportAliasResolverRejected`; malformed requests and invalid assignments are distinct failures. |
| Macro parsing | Keep `syn::Error` and recovery position together until `into_compile_error()`. Generated runtime code uses the library root error. |

## Review

1. Trace each failure from construction to any context enrichment, aggregation,
   display and caller match. A typed failure must not become a string in transit.
2. Verify that public adapter authors can construct the failures they own. Keep
   `From` conversions, accessors and concrete types reachable from `error`.
3. Test field identity, clone equality and inequality for distinct failures.
   Extend the [external value tests](../tests/error_value_tests.rs) for new
   domains. Exercise affected paths, including both renderer adapters where
   appropriate.
4. Run the verification gates in [AGENTS.md](../AGENTS.md). The domain hierarchy
   breaks the `0.7.x` patch interface. Do not backport it or suppress the
   existing semver gate's findings by changing the patch allowlist.
