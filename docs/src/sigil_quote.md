# sigil_quote! Macro

`sigil_quote!` lets you write target-language code inline and have it expand to
`CodeBlockBuilder` method calls at compile time. It's the recommended way to build
`CodeBlock`s when the structure is known ahead of time.

For background on the `%` format specifiers that `sigil_quote!` expands to, see
[Format Specifiers](format_specifiers.md). For a hands-on introduction, see
[Getting Started](getting_started.md).

## Basic Usage

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::typescript::TypeScript;
# fn main() {
let user_type = TypeName::importable_type("./models", "User");

let block = sigil_quote!(TypeScript {
    const user: $T(user_type) = await getUser($S("id"));
    if (!user) {
        throw new Error($S("not found"));
    }
    return user;
}).unwrap();
# }
```

The macro takes a language type followed by a braced body of target-language code.
It returns `Result<CodeBlock, SigilStitchError>`.

## Testing Quoted Fragments

Use `assert_quote!` for small exact snapshots of inline quoted code:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::{assert_quote, prelude::*};
# use sigil_stitch::lang::typescript::TypeScript;
# fn main() {
assert_quote!(TypeScript, {
    const x = 1;
}, "const x = 1;\n");
# }
```

Use `assert_rendered!` when the block is built separately, needs imports, or uses
a configured language instance:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::{assert_rendered, prelude::*};
# use sigil_stitch::lang::python::Python;
# fn main() {
let block = sigil_quote!(Python {
    print($S("hi"))
}).unwrap();

assert_rendered!(
    Python::new().with_indent("    "),
    block,
    "print(\"hi\")\n",
);
# }
```

Both helpers render through `FileSpec`, so import collection and language-specific
rendering match real files. Comparisons are exact: indentation, whitespace, and
final newlines are significant.

## Interpolation Markers

| Syntax | Specifier | Argument Type | Purpose |
|--------|-----------|---------------|---------|
| `$T(expr)` | `%T` | `TypeName` | Type reference, tracks imports |
| `$N(expr)` | `%N` | `impl ToString` | Name identifier |
| `$S(expr)` | `%S` | `impl ToString` | String literal (quoted in output) |
| `$V(expr)` | `%V` | `impl ToString` | Verbatim string (interpolation preserved) |
| `$L(expr)` | `%L` | `impl Into<Arg>` | Raw source, nested code, parsed fragment, or exact floating value |
| `$C(expr)` | `%L` | `CodeBlock` | Nested code block |
| `$W` | `%W` | (none) | Soft line-break point |
| `$>` | `%>` | (none) | Increase indent level |
| `$<` | `%<` | (none) | Decrease indent level |
| `$$` | `$` | (none) | Literal dollar sign |
| `$C_each(expr)` | — | `impl IntoIterator<Item: Into<CodeBlock>>` | Splice each code block from iterable |
| `$attr("text")` | — | `impl ToString` | Structural annotation (language-specific prefix/suffix) |
| `$T_join(sep, iter)` | `%T` | separator + `impl IntoIterator<Item: TypeName>` | Type name join with per-item import tracking |
| `$if(cond) { ... }` | — | Rust expression | Meta-conditional (runtime codegen control) |
| `$for(pat in expr) { ... }` | — | Rust pattern + iterable | Meta-loop (emit body per iteration) |
| `$for(pat in expr; separator = expr, trailing = bool) { ... }` | — | Rust pattern + iterable + options | Meta-loop with separator control |
| `$let(binding);` | — | Rust `let` binding | Rust-level variable binding inside macro body |
| `$join(sep, iter)` | `%L` | separator + `impl IntoIterator<Item: ToString>` | Separator-joined list |
| `$+` | — | (none) | Line continuation (suppress line-break split) |

### Types (`$T`)

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let user_type = TypeName::importable_type("./models", "User");
let block = sigil_quote!(TypeScript {
    const user: $T(user_type) = getUser();
}).unwrap();
// Expands to: __sigil_builder.add_statement("const user: %T = getUser()", (user_type,));
// The import collector picks up User and generates: import type { User } from './models'
# }
```

