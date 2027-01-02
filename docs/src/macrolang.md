# Language-Aware Tokenizer (MacroLang)

`sigil_quote!` uses Rust's proc-macro tokenizer to parse target-language code. Since the
tokenizer sees Rust tokens, not the target language's tokens, certain patterns are ambiguous:
shell flags (`-q`) look like negation, paths (`/usr`) look like division, and standalone dots
(`.`) look like member access. The `MacroLang` system resolves these ambiguities by making the
tokenizer annotation pass language-aware.

## How It Works

The `sigil_quote!` macro pipeline has three stages:

```text
sigil_quote!(Go { val := <-ch; })
        │
        ▼
┌─ parse_input ─────────────────────────────────────┐
│  1. Extract language: MacroLang::Go           │
│  2. Parse body tokens                             │
│  3. annotate_tokens(tokens, lang)                 │
│     └─ Pre-scan: classify each token              │
│  4. tokens_to_format(tokens, annotations, lang)   │
│     └─ Build format string + args                 │
└───────────────────────────────────────────────────┘
        │
        ▼
  CodeBlockBuilder method calls
```

The `MacroLang` enum is extracted from the first identifier in the macro invocation
(`Bash`, `Zsh`, `Go`, `Haskell`, `Rust`, etc.) and threaded through the entire parse pipeline.
All 20 built-in languages have explicit variants; custom external languages not in the enum get
`MacroLang::Unaware`, which applies only universal heuristics.

## MacroLang Variants

| Variant | Recognized from | Tokenizer behavior |
|---------|-----------------|-------------------|
| `Unaware` | Custom external languages | Universal heuristics only |
| `Bash` | `sigil_quote!(Bash { ... })` | Structured space-separated arrays (zero commas) and width-aware `\|`/`\|&`/`&&`/`\|\|` command chains, leading `/path` spacing, tight FD redirections (`2>&1`, `>/dev/null`, `2>\|`, `exec 3>&- 4>&-`, `<<<`), spaced `[[ $a =~ foo ]]`, tight `+=` and associative `[k]=v` keys vs padded `[ ... ]`/`[[ ... ]]`, compact `${...}` parameter expansions, POSIX `foo()`/`my-func()` functions and standalone `{ ... }` command groups, `while`/`until`/`select`/`case` (`;;`/`;&`/`;;&`), aligned deferred inline `$comment`, no angle generics |
| `C` | `sigil_quote!(C { ... })` | Structured calls/params/braced initializers, tight `#include <...>` and no-wrap preprocessor guard, designated `.field`, chained `int***` and cast unary spacing, semicolon type blocks / `typedef struct ... Name;` / `do ... while` / `switch` case dedent, alignable inline `$comment`, no angle generics |
| `Cpp` | `sigil_quote!(Cpp { ... })` | Structured delimiter/template/braced-initializer groups, angle-bracket validation, tight C++11 braced lists, `.field` designated spacing, parameter packs `...`, prefix keywords, preprocessor guards, semicolon type blocks, `do-while`/`try-catch` chains, aligned deferred `$comment` suffixes, postfix `*`/`&` |
| `CSharp` | `sigil_quote!(CSharp { ... })` | Postfix `*`/`?`/`!`, coupled `(...)`/`<...>`/`for` lists (zero trailing comma, open `<,>`), `[...]` collection/attribute/rank/indexer disambiguation, single-collection hugging calls, Allman `{ ... }` initializers + generic cascade, 4-tier `= rhs` / 3-tier `=> rhs`, `+1x` `: base`/`: this`, `catch ... when`, unary `^1`/`..`/`?.`/`?[`/`??=`/`global::`/`->`/`@ident`, contextual ` : ` vs `: `, Allman `try`/`catch`/`finally` + `do`/`while` + `switch` indentation, single-line auto-properties, deferred inline `$comment` suffixes |
| `Dart` | `sigil_quote!(Dart { ... })` | Postfix `?` nullable, structured groups, collection call hugging, `...`/`...?` spread, `async*`/`sync*`/`yield*`, `..`/`?..` cascades, `try`/`on`/`catch`/`finally`, `do`/`while`, `switch` statements vs expressions, attached `=`/`=>` rhs, deferred inline `$comment` suffixes |
| `Go` | `sigil_quote!(Go { ... })` | Structured delimiter/generic/composite-literal groups, call hugging, tabular alignment in literals/paren blocks, tight composite braces, `<-`/`chan<-`, variadics, slice colons, deferred inline `$comment` suffixes |
| `Haskell` | `sigil_quote!(Haskell { ... })` | `$$` dollar operator spacing |
| `Java` | `sigil_quote!(Java { ... })` | Three-tier delimited lists/generics, dot type witnesses, two-tier annotations, `+1x` array initializers, varargs `...`, spaced `->` lambdas, attached assignment RHS, `try`/`catch`/`finally` and `do`/`while` chains, deferred inline `$comment` suffixes |
| `JavaScript` | `sigil_quote!(JavaScript { ... })` | Structured delimiter groups, object/array call and single destructured parameter hugging, deferred inline `$comment` suffixes, no angle generics |
| `Kotlin` | `sigil_quote!(Kotlin { ... })` | Postfix `?` nullable, tight `!!` not-null, coupled `IfBroken` lists/generics/annotations, `[...]` subscripts with attached `]`, spaced `->` and supertype/bound/`where`/delegation ` : `, tight `..<`, `@field:$T(...)`, `return@label`/`loop@`, `::$N(...)`, trailing lambdas + inline brace padding, `try`/`catch`/`finally` and `do`/`while` chains, attached `= rhs`, deferred inline `$comment` suffixes |
| `Lua` | `sigil_quote!(Lua { ... })` | Structured calls/params (zero trailing commas), single-table hugging calls, `{ ... }` table constructors with `IfBroken` trailing commas, attached `= rhs`, `..` concat / `...` vararg / `~` XOR / unary `-` / `::label::` spacing, `repeat ... until`, deferred inline `$comment` suffixes, no angle generics |
| `OCaml` | `sigil_quote!(OCaml { ... })` | Space before `:`, `:=`, `:>`; tight `~lbl:val`/`?lbl:val`/`lbl:'a` and `?(x = 1)`/`?$N(lbl)`; always-spaced `::` cons and `->`; padded operator sections `( * )`/`( + )`/`( \|> )`; float ops `+.`/`-.`/`*.`/`/.`; spaced `@`/`@@` vs tight `[@attr]`/`[@@attr]`/`[@@@attr]`; tight `obj #method` and `s.[i]`; fit-or-vertical `[ ... ]` lists & `[\| ... \|]` arrays (`[\|\|]` empty), vertical `{ ... }` records & `{ base with ... }` updates (`IfBroken` `;`), `(a, b)` tuples (zero trailing comma), `\|>` pipe chains, attached `let ... = rhs [in]` / `val : a -> b` / `Some { ... }`, standalone `match`/`try` `+0x` arm dedenting, top-level decl boundary detection in `let` bodies, deferred inline `$comment`, no angle generics |
| `Php` | `sigil_quote!(Php { ... })` | Prefix `?` nullable, compact union/intersection/DNF in type slots vs spaced bitwise `\|`/`&`, `.` concat / `.=` / `...` / `?->` / `declare(strict_types=1)` / `(int) $x` casts, Allman declarations & single-line functions vs K&R multiline-param functions & control flow, collapsed empty `{}`, coupled `(...)`/`[...]`/`#[Attr(...)]` with `IfBroken` trailing commas, single-arg hugging calls, `try`/`catch`/`finally` + `do`/`while` + `switch` `+1x`/`+2x` vs `match` expressions, semicolon-preserving closures/anon classes, attached `=`/`=>` rhs, deferred inline `$comment` suffixes, no angle generics |
| `Python` | `sigil_quote!(Python { ... })` | Structured delimiter groups, contextual keyword/default `=` spacing, deferred inline `$comment` suffixes, relative-import dot argument |
| `Ruby` | `sigil_quote!(Ruby { ... })` | Coupled calls/params/lambdas/arrays/subscripts/hashes (zero trailing commas), tight `{k: v}` hashes vs padded `{ \|x\| ... }` / `{ }` inline blocks, predicate `ident?`, spaced `=~`/`!~` vs unary `~`, tight `&.` and `::Foo`, beginless `..10`/`...10`, `key: val` / `&:sym`, `-> (x)` lambdas, `and`/`or`/`not` spacing, `begin`/`def`/`class`/`module`/`do` + `rescue`/`else`/`ensure`, `case`/`when`/`in`/`else` dedenting, deferred inline `$comment(...)`, no angle generics |
| `Rust` | `sigil_quote!(Rust { ... })` | Structured delimiter/generic/turbofish groups, struct/array/`vec!` call hugging, four-tier `=` RHS wrapping, closure pipe and inline-brace spacing, deferred inline `$comment` suffixes, postfix `?` try operator |
| `Scala` | `sigil_quote!(Scala { ... })` | Structured `+1x` callSite / `+2x` defnSite groups (including tuple types and `.{A, B}` import selectors, zero trailing commas), tight `private[pkg]`/`protected[pkg]`/`@ann`/vararg `_*` & `xs*`, spaced `::`/`:::`/`:+`/`+:`/pattern `binder @ pat`, trailing-`_` `name_ : Type` vs compact `_: Type`, `?` wildcards, inline-padded vs multiline block lambdas, `try`/`catch`/`finally` and `for { ... } yield`, `TabRow`-aligned `case ... =>`, 4-tier `=`/`<-` and 2-tier `=>` RHS, deferred inline `$comment(...)`, no angle generics |
| `Swift` | `sigil_quote!(Swift { ... })` | Postfix `?` nullable |
| `TypeScript` | `sigil_quote!(TypeScript { ... })` | Structured delimiter/generic groups, object/array call hugging, deferred inline `$comment` suffixes, postfix `?` nullable |
| `Zsh` | `sigil_quote!(Zsh { ... })` | Shared shell policy with Bash plus Zsh-gated anonymous `() { ... }` functions (alongside shared compact `${(L)var}` / `${(j:,:)arr}` / `${~pat}` parameter flags, `typeset -A`, and `;\|` case terminators) |

### Gated annotations (language-aware)

These annotations used to fire for ALL languages but are now restricted to languages where the syntax is valid:

