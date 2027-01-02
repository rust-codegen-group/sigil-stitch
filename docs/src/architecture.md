# Architecture

This chapter describes how sigil-stitch carries declaration intent to source
text. It covers ownership, the materialization and rendering pipeline, and
import resolution.

Every adapter supplies the grammar for the declarations it supports.
Permissive capabilities do not provide a fallback implementation. See
[Declaration Specs and Language Lowering](declaration_lowering.md) for the
ownership model and [Migrating to 0.8](migration.md) for changes to builders
and external adapters.

## Pipeline and Ownership

```text
Declaration specs + TypeName + FloatValue + opaque CodeBlock payloads
                         |
                         +-- intrinsic validation
                         +-- target capability validation
                         |
                         v
              target-language adapter
              owns complete declaration lowering
                         |
                         v
                   CodeBlock tree
                         |
                         +-- rewrite each source tree exactly once
                         +-- validate rewritten structure
                         +-- fallible language-owned value/type lowering
                         +-- validate lowering results
                         +-- collect and resolve imports
                         +-- final render with no rewrite or semantic lowering
                         |
                         v
                     source text
```

The important seam is between declaration intent and target grammar. Specs own
the former; a language adapter owns the latter. `CodeBlock` is the shared
structured source container passed through source rewrite, type-name lowering,
import resolution, and final rendering. A block is associated with its selected
target and is not a portable cross-language program.

## Inspecting failures

Fallible generation operations return `Result<T, SigilStitchError>`. Use `?`
to propagate a failure. To recover, borrow the relevant domain error instead
of parsing its display text. For example, a match on the former flat
`SigilStitchError::TrailingFormatMarker` becomes:

```rust
use sigil_stitch::error::FormatError;
use sigil_stitch::prelude::CodeBlock;

let error = CodeBlock::of("name%", ()).unwrap_err();
match error.format() {
    Some(FormatError::TrailingFormatMarker { offset, .. }) => assert_eq!(*offset, 4),
    _ => panic!("unexpected error: {error}"),
}
```

`SigilStitchError` and its domain errors implement `Clone`, `PartialEq` and
`Eq`. Equality compares the complete stored values, including messages and
ordered validation failures. Domain accessors inspect only the current level:
walk `ProjectSpecValidation.errors` and `FileSpecValidation.errors` explicitly,
using `errors.len()` instead of separate count fields. A file with no language
can contribute `MissingLang` directly. Validation collects independent errors;
materialization and rendering still stop at the first failure.

Adapters construct a domain error and convert it with `.into()`. Use
`function_lowering()`, `type_declaration()`, `closed_sum()`, `variant_lowering()`,
`field_lowering()` or `property_lowering()` for declarations. `format()` covers
templates and block construction, `source_preparation()` covers rewritten
source and type or floating-value lowering, `import()` covers resolution, and
`render()` covers final rendering. These are typed payloads, not additional
public return types or guaranteed entries in the `Error::source()` chain.

The former `Render { context, message }` also covered failures outside rendering.
Match `LanguageInferenceFailed` for unknown or absent extensions and
`InvalidProjectPath`, `ProjectPathConflict` or `InvalidWriteTarget` for path
checks. Only actual filesystem failures use `Io { operation, path, source }`.
`source` is an owned `IoError` snapshot: read `source.kind` and `source.os_code`
instead of calling `kind()` and `raw_os_error()` on a `std::io::Error`. The
message is diagnostic text, not a portable identifier.

## Language Interfaces

`src/lang/mod.rs` defines two traits:

- **`RendererLang`** is the renderer-only interface used by
  `code_renderer.rs`. It covers file extensions, string literals, block
  rendering, complete fallible `lower_type_name()` and `lower_float_value()`
  seams, and other stable final-rendering policy. Implementing it is sufficient
  for direct `CodeBlock` rendering. Built-in adapters lower complete `TypeName`
  values to non-empty `CodeBlock`s. The default `lower_type_name()` accepts
  only unqualified `Importable`, `Primitive` and `Raw`.
- **`CodeLang: RendererLang`** adds declaration representability, lowering,
  imports, and spec-level documentation. A complete type crosses
  `validate_type()` / `collect_type_validation_errors()` and then
  `lower_type(ValidatedType) -> Vec<CodeBlock>`. The result contains one or
  more non-empty blocks; an empty vector or block fails closed. The validated
  view contains crate-validated child wrappers, so the type adapter owns the
  declaration's preamble, header, relationships, body order, primary
  constructor, close, and output cardinality while reusing complete child
  lowerers for child grammar.
  Closed sums use a separate complete-declaration seam:
  `validate_closed_sum()` and `lower_closed_sum(ValidatedClosedSum)`. The
  dedicated view tells the adapter that the declaration is a closed sum; the
  adapter validates its complete case set and chooses one declaration, nested
  case declarations, or several sibling blocks. There is no shared nesting or
  sealed-syntax interface.
  After crate-owned validation against
  the selected adapter, `validate_function()` may add target-local checks to a
  classified `FunctionIntent`. sigil-stitch then constructs a
  `ValidatedFunction`; `lower_function()` accepts that validated read-only view
  and returns a structured `CodeBlock`. Every adapter that omits this operation
  fails with `MissingFunctionLowerer`, including permissive adapters. The
  borrowed `returns()` view preserves unspecified, empty, and ordered typed
  slots, while `throws()` exposes the ordered declared exception types. The
  latter is currently supported only by Java's member, interface-member, and
  constructor profiles; an empty list is intentionally inert on every target.
  Language validation owns cardinality; a tuple is one slot, never a substitute
  for several returns. Fields follow the same pattern at
  sequence granularity: `validate_fields()` receives `FieldSequenceIntent`,
  `collect_field_validation_errors()` preserves independent sibling failures,
  and `lower_fields()` receives `ValidatedFields`. Properties use
  `PropertyIntent` with a direct-or-owner-aware `PropertyContext`;
  `collect_property_validation_errors()` preserves independent failures and
  `lower_property()` receives a crate-constructed `ValidatedProperty`. The
  adapter decides whether one property becomes separate accessor declarations,
  a computed-property body, or target-local methods. After every member family
  has been checked, one validation-only `TypeMembersIntent` containing the
  owner's semantic fields, properties, and explicit methods passes through
  `validate_type_members()` and its additive collector. This seam handles
  cross-family relationships and has no lowering counterpart. Enum variants
  likewise use a complete sequence:
  `validate_variants()` sees the owning declaration, complete ordered
  `VariantIntent`, and whether non-variant members exist; adapters with
  independent per-variant checks implement the
  additive `collect_variant_validation_errors()` seam. `lower_variants()`
  receives `ValidatedVariants` and owns preambles, payload spelling,
  separators, and section termination. Callers do not assemble target
  declaration grammar from fragments, and adapters cannot construct or bypass
  the validated wrappers.

Each supported language implements both traits in its own module
(`src/lang/typescript.rs`, etc.). Control-flow nodes carry a language-neutral
`BlockIntent`; each adapter maps that intent locally through
`render_block_open()`, `render_block_close()`, and
`render_branch_transition()`. The renderer calls those complete events
directly. Languages can implement `try_rewrite_nodes()` for
structural or literal fixups such as Go IIFE `}()` fusion or C++ lambda `};`
semicolons, returning a `SigilStitchError` when target-local normalization
cannot complete. The core calls the hook once per source block after
declaration lowering and before
floating-value and type-name lowering. If the hook returns an error, preparation
aborts before post-rewrite structural validation; otherwise the core validates
the rewritten structure before continuing. Floating-value-lowering results,
type-name-lowering results, and raw import metadata are not rewritten.

