# Defensive patterns for agents

High-signal failure modes encountered in `sigil-stitch` that `rustc` alone does
not prevent. Check the sections relevant to your change before implementing or
reviewing a PR. For general Rust rules, see the
[Rust coding standards](../contributing/rust-coding-standards.md).

## `sigil_quote!` tokenization, spacing, and macro codegen

- **Gate tight spacing on span adjacency, not token kind alone.** Suppress
  space before `GroupOpen` only when span-adjacent to `prev_specifier_end` so
  explicit spaces like `$T(t) (x)` survive. Require span adjacency for
  `MacroBang` (Swift `try!`/`as!`, TypeScript `ref!.`/`foo()!`, Kotlin
  `name!!`/`foo()!!`, C# `user!.Name`/`default!`),
  `PostfixIncDec`, `$N(...)<` generics (excluding `<=`/`<<`), and odd-`$`-parity
  `$T(...)*` / `$T(...)&` (excluding `*=`/`&=`). Keep binary operator spacing
  after group closes (`(a+b)*c`, `arr[0]=1`, Lua `~=`, Ruby `!~`) without
  breaking Go type brackets (`[]*T`, `map[K]*T`), casts, or shell paths and
  globs. See [annotate.rs](../macros/src/parse/annotate.rs),
  [spacing.rs](../macros/src/parse/spacing.rs), and
  [spacing tests](../tests/macro/spacing.rs).
- **Keep `MacroLang` synchronized with all 20 built-in languages.** Check
  angle-generic languages, postfix `?` (Rust), prefix nullable `?` (PHP/OCaml),
  postfix `*`/`&`, shell/OCaml colons, Rust closure pipes (`|...|` vs `||`,
  `|=`, bitwise `a | b`, and match OR patterns `| A | B =>`), Rust struct
  literals vs control-flow braces, Go composite literals vs control-flow braces,
  `chan<-` / `<-chan`, slice colons, variadic `...`, and `ParenBlock` alignment,
  C braced initializers, compound literals, `#include <...>` / no-wrap
  preprocessor lines, chained `int***` pointer stars, cast unary spacing,
  semicolon type blocks / `typedef struct ... Name;` / `do ... while` /
  `switch` case dedenting, C++ braced initializers, template angles vs
  comparisons, parameter packs `...`, semicolon type blocks, `do-while`/
  `try-catch` chains, and lambda semicolon guards, Java three-tier lists, dot
  type witnesses, varargs `...`, spaced `->` lambdas, array initializers, and
  `try`/`catch`/`finally` + `do`/`while` chaining,
  Lua zero-trailing-comma calls/params and single-table hugging calls
  (`lang::lua::__sigil_hugging_call`), `{ ... }` flat / `IfBroken`
  trailing-comma tables, table-call braces (`foo { ... }`, `M.foo { ... }`,
  `obj:method { ... }`, `#{ ... }`, `cfg or { ... }`), `repeat { ... } until`,
  `..` concat vs `.` vs `...` vararg, `~` XOR vs `~x` vs `~=` (excluded from
  `is_single_equals`), unary `-` after Lua keywords, `::label::`, and the Rust
  lexer constraint requiring `$comment(...)` for `--` comments and `$L("//")`
  for Lua 5.3 `//` floor division,
  Ruby zero-trailing-comma coupled `(...)`/`[...]`/`{...}` lists (including
  `$for` loops, tight flat `{k: v}` hashes including keyword-keyed hashes vs
  space-padded `{ |x| ... }` / `{ }` inline blocks vs multiline `{ ... }` brace
  blocks and lambdas, un-hugged single-collection calls, and attached `=`
  assignments without post-`=` breaks), predicate `ident?` (`x.empty?`,
  `items.include?(x)`, `defined?(x)`, `items.any? { |x| x > 0 }`, preserving
  compact `a?b:c`), setter definitions (`def name=(value)`, `def []=(k, v)`),
  spaced `=~`/`!~` vs unary `~`, tight `&.` and top-level
  `::Foo`, beginless `..10`/`...10` vs tight `0..5`/`1..-1`/`(1..)`, `key: val`
  / `key: $N(val)` vs `:symbol` / `&:to_s`, spaced `-> (x)` stabby lambdas,
  `and`/`or`/`not` unary `-` and `(` spacing, tight block parameter pipes
  `|x|` / `|k, v|` / `|x;tmp|` (without affecting bitwise `a | b`),
  `begin`/`def`/`class`/`module`/`do` + `rescue`/`else`/`ensure` chains, and
  `case`/`when`/`in`/`else` dedenting,
  Swift leading-dot implicit
  members, `...`/`..<` ranges, compact `:` vs `#selector`/unapplied method
  labels, `try?` unary minus, spaced `->`, padded inline and multiline
  closures, `do`/`catch` + `repeat`/`while` chaining, and `switch` label
  dedenting (`case`/`default`/`@unknown default`), Kotlin postfix `!!`,
  spaced `->` lambdas and callable types, spaced supertype/bound/`where`/
  delegation `:`, open-ended `..<` ranges, tight `@field:` / `return@label` /
  `loop@` / `::` references, inline-padded trailing lambdas, three-tier
  `=` RHS, and `try`/`catch`/`finally` + `do`/`while` chaining,
  Scala zero-trailing-comma `callSite`/`defnSite` lists, tight `private[pkg]` /
  `protected[pkg]` / `@ann` / `.{A, B}` import selectors vs spaced `::` / `:::` /
  `:+` / `+:` / pattern `binder @ pat`, trailing-`_` colon spacing (`x_ : Type`,
  keeping standalone `_: Type` compact), `?` wildcards (excluded from ternary
  `?` detection), `=>`/`=>>`/`<:`/`>:`/`=:=`/`<:<` / `: => T` by-name / `_*` &
  `xs*` varargs, inline-padded vs multiline lambdas, `try`/`catch`/`finally` and
  `for { ... } yield` (both trailing-clause and chained-block), `case ... =>`
  tab-aligned rows with two-tier `=>` RHS, and four-tier `=` / `<-` RHS wrapping,
  C# coupled `(...)`/`<...>`/`for` headers (zero trailing comma, tight open
  `<,>`, space before `(` after `foreach`/`using`/`lock`/`fixed`/`when`, tight
  `typeof`/`sizeof`/`nameof`/`default`), `[...]` attribute/rank/indexer/
  collection disambiguation (`int[,]` tight vs `+0x` `\n[` collections after
  `=`/`return`, `+1x` after `=>`, C# 12 `[.. first, .. second]` spreads,
  parameter attributes, and single-collection `Process([...])` hugging), Allman
  `{ ... }` initializers (3+-entry assignment/nested-brace forced break and
  generic `new Dict<K, V> { ... }` cascade), 4-tier `= rhs` / 3-tier `=> rhs`
  (`??=` excluded from `is_single_equals`), `+1x` `: base(...)`/`: this(...)`
  delegation, `catch (...) when (...)`, unary `^1` / `..` ranges / `?.` / `?[`
  / `global::` / `->` / `@ident`, single-line `{ get; set; }` auto-properties,
  Allman `try`/`catch`/`finally` + `do`/`while` + `switch` statement `+1x`
  `case:`/`+2x` body indentation vs semicolon-preserving `switch` expressions,
  Dart zero-comma `<...>` generics with comparison downgrading, tight
  `<K, V>{...}` / `const <K, V>{}` / `<T>[...]` collection prefixes,
  `...`/`...?` spreads, `async*`/`sync*`/`yield*` generators, tight
  `operator ==(...)` / `operator []=(...)` (excluded alongside `??=` from
  attached `=` splitting), nullable `?`/`?[` inside ternaries, sole and mixed
  named/optional parameter lists, `+1x` single/multi `..`/`?..` cascades,
  constructor ` : ` spacing without breaking `for (final (a: x) in pairs)`,
  `try`/`on`/`catch`/`finally` and `do`/`while` chaining, `switch` statement
  body indentation separate from Dart 3 `switch` expressions, and four-tier
  block-like `=`/`=>` / three-tier standard `=` RHS wrapping,
  Bash/Zsh structured space-separated arrays (`lang::bash::__sigil_array`,
  zero commas, `$for(...; separator = " ")`), width-aware `|`/`|&`/`&&`/`||`
  command chains (`lang::bash::__sigil_command_chain`, guarded against
  `[[ ... ]]`, `(( ... ))`, `[ ... ]`, and bare `$C`/`$L`), leading `/path`
  `PrefixOp` command spacing, tight FD redirections (`2>&1`, `>/dev/null`,
  `<<<`), tight `+=` and associative `[k]=v` keys vs padded `[ ... ]`/
  `[[ ... ]]` test brackets, compact `${...}` parameter expansions (including
  Zsh `${(L)var}` / `${(j:,:)arr}`, bare `$${...}` classified as literal),
  POSIX `foo() { ... }` control-flow functions, `while`/`until`/`select` header
  semicolons, `case` `+0x` arm dedenting + `;;`/`;&`/`;;&` terminators, and
  alignable deferred inline `$comment(...)` suffixes,
  PHP PER-CS 2.0 Allman `class`/`interface`/`trait`/`enum`/single-line-function
  `BraceBlock` lowering versus K&R multiline-param functions and control flow,
  collapsed empty `{}`, forced multiline promoted constructor lists, compact
  type-position `|`/`&`/DNF versus spaced bitwise `|`/`&`, `.` concat / `.=` /
  `...` / `?->` / `declare(strict_types=1)` / `(int) $x` casts, tight `fn(` /
  `new class(` versus spaced `function (` / `use (` / `foreach (` / `elseif (`,
  `for (...)` skipping `ColonContext::ForRange`, semicolon-preserving closures /
  `match` / anonymous classes, `try`/`catch`/`finally` and `do`/`while` chains,
  `switch` statement `+1x` `case:` / `+2x` body indentation separate from
  `match` expressions, single-argument compound hugging calls, independent
  `extends`/`implements` header clauses, and width-aware `=` / `match` `=>` RHS
  wrapping (excluding `.=`, `??=`, control flow, scalar/array/non-`new` calls,
  and bare `$C`/`$L`),
  OCaml record-literal/update (`{ a = 1; b = 2 }`, `{ u with a = 2 }`) versus
  DSL control-flow/module (`module`, `module type`, `if`/`else if`/`else`,
  `for`, `while`, `match ... with`, `try`, `let ... = match/try/if`) brace
  disambiguation, fit-or-vertical lists (`[ ... ]`) and arrays (`[| ... |]`,
  tight empty `[||]`) plus vertical records with `IfBroken` trailing `;`
  (`$for(...; separator = "; ")`), zero-comma `(a, b)` tuples, padded operator
  sections (`( * )`, `( + )`, `( |> )`, avoiding `(*)` comment hazards),
  always-spaced `::` cons and `->`, float operators (`+.`/`-.`/`*.`/`/.`),
  spaced `@`/`@@` vs tight `[@attr]`/`[@@attr]`/`[@@@attr]`, tight
  `obj #method` / `(expr)#method` (with OCaml keyword receivers excluded so
  `fun #color` stays spaced) and `s.[i]`, tight `?(x = 1)` / `?$N(lbl)` /
  `~lbl:val` / `lbl:'a` vs spaced ` : ` / ` := ` / ` :> `, unary `-` after
  OCaml keywords and binary `-`/`*` after `{ ... }`, `|>` pipe chains,
  attached `let ... = rhs [in]` / `val name : a -> b` / `Some { ... }`,
  standalone `in` line continuation onto `let ... = <rhs>`, standalone
  `match`/`try` `+0x` arm dedenting (`match-indent = 0`) preserving
  `let ... = match` equivalence, `rewrite_ocaml` stopping at subsequent
  top-level declarations unless preceded by `in`, and deferred inline
  `$comment(...)` suffixes,
  role-bound trailing-comma caps (`..defaults` and non-`vec!` macros in Rust;
  type arguments and `...rest` in ECMAScript; all C calls, parameters, and
  `$for` loops; `(...)`, `<...>`, and braced-initializer loops in C++; all
  comma lists in Java; calls, parameters, and their `$for` loops in Lua; all
  comma lists and `$for` loops in Ruby;
  non-collection lists and 1-item collections in Swift; `[...]` subscripts and
  control headers in Kotlin; all comma lists and `$for` loops in Scala;
  `(...)`/`<...>`/indexers/attributes in C#; `<...>` generics and their `$for`
  loops in Dart; `extends`/`implements` clauses in PHP; tuples and their `$for`
  loops in OCaml), and
  non-brace control-flow chains such as Ruby `elsif` in
  [lang.rs](../macros/src/parse/lang.rs),
  [c_groups.rs](../macros/src/parse/c_groups.rs),
  [cpp_groups.rs](../macros/src/parse/cpp_groups.rs),
  [csharp_groups.rs](../macros/src/parse/csharp_groups.rs),
  [ocaml_groups.rs](../macros/src/parse/ocaml_groups.rs),
  [dart_groups.rs](../macros/src/parse/dart_groups.rs),
  [go_groups.rs](../macros/src/parse/go_groups.rs),
  [java_groups.rs](../macros/src/parse/java_groups.rs),
  [kotlin_groups.rs](../macros/src/parse/kotlin_groups.rs),
  [lua_groups.rs](../macros/src/parse/lua_groups.rs),
  [php_groups.rs](../macros/src/parse/php_groups.rs),
  [ruby_groups.rs](../macros/src/parse/ruby_groups.rs),
  [rust_groups.rs](../macros/src/parse/rust_groups.rs),
  [scala_groups.rs](../macros/src/parse/scala_groups.rs),
  [shell_groups.rs](../macros/src/parse/shell_groups.rs),
  [swift_groups.rs](../macros/src/parse/swift_groups.rs),
  [ecmascript_groups.rs](../macros/src/parse/ecmascript_groups.rs), and
  [statements.rs](../macros/src/parse/statements.rs).
