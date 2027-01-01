use sigil_stitch::code_block::CodeBlock;
use sigil_stitch::lang::capability::TypeCapability;
use sigil_stitch::lang::cpp::Cpp;
use sigil_stitch::lang::dart::Dart;
use sigil_stitch::lang::java::Java;
use sigil_stitch::lang::javascript::JavaScript;
use sigil_stitch::lang::kotlin::Kotlin;
use sigil_stitch::lang::python::Python;
use sigil_stitch::lang::rust::Rust;
use sigil_stitch::lang::swift::Swift;
use sigil_stitch::lang::typescript::TypeScript;
use sigil_stitch::spec::annotation_spec::AnnotationSpec;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::file_spec::FileSpec;
use sigil_stitch::spec::fun_spec::FunSpec;
use sigil_stitch::spec::modifiers::{DeclarationContext, TypeKind, Visibility};
use sigil_stitch::spec::parameter_spec::ParameterSpec;
use sigil_stitch::spec::type_spec::TypeSpec;
use sigil_stitch::type_name::TypeName;

// ── Helpers ──────────────────────────────────────────────

fn render_fun(
    spec: &FunSpec,
    lang: &dyn sigil_stitch::lang::CodeLang,
    ctx: DeclarationContext,
) -> String {
    let block = spec.emit(lang, ctx).unwrap();
    let imports = sigil_stitch::import::ImportGroup::new();
    let renderer = sigil_stitch::code_renderer::CodeRenderer::new(lang, &imports, 80);
    renderer.render(&block).unwrap()
}

fn render_type(spec: &TypeSpec, lang: &dyn sigil_stitch::lang::CodeLang) -> String {
    let blocks = spec.emit(lang).unwrap();
    let imports = sigil_stitch::import::ImportGroup::new();
    let mut output = String::new();
    for (i, block) in blocks.iter().enumerate() {
        if i > 0 {
            output.push('\n');
        }
        let renderer = sigil_stitch::code_renderer::CodeRenderer::new(lang, &imports, 80);
        output.push_str(&renderer.render(block).unwrap());
    }
    output
}

// ── TypeScript ───────────────────────────────────────────

#[test]
fn test_ts_constructor() {
    let ts = TypeScript::new();
    let output = render_fun(
        &FunSpec::builder("constructor")
            .is_constructor()
            .add_param(ParameterSpec::new("name", TypeName::primitive("string")).unwrap())
            .body(CodeBlock::of("this.name = name", ()).unwrap())
            .build()
            .unwrap(),
        &ts,
        DeclarationContext::Member,
    );
    assert!(output.contains("constructor(name: string) {"));
    assert!(output.contains("this.name = name"));
    // Must NOT have "function" keyword.
    assert!(!output.contains("function"));
}

