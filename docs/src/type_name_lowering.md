# TypeName Validation and Lowering

Status: implemented for every current `TypeName` variant, including string and
integer literal types, parameter references, applications, callable sequences,
and structural object types.

`TypeName` records semantic type-reference structure. It does not describe a
shared target grammar. One selected language adapter must either lower the
complete value into structured output or reject it before any source text is
rendered.

## Ownership

The core owns:

- the language-independent `TypeName` variants and their intrinsic coherence;
- recursive discovery of every `CodeNode::TypeRef`;
- the order of source-tree rewrite, type-name lowering, import collection,
  alias resolution, and final rendering;
- validation of every adapter-produced type block; and
- all-or-error behavior when any type name is invalid or unsupported.

The selected language adapter owns:

- whether the complete type name is representable;
- target precedence, punctuation, delimiters, and wrapping;
- the spelling and placement of every accepted type construct;
- decoded string-literal quoting and escaping; and
- target-derived type references such as Python's `typing.Literal`.

No `TypeExpressionCapability`, presentation matrix, or universal syntax
configuration sits between those responsibilities. Detailed type grammar
varies together and remains local to one adapter.

For `Application` and `Callable`, adapters must preserve the supplied structure or
return `SigilStitchError`. An unsupported expansion, kind, label, or presence
rule is not silently erased, and the library performs no type-level
evaluation, argument inference, or pack-length solving.

Generic declaration lowerers consume borrowed `GenericParamView` values from
the owner's single ordered binding store. Kind expressions remain structural
until that declaration's language-owned lowering. Haskell callers supply
required extensions themselves through file headers or compiler flags;
sigil-stitch does not infer pragmas from type expressions.

## One Fallible Interface

`RendererLang` exposes one complete type-name lowering method:

```text
fn lower_type_name(
    &self,
    type_name: &TypeName,
) -> Result<CodeBlock, SigilStitchError>;
```

There is no public validated wrapper. `TypeName` is immutable, lowering is a
pure operation, and the successful non-empty `CodeBlock` is the proof that the
selected adapter accepted the value. Crate-owned callers perform intrinsic
validation before the hook and validate its output afterward.

Validation paths may invoke this pure lowering operation for every type root
and discard the successful blocks while retaining all independent failures.
Render preparation retains successful blocks for import collection and
rendering. This avoids separate validation and lowering implementations that
can disagree.

The method belongs to `RendererLang`, not only `CodeLang`, because a direct
`CodeBlock` may contain `%T` references without using declaration specs.
The default accepts only unqualified `Importable`, `Primitive` and `Raw`.
Qualified references and all other variants return `UnsupportedTypeName`
unless the adapter implements their grammar.

## Preparation Pipeline

Declaration lowering first produces source `CodeBlock`s. The selected adapter
then rewrites each source block exactly once before floating values and type
names are lowered and imports are collected:

```text
declaration lowerers and caller CodeBlocks
    -> CodeBlock tree containing TypeRef(TypeName) and optional FloatValue nodes
    -> RendererLang::try_rewrite_nodes exactly once (default: no change)
    -> validate the rewritten source tree
    -> recursively prepare source nodes
       FloatValue -> lower and validate expression -> prepare introduced types
       TypeRef -> intrinsic validation -> lower_type_name -> validate type block
    -> collect imports from the lowered CodeBlock tree
    -> resolve aliases
    -> render through one layout adapter with no further rewrite or lowering
```

No source text is emitted until source rewrite and every floating value and
type name in every prepared file member have succeeded. A rewrite or lowering
failure in a direct, nested, layout, or sequenced block aborts the complete
file just like a declaration-lowering failure.

Declaration lowerers continue to place semantic `TypeName` values in `%T`
slots. They do not call `lower_type_name`, render a type early, or duplicate
type grammar.

`try_rewrite_nodes()` is a fallible source-tree correction seam, not a
type-lowering hook. It runs for headers, direct caller blocks, and
declaration-lowered blocks. It does not run
for blocks returned by `lower_type_name()`, opaque raw content, or the type
metadata attached to `RawContentWithImports`. Floating-value lowering results
are likewise completed target expressions, not source-rewrite inputs; their
introduced `TypeName` references still follow ordinary lowering. Listed
raw-import types are lowered and validated only so their derived imports can be
collected.

## Lowered Block Contract

A successful adapter result must:

- be non-empty;
- contain only structure meaningful inside one type expression;
- balance every `Indent` and `Dedent` marker;
- preserve soft layout choices as `SoftBreak` and nested groups;
- retain import-bearing leaves as terminal `TypeRef` nodes; and
- contain no unresolved compound `TypeName`.

The terminal type-reference leaves are target-aware `Primitive` and `Raw`
values plus unqualified `Importable` references whose aliases are resolved
later. A qualified importable reference and every compound variant must be
fully lowered by the adapter.