| Annotation | Gates | Languages | Effect |
|---|---|---|---|
| `PostfixStar` | `has_postfix_star()` | C, Cpp, CSharp | `Config*` — no space before `*` |
| `PostfixAmpersand` | `has_postfix_ampersand()` | Cpp only | `auto&` — no space before `&` |
| `PostfixQuestion` | `has_postfix_question()` + Ruby `is_ruby_predicate_question()` | CSharp, Dart, Kotlin, Ruby (`ident?`), Rust, Swift, TypeScript | `int?`, `foo()?`, `x.empty?` — no space before `?` |
| `AssignAdjacent` | `is_shell()` | Bash, Zsh | `NAME=val` — no space around `=` |
| `GenericOpen` (ordinary) | `has_angle_generics()` | Excludes Bash, C, Go, Haskell, JavaScript, Lua, OCaml, Php, Python, Ruby, Scala, Zsh | `<` as generic opener |
| `NullablePrefix` | `nullable_prefix_is_valid()` | Php, OCaml | `?User` — no space before `?` |

### Python structured groups

Python macro input keeps delimiter groups and comprehension clauses as a private
layout IR before lowering to `CodeBlock::Layout`. Calls, subscripts, collections,
comprehensions, type arguments, and parameter lists use Ruff-compatible edge,
comma, and clause breaks; broken continuations receive one Python indentation unit.
Flat output remains unindented, and fitting nested groups may stay flat when an
outer call breaks. Explicit source newlines inside a delimiter group remain
explicit rather than being normalized away.

The pinned Ruff oracle (`just ruff-python`) checks structured Python output as
a fixed point at the selected render width. This does not make sigil-stitch a
general Python formatter: `$L` content, raw annotations, runtime file contents,
and other opaque fragments are never reparsed or reformatted.

Python spacing remains contextual rather than a global rewrite: call and decorator keyword
arguments use `label=value`, unannotated function/lambda defaults use `name=value`,
annotated defaults retain `name: Type = value`, ordinary assignments/operators
retain spaces, and a dot immediately following `from` is a relative-import argument
(`from . import x`). The public `lang::python::keyword_argument` helper remains
the supported way to compose a standalone structured keyword fragment.

The shared token walker does not expose language-specific scopes. It carries a private
`MacroSpacingPolicy` snapshot: `Python`, `EcmaScript` (`JavaScript` and `TypeScript`),
`Rust`, `Go`, `C`, `Cpp`, `Java`, `Lua`, `Ruby`, `Swift`, `Kotlin`, `Scala`, `CSharp`, `Dart`, `Shell` (`Bash` and `Zsh`), `Php`, and `OCaml` each own their delimiter
context and layout flags inside their policy variant, while generic languages carry
no extra state. A future grammar-aware language should add a policy implementation
at this seam and reuse the walker, rather than adding another language-specific
scope field to the shared spacing state.

### JavaScript and TypeScript structured groups and inline comments

JavaScript and TypeScript macro input share `macros/src/parse/ecmascript_groups.rs`
with explicit dialect gating (`EcmaScriptDialect::{JavaScript, TypeScript}`).
Both classify calls, function/method/arrow parameter lists (including `#private`
and `*gen` class methods), object literals (`{ host: 'localhost', port: 8080 }`,
including keyword property keys such as `{ type: 'click', id: 1 }`), array
literals, and object/array destructuring patterns into private layout plans
before lowering to `CodeNode::Layout`. TypeScript additionally classifies
generic type parameters (`<T, U>`), generic type arguments (`Record<K, V>`),
typed destructuring, optional computed keys, and top-level `type Name = $T(ty);`
aliases; all TypeScript-only syntax stays disabled in `JavaScript` so binary
comparisons (`Alpha < Beta && Gamma > Delta`) and `in`-operator arrays
(`[key in obj, other in obj]`) remain ordinary expressions.

- **Role-bound trailing commas**: Object/array literals, calls (including spread
  arguments `call(a, ...rest)`), TypeScript type parameters, and non-rest
  parameters/destructuring emit `IfBroken` trailing commas. TypeScript generic
  type arguments and parameter/destructuring lists ending in `...rest` clamp
  trailing commas to `Never` (including inside `$for` loops, preventing
  `TS1013` and invalid `<K, V,>` syntax).
- **Single-argument and destructured-parameter hugging**: Single non-empty
  object or array literal call arguments (`createClient({ ... })`,
  `createClient([ ... ])`, `Object.freeze({ ... })`) keep outer parentheses
  hugged to the body when the first line fits within width and roll back to an
  indented wrapped form when the first line overflows. Single non-empty
  destructured function/arrow parameters (`function connect({ a, b })`,
  `const f = ({ a, ...rest }) => a`) keep outer parentheses hugged while the
  inner destructuring layout wraps fields; defaulted or typed parameters wrap
  normally.
- **Expression-block semicolons**: Arrow and function expressions with a
  trailing semicolon (`const greet = (name) => { ... };`,
  `const fn = function (x) { ... };`) emit `StatementEnd`, honoring both
  semicolon-on and semicolon-off configurations.
- **Conservative boundaries**: Brace groups that are not provably object literals or
  destructuring patterns (TypeScript mapped types `{ readonly [K in keyof T]: T[K]; }`,
  semicolon type literals, arrow/control block bodies), computed/mapped key brackets,
  comparison expressions (`a < b && c > d`, `Alpha < Beta && Gamma > Delta`), and
  groups carrying manual `$W` wrap points stay conservatively unstructured.
- **TypeScript type aliases with `$T(...)`**: Top-level `[export] [declare] type Name[<...>] = $T(ty);`
  statements use the same structured `type_alias_rhs` layout as `TypeSpec::TypeAlias`
  so union and compound right-hand sides wrap identically.
- **Deferred inline `$comment(...)`**: In `JavaScript`, `TypeScript`, and `Python`, inline
  `$comment(...)` lowers to a `LineSuffix` so separators (`;`, `,`, `)`) land before
  the comment without drifting onto the next item (`f(a, $comment("A") b)` and
  `f(a $comment("A"), b)` render identically). Comments inside delimited groups break
  their enclosing group; statement-level comments stay on the line when code fits
  (JavaScript and TypeScript ignore trailing comment width; Python delegates to
  `comment_layout()` so `# type: ignore` / `# noqa` pragmas ignore width while
  ordinary comments measure width).

The pinned Oxfmt 0.85.0 oracle checks structured JavaScript (`just oxfmt-javascript`)
and TypeScript (`just oxfmt-typescript`) declarations, types, imports, quoted groups,
and inline comments as fixed points across configured widths and formatting options.
As with Python and Ruff, this does not make sigil-stitch a general JavaScript or
TypeScript formatter: `$L` content, raw blocks, and unstructured braces are never
reparsed or reformatted.

### Rust structured groups, closures, and inline comments

Rust macro input (`macros/src/parse/rust_groups.rs`) classifies calls, function
parameter lists, generic parameters and type arguments (`<T, U>`, turbofish
`::<A, B>`), struct literals (`Config { host: "localhost", port: 8080 }`), struct
destructuring patterns (`let Config { host, port } = cfg;`), arrays (`[a, b]`),
tuples (`(a, b)` and single-element `(only,)`), `vec![...]`, and other macro
invocations (`format!(...)`, `println!(...)`, `assert_eq!(...)`, `my_macro![...]`)
into private layout plans before lowering to `CodeNode::Layout`.

- **Role-bound trailing commas**: Calls, function parameters, generics/turbofish,
  struct literals and patterns without `..`, arrays, tuples, and `vec![...]` emit
  `IfBroken` trailing commas (including single-item wrapped lists and `$for` loops).
  Single-element tuples `(only,)` keep their required trailing comma inline without
  forcing a break. Struct update syntax (`..defaults`), struct rest patterns (`..`),
  and non-`vec!` macro invocations (`format!(...)`, `my_macro![...]`) clamp trailing
  commas to `Never` (including inside `$for` loops). Repeat expressions (`[0; N]`,
  `vec![0; N]`), attributes (`#[...]`), indexing (`arr[i]`), brace macros, and
  `use mod::{A, B}` groups stay unstructured.
- **Single-argument hugging**: Single non-empty struct literal, array literal, or
  `vec![...]` call arguments (`create_client(Config { ... })`, `create_client([ ... ])`,
  `create_client(vec![ ... ])`) hug outer parentheses when the first line fits within
  width and roll back to an indented wrapped form otherwise.
- **Four-tier `=` right-hand sides**: Top-level `let`, `const`, `static`, and `type`
  statements (including `pub type Alias = $T(ty);`) lower their `= rhs` expression
  through `layout::attached_rhs` (`Flat` -> `AllLinesFlat` -> `AdaptiveFirstLine`
  -> indented wrapped fallback), excluding `let ... else`, closures, control-flow
  blocks, and bare `$C(...)`/`$L(...)` splices.
- **Closure pipes and inline braces**: Single `|` tokens forming Rust closure
  parameter lists (`|a: i32, b: i32|`, `move |x|`, curried `|x| |y|`) suppress inner
  pipe spaces without affecting `||`, `|=`, bitwise OR `a | b`, or match OR patterns
  (`Some(1) | Some(2) =>`, `| Some(3) | Some(4) =>`). Single-line non-empty Rust brace
  expressions (`{ a + b }`) receive `{ ... }` inner padding while empty `{}` and
  `use mod::{A, B}` remain tight.
- **Deferred inline `$comment(...)`**: Inline `$comment(...)` in `Rust` lowers to a
  `LineSuffix` (`" "`, `IgnoreWidth`), placing `;`, `,`, and `)` before the comment
  and forcing enclosing delimited groups to break while keeping statement-level
  trailing comments on the line.

The Edition 2024 `rustfmt` oracle (`just rustfmt-rust`) checks structured Rust
declarations, types, imports, quoted groups, closures, and inline comments as fixed
points across 40, 60, 80, and 100 columns and 4-space, 2-space, and tab indentation.
As with Python and TypeScript, `$L` content, raw blocks, and unstructured braces
remain caller-owned escape hatches.

### Shell Languages (Bash, Zsh)

`sigil_quote!(Bash { ... })` and `sigil_quote!(Zsh { ... })` share
`macros/src/parse/shell_groups.rs` via `MacroSpacingPolicy::Shell(ShellContext)`
(explicitly tagged with `ShellDialect::{Bash, Zsh}`) alongside the shared
`is_shell()` annotations:

- **Structured space-separated arrays (`(...)`)**: Array assignments
  (`ITEMS=(a b c)`, `local -a ITEMS=(...)`, `declare -a`, `typeset -a`,
  `ARR+=(...)`) lower through `LayoutPlan::ShellArray` ->
  `lang::bash::__sigil_array` with zero commas, staying flat when they fit and
  breaking to one indented element per line when overflowing or explicitly
  multiline (including `$for(...; separator = " ")` loops and mixed static +
  dynamic items). Associative array keys (`declare -A MAP=([k]=v)`,
  `typeset -A MAP=([k]=v)`) keep `[k]=v` compact while test brackets
  (`[ -f x ]`, `[[ "$a" == "$b" ]]`) stay padded.