`$T` accepts a complete `TypeName`, including `Parameter`, `Application`, and
`Callable`. It preserves the value as a structured type reference; it does not
render it to a string inside the macro. The selected language lowers that value
before import collection, so nested and language-derived imports remain visible.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), SigilStitchError> {
let input = TypeName::application(
    TypeName::importable_type("./models", "Box"),
    vec![TypeArgument::Single(TypeName::parameter("T"))],
);
let handler = TypeName::callable(
    vec![CallableParam::Single {
        name: Some("value".into()),
        type_name: input,
        presence: CallableParamPresence::Optional,
    }],vec![
    TypeName::importable_type("./results", "Result"),
]);
let block = sigil_quote!(TypeScript {
    type Handler<T> = $T(handler);
})?;
let output = FileSpec::builder("handler.ts").add_code(block).build()?.render(80)?;
assert!(output.contains("type Handler<T> = (value?: Box<T>) => Result;"));
assert!(output.contains("import type { Box } from './models'"));
assert!(output.contains("import type { Result } from './results'"));
# Ok(())
# }
```

The same entry point accepts complete C++ application expansion patterns and
Haskell indexed applications. Their spelling and representability belong to
the selected language, not the macro. A successful `sigil_quote!` call builds a
source block; unsupported type intent still returns `SigilStitchError` when
that block is prepared for rendering. See [TypeName](type_name.md).

### Names (`$N`)

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let var_name = "myVariable";
let block = sigil_quote!(TypeScript {
    const $N(var_name) = 42;
}).unwrap();
// Output: const myVariable = 42;
# }
```

`$N` escapes keywords even after a dot. For a JavaScript or TypeScript
property key use `row[$S(key)]` so `class` does not turn into `class_`.
See [Reading a property by key](format_specifiers.md#reading-a-property-by-key).

### String Literals (`$S`)

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let block = sigil_quote!(TypeScript {
    console.log($S("hello world"));
}).unwrap();
// Output: console.log('hello world');  (TypeScript uses single quotes)
# }
```

### Verbatim Strings (`$V`)

Emits a string with minimal escaping — interpolation sigils are preserved. Use this when generating code that uses the target language's string interpolation. In `Bash` and `Zsh`, `$V` is pure passthrough (no automatic quotes), so include shell quotes inside the string when needed.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let block = sigil_quote!(Bash {
    echo $V("\"$HOME/.config\"")
}).unwrap();
// Output: echo "$HOME/.config"
// (Compare with $S which would produce: echo "\$HOME/.config")
# }
```

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let block = sigil_quote!(TypeScript {
    const greeting = $V("Hello, ${name}!");
}).unwrap();
// Output: const greeting = `Hello, ${name}!`;
# }
```

Complex shell patterns — braced defaults, command substitution, arithmetic:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let block = sigil_quote!(Bash {
    local config_dir=$V("\"${XDG_CONFIG_HOME:-$HOME/.config}\"")
    local version=$V("\"$(cat ${PROJECT_ROOT}/VERSION)\"")
    local next_port=$V("\"$((BASE_PORT + ${#services[@]}))\"")
    echo $V("\"Deploying ${APP_NAME} v${version} (PID=$$)\"")
}).unwrap();
// Output:
//   local config_dir="${XDG_CONFIG_HOME:-$HOME/.config}"
//   local version="$(cat ${PROJECT_ROOT}/VERSION)"
//   local next_port="$((BASE_PORT + ${#services[@]}))"
//   echo "Deploying ${APP_NAME} v${version} (PID=$$)"
# }
```

#### `@{expr}` interpolation

Embed Rust expressions inside direct ordinary or raw `$V` and `$L` string
literals with `@{expr}`. The macro decodes the Rust literal, parses each embedded
expression at compile time, and emits code that evaluates the expressions at
runtime. The remaining text passes through for the target language:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let registry = "ghcr.io/myorg";
let app = "api";
let block = sigil_quote!(Bash {
    docker push $V("@{registry}/@{app}:${TAG}")
}).unwrap();
// Output: docker push ghcr.io/myorg/api:${TAG}
# }
```

Use `$V` when the output should be wrapped in the target language's string delimiter; use `$L` when you need plain unwrapped text (e.g., type expressions, switch headers).

Raw literals are useful when an embedded expression itself contains strings or
braces:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let value = 7;
let block = sigil_quote!(TypeScript {
    const rendered = $V(r#"@{format!("}} {}", { let x = value; x })}"#);
}).unwrap();
# }
```

Use `@@` to emit a literal `@`. Bare `@` not followed by `{` passes through
unchanged. Empty, malformed, and unclosed interpolation groups are compile
errors; diagnostics identify the marker and decoded-literal byte offset. When
independent errors occur in one invocation, the macro reports all errors it can
reach at reliable statement or interpolation boundaries.

Only a directly authored string literal is scanned. A dynamic expression such
as `$V(make_template())`, or a parenthesized literal expression, is evaluated
normally and its resulting text is never parsed as Rust source by the macro.

### Literals (`$L`)

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let default_val = "0";
let block = sigil_quote!(TypeScript {
    const count = $L(default_val);
}).unwrap();
// Output: const count = 0;
# }
```

`$L(FloatValue::from_f64(value))` retains an exact floating value until the file
or renderer's selected language constructs it during source preparation. The
macro's language tag does not pre-lower that value. Rust currently supports the
operation; other built-in targets reject it at render time. See
[Floating Values](float_values.md). `$C` remains a block splice, not a scalar slot.

`$L` can also splice structured code via `CodeBlock` or `CodeFragment`. Use
`CodeFragment` when the snippet contains format markers such as `%>` / `%<` and
must carry indentation state instead of rendering those markers as text:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::python::Python;
# use sigil_stitch::spec::file_spec::FileSpec;
# fn main() {
let early_return = CodeFragment::of("if enabled:\n%>return value%<", ()).unwrap();

let block = sigil_quote!(Python {
    def choose(enabled: bool, value: str) -> str: {
        $L(early_return)
        return "fallback"
    }
}).unwrap();

let output = FileSpec::builder_with("demo.py", Python::new())
    .add_code(block)
    .build()
    .unwrap()
    .render(80)
    .unwrap();

assert!(output.contains("if enabled:\n        return value"));
# }
```

The value produced by `$L` is not reparsed as a target format string. A literal
containing `%>` or `%<` therefore fails with `UnresolvedIndentMarker`; wrap that
snippet in `CodeFragment::of` when the markers are intended to control
indentation. Direct Rust string literals are still inspected for the distinct
`@{expr}` syntax described above.

`CodeFragment` must have balanced indentation markers. Write `%>...%<` inside the
fragment, not `%>...` with the expectation that the caller will dedent later.

### Nested Code Blocks (`$C`)

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let inner = CodeBlock::of("doSomething()", ()).unwrap();
let block = sigil_quote!(TypeScript {
    $C(inner);
}).unwrap();
// Output: doSomething();
# }
```

Nested blocks compose at their insertion point. A trailing newline from the
nested block is shared with the surrounding line instead of being repeated;
when the surrounding syntax continues inline, it does not appear before the
next token. Explicit blank lines in the outer quote remain blank lines.

### Dollar Escape (`$$`)

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let block = sigil_quote!(TypeScript {
    const price = $$100;
}).unwrap();
// Output contains: $ 100
// Note: the tokenizer inserts a space between $ and 100
# }
```

## Statement Rules

The macro classifies each line based on how it ends:

### Semicolons: `add_statement()`

Lines ending with `;` become statement calls (the renderer adds the language's
statement terminator):

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(TypeScript {
    const x = 1;        // -> add_statement("const x = 1", ())
    const y = x + 1;    // -> add_statement("const y = x + 1", ())
})?;
# Ok(())
# }
```

### Brace Groups: Control Flow

Lines ending with `{ ... }` (without a trailing `;`) become control flow:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(TypeScript {
    if (x > 0) {            // -> begin_control_flow_with_intent(If, "if(x > 0)", ())
        return true;         // -> add_statement("return true", ())
    }                        // -> end_control_flow()
})?;
# Ok(())
# }
```

### Object Literals vs Control Flow

A `{ ... }` followed by `;` is treated as part of a statement, not control flow.
This is how the macro distinguishes object literals:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(TypeScript {
    const config = { timeout: 5000 };    // statement (has trailing ;)
    if (ready) {                          // control flow (no trailing ;)
        start();
    }
})?;
# Ok(())
# }
```

In `JavaScript` and `TypeScript`, recognized object literals, array literals,
destructuring patterns, calls, parameter lists, and (in TypeScript) generic
lists emit structured layout groups that format cleanly across narrow and wide
render widths (matching `oxfmt 0.85.0` defaults, including `{ timeout: 5000 }`
spaces inside object braces, single-object call hugging such as
`createClient({ ... })`, and single destructured parameter hugging such as
`function connect({ host, port })`). Mapped types, type literals with
semicolons, and groups with explicit `$W` markers stay conservatively
unstructured.

### Blank Lines: `add_line()`

Blank lines in the macro body insert visual separators:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(TypeScript {
    const a = 1;

    const b = 2;    // blank line above becomes add_line()
})?;
# Ok(())
# }
```

### Comments: `$comment(expr)`

Rust's proc macro tokenizer strips `//` comments, so they're invisible to the macro.
Use `$comment()` instead. The argument can be any Rust expression that evaluates to
something displayable — a string literal, a variable, `format!(...)`, or any type
implementing `ToString`.

**Statement-level comments** appear at the start of a line:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(TypeScript {
    $comment("Initialize the connection pool");
    const pool = createPool();
})?;
// Output:
// // Initialize the connection pool
// const pool = createPool();
# Ok(())
# }
```

**Dynamic expressions** work as the argument:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let msg = "Initialize the connection pool";
sigil_quote!(TypeScript {
    $comment(msg);
    const pool = createPool();
})?;
# Ok(())
# }
```

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let name = "Foo";
sigil_quote!(TypeScript {
    $comment(format!("Class: {name}"));
    const x = 0;
})?;
# Ok(())
# }
```

**Inline comments** appear after a statement or inside a delimited list on the same line:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let msg = "cleanup";
sigil_quote!(TypeScript {
    doStuff($S("x")) $comment(msg)
})?;
// Output: doStuff('x') // cleanup
# Ok(())
# }
```

In `JavaScript`, `TypeScript`, `Python`, `Rust`, `Go`, `C`, `Cpp`, `Java`, `Lua`, `Ruby`, `Swift`, `Kotlin`, `Scala`, `CSharp`, `Dart`, `Bash`, `Zsh`, and `Php`, inline `$comment(...)` emits a
deferred line suffix (`LineSuffix`), so statement terminators and list
separators land before the comment without drifting onto the next line:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::typescript::TypeScript;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let block = sigil_quote!(TypeScript {
    const result = computeValue(firstArg, secondArg) $comment("kept after semicolon");
    const config = { host: $S("localhost"), $comment("primary host") port: 8080 };
})?;
let rendered = FileSpec::builder_with("comments.ts", TypeScript::new())
    .add_code(block)
    .build()?
    .render(80)?;
assert!(rendered.contains("computeValue(firstArg, secondArg); // kept after semicolon"));
assert!(rendered.contains("  host: 'localhost', // primary host\n  port: 8080,"));
# Ok(())
# }
```

Both `f(a, $comment("A") b)` and `f(a $comment("A"), b)` attach `// A` (or
`# A` in Python/Ruby; `-- A` in Lua) to `a,` and break the enclosing list cleanly;
in Bash and Zsh space-separated arrays (`ITEMS=(a $comment("A") b)`), `# A`
attaches to `a` and breaks the enclosing array cleanly without commas.
Statement-end comments in JavaScript, TypeScript, Rust, Go, C, C++, Java, Lua,
Ruby, Swift, Kotlin, Scala, C#, Dart, Bash, Zsh, and PHP do not charge against the preceding code width; Swift uses a
two-space separator (`spacesBeforeEndOfLineComments: 2`), while in Go, inline
comments align in columns across adjacent statements, calls, composite literals,
type arguments, and paren-block entries while staying single-space separated in
function/type-parameter/return lists; in C, C++, Bash, and Zsh, inline comments align across
adjacent lines at the same indent level (matching `clang-format` and `shfmt`); in Python,
`# type: ignore` and `# noqa` pragmas ignore width while ordinary inline
comments count toward the line width.

#### `@{expr}` interpolation

Embed Rust expressions inside `$comment` string literals with `@{expr}`. These are
resolved at compile time:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let name = "World";
sigil_quote!(TypeScript {
    $comment("Hello @{name}");
    const x = 0;
})?;
// Output: // Hello World
# Ok(())
# }
```

`@{...}` interpolation also works in inline comments:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let count = 42;
sigil_quote!(TypeScript {
    doStuff() $comment("processed @{count} items")
})?;
// Output: doStuff() // processed 42 items
# Ok(())
# }
```

Use `@@` to emit a literal `@`:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(TypeScript {
    $comment("user@@host");
})?;
// Output: // user@host
# Ok(())
# }
```

An optional trailing `;` after `$comment(...)` is consumed silently and does not
affect the output.

### Annotations (`$attr`)

`$attr("text")` emits a structural annotation/attribute rendered with the
selected target's delimiters. The annotation name remains structured until
rendering: `$attr("override")` becomes `@override` in TypeScript/Java,
`#[override]` in Rust, or `[[override]]` in C++.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(TypeScript {
    $attr("injectable()");
    class MyService {}
})?;
// Output:
// @injectable()
// class MyService {}
# Ok(())
# }
```

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::rust::Rust;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(Rust {
    $attr("derive(Debug, Clone, Serialize, Deserialize)");
    struct Config {}
})?;
// Output:
// #[derive(Debug, Clone, Serialize, Deserialize)]
// struct Config {}
# Ok(())
# }
```

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::cpp::Cpp;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(Cpp {
    $attr("nodiscard");
    Result compute();
})?;
// Output: [[nodiscard]] Result compute();
# Ok(())
# }
```

Each language renders the attribute via `render_attribute()`. Stacking
multiple `$attr` lines is common:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(TypeScript {
    $attr("injectable()");
    $attr("singleton()");
    class AppService {}
})?;
// Output:
// @injectable()
// @singleton()
// class AppService {}
# Ok(())
# }
```

