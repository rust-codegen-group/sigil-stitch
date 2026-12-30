# TypeScript Cookbook

Practical, copy-paste-ready recipes for TypeScript code generation. For the full API of each spec type, see [Building Functions & Fields](functions_and_fields.md), [Building Types & Enums](types_and_enums.md), and [Files & Projects](files_and_projects.md).

## Class with imports

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let user_type = TypeName::importable_type("./models", "User");
let repo_type = TypeName::importable("./repository", "UserRepository");

let body = CodeBlock::of("return this.repo.findById(id)", ()).unwrap();

let type_spec = TypeSpec::builder("UserService", TypeKind::Class)
    .visibility(Visibility::Public)
    .add_field(
        FieldSpec::builder("repo", repo_type.clone())
            .visibility(Visibility::Private)
            .is_readonly()
            .build()
            .unwrap(),
    )
    .add_method(
        FunSpec::builder("getUser")
            .is_async()
            .add_param(ParameterSpec::new("id", TypeName::primitive("string")).unwrap())
            .returns(vec![TypeName::application(TypeName::primitive("Promise"), vec![TypeArgument::Single(user_type)])])
            .body(body)
            .build()
            .unwrap(),
    )
    .build()
    .unwrap();

let output = FileSpec::builder("user_service.ts")
    .add_type(type_spec)
    .build()
    .unwrap()
    .render(80)
    .unwrap();
# }
```

```typescript
import type { User } from './models'
import { UserRepository } from './repository'

export class UserService {
    private readonly repo: UserRepository;

    async getUser(id: string): Promise<User> {
        return this.repo.findById(id)
    }
}
```

In TypeScript and JavaScript, field names are compared as property keys:
`repo`, `"repo"`, and `"\u0072epo"` denote one key, as do `0x10` and `"16"`.
Public instance and static keys are separate. A private name such as `#repo`
belongs to the class, not to the public string key `"#repo"`. Use a quoted
string for a key such as `"1n"`; TypeScript rejects BigInt literal names.

## Interface with generics

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("Repository", TypeKind::Interface)
    .visibility(Visibility::Public)
    .add_generic_param(GenericParamSpec::single("T").unwrap())
    .add_method(
        FunSpec::builder("findById")
            .add_param(ParameterSpec::new("id", TypeName::primitive("string")).unwrap())
            .returns(vec![TypeName::application(TypeName::primitive("Promise"), vec![TypeArgument::Single(TypeName::primitive("T"))])])
            .build()
            .unwrap(),
    )
    .add_method(
        FunSpec::builder("save")
            .add_param(ParameterSpec::new("entity", TypeName::primitive("T")).unwrap())
            .returns(vec![TypeName::application(TypeName::primitive("Promise"), vec![TypeArgument::Single(TypeName::primitive("void"))])])
            .build()
            .unwrap(),
    )
    .build()
    .unwrap();
# }
```

```typescript
export interface Repository<T> {
    findById(id: string): Promise<T>;
    save(entity: T): Promise<void>;
}
```

## Type alias

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("UserId", TypeKind::TypeAlias)
    .visibility(Visibility::Public)
    .extends(TypeName::primitive("string"))
    .build()
    .unwrap();
# }
```

```typescript
export type UserId = string;
```

## Enum

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("Direction", TypeKind::Enum)
    .visibility(Visibility::Public)
    .add_variant(
        EnumVariantSpec::builder("Up")
            .discriminant(CodeBlock::of("'UP'", ()).unwrap())
            .build()
            .unwrap(),
    )
    .add_variant(
        EnumVariantSpec::builder("Down")
            .discriminant(CodeBlock::of("'DOWN'", ()).unwrap())
            .build()
            .unwrap(),
    )
    .add_variant(
        EnumVariantSpec::builder("Left")
            .discriminant(CodeBlock::of("'LEFT'", ()).unwrap())
            .build()
            .unwrap(),
    )
    .add_variant(
        EnumVariantSpec::builder("Right")
            .discriminant(CodeBlock::of("'RIGHT'", ()).unwrap())
            .build()
            .unwrap(),
    )
    .build()
    .unwrap();
# }
```

```typescript
export enum Direction {
  Up = 'UP',
  Down = 'DOWN',
  Left = 'LEFT',
  Right = 'RIGHT',
}
```

## Abstract class

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let body = CodeBlock::of("console.log('handled')", ()).unwrap();

let type_spec = TypeSpec::builder("BaseController", TypeKind::Class)
    .visibility(Visibility::Public)
    .is_abstract()
    .add_method(
        FunSpec::builder("handleRequest")
            .is_abstract()
            .add_param(ParameterSpec::new("req", TypeName::primitive("Request")).unwrap())
            .returns(vec![TypeName::primitive("Response")])
            .build()
            .unwrap(),
    )
    .add_method(
        FunSpec::builder("log")
            .visibility(Visibility::Protected)
            .body(body)
            .build()
            .unwrap(),
    )
    .build()
    .unwrap();
# }
```

```typescript
export abstract class BaseController {
  abstract handleRequest(req: Request): Response;

  protected log() {
    console.log('handled')
  }
}
```

## Quoted layout and inline comments

`sigil_quote!(TypeScript { ... })` applies width-aware layout to object/array
literals, calls, parameters, destructuring, and generic lists, hugs single
object/array call arguments, and keeps inline `$comment(...)` suffixes after
semicolons and commas:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::typescript::TypeScript;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), SigilStitchError> {
let account = TypeName::union(vec![
    TypeName::primitive("VeryLongUserAccount"),
    TypeName::primitive("VeryLongAdminAccount"),
]);
let block = sigil_quote!(TypeScript {
    type Account = $T(account);
    const client = createClient({ host: $S("localhost"), $comment("primary host") port: 8080 }) $comment("configured");
})?;

let rendered = FileSpec::builder_with("client.ts", TypeScript::new())
    .add_code(block)
    .build()?
    .render(40)?;
assert_eq!(
    rendered,
    concat!(
        "type Account =\n",
        "  | VeryLongUserAccount\n",
        "  | VeryLongAdminAccount;\n",
        "const client = createClient({\n",
        "  host: 'localhost', // primary host\n",
        "  port: 8080,\n",
        "}); // configured\n",
    )
);
# Ok(())
# }
```