- **Width-aware pipelines and logical chains**: Statement-level and
  `if`/`elif`/`while`/`until`-header pipelines (`|`, `|&`) and logical lists
  (`&&`, `||`) lower through `LayoutPlan::ShellCommandChain` ->
  `lang::bash::__sigil_command_chain` with `+1x` hanging continuation indent
  (`cmd1 |\n    cmd2`, `cmd1 &&\n    cmd2`, without trailing backslashes).
  Chains inside `[[ ... ]]`, `(( ... ))`, `[ ... ]`, or statements with bare
  `$C`/`$L` splices remain conservatively unwrapped.
- **Paths, flags, redirections, assignments, and parameter expansions**:
  - **Leading `/path`**: A leading `/` not span-adjacent to the preceding token
    is annotated as `PrefixOp` so `ls /usr/local/bin` and `cat /etc/hosts`
    retain the command separator while `/usr/local/bin`, `./lib.sh`, `a/b/c`,
    `>/dev/null`, and `#!/usr/bin/env bash` stay tight.
  - **DashSep downgrade & DotArg**: `-- file.txt` preserves the separator space
    while `--amend` stays tight; standalone `.` and `..` (`find .`, `cd ..`)
    keep spaces on both sides while `.gitignore` stays tight.
  - **Redirections, `+=`, arithmetic, & regex match**: File-descriptor redirections (`2>&1`,
    `1>&2`, `>&2`, `2>/dev/null`, `2>err.txt`, `&>/dev/null`, `>>file`, `2>|file.txt`,
    `>|file.txt`, `<<<$S("hi")`, `exec 3>&- 4>&-`, `diff <(cat a) <(cat b)`) stay tight
    while preserving command separation (`echo "hi" >/dev/null`, `echo "hi" 2>&1`,
    `exec 3>&- 4>&-`). Both `=` and `+=` stay tight (`VAR=1`, `ARR+=(x)`),
    while `=`, `+=`, and `/` inside span-adjacent arithmetic `((...))` / `$((...))`
    retain binary spaces (`$((a / b))`), spaced `$( (x=1) )` stays a subshell,
    and `=~` inside `[[ ... ]]` keeps a trailing space (`[[ $a =~ foo ]]`).
  - **Compact `${...}` parameter expansions & brace expansions**: Bare `$${...}`
    classifies as `BraceKind::Literal` (including inside `elif` headers alongside
    `file_{a,b}`), single-line `{a,b}` stays tight, and span-adjacent operators
    inside `${...}` (`${foo:-bar}`, `${foo:+alt}`, `${foo:=bar}`, `${foo:?msg}`,
    `${arr:0:3}`, `${#arr[@]}`, `${!arr[@]}`, `${var/old/new}`, and Zsh
    `${(L)var}` / `${(j:,:)arr}` / `${~pat}`) stay compact without altering
    standalone `:` commands.
- **Control flow, POSIX/Zsh functions, command groups, `case`, and aligned inline `$comment(...)`**:
  `while`, `until`, and `select` headers keep `;` inside the header (`while [ -f x ]; { ... }`,
  `select item in a b; { ... }`); POSIX `foo() { ... }`, hyphenated `my-func() { ... }`,
  `function foo { ... }`, and Zsh-only anonymous `() { ... }` functions classify as
  `BraceKind::ControlFlow` (`BlockIntent::Function`), and standalone `{ cmd1; cmd2; }`
  command groups emit `{` without a leading space; `case ... in { ... }` dedents
  POSIX `(pat)` / `$L("pat)")` arm labels and leading comments to `+0x` while indenting
  bodies and `;;`/`;&`/`;;&`/Zsh `;|` terminators to `+1x` (matching default `shfmt`
  without `-ci`); `render_block_open` strips trailing `%L` comment placeholders so
  `; then`, `; do`, and ` {` land before deferred `#` comments; and inline
  `$comment(...)` lowers to an alignable deferred `LineSuffix` (`IgnoreWidth`;
  `BreakParent` inside layout groups, `KeepParent` on statements and control-flow
  headers).

The pinned `shfmt v3.15.0` oracle (`just shfmt-shell`) checks structured Bash
(`-ln bash`) and Zsh (`-ln zsh`) functions, imports, arrays, associative maps,
pipelines, logical chains, redirections, parameter expansions, control flow,
and aligned inline comments as fixed points across 4-space (`-i 4`), 2-space
(`-i 2`), and tab (`-i 0`) indentation and widths 40, 60, 80, and 100. Opaque
`$L` content, raw blocks, and unstructured braces remain caller-owned escape
hatches.

### Go

Go macro input (`macros/src/parse/go_groups.rs`) classifies calls, function
parameter lists, multi-return lists, declaration type parameters, multi-argument
generic instantiations (`Map[K, V]`), keyed and positional composite literals
(`Config{Host: "a", Port: 80}`, `[]int{1, 2}`, `map[string]int{"a": 1}`),
index/slice brackets (`a[1:2:3]`), and `const`/`var`/`type`/`import` paren
blocks into private layout plans before lowering to `CodeNode::Layout`.

- **Delimiter layout & hugging**: Calls, function parameters, multi-returns,
  declaration type parameters, multi-argument type instantiations, and
  positional composite literals wrap consistently with `IfBroken` trailing
  commas (explicit trailing commas force multiline expansion). Single-argument
  generic instantiations (`Box[T]`) stay attached to their outer brackets, and
  single-argument composite literals (`foo(Config{...})`, `foo(&Config{...})`,
  `foo([]T{...})`, `foo(map[K]V{...})`) hug their enclosing call parentheses
  when the first line fits.
- **Tabular alignment**: Keyed composite literals wrap each `key: value` entry
  in `TabRow(SingleLineOnly)` with `TabColumn(only_when_expanded: true)` after
  `:` so compact single-line literals keep single spaces while multiline
  literals align single-line values and flush around multiline values. Structured
  entries inside `const ( ... )`, `var ( ... )`, and `type ( ... )` paren blocks
  align names, types, `=`, and inline comments per blank-line-separated
  paragraph, while opaque `$L(...)` entries remain verbatim.
- **Go spacing rules**:
  - **`<-` and `chan<-`**: Prefix receive (`<-ch`, `<-chan int`) and directional
    send channels (`chan<- int`, `chan<- <-chan int`) keep tight spacing, while
    binary send (`ch <- 42`) retains surrounding spaces.
  - **Composite literal braces**: Composite literals (`Config{}`, `pkg.Config{}`,
    `&Config{}`, `[]T{}`, `[N]T{}`, `[...]T{}`, `map[K]V{}`, `Generic[T, U]{}`)
    and empty `struct{}` / `interface{}` omit the space before `{` and omit inner
    brace padding.
  - **Variadics and slices**: Variadic parameter declarations (`args ...string`)
    keep a space before `...`, while call spreads (`args...`) and array lengths
    (`[...]int`) stay tight. Slice colons (`a[1:2]`, `a[:2]`, `a[1:]`, `a[:]`,
    `a[1:2:3]`) stay tight inside index/slice brackets.
- **Paren-delimited blocks**: `const (`, `var (`, `import (`, and `type (` are
  detected as structural blocks (requiring the keyword to be the sole token
  before `(`), expand `$for`/`$if` directives inside the indented body, and emit
  a trailing line break after `)`.
- **Deferred inline `$comment(...)`**: Inline `$comment(...)` lowers to a
  deferred `LineSuffix` (`IgnoreWidth`; breaks enclosing delimited groups while
  staying inline on statements). Comments align via a leading `TabColumn` in
  statements, calls, composite literals, type arguments, and paren blocks, and
  keep a single leading space in function parameter, type parameter, and return
  lists to match `gofmt`.

The `gofmt` oracle (`just gofmt-go`) checks structured Go declarations, types,
imports, composite literals, paren blocks, spacing, and inline comments as fixed
points across 40, 60, 80, and 100 columns. As with Python, JavaScript,
TypeScript, and Rust, opaque `$L` content, raw blocks, and unstructured braces
remain caller-owned escape hatches.

### C++

C++ macro input (`macros/src/parse/cpp_groups.rs`) classifies calls, function
and lambda parameter lists, `template <...>` and C++20 templated-lambda
`[&]<...>` parameter lists, multi-argument template instantiations (`Pair<K, V>`,
`std::tuple<A, B>`), C++11 braced initializers (`Config{.host = "a", .port = 80}`,
`std::vector<int>{1, 2, 3}`, `int a[]{1, 2, 3}`, `$T(ty){...}`, `{1, 2}`),
control/for headers, lambda captures, `[[...]]` attributes, and preprocessor
directives (`#include <...>`, `#define ...`) into private layout plans before
lowering to `CodeNode::Layout`.

- **Delimiter layout without spurious trailing commas**: Calls, function
  parameters, template parameters, and multi-argument template arguments wrap
  coupled with `TrailingCommaPolicy::Never` and forbidden loop trailing commas.
  Braced initializers attach tightly without space before `{` (`Config{...}`,
  `std::vector<int>{...}`, `int a[]{...}`, `$T(ty){...}`), keep tight inner
  braces when flat, omit automatic trailing commas, and preserve an explicit
  trailing comma by forcing multiline expansion (`LayoutForceBreak::Forced`).
  Attributes (`[[...]]`) and preprocessor directives (`#define`, `#include`)
  stay conservatively unwrapped.
- **Template angles vs comparisons, packs, and spacing**: Both
  `template <typename T>` and `template<typename T>` normalize to
  `template <typename T>`; `#include <iostream>` keeps inner angle brackets
  tight; false-positive comparisons (`MAX < LIMIT && FOO > BAR`, `a < b && c > d`)
  downgrade to normal binary operators. Parameter packs (`typename... Ts`,
  `class... Args`, `Args... args`) space before the following identifier while
  `Ts...>`, `args...)`, `args...,`, and `sizeof...(Ts)` remain tight. Designated
  initializers (`.field`) preserve separating space after `,` (`{.a = 1, .b = 2}`).
  C++ prefix keywords (`co_return`, `co_await`, `co_yield`, `delete`, `new`)
  keep unary `*`/`&`/`-` attached to their operand, while binary operators after
  braced initializers (`Config{.a = 1} && flag`, `Config{.a = 1} - other`) stay
  spaced.
