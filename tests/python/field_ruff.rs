use sigil_stitch::lang::python::Python;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::modifiers::DeclarationContext;

fn render_field_with_lang(
    lang: &Python,
    annotation: TypeName,
    initializer: CodeBlock,
    width: usize,
) -> String {
    FieldSpec::builder("value", annotation)
        .initializer(initializer)
        .build()
        .unwrap()
        .emit(lang, DeclarationContext::Member)
        .unwrap()
        .render_standalone(lang, width)
        .unwrap()
}

fn render_field(annotation: TypeName, initializer: CodeBlock, width: usize) -> String {
    let lang = Python::new();
    render_field_with_lang(&lang, annotation, initializer, width)
}

#[test]
fn annotated_initializer_ignores_pragma_width_but_wraps_when_code_does_not_fit() {
    let mut initializer = CodeBlock::builder();
    initializer
        .add("make_value() ", ())
        .add_comment("type: ignore[assignment, attr-defined]");
    let initializer = initializer.build().unwrap();
    let annotation = TypeName::primitive("VeryLongAnnotatedTypeName");

    assert_eq!(
        render_field(annotation.clone(), initializer.clone(), 60),
        "value: VeryLongAnnotatedTypeName = make_value()  # type: ignore[assignment, attr-defined]\n"
    );
    assert_eq!(
        render_field(annotation, initializer, 40),
        "value: VeryLongAnnotatedTypeName = (\n    make_value()\n)  # type: ignore[assignment, attr-defined]\n"
    );

    // Inside a class body the code portion is 51 columns:
    // `    other: VeryLongAnnotatedTypeName = make_value()`
    // The two spaces before the pragma must share the WidthOpaque zero-width
    // policy so widths 51 and 52 stay single-line (matching Ruff 0.17.5).
    let class_with_pragma = |width: usize| {
        let pragma_init = sigil_quote!(Python {
            make_value() $comment("type: ignore[assignment, attr-defined]")
        })
        .unwrap();
        let field = FieldSpec::builder("other", TypeName::primitive("VeryLongAnnotatedTypeName"))
            .initializer(pragma_init)
            .build()
            .unwrap();
        let class = TypeSpec::builder("Model", TypeKind::Class)
            .add_field(field)
            .build()
            .unwrap();
        FileSpec::builder_with("model.py", Python::new())
            .add_type(class)
            .build()
            .unwrap()
            .render(width)
            .unwrap()
    };

    assert_eq!(
        class_with_pragma(50),
        "class Model:\n    other: VeryLongAnnotatedTypeName = (\n        make_value()\n    )  # type: ignore[assignment, attr-defined]\n"
    );
    for width in [51, 52, 53] {
        assert_eq!(
            class_with_pragma(width),
            "class Model:\n    other: VeryLongAnnotatedTypeName = make_value()  # type: ignore[assignment, attr-defined]\n",
            "width {width} should keep single-line pragma field"
        );
    }
}

#[test]
fn annotated_initializer_uses_inner_breaks_when_the_call_prefix_fits() {
    let initializer = sigil_quote!(Python {
        make_value(first_arg, second_arg, third_arg)
    })
    .unwrap();
    let annotation = TypeName::primitive("VeryLongAnnotatedTypeName");

    assert_eq!(
        render_field(annotation.clone(), initializer.clone(), 46),
        "value: VeryLongAnnotatedTypeName = make_value(\n    first_arg, second_arg, third_arg\n)\n"
    );
    assert_eq!(
        render_field(annotation, initializer, 40),
        "value: VeryLongAnnotatedTypeName = (\n    make_value(\n        first_arg, second_arg, third_arg\n    )\n)\n"
    );
}

#[test]
fn annotated_initializer_trims_the_quoted_statement_newline() {
    let initializer = sigil_quote!(Python { None }).unwrap();
    assert_eq!(
        render_field(
            TypeName::optional(TypeName::primitive("str")),
            initializer,
            88
        ),
        "value: str | None = None\n"
    );
}

#[test]
fn wrapped_field_initializer_closes_at_class_member_indent() {
    let field = FieldSpec::builder("value", TypeName::primitive("VeryLongAnnotatedTypeName"))
        .initializer(sigil_quote!(Python { make_value() }).unwrap())
        .build()
        .unwrap();
    let class = TypeSpec::builder("Model", TypeKind::Class)
        .add_field(field)
        .build()
        .unwrap();
    let file = FileSpec::builder_with("model.py", Python::new())
        .add_type(class)
        .build()
        .unwrap();
    assert_eq!(
        file.render(44).unwrap(),
        "class Model:\n    value: VeryLongAnnotatedTypeName = (\n        make_value()\n    )\n",
    );
}

#[test]
fn opaque_multiline_initializer_is_not_reindented() {
    let initializer = sigil_quote!(Python {
        $L("\"\"\"first line\nsecond line\"\"\"")
    })
    .unwrap();
    assert_eq!(
        render_field(TypeName::primitive("str"), initializer, 40),
        "value: str = \"\"\"first line\nsecond line\"\"\"\n"
    );
}

#[test]
fn preferred_initializer_preserves_tab_indentation_for_outer_and_inner_breaks() {
    let lang = Python::new().with_indent("\t");
    let initializer = sigil_quote!(Python {
        make_value(first_arg, second_arg, third_arg)
    })
    .unwrap();

    assert_eq!(
        render_field_with_lang(
            &lang,
            TypeName::primitive("VeryLongAnnotatedTypeName"),
            initializer,
            40,
        ),
        "value: VeryLongAnnotatedTypeName = (\n\tmake_value(\n\t\tfirst_arg, second_arg, third_arg\n\t)\n)\n"
    );
}