`$attr` works inside `$if` blocks for conditional annotations:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::rust::Rust;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let needs_serde = true;
sigil_quote!(Rust {
    $attr("derive(Debug, Clone)");
    $if(needs_serde) {
        $attr("serde(rename_all = \"camelCase\")");
    }
    struct Config {}
})?;
# Ok(())
# }
```

## Control Flow

### if / else / else if

The macro detects `else`, `else if`, `elif`, `elseif`, and `elsif` chains after closing braces:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(TypeScript {
    if (x > 0) {
        return 1;
    } else if (x < 0) {
        return -1;
    } else {
        return 0;
    }
})?;
# Ok(())
# }
```

This expands to:
```rust,ignore
__sigil_builder.begin_control_flow_with_intent(
    ::sigil_stitch::code_node::BlockIntent::If,
    "if(x > 0)",
    (),
);
__sigil_builder.add_statement("return 1", ());
__sigil_builder.next_control_flow_with_intent(
    ::sigil_stitch::code_node::BlockIntent::ElseIf,
    "else if(x < 0)",
    (),
);
__sigil_builder.add_statement("return - 1", ());
__sigil_builder.next_control_flow_with_intent(
    ::sigil_stitch::code_node::BlockIntent::Else,
    "else",
    (),
);
__sigil_builder.add_statement("return 0", ());
__sigil_builder.end_control_flow();
```

### for / while / try-catch

Any tokens followed by `{ ... }` are treated as control flow:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(TypeScript {
    for (const item of items) {
        process(item);
    }
})?;
# Ok(())
# }
```

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(TypeScript {
    try {
        riskyOperation();
    } catch (e) {
        handleError(e);
    }
})?;
# Ok(())
# }
```

### Nested Control Flow

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(TypeScript {
    if (users.length > 0) {
        for (const user of users) {
            if (user.active) {
                process(user);
            }
        }
    }
})?;
# Ok(())
# }
```

### Interpolation in Conditions

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let error_type = TypeName::importable_type("./errors", "NotFoundError");
sigil_quote!(TypeScript {
    if (!user) {
        throw new $T(error_type)($S("not found"));
    }
})?;
# Ok(())
# }
```

## Context-Aware Block Delimiters

The parser classifies each `{ ... }` header into a language-neutral
`BlockIntent`. The selected adapter maps that intent through complete
`render_block_open()`, `render_block_close()`, and
`render_branch_transition()` operations. For example, Bash maps `if` to
`then`/`fi` and `for` to `do`/`done`, while Haskell
maps `class` to `where`:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::haskell::Haskell;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
// Haskell type class — Class intent renders " where"
sigil_quote!(Haskell {
    class Functor f {
        fmap :: (a -> b) -> f a -> f b;
    }
})?;
// Output: class Functor f where
//             fmap :: (a -> b) -> f a -> f b
# Ok(())
# }
```

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::ocaml::OCaml;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
// OCaml module — Module intent renders " = struct"
sigil_quote!(OCaml {
    module Foo {
        let x = 42;
    }
})?;
// Output: module Foo = struct
//             let x = 42
# Ok(())
# }
```

Bash and Zsh map control-flow keywords to their shell delimiters:

| Condition | Open | Close |
|-----------|------|-------|
| `if ...` | `; then` | `fi` |
| `elif ...` | `; then` | `""` |
| `else` | `""` | `""` |
| `for ...` | `; do` | `done` |
| `while ...` | `; do` | `done` |
| `until ...` | `; do` | `done` |
| `select ...` | `; do` | `done` |
| `case ... in` | `""` | `esac` |
| `foo()` / `function ...` | ` {` | `}` |
| `{ ... }` (standalone command group) | `{` | `}` |

Lua similarly maps `if` → `then`/`end` and `for`/`while` → `do`/`end`.

## Manual Indent / Dedent (`$>` / `$<`)

Use `$>` and `$<` as standalone directives to control indent level without
control flow blocks:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::typescript::TypeScript;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(TypeScript {
    namespace Foo {
    $>
    const x = 1;
    const y = 2;
    $<
    }
})?;
// Output:
// namespace Foo {
//     const x = 1;
//     const y = 2;
// }
# Ok(())
# }
```

These map to the `%>` and `%<` format specifiers in `CodeBlockBuilder`.

## Splicing Code Block Iterables (`$C_each`)

`$C_each(expr)` iterates over a collection of `CodeBlock` values and splices each
one into the builder sequentially. It must appear at the start of a line.

Declaration specs continue to own generic bindings, kinds, and complete
declaration intent. Emit a spec with the same language used for the surrounding
source, propagate its error, then splice its structured output. For example,
a closed sum may lower to several blocks, so use `$C_each` rather than assuming
one declaration:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
use sigil_stitch::lang::haskell::Haskell;
# fn main() -> Result<(), SigilStitchError> {
let outcome = ClosedSumSpec::builder("Outcome")
    .add_generic_param(GenericParamSpec::single("a")?)
    .add_case(ClosedSumCaseSpec::positional("Value", vec![TypeName::parameter("a")])?)
    .build()?;
let blocks = outcome.emit(&Haskell::new())?;
let block = sigil_quote!(Haskell { $C_each(blocks) })?;
let output = FileSpec::builder("outcome.hs").add_code(block).build()?.render(80)?;
assert!(output.contains("data Outcome a ="));
assert!(output.contains("Value a"));
# Ok(())
# }
```

