# 0.6.8 Compatibility Manifest

`public-api-0.6.8.txt` is the bounded inventory of public surfaces touched by
the language-owned-lowering migration. It was audited against the `0.6.8` Git
tag, not inferred from the current implementation.

Each record is `kind|public surface|retirement owner`. `compat` means the
deprecated surface remains a frozen compatibility boundary through 0.7;
the other owners name the behavior that removes current-path reads while
leaving the 0.6.8 facade available: `type-name-lowering`,
`generic-declaration-lowering`, `renderer-events`, or `quote-handling`.

The inventory is checked in three ways:

- `compatibility_0_6_8.rs` compiles exact restored signatures through the
  external crate boundary and exercises the compatibility bridges.
- `cargo-semver-checks 0.50.0` checks the active release boundary selected by
  `scripts/check-semver.sh`. For the 0.7.9 patch release against tag `0.7.8`,
  `semver-0.7.8-allowlist.txt` records only the explicitly approved
  `trait_method_marked_deprecated` entries for `RendererLang::rewrite_nodes`,
  which retains its exact 0.6.8 signature and compatibility bridge behind
  `RendererLang::try_rewrite_nodes`; no breaking public API changes are
  approved. The 0.6.8 inventory and external compatibility fixture remain the
  historical migration boundary.
- The manifest test rejects malformed or duplicate inventory records and
  requires the restored signatures, JSON fixture, complete legacy grammar-hook
  inventory, quote shims, and both infallible import resolvers to be named.

`type-name-0.6.8.json` contains only the documented JSON values covered by the
0.7 migration contract. It does not define a general Serde protocol, binary
format, enum ordinal, struct field order, or serializer-byte guarantee.
