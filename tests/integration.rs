mod shared;

mod adapter_defaults;
mod annotation_spec_tests;
mod assert_quote_tests;
mod capability_matrix_tests;
mod closed_sum_contract_tests;
mod closed_sum_file_spec_tests;
mod closed_sum_lowering_tests;
mod closed_sum_regression_tests;
mod closed_sum_spec_tests;
mod closed_sum_validation_tests;
mod compile_fail;
mod constructor_spec_tests;
mod declaration_generic_lowering_tests;
mod error_value_tests;
mod field_capability_matrix_tests;
mod field_identifier_rules;
mod field_key_tests;
mod field_lowering_tests;
mod field_spec_tests;
mod file_spec_tests;
mod float_values;
mod fun_spec_tests;
mod function_capability_matrix_tests;
mod function_capability_tests;
mod function_lowering_tests;
mod import_spec_tests;
mod integer_literal_types;
mod parametric_callable_tests;
mod project_spec_tests;
mod property_capability_matrix_tests;
mod property_lowering_tests;
mod property_spec_tests;
mod quote_structured_types;
mod renderer_parity_tests;
mod structural_object_types;
mod template_tests;
mod type_lowering_tests;
mod type_spec_tests;
mod variant_capability_matrix_tests;
mod variant_lowering_tests;

#[path = "bash/main.rs"]
mod bash;
#[path = "c/main.rs"]
mod c;
#[path = "cpp/main.rs"]
mod cpp;
#[path = "csharp/main.rs"]
mod csharp;
#[path = "dart/main.rs"]
mod dart;
#[path = "go/main.rs"]
mod go;
#[path = "haskell/main.rs"]
mod haskell;
#[path = "java/main.rs"]
mod java;
#[path = "javascript/main.rs"]
mod javascript;
#[path = "kotlin/main.rs"]
mod kotlin;
#[path = "lua/main.rs"]
mod lua;
#[path = "macro/main.rs"]
mod macro_tests;
#[path = "ocaml/main.rs"]
mod ocaml;
#[path = "php/main.rs"]
mod php;
#[path = "python/main.rs"]
mod python;
#[path = "ruby/main.rs"]
mod ruby;
#[path = "rust/main.rs"]
mod rust;
#[path = "scala/main.rs"]
mod scala;
#[path = "swift/main.rs"]
mod swift;
#[path = "typescript/main.rs"]
mod typescript;
#[path = "zsh/main.rs"]
mod zsh;