Built-in type and function lowerers spell type parameters, bounds,
lifetimes, kinds, context bounds, and explicit constraint clauses locally;
shared helpers may merge semantic constraint values but select no tokens or
placement.

At the macro level, the `MacroLang` enum (`macros/src/parse/lang.rs`) provides compile-time language-aware tokenizer annotations. Languages like Bash, Zsh, Go, and Haskell get specialized spacing rules in `sigil_quote!` without runtime overhead. See [Language-Aware Tokenizer](macrolang.md).

Public container types have no language generic parameter. The language enters
as `&dyn RendererLang` for direct rendering or `&dyn CodeLang` for declaration
materialization. `FileSpec` stores a `Box<dyn CodeLang>` internally. A
`CodeBlock` can nevertheless contain target-specific literal text; language
independence of its Rust type is not a promise that every block is portable.

## Macro Front End

`sigil_quote!` has a private typed pipeline before the public `CodeBlock` layer:

```text
macro tokens
    -> parse::parse_input
    -> private FormattedCode / QuoteArg / Statement parse forms
    -> infallible codegen
    -> caller-scope CodeBlockBuilder calls
```

Rust-bearing values cross the parser boundary as `syn::Expr`, `syn::Pat`, or
`syn::Local`; codegen quotes those nodes directly and never reparses token
strings. A `FormattedCode` privately couples each target format string to its
typed arguments, deriving the format specifier from the argument variant so
the two cannot drift apart.

Parsing returns `syn::Error`. Independent failures are combined while recovery
can advance to a reliable sibling statement, interpolation group, or loop
option boundary. No partial parse model reaches codegen. Direct ordinary and raw string
literals use `syn::LitStr` decoding. A single-pass lexical boundary scan skips
Rust strings, characters, nested comments, and nested braces before each
`@{...}` body is parsed once as a Rust expression; dynamic string expressions
are not scanned.

Generated parsed blocks and splices use nested builders. Their runtime failures
flow into a local first-error slot rather than `unwrap`. Flat guarded lowering
skips later work after a helper failure, introducing a scoped continuation only
when a subsequent `$let` must remain visible to later statements. Caller `?`,
`return`, `break`, and `continue` targets remain unchanged. A validation
pass limits these guarded `$let` continuations to 128 levels so pathological
input fails with a macro diagnostic instead of exhausting rustc while parsing
the generated nesting. The public `CodeBlock`, error, and rendering contracts
are unaffected.

## Floating-Value Construction

`FloatValue` carries binary32 or binary64 integer bits, not a type reference or
decimal token. `%L`, macro `$L`, and template literal parameters accept it
directly through the existing `Arg::Code` nested-block carrier. The resulting
`CodeNode::FloatValue` retains the format and bits without choosing a target.

Source preparation uses the actual file or renderer's selected language. After
source rewrite and structural validation, it calls
`RendererLang::lower_float_value()` for every value occurrence, including nested
blocks and sequences. Each result must be non-empty, structurally balanced,
and contain no further deferred floating values. Type references in the result
then pass through ordinary type-name lowering before import collection and alias
resolution. Completed lowering results are not rewritten again. Final rendering
does not construct floating values or stringify types after imports.

Rust uses absolute core primitive `from_bits` calls; the provided default rejects
the request for other built-ins and unchanged external adapters at render time.
No numeric or byte-array fallback is implicit. The core validates structure
rather than parsing target expressions or proving a custom adapter's numeric
semantics. See [Floating Values](float_values.md) for usage and the distinction
from floating singleton types and quantization.

## Semantic Type References: TypeName

`src/type_name.rs` defines type references. Key variants:

| Variant | Example | Import Tracked? |
|---------|---------|-----------------|
| `Primitive` | `string`, `i32` | No |
| `Importable` | `User` from `./models` | Yes |
| `Parameter` | A supplied binder reference such as `n` | No |
| `Application` | `Promise<User>` or a constructor with expanded arguments | Base and complete argument patterns tracked |
| `Callable` | `(x: string) => void`, repeated or expanded segments | Parameters and returns tracked |
| `StructuralObject` | `{ status: 201; value(): Promise<Problem> }` | Property types, method parameters, and method returns tracked |
| `Array` | `User[]`, `Vec<User>` | Inner type tracked |
| `ReadonlyArray` | `readonly User[]` | Inner type tracked |
| `Optional` | `User?`, `Option<User>` | Inner type tracked |
| `Union` | `string \| number` | All members tracked |
| `Intersection` | `A & B`, `A + B` | All members tracked |
| `Tuple` | `[A, B]`, `(A, B)` | All members tracked |
| `Reference` | `&T`, `const T&` | Inner type tracked |
| `Map` | `Map<string, User>` | Key + value tracked |
| `Pointer` / `Slice` | `*const T`, `&[T]` | Inner type tracked |
| `StringLiteral` | `'active'`, `Literal["active"]` | Target-derived imports tracked after lowering |
| `IntegerLiteral` | `200`, `Literal[200]` | Target-derived imports tracked after lowering |
| `Raw` | any string | No |

Every variant that contains other types remains structured until the selected
adapter lowers the complete root. The lowering result retains importable leaf
references in its `CodeBlock`, so ordinary nested imports and target-derived
imports are collected together before alias resolution.

Declarations store generic bindings in one private ordered list and expose
one borrowed `GenericParamView` sequence. Domains and kinds remain structural
through validation, constraint merging, and lowering. Application and callable
expressions do not introduce inference, pack evaluation, or a shared target
grammar. Each language preserves the concrete request or returns
`SigilStitchError`.

#### Type-Name Lowering

`TypeName` variants are semantic: `Array(T)` means an array type and
`StringLiteral(value)` means one decoded string singleton, and
`IntegerLiteral(decimal)` means one exact mathematical integer singleton. Integer
payloads are canonical decimal text validated before lowering; the selected
target preserves the value exactly or rejects it. These variants do not select
a shared prefix, delimiter, precedence, or fallback. `RendererLang` owns one
fallible `lower_type_name(&TypeName) -> Result<CodeBlock, _>` method.

The crate validates the semantic value before the call and validates the
returned block afterward. Successful blocks are non-empty, contain only type
expression structure, and leave no unresolved compound `TypeName`. Unsupported
forms fail before import collection instead of inheriting TypeScript-like
defaults or widening to a primitive. See [TypeName Validation and
Lowering](type_name_lowering.md) for the complete contract.

## Structured Source Container: CodeBlock

A `CodeBlock` stores `nodes: Vec<CodeNode>` — a tree of self-contained nodes (`Literal`, `TypeRef`, `FloatValue`, `NameRef`, `StringLit`, `Comment`, `Nested`, `Sequence`, and `Layout`, etc.). Format strings are parsed at build time and immediately converted to `CodeNode` nodes. Each node is self-contained: `TypeRef(TypeName)` carries its type reference directly, `FloatValue` carries its exact format and bits, and control-flow nodes carry a language-neutral `BlockIntent` (`BlockOpenIntent`, `BlockCloseIntent`, `BranchCloseIntent`) with no per-language rendering policy. `CodeNode::Layout(LayoutBlock)` is the declarative structured carrier for target-owned layout recipes (`Group`, `Choice`, `LineSuffix`, `LineSuffixBoundary`, `TabColumn`, and `TabRow`): it keeps flat/broken prefixes and suffixes, edge/item break and group-binding policies, conditional trailing separators, ordered multi-candidate choices, deferred line-end suffixes, and grammar-neutral tabular column alignment without synthetic edge nodes or a target AST. Grammar-neutral capsule builders live in `src/lang/layout.rs`, while target-specific delimiter and wrapping rules stay in per-language modules.