For one emitted block, `$C` or `$L` also preserves its type references. Do not
render a spec to a string before splicing it: that would lose structured
references needed for later import collection and alias resolution.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::typescript::TypeScript;
# fn main() {
# let fields = vec!["name", "age"];
let blocks: Vec<CodeBlock> = fields
    .iter()
    .map(|f| CodeBlock::of(&format!("this.{f} = null"), ()).unwrap())
    .collect();

let _ = sigil_quote!(TypeScript {
    $C_each(blocks);
});
// Output:
// this.name = null;
// this.age = null;
# }
```

Each item in the iterable is converted via `Into<CodeBlock>`, so you can pass any
type that implements the conversion. An optional trailing `;` after `$C_each(expr)`
is consumed silently.

`$C_each` is newline-aware: blocks that already end with a newline (e.g., from
`add_statement`) are spliced as-is, while blocks that don't (e.g., from
`CodeBlock::of`) get an automatic line break appended. This prevents double blank
lines when splicing statement-built blocks.

## Meta-Conditionals (`$if` / `$else_if` / `$else`)

Meta-conditionals control which builder calls are emitted **at Rust runtime**, as
opposed to target-language `if`/`else` which emits control flow in the generated
code. Use them when the structure of the output depends on a Rust-side condition.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let include_debug = true;

sigil_quote!(TypeScript {
    const x = 1;
    $if(include_debug) {
        console.log($S("debug: x ="), x);
    }
})?;
// When include_debug is true, output includes the console.log line.
// When false, it's omitted entirely.
# Ok(())
# }
```

### `$else_if` and `$else`

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let mode = "production";

sigil_quote!(TypeScript {
    $if(mode == "debug") {
        console.log($S("debug mode"));
    } $else_if(mode == "test") {
        console.log($S("test mode"));
    } $else {
        console.log($S("production mode"));
    }
})?;
# Ok(())
# }
```

The conditions are arbitrary Rust expressions evaluated at runtime. The braces
delimit which `sigil_quote!` statements are conditionally included — they do **not**
produce target-language block syntax.

### Nesting with Target-Language Control Flow

Meta-conditionals can wrap target-language control flow and vice versa:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let use_guard = true;

sigil_quote!(TypeScript {
    $if(use_guard) {
        if (!user) {
            throw new Error($S("unauthorized"));
        }
    }
})?;
# Ok(())
# }
```

## Meta-Loops (`$for`)

`$for` iterates over a Rust collection at compile time, emitting the body statements
once per iteration. Like `$if`, it controls **which builder calls are made** — it
does not produce target-language loop syntax.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let fields = ["name", "class", "class_"];

sigil_quote!(TypeScript {
    $for(f in &fields) {
        this[$S(*f)] = null;
    }
})?;
// Output:
// this['name'] = null;
// this['class'] = null;
// this['class_'] = null;
# Ok(())
# }
```

### Loop Separators

`$for` can insert a separator between emitted iterations. This is useful when
each iteration emits a complete chunk and the spacing between chunks should be
owned by the loop, not repeated inside each body:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let handlers = vec!["createUser", "updateUser"];

sigil_quote!(TypeScript {
    $for(handler in &handlers; separator = "\n") {
        export function $N(*handler)() {
            return runHandler($S(*handler));
        }
    }
})?;
// Output:
// export function createUser() {
//     return runHandler('createUser');
// }
//
// export function updateUser() {
//     return runHandler('updateUser');
// }
# Ok(())
# }
```

Inline `$for` acts like a join expression: the surrounding statement layout is
preserved, and the separator is inserted between inline fragments. This is useful
when later items need a continuation prefix:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let name = "Pet";
let members = vec![
    TypeName::primitive("Cat"),
    TypeName::primitive("Dog"),
    TypeName::primitive("null"),
];

sigil_quote!(TypeScript {
    export type $N(name) =
      $for(member in &members; separator = "\n| ") { $T((*member).clone()) };
})?;
// Output:
// export type Pet =
//   Cat
// | Dog
// | null;
# Ok(())
# }
```

The same pattern works for constructor-style continuations in non-brace
languages:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let variants = vec!["Cat", "Dog", "Fish"];

sigil_quote!(Haskell {
    data Pet =
      $for(variant in &variants; separator = "\n  | ") { $N(*variant) }
})?;
// Output:
// data Pet =
//   Cat
//   | Dog
//   | Fish
# Ok(())
# }
```

Use `trailing = true` only when you really want the same separator after the
last emitted iteration. Empty loops emit neither separators nor trailing
separators. For Python's structured literal-separator path, this behavior
requires the delimiter and inline loop to be on one physical input line; an
explicitly multiline delimiter preserves caller-owned layout instead.

Use `$join(sep, iter)` when each item is just a value that can be converted to
text. Use inline `$for(...; separator = ...)` when each item is a fragment that
needs interpolation markers like `$T` / `$N` / `$S`. Use statement `$for` when
each iteration emits structured code: multiple statements, comments, attributes,
or nested `$if`.

Outside the Python structured literal-separator path described below, the
separator is a Rust expression. It is converted to a string and inserted via
`%L`, so `format!(...)` works too. Statement `$for` bodies already emit their
normal trailing newline, so start a statement-loop separator with text unless you
intentionally want a blank line:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let rows = vec![("a", "1"), ("b", "2")];
let sep = "// next row\n";

sigil_quote!(TypeScript {
    $for((name, value) in &rows; separator = sep) {
        export const $N(*name) = $L(*value);
    }
})?;
// Output:
// export const a = 1;
// // next row
// export const b = 2;
# Ok(())
# }
```

For Python structured output, use the literal separator `", "` for a
comma-separated inline `$for` when you want the generated call/list to remain
Ruff-compatible. The structured path recognizes this parser-visible literal
when the loop supplies the delimiter's complete item sequence and the
input delimiter is not explicitly multiline; mixed static and dynamic items,
or a runtime variable that happens to contain `", "`, remain verbatim. Other
runtime separator expressions are caller-owned text and are not reinterpreted
as Python comma layout.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::python::Python;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let names = vec!["first", "second"];
sigil_quote!(Python {
    result = function($for(name in &names; separator = ", ") { $N(*name) })
})?;
// A multi-item call can use Ruff's broken magic-comma layout at a narrow width.
# Ok(())
# }
```

Any Rust `for` pattern works:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let entries = vec![("x", "number"), ("y", "string")];

sigil_quote!(TypeScript {
    $for((name, ty) in &entries) {
        let $N(*name): $L(*ty);
    }
})?;
// Output:
// let x: number;
// let y: string;
# Ok(())
# }
```

### Nesting

`$for` can nest inside `$if` and vice versa, and can contain target-language
control flow:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let variants = vec!["A", "B", "C"];

sigil_quote!(TypeScript {
    $for(v in &variants) {
        case $S(*v):
            return $S(*v);
    }
})?;
# Ok(())
# }
```

### Combining with Interpolation Markers

All interpolation markers (`$T`, `$N`, `$S`, `$L`, `$C`, `$W`, `$join`) work
inside `$for` bodies, and the loop variable is in scope:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::typescript::TypeScript;
# fn get_types() -> Vec<TypeName> { vec![TypeName::primitive("User")] }
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let types: Vec<TypeName> = get_types();