- **Semicolon blocks, lambdas, and control-flow chains**: `class`, `struct`,
  `union`, and `enum` declarations preserve their trailing `;` (while excluding
  C-style functions returning `struct T`), `do { ... } while (cond);` chains
  the trailing `while` clause onto the closing-brace line, and
  `try { ... } catch (...) { ... }` chains `catch` clauses onto `}`. Ordinary,
  parameterless (`[&] { ... };`), and C++20 templated
  (`[&]<typename T>(T x) { ... };`) lambdas carry `BlockIntent::Lambda` and
  rely on `Cpp::try_rewrite_nodes` for their single `};` terminator without
  ever emitting `};;`.
- **Aligned deferred inline `$comment(...)`**: Inline `$comment(...)` lowers to
  an alignable deferred `LineSuffix` (`IgnoreWidth`; breaks enclosing delimited
  groups while staying inline on statements), matching `clang-format`'s
  `AlignTrailingComments: Always` across statements, wrapped calls, and braced
  initializers.

The pinned `clang-format 23.1.8` oracle (`just clang-format-cpp`) checks
structured C++ declarations, types, imports, quoted groups, control flow, and
aligned comments as fixed points across 4-space, 2-space, and tab indentation
and 40, 60, 80, and 100 columns. As with the other oracle-backed targets,
opaque `$L` content, raw blocks, and unstructured braces remain caller-owned
escape hatches.

### Java

Java macro input (`macros/src/parse/java_groups.rs`) classifies calls, method
and constructor parameters, lambda parameters, annotation arguments, angle type
parameters and type arguments, array initializers, `for` headers, and control
headers without leaking Java grammar into the shared renderer:

- **Three-tier delimited lists (`(...)`, `<...>`)**: Calls, method parameters,
  lambda parameters, type parameters, and type arguments lower through
  `lang::java::__sigil_delimited_list` into `Flat` -> `AllLinesFlat` (`+2x`) ->
  `Fallback` (`+2x`) choices with zero trailing commas (including `$for` loops
  with `trailing = true`) and closing delimiters attached to the last item.
  Annotation arguments (`@RequestMapping(path = "...", method = ...)`) keep
  spaces around `=` and use two-tier `Flat` -> `Fallback` wrapping so multi-key
  annotations break one entry per line when they overflow.
- **Angle generics and dot type witnesses**: Span-adjacent `<...>` lists and
  declaration-modifier generics (`public <T>`) are validated against Java type
  grammar so relational expressions (`MAX < LIMIT && FOO > BAR`) downgrade to
  ordinary binary operators. Explicit method-call type witnesses
  (`Collections.<String, Integer>emptyMap()`) recognize `<` after `.` and attach
  `>` tightly to the adjacent method name.
- **Array initializers**: `int[] xs = {1, 2}`, `new int[] {1, 2}`, nested
  `new int[][] {{1, 2}, {3, 4}}`, and annotation arrays (`@Roles({"a", "b"})`)
  stay `BraceKind::Literal` even across multiple lines, omit inner brace spaces
  when flat, and break at `+1x` block indentation with `}` on its own line.
- **Varargs, lambdas, control flow, and attached `= rhs`**: Varargs ellipses
  (`String... args`) emit a space before the parameter name; `->` is never
  treated as C/PHP pointer member access so `u->u.isActive()` renders
  `u -> u.isActive()`; block lambdas (`Runnable cb = () -> { ... };`) and
  anonymous classes (`new Runnable() { ... };`) preserve their trailing `;`;
  `try`/`catch`/`finally` and `do { ... } while (...);` chain cleanly; and
  single-line assignments (`var r = computeValue(...);`, excluding bare
  `{ ... }` array initializers and `$C`/`$L` splices) wrap after `=` at `+2x`.
- **Deferred inline `$comment(...)`**: Inline `$comment(...)` lowers to a
  deferred single-space `LineSuffix` (`IgnoreWidth`; breaks enclosing delimited
  groups while staying inline after statement terminators).

The pinned `google-java-format 2.0.0` oracle (`just google-java-format-java`)
checks structured Java declarations, types, closed sums, imports, quoted
statements, control flow, and inline comments as fixed points across 60, 80, and
100 columns in both `--aosp` (4-space) and `--google-style` (2-space) modes.
Opaque `$L` content, raw blocks, and unstructured braces remain caller-owned
escape hatches.

### Lua

Lua macro input (`macros/src/parse/lua_groups.rs`) classifies calls (`foo(a, b)`,
`obj:method(a, b)`), function parameter lists (`function(a, b)`, `function f(a, b)`,
`local function f(a, b)`, `function M.f(a, b)`, `function M:f(a, b)`), table
constructors (`{ a = 1, b = 2 }`, `{ 1, 2, 3 }`, `{ ["key"] = val }`, `{}`),
computed keys (`[expr]`), and parenthesized expressions without leaking Lua
grammar into the shared renderer:

- **Zero trailing commas in calls and parameters**: Calls and function parameter
  lists use `delimited_coupled("(", ")")` with `TrailingCommaPolicy::Never` and
  `LoopTrailingCommaCap::Forbidden` (including `$for` loops with
  `trailing = true`). Single non-empty table call arguments
  (`create_client({ host = "localhost", port = 8080 })`) lower through
  `LayoutPlan::LuaHuggingCall` -> `lang::lua::__sigil_hugging_call`, keeping
  `({` hugged so overflowing calls expand the inner table without ever emitting
  call trailing commas; empty-table calls (`create_client({})`) stay tight.
- **Table constructors and literal table braces**: Table constructors use
  asymmetric `{ ` / ` }` flat and `{` / `}` broken delimiters with
  `TrailingCommaPolicy::IfBroken` (empty `{}` stays tight; explicit newlines or
  explicit trailing commas force multiline expansion; computed keys `[expr]`
  stay unstructured). Table braces after `foo { ... }`, `M.foo { ... }`,
  `obj:method { ... }`, `M.foo(...) { ... }`, `#{ ... }`, `cfg or { ... }`, and
  `cond and { ... }` stay `BraceKind::Literal`, while `function ...(...) { ... }`
  and `if`/`for`/`while`/`repeat`/`do` remain `BraceKind::ControlFlow`.
- **Four-tier attached `= rhs` wrapping**: Single-line `local x = expr` and
  `x = expr` assignments (excluding control flow, function expressions,
  parenthesized `(expr)`, bare `$C`/`$L` splices, multi-value `,`, top-level
  binary operators, and forced-break inner groups) lower through
  `LayoutPlan::AttachedEqualsRhs` (`Flat` -> `AllLinesFlat` ->
  `AdaptiveFirstLine` -> indented fallback).
- **Lua spacing and `repeat ... until`**:
  - Binary string concatenation `..` spaces on both sides (`"Hello, " .. name .. "!"`),
    distinct from single-dot member access (`a.b`) and vararg `...`
    (`function printf(fmt, ...)`, `{ ... }`, `string.format(fmt, ...)`,
    `... or 1`).
  - `~=` is excluded from `is_single_equals`; Lua 5.3 binary XOR `a ~ b` spaces
    on both sides while unary bitwise NOT `~x` stays tight; unary `-` attaches
    after `and`/`or`/`not`/`elseif`/`then`/`repeat` (`a and -(b + c)`); binary
    operators after `{ ... }` stay spaced (`#{ 1, 2 } - 1`); and `goto` labels
    keep tight colons (`::done::`).
  - `repeat { ... } until <cond>` lowers via `ControlFlowEnding::TrailingClause`
    with `Lua::render_block_close` returning `""` for `repeat` blocks, and
    `Lua::render_block_open` recognizes `then`/`do` before trailing `%L`
    deferred comments without duplicating keywords.
  - Because `sigil_quote!` uses the Rust lexer, Lua `--` comments must be
    authored with `$comment(...)` and Lua 5.3 `//` floor division must be
    authored with `$L("//")` (Rust lexes `//` as a Rust line comment).
- **Deferred inline `$comment(...)`**: Inline `$comment(...)` lowers to a
  deferred single-space `LineSuffix` (`IgnoreWidth`; `BreakParent` inside
  delimited groups, `KeepParent` on statements and control-flow headers).

The pinned `stylua 2.7.0` oracle (`just stylua-lua`) checks structured Lua
functions, imports, tables, calls, hugging, assignments, control flow,
operators, and inline comments as fixed points across 40, 60, 80, and 100
columns in 2-space, 4-space, and tab indentation. Opaque `$L` content, raw
blocks, and unstructured braces remain caller-owned escape hatches.

### Swift

Swift macro input (`macros/src/parse/swift_groups.rs`) classifies calls,
function/initializer/subscript/closure parameter lists, `@available(...)` /
attribute arguments, `#selector(Foo.bar(_:baz:))` and unapplied method label
lists (`foo(a:b:)`), angle generics, tuples, array/dictionary literals,
type/capture brackets, subscripts, inline and multiline closures, and top-level
`let`/`var`/`typealias`/assignment statements into private layout plans before
lowering to `CodeNode::Layout`:

- **Collections vs non-collection lists**: Multi-element array and dictionary
  literals (`>= 2` items, including `$for` loops via
  `SingleItemTrailingComma::Never` + `LoopTrailingCommaCap::Allowed`) emit
  `TrailingCommaPolicy::IfBroken` to match `swift format`'s
  `multiElementCollectionTrailingCommas: true`, while single-element collections,
  calls, parameters, generics, attributes, subscripts, and tuples emit
  `TrailingCommaPolicy::Never`. Empty `[]` and `[:]` and shorthand type brackets
  (`[Int]`, `[String: Int]`) remain unwrapped.
- **Generics, comparisons, and spaced `->`**: Span-adjacent `<...>` lists
  (including `init?<T>` / `init!<T>` and `$T(base)<...>`) wrap with coupled
  delimiters while relational expressions (`MAX < LIMIT && FOO > BAR`,
  `foo(A < B, C > D)`) downgrade back to spaced comparisons. Swift is excluded
  from C/PHP `ArrowOp`, so `->` always renders with spaces (`(Int) -> Int`,
  `func f() -> Int`).
- **Swift spacing rules**: Leading-dot implicit member expressions (`case .a:`,
  `return .none`, `let c: Color = .red`, `foo(bar: .baz)`, `x == .done`), range
  operators (`0..<10`, `a..<b`, `...10`, `..<10`, `0...10`), `try? -(a + b)`
  unary minus, `private(set)` modifier parens, `for (k: String, v: Int) in pairs`
  (preserving `TypeAnnotation` rather than Java/C++ `ForRange` colons), and
  compact `:` normalization (`foo(label:value)` -> `foo(label: value)`,
  `[String:Int]` -> `[String: Int]`) work alongside tight `#selector(...)` and
  unapplied method labels (`foo(a:b:)`).
