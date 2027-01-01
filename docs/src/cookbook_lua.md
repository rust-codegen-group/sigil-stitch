# Lua Cookbook

Practical, copy-paste-ready recipes for Lua code generation. For the full API of each spec type, see [Building Functions & Fields](functions_and_fields.md), [Building Types & Enums](types_and_enums.md), and [Files & Projects](files_and_projects.md).

The Lua adapter closes an `if` chain with one `end`. Its
`render_branch_transition()` omits the closer before `elseif` and `else`.
For Lua's dynamically typed code, use `CodeBlock` and `sigil_quote!` rather
than `TypeSpec`.

## Function

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::lua::Lua;
# fn main() {
let body = sigil_quote!(Lua {
    function greet(name) {
        return "Hello, "..name
    }
}).unwrap();

let file = FileSpec::builder_with("greeter.lua", Lua::new())
    .add_code(body)
    .build()
    .unwrap();
let output = file.render(80).unwrap();
# }
```

```lua
function greet(name)
  return "Hello, " .. name
end
```

## Module with require

Use `TypeName::importable` to track Lua `require()` imports. The module path is converted to a slash-separated path in the `require()` call.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::lua::Lua;
# fn main() {
let json = TypeName::importable("dkjson", "json");
let inspect = TypeName::importable("inspect", "inspect");

let mut cb = CodeBlock::builder();
cb.add_statement("-- %T %T", (json, inspect));
let block = cb.build().unwrap();

let file = FileSpec::builder_with("app.lua", Lua::new())
    .add_code(block)
    .build()
    .unwrap();
let output = file.render(80).unwrap();
# }
```

```lua
local json = require("dkjson")
local inspect = require("inspect")

-- json inspect
```

## Control flow with sigil_quote!

`sigil_quote!` supports `if/elseif/else`, `for/do`, `while/do`, and
`repeat { ... } until <cond>` blocks. Use `{` and `}` in the macro to delimit
bodies — `if`/`for`/`while`/`function` close with `end`, while `repeat` closes
with its `until` clause.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::lua::Lua;
# fn main() {
let block = sigil_quote!(Lua {
    if x > 0 then {
        return $S("positive")
    } elseif x < 0 then {
        return $S("negative")
    } else {
        return $S("zero")
    }
    repeat {
        x = x - 1
    } until x == 0
}).unwrap();

let file = FileSpec::builder_with("classify.lua", Lua::new())
    .add_code(block)
    .build()
    .unwrap();
let output = file.render(80).unwrap();
assert!(output.contains("until x == 0\n"));
# }
```

```lua
if x > 0 then
  return "positive"
elseif x < 0 then
  return "negative"
else
  return "zero"
end
repeat
  x = x - 1
until x == 0
```

## Table constructor with sigil_quote!

Table constructors stay literal after `=`, `return`, `,`, `#`, `or`, `and`, and
callable table-call targets (`foo { ... }`, `M.foo { ... }`, `obj:method { ... }`,
`M.foo(...) { ... }`). Single-line tables render with `{ ... }` padding and break
with `IfBroken` trailing commas when narrow; explicit newlines or explicit
trailing commas force multiline expansion.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::lua::Lua;
# fn main() {
let block = sigil_quote!(Lua {
    local user = {
        name = $S("Bob"),
        age = 42,
    }
    print(user.name)
}).unwrap();

let file = FileSpec::builder_with("user.lua", Lua::new())
    .add_code(block)
    .build()
    .unwrap();
let output = file.render(80).unwrap();
assert!(output.contains("local user = {\n  name = \"Bob\",\n  age = 42,\n}\n"));
# }
```

```lua
local user = {
  name = "Bob",
  age = 42,
}
print(user.name)
```

## Rust lexer notes (`--` comments and `//` floor division)

Because `sigil_quote!` parses tokens through Rust's lexer:

- Author Lua line comments with `$comment("...")` rather than bare `-- ...`
  (Rust lexes `--` as two minus tokens rather than a comment).
- Author Lua 5.3 integer floor division `//` with `$L("//")` (Rust lexes `//`
  as a Rust line comment and discards the remainder of the line):

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::lua::Lua;
# fn main() {
let block = sigil_quote!(Lua {
    $comment("Integer quotient");
    local q = total $L("//") page_size
}).unwrap();

let output = FileSpec::builder_with("math.lua", Lua::new())
    .add_code(block)
    .build()
    .unwrap()
    .render(80)
    .unwrap();
assert_eq!(output, "-- Integer quotient\nlocal q = total // page_size\n");
# }
```