#[test]
fn test_ts_constructor_in_class() {
    let ts = TypeScript::new();
    let output = render_type(
        &TypeSpec::builder("User", TypeKind::Class)
            .visibility(Visibility::Public)
            .add_method(
                FunSpec::builder("constructor")
                    .is_constructor()
                    .add_param(ParameterSpec::new("name", TypeName::primitive("string")).unwrap())
                    .body(CodeBlock::of("this.name = name", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap(),
        &ts,
    );
    assert!(output.contains("export class User {"));
    assert!(output.contains("constructor(name: string) {"));
}

// ── JavaScript ───────────────────────────────────────────

#[test]
fn test_js_constructor() {
    let js = JavaScript::new();
    let output = render_fun(
        &FunSpec::builder("constructor")
            .is_constructor()
            .add_param(ParameterSpec::new("name", TypeName::primitive("")).unwrap())
            .body(CodeBlock::of("this.name = name", ()).unwrap())
            .build()
            .unwrap(),
        &js,
        DeclarationContext::Member,
    );
    assert!(output.contains("constructor(name) {"));
    assert!(!output.contains("function"));
}

// ── Java ─────────────────────────────────────────────────

#[test]
fn test_java_constructor() {
    let java = Java::new();
    let output = render_fun(
        &FunSpec::builder("UserService")
            .is_constructor()
            .visibility(Visibility::Public)
            .add_param(ParameterSpec::new("repo", TypeName::primitive("UserRepository")).unwrap())
            .body(CodeBlock::of("this.repo = repo;", ()).unwrap())
            .build()
            .unwrap(),
        &java,
        DeclarationContext::Member,
    );
    assert!(output.contains("public UserService(UserRepository repo) {"));
    // No return type.
    assert!(!output.contains("void"));
}

// ── C++ ──────────────────────────────────────────────────

#[test]
fn test_cpp_constructor() {
    let cpp = Cpp::new();
    let output = render_fun(
        &FunSpec::builder("Counter")
            .is_constructor()
            .body(CodeBlock::of("count_ = 0;", ()).unwrap())
            .build()
            .unwrap(),
        &cpp,
        DeclarationContext::Member,
    );
    assert!(output.contains("Counter() {"));
    // No return type prefix.
    assert!(!output.contains("void"));
}

// ── Dart ─────────────────────────────────────────────────

#[test]
fn test_dart_constructor() {
    let dart = Dart::new();
    let output = render_fun(
        &FunSpec::builder("Task")
            .is_constructor()
            .add_param(ParameterSpec::new("title", TypeName::primitive("String")).unwrap())
            .body(CodeBlock::of("this.title = title;", ()).unwrap())
            .build()
            .unwrap(),
        &dart,
        DeclarationContext::Member,
    );
    assert!(output.contains("Task(String title) {"));
}

// ── Swift ────────────────────────────────────────────────

#[test]
fn test_swift_constructor() {
    let swift = Swift::new();
    let output = render_fun(
        &FunSpec::builder("init")
            .is_constructor()
            .add_param(ParameterSpec::new("name", TypeName::primitive("String")).unwrap())
            .body(CodeBlock::of("self.name = name", ()).unwrap())
            .build()
            .unwrap(),
        &swift,
        DeclarationContext::Member,
    );
    // Must be `init(name: String)` NOT `func init(name: String)`.
    assert!(output.contains("init(name: String) {"));
    assert!(!output.contains("func init"));
}

#[test]
fn test_swift_constructor_in_class() {
    let swift = Swift::new();
    let output = render_type(
        &TypeSpec::builder("Person", TypeKind::Class)
            .add_method(
                FunSpec::builder("init")
                    .is_constructor()
                    .add_param(ParameterSpec::new("name", TypeName::primitive("String")).unwrap())
                    .body(CodeBlock::of("self.name = name", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap(),
        &swift,
    );
    assert!(output.contains("class Person {"));
    assert!(output.contains("init(name: String) {"));
    assert!(!output.contains("func init"));
}

// ── Kotlin ───────────────────────────────────────────────

#[test]
fn test_kotlin_secondary_constructor() {
    let kt = Kotlin::new();
    let output = render_fun(
        &FunSpec::builder("constructor")
            .is_constructor()
            .add_param(ParameterSpec::new("name", TypeName::primitive("String")).unwrap())
            .body(CodeBlock::of("this.name = name", ()).unwrap())
            .build()
            .unwrap(),
        &kt,
        DeclarationContext::Member,
    );
    // Must be `constructor(name: String)` NOT `fun constructor(name: String)`.
    assert!(output.contains("constructor(name: String)"));
    assert!(!output.contains("fun constructor"));
}

#[test]
fn test_kotlin_constructor_in_class() {
    let kt = Kotlin::new();
    let output = render_type(
        &TypeSpec::builder("Person", TypeKind::Class)
            .add_method(
                FunSpec::builder("constructor")
                    .is_constructor()
                    .add_param(ParameterSpec::new("name", TypeName::primitive("String")).unwrap())
                    .body(CodeBlock::of("this.name = name", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap(),
        &kt,
    );
    assert!(output.contains("class Person {"));
    assert!(output.contains("constructor(name: String)"));
    assert!(!output.contains("fun constructor"));
}

// ── Python ───────────────────────────────────────────────

#[test]
fn test_python_constructor() {
    let py = Python::new();
    let output = render_fun(
        &FunSpec::builder("__init__")
            .is_constructor()
            .add_param(ParameterSpec::new("self", TypeName::primitive("")).unwrap())
            .add_param(ParameterSpec::new("name", TypeName::primitive("str")).unwrap())
            .body(CodeBlock::of("self.name = name", ()).unwrap())
            .build()
            .unwrap(),
        &py,
        DeclarationContext::Member,
    );
    // Must keep "def" keyword: `def __init__(self, name: str):`
    assert!(output.contains("def __init__(self, name: str):"));
}

// ── Rust ─────────────────────────────────────────────────

#[test]
fn test_rust_constructor() {
    let rs = Rust::new();
    let output = render_fun(
        &FunSpec::builder("new")
            .is_constructor()
            .visibility(Visibility::Public)
            .add_param(ParameterSpec::new("name", TypeName::primitive("&str")).unwrap())
            .returns(vec![TypeName::primitive("Self")])
            .body(CodeBlock::of("Self { name: name.to_string() }", ()).unwrap())
            .build()
            .unwrap(),
        &rs,
        DeclarationContext::TopLevel,
    );
    // Must keep "fn" keyword: `pub fn new(name: &str) -> Self {`
    assert!(output.contains("pub fn new(name: &str) -> Self {"));
}

// ── Super delegation ─────────────────────────────────────

#[test]
fn test_js_constructor_with_super() {
    let js = JavaScript::new();
    let output = render_fun(
        &FunSpec::builder("constructor")
            .is_constructor()
            .add_param(ParameterSpec::new("name", TypeName::primitive("")).unwrap())
            .add_param(ParameterSpec::new("breed", TypeName::primitive("")).unwrap())
            .body(CodeBlock::of("super(name);\nthis.breed = breed;", ()).unwrap())
            .build()
            .unwrap(),
        &js,
        DeclarationContext::Member,
    );
    assert!(output.contains("constructor(name, breed) {"));
    assert!(output.contains("super(name);"));
    assert!(output.contains("this.breed = breed;"));
}

#[test]
fn test_java_constructor_with_super() {
    let java = Java::new();
    let output = render_fun(
        &FunSpec::builder("Dog")
            .is_constructor()
            .visibility(Visibility::Public)
            .add_param(ParameterSpec::new("name", TypeName::primitive("String")).unwrap())
            .body(CodeBlock::of("super(name);", ()).unwrap())
            .build()
            .unwrap(),
        &java,
        DeclarationContext::Member,
    );
    assert!(output.contains("public Dog(String name) {"));
    assert!(output.contains("super(name);"));
}

// ── Backward compatibility ───────────────────────────────

#[test]
fn test_backward_compat_ts_constructor_without_flag() {
    // Existing pattern: FunSpec with name "constructor" and no is_constructor flag
    // should still work because TS function_keyword(Member) already returns "".
    let ts = TypeScript::new();
    let output = render_fun(
        &FunSpec::builder("constructor")
            .add_param(ParameterSpec::new("name", TypeName::primitive("string")).unwrap())
            .body(CodeBlock::of("this.name = name", ()).unwrap())
            .build()
            .unwrap(),
        &ts,
        DeclarationContext::Member,
    );
    assert!(output.contains("constructor(name: string) {"));
}

#[test]
fn test_backward_compat_java_constructor_without_flag() {
    // Existing direct-emission pattern: a member without a return type remains
    // constructor-shaped even though this path has no declaring-type owner.
    let java = Java::new();
    let output = render_fun(
        &FunSpec::builder("UserService")
            .visibility(Visibility::Public)
            .add_param(ParameterSpec::new("repo", TypeName::primitive("UserRepository")).unwrap())
            .body(CodeBlock::of("this.repo = repo;", ()).unwrap())
            .build()
            .unwrap(),
        &java,
        DeclarationContext::Member,
    );
    assert!(output.contains("public UserService(UserRepository repo) {"));
}

// ── Super/this delegation ───────────────────────────────

#[test]
fn test_ts_constructor_with_super_delegation() {
    let ts = TypeScript::new();
    let output = render_fun(
        &FunSpec::builder("constructor")
            .is_constructor()
            .add_param(ParameterSpec::new("name", TypeName::primitive("string")).unwrap())
            .add_param(ParameterSpec::new("age", TypeName::primitive("number")).unwrap())
            .delegation(CodeBlock::of("super(name)", ()).unwrap())
            .body(CodeBlock::of("this.age = age", ()).unwrap())
            .build()
            .unwrap(),
        &ts,
        DeclarationContext::Member,
    );
    assert!(output.contains("constructor(name: string, age: number) {"));
    assert!(output.contains("super(name);"));
    assert!(output.contains("this.age = age"));
    // super should appear before the body
    let super_pos = output.find("super(name);").unwrap();
    let body_pos = output.find("this.age = age").unwrap();
    assert!(super_pos < body_pos);
}

#[test]
fn test_ts_constructor_with_this_delegation() {
    let ts = TypeScript::new();
    let output = render_fun(
        &FunSpec::builder("constructor")
            .is_constructor()
            .add_param(ParameterSpec::new("name", TypeName::primitive("string")).unwrap())
            .delegation(CodeBlock::of("this(name, 0)", ()).unwrap())
            .body(CodeBlock::of("// additional init", ()).unwrap())
            .build()
            .unwrap(),
        &ts,
        DeclarationContext::Member,
    );
    assert!(output.contains("this(name, 0);"));
}

#[test]
fn test_java_constructor_with_super_delegation() {
    let java = Java::new();
    let output = render_fun(
        &FunSpec::builder("Dog")
            .is_constructor()
            .visibility(Visibility::Public)
            .add_param(ParameterSpec::new("name", TypeName::primitive("String")).unwrap())
            .add_param(ParameterSpec::new("breed", TypeName::primitive("String")).unwrap())
            .delegation(CodeBlock::of("super(name)", ()).unwrap())
            .body(CodeBlock::of("this.breed = breed;", ()).unwrap())
            .build()
            .unwrap(),
        &java,
        DeclarationContext::Member,
    );
    assert!(output.contains("public Dog(String name, String breed) {"));
    assert!(output.contains("super(name);"));
    assert!(output.contains("this.breed = breed;"));
    let super_pos = output.find("super(name);").unwrap();
    let body_pos = output.find("this.breed = breed;").unwrap();
    assert!(super_pos < body_pos);
}

#[test]
fn test_java_constructor_with_this_delegation() {
    let java = Java::new();
    let output = render_fun(
        &FunSpec::builder("Config")
            .is_constructor()
            .visibility(Visibility::Public)
            .add_param(ParameterSpec::new("name", TypeName::primitive("String")).unwrap())
            .delegation(CodeBlock::of("this(name, \"default\")", ()).unwrap())
            .body(CodeBlock::of("// chained", ()).unwrap())
            .build()
            .unwrap(),
        &java,
        DeclarationContext::Member,
    );
    assert!(output.contains("this(name, \"default\");"));
}

#[test]
fn test_kotlin_constructor_with_super_delegation_signature_style() {
    let kt = Kotlin::new();
    let output = render_fun(
        &FunSpec::builder("constructor")
            .is_constructor()
            .add_param(ParameterSpec::new("name", TypeName::primitive("String")).unwrap())
            .delegation(CodeBlock::of("super(name)", ()).unwrap())
            .body(CodeBlock::of("this.name = name", ()).unwrap())
            .build()
            .unwrap(),
        &kt,
        DeclarationContext::Member,
    );
    // Kotlin places delegation in the signature, not the body
    assert!(output.contains("constructor(name: String) : super(name) {"));
    assert!(output.contains("this.name = name"));
    // The delegation should NOT appear as a statement in the body
    let body_start = output.find('{').unwrap();
    let body_content = &output[body_start..];
    assert!(
        !body_content.contains("super(name)\n    this"),
        "super() should be in signature, not body"
    );
}

#[test]
fn test_kotlin_constructor_with_this_delegation_signature_style() {
    let kt = Kotlin::new();
    let output = render_fun(
        &FunSpec::builder("constructor")
            .is_constructor()
            .add_param(ParameterSpec::new("name", TypeName::primitive("String")).unwrap())
            .delegation(CodeBlock::of("this(name, 0)", ()).unwrap())
            .body(CodeBlock::of("// chained", ()).unwrap())
            .build()
            .unwrap(),
        &kt,
        DeclarationContext::Member,
    );
    assert!(output.contains("constructor(name: String) : this(name, 0) {"));
}

#[test]
fn test_swift_constructor_with_super_delegation() {
    let swift = Swift::new();
    let output = render_fun(
        &FunSpec::builder("init")
            .is_constructor()
            .add_param(ParameterSpec::new("name", TypeName::primitive("String")).unwrap())
            .delegation(CodeBlock::of("super.init()", ()).unwrap())
            .body(CodeBlock::of("self.name = name", ()).unwrap())
            .build()
            .unwrap(),
        &swift,
        DeclarationContext::Member,
    );
    assert!(output.contains("init(name: String) {"));
    assert!(output.contains("super.init()"));
    assert!(output.contains("self.name = name"));
}

#[test]
fn test_dart_constructor_with_super_delegation() {
    let dart = Dart::new();
    let output = render_fun(
        &FunSpec::builder("Dog")
            .is_constructor()
            .add_param(ParameterSpec::new("name", TypeName::primitive("String")).unwrap())
            .delegation(CodeBlock::of("super(name)", ()).unwrap())
            .body(CodeBlock::of("print('Dog created');", ()).unwrap())
            .build()
            .unwrap(),
        &dart,
        DeclarationContext::Member,
    );
    assert!(output.contains("Dog(String name) : super(name) {"));
    assert!(output.contains("print('Dog created');"));
}

#[test]
fn test_python_constructor_with_super_delegation() {
    let py = Python::new();
    let output = render_fun(
        &FunSpec::builder("__init__")
            .is_constructor()
            .add_param(ParameterSpec::new("self", TypeName::primitive("")).unwrap())
            .add_param(ParameterSpec::new("name", TypeName::primitive("str")).unwrap())
            .delegation(CodeBlock::of("super().__init__(name)", ()).unwrap())
            .body(CodeBlock::of("self.extra = True", ()).unwrap())
            .build()
            .unwrap(),
        &py,
        DeclarationContext::Member,
    );
    assert!(output.contains("def __init__(self, name: str):"));
    assert!(output.contains("super().__init__(name)"));
    assert!(output.contains("self.extra = True"));
}

#[test]
fn test_cpp_constructor_with_super_delegation() {
    let cpp = Cpp::new();
    let output = render_fun(
        &FunSpec::builder("Dog")
            .is_constructor()
            .add_param(ParameterSpec::new("name", TypeName::primitive("std::string")).unwrap())
            .delegation(CodeBlock::of("Animal(name)", ()).unwrap())
            .body(CodeBlock::of("// extra init", ()).unwrap())
            .build()
            .unwrap(),
        &cpp,
        DeclarationContext::Member,
    );
    assert!(output.contains("Dog(std::string name) : Animal(name) {"));
}

#[test]
fn test_cpp_bodyless_constructor_delegation_emits_definition_body() {
    let output = render_fun(
        &FunSpec::builder("Dog")
            .is_constructor()
            .delegation(CodeBlock::of("Animal()", ()).unwrap())
            .build()
            .unwrap(),
        &Cpp::new(),
        DeclarationContext::Member,
    );

    assert!(output.contains("Dog() : Animal() {"), "{output}");
    assert!(output.ends_with("}\n"), "{output}");
}

// ── Delegation in class context ─────────────────────────

#[test]
fn test_ts_class_with_super_constructor_delegation() {
    let ts = TypeScript::new();
    let output = render_type(
        &TypeSpec::builder("Dog", TypeKind::Class)
            .visibility(Visibility::Public)
            .extends(TypeName::primitive("Animal"))
            .add_method(
                FunSpec::builder("constructor")
                    .is_constructor()
                    .add_param(ParameterSpec::new("name", TypeName::primitive("string")).unwrap())
                    .add_param(ParameterSpec::new("breed", TypeName::primitive("string")).unwrap())
                    .delegation(CodeBlock::of("super(name)", ()).unwrap())
                    .body(CodeBlock::of("this.breed = breed", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap(),
        &ts,
    );
    assert!(output.contains("export class Dog extends Animal {"));
    assert!(output.contains("constructor(name: string, breed: string) {"));
    assert!(output.contains("super(name);"));
    assert!(output.contains("this.breed = breed"));
}

#[test]
fn test_kotlin_class_with_super_constructor_delegation() {
    let kt = Kotlin::new();
    let output = render_type(
        &TypeSpec::builder("Dog", TypeKind::Class)
            .extends(TypeName::primitive("Animal"))
            .add_method(
                FunSpec::builder("constructor")
                    .is_constructor()
                    .add_param(ParameterSpec::new("name", TypeName::primitive("String")).unwrap())
                    .delegation(CodeBlock::of("super(name)", ()).unwrap())
                    .body(CodeBlock::of("this.name = name", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap(),
        &kt,
    );
    assert!(output.contains("class Dog : Animal {"));
    assert!(output.contains("constructor(name: String) : super(name) {"));
}

// ── Primary constructor (Kotlin) ────────────────────────

#[test]
fn test_kotlin_primary_constructor() {
    let kt = Kotlin::new();
    let output = render_type(
        &TypeSpec::builder("Person", TypeKind::Class)
            .add_primary_constructor_param(
                ParameterSpec::builder("name", TypeName::primitive("String"))
                    .is_property()
                    .build()
                    .unwrap(),
            )
            .add_primary_constructor_param(
                ParameterSpec::builder("age", TypeName::primitive("Int"))
                    .is_property()
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap(),
        &kt,
    );
    assert!(output.contains("class Person(val name: String, val age: Int) {}"));
}

#[test]
fn test_kotlin_primary_constructor_with_super() {
    let kt = Kotlin::new();
    let output = render_type(
        &TypeSpec::builder("Student", TypeKind::Class)
            .add_primary_constructor_param(
                ParameterSpec::builder("name", TypeName::primitive("String"))
                    .is_property()
                    .build()
                    .unwrap(),
            )
            .add_primary_constructor_param(
                ParameterSpec::builder("grade", TypeName::primitive("Int"))
                    .is_property()
                    .build()
                    .unwrap(),
            )
            .extends(TypeName::primitive("Person"))
            .build()
            .unwrap(),
        &kt,
    );
    assert!(output.contains("class Student(val name: String, val grade: Int) : Person() {}"));
}

#[test]
fn primary_constructor_default_blocks_compose_inline() {
    let mut default_value = CodeBlock::builder();
    default_value.add("fallback", ());
    default_value.add_line();
    let default_value = default_value.build().unwrap();
    let kotlin = Kotlin::new();
    let scala = sigil_stitch::lang::scala::Scala::new();

    for lang in [&kotlin as &dyn sigil_stitch::lang::CodeLang, &scala] {
        let output = render_type(
            &TypeSpec::builder("Defaults", TypeKind::Struct)
                .add_primary_constructor_param(
                    ParameterSpec::builder("value", TypeName::primitive("Value"))
                        .is_property()
                        .default_value(default_value.clone())
                        .build()
                        .unwrap(),
                )
                .build()
                .unwrap(),
            lang,
        );
        assert!(output.contains("fallback)"), "{output}");
        assert!(!output.contains("fallback\n)"), "{output}");
    }
}

#[test]
fn test_kotlin_data_class_primary_constructor() {
    let kt = Kotlin::new();
    let output = render_type(
        &TypeSpec::builder("Point", TypeKind::Struct)
            .add_primary_constructor_param(
                ParameterSpec::builder("x", TypeName::primitive("Int"))
                    .is_property()
                    .build()
                    .unwrap(),
            )
            .add_primary_constructor_param(
                ParameterSpec::builder("y", TypeName::primitive("Int"))
                    .is_property()
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap(),
        &kt,
    );
    assert!(output.contains("data class Point(val x: Int, val y: Int) {}"));
}

#[test]
fn test_kotlin_primary_constructor_storage_annotations_are_imported_and_placed() {
    let kt = Kotlin::new();
    let type_spec = TypeSpec::builder("NamingConventionTest", TypeKind::Struct)
        .add_primary_constructor_param(
            ParameterSpec::builder("snakeCaseField", TypeName::primitive("String?"))
                .is_property()
                .annotate_storage(
                    AnnotationSpec::importable(TypeName::importable(
                        "com.google.gson.annotations",
                        "SerializedName",
                    ))
                    .arg("\"snake_case_field\""),
                )
                .build()
                .unwrap(),
        )
        .add_primary_constructor_param(
            ParameterSpec::builder("mutableField", TypeName::primitive("String"))
                .is_mutable_property()
                .storage_annotation(CodeBlock::of("@field:CustomMarker", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let file = FileSpec::builder_with("NamingConventionTest.kt", kt)
        .add_type(type_spec)
        .build()
        .unwrap();
    let wide = file.render(100).unwrap();

    assert!(
        wide.contains("import com.google.gson.annotations.SerializedName"),
        "{wide}"
    );
    assert!(
        wide.contains("@field:SerializedName(\"snake_case_field\") val snakeCaseField: String?,"),
        "{wide}"
    );
    assert!(
        wide.contains("@field:CustomMarker var mutableField: String,"),
        "{wide}"
    );

    let narrow = file.render(45).unwrap();
    assert!(
        narrow.contains(
            "@field:SerializedName(\"snake_case_field\")\n    val snakeCaseField: String?,"
        ),
        "{narrow}"
    );
    assert!(
        narrow.contains("@field:CustomMarker\n    var mutableField: String,"),
        "{narrow}"
    );
}

#[test]
fn test_kotlin_enum_primary_constructor_storage_annotations_are_supported() {
    let kt = Kotlin::new();
    let type_spec = TypeSpec::builder("Status", TypeKind::Enum)
        .add_primary_constructor_param(
            ParameterSpec::builder("wireName", TypeName::primitive("String"))
                .is_property()
                .annotate_storage(AnnotationSpec::new("SerializedName").arg("\"wire_name\""))
                .build()
                .unwrap(),
        )
        .add_variant(
            EnumVariantSpec::builder("ACTIVE")
                .constructor_argument(CodeBlock::of("\"active\"", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let output = FileSpec::builder_with("Status.kt", kt)
        .add_type(type_spec)
        .build()
        .unwrap()
        .render(100)
        .unwrap();

    assert!(
        output.contains("@field:SerializedName(\"wire_name\")"),
        "{output}"
    );
    assert!(output.contains("val wireName: String"), "{output}");
}

#[test]
fn test_kotlin_enum_primary_constructor_storage_visibility_is_supported() {
    let type_spec = TypeSpec::builder("Status", TypeKind::Enum)
        .add_primary_constructor_param(
            ParameterSpec::builder("wireName", TypeName::primitive("String"))
                .is_property()
                .storage_visibility(Visibility::Private)
                .build()
                .unwrap(),
        )
        .add_variant(
            EnumVariantSpec::builder("ACTIVE")
                .constructor_argument(CodeBlock::of("\"active\"", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let output = FileSpec::builder_with("Status.kt", Kotlin::new())
        .add_type(type_spec)
        .build()
        .unwrap()
        .render(100)
        .unwrap();

    assert!(output.contains("private val wireName: String"), "{output}");
}

#[test]
fn test_storage_annotations_require_promoted_primary_constructor_storage() {
    let spec = TypeSpec::builder("Invalid", TypeKind::Class)
        .add_primary_constructor_param(
            ParameterSpec::builder("value", TypeName::primitive("String"))
                .annotate_storage(AnnotationSpec::new("SerializedName"))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let error = spec.emit(&Kotlin::new()).unwrap_err();
    assert!(matches!(
        error,
        sigil_stitch::error::SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::InvalidTypeDeclaration { reason, .. } }
            if reason.contains("without property promotion")
    ));
}

#[test]
fn test_storage_annotations_are_rejected_on_function_parameters() {
    let function = FunSpec::builder("run")
        .add_param(
            ParameterSpec::builder("value", TypeName::primitive("String"))
                .annotate_storage(AnnotationSpec::new("SerializedName"))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let error = function
        .emit(&Kotlin::new(), DeclarationContext::TopLevel)
        .unwrap_err();
    assert!(matches!(
        error,
        sigil_stitch::error::SigilStitchError::FunctionLowering { source: sigil_stitch::error::FunctionLoweringError::InvalidFunctionTypeParameter { reason, .. } }
            if reason.contains("only on promoted primary-constructor properties")
    ));
}

#[test]
fn test_storage_annotations_are_rejected_when_language_lacks_the_capability() {
    let spec = TypeSpec::builder("Invalid", TypeKind::Class)
        .add_primary_constructor_param(
            ParameterSpec::builder("value", TypeName::primitive("String"))
                .is_property()
                .annotate_storage(AnnotationSpec::new("SerializedName"))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let error = spec
        .emit(&sigil_stitch::lang::scala::Scala::new())
        .unwrap_err();
    assert!(matches!(
        error,
        sigil_stitch::error::SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::UnsupportedTypeCapabilities {
            capabilities, ..
        } } if capabilities == vec![TypeCapability::PrimaryConstructorStorageAttributes]
    ));
}

#[test]
fn test_empty_storage_annotation_blocks_are_rejected() {
    let spec = TypeSpec::builder("Invalid", TypeKind::Class)
        .add_primary_constructor_param(
            ParameterSpec::builder("value", TypeName::primitive("String"))
                .is_property()
                .storage_annotation(CodeBlock::of("", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let error = spec.emit(&Kotlin::new()).unwrap_err();
    assert!(matches!(
        error,
        sigil_stitch::error::SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::InvalidTypeDeclaration { reason, .. } }
            if reason.contains("storage annotation 0") && reason.contains("is empty")
    ));
}

#[test]
fn test_empty_structured_storage_annotation_names_are_rejected() {
    let spec = TypeSpec::builder("Invalid", TypeKind::Class)
        .add_primary_constructor_param(
            ParameterSpec::builder("value", TypeName::primitive("String"))
                .is_property()
                .annotate_storage(AnnotationSpec::new(""))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let error = spec.emit(&Kotlin::new()).unwrap_err();
    assert!(matches!(
        error,
        sigil_stitch::error::SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::InvalidTypeDeclaration { reason, .. } }
            if reason.contains("storage annotation 0") && reason.contains("empty name")
    ));
}

#[test]
fn test_parameter_serde_defaults_storage_annotation_fields() {
    let parameter = ParameterSpec::of("value", TypeName::primitive("String"));
    let mut serialized = serde_json::to_value(parameter).unwrap();
    let object = serialized.as_object_mut().unwrap();
    object.remove("storage_annotations");
    object.remove("storage_annotation_specs");

    let restored: ParameterSpec = serde_json::from_value(serialized).unwrap();
    assert!(restored.storage_annotations().is_empty());
    assert!(restored.storage_annotation_specs().is_empty());
}

#[test]
fn test_kotlin_primary_constructor_storage_visibility_is_rendered() {
    let type_spec = TypeSpec::builder("PetApi", TypeKind::Class)
        .visibility(Visibility::Public)
        .add_primary_constructor_param(
            ParameterSpec::builder("client", TypeName::primitive("ApiClient"))
                .is_property()
                .storage_visibility(Visibility::Private)
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let output = FileSpec::builder_with("PetApi.kt", Kotlin::new())
        .add_type(type_spec)
        .build()
        .unwrap()
        .render(100)
        .unwrap();

    assert!(
        output.contains("class PetApi(private val client: ApiClient)"),
        "{output}"
    );
}

#[test]
fn test_kotlin_primary_constructor_storage_visibility_precedes_property_keyword() {
    let type_spec = TypeSpec::builder("NamingConventionTest", TypeKind::Struct)
        .visibility(Visibility::Public)
        .add_primary_constructor_param(
            ParameterSpec::builder("snakeCaseField", TypeName::primitive("String?"))
                .is_property()
                .annotate_storage(AnnotationSpec::new("SerializedName"))
                .storage_visibility(Visibility::Private)
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let file = FileSpec::builder_with("NamingConventionTest.kt", Kotlin::new())
        .add_type(type_spec)
        .build()
        .unwrap();
    let wide = file.render(100).unwrap();
    assert!(
        wide.contains(
            "data class NamingConventionTest(@field:SerializedName private val snakeCaseField: String?) {}"
        ),
        "{wide}"
    );

    let narrow = file.render(45).unwrap();
    assert!(
        narrow.contains("@field:SerializedName\n    private val snakeCaseField: String?,"),
        "{narrow}"
    );
}

#[test]
fn test_scala_primary_constructor_storage_visibility_is_rendered() {
    let type_spec = TypeSpec::builder("PetApi", TypeKind::Class)
        .visibility(Visibility::Public)
        .add_primary_constructor_param(
            ParameterSpec::builder("client", TypeName::primitive("ApiClient"))
                .is_property()
                .storage_visibility(Visibility::Private)
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let output = FileSpec::builder_with("PetApi.scala", sigil_stitch::lang::scala::Scala::new())
        .add_type(type_spec)
        .build()
        .unwrap()
        .render(100)
        .unwrap();

    assert!(
        output.contains("class PetApi(private val client: ApiClient)"),
        "{output}"
    );
}

#[test]
fn test_storage_visibility_requires_promoted_primary_constructor_storage() {
    let spec = TypeSpec::builder("Invalid", TypeKind::Class)
        .add_primary_constructor_param(
            ParameterSpec::builder("value", TypeName::primitive("String"))
                .storage_visibility(Visibility::Private)
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let error = spec.emit(&Kotlin::new()).unwrap_err();
    assert!(matches!(
        error,
        sigil_stitch::error::SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::InvalidTypeDeclaration { reason, .. } }
            if reason.contains("without property promotion")
    ));
}

#[test]
fn test_storage_visibility_is_rejected_on_function_parameters() {
    let function = FunSpec::builder("run")
        .add_param(
            ParameterSpec::builder("value", TypeName::primitive("String"))
                .storage_visibility(Visibility::Private)
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let error = function
        .emit(&Kotlin::new(), DeclarationContext::TopLevel)
        .unwrap_err();
    assert!(matches!(
        error,
        sigil_stitch::error::SigilStitchError::FunctionLowering { source: sigil_stitch::error::FunctionLoweringError::InvalidFunctionTypeParameter { reason, .. } }
            if reason.contains("only on promoted primary-constructor properties")
    ));
}

#[test]
fn test_storage_visibility_is_rejected_when_language_lacks_the_capability() {
    let spec = TypeSpec::builder("Invalid", TypeKind::Class)
        .add_primary_constructor_param(
            ParameterSpec::builder("value", TypeName::primitive("String"))
                .is_property()
                .storage_visibility(Visibility::Private)
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let error = spec
        .emit(&sigil_stitch::lang::javascript::JavaScript::new())
        .unwrap_err();
    assert!(matches!(
        error,
        sigil_stitch::error::SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::UnsupportedTypeCapabilities {
            capabilities, ..
        } } if capabilities.contains(&TypeCapability::PrimaryConstructorParameters)
            && capabilities.contains(&TypeCapability::PrimaryConstructorStorageVisibility)
    ));
}

#[test]
fn test_storage_visibility_rejects_unsupported_visibility_kind() {
    let kotlin = TypeSpec::builder("Invalid", TypeKind::Class)
        .add_primary_constructor_param(
            ParameterSpec::builder("value", TypeName::primitive("String"))
                .is_property()
                .storage_visibility(Visibility::PublicSuper)
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    let error = kotlin.emit(&Kotlin::new()).unwrap_err();
    assert!(matches!(
        error,
        sigil_stitch::error::SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::InvalidTypeDeclaration { reason, .. } }
            if reason.contains("does not support") && reason.contains("PublicSuper")
    ));

    let scala = TypeSpec::builder("Invalid", TypeKind::Class)
        .add_primary_constructor_param(
            ParameterSpec::builder("value", TypeName::primitive("String"))
                .is_property()
                .storage_visibility(Visibility::PublicCrate)
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    let error = scala
        .emit(&sigil_stitch::lang::scala::Scala::new())
        .unwrap_err();
    assert!(matches!(
        error,
        sigil_stitch::error::SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::InvalidTypeDeclaration { reason, .. } }
            if reason.contains("does not support") && reason.contains("PublicCrate")
    ));
}

#[test]
fn test_parameter_serde_defaults_storage_visibility() {
    let parameter = ParameterSpec::of("value", TypeName::primitive("String"));
    let mut serialized = serde_json::to_value(parameter).unwrap();
    serialized
        .as_object_mut()
        .unwrap()
        .remove("storage_visibility");

    let restored: ParameterSpec = serde_json::from_value(serialized).unwrap();
    assert_eq!(restored.storage_visibility(), Visibility::Inherited);
}

#[test]
fn test_kotlin_primary_constructor_with_secondary() {
    let kt = Kotlin::new();
    // Secondary constructor delegates to primary
    let tb = TypeSpec::builder("Config", TypeKind::Class)
        .add_primary_constructor_param(
            ParameterSpec::builder("name", TypeName::primitive("String"))
                .is_property()
                .build()
                .unwrap(),
        )
        .add_primary_constructor_param(
            ParameterSpec::builder("value", TypeName::primitive("Int"))
                .is_property()
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("constructor")
                .is_constructor()
                .add_param(ParameterSpec::new("name", TypeName::primitive("String")).unwrap())
                .delegation(CodeBlock::of("this(name, 0)", ()).unwrap())
                .body(CodeBlock::of("// secondary", ()).unwrap())
                .build()
                .unwrap(),
        );

    let output = render_type(&tb.build().unwrap(), &kt);
    assert!(output.contains("class Config(val name: String, val value: Int) {"));
    assert!(output.contains("constructor(name: String) : this(name, 0) {"));
}

// ── Primary constructor rejected for non-supporting languages ──

#[test]
fn test_ts_rejects_primary_constructor() {
    let ts = TypeScript::new();
    let spec = TypeSpec::builder("Foo", TypeKind::Class)
        .add_primary_constructor_param(
            ParameterSpec::new("x", TypeName::primitive("number")).unwrap(),
        )
        .build()
        .unwrap();
    let error = spec.emit(&ts).unwrap_err();
    assert!(
        matches!(
            error,
            sigil_stitch::error::SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::UnsupportedTypeCapabilities {
                ref capabilities,
                ..
            } } if capabilities.contains(&TypeCapability::PrimaryConstructorParameters)
        ),
        "{error}"
    );
}