- **Closures, control flow, `switch` dedenting, and attached `= rhs`**: Inline
  closures pad non-empty braces (`{ item in item * 2 }`), multiline closures
  preserve opening-line `in` signatures (`let f = { (x: Int) -> Int in ... }`)
  and trailing closure blocks (`fetch(url: url) { ... }`), `do { ... } catch ... { ... }`
  chains bare and patterned `catch` clauses, `repeat { ... } while cond` attaches
  its trailing clause, `switch` bodies dedent `case`, `default`, and
  `@unknown default` labels to the `switch` column (`indentSwitchCaseLabels: false`),
  and single-line `let`/`var`/`typealias`/assignments (excluding control flow,
  bare collection literals, and bare `$C`/`$L` splices) wrap via four-tier
  `LayoutPlan::AttachedEqualsRhs`.
- **Deferred inline `$comment(...)`**: Inline `$comment(...)` lowers to a
  deferred two-space `LineSuffix` (`"  "`, `IgnoreWidth`, `BreakParent` in
  layout / `KeepParent` on statements, matching
  `spacesBeforeEndOfLineComments: 2`).

The pinned `swift format 6.4.4` oracle (`just swift-format-swift`) checks
structured Swift declarations, types, closed sums, and imports as fixed points
across 40, 60, 80, and 100 columns—and quoted statements, closures, control
flow, and inline comments across 60, 80, and 100 columns—in both 4-space
(`Swift::new()`) and 2-space (`Swift::new().with_indent("  ")`) styles. Because
Rust's lexer rejects raw
backslashes in macro token streams, author Swift KeyPaths such as `\.prop` with
`$L("\\.prop")`. Opaque `$L` content and raw blocks remain caller-owned escape
hatches.

### Kotlin structured groups

`sigil_quote!(Kotlin { ... })` carries a Kotlin-owned spacing and layout policy
in `macros/src/parse/kotlin_groups.rs`:

- **Coupled `(...)` and `<...>` lists**: Calls, function/constructor/lambda
  parameters, `@Ann(...)` annotation arguments, and generic type parameters and
  arguments (`<T : Comparable<T>>`, `Map<K, V>`) use coupled layouts with
  `TrailingCommaPolicy::IfBroken`, matching `ktfmt 0.65.1`. Declaration
  generics (`fun <T>`, `val <T>`, `var <T>`) keep a space before `<`, while
  relational comparisons (`MAX < LIMIT && FOO > BAR`, `data < limit`,
  `value < limit`) remain ordinary binary `<` / `>`.
- **Subscripts `[...]`**: Index expressions (`items[a, b, c]`, including `$for`
  loops) use a two-tier layout (`Flat` -> `+1x` broken with zero trailing comma
  and `]` attached to the last item).
- **Operators, colons, labels, and callable references**: Postfix `!!` stays
  tight to its receiver (`name!!.length`, `x!! + 1`, `x!! as Int`,
  `foo()!!.bar`) while prefix `!!flag` remains untouched; `->` is always spaced
  (`x -> x + 1`, `(Int) -> Unit`); open-ended ranges `0..<n` and `0..<$N(limit)`
  stay tight; supertypes (including `fun interface Predicate<T> : Base<T>` and
  anonymous `object : Listener {}` inside calls/defaults/parentheses), generic
  bounds, `where` clauses, and secondary constructor delegation emit spaced
  ` : ` while all type annotations (including typed `for (item: String in items)`
  headers and `val where: String`) stay `name: T`; use-site annotations
  (`@field:$T(ann)("k")`), labels (`return@forEach`, `loop@ for`, `loop@ do`,
  tight labeled lambdas `lit@{ ... }`), and unbound callable references
  (`::$N(helper)`, `::helper`) preserve exact Kotlin spacing.
- **Trailing lambdas, blocks, control flow, and attached `= rhs`**: Single-line
  trailing lambdas, expression-body `fun`/`get` trailing lambdas, and inline
  lambdas (`{ it * 2 }`, `{ x: Int -> x + 1 }`,
  `items.filter { it > 0 }.map { it * 2 }`, `with(b) { append(1) }`,
  `items.forEach lit@{ if (it == 0) return@lit }`) receive inline brace padding
  while empty `{}` stays compact; multiline `with(b) { ... }`, `get() { ... }`,
  `set(v) { ... }`, `constructor(x: Int) { ... }`, `val f = { ... }`, and
  `when` branch blocks (`1 -> { log("one") }`, `else -> { log("other") }`)
  lower as indented blocks; `try`/`catch`/`finally` and `do { ... } while (cond)`
  (including labeled `loop@ do { ... } while (cond)`) chain cleanly; and
  single-line `val`/`var`/`typealias`/`fun ... = rhs` statements (excluding
  control flow and bare `$C`/`$L`) wrap after `=` via Kotlin's three-tier `+1x`
  layout (with generic `typealias Name<A, B> = Target` cascading broken type
  parameters into breaking after `=`).
- **Deferred inline `$comment(...)`**: Inline `$comment(...)` lowers to a
  deferred single-space `LineSuffix` (`IgnoreWidth`; `BreakParent` inside
  delimited layout groups and `KeepParent` on statements).

The pinned `ktfmt 0.65.1` oracle (`just ktfmt-kotlin`) checks structured Kotlin
declarations, types, properties, closed sums, and imports as fixed points
across widths 45, 60, 80, and 100 and quoted statements, control flow, and
inline comments across widths 60, 80, and 100 in both `--kotlinlang-style`
(4-space) and `--google-style` (2-space) modes. Opaque `$L` content, raw
blocks, dot-chain wrapping, inline lambda body reformatting, and unstructured
braces remain caller-owned escape hatches.

### Scala structured groups

`sigil_quote!(Scala { ... })` carries a Scala-owned spacing and layout policy
in `macros/src/parse/scala_groups.rs`:

- **Call-site (`+1x`) vs definition-site (`+2x`) delimited lists**: Calls,
  `[...]` type arguments, `@Ann(...)` annotation arguments, tuples, and
  `if`/`while`/`for` headers use `+1x` coupled delimiters with zero trailing
  commas (including `$for` loops with `trailing = true`). Declaration-site
  `[...]` type parameters, `[X] =>> ...` type lambdas, `def`/`class`/
  `case class`/`enum`/curried `(...)` parameter clauses, typed enum-case
  payloads, and `(a: Int, b: String) => ...` lambda/callable parameter lists
  lower through `LayoutPlan::ScalaDefnDelimited` ->
  `lang::scala::__sigil_defn_delimited` at `+2x` (`indent.defnSite`) with zero
  trailing commas, keeping `(implicit` / `(using` attached to `(` when broken
  (`(implicit\n    ctx: Ctx\n)`). Access qualifiers (`private[pkg]`,
  `protected[this]`) stay tight and unwrapped.
- **Scala 3 operators, colons, wildcards, and varargs**: Scala is excluded from
  ternary `?` tracking and C/PHP `ArrowOp`, so `?` wildcards (`List[?]`,
  `Map[? >: String, ? <: AnyRef]`) never corrupt `:` spacing and `k->v` renders
  `k -> v`. Trailing-underscore identifiers (`val x_ : Int = 1`) and symbolic
  `:`-prefixed operators (`init :+ last`) keep a leading space before `:`,
  while `for (item: Int <- xs)` suppresses `ForRange` spacing (`item: Int`).
  `::` and `:::` always render as spaced binary operators (never `xs :::ys`),
  pattern binders (`case list @ head :: tail =>`) keep spaces around `@` while
  `@tailrec` annotations stay tight, `=:=` / `<:<` / `<:` / `>:` / `=>>` /
  `block: => Int` preserve exact Scala spacing, and both Scala 2 `foo(xs: _*)`
  and Scala 3 `foo(xs*)` vararg splices stay tight without affecting binary
  `a * b`.