The crate rejects adapter output that contains statement or control-flow
nodes or deferred floating values, is empty, leaves a compound type reference
unresolved, or otherwise cannot be interpreted as one type expression. This catches incomplete
external adapters instead of allowing recursive or silently empty output.

`CodeBlock` remains the only shared structured source container. It carries
target-associated type-expression structure rather than defining a portable
cross-language program. There is no separate type document tree and no public
layout-document-producing language hook.

## Python Declaration and Callable Layout

Python declaration lowerers keep class bases, alias type parameters, function
parameters, callable parameters, and nested type arguments as structured
`CodeBlock` layouts. They do not flatten comma-separated type material into fixed
strings. Broken groups receive one continuation indentation unit; flat groups do
not acquire indentation. Empty parameter lists use literal empty delimiters rather
than an empty `Layout` node, because lowered-block validation rejects empty layout
nodes.

Python builder defaults distinguish grammar roles: an unannotated parameter renders
`value=1`, while an annotated parameter renders `value: int = 1`. This distinction is
owned by the Python function lowerer; ordinary assignments and field initializers
retain assignment spacing.

## TypeScript Declaration and Type Layout

TypeScript declaration and type lowerers build structured `LayoutBlock` capsules
through `src/lang/typescript_layout.rs` without rendering types to strings early:

- nested `Union` and `Optional` nodes flatten into one union sequence so nested
  unions never emit duplicate `|` operators; adopted `=` / `:` annotations,
  delimited type slots (`Record<K, V>`, tuples, generic arguments), and
  parenthesized operands (`(A | B)[]`, `(A | B) & C`) emit leading `| ` on
  wrapped lines, while standalone `%T` unions keep the first member inline with
  hanging continuation indent on subsequent `| ` lines. Compound union members
  align with `| ` under the default 2-space indent via one conditional indent
  step; exact non-2-space (4-space or tab) column alignment for compound union
  members is left outside the fixed-point contract until a dedicated
  column-align primitive exists;
- multi-bound type parameter constraints combine into an intersection before
  lowering so union bounds such as `(Alpha | Beta) & Gamma` keep required
  parentheses;
- trailing commas follow TypeScript grammar (`Never` in generic type arguments
  and parameter lists ending with a rest parameter; `IfBroken` in type
  parameters, tuples, and ordinary parameter lists); and
- single-entry structural objects hug their enclosing delimiters (`Promise<{ ... }>`
  and ordinary single-parameter signatures without default values or constructor
  property modifiers), while type aliases, field initializers, and multi-clause
  `interface`/`class` heritage headers wrap structurally to match the pinned
  Oxfmt fixed-point oracle (`just oxfmt-typescript`).

## Rust Declaration and Type Layout

Rust declaration and type lowerers build structured `LayoutBlock` capsules
through `src/lang/rust_layout.rs` without rendering types to strings early:

- generic argument lists (`HashMap<K, V>`, `Result<T, E>`), tuples (`(A, B)`),
  generic parameters (`<'a, T: Bound>`), function and callable parameters,
  positional enum/closed-sum payloads, and newtypes wrap with `IfBroken`
  trailing commas; single-element tuples (`(T,)`) always retain their required
  trailing comma, and single-argument leaf generics (`Option<T>`, `Vec<T>`) stay
  attached while compound single arguments (`Option<HashMap<K, V>>`,
  `Vec<Option<T>>`) wrap structurally;
- `+`-separated trait and lifetime bounds (`impl A + B`, `dyn A + B`, generic
  bounds, and `where` predicates) keep the first bound inline and indent
  continuation `+ ` bounds by one level via `HangingContinuation`;
- `type` aliases (`pub type Alias = Target;`) and struct/variant fields
  (`pub field: Type,`) use a four-tier choice (`Flat`, `AllLinesFlat` breaking
  after `=` / `:` with a flat RHS, `AdaptiveFirstLine` hugging a compound RHS
  opening delimiter, and broken indented `Fallback`);
- `struct`, `enum`, `trait`, `impl`, and `ClosedSum` headers follow Rust 2024
  `rustfmt` brace and `where` placement (`>\nwhere` when generics stay flat,
  `> where` when generics wrap, `>\n{` for wrapped non-empty traits, `{}` for
  empty bodies, and `;` on the final predicate of semicolon-terminated
  `where` clauses such as newtypes and bodiless trait methods);
- function parameter lists adopt their return tail so parameters wrap before
  return types, while empty-parameter functions use Rust 2024's `\n-> Return`
  break before breaking inside compound return types; and
- `Rust::render_imports_with_width()` orders crate-local modules as `self` ->
  `super` -> `crate`, packs multi-item `use mod::{...};` lines with `rustfmt`'s
  default `Mixed` layout and trailing comma, and terminates import-only files
  with one newline (`just rustfmt-rust`).