sigil_quote!(TypeScript {
    $for(t in &types) {
        import type { $T(t.clone()) };
    }
})?;
# Ok(())
# }
```

### Inline Expressions

`$for` and `$if` also work **inline** — inside parenthesized groups, array
literals, object literals, and function arguments. They no longer need to be
at column 0:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let items = vec!["hostname", "platform", "arch"];

sigil_quote!(TypeScript {
    const defaultKeys = [$for(item in &items) { $S(*item), }];
})?;
// Output: const defaultKeys = ['hostname', 'platform', 'arch'];
# Ok(())
# }
```

Inline `$for` supports the same separator options, which is useful when the loop
body is still structured but the result belongs inside a larger expression:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let items = vec!["hostname", "platform", "arch"];

sigil_quote!(TypeScript {
    const defaultKeys = [$for(item in &items; separator = ", ") { $S(*item) }];
})?;
// Output: const defaultKeys = ['hostname', 'platform', 'arch'];
# Ok(())
# }
```

Separators are often clearer than writing punctuation inside the loop body when
the fragments are function arguments:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let handlers = vec!["createUser", "updateUser", "deleteUser"];

sigil_quote!(TypeScript {
    registerHandlers($for(handler in &handlers; separator = ", ") { $N(*handler) });
})?;
// Output: registerHandlers(createUser, updateUser, deleteUser);
# Ok(())
# }
```

If the iterable is empty, inline `$for` emits no body and no separators:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let items: Vec<&str> = vec![];

sigil_quote!(TypeScript {
    const defaultKeys = [$for(item in &items; separator = ", ") { $S(*item) }];
})?;
// Output: const defaultKeys = [];
# Ok(())
# }
```

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let is_admin = true;

sigil_quote!(TypeScript {
    setPermissions($if(is_admin) { "read-write" } $else { "read-only" });
})?;
// Output: setPermissions("read-write");
# Ok(())
# }
```

The `$if` / `$else_if` / `$else` chain also works inline:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let level: u32 = 2;

sigil_quote!(TypeScript {
    const label = $if(level == 0) { "trace" } $else_if(level == 1) { "debug" } $else { "info" };
})?;
// Output: const label = "info";
# Ok(())
# }
```

Inline meta-directives produce `ParsedSplice` output — the body is spliced
directly into place without synthetic block delimiters. This means no stray
`{}` in C-like languages and no stray `:` in Python.

## Meta-Bindings (`$let`)

`$let` introduces a Rust-level `let` binding inside the macro body. It emits a
real `let` statement in the generated Rust code, making it possible to compute
intermediate values — including fallible expressions with `?` — inside `$for` and
`$if` bodies.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let fields = vec![("name", "String"), ("age", "u32")];

sigil_quote!(TypeScript {
    $for((name, ty) in &fields) {
        $let(upper = name.to_uppercase());
        const $N(upper): $L(*ty);
    }
})?;
// Output:
// const NAME: String;
// const AGE: u32;
# Ok(())
# }
```

### Syntax

The content between the parentheses is emitted verbatim as `let <content>;`.
All Rust `let` forms work:

```rust,ignore
$let(x = expr);                // simple binding
$let(x: Type = expr);          // with type annotation
$let((a, b) = pair);           // destructuring
$let(mut x = 0);               // mutable binding
```

### Fallible Expressions (`?`)

The primary motivation for `$let` is supporting the `?` operator inside `$for`
bodies. Since `sigil_quote!` expands to a plain block (not a closure), `?`
propagates to the enclosing function:

```rust,ignore
fn emit_enum(en: &Enum) -> Option<FileSpec> {
    let block = sigil_quote!(Rust {
        $for(v in &en.values) {
            $let(s = v.value.as_str()?);
            $let(variant = s.to_pascal_case());
            $if(&variant != s) {
                #[serde(rename = $S(s))]
            }
            $L(format!("{variant},"))
        }
    }).ok()?;
    // ...
}
```

Note that `?` also works directly inside interpolation expressions without
`$let` — use `$let` only when you need to bind the result for reuse:

```rust,ignore
// Simple case: ? inside $L() works without $let
$for(v in &values) {
    $L(format!("{},", v.as_str()?.to_pascal_case()))
}
```

## Separator-Joined Lists (`$join`)

`$join(sep, iter)` joins the string representations of an iterable's items with
a separator. It expands to a `%L` specifier internally.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let items = vec!["a", "b", "c"];

sigil_quote!(TypeScript {
    const values = [$join(", ", items)];
})?;
// Output: const values = [a, b, c];
# Ok(())
# }
```

The separator is any Rust expression that evaluates to something accepted by
`Vec<String>::join()` (typically a `&str`). Each item is converted via `ToString`.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let fields = vec!["name", "age", "email"];
let assignments: Vec<String> = fields.iter().map(|f| format!("this.{f} = {f}")).collect();

sigil_quote!(TypeScript {
    $join(";\n", assignments)
})?;
// Output:
// this.name = name;
// this.age = age;
// this.email = email
# Ok(())
# }
```

### Type Join (`$T_join`)

`$T_join(sep, iter)` joins `TypeName` items with a separator, tracking imports for
each item. Unlike `$join` (which calls `.to_string()` on each element), `$T_join`
uses `%T` slots so every type in the join contributes its import to the file.

Items may be complete applications or callables, not just simple names. Nested
types retain their imports and participate in the file's ordinary alias
resolution. The separator is caller-supplied target syntax: `$T_join` does not
turn its items into generic bindings, callable slots, or expansion segments.
Represent those semantics inside a complete `TypeName` instead.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let types = vec![
    TypeName::importable_type("./models", "User"),
    TypeName::importable_type("./models", "Admin"),
    TypeName::primitive("null"),
];
sigil_quote!(TypeScript {
    export type Actor = $T_join(" | ", &types);
})?;
// Output: export type Actor = User | Admin | null;
// Imports: import type { Admin, User } from './models'
# Ok(())
# }
```

The separator can be any string — `" | "` for TypeScript unions, `" & "` for
intersections, `" + "` for Rust trait bounds, `"\n"` for Go interface embedding:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::rust::Rust;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let traits = vec![
    TypeName::importable_type("./traits", "Serializable"),
    TypeName::importable_type("./traits", "Cloneable"),
];
sigil_quote!(Rust {
    fn process(stream: &mut (dyn $T_join(" + ", &traits))) {}
})?;
// Output: fn process(stream: &mut (dyn Serializable + Cloneable)) {}
# Ok(())
# }
```

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::go::Go;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let ifaces = vec![
    TypeName::importable_type("./io", "Reader"),
    TypeName::importable_type("./io", "Writer"),
];
sigil_quote!(Go {
    type FileOps interface {
        $T_join("\n", &ifaces)
    }
})?;
// Output:
// type FileOps interface {
//     Reader
//     Writer
// }
# Ok(())
# }
```

## Line Continuation (`$+`)

`sigil_quote!` splits statements on line breaks — each source line becomes a
separate statement in the generated code. This works well for languages like
Kotlin and Python where each line is typically a statement.

For expressions that span multiple lines (common in Haskell, OCaml, or long
function calls), place `$+` at the end of a line to suppress the split and
continue the statement on the next line:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::haskell::Haskell;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(Haskell {
    mapM_ $+
        putStrLn $+
        items
})?;
// Output: mapM_ putStrLn items
# Ok(())
# }
```

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::kotlin::Kotlin;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(Kotlin {
    val result = someFunction( $+
        arg1, arg2);
})?;
// Output: val result = someFunction(arg1, arg2);
# Ok(())
# }
```

Without `$+`, each source line becomes its own statement. For semicolon-based
languages, `;` still takes priority as the statement terminator regardless of
line breaks.

## Python structured groups

For `sigil_quote!(Python { ... })`, calls, subscripts, collections, comprehensions,
type arguments, and parameter lists retain delimiter and clause context until
rendering. At a narrow width, Ruff-compatible groups break at delimiter edges,
commas, and comprehension clauses; continuation lines use one Python indentation
unit. Keyword arguments and unannotated defaults use tight `name=value` spacing;
ordinary assignments and annotated defaults retain their normal spaces. Control
headers normalize only provably redundant outer parentheses, preserving Python
expression precedence. Python's default string quote policy prefers double quotes
and chooses the quote requiring fewer escapes, matching Ruff; explicit single-quote
mode remains available.

With the default four-space indentation, the pinned Ruff oracle checks that
structured Python fixtures are fixed points at the widths used to render them.
Run those checks with `just ruff-python`. To check a generated file yourself,
use the oracle's Ruff version and pass the same line width used for rendering
(88 in this example):

```sh
ruff format --check --diff --isolated \
  --stdin-filename generated.py \
  --line-length 88 < generated.py
