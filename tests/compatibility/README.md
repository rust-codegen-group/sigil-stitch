# Compatibility checks

`type-name-0.6.8.json` contains five documented examples from the previous
migration. [External adapter tests](../adapter_defaults.rs) exercise the three
retained type shapes and check that the removed `Generic` and `Function`
values are rejected. Reconstruct those inputs as `Application` and `Callable`
using the [migration guide](../../docs/src/migration.md).

These examples do not define a general Serde protocol, binary format, enum
ordinal, struct field order, or serializer-byte guarantee.

The patch-release check in [check-semver.sh](../../scripts/check-semver.sh)
uses `cargo-semver-checks 0.50.0`. Its `semver-0.7.8-allowlist.txt` records
only the approved deprecation of `RendererLang::rewrite_nodes` for the 0.7.9
patch. Do not add intentional breaking changes to a patch allowlist.