- **Never wrap generated macro bodies or `$for` loops in IIFE closures.**
  [arguments.rs](../macros/src/codegen/arguments.rs) lowers delimited groups
  and `$for` loops as plain blocks with `match`-based error short-circuiting so
  caller `.await`, `?`, `return`, `break`, `continue`, and borrowed temporaries
  remain valid.
- **Preserve span hygiene, accumulated `syn::Error`s, and UTF-8 boundaries.**
  Use `Span::call_site().located_at(expr.span())` so type errors point at user
  expressions while `::sigil_stitch::...` paths stay hygienic. Never drop
  accumulated `syn::Error` diagnostics across early returns or layout groups,
  update `prev_end_line` after multiline interpolations, and scan raw-string
  closing hashes on raw bytes in
  [rust_interpolation.rs](../macros/src/parse/rust_interpolation.rs) so
  multi-byte UTF-8 characters adjacent to quotes never panic.

## Renderer parity (`DirectAdapter` vs `LayoutAdapter`)

- **Route every non-trivial `LayoutBlock` to `LayoutAdapter` regardless of
  `SoftBreak` presence.** `requires_layout_adapter` in
  [code_renderer.rs](../src/code_renderer.rs) must route any `Choice`,
  `LineSuffix`, `LineSuffixBoundary`, `TabColumn`, `TabRow`, or
  `Group` with `force_break`, `edge_mode != None`,
  `group_binding != GroupBinding::Own`, `trailing_comma != Never`,
  `custom_flat_break.is_some()`, or asymmetric `flat_* != broken_*` delimiters
  to `LayoutAdapter`, searching recursively through `Nested` and `Sequence`.
