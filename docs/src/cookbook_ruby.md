# Ruby Cookbook

Practical, copy-paste-ready recipes for Ruby code generation. For the full API
of each spec type, see [Building Functions & Fields](functions_and_fields.md),
[Building Types & Enums](types_and_enums.md), and
[Files & Projects](files_and_projects.md).

Ruby's structured layout and `sigil_quote!(Ruby { ... })` policy match the
pinned `rubyfmt 0.14.1` oracle (`just rubyfmt-ruby`) at 2-space indentation and
120 columns while also wrapping cleanly at narrower widths (`40`, `60`, `80`).

## Classes, Inheritance, Visibility, and Methods

`TypeSpec` lowers `Class`/`Struct` to `class Name [< Superclass]`,
`Interface`/`Trait` to `module Name`, and `Enum` to `class Name` with constant
entries. Zero-parameter methods omit empty `()`, default (`Inherited`) member
visibility emits no redundant `public` line, and explicit `Public`/`Private`/
`Protected` member visibility emits the corresponding Ruby access modifier.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::ruby::Ruby;
# use sigil_stitch::spec::modifiers::{TypeKind, Visibility};
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let base = TypeName::importable("net/http", "Net::HTTP");

let client = TypeSpec::builder("ApiClient", TypeKind::Class)
    .doc("HTTP client wrapper.")
    .extends(base)
    .add_method(
        FunSpec::builder("initialize")
            .add_param(ParameterSpec::new("host", TypeName::primitive(""))?)
            .add_param(
                ParameterSpec::builder("timeout", TypeName::primitive(""))
                    .default_value(CodeBlock::of("30", ())?)
                    .build()?,
            )
            .body(sigil_quote!(Ruby {
                @host = host
                @timeout = timeout
            })?)
            .build()?,
    )
    .add_method(
        FunSpec::builder("ping")
            .body(CodeBlock::of("true", ())?)
            .build()?,
    )
    .add_method(
        FunSpec::builder("headers")
            .visibility(Visibility::Private)
            .doc("Builds default request headers.")
            .body(sigil_quote!(Ruby {
                {accept: $S("application/json"), host: @host}
            })?)
            .build()?,
    )
    .build()?;

let output = FileSpec::builder_with("api_client.rb", Ruby::new())
    .add_type(client)
    .build()?
    .render(120)?;

assert_eq!(
    output,
    concat!(
        "require \"net/http\"\n",
        "\n",
        "# HTTP client wrapper.\n",
        "class ApiClient < Net::HTTP\n",
        "  def initialize(host, timeout = 30)\n",
        "    @host = host\n",
        "    @timeout = timeout\n",
        "  end\n",
        "\n",
        "  def ping\n",
        "    true\n",
        "  end\n",
        "\n",
        "  private\n",
        "  # Builds default request headers.\n",
        "  def headers\n",
        "    {accept: \"application/json\", host: @host}\n",
        "  end\n",
        "end\n",
    )
);
# Ok(())
# }
```

## Enum Constants and Modules

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::ruby::Ruby;
# use sigil_stitch::spec::modifiers::TypeKind;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let status = TypeSpec::builder("Status", TypeKind::Enum)
    .doc("Lifecycle status codes.")
    .add_variant(EnumVariantSpec::builder("OK").build()?)
    .add_variant(
        EnumVariantSpec::builder("CREATED")
            .discriminant(CodeBlock::of("201", ())?)
            .build()?,
    )
    .build()?;

let helpers = TypeSpec::builder("StringHelpers", TypeKind::Trait)
    .add_method(
        FunSpec::builder("pluralize")
            .add_param(ParameterSpec::new("word", TypeName::primitive(""))?)
            .body(sigil_quote!(Ruby {
                "#{word}s"
            })?)
            .build()?,
    )
    .build()?;

let output = FileSpec::builder_with("status.rb", Ruby::new())
    .add_type(status)
    .add_type(helpers)
    .build()?
    .render(80)?;

assert_eq!(
    output,
    concat!(
        "# Lifecycle status codes.\n",
        "class Status\n",
        "  OK = :OK\n",
        "  CREATED = 201\n",
        "end\n",
        "\n",
        "module StringHelpers\n",
        "  def pluralize(word)\n",
        "    \"#{word}s\"\n",
        "  end\n",
        "end\n",
    )
);
# Ok(())
# }
```

