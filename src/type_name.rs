use crate::import::ImportRef;

/// Whether a structural object member is required or may be omitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum StructuralObjectMemberPresence {
    /// The member must be present on matching values.
    Required,
    /// The member may be omitted on matching values.
    Optional,
}

/// One named member of a [`TypeName::StructuralObject`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum StructuralObjectMember {
    /// A named property signature with an explicit value type.
    Property {
        /// Decoded member name; target adapters choose identifier vs quoted-key spelling.
        name: String,
        /// Property value type.
        type_name: TypeName,
        /// Whether the property may be omitted (distinct from a [`TypeName::Optional`] value type).
        presence: StructuralObjectMemberPresence,
        /// Whether the property is read-only.
        readonly: bool,
    },
    /// A named method signature with ordered callable parameter segments and return slots.
    Method {
        /// Decoded method name; target adapters choose identifier vs quoted-key spelling.
        name: String,
        /// Ordered [`CallableParam`](crate::spec::where_spec::CallableParam) segments.
        parameters: Vec<crate::spec::where_spec::CallableParam>,
        /// Ordered return slots. Empty uses the target's native no-payload convention.
        returns: Vec<TypeName>,
        /// Whether the method may be omitted.
        presence: StructuralObjectMemberPresence,
    },
}

impl StructuralObjectMember {
    /// Create a required mutable property member.
    pub fn property(name: impl Into<String>, type_name: TypeName) -> Self {
        Self::Property {
            name: name.into(),
            type_name,
            presence: StructuralObjectMemberPresence::Required,
            readonly: false,
        }
    }

    /// Create a required read-only property member.
    pub fn readonly_property(name: impl Into<String>, type_name: TypeName) -> Self {
        Self::Property {
            name: name.into(),
            type_name,
            presence: StructuralObjectMemberPresence::Required,
            readonly: true,
        }
    }

    /// Create a required method member with ordered parameter segments and return slots.
    pub fn method(
        name: impl Into<String>,
        parameters: Vec<crate::spec::where_spec::CallableParam>,
        returns: Vec<TypeName>,
    ) -> Self {
        Self::Method {
            name: name.into(),
            parameters,
            returns,
            presence: StructuralObjectMemberPresence::Required,
        }
    }

    /// Set whether this member is required or optional.
    pub fn with_presence(mut self, presence: StructuralObjectMemberPresence) -> Self {
        match &mut self {
            Self::Property {
                presence: current, ..
            }
            | Self::Method {
                presence: current, ..
            } => *current = presence,
        }
        self
    }

    /// Mark this member as optional (may be omitted).
    pub fn optional(self) -> Self {
        self.with_presence(StructuralObjectMemberPresence::Optional)
    }
}

