# C# Cookbook

Practical, copy-paste-ready recipes for C# code generation. For the full API of each spec type, see [Building Functions & Fields](functions_and_fields.md), [Building Types & Enums](types_and_enums.md), and [Files & Projects](files_and_projects.md).

## Class with XML doc

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::csharp::CSharp;
# fn main() {
let body = CodeBlock::of("return $\"Hello, {name}!\";", ()).unwrap();

let ts = TypeSpec::builder("Greeter", TypeKind::Class)
    .visibility(Visibility::Public)
    .add_method(
        FunSpec::builder("Greet")
            .visibility(Visibility::Public)
            .returns(vec![TypeName::primitive("string")])
            .add_param(ParameterSpec::new("name", TypeName::primitive("string")).unwrap())
            .doc("<summary>\nGreets a user by name.\n</summary>\n<param name=\"name\">The name to greet.</param>\n<returns>A greeting string.</returns>")
            .body(body)
            .build()
            .unwrap(),
    )
    .build()
    .unwrap();

let file = FileSpec::builder_with("Greeter.cs", CSharp::new())
    .add_type(ts)
    .build()
    .unwrap();
let output = file.render(80).unwrap();
# }
```

```csharp
public class Greeter
{
    /// <summary>
    /// Greets a user by name.
    /// </summary>
    /// <param name="name">The name to greet.</param>
    /// <returns>A greeting string.</returns>
    public string Greet(string name)
    {
        return $"Hello, {name}!";
    }
}
```

## Interface

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::csharp::CSharp;
# fn main() {
let ts = TypeSpec::builder("IRepository", TypeKind::Interface)
    .visibility(Visibility::Public)
    .add_generic_param(GenericParamSpec::single("T").unwrap())
    .doc("Generic data repository.")
    .add_method(
        FunSpec::builder("FindById")
            .returns(vec![TypeName::primitive("T")])
            .add_param(ParameterSpec::new("id", TypeName::primitive("string")).unwrap())
            .build()
            .unwrap(),
    )
    .add_method(
        FunSpec::builder("Save")
            .returns(vec![TypeName::primitive("void")])
            .add_param(ParameterSpec::new("entity", TypeName::primitive("T")).unwrap())
            .build()
            .unwrap(),
    )
    .build()
    .unwrap();

let file = FileSpec::builder_with("IRepository.cs", CSharp::new())
    .add_type(ts)
    .build()
    .unwrap();
let output = file.render(80).unwrap();
# assert_eq!(
#     output,
#     "/// Generic data repository.\npublic interface IRepository<T>\n{\n    T FindById(string id);\n\n    void Save(T entity);\n}\n"
# );
# }
```

```csharp
/// Generic data repository.
public interface IRepository<T>
{
    T FindById(string id);

    void Save(T entity);
}
```

## Enum

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::csharp::CSharp;
# fn main() {
let ts = TypeSpec::builder("Direction", TypeKind::Enum)
    .visibility(Visibility::Public)
    .add_variant(EnumVariantSpec::new("North").unwrap())
    .add_variant(
        EnumVariantSpec::builder("South")
            .discriminant(CodeBlock::of("1", ()).unwrap())
            .build()
            .unwrap(),
    )
    .add_variant(
        EnumVariantSpec::builder("East")
            .discriminant(CodeBlock::of("2", ()).unwrap())
            .build()
            .unwrap(),
    )
    .add_variant(
        EnumVariantSpec::builder("West")
            .discriminant(CodeBlock::of("3", ()).unwrap())
            .build()
            .unwrap(),
    )
    .build()
    .unwrap();

let file = FileSpec::builder_with("Direction.cs", CSharp::new())
    .add_type(ts)
    .build()
    .unwrap();