- **Keep direct and layout adapter invariants symmetric.** Scope layout-local
  `conditional_indent` separately from block indentation, verify matched
  group/layout and `TabRow` nesting, save and restore tabular break/flush/row
  state on adaptive checkpoint rollback, propagate errors from `finish()`, and
  keep `structured_text` (re-indents newlines) distinct from `opaque_text`
  (preserves multiline string/verbatim interiors). Cover both adapters across
  all 20 built-in languages in
  [renderer_parity_tests.rs](../tests/renderer_parity_tests.rs).

## Source rewriting, `TypeName` lowering, and `%` parsing

- **Override `RendererLang::try_rewrite_nodes`
  and walk every container.** `SourcePreparer::prepare_source_block` runs
  `CodeBlock::rewrite_source` once per owned block; errors short-circuit before
  post-rewrite validation. Always walk `Nested`, `Layout`, and `Sequence` via
  [rewrite.rs](../src/lang/rewrite.rs) (`try_walk_nodes_mut`), and keep
  source-text rewriters lexically aware (skipping strings, raw/long-bracket
  strings, escapes, and comments, and resetting state on statement/block
  boundaries).
- **Never route target identifiers, operators, or suffixes through format
  parsing.** A literal `%` in an operator name or suffix triggers specifier
  parsing or false `UnresolvedIndentMarker` errors; push `CodeNode` directly
  via `SignatureBuilder` ([function_lowering/mod.rs](../src/lang/function_lowering/mod.rs))
  and iterate `CodeTemplate` by UTF-8 `char`s ([code_template.rs](../src/code_template.rs)).