Python's private layout planner lowers delimiter roles, comprehension clauses,
precedence-sensitive control headers, and declaration spacing into this carrier.
The shared renderer interprets only the grammar-neutral recipe. Target-local
comment width behavior enters through `RendererLang::comment_layout()`; the
renderer never identifies Python pragmas by file extension or comment text.
`TrailingCommaPolicy` and parser-owned separator intent likewise carry facts
into the renderer without rescanning runtime strings or opaque literal text.
Python structured output is checked as a fixed point at the selected width by
the pinned Ruff oracle (`just ruff-python`). Opaque `$L`, raw content, and
runtime source remain caller/provider-owned escape hatches: sigil-stitch does not
reparse them or claim to repair their Ruff compatibility. Structured content
that sigil-stitch itself lowers remains inside the fixed-point contract.
`CodeLang` also owns the file-level separator and trailing-blank-line policy so
Python can match Ruff without changing other language defaults.

JavaScript's private layout planner (`src/lang/javascript_layout.rs`) lowers
parameter lists (with `...rest` trailing-comma suppression), class-field and
static-enum initializers, setter parameters, single-line empty class bodies,
and width-aware named imports (`render_imports_with_width` and
`import_only_file_suffix() == ""`) into the same `LayoutBlock` carrier and
`CodeLang` hooks while honoring `semicolons`, quote style, and `indent`.
JavaScript structured declarations, imports, quoted groups, and inline comments
are checked as a fixed point at the selected width by the pinned Oxfmt oracle
(`just oxfmt-javascript`). Opaque `$L`, raw bodies, and runtime source remain
caller-owned escape hatches.

TypeScript's private layout planner (`src/lang/typescript_layout.rs`) lowers
structured type expressions, declaration headers, type parameter lists,
parameter lists, structural objects, union and intersection alignment, and
width-aware named imports into the same `LayoutBlock` carrier and `CodeLang`
hooks. TypeScript respects `uses_semicolons`, quote style, and `indent` across
declarations, structural objects, and wrapped imports, enforces TypeScript's
trailing-comma constraints (forbidding trailing commas on type arguments and
rest parameters), and overrides `import_only_file_suffix()` so import-only
modules end with one final newline. TypeScript structured declarations, types,
and imports are checked as a fixed point at the selected width by the pinned
Oxfmt oracle (`just oxfmt-typescript`). Compound union members (such as
multiline structural objects inside a union) align precisely with `| ` under
the default 2-space indent via one conditional indent step; exact non-2-space
(4-space or tab) column alignment for compound union members is not guaranteed
without a dedicated column-align primitive. Opaque `$L`, raw bodies, and
runtime source remain caller-owned escape hatches.

Rust's private layout planner (`src/lang/rust_layout.rs`) lowers structured
type expressions (`Option<T>`, `Vec<T>`, `HashMap<K, V>`, tuples, function
pointers, and `impl`/`dyn` trait bounds), function signatures, `struct`/`enum`/
`trait`/`impl`/newtype/type-alias headers, `ClosedSum` declarations, fields,
variants, `where` clauses, and width-aware `use` imports into the same
`LayoutBlock` carrier and `CodeLang` hooks. Rust follows Rust 2024 `rustfmt`
policies—including four-tier `=`/`:` RHS wrapping via `AllLinesFlat`, sibling
generic-to-parameter and `impl`-header break cascading via
`CascadeBreakToTail`, single-element tuple trailing commas, `self` < `super` <
`crate` version-sorted `Mixed` import packing, and empty-body formatting—and is
verified as a fixed point at the selected width by the Edition 2024 `rustfmt`
oracle (`just rustfmt-rust`). Opaque `$L`, raw bodies, and runtime source
remain caller-owned escape hatches.

Go's private layout planner (`src/lang/go_layout.rs`) lowers structured type
expressions (keeping single-argument `[T]` attached while wrapping multi-argument
`[K, V]` and `func(...) (...)` callables), declaration type parameters (preserving
the required trailing comma on single pointer constraints such as
`type Box[T *int,] struct{}` and multiline multi-bound `interface { ... }`
constraints), function/method/interface signatures, empty bodies, and struct
fields with aligned types and tags into the same `LayoutBlock` carrier and
grammar-neutral tabular alignment recipes (`TabRow`, `TabColumn`, and alignable
`LineSuffix`). Structured Go declarations, types, imports,
composite literals, `const`/`var`/`type` paren blocks, and inline comments are
verified as a fixed point across widths by the `gofmt` oracle (`just gofmt-go`).
Opaque `$L`, raw bodies, and runtime source remain caller-owned escape hatches.

C's private layout planner (`src/lang/c_layout.rs`) lowers structured function
parameter lists (with coupled ` {` / `;` tails and suffix wrapping for
trailing `__attribute__((...))` annotations), empty function bodies (`{\n}\n`),
function-pointer `typedef` parameter lists (preserving `(void)` prototypes when
empty), ASCII-sorted local `#include` headers, and import-only file endings
(`import_only_file_suffix() == ""`) into the same `LayoutBlock` carrier and
`CodeLang` hooks. Structured C declarations, typedefs, imports, quoted calls,
parameters, braced initializers, control flow, preprocessor lines, and aligned
inline comments are verified as a fixed point across widths and 4-space,
2-space, and tab indentation by the pinned `clang-format 23.1.8` oracle
(`just clang-format-c`). Opaque `$L`, raw bodies, and runtime source remain
caller-owned escape hatches.

C++'s private layout planner (`src/lang/cpp_layout.rs`) lowers structured
`template <...>` headers (consistently spaced across types and functions),
template argument lists (preserving empty `<>` and leaf single arguments inline,
using ordered choices for compound single arguments such as
`std::vector<Pair<K, V>>`, and wrapping multi-argument `<K, V>` and
`std::function<Ret(Params...)>` callables without trailing commas), four-tier
`using Alias = Target;` right-hand sides, class inheritance lists
(`BreakInheritanceList: AfterColon`), function/constructor/destructor parameter
lists, cascading constructor initializer lists
(`BreakConstructorInitializers: AfterColon`,
`PackConstructorInitializers: CurrentLine`), empty bodies (`{\n}`), and
printed-path-sorted `#include` blocks into the shared `LayoutBlock` carrier.
Structured C++ declarations, types, imports, quoted calls, braced initializers,
control-flow chains, and aligned inline comments are verified as a fixed point
across 4-space, 2-space, and tab indentation and widths 40, 60, 80, and 100 by
the pinned `clang-format 23.1.8` oracle (`just clang-format-cpp`). Opaque `$L`,
raw bodies, and runtime source remain caller-owned escape hatches.

Java's private layout planner (`src/lang/java_layout.rs`) lowers structured type
expressions (`List<T>`, `Map<K, V>`, `Optional<T>`, generic applications, and
wildcards), declaration headers (`class`, `interface`, `enum`, generic type
parameters with `&` bounds, `extends`, and `implements`), method and constructor
signatures (`<T>` generics, return type + name continuations, three-tier
parameters, `throws` clauses, and empty `{}` bodies), fields (`Type name` and
attached `= init` cascades), enum variant arguments, sealed `ClosedSum` unit and
record cases, and import-only file endings into the same `LayoutBlock` carrier.
Java follows `google-java-format 2.0.0` rules—including three-tier delimited
lists (`Flat` -> `AllLinesFlat` at `+2x` -> `Fallback` at `+2x` with zero
trailing commas and closing delimiters attached to the last item), two-tier
annotation argument lists, `+1x` array initializers, and automatic scaling
between AOSP 4-space (`Java::new()`) and Google 2-space
(`Java::new().with_indent("  ")`) styles—and is verified as a fixed point across
widths 60, 80, and 100 in both styles by the pinned `google-java-format 2.0.0`
oracle (`just google-java-format-java`). Opaque `$L`, raw bodies, and runtime
source remain caller-owned escape hatches.

