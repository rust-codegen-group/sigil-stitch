# Dart Cookbook

Practical, copy-paste-ready recipes for Dart code generation. For the full API of each spec type, see [Building Functions & Fields](functions_and_fields.md), [Building Types & Enums](types_and_enums.md), and [Files & Projects](files_and_projects.md).

## Class with fields and constructor

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::dart::Dart;
# use sigil_stitch::prelude::*;
# fn main() {
let ctor_body = CodeBlock::of("this.repo = repo;\nthis.logger = logger;", ()).unwrap();
let find_body = CodeBlock::of("return repo.findById(id);", ()).unwrap();

let type_spec = TypeSpec::builder("UserService", TypeKind::Class)
    .doc("Service for managing users.")
    .add_field(FieldSpec::builder("repo", TypeName::primitive("UserRepository")).build().unwrap())
    .add_field(
        FieldSpec::builder("logger", TypeName::primitive("Logger"))
            .is_readonly()
            .build()
            .unwrap(),
    )
    .add_method(
        FunSpec::builder("UserService")
            .is_constructor()
            .add_param(ParameterSpec::new("repo", TypeName::primitive("UserRepository")).unwrap())
            .add_param(ParameterSpec::new("logger", TypeName::primitive("Logger")).unwrap())
            .body(ctor_body)
            .build()
            .unwrap(),
    )
    .add_method(
        FunSpec::builder("findUser")
            .returns(vec![TypeName::optional(TypeName::primitive("User"))])
            .add_param(ParameterSpec::new("id", TypeName::primitive("String")).unwrap())
            .body(find_body)
            .build()
            .unwrap(),
    )
    .build()
    .unwrap();

let file = FileSpec::builder_with("user_service.dart", Dart::new())
    .add_type(type_spec)
    .build()
    .unwrap();
let output = file.render(80).unwrap();
assert!(output.contains("class UserService {"));
# }
```

```dart
/// Service for managing users.
class UserService {
  UserRepository repo;
  final Logger logger;

  UserService(UserRepository repo, Logger logger) {
    this.repo = repo;
    this.logger = logger;
  }

  User? findUser(String id) {
    return repo.findById(id);
  }
}
```

## Enum

Short enums without member declarations or variant annotations render on a
single line matching `dart format` tall style; longer or annotated enums wrap
onto multiple lines with a trailing comma, and enums with extra members end the
final variant with `;`.

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::dart::Dart;
# use sigil_stitch::prelude::*;
# fn main() {
let type_spec = TypeSpec::builder("Color", TypeKind::Enum)
    .doc("Supported colors.")
    .add_variant(EnumVariantSpec::new("red").unwrap())
    .add_variant(EnumVariantSpec::new("green").unwrap())
    .add_variant(EnumVariantSpec::new("blue").unwrap())
    .build()
    .unwrap();

let file = FileSpec::builder_with("color.dart", Dart::new())
    .add_type(type_spec)
    .build()
    .unwrap();
assert_eq!(
    file.render(80).unwrap(),
    "/// Supported colors.\nenum Color { red, green, blue }\n"
);
# }
```

```dart
/// Supported colors.
enum Color { red, green, blue }
```

## Generic `typedef`, generic class, and `async` function

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::dart::Dart;
# use sigil_stitch::prelude::*;
# use sigil_stitch::spec::where_spec::TypeArgument;
# fn main() {
let user = TypeName::importable("package:myapp/models/user.dart", "User");
let alias = TypeSpec::builder("ResultMap", TypeKind::TypeAlias)
    .add_generic_param(GenericParamSpec::single("K").unwrap())
    .add_generic_param(GenericParamSpec::single("V").unwrap())
    .extends(TypeName::map(
        TypeName::primitive("K"),
        TypeName::array(TypeName::primitive("V")),
    ))
    .build()
    .unwrap();

let repo = TypeSpec::builder("Repository", TypeKind::Class)
    .add_generic_param(GenericParamSpec::single("T").unwrap())
    .add_field(
        FieldSpec::builder("items", TypeName::array(TypeName::primitive("T")))
            .is_readonly()
            .build()
            .unwrap(),
    )
    .build()
    .unwrap();

let fetch = FunSpec::builder("fetchUser")
    .is_async()
    .returns(vec![TypeName::application(
        TypeName::primitive("Future"),
        vec![TypeArgument::Single(user)],
    )])
    .add_param(ParameterSpec::new("id", TypeName::primitive("String")).unwrap())
    .body(CodeBlock::of("return api.fetchUser(id);", ()).unwrap())
    .build()
    .unwrap();

let file = FileSpec::builder_with("api.dart", Dart::new())
    .add_type(alias)
    .add_type(repo)
    .add_function(fetch)
    .build()
    .unwrap();
let output = file.render(80).unwrap();
assert_eq!(
    output,
    "import 'package:myapp/models/user.dart';\n\n\
     typedef ResultMap<K, V> = Map<K, List<V>>;\n\n\
     class Repository<T> {\n  final List<T> items;\n}\n\n\
     Future<User> fetchUser(String id) async {\n  return api.fetchUser(id);\n}\n"
);
# }
```

```dart
import 'package:myapp/models/user.dart';

typedef ResultMap<K, V> = Map<K, List<V>>;

class Repository<T> {
  final List<T> items;
}

