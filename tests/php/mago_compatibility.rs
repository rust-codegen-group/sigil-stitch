use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use sigil_stitch::lang::php::Php;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::annotation_spec::AnnotationSpec;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::property_spec::PropertySpec;

const NARROW_AND_STANDARD_WIDTHS: [usize; 4] = [45, 60, 80, 100];

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempMagoDir {
    path: PathBuf,
}

impl TempMagoDir {
    fn new(width: usize, tab_width: usize) -> Self {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "sigil-stitch-mago-{}-{id}-{width}-{tab_width}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create mago temp directory");
        fs::write(
            path.join("mago.toml"),
            format!(
                "[formatter]\nprint-width = {width}\ntab-width = {tab_width}\nsingle-quote = false\n"
            ),
        )
        .expect("write mago.toml for mago");
        Self { path }
    }

    fn config_path(&self) -> PathBuf {
        self.path.join("mago.toml")
    }
}

impl Drop for TempMagoDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn cache_root() -> PathBuf {
    std::env::var("XDG_CACHE_HOME")
        .ok()
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var("HOME").expect("HOME must be set")).join(".cache")
        })
        .join("sigil-stitch")
}

fn mago_bin_path() -> PathBuf {
    if let Ok(path) = std::env::var("SIGIL_MAGO_BIN")
        && !path.is_empty()
    {
        return PathBuf::from(path);
    }
    cache_root().join("mago-1.74.1").join("mago")
}

fn run_mago(source: &str, width: usize, lang: &Php) -> Output {
    let mago = mago_bin_path();
    assert!(
        mago.is_file(),
        "mago 1.74.1 binary not found at {}; run scripts/check-mago-php.sh",
        mago.display()
    );
    let tab_width = match lang.indent.as_str() {
        "    " => 4,
        "  " => 2,
        other => panic!("unsupported PHP indent for Mago oracle: {other:?}"),
    };
    let tmp = TempMagoDir::new(width, tab_width);
    let mut child = Command::new(&mago)
        .arg("--config")
        .arg(tmp.config_path())
        .arg("format")
        .arg("--stdin-input")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn mago 1.74.1");
    child
        .stdin
        .take()
        .expect("mago stdin pipe")
        .write_all(source.as_bytes())
        .expect("write PHP source to mago stdin");
    child.wait_with_output().expect("wait for mago")
}

fn assert_mago_fixed_point(source: &str, filename: &str, width: usize, lang: &Php) {
    let output = run_mago(source, width, lang);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let formatted = String::from_utf8_lossy(&output.stdout);
    let style_name = if lang.indent == "  " {
        "2-space"
    } else {
        "4-space"
    };
    assert!(
        output.status.success() && stderr.is_empty(),
        "mago ({style_name}) failed on {filename} at width {width} (status={:?}):\nstderr:\n{stderr}\ninput:\n{source}",
        output.status
    );
    assert_eq!(
        formatted, source,
        "mago ({style_name}) changed {filename} at width {width}:\n--- expected (generated) ---\n{source}\n--- mago output ---\n{formatted}"
    );
}

fn assert_mago_all_styles_widths(widths: &[usize], build_file: impl Fn(Php) -> FileSpec) {
    for lang in [Php::new(), Php::new().with_indent("  ")] {
        let file = build_file(lang.clone());
        for &width in widths {
            let rendered = file.render(width).unwrap();
            assert_mago_fixed_point(&rendered, file.filename(), width, &lang);
        }
    }
}

