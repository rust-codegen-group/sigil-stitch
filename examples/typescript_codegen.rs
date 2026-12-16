//! Generate a TypeScript file — builder API vs `sigil_quote!` comparison.
//!
//! Demonstrates: class, interface with generics, enum, PropertySpec, union types,
//! function types, optional fields, aliased imports, side-effect imports, default
//! parameter values, `next_control_flow` (else-if chaining), and `$for` in object literals.
//!
//! Run: `cargo run --example typescript_codegen`

use sigil_stitch::prelude::*;

fn main() {
    println!("=== Builder API ===\n");
    let builder_output = builder_approach();
    println!("{builder_output}");

    println!("=== sigil_quote! Macro ===\n");
    let macro_output = macro_approach();
    println!("{macro_output}");
}

// These public keys are distinct even though `class` would be escaped as a binding.
fn json_fields() -> [FieldSpec; 2] {
    [("class", 1), ("class_", 2)].map(|(key, value)| {
        FieldSpec::builder(key, TypeName::primitive("number"))
            .initializer(CodeBlock::of("%L", value.to_string()).unwrap())
            .build()
            .unwrap()
    })
}

fn builder_approach() -> String {
    let user_type = TypeName::importable_type("./models", "User");
    let comment_reason = "Initialize service state";
    let comment_label = "TODO";
    let v_interp = "User";
    let comment_note = "validate user input";
    let not_found = TypeName::importable_type("./errors", "NotFoundError");
    let event_emitter = TypeName::importable("events", "EventEmitter");

    // --- Enum: string-valued variants ---
    let status_enum = TypeSpec::builder("Status", TypeKind::Enum)
        .visibility(Visibility::Public)
        .add_variant(
            EnumVariantSpec::builder("Active")
                .discriminant(CodeBlock::of("%S", (StringLitArg("active".into()),)).unwrap())
                .build()
                .unwrap(),
        )
        .add_variant(
            EnumVariantSpec::builder("Inactive")
                .discriminant(CodeBlock::of("%S", (StringLitArg("inactive".into()),)).unwrap())
                .build()
                .unwrap(),
        )
        .add_variant(
            EnumVariantSpec::builder("Suspended")
                .discriminant(CodeBlock::of("%S", (StringLitArg("suspended".into()),)).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    // --- Interface with generic type param ---
    let repo_iface = TypeSpec::builder("Repository", TypeKind::Interface)
        .visibility(Visibility::Public)
        .add_generic_param(GenericParamSpec::single("T").unwrap())
        .add_method(
            FunSpec::builder("findById")
                .returns(vec![TypeName::application(
                    TypeName::primitive("Promise"),
                    vec![TypeArgument::Single(TypeName::union(vec![
                        TypeName::primitive("T"),
                        TypeName::primitive("null"),
                    ]))],
                )])
                .add_param(ParameterSpec::new("id", TypeName::primitive("string")).unwrap())
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("save")
                .returns(vec![TypeName::application(
                    TypeName::primitive("Promise"),
                    vec![TypeArgument::Single(TypeName::primitive("void"))],
                )])
                .add_param(ParameterSpec::new("entity", TypeName::primitive("T")).unwrap())
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("findAll")
                .returns(vec![TypeName::application(
                    TypeName::primitive("Promise"),
                    vec![TypeArgument::Single(TypeName::array(TypeName::primitive(
                        "T",
                    )))],
                )])
                .add_param(ParameterSpec::new("limit", TypeName::primitive("number")).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    // --- Class with service methods ---
    let mut tb = TypeSpec::builder("UserService", TypeKind::Class)
        .visibility(Visibility::Public)
        .doc("Service for managing users.")
        .add_field(
            FieldSpec::builder("userRepo", TypeName::primitive("UserRepository"))
                .visibility(Visibility::Private)
                .is_readonly()
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("nickname", TypeName::primitive("string"))
                .is_optional()
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder(
                "onChange",
                TypeName::callable(
                    vec![
                        CallableParam::Single {
                            name: None,
                            type_name: TypeName::primitive("User"),
                            presence: CallableParamPresence::Required,
                        },
                        CallableParam::Single {
                            name: None,
                            type_name: TypeName::primitive("string"),
                            presence: CallableParamPresence::Required,
                        },
                    ],
                    vec![TypeName::primitive("void")],
                ),
            )
            .is_optional()
            .build()
            .unwrap(),
        );

    // PropertySpec: getter/setter
    let get_body = CodeBlock::of("return this.userRepo.count;", ()).unwrap();
    let prop = PropertySpec::builder("totalUsers", TypeName::primitive("number"))
        .getter(get_body)
        .build()
        .unwrap();

    let mut body = CodeBlock::builder();
    body.add_attribute("override");
    body.add_comment(&format!("{}: {}", comment_label, comment_reason));
    body.add("const _user = %V", (VerbatimStrArg(v_interp.to_string()),));
    body.add_line();
    body.add_statement(
        "const user = await this.userRepo.findById(%S) %R",
        (
            StringLitArg("id".into()),
            CommentArg(comment_note.to_string()),
        ),
    );
    body.begin_control_flow("if (!user)", ());
    body.add_statement("throw new %T('User not found')", (not_found,));
    body.end_control_flow();
    body.add_statement("return user", ());

    let get_user = FunSpec::builder("getUser")
        .is_async()
        .add_param(
            ParameterSpec::builder("id", TypeName::primitive("string"))
                .default_value(CodeBlock::of("%S", (StringLitArg("default".into()),)).unwrap())
                .build()
                .unwrap(),
        )
        .returns(vec![TypeName::application(
            TypeName::primitive("Promise"),
            vec![TypeArgument::Single(user_type)],
        )])
        .body(body.build().unwrap())
        .build()
        .unwrap();

    let mut log_body = CodeBlock::builder();
    log_body.add("const emitter = new %T();", (event_emitter,));
    log_body.add_line();
    log_body.add_statement("emitter.emit('log', message)", ());

    let log_fn = FunSpec::builder("log")
        .is_static()
        .add_param(ParameterSpec::new("message", TypeName::primitive("string")).unwrap())
        .body(log_body.build().unwrap())
        .build()
        .unwrap();

    // Use the same string key for the output property and the field lookup.
    let mut to_json_body = CodeBlock::builder();
    to_json_body.add("return {", ());
    to_json_body.add_line();
    for field in json_fields() {
        let key = field.name();
        to_json_body.add(
            "[%S]: this[%S],",
            (StringLitArg(key.into()), StringLitArg(key.into())),
        );
        to_json_body.add_line();
        tb = tb.add_field(field);
    }
    to_json_body.add("};", ());

    let to_json = FunSpec::builder("toJson")
        .returns(vec![TypeName::primitive("Record<string, unknown>")])
        .body(to_json_body.build().unwrap())
        .build()
        .unwrap();

    let tb = tb
        .add_property(prop)
        .add_method(get_user)
        .add_method(log_fn)
        .add_method(to_json);

    FileSpec::builder("UserService.ts")
        .add_import(ImportSpec::side_effect("reflect-metadata"))
        .add_import(ImportSpec::named_as("lodash", "merge", "deepMerge"))
        .add_type(status_enum)
        .add_type(repo_iface)
        .add_type(tb.build().unwrap())
        .build()
        .unwrap()
        .render(80)
        .unwrap()
}

fn macro_approach() -> String {
    let user_type = TypeName::importable_type("./models", "User");
    let comment_reason = "Initialize service state";
    let comment_label = "TODO";
    let v_interp = "User";
    let comment_note = "validate user input";
    let not_found = TypeName::importable_type("./errors", "NotFoundError");
    let event_emitter = TypeName::importable("events", "EventEmitter");

    // --- Enum: string-valued variants ---
    let status_enum = TypeSpec::builder("Status", TypeKind::Enum)
        .visibility(Visibility::Public)
        .add_variant(
            EnumVariantSpec::builder("Active")
                .discriminant(CodeBlock::of("%S", (StringLitArg("active".into()),)).unwrap())
                .build()
                .unwrap(),
        )
        .add_variant(
            EnumVariantSpec::builder("Inactive")
                .discriminant(CodeBlock::of("%S", (StringLitArg("inactive".into()),)).unwrap())
                .build()
                .unwrap(),
        )
        .add_variant(
            EnumVariantSpec::builder("Suspended")
                .discriminant(CodeBlock::of("%S", (StringLitArg("suspended".into()),)).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    // --- Interface with generic type param ---
    let repo_iface = TypeSpec::builder("Repository", TypeKind::Interface)
        .visibility(Visibility::Public)
        .add_generic_param(GenericParamSpec::single("T").unwrap())
        .add_method(
            FunSpec::builder("findById")
                .returns(vec![TypeName::application(
                    TypeName::primitive("Promise"),
                    vec![TypeArgument::Single(TypeName::union(vec![
                        TypeName::primitive("T"),
                        TypeName::primitive("null"),
                    ]))],
                )])
                .add_param(ParameterSpec::new("id", TypeName::primitive("string")).unwrap())
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("save")
                .returns(vec![TypeName::application(
                    TypeName::primitive("Promise"),
                    vec![TypeArgument::Single(TypeName::primitive("void"))],
                )])
                .add_param(ParameterSpec::new("entity", TypeName::primitive("T")).unwrap())
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("findAll")
                .returns(vec![TypeName::application(
                    TypeName::primitive("Promise"),
                    vec![TypeArgument::Single(TypeName::array(TypeName::primitive(
                        "T",
                    )))],
                )])
                .add_param(ParameterSpec::new("limit", TypeName::primitive("number")).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    // --- Class with service methods ---
    let body = sigil_quote!(TypeScript {
        $attr("override")
        $comment("@{comment_label}: @{comment_reason}");
        const _user = $V("@{v_interp}");
        const user = await this.userRepo.findById($S("id")) $comment(comment_note);
        if(!user) {
            throw new $T(not_found)($S("User not found"));
        }
        return user;
    })
    .unwrap();

    let get_user = FunSpec::builder("getUser")
        .is_async()
        .add_param(
            ParameterSpec::builder("id", TypeName::primitive("string"))
                .default_value(CodeBlock::of("%S", (StringLitArg("default".into()),)).unwrap())
                .build()
                .unwrap(),
        )
        .returns(vec![TypeName::application(
            TypeName::primitive("Promise"),
            vec![TypeArgument::Single(user_type)],
        )])
        .body(body)
        .build()
        .unwrap();

    let log_body = sigil_quote!(TypeScript {
        const emitter = new $T(event_emitter)();
        emitter.emit($S("log"), message);
    })
    .unwrap();

    let log_fn = FunSpec::builder("log")
        .is_static()
        .add_param(ParameterSpec::new("message", TypeName::primitive("string")).unwrap())
        .body(log_body)
        .build()
        .unwrap();

    // --- toJson(): $for inside object literal (sigil_quote! macro) ---
    let fields = json_fields();

    let to_json_body = sigil_quote!(TypeScript {
        return {
            $for(field in &fields) {
                [$S(field.name())]: this[$S(field.name())],
            }
        };
    })
    .unwrap();

    let to_json = FunSpec::builder("toJson")
        .returns(vec![TypeName::primitive("Record<string, unknown>")])
        .body(to_json_body)
        .build()
        .unwrap();

    let get_body = sigil_quote!(TypeScript {
        return this.userRepo.count;
    })
    .unwrap();

    let prop = PropertySpec::builder("totalUsers", TypeName::primitive("number"))
        .getter(get_body)
        .build()
        .unwrap();

    let mut tb = TypeSpec::builder("UserService", TypeKind::Class)
        .visibility(Visibility::Public)
        .doc("Service for managing users.")
        .add_field(
            FieldSpec::builder("userRepo", TypeName::primitive("UserRepository"))
                .visibility(Visibility::Private)
                .is_readonly()
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("nickname", TypeName::primitive("string"))
                .is_optional()
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder(
                "onChange",
                TypeName::callable(
                    vec![
                        CallableParam::Single {
                            name: None,
                            type_name: TypeName::primitive("User"),
                            presence: CallableParamPresence::Required,
                        },
                        CallableParam::Single {
                            name: None,
                            type_name: TypeName::primitive("string"),
                            presence: CallableParamPresence::Required,
                        },
                    ],
                    vec![TypeName::primitive("void")],
                ),
            )
            .is_optional()
            .build()
            .unwrap(),
        )
        .add_property(prop)
        .add_method(get_user)
        .add_method(log_fn)
        .add_method(to_json);
    for field in fields {
        tb = tb.add_field(field);
    }

    FileSpec::builder("UserService.ts")
        .add_import(ImportSpec::side_effect("reflect-metadata"))
        .add_import(ImportSpec::named_as("lodash", "merge", "deepMerge"))
        .add_type(status_enum)
        .add_type(repo_iface)
        .add_type(tb.build().unwrap())
        .build()
        .unwrap()
        .render(80)
        .unwrap()
}

#[test]
fn to_json_keeps_keyword_and_suffixed_fields_distinct() {
    for output in [macro_approach(), builder_approach()] {
        let compact: String = output.split_whitespace().collect();
        assert!(compact.contains("['class']:this['class'],"), "{output}");
        assert!(compact.contains("['class_']:this['class_'],"), "{output}");
        assert!(compact.contains("class:number=1;"), "{output}");
        assert!(compact.contains("class_:number=2;"), "{output}");
    }
}
