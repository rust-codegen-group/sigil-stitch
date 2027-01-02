# PHP Cookbook

Practical, copy-paste-ready recipes for PHP code generation. For the full API of each spec type, see [Building Functions & Fields](functions_and_fields.md), [Building Types & Enums](types_and_enums.md), and [Files & Projects](files_and_projects.md).

## Class with fields, attributes, properties, and methods

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::php::Php;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let user = TypeName::importable("App\\Models", "User");
let service = TypeSpec::builder("UserService", TypeKind::Class)
    .doc("Service for managing users.")
    .annotate(AnnotationSpec::new("Route").arg("\"/api/users\""))
    .add_field(
        FieldSpec::builder("repo", TypeName::primitive("UserRepository"))
            .visibility(Visibility::Private)
            .is_readonly()
            .build()?,
    )
    .add_field(
        FieldSpec::builder("current", TypeName::optional(user.clone()))
            .visibility(Visibility::Private)
            .initializer(CodeBlock::of("null", ())?)
            .build()?,
    )
    .add_method(
        FunSpec::builder("__construct")
            .is_constructor()
            .visibility(Visibility::Public)
            .add_param(ParameterSpec::new("repo", TypeName::primitive("UserRepository"))?)
            .body(CodeBlock::of("$this->repo = $repo;", ())?)
            .build()?,
    )
    .add_property(
        PropertySpec::builder("label", TypeName::primitive("string"))
            .visibility(Visibility::Public)
            .getter(CodeBlock::of("return $this->label;", ())?)
            .setter("label", CodeBlock::of("$this->label = $label;", ())?)
            .build()?,
    )
    .add_method(
        FunSpec::builder("findUser")
            .visibility(Visibility::Public)
            .returns(vec![TypeName::optional(user)])
            .add_param(ParameterSpec::new("id", TypeName::primitive("string"))?)
            .body(CodeBlock::of("return $this->repo->find($id);", ())?)
            .build()?,
    )
    .build()?;

let file = FileSpec::builder_with("UserService.php", Php::new())
    .header(CodeBlock::of("<?php", ())?)
    .add_type(service)
    .build()?;
let output = file.render(80)?;
assert_eq!(
    output,
    concat!(
        "<?php\n\n",
        "use App\\Models\\User;\n\n",
        "/**\n",
        " * Service for managing users.\n",
        " */\n",
        "#[Route(\"/api/users\")]\n",
        "class UserService\n",
        "{\n",
        "    private readonly UserRepository $repo;\n",
        "    private ?User $current = null;\n\n",
        "    public function getLabel(): string\n",
        "    {\n",
        "        return $this->label;\n",
        "    }\n\n",
        "    public function setLabel(string $label)\n",
        "    {\n",
        "        $this->label = $label;\n",
        "    }\n\n",
        "    public function __construct(UserRepository $repo)\n",
        "    {\n",
        "        $this->repo = $repo;\n",
        "    }\n\n",
        "    public function findUser(string $id): ?User\n",
        "    {\n",
        "        return $this->repo->find($id);\n",
        "    }\n",
        "}\n",
    )
);
# Ok(())
# }
```

```php
<?php

use App\Models\User;

/**
 * Service for managing users.
 */
#[Route("/api/users")]
class UserService
{
    private readonly UserRepository $repo;
    private ?User $current = null;

    public function getLabel(): string
    {
        return $this->label;
    }

    public function setLabel(string $label)
    {
        $this->label = $label;
    }

    public function __construct(UserRepository $repo)
    {
        $this->repo = $repo;
    }

    public function findUser(string $id): ?User
    {
        return $this->repo->find($id);
    }
}
```

## Interface, enum, and newtype

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::php::Php;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let cacheable = TypeSpec::builder("Cacheable", TypeKind::Interface)
    .add_method(
        FunSpec::builder("cacheKey")
            .visibility(Visibility::Public)
            .returns(vec![TypeName::primitive("string")])
            .build()?,
    )
    .build()?;

let status = TypeSpec::builder("Status", TypeKind::Enum)
    .add_variant(EnumVariantSpec::new("Pending")?)
    .add_variant(EnumVariantSpec::new("Active")?)
    .add_variant(EnumVariantSpec::new("Done")?)
    .build()?;

let user_id = TypeSpec::builder("UserId", TypeKind::Newtype)
    .extends(TypeName::primitive("string"))
    .build()?;

let file = FileSpec::builder_with("Types.php", Php::new())
    .header(CodeBlock::of("<?php", ())?)
    .add_type(cacheable)
    .add_type(status)
    .add_type(user_id)
    .build()?;
let output = file.render(80)?;
assert_eq!(
    output,
    concat!(
        "<?php\n\n",
        "interface Cacheable\n",
        "{\n",
        "    public function cacheKey(): string;\n",
        "}\n\n",
        "enum Status\n",
        "{\n",
        "    case Pending;\n",
        "    case Active;\n",
        "    case Done;\n",
        "}\n\n",
        "class UserId\n",
        "{\n",
        "    public function __construct(\n",
        "        private string $value,\n",
        "    ) {}\n",
        "}\n",
    )
);
# Ok(())
# }
```

## Union, intersection, and DNF types

PHP 8.2 union (`A|B`), intersection (`A&B`), and disjunctive normal form
(`(A&B)|null`) types render compactly without spaces around `|` or `&`, while
simple `TypeName::optional(T)` renders as `?T`:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::php::Php;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let dnf = TypeName::optional(TypeName::intersection(vec![
    TypeName::primitive("Countable"),
    TypeName::primitive("Iterator"),
]));
let union = TypeName::union(vec![
    TypeName::primitive("int"),
    TypeName::primitive("string"),
]);