Lua's private layout planner (`src/lang/lua_layout.rs`) lowers `FunSpec`
parameter lists (`delimited_coupled("(", ")")` with `TrailingCommaPolicy::Never`
and width-ignored `--` comment suffixes), single-table hugging calls
(`lang::lua::__sigil_hugging_call`, keeping `({` hugged and expanding the inner
table with zero call trailing commas), width-aware `require("module")` imports
(without trailing semicolons), and import-only file endings into the same
`LayoutBlock` carrier. Lua follows
`stylua 2.7.0` rules—including zero trailing commas in calls and parameter
lists, `{ ... }` flat / `IfBroken` trailing-comma table constructors,
four-tier attached `= rhs` wrapping, `repeat ... until` control-flow blocks,
and deferred inline `$comment(...)` suffixes—and is verified as a fixed point
across widths 40, 60, 80, and 100 in 2-space, 4-space, and tab indentation by
the pinned `stylua 2.7.0` oracle (`just stylua-lua`). Opaque `$L`, raw bodies,
and runtime source remain caller-owned escape hatches.

Swift's private layout planner (`src/lang/swift_layout.rs`) lowers structured
type expressions (generic applications, `&` protocol compositions, `some`/`any`
existentials, `[T]` arrays, `[K: V]` dictionaries, tuples, parenthesized
optional compositions/callables, and `(A, B) -> R` callables), declaration
headers (`class`, `struct`, `protocol`, `enum`, generic `<T: A & B>` parameters,
heritage `: Super, Proto1, Proto2` moving `{` onto its own line when heritage
wraps, single-line and multiline `where` clauses, and single-line `{}` empty
bodies), function/method/`init`/`init?`/`init!` signatures (`async` before
`throws`/suffixes, coupled `(...)` parameters with zero trailing commas,
hanging-continuation return compositions, and empty `{}` bodies), stored and
computed properties (`: Type` + `= init` indent cascades and `{` placement on
wrapped computed property types), enum variant and `ClosedSum` positional/record
payloads, and single-newline import-only file endings into the same
`LayoutBlock` carrier. Swift follows `swift format 6.4.4` rules across both
4-space (`Swift::new()`) and 2-space (`Swift::new().with_indent("  ")`)
indentation—with `multiElementCollectionTrailingCommas: true`,
`indentSwitchCaseLabels: false`, `spacesBeforeEndOfLineComments: 2`, and
`spacesAroundRangeFormationOperators: false` enabled—and is verified as a fixed
point by the pinned Swift 6.4 oracle (`just swift-format-swift`) across widths
40, 60, 80, and 100 for spec-lowered declarations, types, closed sums, and
imports, and across widths 60, 80, and 100 for `sigil_quote!` statements,
closures, and control flow. Opaque `$L`, raw bodies, and runtime source remain
caller-owned escape hatches.

Kotlin's private layout planner (`src/lang/kotlin_layout.rs`) lowers structured
type expressions (`Array<T>`, `List<T>`, `Map<K, V>`, generic applications,
wildcards, and callable `(A, B) -> Ret` types), declaration headers (`class`,
`data class`, `interface`, `enum class`, generic type parameters, primary
constructor parameters with `@field:...` storage annotations, three-tier
supertype lists, `where` clauses, and empty `{}` bodies), `typealias` and
`value class` declarations, function/method/constructor signatures (including
secondary constructor delegation and empty `{}` bodies), properties and fields
(`: Type = init` cascades and inline-capable annotations), enum variant
arguments (with trailing commas when no non-variant members follow), sealed
`ClosedSum` declarations, and single-block alphabetically sorted imports into
the same `LayoutBlock` carrier. Kotlin follows `ktfmt 0.65.1` rules—including
`+1x` continuation indents, `IfBroken` trailing commas on `(...)`/`<...>` lists,
zero trailing commas with attached `]` on `[...]` subscripts, and automatic
scaling between Kotlinlang 4-space (`Kotlin::new()`) and Google 2-space
(`Kotlin::new().with_indent("  ")`) styles—and is verified as a fixed point by
the pinned `ktfmt 0.65.1` oracle (`just ktfmt-kotlin`) across widths 45, 60, 80,
and 100 for structured builder/import suites and widths 60, 80, and 100 for
`sigil_quote!(Kotlin { ... })` statements and control flow in both styles.
`Kotlin::render_doc_comment` intentionally preserves multi-line KDoc
(`/**\n * ...\n */`, matching `Java::render_doc_comment`) because
`CodeLang::render_doc_comment` is width-agnostic; deeply nested generic return
types inside callable types at narrow widths, dot-chain wrapping, inline lambda
body reformatting, opaque `$L`, raw bodies, and runtime source remain
caller-owned escape hatches.

Scala's private layout planner (`src/lang/scala_layout.rs`) lowers structured
type expressions (`Array[T]`, `IArray[T]`, `Map[K, V]`, `Option[T]`, `Tuple1[T]`,
generic applications, `+2x` tuple and callable `(A, B) => Ret` types, `+1x`
greedy line-packed `A | B` union and `A & B` intersection types, and Scala 3
wildcards `?`, `? <: T`, `? >: T`), declaration headers (`class`, `case class`,
`trait`, `enum`, `+2x` generic type parameters with `[T: Ordering]` context
bounds and `F[_]` higher-kinded parameters, `+2x` primary constructor
parameters with attached `= default`, `+2x` `extends Base` / `with Trait`
clauses staying attached to broken `)`/`]` delimiters, and empty `{}` bodies),
`type` aliases and newtypes, function/method/auxiliary-constructor signatures
(including empty `= {}` bodies and `+2x` `: ReturnType` wrapping on
zero-parameter `def`s), fields and accessor properties (4-tier field `: Type`
with trailing-underscore `name_ : Type` separation and 4-tier attached `= rhs`),
structured `@Name(...)` annotations (`+1x`), enum variants, `ClosedSum`
declarations, and 3-group blank-line-separated imports (`scala.*` / `java.*` /
third-party, single-newline EOF on import-only files) into the same
`LayoutBlock` carrier. Scala follows `scalafmt 3.11.5` rules (`runner.dialect =
scala3`, `indent.main = indent.callSite = n`, `indent.defnSite =
indent.extendSite = 2 * n`) and is verified as a fixed point by the pinned
`scalafmt 3.11.5` oracle (`just scalafmt-scala`) across widths 45, 60, 80, and
100 for structured builder/import suites and widths 60, 80, and 100 for
`sigil_quote!(Scala { ... })` statements, operators, control flow, and comments
in both 2-space default (`Scala::new()`) and 4-space
(`Scala::new().with_indent("    ")`) styles. `Scala::render_doc_comment`
intentionally preserves multi-line Scaladoc (`/**\n * ...\n */`, verified with
`docstrings.style = keep` and `docstrings.forceBlankLineBefore = false` because
`CodeLang::render_doc_comment` is width-agnostic); top-level infix `|`/`&`
types on `val`/`var` fields with initializers when even `+2x` overflows,
dot-chain wrapping, opaque `$L`, raw bodies, and runtime source remain
caller-owned escape hatches.