```

The Ruff oracle is a validation tool, not a production dependency or a formatter
spawned during rendering. `$L` content, raw annotations, `RawContent`, runtime
file contents, and other provider-owned opaque fragments remain explicit escape
hatches: sigil-stitch never reparses or reformats those bytes. A file containing
such content is not promised as a fixed point for that opaque portion; callers
provide already formatted content or use a separately configured Ruff
invocation. Structured composition that sigil-stitch itself lowers around those
escape hatches remains governed by the structured contract. The shared macro
walker keeps Python grammar policy private, while the renderer interprets only
the language-neutral layout carrier.

## JavaScript, TypeScript, Rust, Go, C, C++, Java, Lua, Swift, Kotlin, Scala, C#, Dart, Ruby, Bash, Zsh, and PHP structured groups and inline comments

`sigil_quote!(JavaScript { ... })`, `sigil_quote!(TypeScript { ... })`,
`sigil_quote!(Rust { ... })`, `sigil_quote!(Go { ... })`,
`sigil_quote!(C { ... })`, `sigil_quote!(Cpp { ... })`,
`sigil_quote!(Java { ... })`, `sigil_quote!(Lua { ... })`,
`sigil_quote!(Swift { ... })`, `sigil_quote!(Kotlin { ... })`,
`sigil_quote!(Scala { ... })`, `sigil_quote!(CSharp { ... })`,
`sigil_quote!(Dart { ... })`, `sigil_quote!(Ruby { ... })`,
`sigil_quote!(Bash { ... })`, `sigil_quote!(Zsh { ... })`, and
`sigil_quote!(Php { ... })` follow the same
language-owned macro policy seam:

- **JavaScript**: Delimited calls, function/method/arrow parameters (including
  `#private` and `*gen` methods), object/array literals, destructuring patterns,
  single-argument object/array call hugging (`Object.freeze({ ... })`,
  `createClient({ ... })`), single destructured parameter hugging,
  expression-block trailing semicolons, and deferred inline `$comment(...)`
  suffixes are verified against the pinned Oxfmt 0.85.0 oracle
  (`just oxfmt-javascript`), with all TypeScript-only syntax strictly gated off.
- **TypeScript**: Delimited calls, parameters, generics, object/array literals,
  destructuring patterns, single-argument object/array call hugging,
  `type Name = $T(ty);` right-hand sides, and deferred inline `$comment(...)`
  suffixes are verified against the pinned Oxfmt 0.85.0 oracle
  (`just oxfmt-typescript`).
- **Rust**: Delimited calls, function parameters, generics and turbofish, struct
  literals and patterns, arrays, tuples (including single-element `(only,)`),
  `vec![...]`, non-`vec!` macros (`format!(...)` without trailing commas),
  single-argument struct/array/`vec!` call hugging, four-tier `=` right-hand sides
  for `let`/`const`/`static`/`type`, tight closure pipes (`|a: i32, b: i32| -> i32 { a + b }`),
  and deferred inline `$comment(...)` suffixes are verified against the Edition
  2024 `rustfmt` oracle (`just rustfmt-rust`).
- **Go**: Delimited calls, function parameters, multi-returns, declaration type
  parameters, multi-argument generic instantiations, single-argument composite
  literal call hugging, keyed and positional composite literals (with tabular
  value alignment when expanded), `const`/`var`/`type` paren-block column
  alignment, tight composite braces/`chan<-`/slices/variadics, and deferred
  inline `$comment(...)` suffixes are verified against `gofmt`
  (`just gofmt-go`).
- **C**: Delimited calls, function/function-pointer parameters, positional and
  designated braced initializers and compound literals, four-tier `=` braced
  initializer assignments, tight `#include <...>` and unwrapped preprocessor
  directives, chained `int***` pointer stars and cast unary spacing, semicolon
  type blocks / `typedef struct ... Name;` / `do ... while` / `switch` case
  dedent, and alignable deferred inline `$comment(...)` suffixes are verified
  against the pinned `clang-format 23.1.8` oracle (`just clang-format-c`).
- **C++**: Delimited calls, function/lambda parameters, `template <...>` and
  multi-argument template instantiations, tight C++11 braced initializers with
  designated `.field` spacing and explicit trailing-comma preservation,
  parameter packs (`typename... Ts`, `sizeof...(Ts)`), semicolon-terminated
  `class`/`struct`/`union`/`enum` blocks, `do { ... } while (...);` and
  `try { ... } catch (...) { ... }` chains, parameterless and C++20 templated
  lambdas, unwrapped preprocessor directives, and alignable deferred inline
  `$comment(...)` suffixes are verified against the pinned `clang-format 23.1.8`
  oracle (`just clang-format-cpp`).
- **Java**: Three-tier delimited calls, method/lambda parameters, angle
  generics, and explicit dot type witnesses (`Collections.<String>emptyList()`)
  with zero trailing commas, two-tier annotation argument lists, `+1x` array
  initializers (`{1, 2}`, `new int[] {1, 2}`), `String... args` varargs,
  spaced `->` lambdas, `try`/`catch`/`finally` and `do { ... } while (...);`
  chaining, expression-block trailing semicolons, attached `= rhs` wrapping,
  and deferred inline `$comment(...)` suffixes are verified against the pinned
  `google-java-format 2.0.0` oracle (`just google-java-format-java`) in both
  AOSP and Google styles.
- **Lua**: Delimited calls and function parameter lists with zero trailing
  commas (including `$for` loops), single-table hugging calls
  (`create_client({ ... })`), `{ ... }` flat / `IfBroken` trailing-comma table
  constructors, four-tier attached `= rhs` wrapping, `..` concat / `...` vararg
  / `~` XOR / unary `-` / `::label::` spacing, table-call braces
  (`foo { ... }`, `M.foo { ... }`, `obj:method { ... }`, `#{ ... }`,
  `cfg or { ... }`), `repeat { ... } until <cond>` trailing clauses, and
  deferred inline `$comment(...)` suffixes are verified against the pinned
  `stylua 2.7.0` oracle (`just stylua-lua`) across 2-space, 4-space, and tab
  indentation. Because `sigil_quote!` uses the Rust lexer, write Lua comments
  with `$comment(...)` and Lua 5.3 floor division `//` with `$L("//")`.
- **Swift**: Coupled calls, function/closure parameters, angle generics (with
  relational comparison downgrading), tuples, `@available(...)` attributes,
  multi-element array/dictionary literals (`TrailingCommaPolicy::IfBroken` for
  `>= 2` items and `SingleItemTrailingComma::Never` on `$for` loops, matching
  `multiElementCollectionTrailingCommas: true`), leading-dot implicit members,
  `...`/`..<` range operators, spaced `->`, compact `:` normalization alongside
  tight `#selector(...)`/`foo(a:b:)` labels, `try? -(a + b)` unary minus,
  padded inline closures and multiline closures, `do`/`catch` and
  `repeat`/`while` chaining, dedented `switch` `case`/`default`/`@unknown default`
  labels, attached `= rhs` wrapping, and two-space deferred inline
  `$comment(...)` suffixes are verified against the pinned Swift 6.4
  (`swift format 6.4.4`) oracle (`just swift-format-swift`) in both 4-space and
  2-space indentation styles. Author KeyPaths such as `\.prop` via
  `$L("\\.prop")` because Rust's lexer rejects raw backslashes in token trees.
