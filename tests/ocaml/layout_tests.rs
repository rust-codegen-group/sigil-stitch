use sigil_stitch::code_block::CodeBlock;
use sigil_stitch::code_node::BlockIntent;
use sigil_stitch::code_renderer::CodeRenderer;
use sigil_stitch::error::{FunctionLoweringError, SigilStitchError};
use sigil_stitch::import::ImportGroup;
use sigil_stitch::lang::ocaml::OCaml;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::closed_sum_case_spec::ClosedSumCaseSpec;
use sigil_stitch::spec::closed_sum_spec::ClosedSumSpec;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::file_spec::FileSpecBuilder;
use sigil_stitch::spec::where_spec::{
    CallableParam, CallableParamPresence, GenericParamSpec, TypeArgument,
};

fn render_file(
    lang: OCaml,
    filename: &str,
    width: usize,
    build: impl FnOnce(FileSpecBuilder) -> FileSpecBuilder,
) -> String {
    build(FileSpec::builder_with(filename, lang))
        .build()
        .unwrap()
        .render(width)
        .unwrap()
}

#[test]
fn ocaml_type_name_lowering_fixes_unit_option_nested_tuples_and_multi_arg_applications() {
    let ml = OCaml::new();
    let imports = ImportGroup::new();

    let render_ty = |ty: TypeName, width: usize| {
        let block = CodeBlock::of("type t = %T", (ty,)).unwrap();
        CodeRenderer::new(&ml, &imports, width)
            .render(&block)
            .unwrap()
    };

    // Empty tuple lowers to `unit` with no redundant parentheses in postfix types.
    assert_eq!(
        render_ty(TypeName::optional(TypeName::tuple(vec![])), 80),
        "type t = unit option"
    );
    assert_eq!(
        render_ty(TypeName::readonly_array(TypeName::tuple(vec![])), 80),
        "type t = unit list"
    );

    // Nested tuples and callables inside tuples require parentheses.
    let nested = TypeName::tuple(vec![
        TypeName::tuple(vec![
            TypeName::primitive("int"),
            TypeName::primitive("string"),
        ]),
        TypeName::callable(
            vec![CallableParam::Single {
                name: None,
                type_name: TypeName::primitive("int"),
                presence: CallableParamPresence::Required,
            }],
            vec![TypeName::primitive("string")],
        ),
        TypeName::primitive("bool"),
    ]);
    assert_eq!(
        render_ty(nested, 80),
        "type t = (int * string) * (int -> string) * bool"
    );

    // Multi-argument applications strip redundant outer parentheses around tuple/callable args.
    let result_ty = TypeName::application(
        TypeName::primitive("result"),
        vec![
            TypeArgument::Single(TypeName::tuple(vec![
                TypeName::primitive("int"),
                TypeName::primitive("string"),
            ])),
            TypeArgument::Single(TypeName::callable(
                vec![CallableParam::Single {
                    name: None,
                    type_name: TypeName::primitive("int"),
                    presence: CallableParamPresence::Required,
                }],
                vec![TypeName::primitive("bool")],
            )),
        ],
    );
    assert_eq!(
        render_ty(result_ty, 80),
        "type t = (int * string, int -> bool) result"
    );

    // Multi-arg Map wraps with padded `( a,\n  b )\nHashtbl.t` at narrow width.
    let long_map = TypeSpec::builder("t", TypeKind::TypeAlias)
        .extends(TypeName::map(
            TypeName::primitive("very_long_key_type"),
            TypeName::primitive("very_long_value_type"),
        ))
        .build()
        .unwrap();
    assert_eq!(
        render_file(OCaml::new(), "map.ml", 80, |f| f.add_type(long_map.clone())),
        "type t = (very_long_key_type, very_long_value_type) Hashtbl.t\n"
    );
    assert_eq!(
        render_file(OCaml::new(), "map.ml", 45, |f| f.add_type(long_map)),
        "type t =\n  ( very_long_key_type,\n    very_long_value_type )\n  Hashtbl.t\n"
    );
}