- **Lambdas, blocks, control flow, `case` alignment, and attached RHS**:
  Single-line inline lambdas (`list.map { x => x + 1 }`,
  `items.filter { x => x > 0 }.map { x => x * 2 }`) receive inline brace padding
  while empty `{}` stays compact; multiline block lambdas (`list.map { x =>\n
  ...\n}`) keep the opening `x =>` signature on the `{` line; parameterless
  `def foo: Int = { ... }` and multiline `val`/`var ... = { ... }` lower as
  indented blocks; `try`/`catch`/`finally` and `for { ... } yield { ... }`
  chain as branches while `for { ... } yield expr` attaches via
  `ControlFlowEnding::TrailingClause`; consecutive `case ... =>` clauses wrap
  in `TabRow(FlushAfterMultiline)` with a `TabColumn` before `=>` (matching
  `scalafmt 3.11.5`'s default `align.preset = some`) and 2-tier `=> rhs`
  wrapping; `for`-comprehension generators (`x <- expr`) wrap via 4-tier
  `<- rhs`; and single-line `val`/`var`/`type`/`def ... = rhs` statements
  (excluding control flow, bare `{ ... }` blocks, and bare `$C`/`$L`) wrap via
  4-tier `LayoutPlan::ScalaAttachedOperatorRhs { operator: "=" }`.
- **Deferred inline `$comment(...)`**: Inline `$comment(...)` lowers to a
  deferred single-space `LineSuffix` (`IgnoreWidth`; `BreakParent` inside
  delimited layout groups and `KeepParent` on statements).

The pinned `scalafmt 3.11.5` oracle (`just scalafmt-scala`) checks structured
Scala declarations, types, properties, closed sums, and imports as fixed points
across widths 45, 60, 80, and 100 and quoted statements, operators, control
flow, and inline comments across widths 60, 80, and 100 in both 2-space default
(`Scala::new()`) and 4-space (`Scala::new().with_indent("    ")`) styles.
Opaque `$L` content, raw blocks, dot-chain wrapping, and unstructured braces
remain caller-owned escape hatches.

### C# structured groups

`sigil_quote!(CSharp { ... })` carries a C#-owned spacing and layout policy in
`macros/src/parse/csharp_groups.rs`:

- **Coupled `(...)`, `<...>`, and `for` headers**: Calls, method and lambda
  parameters, tuples, attribute argument lists, control headers (`if`/`foreach`/
  `while`/`switch`/`using`/`lock`/`fixed`/`catch`/`when`, enforcing a space
  before `(` while keeping `typeof(...)`/`sizeof(...)`/`nameof(...)`/`default(...)`
  tight), `for (init; cond; post)` headers (breaking after `;`), and multi-item
  or nested generic `<...>` lists (with relational comparison downgrading,
  `in`/`out` variance, and tight open `<,>` / `<,,>` generics) wrap coupled with
  `TrailingCommaPolicy::Never`. Single-collection calls (`Process([...])`) hug
  `([` via `lang::csharp::__sigil_hugging_call`.
- **`[...]` disambiguation**: Attributes (`[Attr]`, `[Attr(a, b)]`,
  `[return: NotNull]`, parameter attributes `[NotNullWhen(true)] out string? v`),
  array/rank brackets (`int[]`, `int[,]`, `int[,,]` with
  zero comma spaces), indexers (`arr[i, j]`, wrapping coupled on overflow with
  zero trailing comma), and `[1, 2, 3]` / `[.. first, .. second]` collection
  expressions (with `IfBroken` trailing commas, including `$for` loops, `+0x`
  `\n[` alignment directly after `=` or `return`, and `+1x` indentation after
  `=>`) are disambiguated by syntactic role.
- **Allman initializers and generic cascade**: Object, collection, array,
  `with`, and anonymous initializers (`new User { ... }`, `new[] { ... }`,
  `u with { ... }`, `new { ... }`) lower through
  `lang::csharp::__sigil_attached_initializer` (` { ... }` flat vs Allman
  `\n{\n    ...\n}` broken with `IfBroken` trailing commas). Object, anonymous,
  and dictionary initializers with 3+ assignment or nested-brace entries force
  multiline expansion (`LayoutForceBreak::Forced`), and generic initializers
  (`new Dictionary<K, V> { ... }`) couple `<...>` to `{ ... }` via
  `lang::csharp::__sigil_cascade_break_to_tail` so `{ ... }` breaks before
  `<...>` when the header fits and breaking `<...>` cascades into `{ ... }`.
- **Operators, colons, `=`/`=>`, and constructor delegation**: Unary `^1`
  index-from-end (`arr[^1]`, `arr[1..^1]`), range `..` (`..5`, `1..^1`), tight
  `?.`, `?[`, postfix `!` (`user!.Name`, `default!`), postfix `?`, postfix `*`,
  `->`, `global::`, `??`, `??=` (excluded from `is_single_equals`), and
  `@ident` / `@"..."` follow C# token spacing. Contextual `:` emits spaced
  ` : ` for type inheritance (`class A : B`, `enum E : byte`) and `where`
  constraints while keeping named arguments (`host: "x"`), `case`/`default`,
  attribute targets (`[return: NotNull]`), labels, and property patterns
  (`{ Length: > 0 }`) compact (`: `). Top-level `=` uses 4-tier wrapping
  (`Flat` -> `AdaptiveFirstLine` -> `AllLinesFlat` -> `Fallback`; 3-tier without
  `AdaptiveFirstLine` for empty-arg generic `new Dict<K, V>()`), `=>` uses
  3-tier wrapping, and constructor `: base(...)` / `: this(...)` delegation
  always places the initializer on its own `+1x`-indented line.
- **Control flow, `switch`, auto-properties, and inline `$comment(...)`**:
  `foreach`, `using`, `lock`, `fixed`, `checked`, `unchecked`, and `unsafe`
  blocks classify as Allman control flow; `try` / `catch (...)` /
  `catch (...) when (...)` (`lang::csharp::__sigil_catch_when`) / `finally`
  chain after `}\n`; `do { ... } while (cond);` attaches `} while (cond);`;
  empty blocks collapse to ` { }`; block lambdas (`Action a = () => { ... };`)
  and `switch` expressions (`var r = x switch { ... };`) preserve trailing `;`;
  `switch (x)` statements indent `case`/`default` labels at `+1x` and case
  bodies at `+2x`; single-line auto-properties (`{ get; set; }`,
  `{ get; init; } = "";`) stay inline with `{ ... }` padding while multiline
  accessors become Allman blocks; and inline `$comment(...)` lowers to a
  deferred single-space `LineSuffix` (`IgnoreWidth`; `BreakParent` inside
  delimited groups, `KeepParent` on statements and control-flow headers).

The pinned `CSharpier 1.4.3` oracle (`just csharpier-csharp`) checks structured
C# declarations, types, methods, constructors, fields, enums, imports, quoted
control flow, `switch` statements, initializers, collections, properties,
operators, and inline comments as fixed points across widths 45, 60, 80, and
100 in both 4-space (`CSharp::new()`) and 2-space
(`CSharp::new().with_indent("  ")`) styles. Opaque `$L` content, raw blocks,
and unstructured braces remain caller-owned escape hatches.

### Dart structured groups

`sigil_quote!(Dart { ... })` carries a Dart-owned spacing and layout policy in
`macros/src/parse/dart_groups.rs`:

- **Coupled `(...)`, `[...]`, `{...}`, and `<...>` lists**: Calls, function and
  constructor parameters (including sole named `({ ... })`, sole optional
  `([ ... ])`, and mixed `(String url, {required String host, int port = 8080})`
  / `(String url, [int? retries])` lists), `@Ann(...)` annotation arguments,
  `[...]` list literals, `{...}` map/set literals (with tight `<K, V>{...}`,
  `const <K, V>{}`, and `<T>[...]` generic collection prefixes and zero inner
  brace padding when flat), and multi-element/named records `(a, b)` /
  `(host: "x", port: 80)` use coupled layouts with
  `TrailingCommaPolicy::IfBroken` (while single-element `(only,)` records
  retain their comma inline and broken). Generic `<...>` type parameters and
  type arguments (including `$for` loops) use `TrailingCommaPolicy::Never` and
  `LoopTrailingCommaCap::Forbidden`, while relational comparisons
  (`MAX < LIMIT && FOO > BAR`) downgrade cleanly to ordinary `<` / `>`.
- **Dart punctuation, operators, spread, generators, and colons**: Spread
  `...items` and null-aware spread `...?nullable` stay glued to their operands
  without opening ternaries; `async*`, `sync*`, and `yield*` keep `*` tight on
  the left and spaced on the right (`PostfixStar`); `operator ==(...)`,
  `operator [](...)`, `operator []=(...)`, and `operator +(...)` stay tight
  (with `operator []=` and `??=` excluded from attached `= rhs` splitting);
  nullable `?[0]` subscripts and `as int?` / `is! List<int>?` type tests stay
  balanced inside ternaries; and constructor initializer/redirection colons
  (`const Foo(int a) : super(a);`, `Vector.origin() : this(0, 0);`) emit
  spaced ` : ` while map entries, named arguments, records, `case` labels, and
  `for (final (a: x, b: y) in pairs)` record patterns stay `key: value`.
- **Cascades, control flow, `switch`, and attached `=`/`=>`**: Single cascades
  (`..` / `?..`) stay inline when they fit and break at `+1x` on overflow,
  while multi-cascade chains always break onto `+1x` lines; empty `{}` bodies
  collapse to single-line `{}`; `try` / `on Type` / `on Type catch (e, s)` /
  `catch (e)` / `finally` and `do { ... } while (cond);` chain cleanly;
  `switch` statement bodies indent case bodies to `+2x` (+1x `case:`/`default:`)
  while Dart 3 `switch` expressions (`final label = switch (v) { 0 => "zero", };`)
  and semicolon-terminated closures (`final f = (int x) { ... };`) keep arm/body
  indent at `+1x` with a trailing semicolon; single-line `= rhs` and `=> rhs`
  statements wrap at `+2x` using Dart's block-like vs standard preference; and
  inline `$comment(...)` lowers to a deferred single-space `LineSuffix`.

The pinned Dart SDK `3.14.5` (`dart format` / `dart_style 3.1.14` tall style)
oracle (`just dart-format-dart`) checks structured Dart declarations, types,
functions, constructors, fields, enums, closed sums, and imports as fixed
points across widths 40, 60, 80, and 100 and quoted statements, mixed
parameters, cascades, control flow, and inline comments across widths 60, 80,
and 100. Opaque `$L` content, raw blocks, dot-chain wrapping, and unstructured
braces remain caller-owned escape hatches.

### PHP structured groups

`sigil_quote!(Php { ... })` carries a PHP-owned spacing and layout policy in
`macros/src/parse/php_groups.rs`:

- **Coupled `(...)`, `[...]`, and `#[Attr(...)]` lists**: Calls, function and
  closure parameter lists, `#[Attr(...)]` attributes, and `[...]` arrays
  (preserving multiline source arrays and associative `['k' => 'v']` entries)
  use coupled layouts with `TrailingCommaPolicy::IfBroken`. Single-argument
  compound calls (`dispatch(["a", "b"])`) hug the opening parenthesis via
  `LayoutPlan::PhpHuggingCall` -> `lang::php::__sigil_hugging_call`; promoted
  constructor parameter lists force multiline layout matching `mago`'s
  `break-promoted-properties-list = true`; and `extends` / `implements` header
  clauses wrap independently at `+1x` via `LayoutPlan::PhpHeaderClause` ->
  `lang::php::__sigil_header_clause` with zero trailing commas.
- **PER-CS 2.0 braces, declarations, control flow, and `switch` vs `match`**:
  Non-empty `class`, `interface`, `trait`, `enum`, and named `function`/method
  declarations lower to `Statement::BraceBlock` (Allman `\n{` when parameters
  stay single-line, K&R ` {` when function parameters break across lines via
  `lang::php::__sigil_function_tail`), while empty declarations, closures, and
  anonymous classes collapse to ` {}`. Control-flow blocks (`if`/`elseif`/
  `else`/`foreach`/`for`/`while`/`do`/`try`/`catch`/`finally`/`switch`), `match`
  expressions, closures (`function (...) use (...) { ... };`), and anonymous
  classes (`new class { ... };`) use K&R ` {` and preserve trailing `;` on
  expression blocks. `try`/`catch`/`finally` (with compact union exception types
  in `catch (A|B $e)`) and `do { ... } while (...);` chain cleanly, and `switch`
  statement bodies indent `case:`/`default:` at `+1x` and case body statements
  at `+2x` separately from `match` expressions.
- **PHP operators, type-position `|`/`&`, casts, `declare`, and attached `=`/`=>`**:
  Binary concatenation `.` spaces on both sides (`$a . $b`), `.=` attaches
  (`$a .= $b`), variadic/unpack/callable `...` formats contextually (`int
  ...$args`, `call($a, ...$rest)`, `strlen(...)`), nullsafe `?->` stays tight
  (`$a?->b()`), `declare(strict_types=1);` keeps tight `declare(` and `=`,
  casts force a trailing space (`(int) $x`), `&$x`/`@fn()`/`??`/`??=`/`<=>`/
  `::` format per PER-CS 2.0, `foreach (`/`elseif (`/`function (`/`use (` space
  before `(` while `fn(`/`new class(` stay tight, `for (;;)` and named
  arguments inside `for (...)` avoid `ColonContext::ForRange`, and compact
  `|`/`&`/DNF `(A&B)|null` apply strictly in PHP type positions while bitwise
  `$a | $b` and `FLAG_A & FLAG_B` remain spaced. Single-line `= rhs`
  assignments (excluding `.=`, `??=`, control flow, scalar/array/non-`new` call
  RHS, and bare `$C`/`$L` splices) and `match` arm `=> rhs` values wrap via
  `lang::php::__sigil_attached_equals_rhs` and
  `lang::php::__sigil_attached_match_arrow_rhs`; inline `$comment(...)` lowers
  to a deferred single-space `LineSuffix`.

The pinned `mago 1.74.1` oracle (`just mago-php`) checks structured PHP
declarations, types, union/intersection/DNF, fields, properties, attributes,
enums, newtypes, imports, quoted statements, control flow, `switch`/`match`,
closures, arrays, operators, and inline comments as fixed points across widths
45, 60, 80, and 100 in both 4-space (`Php::new()`) and 2-space
(`Php::new().with_indent("  ")`) styles. Opaque `$L` content, raw blocks, and
unstructured braces remain caller-owned escape hatches.

### Haskell

- **`$$` dollar operator**: The `$$` escape normally sets `PrevTokenKind::DollarLiteral`, which
  suppresses space after `$` (designed for shell `$VAR`). For Haskell, it sets
  `PrevTokenKind::Punct('$', Alone)` instead, allowing the normal spacing rule to insert a
  space — producing `putStrLn $ show 42`.

### Ruby structured groups

`sigil_quote!(Ruby { ... })` carries a Ruby-owned spacing and layout policy in
`macros/src/parse/ruby_groups.rs`:

- **Coupled `(...)`, `[...]`, and `{...}` lists (zero trailing commas)**: Calls,
  `def` parameter lists (including `def self.name(...)`, `def name?(...)`,
  `def name!(...)`, `def name=(...)`, `def [](...)`, and `def []=(...)`), stabby
  lambda parameter lists (`-> (a, b)`), array literals, subscripts
  (`matrix[i, j]`), and hash literals (`{host: "localhost"}`, `{"a" => 1}`,
  keyword-keyed `{class: "btn", for: "email"}`) use coupled delimiters with
  `TrailingCommaPolicy::Never` and `LoopTrailingCommaCap::Forbidden` (including
  `$for` loops with `trailing = true`), matching `rubyfmt 0.14.1`. Single-line
  hashes keep tight inner braces (`{k: v}`), while explicit multiline hashes and
  arrays preserve multiline expansion without trailing commas. Single-collection
  calls break outer `(...)` first and inner `{...}`/`[...]` only if needed
  (matching `rubyfmt`'s un-hugged call wrapping), and assignments never break
  after `=`.
- **Hash vs inline block vs multiline brace block vs control-flow disambiguation**:
  Hash literals after `=`, `||=`, `&&=`, `,`, `:`, `=>`, `||`, `&&`, `**`, `!`,
  binary operators, ternary `?`, `return`, `yield`, `or`, `and`, `not`, `in`,
  `when`, condition headers (`if {a: 1}.key?(k)`), inline block pipes
  (`items.map { |x| {val: x} }`), or at bare expression position (implicit
  method return) stay `BraceKind::Literal` even across multiple lines or when
  starting with a keyword key (`{class: "btn"}`). Single-line inline brace
  blocks (`items.map { |x| x * 2 }`, `items.map { 42 }`, `items.map {}`,
  `items.map { |x;tmp| tmp = x }`, `items.any? { |x| x > 0 }`,
  `-> (x) { x + 1 }`, `-> { 42 }`) stay `BraceKind::Literal` with `{ ... }` /
  `{ }` inner brace padding; multiline brace blocks (`items.map { |x|\n ... }`),
  multiline stabby lambdas (`-> (x) {\n ... }`, `-> {\n ... }`), and
  semicolon-separated brace blocks (`items.each { |x| a = x + 1; puts(a) }`)
  lower via `Statement::BraceBlock` (closing with `}`); and `class`/`module`/
  `def`/`if`/`elsif`/`unless`/`while`/`until`/`for`/`case`/`begin`/`do [|...|]`
  blocks and assigned/returned control-flow expressions (`x = if ...`,
  `return case ...`) lower as `end`-delimited blocks.
- **Ruby spacing rules**:
  - **Predicate methods (`ident?`) and setters (`def name=`, `def []=`)**:
    Span-adjacent `?` after an identifier (`x.empty?`, `items.include?(x)`,
    `defined?(x)`, `x.empty? && status == :ok`, `items.any? { |x| x > 0 }`) gets
    `PostfixQuestion` (attaching `?` tightly and keeping following `(` via
    `CallOpen` without leaking ternary depth), while preserving compact
    ternaries (`a?b:c` -> `a ? b : c`). Setter `=` attaches tightly to its
    method name and keeps following `(` tight (`def name=(value)`,
    `def []=(k, v)`).
  - **Regex, safe navigation, constants, ranges, colons, and keywords**: `=~`
    and `!~` space both sides while unary `~x` stays tight; safe navigation `&.`
    attaches tightly (`user&.name`, `foo()&.bar`, `foo(x)&.bar`); every `::`
    including top-level `::Foo` / `::Net::HTTP` stays tight; beginless ranges
    `..10` / `...10` (`when ..10`, `x = ..10`) keep a leading space while
    `0..5`, `0...5`, `1..-1`, and `(1..)` stay tight; hash/kwarg colons always
    space after `:` (`{key: val}`, `{key: $N(val)}`) while `:symbol` and
    `&:to_s` stay tight; `->` is excluded from C/PHP `ArrowOp` and inserts a
    space before lambda `(` (`-> (x) { x + 1 }`); `and`/`or`/`not` keep unary
    `-` tight (`a and -b`, `not -x`) and `and`/`or` space before `(`; block
    parameter pipes `|x|` / `|k, v|` / `|x;tmp|` stay tight inside both
    `{ |x| ... }` and `do |item|` without affecting bitwise `a | b`; and `<`
    stays `InheritanceAngle` (`class Dog < Animal`, no angle generics).
- **Multi-branch control flow and `case` dedenting**: `if`/`elsif`/`else`
  (including inline blocks and hashes inside `elsif` conditions),
  `unless`/`else`, and `begin`/`def`/`class`/`module`/`do` chains with
  `rescue [Err => e]`/`else`/`ensure` lower as single control-flow chains with
  one closing `end`. Inside `case` blocks, `stmt_rewrite::rewrite_ruby_case_body`
  dedents `when`, `in`, and `else` lines (plus leading comments and clause-emitting
  `$for`/`$if` blocks) to the `case` column.
- **Deferred inline `$comment(...)`**: Inline `$comment(...)` lowers to a
  deferred single-space `LineSuffix` (`IgnoreWidth`; `BreakParent` in layout
  groups, `KeepParent` on statements and headers). Because `rubyfmt 0.14.1`
  hoists trailing end-of-line `#` comments to the preceding line, use standalone
  `$comment("...")` statements when targeting `rubyfmt` fixed points.

The pinned `rubyfmt 0.14.1` oracle (`just rubyfmt-ruby`) checks structured Ruby
declarations, classes, modules, inheritance, enums, methods, visibility,
imports, quoted collections, calls, blocks, lambdas, operators, control flow,
and `$for`/`$if` loops as byte-exact fixed points at 120 columns (2-space
indentation), while non-ignored layout tests verify the same wrapping rules
across 40, 60, 80, and 120 columns. Opaque `$L` content, raw blocks, and
unstructured braces remain caller-owned escape hatches.

### OCaml

OCaml macro input (`macros/src/parse/ocaml_groups.rs`) classifies lists
(`[ ... ]`), arrays (`[| ... |]`, with tight empty `[||]`), record literals and
`{ base with ... }` updates (`{ ... }`), tuples (`(a, b)`), padded operator
sections (`( * )`, `( + )`, `( +. )`, `( |> )`, `( @ )`, `( @@ )`), attributes
(`[@inline]`, `[@@warning "-32"]`, `[@@@warning "-32"]`), `|>` pipe chains,
attached `let ... = rhs [in]` and non-record `type ... = rhs` bindings,
interface `val name : a -> b` signatures, and uppercase constructor record
applications (`Some { ... }`) into private layout plans before lowering to
`CodeNode::Layout` via `lang::ocaml::__sigil_*`.

- **Brace disambiguation (`BraceKind::Literal` vs `ControlFlow`)**: OCaml DSL
  control-flow and module headers (`module`, `module type`, `if`, `else if`,
  `else`, `for`, `while`, `match ... with`, `try`, and `let ... = match/try/if`)
  classify as `BraceKind::ControlFlow`, while record literals, field-punned
  records (`{ name; age }`), record updates, record type definitions, and
  `let f (x : int) = { ... }` classify as `BraceKind::Literal` even when
  multiline or semicolon-separated.
- **Semicolon-separated collections and zero-comma tuples**: Lists and arrays
  follow `ocamlformat`'s `break-collection-expressions = fit-or-vertical` 3-tier
  choice (`[ 1; 2 ]` -> `[\n  1; 2;\n]` -> `[\n  1;\n  2;\n]`) with `IfBroken`
  trailing `;` and `$for(...; separator = "; ")` support; records break directly
  to vertical field-per-line layout (keeping `base with` on its own line without
  `;`); tuples break as `( a,\n  b )` with zero trailing commas (`$for(...;
  separator = ", ")` forbids trailing commas). String indexing `s.[i]` stays
  tight rather than space-padded.
- **Operator, label, and keyword spacing**: Parenthesized operator sections
  always pad interior spaces (`( * )`, `( + )`, `( ~- )`, `( ~-. )`, `( ~+ )`)
  so `( * )` never collapses into an unclosed `(*)` OCaml comment. `::` is
  always spaced list cons (`x :: xs`); `->` is always spaced (never `ArrowOp`);
  binary float operators `+.`/`-.`/`*.`/`/.` stay spaced while unary `-.x` /
  `+.x` and `List.map` / `p.name` stay tight; `@`/`@@` stay spaced outside
  attribute brackets (including before `$` interpolations alongside `::`, `->`,
  `|>`, `:=`, and `:>`); `obj #method` (spaced in Rust 2021 source because
  `<ident>#<ident>` is a reserved Rust prefix) and `(expr)#method` tighten to
  `obj#method` while keeping polymorphic variant `#color` after
  keywords/operators untouched; primed identifiers use `$N("x'")` because Rust's
  lexer rejects bare `'`; `?(x = 1)` and `?$N(label)` keep `?` tight
  (`NullablePrefix`); `~lbl:val`, `?lbl:val`, `~lbl:$N(v)`, and `lbl:'a` keep
  `:` tight while type annotations, fields, `:=`, and `:>` stay spaced (` : `,
  ` := `, ` :> `); unary `-` attaches after OCaml keywords (`then`, `else`,
  `in`, `of`, `to`, `downto`, `fun`, `when`, `and`, `or`, `begin`, `assert`,
  `lazy`); and binary `-`/`*` after `{ ... }` record literals stay spaced.
- **`match`/`try` arms, `let` boundaries, and `in` continuations**: Standalone
  `match` and `try` bodies dedent `| ` arms (and attached comments or
  arm-emitting `$for`/`$if` blocks) to `+0x` (`match-indent = 0`) and indent
  multiline arm continuations to `+2x` (`cases-exp-indent = 4`), while
  `let ... = match ... with` keeps its existing indentation. Multiline `|>`
  lines and standalone `in` lines continue the preceding `let ... = <rhs>`
  statement, and `stmt_rewrite::rewrite_ocaml` handles nested multiline local
  `let ... = ... in` bindings while stopping at subsequent top-level
  declarations (`let`, `and`, `type`, `module`, `open`, `val`, `exception`,
  `external`, `include`).
- **Deferred inline `$comment(...)` and no angle generics**: Inline
  `$comment(...)` lowers to a single-space deferred `LineSuffix` (`IgnoreWidth`;
  `BreakParent` in layout groups, `KeepParent` on statements) rendering
  `(* ... *)`. `OCaml` is excluded from `has_angle_generics()`.

The pinned `ocamlformat 0.30.0` oracle (`just ocamlformat-ocaml`,
`--profile=default`) checks structured OCaml declarations, records, variants,
closed sums, type aliases, `TypeName` lowering, functions, modules, `.mli`
interfaces, imports, quoted collections, control flow, operators, and comments
as fixed points across 45, 60, 80, and 100 columns. Opaque `$L` content, raw
blocks, and unstructured braces remain caller-owned escape hatches.

### C

C macro input (`macros/src/parse/c_groups.rs`) classifies calls, function and
function-pointer parameter lists, positional and designated braced initializers
(`{1, 2, 3}`, `{.host = "a", .port = 80}`, `{[0] = 1, [2] = 3}`, compound
literals `(struct Point){.x = 1, .y = 2}`), `for`/`if`/`while`/`switch` headers,
C-style casts, `sizeof`/`_Alignof` operands, `__attribute__((...))` groups, and
preprocessor directives (`#include`, `#define`, `#if`, `#ifdef`, `#ifndef`,
`#elif`, `#else`, `#endif`, `#pragma`, `#undef`) into private layout plans
before lowering to `CodeNode::Layout`.

- **Coupled layout without automatic trailing commas**: Calls, function
  parameters, and braced initializers wrap one item per line with coupled
  delimiters and `TrailingCommaPolicy::Never` (forbidding trailing commas in
  `$for` loops as well). Explicit author-written trailing commas inside braced
  initializers preserve the trailing comma and force multiline layout. Braced
  initializer assignments with three or more items (and no explicit trailing
  comma or inner comments) reuse four-tier `= rhs` choice wrapping to match
  `clang-format` across column limits and indentation widths.
- **Preprocessor protection and `#include <...>` spacing**: Preprocessor lines
  starting with `#` disable layout wrapping completely so `#define` macros never
  emit bare newlines, while `#include <...>` suppresses inner angle spaces
  without enabling angle generics in ordinary C expressions (`a < b && c > d`).
- **Pointers, casts, and designators**: Chained postfix pointer declarators
  (`int** pp`, `int*** ppp`, `$T(ty)*** p`) keep stars tight to the type while
  preserving the space before the identifier; C-style casts attach tightly to
  unary operands (`(int)*ptr`, `(int)**pp`, `(int)-x`, `(void*)&x`, `(int)~bits`,
  `(bool)!flag`, `(int*)malloc(...)`) without disturbing binary expressions
  (`(a + b) * c`, `a * b`); designated `.field` initializers and variadic `...`
  parameters retain separating space after `,` while keeping `.field` tight.
- **C control flow and type blocks**: Semicolon-terminated `struct`/`union`/
  `enum` blocks retain `;`, `typedef struct ... { ... } Name;` and
  `struct S { ... } var;` keep trailing declarators attached to `}`,
  `do { ... } while (cond);` chains the trailing `while` clause onto `}`, and
  `switch` bodies dedent `case` / `default` labels (including stacked
  fallthrough labels, leading comments, braced `case N: { ... }` arms, and
  `$for`/`$if` arms) to the `switch` column (`IndentCaseLabels: false`).
- **Alignable deferred inline `$comment(...)`**: Inline `$comment(...)` lowers
  to an alignable deferred `LineSuffix` (`IgnoreWidth`; breaks enclosing
  delimited groups while staying inline on statements) so trailing comments
  align across statements, calls, initializers, and parameters.

The pinned `clang-format 23.1.8` oracle (`just clang-format-c`) checks
structured C declarations, typedefs, imports, quoted groups, control flow,
preprocessor directives, and inline comments as fixed points across 40, 60, 80,
and 100 columns and 4-space, 2-space, and tab indentation. As with Python,
JavaScript, TypeScript, Rust, and Go, opaque `$L` content, raw blocks, and
unstructured braces remain caller-owned escape hatches.

### C++ / C#

- **Postfix pointer (`Config*`)**: `*` span-adjacent to the preceding ident or generic close gets
  `PostfixStar` — no space before: `Config* p`, `std::vector<int>* p`.
- **Postfix reference (`auto&`)**: C++ only — `&` span-adjacent to the preceding ident or generic
  close gets `PostfixAmpersand` — no space before: `auto& x`, `std::vector<int>& r`.
- **Postfix nullable (`int?`)**: C# only — `?` span-adjacent to the preceding ident gets
  `PostfixQuestion` — no space before: `int? count`.

### Inline `$for` / `$if` Meta-Directives

`$for` and `$if` (with `$else_if`/`$else` chaining) now work inline — inside parenthesized
groups, array/dict literals, function arguments, and indented blocks. They no longer require
column-0 position. The parser produces `ParsedSplice` (no synthetic block delimiters) so inline
output splices cleanly without stray `{}` or `:`.

When a source line ends with continuation punctuation such as `=` or `|`, an inline
`$for`/`$if` on the next line remains part of the same statement. A plain newline before `$for`
still starts a statement-level meta-loop.

## Universal Heuristics (all languages)

These annotations fire regardless of `MacroLang` (language-gated annotations are listed above):

| Annotation | Pattern | Effect |
|---|---|---|
| `PathSepComplete` | `::` span-adjacent to left | Suppress space after (path: `std::fmt`) |
| `DoubleColonOp` | `::` NOT adjacent to left | Space before (Haskell: `fmap :: Type`) |
| `MethodCallColon` | `:` adjacent to both sides | Suppress space (Lua: `obj:method()`) |
| `ArrowOp` | `->` adjacent to left | Suppress space (member: `ptr->field`) |
| `PrefixOp` | `&`, `*`, `-` as prefix | Suppress space after (`&self`, `*ptr`) |
| `PostfixIncDec` | `++`/`--` after ident | Suppress space before (`i++`) |
| `SafeCallQ` | `?.` | Suppress space before (`x?.y`) |
| `MacroBang` | `!` after ident | Suppress space before (`println!()`) |
| `CallOpen` | `(`/`[` adjacent to ident | Suppress space (call: `f(x)`) |
| `DashFlag` | `-` adjacent to following ident/literal | Suppress space after (`-q`, `-avz`) |
| `DashSep` | `-` adjacent to both sides | Hyphenated word (`from-oci-layout`) |
| `SlashSep` | `/` adjacent to both sides | Path separator (`linux/amd64`) |

## Runtime Rewrite Passes

Block semantics are carried as `BlockIntent` nodes from both builder and macro
paths. Remaining runtime passes are local to each language:

| Language | Pass | Purpose | Applies to |
|---|---|---|---|
| Go | `rewrite_iife` | Fuse `}()` for closes with `BlockIntent::Function` | Builder API |
| Go | `rewrite_receive_op` | `<- ch` → `<-ch` | Literal/InlineLiteral text; builder API only (tokenizer handles `sigil_quote!`) |
| C++ | `rewrite_lambda_semicolon` | `}` → `};` for closes with `BlockIntent::Lambda` | Builder API |
| Lua | `rewrite_method_colon` | `obj: method()` → `obj:method()` | Literal/InlineLiteral text; builder API only (tokenizer handles `sigil_quote!`) |
| Haskell | `rewrite_dollar_spacing` | `$word` → `$ word` | Literal/InlineLiteral text; builder API only (tokenizer handles `sigil_quote!`) |
| OCaml | `strip_empty_block_close_newlines` | Drop redundant newline after empty `if`/`match`/`try` block close | Builder and macro paths |

Block delimiter selection no longer re-parses condition keywords at render
time. Language adapters match the carried `BlockIntent` locally; Bash and Zsh
own independent copies of their shell policy.

For `sigil_quote!` users, the tokenizer-level fixes mean correct output without runtime
patching. The runtime passes remain as safety nets for the builder API path.

## Adding MacroLang Support for a New Language

If your language has tokenizer conflicts that universal heuristics can't handle:

1. Add a variant to `MacroLang` and map its identifier in `MacroLang::parse()` in `macros/src/parse/lang.rs`
2. Add language-guarded annotation logic in `annotate_tokens()` in `macros/src/parse/annotate.rs`
3. If the fix is in spacing after a token, adjust `state.prev` assignment in `tokens_to_format_inner()` in `macros/src/parse/format.rs`
4. Add tests in `tests/<lang>/quote_edge_cases.rs`

All built-in languages are enumerated in `MacroLang`, while custom external languages fall back
to `Unaware` and use the universal heuristics.