## Go Declaration and Type Layout

Go declaration and type lowerers build structured `LayoutBlock` capsules
through `src/lang/go_layout.rs` without rendering types to strings early:

- single-argument generic type applications (`Box[T]`, `Box[Pair[K, V]]`) stay
  attached to their outer `[` and `]` delimiters, while multi-argument
  applications (`Pair[K, V]`) wrap consistently with `IfBroken` trailing commas
  so `gofmt` never rewrites single-argument brackets;
- type parameter lists wrap consistently with `IfBroken` trailing commas; a
  single type parameter constrained by a pointer type on a type declaration
  retains Go's disambiguating trailing comma (`type Box[T *int,] struct{}`) so
  Go 1.18+ does not parse it as an array type, while function declarations and
  multi-parameter lists omit the inline comma; multi-bound constraints render as
  multiline `interface { ... }` blocks;
- function, method, interface-method, and callable parameter lists adopt their
  return tail and wrap with `IfBroken` trailing commas before multi-return lists
  (`(Result, error)`) wrap, single returns stay unparenthesized, and empty
  function bodies render `{\n}` without an extra blank line;
- struct fields emit grammar-neutral `TabRow(FlushAfterMultiline)` and
  `TabColumn` recipes so contiguous field names, types, and struct tags align in
  Unicode scalar columns (`str::chars().count()`, matching `text/tabwriter`)
  while resetting cleanly across embedded types, doc comments, and multiline
  field types; and
- grouped imports respect the adapter's configured indent unit and import-only
  files omit trailing blank lines (`just gofmt-go`).

## C++ Declaration and Type Layout

C++ declaration and type lowerers build structured `LayoutBlock` capsules
through `src/lang/cpp_layout.rs` without rendering types to strings early:

- template declaration headers consistently emit `template <...>` across both
  types (`typename`) and functions (`class`), wrapping coupled with
  `BreakBeforeTemplateCloser: true` and no trailing comma;
- empty (`Bundle<>`, `std::tuple<>`) and leaf/pack single template arguments
  (`std::vector<int>`, `Bundle<Ts...>`) stay attached to `<` and `>`, compound
  single arguments (`std::vector<Pair<K, V>>`, `std::function<Ret(Params...)>`)
  use a three-candidate ordered choice (`Flat` -> outer `<...>` with flat inner
  -> inner wrap), and multi-argument applications wrap coupled without trailing
  commas;
- `using Alias = Target;` uses a four-tier `ordered_choice` (`Flat` ->
  `AllLinesFlat` after `=` -> `AdaptiveFirstLine` -> broken both), and class
  inheritance lists break after `:` with one indented base per line;
- function, constructor, and destructor parameter lists couple with trailing
  suffixes (`const`, `noexcept`, `override`, `= 0`, `= default`), constructor
  initializer lists break one per line after `:` when overflowing or when
  preceded by wrapped parameters (`CascadeBreakToTail`), and empty function or
  constructor bodies render `{\n}` without an extra blank line; and
- `#include` blocks sort local headers by their printed path (stripping leading
  `./`) and import-only files omit trailing blank lines (`just clang-format-cpp`).

## Java Declaration and Type Layout

Java declaration and type lowerers build structured `LayoutBlock` capsules
through `src/lang/java_layout.rs` without rendering types to strings early:

- generic type arguments (`List<T>`, `Map<K, V>`, `Optional<T>`, and generic
  applications) and type parameters use Java's three-tier delimited layout
  (`Flat` -> `AllLinesFlat` at `+2x` continuation indent -> `Fallback` at
  `+2x`, never emitting trailing commas and keeping `>` attached to the last
  item);
- class, interface, and enum headers cascade broken type parameters into
  `extends` / `implements` clauses (using `+4x` continuation inside generic
  lists when heritage is present, consistent one-per-line `implements`/`extends`
  clauses on classes and interfaces, line-filled `+4x` `implements` on enums,
  and single-line `{}` for empty type bodies);
- method and constructor signatures keep `<T>`, return type, name, three-tier
  parameters, and three-tier `throws` clauses aligned with `+2x` continuation
  cascades and emit single-line `{}` for empty bodies;
- fields cascade broken `Type name` continuations into attached `= init`
  initializers while preserving opaque multiline initializers, enum variants
  wrap constructor arguments with the same three-tier `(...)` policy, sealed
  `ClosedSum` declarations emit three-line `enum Case implements Sum {\n    INSTANCE\n}`
  unit cases and three-tier `record` cases with cascaded `implements`, and
  import-only files end with one newline (`just google-java-format-java`).

## Swift Declaration and Type Layout

Swift declaration and type lowerers build structured `LayoutBlock` capsules
through `src/lang/swift_layout.rs` without rendering types to strings early:

