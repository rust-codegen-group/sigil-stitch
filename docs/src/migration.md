# Migrating to 0.8

If you generate code with a built-in language, start with the builders below.
If you implement `RendererLang` or `CodeLang`, also check the [adapter
defaults](#external-adapters). An adapter can compile without implementing a
declaration family and still fail when asked to emit it.

## Types and declarations

| Removed input | Replacement |
| --- | --- |
| `TypeName::Generic` / `generic(base, args)` | `TypeName::application(base, args)` with each ordinary argument wrapped in `TypeArgument::Single` |
| `TypeName::Function` / `function(params, result)` | `TypeName::callable(params, vec![result])` with one unnamed, required `CallableParam::Single` per ordinary parameter |
| `TypeParamSpec`, `TypeParamKind`, `add_type_param()` | Use `add_generic_param()` on function, type and closed-sum builders. Construct a `GenericParamSpec` fallibly; use `GenericParamDomain` and `KindExpr` for explicit kinds, not a raw binder suffix. |
| Direct `EnumVariantSpec::emit()` with `VariantContext` | Add each variant to its owning `TypeSpec` builder with `add_variant()`. The adapter derives positions and separators. |
| Variant `.value(x)` | Choose `.discriminant(x)` for an identifying value or `.constructor_argument(x)` for an argument to the enum's constructor. |
| Variant `.associated_type(t)` / `.add_field(f)` | `.positional_payload(t)` / `.record_payload_field(f)` |
| `quote_style` field and `with_quote_style()` | Start with `new()` and use `with_single_quotes()` or `with_double_quotes()` on TypeScript, JavaScript and Python. |

For example, this callback takes one `T` and returns one `Promise<T>`.
The declaration binds `T`; the type expressions refer to that binding by name.

```rust
use sigil_stitch::prelude::*;

# fn main() -> Result<(), SigilStitchError> {
let t = TypeName::parameter("T");
let result = TypeName::application(
    TypeName::primitive("Promise"),
    vec![TypeArgument::Single(t.clone())],
);
let callback = TypeName::callable(
    vec![CallableParam::Single {
        name: None,
        type_name: t,
        presence: CallableParamPresence::Required,
    }],
    vec![result],
);
let handler = TypeSpec::builder("Handler", TypeKind::Interface)
    .add_generic_param(GenericParamSpec::single("T")?)
    .add_field(FieldSpec::builder("run", callback).build()?)
    .build()?;
let output = FileSpec::builder("handler.ts")
    .add_type(handler)
    .build()?
    .render(80)?;
assert!(output.contains("run: (arg0: T) => Promise<T>"));
# Ok(())
# }
```

For a function declaration, `.returns(vec![result])` requests one return slot,
even if `result` is a tuple. `.returns(vec![])` requests no payload; omitting
the setter leaves the return information unspecified.

For a C function pointer `typedef`, use a callable as the target of a
`TypeKind::TypeAlias`. Supply exactly one explicit return type (including
`TypeName::primitive("void")` for `void`) and only unnamed, required
`CallableParam::Single` parameters. Pass an empty parameter list for a callback
that takes no arguments. It renders as `(void)` because `()` leaves the arguments
unspecified before C23. A single `void` parameter also spells `(void)`; it cannot
be combined with other parameters. C does not accept a standalone callable in
a `%T` slot.

## Rendering, imports and errors

- Instead of `TypeName::render()`, `to_doc()` or `to_doc_with_lang()`, pass the
  type through `%T` in a `CodeBlock` or `$T` in `sigil_quote!`. Render the
  enclosing `FileSpec` to collect imports and choose aliases automatically.
- Replace `ImportGroup::resolve(refs)` with
  `ImportGroup::try_resolve(refs, vec![])?`. For `resolve_with_explicit`, pass
  the explicit entries as the second argument. Direct callers must call
  `lang.validate_resolved_imports(&imports)?` before rendering an import header.
- Match [domain errors](architecture.md#inspecting-failures) through borrowed
  accessors such as `error.format()` or `error.source_preparation()` rather
  than matching the former flat `SigilStitchError` variants.
- Width-aware layout now runs on sigil-stitch's built-in iterative engine
  instead of the `pretty` crate, and `LayoutBlock` expresses continuation edges
  declaratively without synthetic edge nodes. The `RenderTarget` type and
  `RenderError` variants no longer produced by the built-in renderer
  (`OutputWrite`, `InvalidUtf8`, `MissingDocumentGroup`, `MissingRootDocument`,
  `MissingCompletedLayout`, `MissingCompletedGroup`, `MissingPreferredEdges`,
  and `IncompletePreferredEdges`) have been removed.
- `RenderError` adds structured variants for multiline indentation rejection
  (`InvalidIndentUnit`), arithmetic/buffer limits (`OutputCapacityOverflow`
  with `RenderCapacityOverflow`), and internal layout invariant violations
  (`InternalLayoutInvariant` with `LayoutInvariantViolation`, including
  `InvalidGroupId`, `UndecidedGroup`, `DynamicAllLinesCandidate`,
  `CyclicCallGraph`, `DisallowedLineSuffixOp`, `MalformedChoice`, and
  `MultilineFlatBreak`). `RendererLang::indent_unit()` must not contain `\n`;
  `FileSpec::render()` (including import-only and raw files) and standalone
  rendering reject multiline indent units with `InvalidIndentUnit`.
- Relative negative-indent blocks (such as `CodeBlock::of("%<x%>", ())`) may
  still borrow enclosing block indentation in ordinary nested blocks, but they
  are now rejected with `StructureViolation::MalformedLayoutEdges` when
  inserted directly into a layout with continuation edges or candidate wrappers
  (such as Python `FieldSpec` initializers).
- Regenerate stored specs and source trees. `generic_entries` now contains
  `GenericParamSpec` values directly, without `Modern` or `Legacy` wrappers.
  Enum variants reject the old `value` field even when it is null, but still
  ignore unrelated unknown fields. Upgrade producers and consumers together:
  Serde support does not define a cross-version wire format.

## External adapters

Remove imports of `lang::config` and implementations of shared grammar hooks.
Move the decisions into the operations that consume them:

1. **Types.** The default `RendererLang::lower_type_name()` accepts only
   unqualified `Importable`, `Primitive` and `Raw`. For any other supported
   form, implement the complete [type lowering](type_name_lowering.md) operation.
   Lower children recursively, leave importable leaves structured, and reject
   unsupported variants. Use `qualify_import_reference(module, original, resolved)`
   instead of `qualify_import_name()` for resolved bindings.
2. **Declarations.** `CodeLang::capabilities()` defaults to permissive profiles,
   not a grammar. The default declaration `lower_*` methods return errors.
   Implement each supported family, including child members, and declare exact
   profiles. Read bindings through `generic_params()` and lower parameters and
   constraints inside the owning declaration instead of calling
   `ParameterSpec::emit_into()`, `emit_type_context()` or the shared
   where-clause helpers. Compose
   annotations with `annotation.emit_with_syntax(prefix, suffix)?` instead of
   `annotation.emit(lang)?`.
3. **Blocks.** Replace string-only `BlockOpen`, `BlockClose` and `BranchClose`
   nodes with `BlockOpenIntent`, `BlockCloseIntent` and `BranchCloseIntent`
   carrying a `BlockIntent`. Override the [renderer events](adding_a_language.md#renderer-events)
   when the default indentation, braces or semicolons do not fit the target.
4. **Rewrites.** Replace `rewrite_nodes()` with `try_rewrite_nodes()` and
   propagate errors with `?`. The default does nothing. Use
   `lang::rewrite::try_walk_nodes_mut()` to visit nested blocks, layouts and
   sequences within the single rewrite pass.

Check both standalone blocks and complete files, including nested types with
conflicting import names. Compare wide and narrow output and verify that
unsupported input fails before rendering. See [Adding a Language](adding_a_language.md)
for the validation and lowering hooks.