/// A type name reference in generated code.
///
/// `TypeName` represents a type as it should appear in the output. The
/// [`Importable`](TypeName::Importable) variant automatically tracks imports
/// through the two-pass rendering system, so using a `TypeName` with `%T` in a
/// `CodeBlock` is enough to generate the corresponding import statement.
///
/// Variants cover common type constructs across all supported languages:
/// arrays, generics, unions, optionals, maps, pointers, slices, and function types.
/// Use [`TypeName::raw()`] as an escape hatch for forms not covered by the model.
///
/// # Examples
///
/// ```
/// use sigil_stitch::prelude::{TypeName, TypeArgument};
///
/// // Importable type (generates `import { User } from './models'`):
/// let user = TypeName::importable("./models", "User");
///
/// // Primitive (no import needed):
/// let num = TypeName::primitive("number");
///
/// // Generic: Promise<User>
/// let promise = TypeName::application(
///     TypeName::primitive("Promise"),
///     vec![TypeArgument::Single(user)],
/// );
///
/// // Optional: string | null
/// let maybe_str = TypeName::optional(TypeName::primitive("string"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum TypeName {
    /// A type that requires an import statement.
    Importable {
        /// The module path to import from.
        module: String,
        /// The type name being imported.
        name: String,
        /// Whether this is a type-only import.
        is_type_only: bool,
        /// Optional preferred alias for this import (e.g., `Foo as Bar`).
        alias: Option<String>,
        /// When true, request an inline qualified reference such as
        /// `serde_json::Value` and skip import generation. The selected language
        /// lowerer must represent that intent exactly or reject it.
        #[serde(default)]
        qualified: bool,
    },
    /// A primitive/built-in type (no import needed).
    Primitive(String),
    /// Array type. TS: `T[]`, Go: `[]T`, Rust: `Vec<T>`.
    Array(Box<TypeName>),
    /// Readonly array type. TS: `readonly T[]`. Targets without an exact
    /// representation may reject it.
    ReadonlyArray(Box<TypeName>),
    /// A named type-level parameter reference.
    Parameter(String),
    /// A structured type application whose arguments may include expansions.
    Application {
        /// The applied type-level constructor or symbol.
        base: Box<TypeName>,
        /// Ordered scalar and expansion arguments.
        arguments: Vec<crate::spec::where_spec::TypeArgument>,
    },
    /// Union type. TS: `A | B | C`.
    Union(Vec<TypeName>),
    /// Intersection type. TS: `A & B`.
    Intersection(Vec<TypeName>),
    /// Pointer type. Go: `*T`.
    Pointer(Box<TypeName>),
    /// Slice type. Go: `[]T`.
    Slice(Box<TypeName>),
    /// Map type. Go: `map[K]V`, TS: `Record<K, V>`.
    Map {
        /// The key type.
        key: Box<TypeName>,
        /// The value type.
        value: Box<TypeName>,
    },
    /// Optional type. TS: `T | null`, Rust: `Option<T>`.
    Optional(Box<TypeName>),
    /// Tuple type. Rust: `(A, B)`, TS: `[A, B]`, Python: `tuple[A, B]`.
    Tuple(Vec<TypeName>),
    /// Reference type. Rust: `&T` / `&mut T` / `&'a T`, C++: `const T&` / `T&`.
    Reference {
        /// The referenced type.
        inner: Box<TypeName>,
        /// Whether the reference is mutable.
        mutable: bool,
        /// Optional lifetime (Rust only, e.g., `'a`).
        #[serde(default)]
        lifetime: Option<String>,
    },
    /// Associated/path-dependent type. Rust: `<T as Iterator>::Item`, TS: `T["key"]`.
    AssociatedType {
        /// The base type (e.g., `T`, `Vec<i32>`).
        base: Box<TypeName>,
        /// Optional qualifier trait (Rust: `Iterator` in `<T as Iterator>::Item`).
        qualifier: Option<Box<TypeName>>,
        /// The projected member name (e.g., `"Item"`, `"key"`).
        member: String,
    },
    /// `impl Trait` bounds. Rust: `impl Display + Debug`.
    ImplTrait {
        /// The trait bounds.
        bounds: Vec<TypeName>,
    },
    /// `dyn Trait` bounds. Rust: `dyn Error + Send`.
    DynTrait {
        /// The trait bounds.
        bounds: Vec<TypeName>,
    },
    /// Wildcard type. Java: `?`, `? extends T`, `? super T`. Kotlin: `*`, `out T`, `in T`.
    Wildcard {
        /// Upper bound (Java: `? extends T`, Kotlin: `out T`).
        upper_bound: Option<Box<TypeName>>,
        /// Lower bound (Java: `? super T`, Kotlin: `in T`).
        lower_bound: Option<Box<TypeName>>,
    },
    /// A callable type with labelled, optional, repeated, and expanded segments.
    Callable {
        /// Ordered [`CallableParam`](crate::spec::where_spec::CallableParam) segments.
        parameters: Vec<crate::spec::where_spec::CallableParam>,
        /// Ordered return slots. Empty uses the target's native no-payload convention.
        /// A tuple-valued result occupies one slot.
        returns: Vec<TypeName>,
    },
    /// Raw string escape hatch. No import tracking.
    Raw(String),
    /// One decoded string value used as an exact singleton type.
    ///
    /// The selected language owns quoting and escaping. Languages without
    /// string singleton types reject this variant.
    StringLiteral(String),
    /// One exact integer value stored as canonical ASCII decimal text.
    ///
    /// Valid text is `0` or an optional minus followed by a nonzero digit and
    /// further digits. There is no machine-word bound. Construction and Serde
    /// decoding do not validate the text; intrinsic validation rejects other
    /// spellings before language lowering. The target preserves the integer
    /// exactly or rejects it, without widening or switching to BigInt.
    IntegerLiteral(String),
    /// An anonymous structural object type with named [`StructuralObjectMember`] entries.
    ///
    /// Member names are decoded strings; the selected language adapter chooses
    /// identifier vs quoted-key spelling and owns layout or rejection. An empty
    /// member list is valid.
    StructuralObject(Vec<StructuralObjectMember>),
}

impl TypeName {
    /// Create an importable type name.
    pub fn importable(module: &str, name: &str) -> Self {
        TypeName::Importable {
            module: module.to_string(),
            name: name.to_string(),
            is_type_only: false,
            alias: None,
            qualified: false,
        }
    }

    /// Create a type-only importable type name (TypeScript `import type`).
    pub fn importable_type(module: &str, name: &str) -> Self {
        TypeName::Importable {
            module: module.to_string(),
            name: name.to_string(),
            is_type_only: true,
            alias: None,
            qualified: false,
        }
    }

    /// Create a primitive type name (no import).
    pub fn primitive(name: &str) -> Self {
        TypeName::Primitive(name.to_string())
    }

    /// Create a qualified type name that renders inline as `module{sep}name`.
    ///
    /// The selected language lowerer owns the separator and complete spelling.
    /// No import statement is generated. A language that cannot preserve the
    /// qualified reference returns `UnsupportedTypeName` during source
    /// preparation rather than silently removing the module.
    ///
    /// ```ignore
    /// TypeName::qualified("serde_json", "Value")      // Rust: serde_json::Value
    /// TypeName::qualified("super", "Foo")              // Rust: super::Foo
    /// TypeName::qualified("java.util", "HashMap")      // Java: java.util.HashMap
    /// ```
    pub fn qualified(module: &str, name: &str) -> Self {
        TypeName::Importable {
            module: module.to_string(),
            name: name.to_string(),
            is_type_only: false,
            alias: None,
            qualified: true,
        }
    }

    /// Returns true if this type name renders to an empty string.
    ///
    /// Used by `ParameterSpec` to skip the type annotation when no type
    /// is specified (e.g., Python's bare `self` parameter).
    pub fn is_empty(&self) -> bool {
        matches!(self, TypeName::Primitive(s) | TypeName::Raw(s) if s.is_empty())
    }