- generic type applications (`Base<A, B>`), tuple types (`(A, B)`), and
  parenthesized optional compositions/callables (`(A & B)?`, `((A) -> B)?`) use
  coupled delimiters with `TrailingCommaPolicy::Never`; `&` protocol
  compositions (`A & B`, `some A & B`, `any A & B`) use `HangingContinuation`;
  shorthand `[T]` arrays hug inner types without outer bracket breaks; `[K: V]`
  dictionaries break after `:`; and `(A, B) -> R` callables adopt their
  parameter group with a wrappable `-> R` tail;
- `class`, `struct`, `protocol`, and `enum` headers emit coupled `<T: A & B>`
  type parameters, heritage `: Super, Proto1, Proto2` clauses that move `{`
  onto its own line when heritage wraps, three-tier `where` clauses (inline
  ` where ... {`, single-line `\nwhere ... {`, and multiline
  `\nwhere\n    T: A,\n    U: B\n{` cascaded from wrapped heritage), and
  single-line `{}` for empty bodies;
- functions, methods, and `init`/`init?`/`init!` constructors emit `async`
  before `throws`/suffixes, coupled `(...)` parameter lists with zero trailing
  commas, single-indent wrapped parameter defaults, cascaded effect and return
  clauses (adopting hanging-continuation `some`/`any` return compositions so
  `& Bound` aligns with `->`), and clean `{}` empty bodies;
- stored properties cascade broken `: Type` annotations into attached `= init`
  initializers (`+2x` continuation indent) while preserving opaque multiline
  initializers, computed properties move `{` onto its own line when `: Type`
  wraps, enum variant and `ClosedSum` positional/record payloads wrap via
  coupled `(...)` lists, and import-only files end with a single newline
  (`just swift-format-swift`).

## Kotlin Declaration and Type Layout

Kotlin declaration and type lowerers build structured `LayoutBlock` capsules
through `src/lang/kotlin_layout.rs` without rendering types to strings early:

- generic type arguments (`Array<T>`, `List<T>`, `Map<K, V>`, and generic
  applications), declaration type parameters (`<T, U : Bound>`), and callable
  `(A, B) -> Ret` parameter lists use coupled layouts with
  `TrailingCommaPolicy::IfBroken` at `+1x` continuation indent;
- class, data class, interface, and enum headers collapse empty bodies to `{}`,
  wrap primary constructor parameters (with inline-capable `@field:...` storage
  annotations), use three-tier `: Base(), Iface` supertype lists and three-tier
  `where` clauses (cascading multi-line broken supertypes into `where`), and
  lower `typealias` and `value class` declarations with attached `=` / inline
  `@JvmInline` wrapping;
- function, method, and secondary constructor signatures collapse empty bodies
  to `{}`, adopt return types and constructor delegations onto non-empty
  parameter lists (or wrap `: ReturnType` / `: super(...)` at `+1x` when
  parameters are empty), and wrap `where` clauses cleanly;
- fields and computed properties cascade `: Type` into `= init` at `+1x`,
  collapse empty accessor bodies to `{}`, enum variants wrap constructor
  arguments with `for_inline_composition()` and emit a trailing comma when no
  non-variant members follow, sealed `ClosedSum` declarations collapse empty
  bodies to `{}` and wrap `data class` payload parameters cleanly, and imports
  render as one alphabetically sorted, deduplicated block with no trailing blank
  line on import-only files (`just ktfmt-kotlin`).

## Scala Declaration and Type Layout

Scala declaration and type lowerers build structured `LayoutBlock` capsules
through `src/lang/scala_layout.rs` without rendering types to strings early:

- generic type applications (`Array[T]`, `IArray[T]`, `Map[K, V]`, `Option[T]`,
  `Tuple1[T]`, `Base[A, B]`) and structured `@Name(...)` annotation arguments
  use `+1x` (`indent.callSite`) coupled layouts with zero trailing commas,
  while tuple types `(A, B)`, callable `(A, B) => Ret` parameter lists,
  declaration `[...]` type parameters, and `(...)` parameter/case-payload lists
  use `+2x` (`indent.defnSite`) indentation with zero trailing commas;
- union (`A | B`) and intersection (`A & B`) types use `+1x` greedy line
  packing (`LayoutGroupMode::Independent`) breaking after the operator
  (`First |\n  Second | Third`), with `+1x` parenthesized `(A | B)` inside `&`
  and `+2x` parenthesized `((A, B) => R)` inside `|`/`&`;
- class, case class, trait, and enum headers collapse empty bodies to `{}`,
  format context bounds compactly (`[T: Ordering: Numeric]`, preserving
  `T_ : Ordering` for trailing underscores), wrap primary constructor
  parameters with 4-tier attached `= default`, and keep `extends Base` attached
  to broken `)`/`]` delimiters with `+2x` (`indent.extendSite`) indentation for
  generic base arguments and `with Trait` lines;