#[test]
#[ignore = "requires mago 1.74.1; run scripts/check-mago-php.sh"]
fn declarations_types_newtype_and_imports_are_mago_fixed_points() {
    assert_mago_all_styles_widths(&NARROW_AND_STANDARD_WIDTHS, |lang| {
        let empty_class = TypeSpec::builder("EmptyBox", TypeKind::Class)
            .doc("Empty class.")
            .annotate(AnnotationSpec::new("AllowDynamicProperties"))
            .build()
            .unwrap();
        let empty_abstract = TypeSpec::builder("EmptyAbstract", TypeKind::Class)
            .is_abstract()
            .build()
            .unwrap();
        let empty_interface = TypeSpec::builder("EmptyInterface", TypeKind::Interface)
            .build()
            .unwrap();
        let empty_trait = TypeSpec::builder("EmptyTrait", TypeKind::Trait)
            .build()
            .unwrap();
        let empty_enum = TypeSpec::builder("EmptyEnum", TypeKind::Enum)
            .build()
            .unwrap();
        let empty_long = TypeSpec::builder("EmptyLong", TypeKind::Class)
            .extends(TypeName::primitive("VeryLongBaseClassName"))
            .implements(TypeName::primitive("FirstVeryLongInterfaceName"))
            .implements(TypeName::primitive("SecondVeryLongInterfaceName"))
            .build()
            .unwrap();
        let multi_ext_iface = TypeSpec::builder("MultiExt", TypeKind::Interface)
            .extends(TypeName::primitive("FirstParentInterface"))
            .extends(TypeName::primitive("SecondParentInterface"))
            .extends(TypeName::primitive("ThirdParentInterface"))
            .build()
            .unwrap();

        let container = TypeSpec::builder("VeryLongContainerClass", TypeKind::Class)
            .is_abstract()
            .extends(TypeName::importable("App\\Core", "VeryLongBaseClass"))
            .implements(TypeName::importable("Psr\\Log", "LoggerAwareInterface"))
            .implements(TypeName::importable("App\\Contracts", "AuditableInterface"))
            .implements(TypeName::importable(
                "App\\Contracts",
                "SerializableInterface",
            ))
            .add_field(
                FieldSpec::builder("name", TypeName::primitive("string"))
                    .visibility(Visibility::Private)
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("handle")
                    .visibility(Visibility::Public)
                    .is_abstract()
                    .returns(vec![TypeName::primitive("void")])
                    .add_param(ParameterSpec::new("input", TypeName::primitive("string")).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let short_ext_imp = TypeSpec::builder("VeryLongClassNameThatOverflows", TypeKind::Class)
            .extends(TypeName::primitive("ShortBase"))
            .implements(TypeName::primitive("Foo"))
            .add_field(FieldSpec::of("x", TypeName::primitive("int")))
            .build()
            .unwrap();

        let repo = TypeSpec::builder("VeryLongRepositoryInterface", TypeKind::Interface)
            .extends(TypeName::primitive("FirstVeryLongParentInterface"))
            .extends(TypeName::primitive("SecondVeryLongParentInterface"))
            .add_method(
                FunSpec::builder("findById")
                    .visibility(Visibility::Public)
                    .add_param(ParameterSpec::new("id", TypeName::primitive("string")).unwrap())
                    .returns(vec![TypeName::optional(TypeName::importable(
                        "App\\Models",
                        "User",
                    ))])
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("save")
                    .visibility(Visibility::Public)
                    .add_param(
                        ParameterSpec::new("entity", TypeName::importable("App\\Models", "User"))
                            .unwrap(),
                    )
                    .returns(vec![TypeName::primitive("void")])
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let helper_trait = TypeSpec::builder("LoggerTrait", TypeKind::Trait)
            .add_field(
                FieldSpec::builder("prefix", TypeName::primitive("string"))
                    .visibility(Visibility::Private)
                    .initializer(CodeBlock::of("\"app\"", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("logMessage")
                    .visibility(Visibility::Public)
                    .add_param(
                        ParameterSpec::new("message", TypeName::primitive("string")).unwrap(),
                    )
                    .add_param(
                        ParameterSpec::builder("context", TypeName::primitive("string"))
                            .default_value(CodeBlock::of("\"default\"", ()).unwrap())
                            .build()
                            .unwrap(),
                    )
                    .returns(vec![TypeName::primitive("void")])
                    .body(CodeBlock::of("echo $message;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let status_enum = TypeSpec::builder("Status", TypeKind::Enum)
            .implements(TypeName::primitive("FirstLongInterface"))
            .implements(TypeName::primitive("SecondLongInterface"))
            .add_variant(
                EnumVariantSpec::builder("Pending")
                    .doc("Pending state.")
                    .build()
                    .unwrap(),
            )
            .add_variant(
                EnumVariantSpec::builder("Active")
                    .annotate(
                        AnnotationSpec::new("Label")
                            .arg("\"active\"")
                            .arg("priority: 1"),
                    )
                    .build()
                    .unwrap(),
            )
            .add_variant(EnumVariantSpec::new("Done").unwrap())
            .add_method(
                FunSpec::builder("isTerminal")
                    .visibility(Visibility::Public)
                    .returns(vec![TypeName::primitive("bool")])
                    .body(CodeBlock::of("return $this === self::Done;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let user_id = TypeSpec::builder("UserId", TypeKind::Newtype)
            .extends(TypeName::primitive("string"))
            .build()
            .unwrap();

        FileSpec::builder_with("Declarations.php", lang)
            .header(CodeBlock::of("<?php", ()).unwrap())
            .add_type(empty_class)
            .add_type(empty_abstract)
            .add_type(empty_interface)
            .add_type(empty_trait)
            .add_type(empty_enum)
            .add_type(empty_long)
            .add_type(multi_ext_iface)
            .add_type(container)
            .add_type(short_ext_imp)
            .add_type(repo)
            .add_type(helper_trait)
            .add_type(status_enum)
            .add_type(user_id)
            .build()
            .unwrap()
    });

    // Import-only file sorting case-insensitively with `0-9` < `\` < `_` < `a-z`.
    assert_mago_all_styles_widths(&[80], |lang| {
        FileSpec::builder_with("ImportsOnly.php", lang)
            .header(CodeBlock::of("<?php", ()).unwrap())
            .add_import(ImportSpec::named("z", "Foo"))
            .add_import(ImportSpec::named_as("App\\Models", "User", "UserModel"))
            .add_import(ImportSpec::named("App\\Http", "Controller"))
            .add_import(ImportSpec::named("App_Extra", "Bar"))
            .add_import(ImportSpec::named("App10", "Ten"))
            .add_import(ImportSpec::named("App1", "One"))
            .add_import(ImportSpec::named("App\\A", "Item"))
            .add_import(ImportSpec::named("Psr\\Log", "LoggerInterface"))
            .add_import(ImportSpec::named("alpha", "Beta"))
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires mago 1.74.1; run scripts/check-mago-php.sh"]
fn types_fields_properties_and_attributes_are_mago_fixed_points() {
    assert_mago_all_styles_widths(&NARROW_AND_STANDARD_WIDTHS, |lang| {
        let union_ty = TypeName::union(vec![
            TypeName::primitive("int"),
            TypeName::primitive("string"),
            TypeName::primitive("null"),
        ]);
        let intersection_ty = TypeName::intersection(vec![
            TypeName::primitive("Countable"),
            TypeName::primitive("Iterator"),
        ]);
        let dnf_ty = TypeName::optional(TypeName::intersection(vec![
            TypeName::primitive("Countable"),
            TypeName::primitive("Iterator"),
        ]));
        let nullable_user = TypeName::optional(TypeName::importable("App\\Models", "User"));

        let config = TypeSpec::builder("Config", TypeKind::Class)
            .annotate(
                AnnotationSpec::new("Route")
                    .arg("\"/api/v1/users/profile\"")
                    .arg("methods: [\"GET\", \"POST\"]")
                    .arg("name: \"user_profile_route\""),
            )
            .add_field(
                FieldSpec::builder("unionField", union_ty)
                    .visibility(Visibility::Public)
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("intersectionField", intersection_ty)
                    .visibility(Visibility::Private)
                    .is_readonly()
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("dnfField", dnf_ty)
                    .visibility(Visibility::Protected)
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("owner", nullable_user)
                    .visibility(Visibility::Private)
                    .doc("Owning user.")
                    .annotate(
                        AnnotationSpec::new("Inject")
                            .arg("\"primary_connection\"")
                            .arg("timeout: 30"),
                    )
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("longString", TypeName::primitive("string"))
                    .visibility(Visibility::Public)
                    .initializer(
                        CodeBlock::of(
                            "\"a_very_long_string_literal_value_that_exceeds_width\"",
                            (),
                        )
                        .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("veryLongFieldNameHere", TypeName::primitive("mixed"))
                    .visibility(Visibility::Public)
                    .initializer(CodeBlock::of("CONST_VAL", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("items", TypeName::primitive("array"))
                    .visibility(Visibility::Public)
                    .initializer(
                        sigil_quote!(Php {
                            ["alpha", "beta", "gamma", "delta", "epsilon"]
                        })
                        .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("computed", TypeName::primitive("mixed"))
                    .visibility(Visibility::Public)
                    .initializer(
                        sigil_quote!(Php {
                            SomeClass::create($$firstArg, $$secondArg)
                        })
                        .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .add_field(
                FieldSpec::builder("veryLongBoxField", TypeName::primitive("mixed"))
                    .visibility(Visibility::Public)
                    .initializer(
                        sigil_quote!(Php {
                            new Box($$a, $$b)
                        })
                        .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .add_property(
                PropertySpec::builder("name", TypeName::primitive("string"))
                    .visibility(Visibility::Public)
                    .doc("User display name.")
                    .annotate(AnnotationSpec::new("Computed"))
                    .getter(CodeBlock::of("return $this->name;", ()).unwrap())
                    .setter("name", CodeBlock::of("$this->name = $name;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_property(
                PropertySpec::builder("veryLongPropertyIdentifier", TypeName::primitive("int"))
                    .visibility(Visibility::Public)
                    .is_static()
                    .setter(
                        "veryLongSetterParameterName",
                        sigil_quote!(Php {
                            self::$$count = $$veryLongSetterParameterName;
                        })
                        .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        FileSpec::builder_with("Config.php", lang)
            .header(CodeBlock::of("<?php", ()).unwrap())
            .add_type(config)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires mago 1.74.1; run scripts/check-mago-php.sh"]
fn functions_methods_and_constructors_are_mago_fixed_points() {
    assert_mago_all_styles_widths(&NARROW_AND_STANDARD_WIDTHS, |lang| {
        let empty_short = FunSpec::builder("emptyShort")
            .add_param(ParameterSpec::new("a", TypeName::primitive("int")).unwrap())
            .add_param(ParameterSpec::new("b", TypeName::primitive("int")).unwrap())
            .returns(vec![TypeName::primitive("void")])
            .body(CodeBlock::builder().build().unwrap())
            .build()
            .unwrap();

        let non_empty_short = FunSpec::builder("nonEmptyShort")
            .doc("Adds two integers.")
            .add_param(ParameterSpec::new("a", TypeName::primitive("int")).unwrap())
            .add_param(ParameterSpec::new("b", TypeName::primitive("int")).unwrap())
            .returns(vec![TypeName::primitive("int")])
            .body(CodeBlock::of("return $a + $b;", ()).unwrap())
            .build()
            .unwrap();

        let medium_boundary = FunSpec::builder("alpha")
            .add_param(ParameterSpec::new("first", TypeName::primitive("int")).unwrap())
            .add_param(ParameterSpec::new("second", TypeName::primitive("int")).unwrap())
            .returns(vec![TypeName::primitive("void")])
            .body(CodeBlock::of("return;", ()).unwrap())
            .build()
            .unwrap();

        let long_params = FunSpec::builder("combineRecords")
            .add_param(
                ParameterSpec::new("firstVeryLongParam", TypeName::primitive("string")).unwrap(),
            )
            .add_param(
                ParameterSpec::new("secondVeryLongParam", TypeName::primitive("string")).unwrap(),
            )
            .add_param(
                ParameterSpec::builder("retryCount", TypeName::primitive("int"))
                    .default_value(CodeBlock::of("3", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .returns(vec![TypeName::primitive("string")])
            .body(CodeBlock::of("return $firstVeryLongParam;", ()).unwrap())
            .build()
            .unwrap();

        let single_compound_default = FunSpec::builder("withDefaultOpts")
            .add_param(
                ParameterSpec::builder("opts", TypeName::primitive("array"))
                    .default_value(
                        sigil_quote!(Php {
                            ["alpha", "beta", "gamma", "delta"]
                        })
                        .unwrap(),
                    )
                    .build()
                    .unwrap(),
            )
            .returns(vec![TypeName::primitive("void")])
            .body(CodeBlock::of("return;", ()).unwrap())
            .build()
            .unwrap();

        let service = TypeSpec::builder("Service", TypeKind::Class)
            .add_method(
                FunSpec::builder("__construct")
                    .is_constructor()
                    .visibility(Visibility::Public)
                    .add_param(ParameterSpec::new("host", TypeName::primitive("string")).unwrap())
                    .add_param(ParameterSpec::new("port", TypeName::primitive("int")).unwrap())
                    .body(CodeBlock::builder().build().unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("toString")
                    .visibility(Visibility::Public)
                    .is_override()
                    .annotate(
                        AnnotationSpec::new("Attr")
                            .arg("\"firstVeryLongArgumentValue\"")
                            .arg("\"secondVeryLongArgumentValue\""),
                    )
                    .returns(vec![TypeName::primitive("string")])
                    .body(CodeBlock::of("return \"Service\";", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("create")
                    .visibility(Visibility::Public)
                    .is_static()
                    .returns(vec![TypeName::primitive("self")])
                    .body(CodeBlock::of("return new self(\"localhost\", 8080);", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("withDefaultOpts")
                    .visibility(Visibility::Public)
                    .add_param(
                        ParameterSpec::builder("opts", TypeName::primitive("array"))
                            .default_value(
                                sigil_quote!(Php {
                                    ["alpha", "beta", "gamma", "delta"]
                                })
                                .unwrap(),
                            )
                            .build()
                            .unwrap(),
                    )
                    .returns(vec![TypeName::primitive("void")])
                    .body(CodeBlock::of("return;", ()).unwrap())
                    .build()
                    .unwrap(),
            )
            .add_method(
                FunSpec::builder("emptyOverflow")
                    .visibility(Visibility::Public)
                    .add_param(
                        ParameterSpec::new("firstVeryLongParam", TypeName::primitive("int"))
                            .unwrap(),
                    )
                    .add_param(
                        ParameterSpec::new("secondVeryLongParam", TypeName::primitive("int"))
                            .unwrap(),
                    )
                    .returns(vec![TypeName::primitive("void")])
                    .body(CodeBlock::builder().build().unwrap())
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        FileSpec::builder_with("Functions.php", lang)
            .header(CodeBlock::of("<?php", ()).unwrap())
            .add_function(empty_short)
            .add_function(non_empty_short)
            .add_function(medium_boundary)
            .add_function(long_params)
            .add_function(single_compound_default)
            .add_type(service)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires mago 1.74.1; run scripts/check-mago-php.sh"]
fn quoted_php_constructs_are_mago_fixed_points() {
    assert_mago_all_styles_widths(&NARROW_AND_STANDARD_WIDTHS, |lang| {
        let keys = ["alpha", "beta", "gamma", "delta"];
        let param_names = ["firstVeryLongParam", "secondVeryLongParam"];
        let call_args = ["firstCallArg", "secondCallArg", "thirdCallArg"];
        let ifaces = [
            TypeName::primitive("FirstLongInterface"),
            TypeName::primitive("SecondLongInterface"),
        ];
        let countable = TypeName::primitive("Countable");
        let iterator = TypeName::primitive("Iterator");
        let case_values = ["10", "20"];
        let show_extra = true;

        let block = sigil_quote!(Php {
            declare(strict_types=1);

            $$concat = $$a . $$b;
            $$concat .= $$c;
            $$nullsafe = $$a?->b()?->c;
            $$cast = (int) $$x;
            $$tightCast = (string)$$y;
            $$ref = &$$y;
            $$suppressed = @file_get_contents($$path);
            $$coalesce = $$a ?? $$b;
            $$coalesce ??= $$c;
            $$spaceship = $$a <=> $$b;
            $$bitwise = ($$a | $$b) & $$c;
            $$constBit = FLAG_A & $$mask;
            $$staticBit = self::MASK & $$flags;
            $$propBit = $$this->flags & $$mask;
            $$nullsafeBit = $$obj?->flags & $$mask;
            $$ternBit = $$cond ? getA() : $$b | $$c;
            $$ternParen = $$cond ? ($$a ? 1 : 2) : $$b & $$c;
            $$t = $$c ? f() : (A & B) | C;
            $$callable = strlen(...);
            $$spread = call($$a, ...$$rest);

            $$arr = [1, 2, 3];
            $$multilineArr = [
                "first",
                "second",
            ];
            $$assoc = ["firstKey" => "firstValue", "secondKey" => "secondValue", "thirdKey" => "thirdValue"];
            $$dynamic = [$for(&k in &keys; separator = ", ") { $S(k) }];
            $$dynamicCall = invoke($for(&a in &call_args; separator = ", ") { $$$N(a) });
            $$condArr = ["enabled" => $if(show_extra) { true } $else { false }];
            $$hug = process(["alpha", "beta", "gamma", "delta", "epsilon"]);
            $$hugCall = outer(inner($$firstArg, $$secondArg, $$thirdArg));
            $$hugNew = outer(new Box($$firstArg, $$secondArg, $$thirdArg));
            $$noHugCoalesce = outer($$a ?? inner($$firstArg, $$secondArg, $$thirdArg));
            $$assignCall = computeResult($$firstVeryLongArg, $$secondVeryLongArg, $$thirdVeryLongArg);
            $$assignSub = $$a - veryLongCall($$firstArg, $$secondArg);
            $$assignCoalesce = $$a ?? veryLongCall($$firstArg, $$secondArg);
            $$assignStr = "a_very_long_string_literal_value_that_exceeds_narrow_width";
            $$assignVar = $$aVeryLongVariableNameThatExceedsNarrowWidth;
            $$assignNew = new VeryLongServiceClassName($$firstArg, $$secondArg, $$thirdArg);
            $$veryLongLhsVariableNameThatTakesSpace = new Box($$a, $$b);
            $$commented = 1 $comment("inline note");

            if ($$cond) {
            } elseif ($$other) {
            } else {
            }

            if (checkCondition($$firstArg, $$secondArg, $$thirdArg)) {
                doOne();
            } elseif ($$flag) {
                doTwo();
            } else {
                doThree();
            }

            try {
                work();
            } catch (FirstException|SecondException $$e) {
                logError($$e);
            } catch (Throwable) {
            } finally {
                cleanup();
            }

            do {
                step();
            } while ($$running);

            for ($$i = 0; $$i < 10; $$i++) {
                echo $$i;
            }

            for (;;) {
                break;
            }

            for ($$veryLongCounter = init(start: 0); $$veryLongCounter < $$veryLongLimit; $$veryLongCounter++) {
                echo $$veryLongCounter;
            }

            foreach ($$items as $$key => &$$value) {
                echo $$value;
            }

            while (hasNextItem($$firstArg, $$secondArg, $$thirdArg)) {
                step();
            }

            switch ($$code) {
                case 1:
                    doOne();
                    break;
                case 2:
                case 3:
                    doTwoOrThree();
                    break;
                $for(&n in &case_values) {
                    case $L(n):
                        handle($L(n));
                        break;
                }
                default:
                    doDefault();
                    break;
            }

            $$shortMatch = match ($$code) {
                200 => "OK",
                404 => "Not Found",
                $if(show_extra) {
                    500 => "Error",
                }
                default => "Unknown",
            };

            $$longMatch = match ($$x) {
                1 => $$veryLongVariableNameThatOverflowsWidth,
                2 => "a_very_long_string_value_here_exceeding_width",
                $$veryLongConditionKeyNameHereLong => 12345,
                $$veryLongConditionKeyNameHereBool => true,
                $$veryLongConditionKeyNameHereNull => null,
                3 => new VeryLongClassName($$firstArg, $$secondArg),
                4 => computeResult($$firstArg, $$secondArg),
                $$veryLongConditionKeyNameHereArr => ["alpha", "beta", "gamma"],
                default => $$veryLongVariableNameThatOverflowsWidth,
            };

            $$fn = function (int $$x, int $$y) use ($$factor): int {
                return ($$x + $$y) * $$factor;
            };

            $$fnRef = function &(int $$x): int {
                return $$x;
            };

            $$fnEmpty = function (){};

            $$arrow = fn(int $$x): int => $$x + 1;
            $$arrowRef = fn&(int $$x): int => $$x;
            $$arrowArr = fn(int $$x): array => ["first_item", "second_item", "third_item", "fourth_item"];

            $$anon = new class($$arg1, $$arg2) extends BaseClass implements FooInterface {
                public function run(): void {
                    echo "ok";
                }
            };

            $$anonEmpty = new class {};
            $$anonEmptyTight = new class($$a){};
            $$anonEmptyClauses = new class($$a, $$b) extends VeryLongBaseClass implements FirstInterface, SecondInterface {};

            #[Route("/api/v1/users/profile", methods: ["GET", "POST"], name: "user_profile_route")]
            class QuotedUser implements $for(iface in &ifaces; separator = ", ", trailing = true) { $T(iface.clone()) } {
                public int|string $$id;
                private ($T(countable.clone())&$T(iterator.clone()))|null $$cursor;

                public function __construct(
                    private string $$name,
                    private int $$age,
                ) {}

                public function describe(int|string $$prefix, string ...$$parts): string {
                    return $$prefix;
                }

                public function withDefaultOpts(array $$opts = ["alpha", "beta", "gamma", "delta"]): void {
                    return;
                }

                public function withForParams($for(&p in &param_names; separator = ", ", trailing = true) { int $$$N(p) }): void {
                    return;
                }

                public function withTrailingComment(
                    int $$firstVeryLongParameterName,
                    int $$secondVeryLongParameterName, $comment("note")
                ): void {
                    return;
                }

                public function emptyOverflow(int $$firstVeryLongParam, int $$secondVeryLongParam): void {}
            }

            trait QuotedHelper {
                public function helper(int $$a): int {
                    return $$a;
                }
            }

            enum QuotedStatus: string {
                case Pending = "pending";
                case Done = "done";
            }

            interface QuotedRepo {
                public function findById(string $$id): ?User;

                public function fetchAll(string $$firstFilter, string $$secondFilter): array;
            }
        })
        .unwrap();

        FileSpec::builder_with("Quoted.php", lang)
            .header(CodeBlock::of("<?php", ()).unwrap())
            .add_code(block)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires mago 1.74.1; run scripts/check-mago-php.sh"]
fn mago_oracle_fails_closed_on_malformed_and_unformatted_php() {
    let php = Php::new();

    // Malformed PHP must fail with non-zero status.
    let malformed = run_mago("<?php\n\nfunction broken( {\n", 80, &php);
    assert!(
        !malformed.status.success(),
        "expected mago to reject syntax error, stdout: {}",
        String::from_utf8_lossy(&malformed.stdout)
    );

    // Unformatted PHP (K&R class brace + spaced union) must differ from mago output.
    let unformatted = "<?php\n\nclass Bad {\n    public int | string $x;\n}\n";
    let formatted_out = run_mago(unformatted, 80, &php);
    assert!(formatted_out.status.success());
    let formatted = String::from_utf8_lossy(&formatted_out.stdout);
    assert_ne!(
        formatted, unformatted,
        "expected mago to reformat non-PER-CS-2.0 PHP"
    );
    assert!(
        formatted.contains("class Bad\n{\n    public int|string $x;\n}\n"),
        "unexpected mago output:\n{formatted}"
    );
}