#[test]
fn class_field_initializer_transitions_across_all_four_layout_states() {
    let render_at = |width: usize| {
        let field = FieldSpec::builder("value", TypeName::primitive("VeryLongAnnotatedTypeName"))
            .initializer(
                sigil_quote!(Python {
                    make_value(first_arg, second_arg, third_arg)
                })
                .unwrap(),
            )
            .build()
            .unwrap();
        let class = TypeSpec::builder("Model", TypeKind::Class)
            .add_field(field)
            .build()
            .unwrap();
        FileSpec::builder_with("model.py", Python::new())
            .add_type(class)
            .build()
            .unwrap()
            .render(width)
            .unwrap()
    };

    assert_eq!(
        render_at(40),
        "class Model:\n    value: VeryLongAnnotatedTypeName = (\n        make_value(\n            first_arg,\n            second_arg,\n            third_arg,\n        )\n    )\n"
    );
    assert_eq!(
        render_at(44),
        "class Model:\n    value: VeryLongAnnotatedTypeName = (\n        make_value(\n            first_arg, second_arg, third_arg\n        )\n    )\n"
    );
    assert_eq!(
        render_at(50),
        "class Model:\n    value: VeryLongAnnotatedTypeName = make_value(\n        first_arg, second_arg, third_arg\n    )\n"
    );
    assert_eq!(
        render_at(83),
        "class Model:\n    value: VeryLongAnnotatedTypeName = make_value(first_arg, second_arg, third_arg)\n"
    );
}

#[test]
fn flat_nested_optional_in_multiline_dict_does_not_leak_conditional_indent() {
    let ty = TypeName::map(
        TypeName::primitive("VeryLongDictionaryKeyTypeName"),
        TypeName::optional(TypeName::primitive("int")),
    );
    let field = FieldSpec::builder("mapping", ty).build().unwrap();
    let class = TypeSpec::builder("Model", TypeKind::Class)
        .add_field(field)
        .build()
        .unwrap();
    let rendered = FileSpec::builder_with("model.py", Python::new())
        .add_type(class)
        .build()
        .unwrap()
        .render(40)
        .unwrap();
    assert_eq!(
        rendered,
        "class Model:\n    mapping: dict[\n        VeryLongDictionaryKeyTypeName,\n        int | None,\n    ]\n"
    );
}

#[test]
fn sibling_calls_in_preferred_initializer_keep_short_prefix_call_flat() {
    let initializer = sigil_quote!(Python {
        f(a) + g(first_arg, second_arg, third_arg)
    })
    .unwrap();
    let field = FieldSpec::builder("value", TypeName::primitive("int"))
        .initializer(initializer)
        .build()
        .unwrap();
    let class = TypeSpec::builder("Model", TypeKind::Class)
        .add_field(field)
        .build()
        .unwrap();
    let rendered = FileSpec::builder_with("model.py", Python::new())
        .add_type(class)
        .build()
        .unwrap()
        .render(40)
        .unwrap();
    assert_eq!(
        rendered,
        "class Model:\n    value: int = f(a) + g(\n        first_arg, second_arg, third_arg\n    )\n"
    );
}

#[test]
fn bare_soft_break_in_preferred_initializer_wraps_instead_of_breaking_outside_parens() {
    let initializer = CodeBlock::of("a%W+ b", ()).unwrap();
    assert_eq!(
        render_field(TypeName::primitive("int"), initializer, 14),
        "value: int = (\n    a\n    + b\n)\n"
    );
}

#[test]
fn relative_dedent_initializer_cannot_borrow_preferred_wrapper_indent() {
    let relative = CodeBlock::of("%<x%>", ()).unwrap();
    let field = FieldSpec::builder("value", TypeName::primitive("int"))
        .initializer(relative)
        .build()
        .unwrap();
    let class = TypeSpec::builder("Model", TypeKind::Class)
        .add_field(field)
        .build()
        .unwrap();
    let err = FileSpec::builder_with("model.py", Python::new())
        .add_type(class)
        .build()
        .unwrap()
        .render(80)
        .unwrap_err();
    assert!(matches!(
        err.source_preparation(),
        Some(
            sigil_stitch::error::SourcePreparationError::InvalidRewrittenSource {
                violation: sigil_stitch::error::StructureViolation::MalformedLayoutEdges,
                ..
            }
        )
    ));
}

#[test]
fn multiline_indent_unit_is_rejected_across_import_raw_and_standalone_paths() {
    use sigil_stitch::error::RenderError;

    let bad_lang = Python::new().with_indent("\n");
    let expected = RenderError::InvalidIndentUnit {
        language: "py".to_owned(),
    };

    let import_only = FileSpec::builder_with("imports.py", bad_lang.clone())
        .add_import(ImportSpec::named("json", "dumps"))
        .build()
        .unwrap()
        .render(8)
        .unwrap_err();
    assert_eq!(import_only.render(), Some(&expected));

    let raw_only = FileSpec::builder_with("raw.py", bad_lang.clone())
        .add_raw("x = 1\n")
        .build()
        .unwrap()
        .render(80)
        .unwrap_err();
    assert_eq!(raw_only.render(), Some(&expected));

    let raw_with_imports = FileSpec::builder_with("raw_imports.py", bad_lang.clone())
        .add_raw_with_imports("x: Path\n", vec![TypeName::importable("pathlib", "Path")])
        .build()
        .unwrap()
        .render(80)
        .unwrap_err();
    assert_eq!(raw_with_imports.render(), Some(&expected));

    let standalone = CodeBlock::of("x = 1", ())
        .unwrap()
        .render_standalone(&bad_lang, 80)
        .unwrap_err();
    assert_eq!(standalone.render(), Some(&expected));
}