## Hashes, Arrays, Blocks, Lambdas, and Operators with `sigil_quote!`

`sigil_quote!(Ruby { ... })` distinguishes hash literals (`{host: "localhost"}`,
tight flat braces, zero trailing commas when broken) from single-line inline
blocks (`items.map { |x| x * 2 }`, `items.map { }`, space-padded braces) and
`end`-delimited control-flow/`do` blocks. It also handles predicate methods
(`x.empty?`, `items.include?(x)`, `defined?(x)`), regex match operators
(`=~`, `!~`) vs unary `~`, safe navigation (`user&.name`), top-level constant
resolution (`::Net::HTTP`), beginless ranges (`..10`, `...10`), `&:to_s`, and
stabby lambdas (`-> (x) { x + 1 }`, `-> { 42 }`).

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::ruby::Ruby;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let block = sigil_quote!(Ruby {
    config = {host: $S("localhost"), port: 8080}
    doubled = items.map { |x| x * 2 }
    inc = ->(x) { x + 1 }
    matched = s =~ pat && !items.empty?
    endpoint = user&.endpoint || ::Net::HTTP
})?;

let output = FileSpec::builder_with("exprs.rb", Ruby::new())
    .add_code(block)
    .build()?
    .render(80)?;

assert_eq!(
    output,
    concat!(
        "config = {host: \"localhost\", port: 8080}\n",
        "doubled = items.map { |x| x * 2 }\n",
        "inc = -> (x) { x + 1 }\n",
        "matched = s =~ pat && !items.empty?\n",
        "endpoint = user&.endpoint || ::Net::HTTP\n",
    )
);
# Ok(())
# }
```

## Control Flow (`if`/`elsif`, `case`/`when`/`in`, `begin`/`rescue`/`ensure`)

Use `{ ... }` in `sigil_quote!(Ruby { ... })` for `if`/`elsif`/`else`,
`unless`/`else`, `while`, `until`, `for`, `case`, `do |...|`, and
`begin`/`def`/`class`/`module`/`do` chains with `rescue`/`else`/`ensure`.
Inside `case`, `when`, `in`, and `else` lines automatically dedent to the `case`
column.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::ruby::Ruby;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let block = sigil_quote!(Ruby {
    case score {
        when ..10
            $S("low")
        else
            $S("high")
    }

    begin {
        work
    } rescue StandardError => e {
        handle(e)
    } ensure {
        cleanup
    }
})?;

let output = FileSpec::builder_with("flow.rb", Ruby::new())
    .add_code(block)
    .build()?
    .render(80)?;

assert_eq!(
    output,
    concat!(
        "case score\n",
        "when ..10\n",
        "  \"low\"\n",
        "else\n",
        "  \"high\"\n",
        "end\n",
        "\n",
        "begin\n",
        "  work\n",
        "rescue StandardError => e\n",
        "  handle(e)\n",
        "ensure\n",
        "  cleanup\n",
        "end\n",
    )
);
# Ok(())
# }
```

## Rust Lexer Notes (`#` Comments, `$` Globals, and `/regex/` Literals)

Because `sigil_quote!` parses tokens through Rust's lexer:

- Author Ruby comments with `$comment("...")` rather than bare `# ...`.
  `rubyfmt 0.14.1` hoists end-of-line `#` comments onto the line above, so
  standalone `$comment("...")` statements produce `rubyfmt` fixed points while
  inline `$comment("...")` lowers to a deferred `LineSuffix`.
- Escape Ruby global variables (`$stdout`, `$LOAD_PATH`) as `$$stdout`,
  `$$LOAD_PATH`.
- Author Ruby regular-expression literals with `$L("/pattern/")` so Rust does
  not treat `//` as a Rust comment or split regex punctuation.
- Use `$V("Hello, #{@name}!")` when you need single-quoted verbatim text or
  ordinary double-quoted Rust strings `"Hello, #{@name}!"` when embedding Ruby
  `#{...}` interpolation directly.
