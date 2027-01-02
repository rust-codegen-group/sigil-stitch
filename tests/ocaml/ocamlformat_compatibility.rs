use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::Once;

use sigil_stitch::lang::ocaml::OCaml;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::closed_sum_case_spec::ClosedSumCaseSpec;
use sigil_stitch::spec::closed_sum_spec::ClosedSumSpec;
use sigil_stitch::spec::enum_variant_spec::EnumVariantSpec;
use sigil_stitch::spec::where_spec::{
    CallableParam, CallableParamPresence, GenericParamSpec, TypeArgument,
};

const WIDTHS: [usize; 4] = [45, 60, 80, 100];

#[derive(Clone, Copy)]
enum OcamlFileKind {
    Impl,
    Intf,
}

impl OcamlFileKind {
    const fn flag(self) -> &'static str {
        match self {
            Self::Impl => "--impl",
            Self::Intf => "--intf",
        }
    }
}

fn ocamlformat_bin_path() -> PathBuf {
    if let Ok(path) = std::env::var("SIGIL_OCAMLFORMAT_BIN")
        && !path.is_empty()
    {
        return PathBuf::from(path);
    }
    let cache_root = std::env::var("XDG_CACHE_HOME")
        .ok()
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var("HOME").expect("HOME or SIGIL_OCAMLFORMAT_BIN must be set"))
                .join(".cache")
        });
    cache_root
        .join("sigil-stitch")
        .join("ocamlformat-0.30.0")
        .join("ocamlformat")
}

fn run_ocamlformat(source: &str, width: usize, kind: OcamlFileKind) -> Output {
    static CHECK_VERSION: Once = Once::new();
    let bin = ocamlformat_bin_path();
    assert!(
        bin.is_file(),
        "ocamlformat 0.30.0 binary not found at {}; run scripts/check-ocamlformat-ocaml.sh",
        bin.display()
    );
    CHECK_VERSION.call_once(|| {
        let output = Command::new(&bin)
            .arg("--version")
            .output()
            .expect("run ocamlformat --version");
        assert!(
            output.status.success(),
            "ocamlformat --version failed: {output:?}"
        );
        let version = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            version.trim(),
            "0.30.0",
            "unexpected ocamlformat oracle version; run scripts/check-ocamlformat-ocaml.sh"
        );
    });

    let mut child = Command::new(&bin)
        .args([
            "--enable-outside-detected-project",
            "--disable-conf-files",
            "--profile=default",
            &format!("--margin={width}"),
            kind.flag(),
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn ocamlformat 0.30.0");
    child
        .stdin
        .take()
        .expect("ocamlformat stdin pipe")
        .write_all(source.as_bytes())
        .expect("write OCaml source to ocamlformat stdin");
    child.wait_with_output().expect("wait for ocamlformat")
}

fn assert_ocamlformat_fixed_point(source: &str, filename: &str, width: usize, kind: OcamlFileKind) {
    let output = run_ocamlformat(source, width, kind);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let formatted = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stderr.is_empty(),
        "ocamlformat ({}) failed on {filename} at width {width} (status={:?}):\nstderr:\n{stderr}\ninput:\n{source}",
        kind.flag(),
        output.status
    );
    assert_eq!(
        formatted,
        source,
        "ocamlformat ({}) changed {filename} at width {width}:\n--- expected (generated) ---\n{source}\n--- ocamlformat output ---\n{formatted}",
        kind.flag()
    );
}

fn assert_fixed_point_all_widths(
    widths: &[usize],
    kind: OcamlFileKind,
    build_file: impl Fn() -> FileSpec,
) {
    let file = build_file();
    for &width in widths {
        let rendered = file.render(width).unwrap();
        assert_ocamlformat_fixed_point(&rendered, file.filename(), width, kind);
    }
}

