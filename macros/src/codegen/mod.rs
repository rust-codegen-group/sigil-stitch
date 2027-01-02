//! Infallible lowering from validated macro parse forms to generated Rust.

mod arguments;
mod context;
mod statements;

use proc_macro2::TokenStream;
use quote::quote;

use crate::ir::ParsedInput;

use context::GenerateContext;

pub(crate) fn generate(input: ParsedInput) -> TokenStream {
    let mut context = GenerateContext::new();
    let builder = context.ident("builder");
    let helper_error = context.ident("helper_error");
    let body =
        statements::generate_sequence(&input.statements, &mut context, &builder, &helper_error);

    quote! {
        {
            let mut #builder = ::sigil_stitch::code_block::CodeBlock::builder();
            let mut #helper_error = ::std::option::Option::None;
            #body
            match #helper_error {
                ::std::option::Option::Some(__sigil_error) => {
                    ::std::result::Result::Err(__sigil_error)
                }
                ::std::option::Option::None => #builder.build(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{FormattedCode, QuoteArg, Statement};
    use crate::parse::parse_input;

    #[test]
    fn lowers_large_infallible_sequences_without_recursive_tail_building() {
        let statements = (0..8_192).map(|_| Statement::BlankLine).collect();
        let generated = generate(ParsedInput { statements });

        assert_eq!(generated.to_string().matches("add_line").count(), 8_192);
    }

    #[test]
    fn lowers_large_fallible_sequences_without_recursive_tail_building() {
        let statements = (0..8_192)
            .map(|_| {
                let mut formatted = FormattedCode::new();
                formatted.push_argument(QuoteArg::TypeJoin {
                    separator: syn::parse_quote!("__fallible_stress__"),
                    iter: syn::parse_quote!(::std::iter::empty::<&str>()),
                });
                Statement::Line(formatted)
            })
            .collect();
        let generated = generate(ParsedInput { statements });

        assert_eq!(
            generated.to_string().matches("__fallible_stress__").count(),
            8_192
        );
    }

    #[test]
    fn lowers_delimiters_through_the_hidden_runtime_options() {
        let input =
            parse_input(quote! { Python { call(first, second); values = [first, second] } })
                .unwrap();
        let generated = generate(input).to_string();
        assert_eq!(generated.matches("__sigil_layout_with_options").count(), 2);
        assert_eq!(generated.matches("LayoutEdgeMode :: WithBreaks").count(), 1);
        assert_eq!(generated.matches("LayoutEdgeMode :: Coupled").count(), 1);
    }

    #[test]
    fn lowers_delimiter_layout_with_a_fallible_verbatim_splice() {
        let input = parse_input(quote! {
            Python { call($for(item in items; separator = separator) { $N(item) }) }
        })
        .unwrap();
        let generated = generate(input).to_string();
        assert!(generated.contains("nested_builder"));
        assert!(generated.contains("__sigil_layout_with_options"));
    }

    #[test]
    fn lowers_csharp_layout_plans_including_for_loop_and_forced_initializer() {
        let input = parse_input(quote! {
            CSharp {
                var a = new User { A = 1, B = 2, C = 3 };
                var b = new User { $for((k, v) in items; separator = ", ") { $N(k) = $L(v) } };
                var b_plain = new int[] { $for(item in items; separator = ", ") { $L(item) } };
                var b_mixed = new User { Id = 1, $for((k, v) in items; separator = ", ") { $N(k) = $L(v) } };
                var c = new Dictionary<string, int> { { "a", 1 }, { "b", 2 } };
                var d = new Dictionary<string, int>();
                Process([first, second]);
                public int Arrow(int x) => Compute(x);
                try {
                    Work();
                } catch (Exception ex) when (ex.Message.Length > 0) {
                    Log(ex);
                }
            }
        })
        .unwrap();
        let generated = generate(input).to_string();
        assert!(generated.contains("__sigil_attached_initializer"));
        assert!(generated.contains("LayoutForceBreak :: Forced"));
        assert!(generated.contains(">= 3"));
        assert!(generated.contains("__sigil_cascade_break_to_tail"));
        assert!(generated.contains("__sigil_attached_equals_no_inline"));
        assert!(generated.contains("__sigil_hugging_call"));
        assert!(generated.contains("__sigil_attached_arrow_rhs"));
        assert!(generated.contains("__sigil_catch_when"));
    }
}