- function, method, and auxiliary-constructor (`def this(...)`) signatures
  collapse empty bodies to `= {}`, adopt `: ReturnType` onto non-empty
  parameter lists, and wrap `: ReturnType` before `:` at `+2x` on zero-parameter
  `def`s and parameterless property getters;
- member `val`/`var` fields use 4-tier `: Type` (preserving `name_ : Type` for
  trailing underscores) plus 4-tier attached `= rhs`, `ClosedSum`
  positional/record cases wrap payloads at `+2x` (ordinary Scala
  `TypeKind::Enum` variants support `@Name(...)` annotations), and 3-group
  blank-line-separated imports (`scala.*` / `java.*` / third-party) end with a
  single newline on import-only files (`just scalafmt-scala`).

## C# Declaration and Type Layout

C# declaration and type lowerers build structured `LayoutBlock` capsules
through `src/lang/csharp_layout.rs` without rendering types to strings early:

- `Array(T)` (`List<T>`), `ReadonlyArray(T)` (`IReadOnlyList<T>`), generic
  `Application` (`Base<A, B>`), and `Tuple` (`(A, B)`) types lower through
  coupled delimiter layouts with `TrailingCommaPolicy::Never`; single simple
  generic arguments (`List<VeryLongType>`, `List<T?>`, `List<int[]>`,
  `List<(A, B)>`) stay flat while 2+ arguments (`Dictionary<K, V>`) and single
  nested generic applications (`List<IReadOnlyList<T>>`) wrap structurally;
- `class`, `struct`, `interface`, and `enum` headers emit Allman `\n{` braces
  (collapsing empty bodies to ` { }`), coupled `<T, U>` type parameters (keeping
  single `<T>` flat), 2-tier `: Base, IFoo` base lists (wrapping `: Base,` at
  `+1x` and subsequent bases at `+2x`), and `+1x` `where` constraint clauses
  respecting `lang.indent_unit()` with `+2x` `HangingContinuation` bounds;
- method and constructor signatures emit coupled `<T, U>` type parameters and
  `(...)` parameters (with attached 4-tier `= default` values), `+1x`/`+2x`
  `where` clauses, Allman `\n{` bodies, and collapsed ` { }` empty bodies;
- field initializers attach via 4-tier `= rhs` layout (rewriting bare `[...]`
  collection initializers onto `\n[` at field indent), enum variants always emit
  a trailing comma `,` and separate annotated/documented entries with a blank
  line, and `using` directives sort `System`/`System.*` before case-insensitive
  alphabetical non-`System` namespaces in one contiguous block ending with a
  single newline on import-only files (`just csharpier-csharp`).

## Dart Declaration and Type Layout

Dart declaration and type lowerers build structured `LayoutBlock` capsules
through `src/lang/dart_layout.rs` without rendering types to strings early:

- generic type arguments (`List<T>`, `Map<K, V>`, and generic applications) and
  declaration type parameters (`<T extends Bound>`) use coupled layouts with
  `TrailingCommaPolicy::Never` at `+1x` continuation indent (breaking
  `extends Bound` at `+2x` only when the parameter name is at least four
  columns wide), while tuples/records (`()`, `(T,)`, `(A, B)`) and callable
  `Ret Function(A, B)` parameter lists wrap with `IfBroken` trailing commas
  (keeping the mandatory comma on single-element `(T,)` records) and `+0x`
  return-type-to-`Function` breaks;
- class and abstract class headers collapse empty bodies to `{}`, wrap
  `extends` at `+2x` and `implements` at `+2x`/`+4x` (cascading broken `<...>`
  and `extends` clauses into following clauses), and `typedef` declarations
  distinguish block-like `Callable`/`Tuple` targets from standard `=` targets;
- function, method, and constructor signatures collapse empty bodies to `{}`,
  wrap return-type-to-name at `+0x`, place constructor delegations
  `: super(...)` / `: this(...)` after the parameter list (breaking at `+1x`
  after flat parameters and indenting wrapped delegation arguments to
  `+3x`/`+2x`), and attach `async` cleanly;
- fields compose initializers with `for_inline_composition()` and four-tier
  block-like vs three-tier standard `= init` wrapping, simple enums stay inline
  when they fit and wrap with trailing commas (or `;` plus a blank line before
  extra members), sealed `ClosedSum` declarations lower constructors and fields
  through the same helpers, and imports render in three sorted groups
  (`dart:`, `package:`, relative) with no trailing blank line on import-only
  files (`just dart-format-dart`).

## Ruby Declaration Layout

Ruby declaration lowerers build structured `LayoutBlock` capsules through
`src/lang/ruby_layout.rs` without rendering fragments to strings early:

