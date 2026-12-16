# PHP Cookbook

## Classes and Methods

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
sigil_quote!(Php {
    class Calculator {
        public function add(int $$a, int $$b): int {
            return $$a + $$b;
        }
    }
})?;
# Ok(())
# }
```

**Key points:**

- PHP uses `?Type` for nullable type declarations (`?string`, `?User`).
- PHP does not use `<>` for generics — the tokenizer correctly treats `<` as comparison.
- `$` in PHP variable names must be escaped as `$$` in templates: `$$a` produces `$a`.

## Reading properties by name

PHP allows keyword property names. Given `public int $class` and
`public int $class_`, using `%N` after `->` for `class` would read the
second property. Pass just the key (no leading `$`) to `%S` inside PHP's
dynamic property syntax. Instance and static access use different prefixes:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::php::Php;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let key = "class";
let instance = CodeBlock::of("$row->{%S}", StringLitArg(key.into()))?;
let shared = CodeBlock::of("Row::${%S}", StringLitArg(key.into()))?;
let php = Php::new();
assert_eq!(instance.render_standalone(&php, 80)?, r#"$row->{"class"}"#);
assert_eq!(shared.render_standalone(&php, 80)?, r#"Row::${"class"}"#);

let body = sigil_quote!(Php { return $C(instance); })?;
assert_eq!(body.render_standalone(&php, 80)?.trim(), r#"return $row->{"class"};"#);
# Ok(())
# }
```

Here `Row` is a class with a static property. `CodeBlock::of` takes a literal
`$`; only `sigil_quote!` needs `$$`. Splicing a block with `$C` does not
require another round of escaping.