- **Kotlin**: Coupled calls, parameters, annotations, and angle generics with
  `IfBroken` trailing commas (including comparison downgrading and `fun <T>`
  spacing), `[...]` subscripts with attached `]` and zero trailing commas,
  tight `!!` not-null assertions, tight `0..<n` ranges, spaced `->` arrows,
  spaced ` : ` supertypes/bounds/`where`/constructor delegation,
  `@field:$T(...)`, `return@label` / `loop@` labels, `::$N(...)` callable
  references, trailing lambdas with inline brace padding, multiline
  `with(b) { ... }` / `get() { ... }` / `set(v) { ... }` /
  `constructor(...) { ... }` / `val f = { ... }` blocks, `try`/`catch`/`finally`
  and `do`/`while` chaining, three-tier attached `= rhs` wrapping, and deferred
  inline `$comment(...)` suffixes are verified against the pinned `ktfmt 0.65.1`
  oracle (`just ktfmt-kotlin`) in both Kotlinlang (4-space) and Google
  (2-space) styles.
- **Scala**: Call-site `+1x` calls, `[...]` type arguments, annotations,
  tuples, and control headers alongside definition-site `+2x` `[...]` type
  parameters and `(...)` parameter/curried/lambda clauses (with zero trailing
  commas and attached `(implicit` / `(using` headers), tight `private[pkg]` /
  `protected[pkg]`, Scala 3 `?` wildcards, trailing-`_` `name_ : Type`, spaced
  `::` / `:::` / `:+` / `+:` / `=:=` / `<:<` / `list @ head :: tail`, tight
  `_*` and `xs*` varargs, inline-padded `{ x => x + 1 }` and multiline
  `list.map { x => ... }` lambdas, `try`/`catch`/`finally` and `for`/`yield`
  chaining, tabular-aligned `case ... =>` match/catch clauses, 4-tier attached
  `= rhs` / `<- rhs` and 2-tier `=> rhs` wrapping, and deferred inline
  `$comment(...)` suffixes are verified against the pinned `scalafmt 3.11.5`
  oracle (`just scalafmt-scala`) in both 2-space default and 4-space styles.
- **C#**: Coupled calls, parameters, tuples, attributes, `for` headers, and
  angle generics with zero trailing commas (including comparison downgrading
  and open `<,>`), `[...]` collection/attribute/rank/indexer disambiguation,
  single-collection hugging calls (`Process([...])`), Allman `{ ... }`
  initializers with 3+-entry assignment/nested-brace forced breaks and generic
  `new Dict<K, V> { ... }` break cascading, 4-tier `= rhs` and 3-tier `=> rhs`
  wrapping, `+1x` constructor `: base(...)` / `: this(...)` delegation,
  `catch (...) when (...)` continuations, Allman `try`/`catch`/`finally` and
  `foreach`/`using`/`lock`/`fixed`/`checked`/`unchecked`/`unsafe` blocks,
  `do { ... } while (cond);` trailing clauses, `switch` statement `+1x` `case:` /
  `+2x` body indentation (distinct from semicolon-preserving `switch`
  expressions and block lambdas), single-line `{ get; set; }` auto-properties,
  unary `^1` / `..` / `?.` / `?[` / `!` / `??=` / `global::` / `->` / `@ident`,
  and deferred inline `$comment(...)` suffixes are verified against the pinned
  `CSharpier 1.4.3` oracle (`just csharpier-csharp`) across widths 45, 60, 80,
  and 100 in both 4-space and 2-space indentation styles.
- **Dart**: Coupled calls, parameters (including sole named `({ ... })`, sole
  optional `([ ... ])`, and mixed positional + named/optional lists),
  annotations, lists `[...]`, maps/sets `{...}` (with tight `<K, V>{...}` and
  `const <K, V>{}`), and records `(a, b)` / `(only,)` with `IfBroken` trailing
  commas, coupled `<...>` generics with zero trailing commas and comparison
  downgrading, `...` / `...?` spread operators, `async*` / `sync*` / `yield*`
  generators, `operator ==(...)` / `operator []=(...)` declarations, nullable
  `?[...]` / `as T?` inside ternaries, `??=` compound assignments, single and
  multi `..` / `?..` cascades, constructor ` : ` spacing, `try`/`on`/`catch`/
  `finally` and `do`/`while` chaining, `switch` statement body indentation vs
  Dart 3 `switch` expressions, semicolon-terminated closures, empty `{}`
  collapse, four-tier block-like `=`/`=>` and three-tier standard `=` RHS
  wrapping, and deferred inline `$comment(...)` suffixes are verified against
  the pinned Dart SDK `3.14.5` (`dart format`) oracle (`just dart-format-dart`).
- **Ruby**: Coupled calls, `def` method parameters (including `def self.name`,
  `def name?`, `def name!`, `def name=`, `def []`, and `def []=`), stabby
  lambda parameters (`-> (x)`), arrays, subscripts, and hashes with zero
  trailing commas (including `$for` loops and explicit multiline hashes/arrays),
  tight `{k: v}` hashes (including keyword keys such as `{class: "btn"}` and
  expression-position hashes inside inline blocks or after `**`/`!`/operators)
  vs padded `{ |x| ... }` / `{ }` inline blocks vs multiline `{ ... }` brace
  blocks and lambdas, predicate `ident?`, spaced `=~`/`!~` vs unary `~`, tight
  `&.` and top-level `::Foo`, beginless `..10`/`...10` and endless `(1..)`
  ranges, `&:sym`, `and`/`or`/`not` spacing, block parameter pipes
  (`|x|`, `|k, v|`, `|x;tmp|`), `if`/`elsif`/`else` (including inline blocks and
  hashes in `elsif` conditions), `unless`/`else`, `begin`/`def`/`class`/
  `module`/`do` + `rescue`/`else`/`ensure` chains, `case`/`when`/`in`/`else`
  dedenting, and deferred inline `$comment(...)` suffixes are verified against
  the pinned `rubyfmt 0.14.1` oracle (`just rubyfmt-ruby`).
- **Bash and Zsh**: Structured space-separated array assignments
  (`ITEMS=(...)`, `local -a`, `declare -a`, `typeset -a`, `ARR+=(...)`,
  including `$for(...; separator = " ")` loops and zero commas), width-aware
  pipelines (`|`, `|&`) and logical chains (`&&`, `||`) with `+1x` hanging
  continuation indents, leading `/path` command spacing, tight FD redirections
  (`2>&1`, `>/dev/null`, `2>|file.txt`, `exec 3>&- 4>&-`, `<<<`), spaced
  `[[ $a =~ foo ]]` regex matches, tight associative array keys (`[k]=v`) vs
  padded test brackets (`[ ... ]`, `[[ ... ]]`), compact `${...}` parameter
  expansions (including Zsh `${(L)var}`, `${(j:,:)arr}`, and `${~pat}` flags),
  POSIX `foo()` / hyphenated `my-func()` / Zsh anonymous `() { ... }` functions,
  standalone `{ cmd1; cmd2; }` command groups, `while`/`until`/`select`/`case`
  (with `+0x` arm labels and `;;`/`;&`/`;;&`/Zsh `;|` terminators), and
  alignable deferred inline `$comment(...)` suffixes are verified against the
  pinned `shfmt v3.15.0` oracle (`just shfmt-shell`) across `-ln bash` and
  `-ln zsh`, 4-space / 2-space / tab indentation, and widths 40, 60, 80, and 100.