- `FunSpec` omits empty `()` on zero-parameter methods (`def work`) and wraps
  non-empty parameter lists (with inline default values) coupled with
  `TrailingCommaPolicy::Never` and deferred width-ignored `#` suffixes;
- `TypeSpec` lowers `class Name [< Superclass]` and `module Name` with `#` doc
  comments directly above the declaration, default `Visibility::Inherited`
  member methods omitting redundant `public` lines, and explicit
  `Public`/`Private`/`Protected` member visibility emitted before the method's
  doc comment;
- enum variants lower `NAME = :NAME` or `NAME = <discriminant>` using inline
  composition so structured hash/array/call discriminants wrap cleanly at width,
  and `require "module"` imports render double-quoted with no trailing blank
  line on import-only files (`just rubyfmt-ruby`).

## Shell (Bash and Zsh) Declaration and Structured Layout

Bash and Zsh have no compound type system: `Bash::lower_type_name` and
`Zsh::lower_type_name` accept terminal `Primitive`, `Raw`, and unqualified
`Importable` references and reject compound `TypeName` variants explicitly.
Both adapters share `src/lang/shell_layout.rs` to lower `FunSpec` declarations
(with `#` doc comments and alignable deferred `#` suffixes), `source` imports
(ending import-only files with one newline), block delimiters (including
`select`, `case`, POSIX functions, and trailing `%L` comment-placeholder
stripping), structured space-separated arrays (`lang::bash::__sigil_array`),
and width-aware `|`/`|&`/`&&`/`||` command chains
(`lang::bash::__sigil_command_chain`), verified against `just shfmt-shell`
(`shfmt v3.15.0` in `-ln bash` and `-ln zsh` modes).

## PHP Declaration and Type Layout

PHP declaration and type lowerers build structured `LayoutBlock` capsules
through `src/lang/php_layout.rs` without rendering types to strings early:

- PHP 8.2 union (`A|B`), intersection (`A&B`), disjunctive normal form
  (`(A&B)|null`), and simple nullable (`?T`) types render compactly with no
  spaces around `|` or `&` and no internal soft breaks, while `#[Attr(...)]`
  attributes wrap argument lists with coupled `(...)` delimiters and `IfBroken`
  trailing commas;
- `class`, `abstract class`, `interface`, `trait`, and `enum` headers collapse
  empty bodies to ` {}`, place `{` on a new line (`\n{`) when non-empty, wrap
  `extends` and `implements` clauses independently at `+1x` with zero trailing
  commas, and lower `Newtype` through a forced multiline promoted-property
  constructor (`public function __construct(\n    private Type $value,\n) {}`);
- function, method, and constructor signatures emit `abstract` before
  visibility (`abstract public function ...`), wrap coupled `(...)` parameter
  lists with `IfBroken` trailing commas, place `{` on a new line (`\n{`) when
  the parameter list stays single-line and on the closing `): Ret {` line when
  the parameter list breaks across lines, and collapse empty bodies to ` {}`;