let output = file.render(80).unwrap();
# assert_eq!(
#     output,
#     "public enum Direction\n{\n    North,\n    South = 1,\n    East = 2,\n    West = 3,\n}\n"
# );
# }
```

```csharp
public enum Direction
{
    North,
    South = 1,
    East = 2,
    West = 3,
}
```

## Async method with imports

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::csharp::CSharp;
# fn main() {
let user = TypeName::importable("MyApp.Models", "User");
let task_user = TypeName::application(
    TypeName::importable("System.Threading.Tasks", "Task"),
    vec![TypeArgument::Single(user)],
);

let body = CodeBlock::of("return await repo.GetByIdAsync(id);", ()).unwrap();

let fun = FunSpec::builder("GetUserAsync")
    .visibility(Visibility::Public)
    .is_async()
    .returns(vec![task_user])
    .add_param(ParameterSpec::new("id", TypeName::primitive("string")).unwrap())
    .body(body)
    .build()
    .unwrap();

let ts = TypeSpec::builder("UserService", TypeKind::Class)
    .visibility(Visibility::Public)
    .add_method(fun)
    .build()
    .unwrap();

let file = FileSpec::builder_with("UserService.cs", CSharp::new())
    .add_type(ts)
    .build()
    .unwrap();
let output = file.render(80).unwrap();
# assert_eq!(
#     output,
#     "using System.Threading.Tasks;\nusing MyApp.Models;\n\npublic class UserService\n{\n    public async Task<User> GetUserAsync(string id)\n    {\n        return await repo.GetByIdAsync(id);\n    }\n}\n"
# );
# }
```

```csharp
using System.Threading.Tasks;
using MyApp.Models;

public class UserService
{
    public async Task<User> GetUserAsync(string id)
    {
        return await repo.GetByIdAsync(id);
    }
}
```

## Width-aware layout and `CSharpier` compatibility

C# declarations, type expressions, methods, constructors, fields, enums,
imports, and `sigil_quote!(CSharp { ... })` structured forms lower into
grammar-neutral layout capsules so rendered C# code matches `CSharpier 1.4.3`
in both 4-space (`CSharp::new()`) and 2-space
(`CSharp::new().with_indent("  ")`) indentation styles, verified as fixed
points across widths 45, 60, 80, and 100:

- **Allman braces and collapsed empty bodies**: Non-empty types, methods,
  constructors, and control-flow blocks place `{` on its own line (`\n{`) and
  chain `else` / `catch` / `finally` after `}\n`, while `do\n{\n    ...\n} while (cond);`
  keeps `} while` together and empty types, methods, constructors, and blocks
  collapse to ` { }`.
- **Generics, base lists, `where` clauses, and parameters**: Single simple
  generic parameters and arguments (`<T>`, `List<VeryLongType>`) stay flat
  while 2+ items and nested generics (`List<IReadOnlyList<T>>`) wrap coupled
  with zero trailing commas; base lists wrap with `: Base,` at `+1x` and
  subsequent interfaces at `+2x`; `where` clauses start at `+1x` using the
  adapter's `indent_unit()` with `+2x` hanging continuation bounds; and
  contiguous `using` directives sort `System` / `System.*` before case-insensitive
  alphabetical non-`System` namespaces.
- **Quoted C# syntax**: `sigil_quote!(CSharp { ... })` handles coupled calls,
  parameters, tuples, attributes, `for` headers, and generics (with comparison
  downgrading and tight open `<,>` generics), `[...]` collection expressions
  (`IfBroken` trailing commas, `+0x` `\n[` alignment after `=` / `return`,
  `+1x` indentation after `=>`, C# 12 `[.. first, .. second]` spreads, and
  single-collection `Process([...])` hugging), `[Attr]` and parameter attributes
  vs `int[,]` array ranks vs `grid[i, j]` indexers, Allman object/collection/
  array/`with`/anonymous initializers (with 3+-entry assignment/nested-brace
  forced breaks, `$for` empty/3+-item handling, and generic
  `new Dict<K, V> { ... }` break cascading), 4-tier `= rhs` and 3-tier `=> rhs`
  attachment (including long auto-property initializers), `+1x` constructor
  `: base(...)` / `: this(...)` delegation (including `=> rhs`),
  `catch (...) when (...)` continuations, `foreach`/`using`/`lock`/`fixed`/
  `checked`/`unchecked`/`unsafe` blocks, `switch` statement `+1x` `case:` /
  `+2x` body indentation (distinct from `switch` expressions with trailing `;`),
  single-line `{ get; set; }` auto-properties, unary `^1` / `..` ranges / `?.` /
  `?[` / `!` / `??=` / `global::` / `->` / `@ident`, and deferred inline
  `$comment(...)` suffixes.

Verify structured C# fixtures against the pinned `CSharpier 1.4.3` oracle with
`just csharpier-csharp`. Opaque `$L` fragments and raw blocks remain
caller-owned escape hatches and are never reparsed or reformatted.