    /// Set a preferred import alias for this type name.
    ///
    /// When a TypeName has an alias, the import statement will use it
    /// (e.g., `import { Foo as Bar }`) and `%T` rendering will emit the alias.
    ///
    /// Only affects `Importable` variants; other variants are returned unchanged.
    pub fn with_alias(mut self, alias: &str) -> Self {
        if let TypeName::Importable {
            alias: ref mut a, ..
        } = self
        {
            *a = Some(alias.to_string());
        }
        self
    }

    /// Mark this type for qualified inline rendering (`module{sep}name`).
    ///
    /// When qualified, no import statement is generated and the type renders
    /// with its full module path. Only affects `Importable` variants; other
    /// variants are returned unchanged.
    ///
    /// See [`TypeName::qualified()`] for the exact-or-reject behavior.
    pub fn qualify(mut self) -> Self {
        if let TypeName::Importable {
            qualified: ref mut q,
            ..
        } = self
        {
            *q = true;
        }
        self
    }

    /// Create an array type.
    pub fn array(inner: TypeName) -> Self {
        TypeName::Array(Box::new(inner))
    }

    /// Create a readonly array type (TypeScript: `readonly T[]`).
    ///
    /// Unlike [`TypeName::array`], this requires preservation of the readonly
    /// distinction. A target without a matching type can reject it.
    pub fn readonly_array(inner: TypeName) -> Self {
        TypeName::ReadonlyArray(Box::new(inner))
    }

    /// Create a named type-level parameter reference.
    pub fn parameter(name: impl Into<String>) -> Self {
        TypeName::Parameter(name.into())
    }

    /// Create a structured type application.
    pub fn application(
        base: TypeName,
        arguments: Vec<crate::spec::where_spec::TypeArgument>,
    ) -> Self {
        TypeName::Application {
            base: Box::new(base),
            arguments,
        }
    }

    /// Create a union type (e.g., `A | B | C`).
    pub fn union(members: Vec<TypeName>) -> Self {
        TypeName::Union(members)
    }

    /// Create an intersection type (e.g., `A & B`).
    pub fn intersection(members: Vec<TypeName>) -> Self {
        TypeName::Intersection(members)
    }

    /// Create a pointer type (e.g., Go `*T`).
    pub fn pointer(inner: TypeName) -> Self {
        TypeName::Pointer(Box::new(inner))
    }

    /// Create a slice type (e.g., Go `[]T`).
    pub fn slice(inner: TypeName) -> Self {
        TypeName::Slice(Box::new(inner))
    }

    /// Create a map type (e.g., `map[K]V`).
    pub fn map(key: TypeName, value: TypeName) -> Self {
        TypeName::Map {
            key: Box::new(key),
            value: Box::new(value),
        }
    }

    /// Create an optional type.
    pub fn optional(inner: TypeName) -> Self {
        TypeName::Optional(Box::new(inner))
    }

    /// Create a tuple type (e.g., Rust `(A, B)`, TS `[A, B]`).
    pub fn tuple(elements: Vec<TypeName>) -> Self {
        TypeName::Tuple(elements)
    }

    /// Create a unit type (empty tuple: Rust `()`).
    pub fn unit() -> Self {
        TypeName::Tuple(Vec::new())
    }

    /// Create a shared reference type (Rust `&T`, C++ `const T&`).
    pub fn reference(inner: TypeName) -> Self {
        TypeName::Reference {
            inner: Box::new(inner),
            mutable: false,
            lifetime: None,
        }
    }

    /// Create a mutable reference type (Rust `&mut T`, C++ `T&`).
    pub fn reference_mut(inner: TypeName) -> Self {
        TypeName::Reference {
            inner: Box::new(inner),
            mutable: true,
            lifetime: None,
        }
    }

    /// Create a shared reference with a lifetime (Rust `&'a T`).
    pub fn reference_with_lifetime(inner: TypeName, lifetime: &str) -> Self {
        TypeName::Reference {
            inner: Box::new(inner),
            mutable: false,
            lifetime: Some(lifetime.to_string()),
        }
    }

    /// Create a mutable reference with a lifetime (Rust `&'a mut T`).
    pub fn reference_mut_with_lifetime(inner: TypeName, lifetime: &str) -> Self {
        TypeName::Reference {
            inner: Box::new(inner),
            mutable: true,
            lifetime: Some(lifetime.to_string()),
        }
    }

    /// Create a structured callable type.
    pub fn callable(
        parameters: Vec<crate::spec::where_spec::CallableParam>,
        returns: Vec<TypeName>,
    ) -> Self {
        TypeName::Callable {
            parameters,
            returns,
        }
    }

    /// Create a raw type string (escape hatch, no import tracking).
    pub fn raw(s: &str) -> Self {
        TypeName::Raw(s.to_string())
    }

    /// Create an exact string singleton type from its decoded value.
    pub fn string_literal(value: impl Into<String>) -> Self {
        TypeName::StringLiteral(value.into())
    }

    /// Store an exact integer singleton as canonical decimal text.
    ///
    /// This constructor does not parse or normalize its input. Intrinsic
    /// validation accepts `0` or `-?[1-9][0-9]*` and rejects noncanonical text,
    /// including `-0`, plus signs, and leading zeros. The selected language
    /// must then preserve the integer exactly or reject the type.
    pub fn integer_literal(value: impl Into<String>) -> Self {
        TypeName::IntegerLiteral(value.into())
    }

    /// Create an anonymous structural object type with named properties and methods.
    ///
    /// An empty member list is valid (e.g., `{}` in TypeScript).
    pub fn structural_object(members: Vec<StructuralObjectMember>) -> Self {
        TypeName::StructuralObject(members)
    }