- **PHP**: Coupled calls, parameters (including forced multiline promoted
  constructor lists), `#[Attr(...)]` attributes, and `[...]` arrays with
  `IfBroken` trailing commas, single-argument compound hugging calls,
  independent `+1x` `extends`/`implements` clauses without trailing commas,
  PER-CS 2.0 Allman declarations and single-line functions versus K&R
  multiline-param functions and control flow, collapsed empty `{}` bodies,
  semicolon-preserving closures/`match`/anonymous classes, `try`/`catch`/`finally`
  and `do`/`while` chains, `switch` statement `+1x` `case:` / `+2x` body
  indentation separate from `match` expressions, `.` concat / `.=` / `...` /
  `?->` / `declare(strict_types=1)` / `(int) $x` casts / compact type-position
  `|`/`&`/DNF versus spaced bitwise `|`/`&`, width-aware `= rhs` and `match`
  `=> rhs` attachment, and deferred inline `$comment(...)` suffixes are verified
  against the pinned `mago 1.74.1` oracle (`just mago-php`) across widths 45,
  60, 80, and 100 in both 4-space and 2-space indentation styles.
- **OCaml**: Record-literal and record-update (`{ a = 1; b = 2 }`,
  `{ u with a = 2 }`) versus DSL control-flow and module (`module`,
  `module type`, `if`/`else if`/`else`, `for`, `while`, `match ... with`,
  `try`) brace disambiguation, fit-or-vertical lists (`[ ... ]`) and arrays
  (`[| ... |]`, empty `[||]`) plus vertical record literals/updates with
  `IfBroken` trailing `;` (including `$for(...; separator = "; ")` loops),
  zero-comma tuples (`(a, b)` flat vs `( a,\n  b )` broken), padded operator
  sections (`( * )`, `( + )`, `( |> )`, avoiding `(*)` comment hazards),
  always-spaced `::` cons and `->`, float operators (`+.`/`-.`/`*.`/`/.`),
  spaced `@`/`@@` vs tight `[@attr]`/`[@@attr]`/`[@@@attr]`, tight
  `obj #method` / `(expr)#method` and `s.[i]`, tight `?(x = 1)` / `?$N(lbl)` /
  `~lbl:val` / `lbl:'a` vs spaced ` : ` / ` := ` / ` :> `, `|>` pipe chains,
  attached `let ... = rhs [in]` / `val name : a -> b` / `Some { ... }`,
  standalone `match`/`try` `+0x` arm dedenting, top-level declaration boundary
  stopping in `let` bodies, and deferred inline `$comment(...)` (`(* ... *)`)
  suffixes are verified against the pinned `ocamlformat 0.30.0` oracle
  (`just ocamlformat-ocaml`, `--profile=default`) across widths 45, 60, 80, and
  100 for both `.ml` (`--impl`) and `.mli` (`--intf`) outputs.

See [Language-Aware Tokenizer (MacroLang)](macrolang.md) for the exact
classification rules and conservative boundaries.

## Multi-Language Support

The same syntax works with any language type:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::python::Python;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(Python {
    if x > 0:
        return True
})?;
# Ok(())
# }
```

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::go::Go;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(Go {
    x := 42;
})?;
# Ok(())
# }
```

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::rust::Rust;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(Rust {
    let x: i32 = 42;
})?;
# Ok(())
# }
```

## Paren-Delimited Blocks (Go)

Go uses parenthesized blocks for multi-line declarations — `const ( ... )`,
`var ( ... )`, `import ( ... )`, and `type ( ... )`. `sigil_quote!` recognizes
these as structural blocks, so `$for`, `$if`, `$C_each`, and other directives
expand inside them:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::go::Go;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let variants = vec!["A", "B", "C"];

sigil_quote!(Go {
    const (
    $for(v in &variants) {
        $L("@{v}Kind @{v} = \"@{v}\"");
    }
    )
})?;
// Output:
// const (
//     AKind A = "A"
//     BKind B = "B"
//     CKind C = "C"
// )
# Ok(())
# }
```

The paren-block body is indented automatically (the codegen emits `%>` after the
opening header and `%<` before the closing `)`). Interpolation markers, meta-loops,
and meta-conditionals all work normally inside the block.

This detection is language-aware — only `Go` recognizes `const`, `var`,
`import`, and `type` as paren-block headers. In other languages, `const ( ... )`
is treated as a plain statement.

## Known Limitations and Quirks

### Language-Aware Tokenization

`sigil_quote!` recognizes certain language identifiers and applies language-specific spacing
rules at compile time. For example, shell languages (Bash, Zsh) get correct handling of flags
(`-q`, `--amend`), paths (`/usr/local/bin`), and standalone dots (`find .`). Go gets tight
`<-ch` channel receive, and Haskell gets correct `$ operator` spacing.

Languages without dedicated support use universal heuristics that handle most cases correctly.
See [Language-Aware Tokenizer (MacroLang)](macrolang.md) for the full design.

### Tokenization

`sigil_quote!` uses Rust's proc_macro2 tokenizer, which means the input is tokenized
as Rust tokens, not as the target language's tokens. This creates some edge cases:

1. **Single-quoted strings don't work.** `'hello'` is tokenized as a Rust lifetime.
   Use `$S("hello")` instead.

2. **Colon spacing is context-aware.** The macro tracks a `ColonContext` to decide
   whether `:` gets a space before it:

   | Context | Example | Space before `:` |
   |---------|---------|-------------------|
   | Type annotation | `name: string` | no |
   | Map entry | `{ key: value }` | no |
   | Path separator | `std::mem` | no |
   | Ternary | `x ? y : z` | yes |
   | Walrus assign | `x := 42` | yes |

   The context is set automatically: a ternary `?` (not postfix `?`, nullable prefix `?`,
   nullish coalescing `??`, or Rust `?`) enters ternary mode,
   `:` and `;` reset to type-annotation mode, `{` enters map-entry mode,
   and `:=` / `::` are detected via one-token lookahead. Path separators
   (`std::mem::size_of`) render tightly with no extra spaces.

3. **Other multi-character operators.** Operators like `===`, `!==`, `->`
   are tokenized as separate punctuation characters. The macro reconstructs
   them via proc_macro2's `Spacing::Joint` flag. A pre-scan annotation pass
   classifies generic angle brackets (`Vec<T>`, `HashMap<K, V>`), path
   separators (`std::mem`), macro bangs (`println!(...)`), and prefix
   operators (`&self`, `*ptr`) — these render tightly without extra spaces.
   The generic `<`/`>` heuristic relies on the preceding identifier starting
   with uppercase, so `fn foo<T>` may keep a space before `<` (use `FunSpec`
   for generic function declarations).

4. **Keyword spacing before `(`.** Control-flow keywords (`if`, `for`, `while`,
   `else`, `match`, `return`, `try`, `catch`, etc.) automatically get a space
   before `(`. Regular identifiers do not, so `myFunc(x)` stays tight while
   `if (x)` gets the expected space. This covers the common case but isn't
   configurable per-language.

5. **Template literals.** Backtick strings (`` `${expr}` ``) aren't representable.
   Use `$L(expr)` for dynamic content.

6. **Percent signs.** Literal `%` in your code is auto-escaped to `%%` in the
   format string, so it renders correctly.

### Comments

`//` comments are stripped by the Rust tokenizer before the proc macro sees them.
Use `$comment("text")` for comments in generated code.

### Expressions in Interpolation

The expression inside `$T(...)`, `$S(...)`, etc. is passed through as an opaque
token stream. Any valid Rust expression works:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(TypeScript {
    const x: $T(TypeName::primitive("string")) = $S("hello".to_uppercase());
})?;
# Ok(())
# }
```

### Blank Line Detection

Blank line detection uses `proc_macro2` span locations. It requires the
`span-locations` feature (enabled by the macros crate). If spans aren't available,
blank lines may not be detected.