let holder = TypeSpec::builder("Holder", TypeKind::Class)
    .add_field(FieldSpec::builder("id", union).visibility(Visibility::Public).build()?)
    .add_field(FieldSpec::builder("items", dnf).visibility(Visibility::Private).build()?)
    .build()?;

let file = FileSpec::builder_with("Holder.php", Php::new())
    .header(CodeBlock::of("<?php", ())?)
    .add_type(holder)
    .build()?;
assert_eq!(
    file.render(80)?,
    concat!(
        "<?php\n\n",
        "class Holder\n",
        "{\n",
        "    public int|string $id;\n",
        "    private (Countable&Iterator)|null $items;\n",
        "}\n",
    )
);
# Ok(())
# }
```

## Quoting PHP with `sigil_quote!`

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::php::Php;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let block = sigil_quote!(Php {
    declare(strict_types=1);

    function formatLabel(int|string $$id, string ...$$tags): string {
        $$label = $$user?->name ?? "guest";
        $$label .= " (" . (string) $$id . ")";
        return match ($$label) {
            "guest" => "anonymous",
            default => $$label,
        };
    }
})?;
let rendered = block.render_standalone(&Php::new(), 80)?;
assert_eq!(
    rendered,
    concat!(
        "declare(strict_types=1);\n\n",
        "function formatLabel(int|string $id, string ...$tags): string\n",
        "{\n",
        "    $label = $user?->name ?? \"guest\";\n",
        "    $label .= \" (\" . (string) $id . \")\";\n",
        "    return match ($label) {\n",
        "        \"guest\" => \"anonymous\",\n",
        "        default => $label,\n",
        "    };\n",
        "}\n",
    )
);
# Ok(())
# }
```

**Key points:**

- PHP uses `?Type` for simple nullable types (`?string`, `?User`), compact `A|B`
  and `A&B` for union/intersection types, and `(A&B)|null` for DNF types.
- PHP does not use `<>` for generics — `<` and `>` remain comparison operators.
- `$` in PHP variable names must be escaped as `$$` in `sigil_quote!` templates:
  `$$a` produces `$a`.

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

## Width-aware layout and `mago` compatibility

PHP declarations, type expressions, functions, methods, constructors, fields,
properties, attributes, enums, newtypes, imports, and `sigil_quote!(Php { ... })`
structured forms lower into grammar-neutral layout capsules so rendered PHP code
(in both 4-space `Php::new()` and 2-space `Php::new().with_indent("  ")` styles)
matches `mago 1.74.1` (PER-CS 2.0 / PSR-12 formatter with `single-quote = false`),
verified as fixed points across widths 45, 60, 80, and 100:

- **PER-CS 2.0 brace rules**: Classes, abstract classes, interfaces, traits, and
  enums place `{` on a new line (`\n{`) when non-empty and collapse to ` {}`
  when empty; functions, methods, and constructors place `{` on a new line when
  the parameter list stays on one line, place ` {` on the closing `): Ret {`
  line when the parameter list breaks across multiple lines, and collapse to
  ` {}` when empty; `Newtype` promoted constructors always break their promoted
  parameter list onto indented lines with a trailing comma (`public function
  __construct(\n    private Type $value,\n) {}`); and control-flow blocks
  (`if`/`elseif`/`else`/`foreach`/`for`/`while`/`do`/`try`/`catch`/`finally`/
  `switch`), `match` expressions, closures, and anonymous classes use K&R ` {`.
- **Headers, modifiers, parameters, attributes, and imports**: `abstract`
  precedes visibility (`abstract public function ...`); `extends` and
  `implements` wrap independently at `+1x` without trailing commas; coupled
  `(...)` parameter/call/attribute lists and `[...]` arrays emit `IfBroken`
  trailing commas; property getters and setters render with a separating blank
  line between methods; and `use` imports sort case-insensitively (`0-9` < `\` <
  `_` < `a-z`) with deduplication by `(fqn, alias)` and no trailing blank line
  on import-only files.
- **Quoted PHP syntax**: `sigil_quote!(Php { ... })` handles string
  concatenation (`$a . $b`, `$a .= $b`), variadics/unpack/first-class callables
  (`...`), nullsafe `?->`, `declare(strict_types=1);`, casts (`(int) $x`),
  references (`&$x`), error suppression (`@fn()`), `??`/`??=`/`<=>`/`::`,
  compact union/intersection/DNF types in type positions versus spaced bitwise
  `|`/`&`, `foreach (`/`elseif (`/`function (...) use (...)` versus tight
  `fn(`/`new class(`, `for (;;)` and named arguments inside `for (...)`,
  semicolon-preserving closures/`match`/anonymous classes, `try`/`catch`/`finally`
  and `do`/`while` chains, `switch` statement `+1x` `case:` / `+2x` body
  indentation separate from `match` expressions, single-argument compound
  hugging calls, width-aware `= rhs` and `match` `=> rhs` attachment, and
  deferred inline `$comment(...)` suffixes.
- **Intentional boundaries**: Opaque `$L` fragments, raw bodies, and runtime
  source remain caller-owned escape hatches and are never reparsed or
  reformatted.

Verify structured PHP fixtures against the pinned `mago 1.74.1` oracle with
`just mago-php`.
