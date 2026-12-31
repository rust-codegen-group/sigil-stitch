# Compatibility checks

`type-name-0.6.8.json` contains five documented examples from the previous
migration. [External adapter tests](../adapter_defaults.rs) exercise the three
retained type shapes and check that the removed `Generic` and `Function`
values are rejected. Reconstruct those inputs as `Application` and `Callable`
using the [migration guide](../../docs/src/migration.md).

These examples do not define a general Serde protocol, binary format, enum
ordinal, struct field order, or serializer-byte guarantee.

The release-boundary check in [check-semver.sh](../../scripts/check-semver.sh)
uses `cargo-semver-checks 0.50.0` against tag `0.7.9` with
`--release-type minor`. Its `semver-0.7.9-allowlist.txt` locks the exact
audited 0.8.0 breaking delta documented in the
[migration guide](../../docs/src/migration.md) so unexpected public API breaks
fail closed. Do not add intentional breaking changes to a patch allowlist
(`semver-0.7.8-allowlist.txt` and earlier remain frozen historical patch
records).
