# OCaml Cookbook

Practical, copy-paste-ready recipes for OCaml code generation. For the full API of each spec type, see [Building Functions & Fields](functions_and_fields.md), [Building Types & Enums](types_and_enums.md), and [Files & Projects](files_and_projects.md).

## Record type

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("person", TypeKind::Struct)
    .doc("A person record.")
    .add_field(
        FieldSpec::builder("name", TypeName::primitive("string")).build().unwrap(),
    )
    .add_field(
        FieldSpec::builder("age", TypeName::primitive("int")).build().unwrap(),
    )
    .add_field(
        FieldSpec::builder("email", TypeName::primitive("string")).build().unwrap(),
    )
    .build()
    .unwrap();
# }
```

```ocaml
type person = { name : string; age : int; email : string }
(** A person record. *)
```

At narrow widths or when fields carry long documentation comments, the record wraps onto multiple lines with `{` kept on the `type ... =` line, trailing `;` on every field, and OCamldoc comments placed after each field (`name : string;  (** ... *)`).

## Function with curried params

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let body = CodeBlock::of("List.map f xs", ()).unwrap();

let fun = FunSpec::builder("transform")
    .add_param(ParameterSpec::new("f", TypeName::primitive("'a -> 'b")).unwrap())
    .add_param(ParameterSpec::new("xs", TypeName::primitive("'a list")).unwrap())
    .returns(vec![TypeName::primitive("'b list")])
    .body(body)
    .build()
    .unwrap();
# }
```

```ocaml
let transform (f : 'a -> 'b) (xs : 'a list) : 'b list = List.map f xs
```

When a signature overflows the configured line width, curried parameters wrap greedily at `+2x` indent (`break-fun-decl=wrap`, `break-colon=after`) and cascade the header break into the function body. Untyped parameters omit redundant parentheses (`let add a b = a + b`).

## Module block

OCaml modules are structurally different from types -- they can contain multiple types and values. Use the `OCaml::module_block` helper to build a `module Name = struct ... end` block as a raw `CodeBlock`.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::code_block::CodeBlock;
# use sigil_stitch::lang::ocaml::OCaml;
# use sigil_stitch::prelude::*;
# fn main() {
let mut inner = CodeBlock::builder();
inner.add_statement("let greeting = \"hello\"", ());
inner.add_statement("let farewell = \"goodbye\"", ());
let body = inner.build().unwrap();

let module = OCaml::module_block("MyModule", body).unwrap();
# }
```

```ocaml
module MyModule = struct
  let greeting = "hello"
  let farewell = "goodbye"
end
```

## Type alias

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("string_list", TypeKind::TypeAlias)
    .extends(TypeName::primitive("string list"))
    .build()
    .unwrap();
# }
```

```ocaml
type string_list = string list
```

## Pattern match

Pattern matching is built using `CodeBlock` control-flow methods. Use `begin_control_flow` for the outer binding and for the `match` expression — the OCaml backend's `Match` block intent automatically suppresses the block opener for `match ... with`.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::code_block::CodeBlock;
# use sigil_stitch::prelude::*;
# fn main() {
let mut b = CodeBlock::builder();
b.begin_control_flow("let describe color", ());
b.begin_control_flow("match color with", ());
b.add("| Red -> \"red\"", ());
b.add_line();
b.add("| Green -> \"green\"", ());
b.add_line();
b.add("| Blue -> \"blue\"", ());
b.add_line();
b.end_control_flow();
b.end_control_flow();
let block = b.build().unwrap();
# }
```

```ocaml
let describe color =
  match color with
    | Red -> "red"
    | Green -> "green"
    | Blue -> "blue"
```

## Structured `sigil_quote!(OCaml { ... })` and `ocamlformat` verification

`sigil_quote!(OCaml { ... })` distinguishes record literals and updates (`{ a = 1; b = 2 }`, `{ u with a = 2 }`) from DSL control-flow and module blocks (`module`, `module type`, `if`/`else if`/`else`, `for`, `while`, `match ... with`, `try`), pads operator sections (`( * )`, `( + )`, `( |> )`) to avoid unclosed `(*)` comment hazards, wraps lists (`[ ... ]`), arrays (`[| ... |]`, empty `[||]`), records, tuples (`(a, b)`), pipe chains (`|>`), `let ... = rhs [in]`, and `val name : a -> b` signatures, and dedents standalone `match`/`try` arms to `+0x` (`match-indent = 0`).

Structured OCaml output (both `.ml` implementations and `.mli` interfaces) is verified as a fixed point against pinned `ocamlformat 0.30.0` (`--profile=default`) across 45, 60, 80, and 100 columns via `just ocamlformat-ocaml`.