#[test]
fn ocaml_records_variants_closed_sums_and_custom_indent_wrap_cleanly() {
    let record = TypeSpec::builder("person", TypeKind::Struct)
        .doc("A person record.")
        .add_field(
            FieldSpec::builder("first_name", TypeName::primitive("string"))
                .doc("Given name.")
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("last_name", TypeName::primitive("string"))
                .doc("Family name.")
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    // Flat at wide width (type doc placed after record, field docs placed after fields).
    let wide = render_file(OCaml::new(), "person.ml", 100, |f| {
        f.add_type(record.clone())
    });
    assert_eq!(
        wide,
        "type person = { first_name : string;  (** Given name. *) last_name : string  (** Family name. *) }\n(** A person record. *)\n"
    );

    // Multiline at narrow width (`{` stays on `type ... =` line, `;` before docs).
    let narrow = render_file(OCaml::new(), "person.ml", 40, |f| {
        f.add_type(record.clone())
    });
    assert_eq!(
        narrow,
        "type person = {\n  first_name : string;\n      (** Given name. *)\n  last_name : string;\n      (** Family name. *)\n}\n(** A person record. *)\n"
    );

    // Custom 4-space indentation scales record fields and broken doc comments cleanly.
    let four_space = render_file(OCaml::new().with_indent("    "), "person.ml", 40, |f| {
        f.add_type(record)
    });
    assert_eq!(
        four_space,
        "type person = {\n    first_name : string;\n            (** Given name. *)\n    last_name : string;\n            (** Family name. *)\n}\n(** A person record. *)\n"
    );

    // ClosedSum: empty sum, flat sum, broken sum with leading `| ` on first constructor,
    // post-constructor OCamldoc, and width-aware inline record payload.
    let empty_sum = ClosedSumSpec::builder("empty").build().unwrap();
    assert_eq!(
        render_file(OCaml::new(), "empty.ml", 80, |f| f
            .add_closed_sum(empty_sum)),
        "type empty = |\n"
    );

    let event = ClosedSumSpec::builder("event")
        .doc("UI events.")
        .add_case(
            ClosedSumCaseSpec::builder("Clicked")
                .record_field(FieldSpec::of("target_id", TypeName::primitive("string")))
                .record_field(FieldSpec::of("client_x", TypeName::primitive("int")))
                .doc("Pointer click.")
                .build()
                .unwrap(),
        )
        .add_case(ClosedSumCaseSpec::unit("Closed").unwrap())
        .build()
        .unwrap();

    let event_wide = render_file(OCaml::new(), "event.ml", 100, |f| {
        f.add_closed_sum(event.clone())
    });
    assert_eq!(
        event_wide,
        "(** UI events. *)\ntype event = Clicked of { target_id : string; client_x : int }  (** Pointer click. *) | Closed\n"
    );

    let event_narrow = render_file(OCaml::new(), "event.ml", 45, |f| {
        f.add_closed_sum(event.clone())
    });
    assert_eq!(
        event_narrow,
        "(** UI events. *)\ntype event =\n  | Clicked of {\n      target_id : string;\n      client_x : int;\n    }  (** Pointer click. *)\n  | Closed\n"
    );

    let event_4sp = render_file(OCaml::new().with_indent("    "), "event.ml", 45, |f| {
        f.add_closed_sum(event)
    });
    assert!(
        event_4sp.contains("    | Clicked of {\n            target_id : string;\n            client_x : int;\n        }"),
        "{event_4sp}"
    );
}

#[test]
fn ocaml_functions_wrap_curried_params_untyped_params_and_suffixes() {
    let typed = FunSpec::builder("compute")
        .add_param(ParameterSpec::of("alpha", TypeName::primitive("int")))
        .add_param(ParameterSpec::of("beta", TypeName::primitive("string")))
        .add_param(ParameterSpec::of("gamma", TypeName::primitive("bool")))
        .returns(vec![TypeName::primitive("int")])
        .body(CodeBlock::of("alpha", ()).unwrap())
        .build()
        .unwrap();

    assert_eq!(
        render_file(OCaml::new(), "fn.ml", 80, |f| f.add_function(typed.clone())),
        "let compute (alpha : int) (beta : string) (gamma : bool) : int = alpha\n"
    );
    assert_eq!(
        render_file(OCaml::new(), "fn.ml", 45, |f| f.add_function(typed.clone())),
        "let compute (alpha : int) (beta : string)\n    (gamma : bool) : int =\n  alpha\n"
    );
    assert_eq!(
        render_file(OCaml::new().with_indent("    "), "fn.ml", 45, |f| {
            f.add_function(typed)
        }),
        "let compute (alpha : int) (beta : string)\n        (gamma : bool) : int =\n    alpha\n"
    );

    // Untyped params must NOT be wrapped in redundant parentheses.
    let untyped = FunSpec::builder("add")
        .add_param(ParameterSpec::of("a", TypeName::primitive("")))
        .add_param(ParameterSpec::of("b", TypeName::primitive("")))
        .body(CodeBlock::of("a + b", ()).unwrap())
        .build()
        .unwrap();
    assert_eq!(
        render_file(OCaml::new(), "add.ml", 80, |f| f.add_function(untyped)),
        "let add a b = a + b\n"
    );

    // Import-only files end with a single newline.
    assert_eq!(
        render_file(OCaml::new(), "imports.ml", 80, |f| {
            f.add_import(ImportSpec::named("List", "map"))
                .add_import(ImportSpec::named("Hashtbl", "create"))
        }),
        "open Hashtbl\nopen List\n"
    );
}

#[test]
fn ocaml_quoted_collections_operators_braces_and_let_boundaries() {
    let block = sigil_quote!(OCaml {
        let mul = ( * )
        let add = (+)
        let empty_arr = [||]
        let arr = [| "alpha_item"; "beta_item"; "gamma_item" |]
        let xs = [ "alpha_item"; "beta_item"; "gamma_item" ]
        let rec_fn (x : int) = { first_field = x; second_field = true }
        let upd = { original_user with first_field = 1; second_field = false }
        let tup = (first_component, second_component, third_component)
        let cons = x :: xs
        let flt = a +. b *. c -. d /. e
        let app = f @@ (xs @ ys)
        let coerce = (v :> super)
        let meth = obj #call arg
        let meth_expr = (get_obj ())#call arg
        let prime = $N("x'")
        let kw_neg cond = if cond then -(a + b) else -c
        let rec_sub = { a = 1 } - 2
        let opt ?(x = 1) ~lbl:v ~lbl2:(e) = x + v + e
        let attr_val = x [@inline]
        let multi_a x =
            x + 1
        let multi_b y =
            y * 2
    })
    .unwrap();

    let wide = render_file(OCaml::new(), "q.ml", 100, |f| f.add_code(block.clone()));
    assert!(wide.contains("let mul = ( * )\n"), "{wide}");
    assert!(wide.contains("let add = ( + )\n"), "{wide}");
    assert!(wide.contains("let empty_arr = [||]\n"), "{wide}");
    assert!(
        wide.contains("let arr = [| \"alpha_item\"; \"beta_item\"; \"gamma_item\" |]\n"),
        "{wide}"
    );
    assert!(
        wide.contains("let xs = [ \"alpha_item\"; \"beta_item\"; \"gamma_item\" ]\n"),
        "{wide}"
    );
    assert!(
        wide.contains("let rec_fn (x : int) = { first_field = x; second_field = true }\n"),
        "{wide}"
    );
    assert!(
        wide.contains("let upd = { original_user with first_field = 1; second_field = false }\n"),
        "{wide}"
    );
    assert!(
        wide.contains("let tup = (first_component, second_component, third_component)\n"),
        "{wide}"
    );
    assert!(wide.contains("let cons = x :: xs\n"), "{wide}");
    assert!(wide.contains("let flt = a +. b *. c -. d /. e\n"), "{wide}");
    assert!(wide.contains("let app = f @@ (xs @ ys)\n"), "{wide}");
    assert!(wide.contains("let coerce = (v :> super)\n"), "{wide}");
    assert!(wide.contains("let meth = obj#call arg\n"), "{wide}");
    assert!(
        wide.contains("let meth_expr = (get_obj ())#call arg\n"),
        "{wide}"
    );
    assert!(wide.contains("let prime = x'\n"), "{wide}");
    assert!(
        wide.contains("let kw_neg cond = if cond then -(a + b) else -c\n"),
        "{wide}"
    );
    assert!(wide.contains("let rec_sub = { a = 1 } - 2\n"), "{wide}");
    assert!(
        wide.contains("let opt ?(x = 1) ~lbl:v ~lbl2:(e) = x + v + e\n"),
        "{wide}"
    );
    assert!(wide.contains("let attr_val = x [@inline]\n"), "{wide}");
    assert!(
        wide.contains("let multi_a x =\n  x + 1\nlet multi_b y =\n  y * 2\n"),
        "rewrite_ocaml must stop indenting at subsequent top-level let:\n{wide}"
    );

    // Narrow width wraps collections with trailing `;`, tuples with `( a,\n  b )`,
    // and record updates with `base with\n  field;`.
    let narrow = render_file(OCaml::new(), "q.ml", 40, |f| f.add_code(block));
    assert!(
        narrow.contains(
            "let arr =\n  [|\n    \"alpha_item\";\n    \"beta_item\";\n    \"gamma_item\";\n  |]\n"
        ),
        "{narrow}"
    );
    assert!(
        narrow.contains("let upd =\n  {\n    original_user with\n    first_field = 1;\n    second_field = false;\n  }\n"),
        "{narrow}"
    );
    assert!(
        narrow.contains(
            "let tup =\n  ( first_component,\n    second_component,\n    third_component )\n"
        ),
        "{narrow}"
    );
}

#[test]
fn ocaml_enum_variant_doc_and_type_params_scale_across_widths() {
    let variant = TypeSpec::builder("result_box", TypeKind::Enum)
        .add_generic_param(GenericParamSpec::single("alpha").unwrap())
        .add_generic_param(GenericParamSpec::single("beta").unwrap())
        .add_variant(
            EnumVariantSpec::builder("Ok")
                .positional_payload(TypeName::primitive("'alpha"))
                .doc("Success payload.")
                .build()
                .unwrap(),
        )
        .add_variant(
            EnumVariantSpec::builder("Err")
                .positional_payload(TypeName::primitive("'beta"))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let wide = render_file(OCaml::new(), "res.ml", 100, |f| f.add_type(variant.clone()));
    assert_eq!(
        wide,
        "type ('alpha, 'beta) result_box = Ok of 'alpha  (** Success payload. *) | Err of 'beta\n"
    );

    let narrow = render_file(OCaml::new(), "res.ml", 40, |f| f.add_type(variant));
    assert_eq!(
        narrow,
        "type ('alpha, 'beta) result_box =\n  | Ok of 'alpha\n      (** Success payload. *)\n  | Err of 'beta\n"
    );
}

#[test]
fn ocaml_direct_and_layout_paths_preserve_plain_block_parity() {
    let ml = OCaml::new();
    let imports = ImportGroup::new();

    let mut plain = CodeBlock::builder();
    plain.begin_control_flow("if ready", ());
    plain.add_statement("print_endline \"ok\"", ());
    plain.next_control_flow("else", ());
    plain.add_statement("print_endline \"no\"", ());
    plain.end_control_flow();
    plain.add_statement("let done_flag = true", ());
    let plain = plain.build().unwrap();

    // Direct path (no SoftBreak / LayoutBlock).
    let direct_rendered = CodeRenderer::new(&ml, &imports, 80).render(&plain).unwrap();
    assert_eq!(
        direct_rendered,
        "if ready then\n  print_endline \"ok\"\nelse\n  print_endline \"no\"\nlet done_flag = true\n"
    );

    // Force LayoutAdapter by appending a single SoftBreak inside a trailing statement.
    let mut with_layout = CodeBlock::builder();
    with_layout.add_code(plain);
    with_layout.add_code(
        sigil_quote!(OCaml {
            let pair = (1, 2)
        })
        .unwrap(),
    );
    let with_layout = with_layout.build().unwrap();
    let layout_rendered = CodeRenderer::new(&ml, &imports, 80)
        .render(&with_layout)
        .unwrap();
    assert_eq!(
        layout_rendered,
        format!("{direct_rendered}let pair = (1, 2)\n")
    );
}

#[test]
fn ocaml_layout_edge_cases_cover_docs_extra_members_loops_vals_and_ctor_records() {
    // Constructor record application, `val` arrow & `$T(...)` signatures, and
    // mixed/empty/single-item `$for` loops inside OCaml collections and tuples.
    let empty: [&str; 0] = [];
    let one = ["solo"];
    let tail = ["beta", "gamma"];
    let map_ty = TypeName::map(
        TypeName::primitive("very_long_key_type"),
        TypeName::primitive("very_long_value_type"),
    );
    let quoted = sigil_quote!(OCaml {
        let wrapped = Some { first_name = $S("Alice"); last_name = $S("Smith") }
        let empty_for_list = [$for(x in &empty; separator = "; ") { $N(x) }]
        let empty_for_arr = [|$for(x in &empty; separator = "; ") { $N(x) }|]
        let empty_for_rec = { $for(x in &empty; separator = "; ") { $N(x) = 1 } }
        let empty_for_tup = ($for(x in &empty; separator = ", ") { $N(x) })
        let one_for_tup = ($for(x in &one; separator = ", ") { $N(x) })
        let mixed_list = [ "alpha"; $for(x in &tail; separator = "; ") { $S(x) } ]
        let mixed_tup = (alpha, $for(x in &tail; separator = ", ") { $N(x) })
    })
    .unwrap();
    let wide = render_file(OCaml::new(), "edge.ml", 100, |f| f.add_code(quoted.clone()));
    assert!(
        wide.contains("let wrapped = Some { first_name = \"Alice\"; last_name = \"Smith\" }\n"),
        "{wide}"
    );
    assert!(wide.contains("let empty_for_list = []\n"), "{wide}");
    assert!(wide.contains("let empty_for_arr = [||]\n"), "{wide}");
    assert!(wide.contains("let empty_for_rec = {}\n"), "{wide}");
    assert!(wide.contains("let empty_for_tup = ()\n"), "{wide}");
    assert!(wide.contains("let one_for_tup = (solo)\n"), "{wide}");
    assert!(
        wide.contains("let mixed_list = [ \"alpha\"; \"beta\"; \"gamma\" ]\n"),
        "{wide}"
    );
    assert!(
        wide.contains("let mixed_tup = (alpha, beta, gamma)\n"),
        "{wide}"
    );

    let narrow = render_file(OCaml::new(), "edge.ml", 45, |f| f.add_code(quoted));
    assert!(
        narrow.contains(
            "let wrapped =\n  Some\n    {\n      first_name = \"Alice\";\n      last_name = \"Smith\";\n    }\n"
        ),
        "{narrow}"
    );

    let mli = sigil_quote!(OCaml {
        val lookup : label:string -> ?fallback:int -> person -> int
        val state : $T(map_ty)
    })
    .unwrap();
    let mli_narrow = render_file(OCaml::new().with_extension("mli"), "edge.mli", 45, |f| {
        f.add_code(mli)
    });
    assert!(
        mli_narrow
            .contains("val lookup :\n  label:string ->\n  ?fallback:int ->\n  person ->\n  int\n"),
        "{mli_narrow}"
    );
    assert!(
        mli_narrow.contains(
            "val state :\n  ( very_long_key_type,\n    very_long_value_type )\n  Hashtbl.t\n"
        ),
        "{mli_narrow}"
    );

    // Multiline field doc comments on both non-last and last fields force
    // multiline layout and indent continuation lines cleanly.
    let multi_doc = TypeSpec::builder("entry", TypeKind::Struct)
        .add_field(
            FieldSpec::builder("head", TypeName::primitive("string"))
                .doc("First line.\n\nSecond paragraph.")
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("tail", TypeName::primitive("int"))
                .doc("Tail line 1.\n\nTail line 2.")
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    let multi_doc_rendered = render_file(OCaml::new(), "doc.ml", 100, |f| f.add_type(multi_doc));
    assert!(
        multi_doc_rendered.contains(
            "  head : string;\n      (** First line.\n\n          Second paragraph. *)\n"
        ),
        "{multi_doc_rendered}"
    );
    assert!(
        multi_doc_rendered
            .contains("  tail : int;\n      (** Tail line 1.\n\n          Tail line 2. *)\n"),
        "{multi_doc_rendered}"
    );

    // Record and enum types with extra members.
    let rec_extra = TypeSpec::builder("ext_rec", TypeKind::Struct)
        .add_field(FieldSpec::of("id", TypeName::primitive("int")))
        .extra_member(CodeBlock::of("(* extra member *)", ()).unwrap())
        .build()
        .unwrap();
    let enum_extra = TypeSpec::builder("ext_enum", TypeKind::Enum)
        .add_variant(EnumVariantSpec::new("Only").unwrap())
        .extra_member(CodeBlock::of("(* extra variant comment *)", ()).unwrap())
        .build()
        .unwrap();
    let extra_rendered = render_file(OCaml::new(), "extra.ml", 100, |f| {
        f.add_type(rec_extra).add_type(enum_extra)
    });
    assert!(
        extra_rendered.contains("type ext_rec = {\n  id : int;\n  (* extra member *)\n}\n"),
        "{extra_rendered}"
    );
    assert!(
        extra_rendered.contains("type ext_enum = Only\n  (* extra variant comment *)\n"),
        "{extra_rendered}"
    );

    // Non-literal importable base in multi-argument `TypeName::Application`.
    let importable_app = TypeName::application(
        TypeName::importable("ResultMod", "t"),
        vec![
            TypeArgument::Single(TypeName::primitive("very_long_left_type")),
            TypeArgument::Single(TypeName::primitive("very_long_right_type")),
        ],
    );
    let imp_alias = TypeSpec::builder("imp_res", TypeKind::TypeAlias)
        .extends(importable_app)
        .build()
        .unwrap();
    let imp_rendered = render_file(OCaml::new(), "imp.ml", 40, |f| f.add_type(imp_alias));
    assert!(imp_rendered.contains("open ResultMod\n"), "{imp_rendered}");
    assert!(
        imp_rendered.contains(
            "type imp_res =\n  ( very_long_left_type,\n    very_long_right_type )\n  t\n"
        ),
        "{imp_rendered}"
    );

    // Direct field lowering with doc comment (`FieldSpec` lowered outside `TypeSpec`).
    let direct_field = FieldSpec::builder("count", TypeName::primitive("int"))
        .doc("Item count.")
        .build()
        .unwrap();
    let direct_rendered = direct_field
        .emit(&OCaml::new(), DeclarationContext::Member)
        .unwrap()
        .render_standalone(&OCaml::new(), 80)
        .unwrap();
    assert_eq!(direct_rendered, "count : int;  (** Item count. *)\n");

    // Body-less function fails closed with typed `FunctionBodyRequired`.
    let bodyless = FunSpec::builder("missing_body")
        .add_param(ParameterSpec::of("x", TypeName::primitive("int")))
        .build()
        .unwrap();
    let bodyless_err = FileSpec::builder_with("bad.ml", OCaml::new())
        .add_function(bodyless)
        .build()
        .unwrap()
        .render(80)
        .unwrap_err();
    assert!(
        matches!(
            bodyless_err,
            SigilStitchError::FileSpecValidation { ref errors, .. }
                if matches!(
                    errors.as_slice(),
                    [SigilStitchError::FunctionLowering {
                        source: FunctionLoweringError::FunctionBodyRequired { .. }
                    }]
                )
        ),
        "expected FunctionBodyRequired error, got: {bodyless_err:?}"
    );
}

#[test]
fn ocaml_review_regressions_comments_control_flow_mixed_loops_and_operators() {
    let ml = OCaml::new();

    // A1: trailing `$comment(...)` inside `let ... = a |> b $comment(...) in`
    // and `let ... = Some { a = 1 } $comment(...) in` is preserved.
    let comment_in_let = sigil_quote!(OCaml {
        let f a b =
            let x = a |> b $comment("pipe note") in
            let y = Some { a = 1 } $comment("ctor note") in
            (x, y)
    })
    .unwrap();
    let rendered_comment_in_let = comment_in_let.render_standalone(&ml, 80).unwrap();
    assert!(
        rendered_comment_in_let.contains("(* pipe note *)"),
        "{rendered_comment_in_let}"
    );
    assert!(
        rendered_comment_in_let.contains("(* ctor note *)"),
        "{rendered_comment_in_let}"
    );

    // A3 / B3: `FunSpec` body containing `if` strips empty-close newline inside
    // `LayoutBlock`, while `end_control_flow_no_newline()` inside `Nested` does
    // not swallow a subsequent explicit `add_line()`.
    let fun_with_if = FunSpec::builder("run_steps")
        .add_param(ParameterSpec::of("flag", TypeName::primitive("bool")))
        .body(
            sigil_quote!(OCaml {
                if flag {
                    step_one ()
                }
                step_two ()
            })
            .unwrap(),
        )
        .build()
        .unwrap();
    let rendered_fun_if = render_file(OCaml::new(), "steps.ml", 80, |f| {
        f.add_function(fun_with_if)
    });
    assert_eq!(
        rendered_fun_if,
        "let run_steps (flag : bool) =\n  if flag then\n    step_one ()\n  step_two ()\n"
    );

    let mut inner_if = CodeBlock::builder();
    inner_if.begin_control_flow_with_intent(BlockIntent::If, "if ready", ());
    inner_if.add_statement("step_one ()", ());
    inner_if.end_control_flow_no_newline();
    let mut outer_with_blank = CodeBlock::builder();
    outer_with_blank.add_code(inner_if.build().unwrap());
    outer_with_blank.add_line();
    outer_with_blank.add_statement("step_two ()", ());
    let rendered_outer_blank = outer_with_blank
        .build()
        .unwrap()
        .render_standalone(&ml, 80)
        .unwrap();
    assert_eq!(
        rendered_outer_blank,
        "if ready then\n  step_one ()\n\nstep_two ()\n"
    );

    // B1: `let ... = if ... { ... } else { ... }` emits `then` (never `=`),
    // both via `sigil_quote!` and via `CodeBlock::builder()`.
    let let_if = sigil_quote!(OCaml {
        let sign x = if x > 0 {
            1
        } else {
            2
        }
    })
    .unwrap();
    let rendered_let_if = let_if.render_standalone(&ml, 80).unwrap();
    assert_eq!(
        rendered_let_if,
        "let sign x = if x > 0 then\n  1\nelse\n  2\n"
    );
    assert!(!rendered_let_if.contains("if x > 0 ="), "{rendered_let_if}");

    let mut manual_let_if = CodeBlock::builder();
    manual_let_if.begin_control_flow("let sign ?(bias = 0) x = if x > bias", ());
    manual_let_if.add_statement("1", ());
    manual_let_if.next_control_flow("else", ());
    manual_let_if.add_statement("2", ());
    manual_let_if.end_control_flow();
    let rendered_manual_let_if = manual_let_if
        .build()
        .unwrap()
        .render_standalone(&ml, 80)
        .unwrap();
    assert_eq!(
        rendered_manual_let_if,
        "let sign ?(bias = 0) x = if x > bias then\n  1\nelse\n  2\n"
    );

    // B2: `match` arms emitted inside `$for` / `$if` land at `+0x` (same column
    // as `match`), while arm-body `$if` stays at `+2x`.
    let dynamic_arms = ["B", "C"];
    let flag = true;
    let match_meta = sigil_quote!(OCaml {
        match x with {
            | A ->
                $if(flag) {
                    let v = 1 in
                }
                v
            $for(v in &dynamic_arms) {
                | $N(v) -> 2
            }
            | _ -> 0
        }
    })
    .unwrap();
    let rendered_match_meta = match_meta.render_standalone(&ml, 80).unwrap();
    assert_eq!(
        rendered_match_meta,
        "match x with\n| A ->\n    let v = 1 in\n    v\n| B -> 2\n| C -> 2\n| _ -> 0\n"
    );

    // B4: mixed static + empty / non-empty `$for` collections, arrays, tuples,
    // and record updates emit zero dangling, doubled, or leading separators.
    let empty: [&str; 0] = [];
    let extra = ["beta", "gamma"];
    let base_rec = sigil_quote!(OCaml {
        let l1 = [ "alpha"; $for(x in &empty; separator = "; ") { $S(x) } ]
        let l2 = [ $for(x in &empty; separator = "; ") { $S(x) }; "omega" ]
        let l3 = [ "alpha"; $for(x in &extra; separator = "; ") { $S(x) } ]
        let a1 = [| "alpha"; $for(x in &empty; separator = "; ") { $S(x) } |]
        let t1 = (alpha, $for(x in &empty; separator = ", ") { $N(x) })
        let t2 = (alpha, $for(x in &extra; separator = ", ") { $N(x) })
        let r1 = { base with $for(x in &empty; separator = "; ") { $N(x) = 1 }; fallback = 1 }
        let r2 = { base with a = 1; $for(x in &empty; separator = "; ") { $N(x) = 1 } }
        let r3 = { base with $for(x in &extra; separator = "; ") { $N(x) = 1 }; fallback = 1 }
    })
    .unwrap();
    let rendered_mixed_wide = base_rec.render_standalone(&ml, 100).unwrap();
    assert_eq!(
        rendered_mixed_wide,
        concat!(
            "let l1 = [ \"alpha\" ]\n",
            "let l2 = [ \"omega\" ]\n",
            "let l3 = [ \"alpha\"; \"beta\"; \"gamma\" ]\n",
            "let a1 = [| \"alpha\" |]\n",
            "let t1 = (alpha)\n",
            "let t2 = (alpha, beta, gamma)\n",
            "let r1 = { base with fallback = 1 }\n",
            "let r2 = { base with a = 1 }\n",
            "let r3 = { base with beta = 1; gamma = 1; fallback = 1 }\n",
        )
    );
    let rendered_mixed_narrow = base_rec.render_standalone(&ml, 28).unwrap();
    assert!(
        !rendered_mixed_narrow.contains(";;"),
        "{rendered_mixed_narrow}"
    );
    assert!(
        !rendered_mixed_narrow.contains("base with;"),
        "{rendered_mixed_narrow}"
    );
    assert!(
        !rendered_mixed_narrow.contains("(alpha, )"),
        "{rendered_mixed_narrow}"
    );

    // B5: `::`, `->`, `@`, `@@`, `:=`, `:>` adjacent to `$` interpolations keep
    // trailing space.
    let head = "x";
    let tail = "xs";
    let ys = "ys";
    let arg = "y";
    let ret_ty = TypeName::primitive("string");
    let tight_ops = sigil_quote!(OCaml {
        let c1 = $N(head)::$N(tail)
        let c2 = 1::$N(tail)
        val f : a->$T(ret_ty.clone())
        let app = xs@$N(ys)
        let pipe_app = f@@$N(arg)
        let assign r = r:=$N(arg)
        let fn_lit = fun x ->$N(arg)
        let cast v = (v:>$T(ret_ty))
    })
    .unwrap();
    let rendered_tight_ops = tight_ops.render_standalone(&ml, 80).unwrap();
    assert_eq!(
        rendered_tight_ops,
        concat!(
            "let c1 = x :: xs\n",
            "let c2 = 1 :: xs\n",
            "val f : a -> string\n",
            "let app = xs @ ys\n",
            "let pipe_app = f @@ y\n",
            "let assign r = r := y\n",
            "let fn_lit = fun x -> y\n",
            "let cast v = (v :> string)\n",
        )
    );

    // B6: `let rec ... and ...`, `let f x = $comment(...)`, and nested
    // multiline local `let ... = ... in`.
    let let_forms = sigil_quote!(OCaml {
        let rec even n =
            if n = 0 then true else odd (n - 1)
        and odd n =
            if n = 0 then false else even (n - 1)

        let noted x = $comment("note")
            x + 1

        let nested x =
            let y =
                let a = x + 1 in
                a * 2
            in
            y + 1
    })
    .unwrap();
    let rendered_let_forms = let_forms.render_standalone(&ml, 80).unwrap();
    assert_eq!(
        rendered_let_forms,
        concat!(
            "let rec even n =\n",
            "  if n = 0 then true else odd (n - 1)\n",
            "and odd n =\n",
            "  if n = 0 then false else even (n - 1)\n",
            "\n",
            "let noted x = (* note *)\n",
            "  x + 1\n",
            "\n",
            "let nested x =\n",
            "  let y =\n",
            "    let a = x + 1 in\n",
            "    a * 2\n",
            "  in\n",
            "  y + 1\n",
        )
    );

    // B9: operator sections `( ~- )` / `( ~-. )` / `( ~+ )` and unary vs binary
    // float negation (`-.x` / `+.y` vs `a -. b +. c`).
    let float_ops = sigil_quote!(OCaml {
        let neg = (~-)
        let fneg = (~-.)
        let fpos = (~+)
        let u = if true then -.x else -.y
        let u2 = (-.x, +.y)
        let b = a -. b +. c
    })
    .unwrap();
    let rendered_float_ops = float_ops.render_standalone(&ml, 80).unwrap();
    assert_eq!(
        rendered_float_ops,
        concat!(
            "let neg = ( ~- )\n",
            "let fneg = ( ~-. )\n",
            "let fpos = ( ~+ )\n",
            "let u = if true then -.x else -.y\n",
            "let u2 = (-.x, +.y)\n",
            "let b = a -. b +. c\n",
        )
    );

    // B7: single-field documented compound record + multi-field documented
    // compound last field wrap doc comment before splitting compound `TypeName`.
    let single_doc_map = TypeSpec::builder("single_map", TypeKind::Struct)
        .add_field(
            FieldSpec::builder(
                "b",
                TypeName::map(
                    TypeName::primitive("very_long_key"),
                    TypeName::primitive("very_long_val"),
                ),
            )
            .doc("A map.")
            .build()
            .unwrap(),
        )
        .build()
        .unwrap();
    assert_eq!(
        render_file(OCaml::new(), "smap.ml", 60, |f| f
            .add_type(single_doc_map.clone())),
        "type single_map = {\n  b : (very_long_key, very_long_val) Hashtbl.t;\n      (** A map. *)\n}\n"
    );
    assert_eq!(
        render_file(OCaml::new(), "smap.ml", 80, |f| f.add_type(single_doc_map)),
        "type single_map = {\n  b : (very_long_key, very_long_val) Hashtbl.t;  (** A map. *)\n}\n"
    );

    let multi_doc_map = TypeSpec::builder("multi_map", TypeKind::Struct)
        .add_field(FieldSpec::of("a", TypeName::primitive("int")))
        .add_field(
            FieldSpec::builder(
                "b",
                TypeName::map(
                    TypeName::primitive("very_long_key"),
                    TypeName::primitive("very_long_val"),
                ),
            )
            .doc("A map.")
            .build()
            .unwrap(),
        )
        .build()
        .unwrap();
    assert_eq!(
        render_file(OCaml::new(), "mmap.ml", 60, |f| f
            .add_type(multi_doc_map.clone())),
        "type multi_map = {\n  a : int;\n  b : (very_long_key, very_long_val) Hashtbl.t;\n      (** A map. *)\n}\n"
    );
    assert_eq!(
        render_file(OCaml::new(), "mmap.ml", 35, |f| f.add_type(multi_doc_map)),
        "type multi_map = {\n  a : int;\n  b :\n    ( very_long_key,\n      very_long_val )\n    Hashtbl.t;\n      (** A map. *)\n}\n"
    );

    // B8: `multi_type_application` with `Primitive`, `Raw`, and `Qualified` bases
    // breaks both argument tuple and trailing constructor together at width 55.
    let prim_app = TypeSpec::builder("prim_alias", TypeKind::TypeAlias)
        .extends(TypeName::application(
            TypeName::primitive("very_long_type_constructor"),
            vec![
                TypeArgument::Single(TypeName::primitive("very_long_left_type")),
                TypeArgument::Single(TypeName::primitive("very_long_right_type")),
            ],
        ))
        .build()
        .unwrap();
    let qual_app = TypeSpec::builder("qual_alias", TypeKind::TypeAlias)
        .extends(TypeName::application(
            TypeName::qualified("MyMod", "very_long_type_constructor"),
            vec![
                TypeArgument::Single(TypeName::primitive("very_long_left_type")),
                TypeArgument::Single(TypeName::primitive("very_long_right_type")),
            ],
        ))
        .build()
        .unwrap();
    let prim_w55 = render_file(OCaml::new(), "p55.ml", 55, |f| f.add_type(prim_app));
    assert_eq!(
        prim_w55,
        "type prim_alias =\n  ( very_long_left_type,\n    very_long_right_type )\n  very_long_type_constructor\n"
    );
    let qual_w55 = render_file(OCaml::new(), "q55.ml", 55, |f| f.add_type(qual_app));
    assert_eq!(
        qual_w55,
        "type qual_alias =\n  ( very_long_left_type,\n    very_long_right_type )\n  MyMod.very_long_type_constructor\n"
    );

    // Mixed `$for` with interpolated static items, literal `%` (escaped `%%`),
    // inline comments, and nested/mutual local `let rec ... and ... in`.
    let head_lit = "first%";
    let mixed_with_interp_and_comment = sigil_quote!(OCaml {
        let items = [ $S(head_lit); $comment("after head") $for(x in &extra; separator = "; ") { $S(x) }; "100%" ]
        let deep x =
            let rec a n =
                let inner =
                    n + 1
                in
                b inner
            and b m =
                m * 2
            in
            a x
    })
    .unwrap();
    let rendered_deep = mixed_with_interp_and_comment
        .render_standalone(&ml, 100)
        .unwrap();
    assert_eq!(
        rendered_deep,
        concat!(
            "let items =\n",
            "  [\n",
            "    \"first%\"; (* after head *)\n",
            "    \"beta\";\n",
            "    \"gamma\";\n",
            "    \"100%\";\n",
            "  ]\n",
            "let deep x =\n",
            "  let rec a n =\n",
            "    let inner =\n",
            "      n + 1\n",
            "    in\n",
            "    b inner\n",
            "  and b m =\n",
            "    m * 2\n",
            "  in\n",
            "  a x\n",
        )
    );

    // `FunSpec` with raw multiline `Literal` body also stays outside `Choice`.
    let raw_multiline_fn = FunSpec::builder("raw_body")
        .add_param(ParameterSpec::of("x", TypeName::primitive("int")))
        .body(CodeBlock::of("let y = x + 1 in\ny * 2", ()).unwrap())
        .build()
        .unwrap();
    assert_eq!(
        render_file(OCaml::new(), "raw.ml", 80, |f| f
            .add_function(raw_multiline_fn)),
        "let raw_body (x : int) =\n  let y = x + 1 in\n  y * 2\n"
    );
}
