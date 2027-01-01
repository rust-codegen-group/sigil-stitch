# C Cookbook

Practical, copy-paste-ready recipes for C code generation. For the full API of each spec type, see [Building Functions & Fields](functions_and_fields.md), [Building Types & Enums](types_and_enums.md), and [Files & Projects](files_and_projects.md).

## Typedef

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("Meters", TypeKind::TypeAlias)
    .extends(TypeName::primitive("double"))
    .build()
    .unwrap();
# }
```

```c
typedef double Meters;
```

## Struct with fields

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("Config", TypeKind::Struct)
    .doc("Application configuration.")
    .add_field(
        FieldSpec::builder("timeout", TypeName::primitive("int"))
            .build()
            .unwrap(),
    )
    .add_field(
        FieldSpec::builder("name", TypeName::primitive("char*"))
            .build()
            .unwrap(),
    )
    .add_field(
        FieldSpec::builder("verbose", TypeName::primitive("int"))
            .build()
            .unwrap(),
    )
    .build()
    .unwrap();

let file = FileSpec::builder("config.h")
    .header(CodeBlock::of("#pragma once", ()).unwrap())
    .add_type(type_spec)
    .build()
    .unwrap();
let output = file.render(80).unwrap();
# }
```

```c
#pragma once

/* Application configuration. */
struct Config {
    int timeout;
    char* name;
    int verbose;
};
```

## Function declaration

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let fun = FunSpec::builder("process")
    .add_param(ParameterSpec::new("data", TypeName::primitive("const char*")).unwrap())
    .add_param(ParameterSpec::new("len", TypeName::primitive("size_t")).unwrap())
    .returns(vec![TypeName::primitive("int")])
    .build()
    .unwrap();

let file = FileSpec::builder("api.h")
    .add_function(fun)
    .build()
    .unwrap();
let output = file.render(80).unwrap();
# }
```

```c
int process(const char* data, size_t len);
```

## Enum

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("Direction", TypeKind::Enum)
    .doc("Cardinal directions.")
    .add_variant(EnumVariantSpec::new("UP").unwrap())
    .add_variant(EnumVariantSpec::new("DOWN").unwrap())
    .add_variant(EnumVariantSpec::new("LEFT").unwrap())
    .add_variant(EnumVariantSpec::new("RIGHT").unwrap())
    .build()
    .unwrap();
# }
```

```c
/* Cardinal directions. */
enum Direction {
    UP,
    DOWN,
    LEFT,
    RIGHT
};
```

## Function-pointer typedef and narrow wrapping

Long parameter lists in `FunSpec` and callable `TypeSpec::TypeAlias` declarations wrap one parameter per line without trailing commas, matching `clang-format`:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::c::C;
# use sigil_stitch::prelude::*;
# use sigil_stitch::spec::where_spec::{CallableParam, CallableParamPresence};
# fn main() {
let param = |ty: &str| CallableParam::Single {
    name: None,
    type_name: TypeName::primitive(ty),
    presence: CallableParamPresence::Required,
};
let callback = TypeSpec::builder("Callback", TypeKind::TypeAlias)
    .extends(TypeName::callable(
        vec![param("const char*"), param("size_t"), param("int*")],
        vec![TypeName::primitive("void")],
    ))
    .build()
    .unwrap();

let output = FileSpec::builder_with("callback.h", C::header())
    .add_type(callback)
    .build()
    .unwrap()
    .render(40)
    .unwrap();
assert_eq!(
    output,
    "typedef void (*Callback)(\n    const char*,\n    size_t,\n    int*\n);\n"
);
# }
```

## Quoted C with initializers, `do ... while`, `switch`, and inline comments

`sigil_quote!(C { ... })` handles C braced initializers, compound literals, `typedef struct ... Name;`, `do { ... } while (...);`, `switch` case dedenting, `#include <...>` / `#define` lines, and aligned inline `$comment(...)` suffixes:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::c::C;
# use sigil_stitch::prelude::*;
# fn main() {
let block = sigil_quote!(C {
    typedef struct Point {
        int x;
        int y;
    } Point;

    int classify(int code) {
        Point p = (Point){.x = 1, .y = 2};
        do {
            code--;
        } while (code > 0);
        switch (p.x) {
        case 1:
            return 1;
        default:
            return 0;
        }
    }
})
.unwrap();

let output = FileSpec::builder_with("classify.c", C::new())
    .add_code(block)
    .build()
    .unwrap()
    .render(80)
    .unwrap();
assert!(output.contains("} Point;\n"));
assert!(output.contains("} while (code > 0);\n"));
assert!(output.contains("    switch (p.x) {\n    case 1:\n        return 1;\n"));
# }
```