Future<User> fetchUser(String id) async {
  return api.fetchUser(id);
}
```

## Sealed closed sum

```rust
# extern crate sigil_stitch;
# use sigil_stitch::lang::dart::Dart;
# use sigil_stitch::prelude::*;
# fn main() {
let outcome = ClosedSumSpec::builder("Outcome")
    .doc("Sealed job outcome.")
    .add_case(ClosedSumCaseSpec::builder("Pending").build().unwrap())
    .add_case(
        ClosedSumCaseSpec::record(
            "Done",
            vec![FieldSpec::of("code", TypeName::primitive("int"))],
        )
        .unwrap(),
    )
    .build()
    .unwrap();

let file = FileSpec::builder_with("outcome.dart", Dart::new())
    .add_closed_sum(outcome)
    .build()
    .unwrap();
let output = file.render(80).unwrap();
assert_eq!(
    output,
    concat!(
        "/// Sealed job outcome.\n",
        "sealed class Outcome {\n",
        "  const Outcome._();\n",
        "}\n\n",
        "final class OutcomePending extends Outcome {\n",
        "  const OutcomePending._() : super._();\n",
        "  static const OutcomePending instance = OutcomePending._();\n",
        "}\n\n",
        "final class OutcomeDone extends Outcome {\n",
        "  const OutcomeDone(this.code) : super._();\n",
        "  final int code;\n",
        "}\n",
    )
);
# }
```

```dart
/// Sealed job outcome.
sealed class Outcome {
  const Outcome._();
}

final class OutcomePending extends Outcome {
  const OutcomePending._() : super._();
  static const OutcomePending instance = OutcomePending._();
}

final class OutcomeDone extends Outcome {
  const OutcomeDone(this.code) : super._();
  final int code;
}
```

## Width-aware layout and `dart format` compatibility

Dart declarations, type expressions, functions, constructors, fields, enums,
sealed closed sums, imports, and `sigil_quote!(Dart { ... })` structured forms
lower into grammar-neutral layout capsules so rendered Dart code (using Dart's
canonical 2-space indent, `Dart::new()`) matches `dart format` (Dart SDK
`3.14.5`, `dart_style 3.1.14` tall style), verified as fixed points across
widths 40, 45, 50, 60, 80, and 100 for declaration/function suites, widths
40, 60, 80, and 100 for type/field/closed-sum/import and quoted
call/collection/switch/cascade suites, and widths 60, 80, and 100 for the
quoted control-flow suite:

- **Generics vs delimited lists**: Type arguments (`List<T>`, `Map<K, V>`,
  `Base<A, B>`) and declaration type parameters (`<T extends Bound>`) wrap at
  `+1x` indent with **zero trailing commas** (`TrailingCommaPolicy::Never`),
  breaking `extends Bound` at `+2x` only when the type parameter name is long
  enough to save horizontal width; function/constructor/callable parameters,
  calls, lists `[...]`, maps/sets `{...}`, and multi-element/named records
  wrap at `+1x` indent with `IfBroken` trailing commas (while single-element
  `(T,)` records always retain their comma).
- **Headers, delegations, enums, and empty bodies**: `extends` and `implements`
  clauses wrap at `+2x` (with wrapped `extends` bases and `implements` items at
  `+4x` and broken `<...>`/`extends` cascading into following clauses); return-type-to-name and
  field-type-to-name breaks stay at `+0x`; constructor delegations
  `: super(...)` / `: this(...)` follow the parameter list (breaking at `+1x`
  after flat parameters and aligning wrapped delegation arguments at `+3x` /
  `)` at `+2x`); empty class/abstract-class/function/method bodies collapse to
  `{}`; simple enums stay inline when they fit and wrap with a trailing comma
  when overflowing (or `;` followed by a blank line before extra members); and
  imports render in three sorted groups (`dart:`, `package:`, relative) with a
  single trailing newline on import-only files.
- **Quoted Dart syntax**: `sigil_quote!(Dart { ... })` handles calls (including
  hugging a single trailing untyped `{...}` / `[...]` / `const {...}` /
  `const [...]` argument onto the call header line and forcing nested non-empty
  collections to split), parameters (including sole named `({ ... })`, sole optional `([ ... ])`, and
  mixed `(String url, {required String host, int port = 8080})` /
  `(String url, [int? retries])` lists), `<...>` generics with relational
  comparison downgrading and tight `<K, V>{...}` / `const <K, V>{}` /
  `<T>[...]` collection literals, `...` / `...?` spread operators,
  `async*` / `sync*` / `yield*` generators, `operator ==(...)` / `operator []=`
  declarations, nullable `?` / `?[...]` / `as T?` / `is! T?` inside ternaries,
  `??=` compound assignment, single (`+1x` on overflow) and multi (`+1x`
  always broken) cascades `..` / `?..`, constructor ` : ` spacing without
  breaking `for (final (a: x) in pairs)`, `try`/`on`/`catch`/`finally` and
  `do`/`while` chaining, `switch` statement body indentation (+1x `case:` /
  +2x body) separate from Dart 3 `switch` expressions, semicolon-terminated
  closures/switch expressions, four-tier block-like `=`/`=>` and three-tier
  standard `=` RHS wrapping, and deferred inline `$comment(...)` suffixes.
- **Intentional boundaries**: `dart format` only formats with Dart's standard
  2-space indentation (`Dart::new()`); mixed positional + named/optional
  parameter lists in `sigil_quote!` assume Dart's 2-space indent for the first
  optional line when broken. Opaque `$L` fragments, raw bodies, dot-chain
  wrapping, and multi-line expressions inside raw strings remain caller-owned
  escape hatches and are never reparsed or reformatted.

Verify structured Dart fixtures against the pinned Dart SDK `3.14.5` oracle
with `just dart-format-dart`.