    /// Create an associated/path-dependent type with a qualifier.
    ///
    /// Rust: `<base as qualifier>::member` (e.g., `<T as Iterator>::Item`).
    pub fn associated_type(base: TypeName, qualifier: Option<TypeName>, member: &str) -> Self {
        TypeName::AssociatedType {
            base: Box::new(base),
            qualifier: qualifier.map(Box::new),
            member: member.to_string(),
        }
    }

    /// Create a simple member type (no qualifier).
    ///
    /// Rust: `base::member` (e.g., `Self::Output`).
    pub fn member_type(base: TypeName, member: &str) -> Self {
        TypeName::AssociatedType {
            base: Box::new(base),
            qualifier: None,
            member: member.to_string(),
        }
    }

    /// Create an `impl Trait` type (Rust: `impl Display + Debug`).
    pub fn impl_trait(bounds: Vec<TypeName>) -> Self {
        TypeName::ImplTrait { bounds }
    }

    /// Create a `dyn Trait` type (Rust: `dyn Error + Send`).
    pub fn dyn_trait(bounds: Vec<TypeName>) -> Self {
        TypeName::DynTrait { bounds }
    }

    /// Create an unbounded wildcard type (Java: `?`, Kotlin: `*`).
    pub fn wildcard() -> Self {
        TypeName::Wildcard {
            upper_bound: None,
            lower_bound: None,
        }
    }

    /// Create a wildcard with an upper bound (Java: `? extends T`, Kotlin: `out T`).
    pub fn wildcard_extends(bound: TypeName) -> Self {
        TypeName::Wildcard {
            upper_bound: Some(Box::new(bound)),
            lower_bound: None,
        }
    }

    /// Create a wildcard with a lower bound (Java: `? super T`, Kotlin: `in T`).
    pub fn wildcard_super(bound: TypeName) -> Self {
        TypeName::Wildcard {
            upper_bound: None,
            lower_bound: Some(Box::new(bound)),
        }
    }

    /// Get the simple name of this type (for import resolution lookups).
    pub fn simple_name(&self) -> Option<&str> {
        match self {
            TypeName::Importable { name, .. } => Some(name),
            TypeName::Primitive(name) => Some(name),
            TypeName::Application { base, .. } => base.simple_name(),
            TypeName::Parameter(name) => Some(name),
            TypeName::Raw(s) => Some(s),
            TypeName::StringLiteral(_)
            | TypeName::IntegerLiteral(_)
            | TypeName::StructuralObject(_) => None,
            _ => None,
        }
    }

    /// Collect import references from this type name (recursive).
    ///
    /// Callers working with `CodeBlock` or `CodeNode` trees should use
    /// [`import_collector::collect_imports`](crate::import_collector::collect_imports)
    /// instead, which handles the full tree walk including nested blocks.
    pub(crate) fn collect_imports(&self, out: &mut Vec<ImportRef>) {
        crate::type_name_import::collect_imports(self, out)
    }
}