C#'s private layout planner (`src/lang/csharp_layout.rs`) lowers structured
type expressions (`List<T>`, `IReadOnlyList<T>`, generic applications, and
tuples), declaration headers (`class`, `struct`, `interface`, `enum`, coupled
type parameters, `+1x`/`+2x` base lists, `+1x`/`+2x` `where` constraint clauses
respecting `lang.indent_unit()`, Allman `\n{` braces, and collapsed `{ }` empty
bodies), method and constructor signatures (with coupled parameters, inline
defaults, `where` clauses, and collapsed `{ }` empty bodies), field initializers
(with 4-tier `= rhs` attachment and bare `[...]` collection alignment), and enum
variants (with trailing commas and blank-line separation before annotated or
documented entries) into the same `LayoutBlock` carrier, while
`CSharp::render_imports` formats contiguous `System`-first `using` directives
(with `import_only_file_suffix() == ""` and `trim_trailing_blank_lines() == true`). C# follows `CSharpier 1.4.3` rules across
both 4-space (`CSharp::new()`) and 2-space (`CSharp::new().with_indent("  ")`)
indentation—including Allman braces (`render_block_open() -> "\n{"`,
`render_branch_transition() -> "}\n"`), `do ... while` closing braces,
`switch` statement `+1x` `case:` / `+2x` body indentation, Allman
object/collection/array/`with`/anonymous initializers, single-collection hugging
calls, 4-tier `= rhs` / 3-tier `=> rhs` attachment, `+1x` constructor
`: base(...)`/`: this(...)` delegation, and `catch (...) when (...)`
continuations—and is verified as a fixed point across widths 45, 60, 80, and
100 in both styles by the pinned `CSharpier 1.4.3` oracle
(`just csharpier-csharp`). Opaque `$L`, raw bodies, and runtime source remain
caller-owned escape hatches.

Dart's private layout planner (`src/lang/dart_layout.rs`) lowers structured
type expressions (`List<T>`, `Map<K, V>`, generic applications, `T?`, `()` /
`(T,)` / `(A, B)` records, and `Ret Function(A, B)` callables), declaration
headers (`class`, `abstract class`, generic type parameters with width-aware
`extends Bound` wrapping, `+2x` `extends` / `+2x`/`+4x` `implements` clauses
with broken-clause cascading, and empty `{}` bodies), `typedef` declarations
(block-like `Callable`/`Tuple` vs standard `=` wrapping), function, method, and
constructor signatures (`+0x` return-type-to-name breaks, constructor `: super(...)` /
`: this(...)` delegation after the parameter list with `+1x` break and
`+3x`/`+2x` wrapped argument alignment, `async`, and empty `{}` bodies), fields
with attached `= init` wrapping, single-line and multiline enums (with trailing
commas or `;` before extra members), sealed `ClosedSum` declarations, and
three-group sorted imports (`dart:`, `package:`, relative) with no trailing
blank line on import-only files into the same `LayoutBlock` carrier. Dart
follows `dart format` (Dart SDK `3.14.5`, `dart_style 3.1.14` tall style)
rules—including zero trailing commas on `<...>` generics, `IfBroken` trailing
commas on `(...)`/`[...]`/`{...}` lists, `+2x` continuation indents on
`extends`/`implements`/`= rhs`/`=> rhs`, `+1x` single and multi cascades, and
mixed positional + named/optional parameter lists—and is verified as a fixed
point by the pinned Dart SDK `3.14.5` oracle (`just dart-format-dart`) across
widths 40, 60, 80, and 100 for structured builder/import suites and widths 60,
80, and 100 for `sigil_quote!(Dart { ... })` statements and control flow.
Mixed positional + named/optional parameter lists in `sigil_quote!` assume
Dart's canonical 2-space indentation (`Dart::new()`); opaque `$L`, raw bodies,
dot-chain wrapping, and runtime source remain caller-owned escape hatches.

Ruby's private layout planner (`src/lang/ruby_layout.rs`) lowers `FunSpec`
parameter lists (omitting empty `()` on zero-parameter methods and wrapping
non-empty parameters coupled with `TrailingCommaPolicy::Never` and width-ignored
`#` comment suffixes), while `Ruby::render_imports` emits double-quoted
`require "module"` statements (with `import_only_file_suffix() == ""` and
`trim_trailing_blank_lines() == true`), `Ruby::render_doc_comment` attaches
`#` comments directly above `class`/`module`/`def`/constant declarations with
no blank separator line, default (`Visibility::Inherited`) member methods omit
redundant `public` directives, and enum constants compose structured
discriminants inline so compound hash/array/call discriminants wrap at the
target width. Ruby follows `rubyfmt 0.14.1` rules—including zero trailing
commas across parameters, calls, arrays, subscripts, and hashes, tight `{k: v}`
hashes vs space-padded `{ |x| ... }` / `{ }` inline blocks, un-hugged
single-collection calls, attached `=` assignments without post-`=` line breaks,
`case`/`when`/`in`/`else` dedenting, and `begin`/`def`/`class`/`module`/`do` +
`rescue`/`else`/`ensure` chains—and is verified as a byte-exact fixed point at
120 columns (2-space indentation) by the pinned `rubyfmt 0.14.1` oracle
(`just rubyfmt-ruby`), with non-ignored layout tests exercising the same rules
across 40, 60, 80, and 120 columns. Opaque `$L`, raw bodies, and runtime source
remain caller-owned escape hatches.

Bash and Zsh share a private layout planner (`src/lang/shell_layout.rs`) that
lowers `FunSpec` declarations (with `#` doc comments and alignable deferred `#`
comment suffixes), `source` imports (with single-newline import-only files and
trimmed trailing blank lines), shell block delimiters (`if`/`elif`/`else`/`fi`,
`for`/`while`/`until`/`select`/`do`/`done`, `case`/`in`/`esac`, and POSIX/keyword
functions stripping trailing `%L` comment placeholders before `; then`, `; do`,
or ` {`), space-separated array literals (`lang::bash::__sigil_array` with zero
commas), and width-aware `|`/`|&`/`&&`/`||` command chains
(`lang::bash::__sigil_command_chain` via `CoupledEdgeShape::HangingContinuation`)
into the same `LayoutBlock` carrier while preserving target-specific reserved
word tables, default extensions, Zsh `%` string escaping, and `TypeName`
lowering tags. Both dialects are verified as fixed points across 4-space
(`-i 4`), 2-space (`-i 2`), and tab (`-i 0`) indentation and widths 40, 60, 80,
and 100 by the pinned `shfmt v3.15.0` oracle (`just shfmt-shell`, `-ln bash`
and `-ln zsh`). Opaque `$L`, raw bodies, and runtime source remain caller-owned
escape hatches.