- **Keep lowered `TypeName` trees strictly terminal.** Only `Primitive`, `Raw`,
  and unqualified `Importable` `TypeRef`s may survive `lower_type_name`—no
  `FloatValue`, statements, newlines, or block delimiters. Update
  [validation.rs](../src/type_name_lowering/validation.rs) whenever adding a
  `CodeNode` variant.

## Imports, identifiers, Python layout, and escaping

- **Validate and promote `ImportRef`s before deduplication.** In
  [import.rs](../src/import.rs), validate preferred aliases before
  deduplicating, promote `Natural`↔`Preferred` symmetrically, reject
  conflicting preferred aliases without rejecting a self-alias, and propagate
  resolution errors instead of picking the first claimant.
- **Enforce target-specific import and identifier rules.** Keep ECMAScript
  strict-mode `BindingIdentifier` validation, Python leading `from __future__`
  ordering and NFKC/`__debug__` rules, Rust bare `crate`/`super`/`self`
  grouping, and per-language canonical member collision checks (JS/TS UTF-16
  keys, Java ignorable chars, Python name mangling, Kotlin repeated underscores
  and JVM accessor clashes, Scala trailing `_` before `:`, Swift `Type`/`Protocol`)
  tested in [import_spec_tests.rs](../tests/import_spec_tests.rs) and
  [field_identifier_rules.rs](../tests/field_identifier_rules.rs).