pub(crate) fn is_compound_type(t: &TypeName) -> bool {
    matches!(
        t,
        TypeName::Application { .. }
            | TypeName::Union(_)
            | TypeName::Intersection(_)
            | TypeName::Callable { .. }
            | TypeName::StructuralObject(_)
            | TypeName::Tuple(_)
            | TypeName::Optional(_)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code_block::CodeBlock;
    use crate::code_renderer::CodeRenderer;
    use crate::error::SourcePreparationError;
    use crate::import::ImportGroup;
    use crate::lang::RendererLang;
    use crate::lang::go::Go;
    use crate::lang::haskell::Haskell;
    use crate::lang::ocaml::OCaml;
    use crate::lang::typescript::TypeScript;
    use crate::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};

    fn render(t: TypeName, lang: &dyn RendererLang, width: usize) -> String {
        let block = CodeBlock::of("%T", t).unwrap();
        CodeRenderer::new(lang, &ImportGroup::new(), width)
            .render(&block)
            .unwrap()
    }

    fn assert_unsupported(t: TypeName, lang: &dyn RendererLang) {
        let block = CodeBlock::of("%T", t).unwrap();
        let error = CodeRenderer::new(lang, &ImportGroup::new(), 80)
            .render(&block)
            .unwrap_err();
        assert!(
            matches!(
                error.source_preparation(),
                Some(SourcePreparationError::UnsupportedTypeName { .. })
            ),
            "{error}"
        );
    }

    #[test]
    fn test_primitive() {
        let t = TypeName::primitive("number");
        assert_eq!(render(t, &TypeScript::new(), 80), "number");
    }

    #[test]
    fn string_literal_json_uses_the_decoded_value() {
        assert_eq!(
            serde_json::to_value(TypeName::string_literal("active\n雪")).unwrap(),
            serde_json::json!({ "StringLiteral": "active\n雪" })
        );
    }

    #[test]
    fn test_importable() {
        let t = TypeName::importable("./models", "User");
        assert_eq!(render(t, &TypeScript::new(), 80), "User");
    }

    #[test]
    fn test_array() {
        let t = TypeName::array(TypeName::primitive("string"));
        assert_eq!(render(t, &TypeScript::new(), 80), "string[]");
    }

    #[test]
    fn test_application() {
        let t = TypeName::application(
            TypeName::primitive("Promise"),
            vec![TypeArgument::Single(TypeName::importable(
                "./models", "User",
            ))],
        );
        assert_eq!(render(t, &TypeScript::new(), 80), "Promise<User>");
    }

    #[test]
    fn test_application_multiline() {
        let t = TypeName::application(
            TypeName::primitive("Map"),
            vec![
                TypeArgument::Single(TypeName::primitive("VeryLongKeyTypeName")),
                TypeArgument::Single(TypeName::primitive("VeryLongValueTypeName")),
            ],
        );
        // At width 20, should break
        let output = render(t, &TypeScript::new(), 20);
        assert!(output.contains('\n'));
        assert!(output.contains("VeryLongKeyTypeName"));
        assert!(output.contains("VeryLongValueTypeName"));
    }

    #[test]
    fn test_union() {
        let t = TypeName::union(vec![
            TypeName::primitive("string"),
            TypeName::primitive("number"),
            TypeName::primitive("boolean"),
        ]);
        assert_eq!(
            render(t, &TypeScript::new(), 80),
            "string | number | boolean"
        );
    }

    #[test]
    fn test_union_multiline() {
        let t = TypeName::union(vec![
            TypeName::primitive("VeryLongTypeName1"),
            TypeName::primitive("VeryLongTypeName2"),
            TypeName::primitive("VeryLongTypeName3"),
        ]);
        let output = render(t, &TypeScript::new(), 30);
        assert!(output.contains('\n'));
    }

    #[test]
    fn test_pointer() {
        let t = TypeName::pointer(TypeName::primitive("User"));
        assert_eq!(render(t, &Go::new(), 80), "*User");
    }

    #[test]
    fn test_slice() {
        let t = TypeName::slice(TypeName::primitive("User"));
        assert_eq!(render(t, &Go::new(), 80), "[]User");
    }

    #[test]
    fn test_map() {
        let t = TypeName::map(TypeName::primitive("string"), TypeName::primitive("User"));
        assert_eq!(render(t, &Go::new(), 80), "map[string]User");
    }

    #[test]
    fn test_optional() {
        let t = TypeName::optional(TypeName::primitive("string"));
        assert_eq!(render(t, &TypeScript::new(), 80), "string | null");
    }

    #[test]
    fn test_callable_type() {
        let t = TypeName::callable(
            ["string", "number"]
                .into_iter()
                .map(|ty| CallableParam::Single {
                    name: None,
                    type_name: TypeName::primitive(ty),
                    presence: CallableParamPresence::Required,
                })
                .collect(),
            vec![TypeName::primitive("boolean")],
        );
        assert_eq!(
            render(t, &TypeScript::new(), 80),
            "(arg0: string, arg1: number) => boolean"
        );
    }

    #[test]
    fn test_deeply_nested() {
        let inner = TypeName::application(
            TypeName::primitive("Array"),
            vec![TypeArgument::Single(TypeName::importable(
                "./models", "User",
            ))],
        );
        let outer = TypeName::application(
            TypeName::primitive("Promise"),
            vec![TypeArgument::Single(inner)],
        );
        assert_eq!(
            render(outer, &TypeScript::new(), 80),
            "Promise<Array<User>>"
        );
    }

    #[test]
    fn test_collect_imports() {
        let t = TypeName::application(
            TypeName::importable("./base", "Base"),
            vec![
                TypeArgument::Single(TypeName::importable("./models", "User")),
                TypeArgument::Single(TypeName::array(TypeName::importable("./models", "Tag"))),
            ],
        );
        let mut imports = Vec::new();
        t.collect_imports(&mut imports);
        assert_eq!(imports.len(), 3);
        assert_eq!(imports[0].name, "Base");
        assert_eq!(imports[1].name, "User");
        assert_eq!(imports[2].name, "Tag");
    }

    #[test]
    fn test_raw_no_imports() {
        let t = TypeName::raw("any");
        let mut imports = Vec::new();
        t.collect_imports(&mut imports);
        assert!(imports.is_empty());
        assert_eq!(render(t, &TypeScript::new(), 80), "any");
    }

    #[test]
    fn test_with_alias_on_importable() {
        let t = TypeName::importable("./models", "User").with_alias("MyUser");
        // Verify the alias is stored correctly.
        if let TypeName::Importable { alias, .. } = &t {
            assert_eq!(alias.as_deref(), Some("MyUser"));
        } else {
            panic!("Expected Importable variant");
        }
    }

    #[test]
    fn test_with_alias_propagates_to_import_ref() {
        let t = TypeName::importable("./models", "User").with_alias("MyUser");
        let mut imports = Vec::new();
        t.collect_imports(&mut imports);
        assert_eq!(imports.len(), 1);
        assert_eq!(imports[0].name, "User");
        assert_eq!(imports[0].alias.as_deref(), Some("MyUser"));
    }

    #[test]
    fn test_with_alias_noop_on_primitive() {
        // with_alias on a non-Importable variant should be a no-op.
        let t = TypeName::primitive("number").with_alias("MyNumber");
        assert_eq!(render(t, &TypeScript::new(), 80), "number");
    }

    #[test]
    fn test_with_alias_renders_alias_name() {
        let t = TypeName::importable("./models", "User").with_alias("MyUser");
        let mut refs = Vec::new();
        t.collect_imports(&mut refs);
        let imports = ImportGroup::try_resolve(&refs, vec![]).unwrap();
        let block = CodeBlock::of("%T", t).unwrap();
        let lang = TypeScript::new();
        assert_eq!(
            CodeRenderer::new(&lang, &imports, 80)
                .render(&block)
                .unwrap(),
            "MyUser"
        );
    }

    #[test]
    fn test_tuple_collect_imports() {
        let t = TypeName::tuple(vec![
            TypeName::importable("./models", "User"),
            TypeName::importable("./models", "Tag"),
        ]);
        let mut imports = Vec::new();
        t.collect_imports(&mut imports);
        assert_eq!(imports.len(), 2);
        assert_eq!(imports[0].name, "User");
        assert_eq!(imports[1].name, "Tag");
    }

    #[test]
    fn test_tuple_with_lang_ts() {
        let lang = TypeScript::new();
        let t = TypeName::tuple(vec![
            TypeName::primitive("string"),
            TypeName::primitive("number"),
        ]);
        assert_eq!(render(t, &lang, 80), "[string, number]");
    }

    #[test]
    fn test_tuple_with_lang_rust() {
        use crate::lang::rust::Rust;
        let lang = Rust::new();
        let t = TypeName::tuple(vec![
            TypeName::primitive("String"),
            TypeName::primitive("i32"),
        ]);
        assert_eq!(render(t, &lang, 80), "(String, i32)");
    }

    #[test]
    fn test_tuple_with_lang_python() {
        use crate::lang::python::Python;
        let lang = Python::new();
        let t = TypeName::tuple(vec![TypeName::primitive("str"), TypeName::primitive("int")]);
        assert_eq!(render(t, &lang, 80), "tuple[str, int]");
    }

    #[test]
    fn test_tuple_with_lang_cpp() {
        use crate::lang::cpp::Cpp;
        let lang = Cpp::new();
        let t = TypeName::tuple(vec![
            TypeName::primitive("int"),
            TypeName::primitive("std::string"),
        ]);
        assert_eq!(render(t, &lang, 80), "std::tuple<int, std::string>");
    }

    #[test]
    fn test_unit_tuple_with_lang_rust() {
        use crate::lang::rust::Rust;
        let lang = Rust::new();
        let t = TypeName::unit();
        assert_eq!(render(t, &lang, 80), "()");
    }

    #[test]
    fn test_reference_collect_imports() {
        let t = TypeName::reference(TypeName::importable("./models", "User"));
        let mut imports = Vec::new();
        t.collect_imports(&mut imports);
        assert_eq!(imports.len(), 1);
        assert_eq!(imports[0].name, "User");
    }

    #[test]
    fn test_reference_with_lang_rust() {
        use crate::lang::rust::Rust;
        let lang = Rust::new();
        let t = TypeName::reference(TypeName::primitive("String"));
        assert_eq!(render(t, &lang, 80), "&String");
    }

    #[test]
    fn test_reference_mut_with_lang_rust() {
        use crate::lang::rust::Rust;
        let lang = Rust::new();
        let t = TypeName::reference_mut(TypeName::primitive("String"));
        assert_eq!(render(t, &lang, 80), "&mut String");
    }

    #[test]
    fn test_reference_with_lang_cpp() {
        use crate::lang::cpp::Cpp;
        let lang = Cpp::new();
        let t = TypeName::reference(TypeName::primitive("std::string"));
        assert_eq!(render(t, &lang, 80), "const std::string&");
    }

    #[test]
    fn test_reference_mut_with_lang_cpp() {
        use crate::lang::cpp::Cpp;
        let lang = Cpp::new();
        let t = TypeName::reference_mut(TypeName::primitive("std::string"));
        assert_eq!(render(t, &lang, 80), "std::string&");
    }

    #[test]
    fn unsupported_references_are_not_erased_or_converted_to_pointers() {
        let inner = TypeName::primitive("int");
        assert_unsupported(TypeName::reference(inner.clone()), &TypeScript::new());
        assert_unsupported(TypeName::reference(inner.clone()), &Go::new());
        assert_unsupported(TypeName::reference_mut(inner), &Go::new());
    }

    #[test]
    fn test_reference_with_lang_c() {
        use crate::lang::c::C;
        let lang = C::new();
        let t = TypeName::reference(TypeName::primitive("int"));
        assert_eq!(render(t, &lang, 80), "const int*");
    }

    #[test]
    fn test_reference_mut_with_lang_c() {
        use crate::lang::c::C;
        let lang = C::new();
        let t = TypeName::reference_mut(TypeName::primitive("int"));
        assert_eq!(render(t, &lang, 80), "int*");
    }

    #[test]
    fn test_application_prefix_juxtaposition() {
        let lang = Haskell::new();
        let t = TypeName::application(
            TypeName::primitive("Maybe"),
            vec![TypeArgument::Single(TypeName::primitive("Int"))],
        );
        assert_eq!(render(t, &lang, 80), "Maybe Int");
    }

    #[test]
    fn test_application_prefix_juxtaposition_compound_param() {
        let lang = Haskell::new();
        let inner = TypeName::application(
            TypeName::primitive("Maybe"),
            vec![TypeArgument::Single(TypeName::primitive("Int"))],
        );
        let t = TypeName::application(
            TypeName::primitive("Either"),
            vec![
                TypeArgument::Single(TypeName::primitive("String")),
                TypeArgument::Single(inner),
            ],
        );
        assert_eq!(render(t, &lang, 80), "Either String (Maybe Int)");
    }

    #[test]
    fn test_application_postfix_juxtaposition_single() {
        let lang = OCaml::new();
        let t = TypeName::application(
            TypeName::primitive("option"),
            vec![TypeArgument::Single(TypeName::primitive("int"))],
        );
        assert_eq!(render(t, &lang, 80), "int option");
    }

    #[test]
    fn test_application_postfix_juxtaposition_multi() {
        let lang = OCaml::new();
        let t = TypeName::application(
            TypeName::primitive("result"),
            vec![
                TypeArgument::Single(TypeName::primitive("int")),
                TypeArgument::Single(TypeName::primitive("string")),
            ],
        );
        assert_eq!(render(t, &lang, 80), "(int, string) result");
    }

    #[test]
    fn test_is_compound_type() {
        assert!(is_compound_type(&TypeName::application(
            TypeName::primitive("A"),
            vec![TypeArgument::Single(TypeName::primitive("B"))],
        )));
        assert!(is_compound_type(&TypeName::union(vec![
            TypeName::primitive("A"),
            TypeName::primitive("B"),
        ])));
        assert!(is_compound_type(&TypeName::intersection(vec![
            TypeName::primitive("A"),
            TypeName::primitive("B"),
        ])));
        assert!(is_compound_type(&TypeName::callable(
            vec![],
            vec![TypeName::primitive("B")]
        )));
        assert!(is_compound_type(&TypeName::tuple(vec![
            TypeName::primitive("A"),
            TypeName::primitive("B"),
        ])));
        assert!(is_compound_type(&TypeName::optional(TypeName::primitive(
            "A"
        ))));
        assert!(!is_compound_type(&TypeName::primitive("Int")));
        assert!(!is_compound_type(&TypeName::array(TypeName::primitive(
            "Int"
        ),)));
    }

    #[test]
    fn test_associated_type_rust_qualified() {
        use crate::lang::rust::Rust;
        let lang = Rust::new();
        let t = TypeName::associated_type(
            TypeName::primitive("T"),
            Some(TypeName::primitive("Iterator")),
            "Item",
        );
        assert_eq!(render(t, &lang, 80), "<T as Iterator>::Item");
    }

    #[test]
    fn test_associated_type_rust_simple() {
        use crate::lang::rust::Rust;
        let lang = Rust::new();
        let t = TypeName::member_type(TypeName::primitive("Self"), "Output");
        assert_eq!(render(t, &lang, 80), "Self::Output");
    }

    #[test]
    fn test_associated_type_ts_index_access() {
        let lang = TypeScript::new();
        let t = TypeName::member_type(TypeName::primitive("T"), "key");
        assert_eq!(render(t, &lang, 80), "T['key']");
        let qualified = TypeName::associated_type(
            TypeName::primitive("T"),
            Some(TypeName::primitive("Qual")),
            "key",
        );
        assert_unsupported(qualified, &lang);
    }

    #[test]
    fn test_associated_type_java_dot() {
        use crate::lang::java::Java;
        let lang = Java::new();
        let t = TypeName::member_type(TypeName::primitive("Map"), "Entry");
        assert_eq!(render(t, &lang, 80), "Map.Entry");
    }

    #[test]
    fn test_associated_type_collect_imports() {
        let t = TypeName::associated_type(
            TypeName::importable("./models", "User"),
            Some(TypeName::importable("./traits", "Serializable")),
            "Output",
        );
        let mut imports = Vec::new();
        t.collect_imports(&mut imports);
        assert_eq!(imports.len(), 2);
    }

    #[test]
    fn test_impl_trait_rust() {
        use crate::lang::rust::Rust;
        let lang = Rust::new();
        let t = TypeName::impl_trait(vec![
            TypeName::primitive("Display"),
            TypeName::primitive("Debug"),
        ]);
        assert_eq!(render(t, &lang, 80), "impl Display + Debug");
    }

    #[test]
    fn test_dyn_trait_rust() {
        use crate::lang::rust::Rust;
        let lang = Rust::new();
        let t = TypeName::dyn_trait(vec![TypeName::primitive("Error")]);
        assert_eq!(render(t, &lang, 80), "dyn Error");
    }

    #[test]
    fn typescript_does_not_substitute_an_intersection_for_impl_trait() {
        let bounds = vec![
            TypeName::primitive("Serializable"),
            TypeName::primitive("Loggable"),
        ];
        let lang = TypeScript::new();
        assert_unsupported(TypeName::impl_trait(bounds.clone()), &lang);
        assert_eq!(
            render(TypeName::intersection(bounds), &lang, 80),
            "Serializable & Loggable"
        );
    }

    #[test]
    fn test_wildcard_java_unbounded() {
        use crate::lang::java::Java;
        let lang = Java::new();
        let t = TypeName::wildcard();
        assert_eq!(render(t, &lang, 80), "?");
    }

    #[test]
    fn test_wildcard_java_extends() {
        use crate::lang::java::Java;
        let lang = Java::new();
        let t = TypeName::wildcard_extends(TypeName::primitive("Comparable"));
        assert_eq!(render(t, &lang, 80), "? extends Comparable");
    }

    #[test]
    fn test_wildcard_java_super() {
        use crate::lang::java::Java;
        let lang = Java::new();
        let t = TypeName::wildcard_super(TypeName::primitive("Number"));
        assert_eq!(render(t, &lang, 80), "? super Number");
    }

    #[test]
    fn test_wildcard_kotlin() {
        use crate::lang::kotlin::Kotlin;
        let lang = Kotlin::new();
        let t = TypeName::wildcard();
        assert_eq!(render(t, &lang, 80), "*");
    }

    #[test]
    fn test_wildcard_kotlin_out() {
        use crate::lang::kotlin::Kotlin;
        let lang = Kotlin::new();
        let t = TypeName::wildcard_extends(TypeName::primitive("Number"));
        assert_eq!(render(t, &lang, 80), "out Number");
    }

    #[test]
    fn test_wildcard_kotlin_in() {
        use crate::lang::kotlin::Kotlin;
        let lang = Kotlin::new();
        let t = TypeName::wildcard_super(TypeName::primitive("Number"));
        assert_eq!(render(t, &lang, 80), "in Number");
    }

    #[test]
    fn test_wildcard_go() {
        let lang = Go::new();
        let t = TypeName::wildcard();
        assert_eq!(render(t, &lang, 80), "any");
    }

    #[test]
    fn test_wildcard_rust() {
        use crate::lang::rust::Rust;
        let lang = Rust::new();
        let t = TypeName::wildcard();
        assert_eq!(render(t, &lang, 80), "_");
    }

    #[test]
    fn test_impl_trait_collect_imports() {
        let t = TypeName::impl_trait(vec![
            TypeName::importable("./traits", "Serializable"),
            TypeName::primitive("Debug"),
        ]);
        let mut imports = Vec::new();
        t.collect_imports(&mut imports);
        assert_eq!(imports.len(), 1);
    }

    #[test]
    fn test_dyn_trait_collect_imports() {
        let t = TypeName::dyn_trait(vec![TypeName::importable("./errors", "AppError")]);
        let mut imports = Vec::new();
        t.collect_imports(&mut imports);
        assert_eq!(imports.len(), 1);
    }

    #[test]
    fn test_wildcard_collect_imports() {
        let t = TypeName::wildcard_extends(TypeName::importable("./models", "User"));
        let mut imports = Vec::new();
        t.collect_imports(&mut imports);
        assert_eq!(imports.len(), 1);
    }

    #[test]
    fn test_reference_with_lifetime_rust() {
        use crate::lang::rust::Rust;
        let lang = Rust::new();
        let t = TypeName::reference_with_lifetime(TypeName::primitive("str"), "'a");
        assert_eq!(render(t, &lang, 80), "&'a str");
    }

    #[test]
    fn test_reference_mut_with_lifetime_rust() {
        use crate::lang::rust::Rust;
        let lang = Rust::new();
        let t = TypeName::reference_mut_with_lifetime(TypeName::primitive("String"), "'a");
        assert_eq!(render(t, &lang, 80), "&'a mut String");
    }

    #[test]
    fn test_qualified_renders_with_rust_separator() {
        use crate::lang::rust::Rust;
        let lang = Rust::new();
        let t = TypeName::qualified("serde_json", "Value");
        assert_eq!(render(t, &lang, 80), "serde_json::Value");
    }

    #[test]
    fn test_qualified_renders_with_go_separator() {
        let lang = Go::new();
        let t = TypeName::qualified("net/http", "Server");
        assert_eq!(render(t, &lang, 80), "net/http.Server");
    }

    #[test]
    fn test_qualified_skips_import_collection() {
        let t = TypeName::qualified("serde_json", "Value");
        let mut imports = Vec::new();
        t.collect_imports(&mut imports);
        assert!(imports.is_empty());
    }

    #[test]
    fn test_qualify_modifier() {
        let t = TypeName::importable("serde_json", "Value").qualify();
        let mut imports = Vec::new();
        t.collect_imports(&mut imports);
        assert!(imports.is_empty());

        use crate::lang::rust::Rust;
        let lang = Rust::new();
        assert_eq!(render(t, &lang, 80), "serde_json::Value");
    }

    #[test]
    fn test_qualified_in_application() {
        use crate::lang::rust::Rust;
        let lang = Rust::new();
        let t = TypeName::application(
            TypeName::qualified("std::collections", "HashMap"),
            vec![
                TypeArgument::Single(TypeName::primitive("String")),
                TypeArgument::Single(TypeName::qualified("serde_json", "Value")),
            ],
        );
        assert_eq!(
            render(t, &lang, 80),
            "std::collections::HashMap<String, serde_json::Value>"
        );
    }

    #[test]
    fn typescript_preserves_qualified_names_or_rejects_the_module() {
        let lang = TypeScript::new();
        assert_eq!(
            render(TypeName::qualified("serde_json", "Value"), &lang, 80),
            "serde_json.Value"
        );
        assert_unsupported(TypeName::qualified("./models", "Value"), &lang);
    }

    #[test]
    fn structured_application_collects_nested_imports_and_round_trips() {
        let application = TypeName::application(
            TypeName::importable("crate::types", "Array"),
            vec![
                TypeArgument::Single(TypeName::importable("crate::types", "Element")),
                TypeArgument::Expansion {
                    pattern: TypeName::importable("crate::types", "Tail"),
                },
            ],
        );
        let mut imports = Vec::new();
        application.collect_imports(&mut imports);
        assert_eq!(imports.len(), 3);

        let encoded = serde_json::to_string(&application).unwrap();
        let decoded: TypeName = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, application);
    }

    #[test]
    fn callable_labels_remain_target_owned_data() {
        let callable = TypeName::callable(
            vec![CallableParam::Single {
                name: Some("   ".to_string()),
                type_name: TypeName::primitive("number"),
                presence: CallableParamPresence::Required,
            }],
            vec![TypeName::primitive("string")],
        );
        crate::type_name_lowering::validation::validate_type_name(
            &callable,
            &crate::type_name_lowering::DiagnosticPath::root("callable"),
        )
        .unwrap();
    }
}