PHP's private layout planner (`src/lang/php_layout.rs`) lowers structured
declaration headers (`class`, `abstract class`, `interface`, `trait`, `enum`,
and `Newtype` with independent `+1x` `extends` and `implements` clauses, Allman
`\n{` opening braces on non-empty declarations, collapsed ` {}` empty bodies,
and forced multiline promoted-property `Newtype` constructors), function,
method, and constructor signatures (PER-CS 2.0 `abstract` before visibility,
coupled `(...)` parameter lists with `IfBroken` trailing commas, single-line
Allman `\n{` versus broken-parameter K&R ` {` braces, and collapsed ` {}`
empty bodies), compact PHP 8.2 union (`A|B`), intersection (`A&B`), DNF
(`(A&B)|null`), and nullable (`?T`) type expressions, structured `#[Attr(...)]`
attributes, fields with width-aware `= init` attachment, properties lowering
separate getter and setter methods with a separating blank line, enums, and
case-insensitively sorted `use` imports (`0-9` < `\` < `_` < `a-z`,
deduplicated by `(fqn, alias)` with no trailing blank line on import-only
files) into the same `LayoutBlock` carrier. PHP keeps `Php::render_block_open`
K&R (`" {"`) for control flow, closures, `match`, and anonymous classes while
lowering quoted Allman declarations through `Statement::BraceBlock`, and is
verified as a fixed point across widths 45, 60, 80, and 100 in both 4-space
(`Php::new()`) and 2-space (`Php::new().with_indent("  ")`) styles by the
pinned `mago 1.74.1` oracle (`just mago-php`). Opaque `$L`, raw bodies, and
runtime source remain caller-owned escape hatches.

OCaml's private layout planner (`src/lang/ocaml_layout.rs`) lowers structured
record types (`{ a : int; b : string }` flat vs `{\n  a : int;\n  b : string;\n}`
broken with `{` kept on the `type ... =` line and trailing `;` before field
OCamldoc), variant and `ClosedSum` declarations (compact flat vs leading `| `
on every constructor including the first, width-aware inline record payloads,
post-constructor OCamldoc, and empty closed sums `type t = |`), coupled
`('a, 'b)` type parameter lists with zero trailing commas, 3-tier attached
`= rhs` type aliases and `let ... = rhs [in]` bindings, `val name : a -> b`
interface signatures, `Constructor { ... }` record applications, structured
type expressions (`a * b` tuples with nested tuple/callable parenthesization,
`a -> b -> c` callables, single-argument postfix applications including
`unit option`, and coupled multi-argument `(a, b) constr` / `(k, v) Hashtbl.t`
applications), greedy `+2x` curried function signatures (`break-fun-decl=wrap`,
`break-colon=after`, untyped parameters without redundant parentheses, and
cascaded body breaks), fit-or-vertical lists (`[ ... ]`) and arrays
(`[| ... |]`, tight empty `[||]`), record literals/updates (`{ ... }`),
padded-broken tuples (`( a,\n  b )`), `|>` pipe chains, floating `[@@@...]`
attributes, and `open` imports (with single-newline import-only files and
trimmed trailing blank lines) into the same `LayoutBlock` carrier while
`OCaml::try_rewrite_nodes` strips redundant newlines after empty `if`/`match`/
`try` block closes. OCaml follows `ocamlformat 0.30.0` (`--profile=default`)
rules and is verified as a fixed point across widths 45, 60, 80, and 100 for
both `.ml` (`--impl`) and `.mli` (`--intf`) outputs by the pinned
`ocamlformat 0.30.0` oracle (`just ocamlformat-ocaml`). Opaque `$L`, raw
bodies, and runtime source remain caller-owned escape hatches.

The builder (`CodeBlockBuilder`) validates argument counts and indent balance
before producing a reusable block. Prefer the builder to unchecked mutation
through `CodeBlock::nodes_mut()`.

`CodeBlock` owns the private source-tree rewrite operation: clone the source,
call the fallible adapter hook once, abort immediately if the hook returns an
error, and otherwise validate the complete rewritten copy. The language rewrite
module owns recursive traversal (`try_walk_nodes_mut()` and `walk_nodes_mut()`);
adapters own target-local corrections. Validation waits until the complete hook
succeeds because indent scopes can span nested blocks, layout capsules, and
sequences, and hook failures must not be masked by partial-mutation validation
errors. Source preparation leaves the caller's original block unchanged on
success and failure.

## Declaration Specs

`src/spec/` contains builders for target-independent declaration intent.
`TypeSpec`, `FunSpec`, `FieldSpec`, and related types record what the caller
wants to declare. They are a semantic superset: target capability validation
may reject intent that one language cannot represent.

Specs enforce intrinsic coherence, select declaration context, and delegate
target representability and lowering. They do not own keyword spelling, token
order, separators, type-parameter placement, or other target grammar. The
language adapter returns `CodeBlock`, never a type-bearing raw string, so
semantic `TypeName` references survive import collection and alias resolution.

An enum is lowered as one owner-aware variant sequence. `VariantIntent`
contains the owner name and kind, all variants in declaration order, whether
non-variant members exist, the accepted arity ranges of structured
constructors, and whether opaque members may provide target-specific
constructor syntax. The type lowerer chooses where the sequence appears. A
language profile distinguishes discriminants, enum-entry constructor
arguments, positional payloads, record payloads, and attributes.
The adapter derives positions, separators and section termination from the
complete sequence, not from caller-supplied flags.

A closed sum is a sibling declaration family to `TypeSpec`; it reuses the
unit, positional-payload, and record-payload *shapes* without reusing ordinary
enum storage or lowering. `ClosedSumCapabilityProfile` opts a target into
validation and lowering. Closed-sum case validation is separate from ordinary
enum-entry profiles: accepting a record case for a Java sealed hierarchy must
not make record payloads valid on an ordinary Java enum.

The case sequence may be empty. That declaration is the empty sum, a named
uninhabited type. It is not unit or `void`. A Never reference or bottom type
may also have no values, but it belongs to type-expression and subtype
semantics rather than declaring this caller-named case set. The shared model
therefore does not identify the two. A target may reuse a canonical empty type
only when doing so exactly preserves the requested declaration, including its
name and valid use positions; otherwise it rejects the empty shape even when
it supports non-empty closed sums.

For non-empty sums, `Case(T)` means a generated named case carrying `T`; it
does not enroll an existing `T` declaration as a nominal subtype. Java may
therefore lower cases inside one public sealed root, while Kotlin may use a
private-constructor sealed root with nested cases to close the hierarchy within
the generated module. Those choices remain language-local and do not justify
a shared nested-declaration model. Wire discriminators, serialization tags,
and identifier derivation remain caller or annotation concerns.

Fields are lowered as one `FieldSequenceIntent`. Its `FieldContext`
distinguishes direct emission, ordinary type members, ordinary variant record
payloads, and closed-sum case record payloads without carrying punctuation or
a new placement policy. Keeping the two payload contexts separate prevents a
sealed-hierarchy representation from widening ordinary enum behavior.
Field capability profiles declare which semantic facts each context supports
or requires.
Intrinsic checks run even when the owning type or payload form is unsupported,
so malformed serialized fields still participate in aggregate validation.
Adapter-local collection then validates identifiers, emitted-name collisions,
modifier combinations, annotations, tags, and other target rules. Only the
crate can construct `ValidatedFields`, and only after the complete sequence has
passed every phase.

`FieldCapability::OptionalPresence` means that the containing value may omit a
field. `TypeName::Optional(T)` means that a present field can carry an option or
null value. Keeping those semantics separate prevents an adapter from silently
turning absence into nullability. Built-in adapters accept optional presence
only where the target representation preserves it.

A computed property is lowered as one `PropertyIntent`. Its `PropertyContext`
distinguishes direct emission from a member owned by a complete type
declaration. Property profiles declare support and requirements for explicit
types, read access, write access, attributes, and static behavior. Intrinsic
validation requires at least one accessor and rejects empty bodies, empty
setter names, and unrelated deserialized modifiers. Adapter-local validation
owns identifier, visibility, accessor-combination, and other target rules.
Only the crate can construct `ValidatedProperty`, and only after every phase
succeeds.

Owner-wide validation is a separate concern from property lowering.
`TypeMembersIntent` exposes one type's name and kind plus its semantic fields,
properties, and explicit methods after the per-family checks have run. The
crate rejects exact duplicate property names; an adapter uses
`collect_type_members_validation_errors()` for relationships created by its
own lowering. PHP checks the case-insensitive method namespace that contains
derived property accessors and explicit methods. TypeScript, Kotlin, Swift,
and Scala reject field/property names that their lowering maps into the same
target-local namespace; TypeScript private names and the TypeScript and Swift
static namespaces remain distinct. TypeScript, Swift, and Scala also reject
corresponding explicit-method collisions within the same namespace. These
rules remain language-local because the namespaces and derived names differ.
This intent contains no placement or syntax data, has no validated wrapper,
and never enters the materialization pipeline.

The intended declaration path is:

```text
TypeSpec / FunSpec
        |
        +-- intrinsic validation
        +-- language capability validation
        |
        v
CodeLang complete declaration lowering
        |
        v
CodeBlock with TypeRef nodes
        |
        v
source rewrite -> validate rewritten tree -> lower FloatValues and TypeRefs
        |
        v
collect imports -> resolve aliases -> final CodeRenderer -> source text
```

Raw bodies, annotations, suffixes, and file fragments are explicit escape
hatches. They may contain target-specific syntax, but remain opaque to generic
specs and shared lowerers; their existence does not move ownership of the
surrounding declaration grammar into the spec. Python's validation of
`is_static` with a `staticmethod` or `classmethod` decorator belongs to the
Python adapter alone.

## File Rendering Pipeline

`FileSpec::render(width)` owns one ordered preparation and rendering pipeline.
It does not emit an import header or body text until declaration lowering,
source rewrite, floating-value/type-name lowering, lowered-block validation,
and import resolution have all succeeded.

Declaration validation checks every `TypeSpec` against the type, function,
field, property, and enum-variant profiles returned by
`CodeLang::capabilities()`. Public `FileSpec::validate()` exposes the stored
intent checks; render preparation runs the same single-pass declaration checks
and retains the resulting validated views for lowering without validating
stored declarations a second time. `ProjectSpec::render()` validates every file
in project order into validated views before lowering any file.
After those per-family checks, one owner-wide type-members pass rejects
intrinsic duplicate property names and lets the adapter report target-derived
cross-member collisions.
Function validation distinguishes free functions, receiver methods, concrete
members, and interface members, then selects an ordinary-function, constructor,
or destructor profile within that context. Profiles declare supported and
required semantic capabilities, body policy, and forbidden capability pairs.
This rejects missing return or parameter types, unsupported annotations,
invalid body placement, malformed rest-parameter lists, and incompatible
modifiers before plausible wrong code can render. `CodeLang::capabilities()`
defaults to `LanguageCapabilities::permissive()`; built-ins declare strict profiles.

When a strict member profile requires a return type but its constructor
profile does not, direct `FunSpec` emission permits the ambiguous
constructor-shaped member convention because it has no declaring-type owner.
`TypeSpec` has the owner context and validates constructor identities exactly:
fixed names such as `constructor` and `init`, owner-derived Java/C#/C++ names,
and Dart named constructors are classified before capability validation. New
direct-emission code should use `is_constructor()` explicitly when the name
does not identify the form on its own.

Constructor classification remains language-specific after modifiers and
return types are known. A static owner-named member may be an ordinary method
in one language and a static constructor in another; Java also permits a
same-named ordinary method when an explicit return type disambiguates it.
Modifier-aware hooks refine the selected profile's body policy, parameter
limit, visibility, default-parameter ordering, and type-constraint
representability without weakening the declared capability matrix.
Constraint validation is syntax-independent by default. Adapters whose local
lowering attaches constraint subjects to declared type parameters opt into the
shared structural check explicitly; Rust retains its broader where-subject
model.

Type kinds select their member validation context through the language. Most
interfaces and traits use contract-member profiles, while module- or
trait-backed concrete constructs such as Ruby modules and PHP traits retain
concrete member rules. The same language policy decides which type kinds may
carry an explicit abstract modifier.

For languages where `is_abstract` represents an abstract method, a concrete
type containing such a method must itself be marked abstract. C++ remains the
exception because a pure virtual member makes the class abstract structurally.

### Validate and Lower Declarations

Declaration specs are validated and converted to `CodeBlock`s:
- `FileMember::Type(TypeSpec)` calls `type_spec.emit(&lang)` -> `Vec<CodeBlock>`
- `FileSpecBuilder::add_closed_sum(ClosedSumSpec)` stores a first-class closed-sum member and calls `closed_sum_spec.emit(&lang)` -> `Vec<CodeBlock>`
- `FileMember::Fun(FunSpec)` calls `fun_spec.emit(&lang, ctx)` -> `CodeBlock`
- `FileMember::Code(CodeBlock)` is cloned into an owned source block
- `FileMember::RawContent(String)` remains opaque
- `FileMember::RawContentWithImports` retains opaque text plus separate type
  metadata

The type, function, field, property and variant paths apply crate-owned
semantic validation, call the corresponding `CodeLang::validate_*()` method
for additional target-local checks, construct a
`ValidatedType`, `ValidatedFunction`, `ValidatedFields`,
`ValidatedProperty`, or `ValidatedVariants`, and then call the matching
`CodeLang::lower_*()` method. `ValidatedType` contains the validated child
wrappers produced against that same adapter and deliberately does not
dereference to unvalidated `TypeIntent`. Each default declaration lowerer
returns an error, even with permissive profiles. For example, a function
without a `lower_function()` implementation fails with `MissingFunctionLowerer`.

`TypeMembersIntent` is validation evidence only. Its pass runs after the
per-family checks and creates neither a validated wrapper nor a `CodeBlock`.

Language lowering composes structured child blocks and preserves every
`TypeName` as a `TypeRef`. Construction errors propagate from this pass; they
are never converted to empty output, and complete type lowering rejects empty
vectors or blocks. After materialization, everything is either a `CodeBlock`
or explicitly raw content.

### Rewrite and Lower Source Blocks

The shared preparer in `src/source_preparation.rs` serves file and standalone
rendering. It calls `RendererLang::try_rewrite_nodes()` exactly once for every
owned source block: the header, each direct caller block, and each block
returned by a declaration lowerer. The default leaves the tree unchanged.
An adapter may recurse through `Nested`, `Layout`, and `Sequence` with
`lang::rewrite::try_walk_nodes_mut()` (or
`walk_nodes_mut()`); the core does not call the hook again for those children.
If the hook returns `Err(...)`, preparation stops immediately before
post-rewrite structural validation, lowering, import collection, and rendering,
leaving the caller's original `CodeBlock` untouched. On `Ok(())`, the complete
rewritten tree is checked for structural errors.

Rewrite sees semantic, unaliased `TypeRef` and deferred `FloatValue` nodes. It
is a target source correction seam, not declaration grammar, value construction,
or type grammar. The hook can change those nodes, so the next step always
observes the rewritten result.

The preparer then walks every rewritten source tree. Floating-value nodes become
validated target expression blocks; their newly introduced type references are
prepared recursively. The core lowers each `CodeNode::TypeRef` through the
selected adapter. Intrinsic type-name validation
runs before `RendererLang::lower_type_name()`; the returned non-empty block is
validated afterward and replaces the original node. The validator recurses
through adapter-produced blocks and permits only terminal, import-aware type
references. Unresolved compound types, empty output, or statement and
control-flow nodes fail the complete file. Blocks returned by
`lower_type_name()` or `lower_float_value()` are not source-rewrite inputs and
are not rewritten again.

Opaque raw content is neither rewritten nor type-lowered. The separate types
listed by `RawContentWithImports` are import metadata rather than source trees:
the core lowers and validates them to discover imports but never passes them
through `try_rewrite_nodes()` or substitutes their spelling into the raw text.

`FileSpec::validate()` checks stored declaration and type intent but does not
invoke source rewrite, floating-value construction, or emit dynamic blocks.
Render preparation remains the authoritative check for the actual rewritten
output.

### Collect and Resolve Imports

`import_collector` then walks the fully lowered tree. Each remaining
`CodeNode::TypeRef` yields its `ImportRef` (module, name, and optional alias).
This includes target-derived imports introduced by type-name lowering, such as
Python's structured `typing.Literal` reference. Lowered raw-import metadata
contributes imports through the same collector without becoming source text.

Nested CodeBlocks (`CodeNode::Nested`) and sequences are walked recursively.

### Import Resolution

The accepted fallible path merges explicit imports, deduplicates identical
semantic imports, reserves names from non-conflicting bindings, and constructs
every ambiguous requested-name class before calling a resolver. Imports in one
class are peers: the public context has no incoming import, current owner,
winner, loser, or mutable claim table.

Each peer request is one of:

- **Exact** -- an explicit local binding that must be preserved because opaque
  caller source may refer to it;
- **Preferred** -- a soft alias requested through `TypeName::with_alias()`; or
- **Natural** -- the original simple name, also a soft request.

A resolver receives the complete ambiguous set once per file and returns an
atomic assignment for every peer. Core validation requires every peer exactly
once, preserves exact bindings, rejects blank or unsafe names, and enforces
global uniqueness before the selected language validates identifier grammar,
reserved words, alias support, and import form. Any failure aborts the file
before an import header or body is returned.

Resolvers create assignments with `ImportAliasAssignment::new` and inspect the
validated claim and binding through `claim_id()` and `local_name()`; the
assignment fields are intentionally not a mutation surface for downstream
resolvers.

Ordinary `FileSpec` rendering uses a deterministic default resolver. Encounter
order is only that resolver's compatibility tie-break: it may give the natural
name to one peer and module-derived aliases to the others, but this does not
make that peer an owner in the model. A borrowed custom resolver can choose a
different complete assignment. It is supplied to the render call and is never
stored or serialized in `FileSpec` or `ProjectSpec`.

Direct callers use `ImportGroup::try_resolve()` or `try_resolve_with()` and
call `CodeLang::validate_resolved_imports()` before emitting a header.

After assignment, `qualify_import_reference()` receives the module, original
symbol, and resolved binding. Go uses it to render `http.Server` with a
package-level import of `"net/http"`. Haskell uses the same hook to turn an
assigned symbol alias into a module-qualified reference and renders the
corresponding import as `qualified`.

### Final Render

After aliases are resolved, the private final-rendering entry point in
`CodeRenderer` walks each prepared `CodeBlock`'s `CodeNode` sequence. It does
not rewrite the tree or lower another type root:

| Node | Action |
|------|--------|
| `Literal(s)` | Emit string directly |
| `TypeRef(tn)` | Resolve and emit one already-lowered terminal type reference |
| `FloatValue(value)` | Not a terminal node; preparation must replace it with a validated expression or fail |
| `NameRef(s)` | Emit identifier |
| `StringLit(s)` | Call `lang.render_string_literal()` |
| `VerbatimStr(s)` | Call `lang.render_verbatim_string()` |
| `InlineLiteral(s)` | Emit raw literal |
| `Nested(block)` | Recursively render the inner CodeBlock |
| `Layout(block)` | Interpret a declarative layout recipe (`Group`, `Choice`, `LineSuffix`, `LineSuffixBoundary`, `TabColumn`, or `TabRow`) over its structured children |
| `Comment(s)` | Emit with `lang.line_comment_prefix()` |
| `SoftBreak` | Width-aware layout break point |
| `Indent` / `Dedent` | Adjust indent level |
| `StatementBegin` / `StatementEnd` | Statement boundaries; `render_statement_end()` supplies the complete suffix |
| `Newline` | Emit newline + indent |
| `BlockOpenIntent` / `BlockCloseIntent` | Map `BlockIntent` + condition through `render_block_open()` / `render_block_close()` |
| `BranchCloseIntent` | Ask `render_branch_transition()` for the complete outgoing closer and connector whitespace |
| `Sequence(children)` | Recursively render a sub-sequence of nodes |

**Width-aware rendering**: One semantic walker interprets every prepared
`CodeNode`. Both `FileSpec::render()` and `CodeRenderer` validate that the
selected language's `indent_unit()` contains no line break (`\n`), failing
closed with `RenderError::InvalidIndentUnit` otherwise. CodeBlocks without
`SoftBreak` or non-trivial `Layout` capsules use a direct string adapter
(`src/code_renderer/direct.rs`). When a `SoftBreak` or non-trivial `Layout`
exists anywhere in the tree, the same walker lowers the whole tree through
`src/code_renderer/layout.rs` into a flat arena layout program evaluated
iteratively with lazy line-start indentation, ordered candidate selection
(`Flat`, `AllLines`, `AllLinesFlat`, `Adaptive`, and `Fallback`), group binding (including
`AdoptDirectChild` for shared delimiter/body break decisions and
`CascadeBreakToTail` for cascading a leading sibling group's break into its
following sibling group or choice), and deferred
line-end suffixes (`LineSuffix` / `LineSuffixBoundary`) with transaction-safe
checkpoint rollback, and optional post-pass tabular column alignment
(`TabColumn` / `TabRow` and alignable `LineSuffix`). Tabular
alignment measures cells in Unicode scalar values (`str::chars().count()`,
matching Go's `text/tabwriter`), groups contiguous same-indent rows without
flushes, aligns per-column vertical sub-runs, and skips all work in O(1) when
no column breaks were emitted. Ordinary groups probe flat width and trailing same-line
content with overflow-free remaining-width checks; adaptive candidates
speculatively render directly into the output buffer with fail-fast overflow
rollback and a deterministic reservation-based rollback budget. `Nested`,
`Sequence`, and `Layout` nodes form layout groups without resetting renderer
state. Both adapters sum display width per text or indent-unit event
(`unicode-width` with tabs counted as one column), preserve `indent_unit()`
bytes verbatim, and fail closed with `RenderError::OutputCapacityOverflow` on
arithmetic or buffer capacity limits.

Broken `Layout` edge alternatives (`Coupled`, `SeparateInner`, and wrapped
`Choice` candidates) emit conditional continuation indentation directly from the
declarative recipe, while body content stays stored once without synthetic
edge nodes. The layout engine applies conditional continuation scopes only
while the owning layout group is expanded, so flat output remains unindented,
empty lines receive no dangling indentation, and nested groups do not inherit an
unconditional continuation depth. Ordinary language block and body source
continuations continue to use explicit `Indent`/`Dedent` nodes.

A concrete example of the conflict resolution:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let user_a = TypeName::importable_type("./models", "User");
let user_b = TypeName::importable_type("./legacy", "User");

let mut cb = CodeBlock::builder();
cb.add_statement("const a: %T = getA()", (user_a,));
cb.add_statement("const b: %T = getB()", (user_b,));
let body = cb.build().unwrap();

let output = FileSpec::builder("test.ts")
    .add_code(body)
    .build()
    .unwrap()
    .render(80)
    .unwrap();
# }
```

The output would contain:
```typescript
import type { User } from './models'
import type { User as LegacyUser } from './legacy'

const a: User = getA();
const b: LegacyUser = getB();
```

The two imports are peers in one conflict class. The default resolver uses
encounter order only as a deterministic compatibility tie-break, so this
example assigns `User` to `./models` and the module-derived `LegacyUser` to
`./legacy`. A custom complete-set resolver may assign both peers differently
while still satisfying exact bindings, uniqueness, and TypeScript identifier
rules.

## Language-Independent Containers and Target-Specific Payloads

Public types such as `CodeBlock`, `TypeName`, `TypeSpec`, and `FunSpec` have no
target-language generic parameter. The target is supplied through
`&dyn RendererLang` or `&dyn CodeLang` when a block or declaration is
materialized and rendered.

The distinction is about the Rust interface, not automatic portability of all
values:

- `TypeName::Array(T)` and a `FunSpec` type-parameter list are semantic and can
  be lowered for different targets.
- A `CodeBlock` containing the literal `const u = ...` is already
  target-language source, even though the `CodeBlock` type itself is shared.
- `TypeRef`, `StringLit`, comments, layout intent, and import references remain
  structured until the renderer applies target policy.

`FileSpec::builder("user.ts")` auto-detects the adapter from the file
extension. `FileSpec::builder_with(...)` selects one explicitly. In both cases,
the adapter must validate declaration intent and own its concrete grammar.