#[test]
#[ignore = "requires ocamlformat 0.30.0; run scripts/check-ocamlformat-ocaml.sh"]
fn imports_only_and_open_declarations_are_ocamlformat_fixed_points() {
    assert_fixed_point_all_widths(&WIDTHS, OcamlFileKind::Impl, || {
        FileSpec::builder_with("imports.ml", OCaml::new())
            .add_import(ImportSpec::named("List", "map"))
            .add_import(ImportSpec::named("Hashtbl", "t"))
            .add_import(ImportSpec::named("Printf", "sprintf"))
            .add_import(ImportSpec::named("List", "filter"))
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires ocamlformat 0.30.0; run scripts/check-ocamlformat-ocaml.sh"]
fn records_aliases_type_params_and_type_names_are_ocamlformat_fixed_points() {
    assert_fixed_point_all_widths(&WIDTHS, OcamlFileKind::Impl, || {
        let person = TypeSpec::builder("person", TypeKind::Struct)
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
            .add_field(
                FieldSpec::builder("email", TypeName::optional(TypeName::primitive("string")))
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let box_type = TypeSpec::builder("pair_box", TypeKind::Class)
            .doc("Generic box carrying two values.")
            .add_generic_param(GenericParamSpec::single("a").unwrap())
            .add_generic_param(GenericParamSpec::single("b").unwrap())
            .add_field(FieldSpec::of("fst", TypeName::primitive("'a")))
            .add_field(FieldSpec::of("snd", TypeName::primitive("'b")))
            .build()
            .unwrap();

        let complex_state = TypeSpec::builder("service_state", TypeKind::Struct)
            .doc("Service runtime state.")
            .add_field(FieldSpec::of(
                "cache",
                TypeName::map(
                    TypeName::primitive("string"),
                    TypeName::readonly_array(TypeName::primitive("int")),
                ),
            ))
            .add_field(FieldSpec::of(
                "very_long_cache_field",
                TypeName::map(
                    TypeName::primitive("very_long_key_type"),
                    TypeName::primitive("very_long_value_type"),
                ),
            ))
            .add_field(FieldSpec::of(
                "callback",
                TypeName::callable(
                    vec![
                        CallableParam::Single {
                            name: None,
                            type_name: TypeName::primitive("very_long_arg_a"),
                            presence: CallableParamPresence::Required,
                        },
                        CallableParam::Single {
                            name: None,
                            type_name: TypeName::primitive("very_long_arg_b"),
                            presence: CallableParamPresence::Required,
                        },
                    ],
                    vec![],
                ),
            ))
            .add_field(FieldSpec::of(
                "unit_opt",
                TypeName::optional(TypeName::tuple(vec![])),
            ))
            .add_field(FieldSpec::of(
                "flags",
                TypeName::array(TypeName::primitive("bool")),
            ))
            .add_field(FieldSpec::of(
                "counter",
                TypeName::reference_mut(TypeName::tuple(vec![
                    TypeName::primitive("int"),
                    TypeName::primitive("string"),
                ])),
            ))
            .build()
            .unwrap();

        let nested_tuple_alias = TypeSpec::builder("nested_tuple", TypeKind::TypeAlias)
            .doc("Nested tuple and callable alias.")
            .extends(TypeName::tuple(vec![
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
            ]))
            .build()
            .unwrap();

        let result_alias = TypeSpec::builder("parsed_result", TypeKind::TypeAlias)
            .doc("Unparenthesized multi-arg result.")
            .extends(TypeName::application(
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
            ))
            .build()
            .unwrap();

        let long_alias = TypeSpec::builder("very_long_alias_name", TypeKind::TypeAlias)
            .doc("Alias wrapping across widths.")
            .extends(TypeName::map(
                TypeName::primitive("very_long_key_type"),
                TypeName::primitive("very_long_value_type"),
            ))
            .build()
            .unwrap();

        let doc_last_field = TypeSpec::builder("annotated_box", TypeKind::Struct)
            .doc("Record with documented last field.")
            .add_field(FieldSpec::of("id", TypeName::primitive("int")))
            .add_field(
                FieldSpec::builder("label", TypeName::primitive("string"))
                    .doc("Display label for the box.")
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        FileSpec::builder_with("types.ml", OCaml::new())
            .add_type(person)
            .add_type(box_type)
            .add_type(complex_state)
            .add_type(nested_tuple_alias)
            .add_type(result_alias)
            .add_type(long_alias)
            .add_type(doc_last_field)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires ocamlformat 0.30.0; run scripts/check-ocamlformat-ocaml.sh"]
fn variants_and_closed_sums_are_ocamlformat_fixed_points() {
    assert_fixed_point_all_widths(&WIDTHS, OcamlFileKind::Impl, || {
        let color = TypeSpec::builder("color", TypeKind::Enum)
            .doc("Primary color choices.")
            .add_variant(
                EnumVariantSpec::builder("Red")
                    .doc("Red channel.")
                    .build()
                    .unwrap(),
            )
            .add_variant(
                EnumVariantSpec::builder("Green")
                    .doc("Green channel.")
                    .build()
                    .unwrap(),
            )
            .add_variant(
                EnumVariantSpec::builder("Blue")
                    .doc("Blue channel.")
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let shape = TypeSpec::builder("shape", TypeKind::Enum)
            .doc("Geometric shape variants.")
            .add_variant(
                EnumVariantSpec::builder("Circle")
                    .positional_payload(TypeName::primitive("float"))
                    .build()
                    .unwrap(),
            )
            .add_variant(
                EnumVariantSpec::builder("Rectangle")
                    .positional_payload(TypeName::primitive("float"))
                    .positional_payload(TypeName::primitive("float"))
                    .build()
                    .unwrap(),
            )
            .add_variant(
                EnumVariantSpec::builder("Tupled")
                    .positional_payload(TypeName::tuple(vec![
                        TypeName::primitive("int"),
                        TypeName::primitive("string"),
                    ]))
                    .build()
                    .unwrap(),
            )
            .add_variant(
                EnumVariantSpec::builder("Callback")
                    .positional_payload(TypeName::callable(
                        vec![CallableParam::Single {
                            name: None,
                            type_name: TypeName::primitive("int"),
                            presence: CallableParamPresence::Required,
                        }],
                        vec![TypeName::primitive("string")],
                    ))
                    .positional_payload(TypeName::primitive("bool"))
                    .build()
                    .unwrap(),
            )
            .add_variant(
                EnumVariantSpec::builder("Event")
                    .record_payload_field(FieldSpec::of(
                        "target_element_id",
                        TypeName::primitive("string"),
                    ))
                    .record_payload_field(FieldSpec::of("client_x", TypeName::primitive("int")))
                    .record_payload_field(FieldSpec::of("client_y", TypeName::primitive("int")))
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let empty = ClosedSumSpec::builder("empty_sum")
            .doc("Uninhabited closed sum.")
            .build()
            .unwrap();

        let outcome = ClosedSumSpec::builder("outcome")
            .doc("Parametric closed sum.")
            .add_generic_param(GenericParamSpec::single("a").unwrap())
            .add_generic_param(GenericParamSpec::single("e").unwrap())
            .add_case(
                ClosedSumCaseSpec::builder("Pending")
                    .doc("Not yet settled.")
                    .build()
                    .unwrap(),
            )
            .add_case(
                ClosedSumCaseSpec::builder("Resolved")
                    .positional_payload(TypeName::primitive("'a"))
                    .positional_payload(TypeName::optional(TypeName::primitive("string")))
                    .build()
                    .unwrap(),
            )
            .add_case(
                ClosedSumCaseSpec::builder("Failed")
                    .record_field(FieldSpec::of("code", TypeName::primitive("int")))
                    .record_field(FieldSpec::of("reason", TypeName::primitive("'e")))
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();

        let long_positional = ClosedSumSpec::builder("motion")
            .doc("Multi-slot positional payload.")
            .add_case(
                ClosedSumCaseSpec::builder("Moved")
                    .positional_payload(TypeName::primitive("very_long_x_coord"))
                    .positional_payload(TypeName::primitive("very_long_y_coord"))
                    .positional_payload(TypeName::primitive("very_long_label"))
                    .build()
                    .unwrap(),
            )
            .add_case(ClosedSumCaseSpec::unit("Idle").unwrap())
            .build()
            .unwrap();

        FileSpec::builder_with("variants.ml", OCaml::new())
            .add_type(color)
            .add_type(shape)
            .add_closed_sum(empty)
            .add_closed_sum(outcome)
            .add_closed_sum(long_positional)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires ocamlformat 0.30.0; run scripts/check-ocamlformat-ocaml.sh"]
fn functions_modules_and_doc_comments_are_ocamlformat_fixed_points() {
    assert_fixed_point_all_widths(&WIDTHS, OcamlFileKind::Impl, || {
        let short_add = FunSpec::builder("add_numbers")
            .doc(
                "Add two integers.\n\n@param first the left addend\n@param second the right addend",
            )
            .add_param(ParameterSpec::of("first", TypeName::primitive("int")))
            .add_param(ParameterSpec::of("second", TypeName::primitive("int")))
            .returns(vec![TypeName::primitive("int")])
            .body(CodeBlock::of("first + second", ()).unwrap())
            .build()
            .unwrap();

        let untyped_combine = FunSpec::builder("combine")
            .doc("Untyped curried function.")
            .add_param(ParameterSpec::of("alpha_param", TypeName::primitive("")))
            .add_param(ParameterSpec::of("beta_param", TypeName::primitive("")))
            .add_param(ParameterSpec::of("gamma_param", TypeName::primitive("")))
            .body(CodeBlock::of("alpha_param + beta_param + gamma_param", ()).unwrap())
            .build()
            .unwrap();

        let long_sig = FunSpec::builder("make_response")
            .doc("Wraps parameters and return type.")
            .add_param(ParameterSpec::of("status", TypeName::primitive("int")))
            .add_param(ParameterSpec::of("body", TypeName::primitive("string")))
            .returns(vec![TypeName::application(
                TypeName::primitive("result"),
                vec![
                    TypeArgument::Single(TypeName::primitive("very_long_value_type")),
                    TypeArgument::Single(TypeName::primitive("very_long_error_type")),
                ],
            )])
            .body(
                sigil_quote!(OCaml {
                    let msg = body in
                    if status = 200 then Ok msg else Error msg
                })
                .unwrap(),
            )
            .build()
            .unwrap();

        let suffixed = FunSpec::builder("work")
            .doc("Preserves comment suffix.")
            .add_param(ParameterSpec::of("value", TypeName::primitive("int")))
            .returns(vec![TypeName::primitive("int")])
            .suffix("(* tail *)")
            .body(CodeBlock::of("value + 1", ()).unwrap())
            .build()
            .unwrap();

        let zero_param = FunSpec::builder("default_limit")
            .doc("Zero-parameter value binding.")
            .returns(vec![TypeName::primitive("int")])
            .body(CodeBlock::of("42", ()).unwrap())
            .build()
            .unwrap();

        let mod_body = sigil_quote!(OCaml {
            let capitalize s = String.capitalize_ascii s
        })
        .unwrap();
        let module_block = OCaml::module_block("StringUtils", mod_body).unwrap();

        let sig_body = sigil_quote!(OCaml {
            val capitalize : string -> string
        })
        .unwrap();
        let sig_block = OCaml::module_sig_block("STRING_UTILS", sig_body).unwrap();

        FileSpec::builder_with("functions.ml", OCaml::new())
            .add_function(short_add)
            .add_function(untyped_combine)
            .add_function(long_sig)
            .add_function(suffixed)
            .add_function(zero_param)
            .add_code(module_block)
            .add_code(sig_block)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires ocamlformat 0.30.0; run scripts/check-ocamlformat-ocaml.sh"]
fn mli_interface_file_is_an_ocamlformat_fixed_point() {
    assert_fixed_point_all_widths(&WIDTHS, OcamlFileKind::Intf, || {
        let person = TypeSpec::builder("person", TypeKind::Struct)
            .doc("Public person record.")
            .add_field(FieldSpec::of("name", TypeName::primitive("string")))
            .add_field(FieldSpec::of("age", TypeName::primitive("int")))
            .build()
            .unwrap();

        let vals = sigil_quote!(OCaml {
            val greet : person -> string
            val age : person -> int
        })
        .unwrap();

        let lookup = sigil_quote!(OCaml {
            val lookup : label:string -> ?fallback:int -> person -> int
        })
        .unwrap();

        let state_ty = TypeName::map(
            TypeName::primitive("very_long_key_type"),
            TypeName::primitive("very_long_value_type"),
        );
        let state_sig = sigil_quote!(OCaml {
            val state : $T(state_ty)
        })
        .unwrap();

        let mut lookup_doc = CodeBlock::builder();
        lookup_doc.add_code(lookup);
        lookup_doc.add_statement("(** Lookup by label. *)", ());

        let mut state_doc = CodeBlock::builder();
        state_doc.add_code(state_sig);
        state_doc.add_statement("(** Backing cache. *)", ());

        FileSpec::builder_with("person.mli", OCaml::new().with_extension("mli"))
            .add_import(ImportSpec::named("List", "t"))
            .add_type(person)
            .add_code(vals)
            .add_code(lookup_doc.build().unwrap())
            .add_code(state_doc.build().unwrap())
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires ocamlformat 0.30.0; run scripts/check-ocamlformat-ocaml.sh"]
fn quoted_ocaml_collections_control_flow_operators_and_comments_are_ocamlformat_fixed_points() {
    assert_fixed_point_all_widths(&WIDTHS, OcamlFileKind::Impl, || {
        let items = ["alpha_item", "beta_item", "gamma_item", "delta_item"];
        let fields = [("first_name", "Alice"), ("last_name", "Smith")];
        let coords = ["first_val", "second_val", "third_val", "fourth_val"];
        let label = "opt";
        let val_name = "user";

        let collections = sigil_quote!(OCaml {
            let empty_list = []
            let empty_arr = [||]
            let nums = [1; 2; 3]
            let arr = [|1; 2; 3|]
            let punned = { name; age }

            let build_collections () =
                let long_list = [$for(it in &items; separator = "; ") { $S(it) }] in
                let long_arr = [|$for(it in &items; separator = "; ") { $S(it) }|] in
                let person = { $for((k, v) in &fields; separator = "; ") { $N(k) = $S(v) } } in
                let updated = { original_user with first_name = $S("Bob"); last_name = $S("Jones") } in
                let tup = ($for(c in &coords; separator = ", ") { $N(c) }) in
                let wrapped = Some { first_name = $S("Alice"); last_name = $S("Smith") } in
                (long_list, long_arr, person, updated, tup, wrapped)
        })
        .unwrap();

        let pipes_and_let_in = sigil_quote!(OCaml {
            let run input =
                let filtered = input
                    |> List.map transform_item
                    |> List.filter is_valid
                    |> List.length
                in
                filtered

            let build_record () =
                let p = { first_name = $S("Alice"); last_name = $S("Smith") } in
                p
        })
        .unwrap();

        let control_flow = sigil_quote!(OCaml {
            let handle opt =
                match opt with {
                    | Some value ->
                        let label = string_of_int value in
                        $S("some:") ^ label
                    | None ->
                        let fallback = $S("none") in
                        fallback
                }

            let safe f x =
                try f x with {
                    | Not_found ->
                        let msg = $S("missing") in
                        Error msg
                    | Failure reason ->
                        let msg = $S("failed: ") ^ reason in
                        Error msg
                }

            let classify n =
                if n < 0 {
                    let neg = -n in
                    Printf.sprintf $S("neg:%d") neg
                } else if n = 0 {
                    let zero = $S("zero") in
                    zero
                } else {
                    let pos = n in
                    Printf.sprintf $S("pos:%d") pos
                }

            let loops r =
                for i = 0 to 9 {
                    print_int i
                }

            let drain r =
                while !r > 0 {
                    r := !r - 1
                }
        })
        .unwrap();

        let operators_and_attrs = sigil_quote!(OCaml {
            $attr("warning \"-32\"")
        })
        .unwrap();

        let operator_exprs = sigil_quote!(OCaml {
            let mul = ( * )
            let add = ( + )
            let fadd = ( +. )
            let pipe = ( |> )
            let cons_xs = head :: tail
            let floats = 1.0 +. 2.0 -. 3.0
            let joined = xs @ ys
            let applied = f @@ x
            let coerced = (v :> super)
            let method_res = obj #method_name arg
            let indexed s = s.[0]
            let unary_kw cond = if cond then -1 else -2
            let with_comment = 42 $comment("inline note")
            let attr_expr x = x [@inline]

            let run_labeled () =
                let labeled ?(x = 1) ~y:z ?$N(label):$N(val_name) w = x + z + w in
                let call_labeled = labeled ~y:10 ?opt:(Some 2) 20 in
                call_labeled
        })
        .unwrap();

        let module_quote = sigil_quote!(OCaml {
            module Helpers {
                type entry = { id : int; title : string }

                let id_of (e : entry) : int = e.id
            }
        })
        .unwrap();

        FileSpec::builder_with("quoted.ml", OCaml::new())
            .add_code(operators_and_attrs)
            .add_code(collections)
            .add_code(pipes_and_let_in)
            .add_code(control_flow)
            .add_code(operator_exprs)
            .add_code(module_quote)
            .build()
            .unwrap()
    });
}

#[test]
#[ignore = "requires ocamlformat 0.30.0; run scripts/check-ocamlformat-ocaml.sh"]
fn ocamlformat_oracle_fails_closed_on_unformatted_or_invalid_ocaml() {
    let unformatted = "type person = {name:string;age:int;}\n";
    let unformatted_out = run_ocamlformat(unformatted, 80, OcamlFileKind::Impl);
    assert!(
        unformatted_out.status.success(),
        "valid unformatted OCaml should format cleanly"
    );
    assert_ne!(
        String::from_utf8_lossy(&unformatted_out.stdout),
        unformatted,
        "unformatted OCaml must not pass the fixed-point check"
    );

    let malformed = "type person = { name : ; }\n";
    let malformed_out = run_ocamlformat(malformed, 80, OcamlFileKind::Impl);
    assert!(
        !malformed_out.status.success(),
        "syntactically malformed OCaml must fail ocamlformat"
    );
}

#[test]
#[ignore = "requires ocamlformat 0.30.0; run scripts/check-ocamlformat-ocaml.sh"]
fn review_edge_cases_are_ocamlformat_fixed_points() {
    // B3: `FunSpec` bodies containing `if`/`else`, `match`, and `let () = if ... in`
    // keep imperative indentation and strip empty-close newlines cleanly.
    assert_fixed_point_all_widths(&WIDTHS, OcamlFileKind::Impl, || {
        let runner = FunSpec::builder("run_steps")
            .add_param(ParameterSpec::of("flag", TypeName::primitive("bool")))
            .body(
                sigil_quote!(OCaml {
                    let () =
                        if flag {
                            let x = 1 in
                            step_one x
                        }
                    in
                    step_two ()
                })
                .unwrap(),
            )
            .build()
            .unwrap();
        let brancher = FunSpec::builder("run_if_else")
            .add_param(ParameterSpec::of("flag", TypeName::primitive("bool")))
            .body(
                sigil_quote!(OCaml {
                    if flag {
                        let x = compute_value () in
                        record_step x
                    } else {
                        let y = fallback_value () in
                        record_step y
                    }
                })
                .unwrap(),
            )
            .build()
            .unwrap();
        let matcher = FunSpec::builder("run_match")
            .add_param(ParameterSpec::of(
                "x",
                TypeName::optional(TypeName::primitive("int")),
            ))
            .body(
                sigil_quote!(OCaml {
                    match x with {
                        | Some v ->
                            let y = v + 1 in
                            y
                        | None -> 0
                    }
                })
                .unwrap(),
            )
            .build()
            .unwrap();
        FileSpec::builder_with("fun_if.ml", OCaml::new())
            .add_function(runner)
            .add_function(brancher)
            .add_function(matcher)
            .build()
            .unwrap()
    });

    // B2: `match` with `$for`-generated arms at `+0x` and arm-body `$if` at `+2x`.
    assert_fixed_point_all_widths(&WIDTHS, OcamlFileKind::Impl, || {
        let arms = ["B", "C"];
        let include_local = true;
        let body = sigil_quote!(OCaml {
            let classify x =
                match x with {
                    | A ->
                        $if(include_local) {
                            let v = 1 in
                        }
                        v
                    $for(v in &arms) {
                        | $N(v) -> 2
                    }
                    | _ -> 0
                }
        })
        .unwrap();
        FileSpec::builder_with("match_meta.ml", OCaml::new())
            .add_code(body)
            .build()
            .unwrap()
    });

    // B4: mixed static + empty and non-empty `$for` collections, arrays, tuples,
    // and record updates.
    assert_fixed_point_all_widths(&WIDTHS, OcamlFileKind::Impl, || {
        let empty: [&str; 0] = [];
        let extra = ["beta", "gamma"];
        let body = sigil_quote!(OCaml {
            let build_mixed base alpha beta gamma =
                let l1 = [ "alpha"; $for(x in &empty; separator = "; ") { $S(x) } ] in
                let l2 = [ $for(x in &empty; separator = "; ") { $S(x) }; "omega" ] in
                let l3 = [ "alpha"; $for(x in &extra; separator = "; ") { $S(x) } ] in
                let a1 = [| "alpha"; $for(x in &empty; separator = "; ") { $S(x) } |] in
                let t2 = (alpha, $for(x in &extra; separator = ", ") { $N(x) }) in
                let r1 = { base with $for(x in &empty; separator = "; ") { $N(x) = 1 }; fallback = 1 } in
                let r2 = { base with a = 1; $for(x in &empty; separator = "; ") { $N(x) = 1 } } in
                let r3 = { base with $for(x in &extra; separator = "; ") { $N(x) = 1 }; fallback = 1 } in
                (l1, l2, l3, a1, t2, r1, r2, r3)
        })
        .unwrap();
        FileSpec::builder_with("mixed_loops.ml", OCaml::new())
            .add_code(body)
            .build()
            .unwrap()
    });

    // B6: `let rec ... and ...` and nested multiline local `let ... = ... in`.
    assert_fixed_point_all_widths(&WIDTHS, OcamlFileKind::Impl, || {
        let body = sigil_quote!(OCaml {
            let rec even n =
                let next = n - 1 in
                if n = 0 then true else odd next

            and odd n =
                let next = n - 1 in
                if n = 0 then false else even next

            let nested x =
                let y =
                    let a = x + 1 in
                    a * 2
                in
                y + 1
        })
        .unwrap();
        FileSpec::builder_with("let_forms.ml", OCaml::new())
            .add_code(body)
            .build()
            .unwrap()
    });

    // B7: record with documented compound last field (single-field at all 5
    // widths; multi-field at 35/45/60/100 where `(** A map. *)` moves to its
    // own indented line before `Hashtbl.t` wraps).
    assert_fixed_point_all_widths(&[35, 45, 60, 80, 100], OcamlFileKind::Impl, || {
        let single_doc = TypeSpec::builder("single_map", TypeKind::Struct)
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
        FileSpec::builder_with("single_doc_map.ml", OCaml::new())
            .add_type(single_doc)
            .build()
            .unwrap()
    });
    assert_fixed_point_all_widths(&[35, 45, 60, 100], OcamlFileKind::Impl, || {
        let multi_doc = TypeSpec::builder("multi_map", TypeKind::Struct)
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
        FileSpec::builder_with("multi_doc_map.ml", OCaml::new())
            .add_type(multi_doc)
            .build()
            .unwrap()
    });

    // B8: `multi_type_application` at width 55 (plus standard widths) with
    // `Primitive` and qualified `Importable` constructors breaking both args
    // and constructor together.
    assert_fixed_point_all_widths(&[45, 55, 60, 80, 100], OcamlFileKind::Impl, || {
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
        FileSpec::builder_with("multi_app_prim_w55.ml", OCaml::new())
            .add_type(prim_app)
            .build()
            .unwrap()
    });
    assert_fixed_point_all_widths(&[45, 55, 60, 80, 100], OcamlFileKind::Impl, || {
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
        FileSpec::builder_with("multi_app_qual_w55.ml", OCaml::new())
            .add_type(qual_app)
            .build()
            .unwrap()
    });

    // B9: operator sections `( ~- )` / `( ~-. )` / `( ~+ )` and unary float
    // negation `-.x` / `+.y`.
    assert_fixed_point_all_widths(&WIDTHS, OcamlFileKind::Impl, || {
        let body = sigil_quote!(OCaml {
            let neg = (~-)
            let fneg = (~-.)
            let fpos = (~+)
            let u = if true then -.x else -.y
            let u2 = (-.x, +.y)
            let b = a -. b +. c
        })
        .unwrap();
        FileSpec::builder_with("unary_float_ops.ml", OCaml::new())
            .add_code(body)
            .build()
            .unwrap()
    });
}