- fields compose initializers with `for_inline_composition()` and width-aware
  `KeepAttached` (scalar literals, arrays, non-`new` calls with arguments)
  versus 4-tier `Standard` `= init` wrapping, property accessors separate
  getter and setter methods with a blank line, and `use` imports sort
  case-insensitively (`0-9` < `\` < `_` < `a-z`) with `(fqn, alias)`
  deduplication and no trailing blank line on import-only files
  (`just mago-php`).

## OCaml Declaration and Type Layout

OCaml declaration and type lowerers build structured `LayoutBlock` capsules
through `src/lang/ocaml_layout.rs` without rendering types to strings early:

- `TypeName::Tuple([])` lowers to `unit` without redundant outer parentheses in
  single-argument postfix applications (`unit option`, `unit list`), while
  nested multi-element `Tuple` and `Callable` types parenthesize inside tuples
  (`(int * string) * (int -> string) * bool`) and omit redundant outer
  parentheses inside multi-argument `Application` / `Map` lists
  (`(int * string, int -> bool) result`); multi-argument applications break
  both argument parentheses and the trailing constructor together
  (`( a,\n  b )\nHashtbl.t`) without embedding newlines in delimiter strings;
- record types (`TypeKind::Struct` / `Class`) keep `{` on the `type ... =`
  line, wrap field types at `+1x` after `:`, attach field OCamldoc after `;`
  (`field : ty;  (** doc *)` flat vs `\n      (** doc *)` at `+2x`), and place
  type-level OCamldoc after record and alias declarations (`doc-comments =
  after-when-possible`);
- variant (`TypeKind::Enum`) and `ClosedSum` declarations place type-level
  OCamldoc before `type`, emit compact flat constructors when fitting and
  leading `| ` on every constructor (including the first) when broken, place
  constructor OCamldoc after the constructor/payload, parenthesize only
  multi-element tuple and callable positional payloads (`Tupled of (int *
  string)`), wrap inline record payloads width-awarely, and preserve empty
  closed sums as `type t = |`;
- curried `FunSpec` declarations wrap parameters and `: ret =` greedily at
  `+2x` (`break-fun-decl = wrap`, `break-colon = after`), cascade header
  breaks into the body, omit parentheses on untyped parameters (`let add a b`),
  preserve comment suffixes before `: ret`, render standalone attributes as
  floating `[@@@...]`, and end import-only `open` files with one newline
  (`just ocamlformat-ocaml`, pinned `ocamlformat 0.30.0`).

## Imports Stay Structural

An adapter expresses a target-derived import by retaining an importable
`TypeName` leaf in its lowered block. It does not return a parallel import
list.

For example, Python lowers a string literal type to the structural equivalent
of:

```text
%T[%S]
```

where `%T` contains `TypeName::importable("typing", "Literal")` and `%S`
contains the decoded string value. Import collection therefore discovers
`typing.Literal` from the same structure that renders `Literal["value"]`.
Alias resolution cannot drift from the generated type syntax.

Direct `CodeRenderer` use retains its existing contract: the caller supplies
the resolved `ImportGroup`. `FileSpec` owns complete source preparation,
derived import collection, and import-header emission.

## String Literal Types

```text
TypeName::StringLiteral(String)
```

The string is the decoded semantic value. It contains neither target quotes
nor target escape sequences. The adapter uses its language-local string
literal rules when that value is valid in a type position.

- TypeScript lowers one value to a string literal type such as `'active'`.
- Python lowers one value through `typing.Literal["active"]`. A non-empty
  direct `Union` containing only `StringLiteral` members becomes one
  `typing.Literal[...]`, preserving member order and duplicates. Mixed unions
  and nested unions lower recursively through ordinary Python union grammar;
  this direct-union rule never flattens them.
- A built-in adapter without an exact string singleton type rejects the
  variant instead of widening it to `String`, `str`, or another primitive.

Several values compose through ordinary union structure:

```text
TypeName::union(vec![
    TypeName::string_literal("active"),
    TypeName::string_literal("inactive"),
])
```

The core does not add `LiteralValue`, `StringEnum`, or `LiteralSet`, and does not
reinterpret the decoded string payload as source code.

## Integer Literal Types

`TypeName::IntegerLiteral(String)` and `TypeName::integer_literal(...)` store
one exact integer as canonical ASCII decimal text, without a machine-word bound.
The constructor and derived Deserialize only store their payload. Intrinsic
validation accepts `0` or `-?[1-9][0-9]*` and rejects all other spellings with
`InvalidTypeName`, including `-0`, plus signs and leading zeros. There is no
normalizing constructor, separate public value type or custom Serde logic.

- TypeScript lowers to a `number` singleton only when a finite binary64 number
  preserves the integer exactly. Its lowerer compares the original canonical
  text with the full fixed-point decimal integer represented by that number;
  successful float parsing or shortest-round-trip formatting is not sufficient.
  `2^53` is exact, `2^53 + 1` is not, and larger powers of two may still be exact.
- Python lowers to `typing.Literal[200]`, retaining an importable Literal leaf
  plus unquoted integer text. Integer and mixed literal unions follow ordinary
  recursive union lowering; direct string-only unions retain their existing rule.
- Scala lowers values in `-2147483648..=2147483647` to unsuffixed `Int`
  singletons. Other values in `-9223372036854775808..=9223372036854775807` use
  `Long` singleton syntax with an uppercase `L`, such as `2147483648L`.
  Values outside that native range are rejected. This target-local range check
  does not bound the shared integer domain or add a carrier-selection interface.
  Literal grammar follows [Scala's integer syntax](https://www.scala-lang.org/files/archive/spec/3.4/01-lexical-syntax.html#integer-literals)
  and [literal-based singleton types](https://docs.scala-lang.org/sips/42.type.html).
- Other built-in adapters reject the form.

This support describes each adapter's current generated-source profile:

| Built-in targets | Integer singleton representation |
| ---------------- | -------------------------------- |
| TypeScript | Exact ordinary `number` literal |
| Python | Standard `typing.Literal` annotation |
| Scala | Native `Int` or `Long` literal |
| Bash, C, C++, C#, Dart, Go, Haskell, Java, JavaScript, Kotlin, Lua, OCaml, PHP, Ruby, Rust, Swift, Zsh | Unsupported in the current adapter profile |

Kotlin's compiler-internal integer literal types are not source-denotable.
Haskell's type-level naturals and C++/Rust/Swift constant arguments do not denote
types inhabited by the ordinary integer itself. Integer literal facilities in
RBS, PHPStan/Psalm PHPDoc, LuaLS annotations, or Flow belong to separate typing
profiles; the Ruby, PHP, Lua, and JavaScript adapters do not emit those profiles.
Their existence is not a reason to put that syntax in native type slots or to
silently discard singleton intent.

A target rejection uses `UnsupportedTypeName`. No target may round, truncate,
widen to a primitive or substitute a BigInt singleton. Allocation and target
resource limits still apply; the shared mathematical domain is not an unlimited
input-resource guarantee. The derived JSON payload is a string, not a numeric
token. It adds no cross-version wire/binary compatibility promise.

## Structural Object Types

`TypeName::StructuralObject(Vec<StructuralObjectMember>)` and
`TypeName::structural_object(...)` represent an anonymous structural object type
with ordered named property and method members. Member names are decoded UTF-8
strings (neither pre-quoted nor escaped target syntax), and an empty member list
is valid.

- `StructuralObjectMember::Property` carries `name`, `type_name`,
  `presence: StructuralObjectMemberPresence`, and `readonly: bool`.
  `Optional` presence permits omitting the key and stays distinct from
  `TypeName::Optional` (a nullable value).
- `StructuralObjectMember::Method` carries `name`, `parameters: Vec<CallableParam>`,
  `returns: Vec<TypeName>`, and `presence: StructuralObjectMemberPresence`.
  Methods remain distinct from properties whose value type is
  `TypeName::Callable` because targets such as TypeScript give method signatures
  and function-typed properties different syntax and variance rules.

Intrinsic validation recurses into every property type and method signature
without restricting member-name characters, leaving identifier-versus-quoted-key
spelling to the selected adapter. Import collection walks every property type,
method parameter, and method return slot.

| Built-in targets | Structural object representation |
| ---------------- | -------------------------------- |
| TypeScript | Inline `{ a: T; b(): R }` or multiline broken `{ ... }` (with `;` per member when `uses_semicolons` is `true`, omitted when `false`); `{}` when empty |
| Bash, C, C++, C#, Dart, Go, Haskell, Java, JavaScript, Kotlin, Lua, OCaml, PHP, Python, Ruby, Rust, Scala, Swift, Zsh | Unsupported in the current adapter profile |

TypeScript lowering:

- emits `{}` for an empty member list;
- rejects duplicate member names (including property/method collisions) with
  `UnsupportedTypeName`;
- emits valid ECMAScript `IdentifierName` keys bare (including member keywords
  such as `default`, `type`, and `delete`), quotes `new` in method position
  (using the adapter's quote style, e.g. `'new'()` or `"new"()`) so TypeScript
  does not parse it as a construct signature, and quotes/escapes all other names
  with the adapter's configured quote style via `CodeNode::StringLit`;
- reuses callable parameter validation and lowering for method signatures;
- renders single-line objects with `"; "` member separators and no trailing
  semicolon (`{ status: 201; value(): Promise<Problem> }`), and wraps over-width
  objects consistently with one indentation level (emitting `;` per member when
  `uses_semicolons` is `true`, and omitting member semicolons on multiline
  objects when `uses_semicolons` is `false`); and
- keeps primary precedence so embedding inside unions, intersections, arrays,
  readonly arrays, optionals, and applications does not add spurious parentheses.

Other built-in adapters and the default `RendererLang::lower_type_name()` reject
`StructuralObject` with `UnsupportedTypeName`.

## Matching and serialization

`TypeName` is `#[non_exhaustive]`. External adapters need a wildcard arm:
reject unknown forms rather than guessing their syntax. Serde round-trips
do not establish a cross-version format. See [Migrating to 0.8](migration.md)
for replacements for removed type inputs.

## Verification Contract

The implementation must prove:

- every language in `tests/renderer_parity_tests.rs` handles each
  `TypeName` variant through its local lowerer or rejects it explicitly;
- direct and layout paths agree at wide widths and preserve intentional soft
  breaks at narrow widths;
- unsupported compound forms fail in direct, nested, and `Sequence` blocks;
- lowered imports survive nesting and alias collisions;
- TypeScript and Python correctly handle empty strings, both quote characters,
  backslashes, newlines, NUL, and Unicode;
- Python union lowering retains the canonical `Literal` import;
- the default lowerer rejects qualified and nonterminal types;
- canonical integer validation is identical for constructors, direct variants
  and decoded data, and TypeScript accepts exact values above its safe-integer
  range while rejecting rounded and overflowing values;
- Scala preserves signed Int/Long boundaries and rejects values outside its
  native integer-literal range on both renderer paths;
- TypeScript lowers `StructuralObject` properties, methods, optional presence,
  `readonly`, decoded names, nested imports/aliases, empty `{}`, primary
  precedence, and flat/broken layout with trailing `;`, rejects duplicate names
  and invalid method signatures, and all other built-in adapters reject
  `StructuralObject` explicitly on both renderer paths; and
- empty, statement-bearing, or unresolved adapter output fails closed.
