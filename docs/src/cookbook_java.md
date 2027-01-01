# Java Cookbook

Practical, copy-paste-ready recipes for Java code generation. For the full API of each spec type, see [Building Functions & Fields](functions_and_fields.md), [Building Types & Enums](types_and_enums.md), and [Files & Projects](files_and_projects.md).

## Class with annotations

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# use sigil_stitch::spec::annotation_spec::AnnotationSpec;
# fn main() {
let inject = AnnotationSpec::new("Inject");

let body = CodeBlock::of("return repository.findById(id)", ()).unwrap();

let type_spec = TypeSpec::builder("UserService", TypeKind::Class)
    .visibility(Visibility::Public)
    .add_field(
        FieldSpec::builder("repository", TypeName::primitive("UserRepository"))
            .visibility(Visibility::Private)
            .annotate(inject)
            .build()
            .unwrap(),
    )
    .add_method(
        FunSpec::builder("getUser")
            .visibility(Visibility::Public)
            .add_param(ParameterSpec::new("id", TypeName::primitive("String")).unwrap())
            .returns(vec![TypeName::primitive("User")])
            .body(body)
            .build()
            .unwrap(),
    )
    .build()
    .unwrap();
# }
```

```java
public class UserService {
    @Inject
    private UserRepository repository;

    public User getUser(String id) {
        return repository.findById(id);
    }
}
```

Java ignores Unicode format characters when comparing field identifiers.
For example, `ab` and `a\u{200c}b` (with a zero-width non-joiner in the
Rust input) cannot coexist. The same check applies to record components:
inserting a format character does not make `getClass` a legal component.

## Interface

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("Repository", TypeKind::Interface)
    .visibility(Visibility::Public)
    .add_generic_param(GenericParamSpec::single("T").unwrap())
    .doc("Generic data repository.")
    .add_method(
        FunSpec::builder("findById")
            .returns(vec![TypeName::primitive("T")])
            .add_param(ParameterSpec::new("id", TypeName::primitive("String")).unwrap())
            .build()
            .unwrap(),
    )
    .add_method(
        FunSpec::builder("save")
            .returns(vec![TypeName::primitive("void")])
            .add_param(ParameterSpec::new("entity", TypeName::primitive("T")).unwrap())
            .build()
            .unwrap(),
    )
    .add_method(
        FunSpec::builder("delete")
            .returns(vec![TypeName::primitive("void")])
            .add_param(ParameterSpec::new("id", TypeName::primitive("String")).unwrap())
            .build()
            .unwrap(),
    )
    .build()
    .unwrap();
# }
```

```java
/**
 * Generic data repository.
 */
public interface Repository<T> {
    T findById(String id);

    void save(T entity);

    void delete(String id);
}
```

## Enum

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("Color", TypeKind::Enum)
    .visibility(Visibility::Public)
    .doc("Supported colors.")
    .add_variant(EnumVariantSpec::new("RED").unwrap())
    .add_variant(EnumVariantSpec::new("GREEN").unwrap())
    .add_variant(EnumVariantSpec::new("BLUE").unwrap())
    .build()
    .unwrap();
# }
```

```java
/**
 * Supported colors.
 */
public enum Color {
    RED,
    GREEN,
    BLUE
}
```

## Abstract class

```rust
# extern crate sigil_stitch;
# use sigil_stitch::prelude::*;
# fn main() {
let desc_body = CodeBlock::of("return this.getClass().getSimpleName();", ()).unwrap();

let type_spec = TypeSpec::builder("Shape", TypeKind::Class)
    .visibility(Visibility::Public)
    .doc("Abstract shape.")
    .add_method(
        FunSpec::builder("describe")
            .visibility(Visibility::Public)
            .returns(vec![TypeName::primitive("String")])
            .body(desc_body)
            .build()
            .unwrap(),
    )
    .add_method(
        FunSpec::builder("area")
            .visibility(Visibility::Public)
            .is_abstract()
            .returns(vec![TypeName::primitive("double")])
            .build()
            .unwrap(),
    )
    .is_abstract()
    .build()
    .unwrap();
# }
```

```java
/**
 * Abstract shape.
 */
public abstract class Shape {
    public String describe() {
        return this.getClass().getSimpleName();
    }

    public abstract double area();
}
```

## Width-aware layout and `google-java-format` compatibility

Java declarations, type expressions, sealed closed sums, imports, and
`sigil_quote!(Java { ... })` structured forms lower into grammar-neutral layout
capsules so rendered Java code matches `google-java-format 2.0.0` across widths
60, 80, and 100 in both `--aosp` (`Java::new()`, 4-space block / 8-space
continuation) and `--google-style` (`Java::new().with_indent("  ")`, 2-space
block / 4-space continuation):

- **Three-tier delimited lists**: Parameters, call arguments, generic type
  parameters/arguments, enum constructor arguments, and record components try
  inline (`Flat`), then break after `(`/`<` onto one `+2x`-indented line
  (`AllLinesFlat`), then one item per `+2x`-indented line (`Fallback`) with zero
  trailing commas and `)`/`>` attached to the last item.
- **Headers, clauses, and empty bodies**: `extends`, `implements`, and `throws`
  clauses wrap cleanly at `+2x` (with `+4x` continuation lines), empty
  classes/interfaces/enums/methods emit single-line `{}`, and sealed closed-sum
  unit cases render `enum Empty implements Outcome {\n    INSTANCE\n}`.
- **Fields and quoted statements**: Long field `Type name = init;` declarations
  and quoted assignments break after `=` at `+2x`, array initializers wrap at
  `+1x` with `}` on its own line, `try`/`catch`/`finally` and
  `do { ... } while (...);` chain on closing braces, `String... args` and
  `u -> u.isActive()` preserve Java spacing, and inline `$comment(...)` stays
  deferred after `,` and `;`.

Verify structured Java fixtures against the pinned `google-java-format 2.0.0`
oracle with `just google-java-format-java`. Opaque `$L` fragments and raw blocks
remain caller-owned escape hatches and are never reparsed or reformatted.