- **Use unambiguous target string escapes and verify Python layouts with
  Ruff.** Avoid ambiguous octal `\0` escapes before digits or invalid `\0`
  escapes per target language. In [python_layout.rs](../src/lang/python_layout.rs),
  propagate trailing-close state across `Nested`, `Sequence`, and
  semicolon-closed suites without swallowing blank lines, and run
  `just ruff-python`.

## Path validation, semver, and error architecture

- **Extract extensions from the final path segment and validate everything
  before disk I/O.** Ignore dots in parent directory names in
  [file_spec.rs](../src/spec/file_spec.rs). Validate relative paths, traversal,
  collisions, and pre-existing symlinks in memory before creating `base_dir` or
  writing files in [project_spec.rs](../src/spec/project_spec.rs).
- **Preserve patch semver and `#![deny(deprecated)]` firewalls.** Verify
  patch releases with `just semver-check`. Exercise external adapter defaults
  in [adapter_defaults.rs](../tests/adapter_defaults.rs).
- **Route every library failure through value-typed `SigilStitchError`
  payloads.** Avoid expanding catch-all `Render { context, message }`,
  synthesized `io::Error::new(...)`, or primitive internal `Result` carriers,
  and keep control flow in `*Outcome` / `*Disposition` / `*Rejection` types.
  Check [error-architecture.md](error-architecture.md) for the taxonomy map,
  domain accessors, and review checklist.

## Test harness, coverage, goldens, and mdBook pitfalls

- **Wire new integration tests into `tests/integration.rs`.** `Cargo.toml` sets
  `autotests = false`, so an unregistered `tests/*.rs` file silently never
  compiles or runs.
- **Keep `docs/book_tests.rs` synced with `docs/src/SUMMARY.md` and run
  `just book-test`.** Do not run `mdbook test -L target/debug/deps` (duplicate
  rlib/proc-macro artifacts break it). Remember `cargo nextest` skips doctests,
  so run `just test` plus `just book-test`.
- **Pool and clean `llvm-cov` profiles via `just coverage*`.** Running raw
  `cargo llvm-cov nextest` without `LLVM_PROFILE_FILE_NAME` pooling and
  `.profraw`/`.profdata` cleanup leaves gigabytes of coverage artifacts and can
  confuse mdBook rustdoc linking.
- **Keep `tests/shared/languages.rs` and `test-goldens/` honest.** Update
  `BUILT_IN_LANGUAGES` on language changes, inspect `git diff test-goldens/`
  after `just bless`, and pair goldens with semantic assertions.
