# C++ Cookbook

Practical, copy-paste-ready recipes for C++ code generation. For the full API of each spec type, see [Building Functions & Fields](functions_and_fields.md), [Building Types & Enums](types_and_enums.md), and [Files & Projects](files_and_projects.md).

## Class with template

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let body = CodeBlock::of("data_.push_back(value)", ()).unwrap();

let type_spec = TypeSpec::builder("Stack", TypeKind::Class)
    .add_generic_param(GenericParamSpec::single("T").unwrap())
    .add_field(
        FieldSpec::builder("data_", TypeName::application(TypeName::primitive("std::vector"), vec![TypeArgument::Single(TypeName::primitive("T"))]))
            .visibility(Visibility::Private)
            .build()
            .unwrap(),
    )
    .add_method(
        FunSpec::builder("push")
            .visibility(Visibility::Public)
            .add_param(ParameterSpec::new("value", TypeName::reference(TypeName::primitive("T"))).unwrap())
            .body(body)
            .build()
            .unwrap(),
    )
    .build()
    .unwrap();
# }
```

```cpp
template <typename T>
class Stack {
private:
    std::vector<T> data_;

public:
    void push(const T& value) {
        data_.push_back(value);
    }
};
```

## Using alias (C++ type alias)

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("StringVec", TypeKind::TypeAlias)
    .extends(TypeName::application(TypeName::primitive("std::vector"), vec![TypeArgument::Single(TypeName::primitive("std::string"))]))
    .build()
    .unwrap();
# }
```

```cpp
using StringVec = std::vector<std::string>;
```

## Enum class

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("Color", TypeKind::Enum)
    .doc("Available colors.")
    .add_variant(EnumVariantSpec::new("Red").unwrap())
    .add_variant(EnumVariantSpec::new("Green").unwrap())
    .add_variant(EnumVariantSpec::new("Blue").unwrap())
    .build()
    .unwrap();
# }
```

```cpp
/// Available colors.
enum class Color {
    Red,
    Green,
    Blue
};
```

## Virtual method

C++ abstract classes with pure virtual methods require the `extra_member` escape hatch. Use `FunSpec::emit()` to render each method signature as a `CodeBlock`, then attach it to the type via `extra_member`.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::lang::cpp::Cpp;
# fn main() {
fn emit_fun(fun: &FunSpec) -> CodeBlock {
    let lang = Cpp::new();
    fun.emit(&lang, DeclarationContext::Member).unwrap()
}

let mut pub_section = CodeBlock::builder();
pub_section.add("%<", ());
pub_section.add("public:", ());
pub_section.add_line();
pub_section.add("%>", ());

pub_section.add_code(emit_fun(
    &FunSpec::builder("area")
        .is_abstract()
        .returns(vec![TypeName::primitive("double")])
        .suffix("const")
        .suffix("= 0")
        .build()
        .unwrap(),
));

pub_section.add_line();
pub_section.add_code(emit_fun(
    &FunSpec::builder("~Shape")
        .is_abstract()
        .suffix("= default")
        .build()
        .unwrap(),
));

let type_spec = TypeSpec::builder("Shape", TypeKind::Class)
    .doc("Abstract shape base class.")
    .extra_member(pub_section.build().unwrap())
    .build()
    .unwrap();
# }
```

```cpp
/// Abstract shape base class.
class Shape {
public:
    virtual double area() const = 0;

    virtual ~Shape() = default;
};
```

## Namespace wrapping

Use `FileSpec::add_raw` to wrap generated code in a namespace block.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let mut b = CodeBlock::builder();
b.add("int square(int x) {", ());
b.add_line();
b.add("%>", ());
b.add("return x * x;", ());
b.add_line();
b.add("%<", ());
b.add("}", ());
b.add_line();
let block = b.build().unwrap();

let file = FileSpec::builder("math.hpp")
    .header(CodeBlock::of("#pragma once", ()).unwrap())
    .add_raw("namespace math {\n")
    .add_code(block)
    .add_raw("\n} // namespace math\n")
    .build()
    .unwrap();
let output = file.render(80).unwrap();
# }
```

```cpp
#pragma once

namespace math {

int square(int x) {
    return x * x;
}


} // namespace math
```

## Width-aware layout and `clang-format` compatibility

C++ specs and `sigil_quote!(Cpp { ... })` lower template headers, inheritance
lists, constructor initializers, calls, braced initializers, and aligned
trailing comments into structured `LayoutBlock` capsules so rendered C++ matches
the pinned `clang-format 23.1.8` profile across narrow and wide widths:

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::cpp::Cpp;
# use sigil_stitch::prelude::*;
# fn main() -> Result<(), SigilStitchError> {
let entry = TypeSpec::builder("MapEntry", TypeKind::Class)
    .add_generic_param(GenericParamSpec::single("FirstKey")?)
    .add_generic_param(GenericParamSpec::single("SecondValue")?)
    .extends(TypeName::primitive("BaseEntity"))
    .extends(TypeName::primitive("Serializable"))
    .build()?;

let body = sigil_quote!(Cpp {
    auto cfg = Config{.host_name = "localhost", .port_number = 8080};
    int a = 1 $comment("short");
    int longer_name = 2 $comment("aligned");
})?;

let init = FunSpec::builder("init_service")
    .returns(vec![TypeName::primitive("void")])
    .body(body)
    .build()?;

let output = FileSpec::builder_with("entry.hpp", Cpp::header())
    .add_type(entry)
    .add_function(init)
    .build()?
    .render(40)?;
assert!(output.contains("template <\n    typename FirstKey,\n    typename SecondValue\n>"));
assert!(output.contains("class MapEntry :\n    public BaseEntity,\n    public Serializable {"));
assert!(output.contains("int a = 1;           // short"));
assert!(output.contains("int longer_name = 2; // aligned"));
# Ok(())
# }
```

Verify structured C++ fixtures against the pinned `clang-format 23.1.8` oracle
with `just clang-format-cpp`. Opaque `$L` content, raw blocks, and unstructured
braces remain caller-owned escape hatches.
