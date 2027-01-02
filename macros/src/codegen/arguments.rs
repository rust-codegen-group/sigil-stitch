use proc_macro2::{Ident, Literal, Span, TokenStream};
use quote::{quote, quote_spanned};
use syn::spanned::Spanned;

use crate::guard_plan::argument_is_fallible;
use crate::ir::{
    CSharpInitializerBreakPolicy, DelimitedLayout, FormattedCode, LayoutEdgesPlan,
    LayoutForceBreak, LayoutPlan, LoopSeparator, LoopTrailingCommaCap, QuoteArg, SeparatorIntent,
    SingleItemTrailingComma, SingletonCommaPolicy, Statement, StringValue, TrailingCommaPolicy,
};

use super::context::GenerateContext;
use super::statements::generate_sequence;

pub(super) fn generate_call<F>(
    formatted: &FormattedCode,
    context: &mut GenerateContext,
    helper_error: &Ident,
    emit: F,
) -> TokenStream
where
    F: FnOnce(TokenStream) -> TokenStream,
{
    if !formatted.args().iter().any(argument_is_fallible) {
        let tuple = inline_tuple(formatted.args(), context);
        return emit(tuple);
    }

    let prepared: Vec<Ident> = formatted
        .args()
        .iter()
        .map(|_| context.ident("arg"))
        .collect();
    let tuple = tuple_from_idents(&prepared);
    let call = emit(tuple);
    let mut lowered = call;

    for (arg, ident) in formatted.args().iter().zip(prepared.iter()).rev() {
        let value = generate_arg(arg, context);
        if argument_is_fallible(arg) {
            let captured = context.ident("captured_error");
            lowered = quote! {
                match #value {
                    ::std::result::Result::Ok(#ident) => {
                        #lowered
                    }
                    ::std::result::Result::Err(#captured) => {
                        #helper_error = ::std::option::Option::Some(#captured);
                    }
                }
            };
        } else {
            lowered = quote! {
                match #value {
                    #ident => {
                        #lowered
                    }
                }
            };
        }
    }

    lowered
}

fn inline_tuple(args: &[QuoteArg], context: &mut GenerateContext) -> TokenStream {
    if args.is_empty() {
        quote! { () }
    } else {
        let values = args.iter().map(|arg| generate_arg(arg, context));
        quote! { (#(#values,)*) }
    }
}

fn tuple_from_idents(idents: &[Ident]) -> TokenStream {
    if idents.is_empty() {
        quote! { () }
    } else {
        quote! { (#(#idents,)*) }
    }
}

fn generate_arg(arg: &QuoteArg, context: &mut GenerateContext) -> TokenStream {
    match arg {
        QuoteArg::Type(expr) => quote! { #expr },
        QuoteArg::Code(expr) => quote! { (#expr).__sigil_trim_trailing_newline() },
        QuoteArg::Name(expr) => {
            // Move diagnostics without changing generated-token name resolution.
            let span = Span::call_site().located_at(expr.span());
            quote_spanned! {span=> ::sigil_stitch::code_block::NameArg((#expr).to_string()) }
        }
        QuoteArg::StringLit(expr) => {
            let span = Span::call_site().located_at(expr.span());
            quote_spanned! {span=> ::sigil_stitch::code_block::StringLitArg((#expr).to_string()) }
        }
        QuoteArg::VerbatimStr(value) => {
            let rendered = render_owned_string(value);
            quote! { ::sigil_stitch::code_block::VerbatimStrArg(#rendered) }
        }
        QuoteArg::Literal(value) => render_string(value, StringMode::Literal),
        QuoteArg::Comment(value) => {
            let rendered = render_owned_string(value);
            quote! { ::sigil_stitch::code_block::CommentArg(#rendered) }
        }
        QuoteArg::LineSuffixComment {
            value,
            leading_ws,
            width_mode,
            break_policy,
            alignable,
        } => {
            let rendered = render_owned_string(value);
            let width_mode = width_mode.runtime_value();
            let break_policy = break_policy.runtime_value();
            if *alignable {
                quote! {
                    ::sigil_stitch::code_block::CodeBlock::__sigil_aligned_line_suffix(
                        #rendered,
                        #width_mode,
                        #break_policy,
                    )
                }
            } else {
                let leading_ws = Literal::string(leading_ws);
                quote! {
                    ::sigil_stitch::code_block::CodeBlock::__sigil_line_suffix(
                        #leading_ws,
                        #rendered,
                        #width_mode,
                        #break_policy,
                    )
                }
            }
        }
        QuoteArg::TabColumn { kind } => {
            let kind = kind.runtime_value();
            quote! {
                ::sigil_stitch::code_block::CodeBlock::__sigil_tab_column(#kind)
            }
        }
        QuoteArg::TypeScriptTypeAliasRhs(expr) => {
            let span = Span::call_site().located_at(expr.span());
            quote_spanned! {span=>
                ::sigil_stitch::lang::typescript::__sigil_type_alias_rhs(#expr)
            }
        }
        QuoteArg::DartMixedParams {
            positional,
            optional,
            open,
            close,
        } => {
            let pos_block = if positional.args().iter().any(is_inline_soft_break_splice) {
                generate_delimited_mixed_result(positional, context)
            } else {
                generate_formatted_result(positional, context)
            };
            let opt_block = if optional.args().iter().any(is_inline_soft_break_splice) {
                generate_delimited_mixed_result(optional, context)
            } else {
                generate_formatted_result(optional, context)
            };
            let pos_ident = context.ident("dart_pos_params");
            let opt_ident = context.ident("dart_opt_params");
            let err_ident = context.ident("dart_params_err");
            let open = Literal::string(open);
            let close = Literal::string(close);
            quote! {
                match #pos_block {
                    ::std::result::Result::Ok(#pos_ident) => match #opt_block {
                        ::std::result::Result::Ok(#opt_ident) => ::std::result::Result::Ok(
                            ::sigil_stitch::lang::dart::__sigil_mixed_params(
                                #pos_ident,
                                #opt_ident,
                                #open,
                                #close,
                            ),
                        ),
                        ::std::result::Result::Err(#err_ident) => {
                            ::std::result::Result::Err(#err_ident)
                        }
                    },
                    ::std::result::Result::Err(#err_ident) => {
                        ::std::result::Result::Err(#err_ident)
                    }
                }
            }
        }
        QuoteArg::PhpFunctionTail {
            params,
            tail,
            force_break,
            trailing_comma,
            body_shape,
        } => {
            if let Some(block) =
                generate_php_function_tail_loop(params, tail, *force_break, *body_shape, context)
            {
                return block;
            }
            let params_block = if params.args().iter().any(is_inline_soft_break_splice) {
                generate_delimited_mixed_result(params, context)
            } else {
                generate_formatted_result(params, context)
            };
            let tail_block = generate_formatted_result(tail, context);
            let params_ident = context.ident("php_params");
            let tail_ident = context.ident("php_tail");
            let err_ident = context.ident("php_fn_err");
            let effective_comma = if has_unclassified_or_forbidden_splice(params) {
                TrailingCommaPolicy::Never
            } else {
                *trailing_comma
            };
            let force_break = force_break.runtime_value();
            let trailing_comma = effective_comma.runtime_value();
            let body_shape = body_shape.runtime_value();
            quote! {
                match #params_block {
                    ::std::result::Result::Ok(#params_ident) => match #tail_block {
                        ::std::result::Result::Ok(#tail_ident) => ::std::result::Result::Ok(
                            ::sigil_stitch::lang::php::__sigil_function_tail(
                                #params_ident,
                                #tail_ident,
                                #force_break,
                                #trailing_comma,
                                #body_shape,
                            ),
                        ),
                        ::std::result::Result::Err(#err_ident) => {
                            ::std::result::Result::Err(#err_ident)
                        }
                    },
                    ::std::result::Result::Err(#err_ident) => {
                        ::std::result::Result::Err(#err_ident)
                    }
                }
            }
        }
        QuoteArg::Join { separator, iter } => {
            let items = context.ident("join_items");
            let item = context.ident("join_item");
            quote! {
                {
                    let #items: ::std::vec::Vec<::std::string::String> = (#iter)
                        .into_iter()
                        .map(|#item| ::std::string::ToString::to_string(&#item))
                        .collect();
                    #items.join(#separator)
                }
            }
        }
        QuoteArg::TypeJoin { separator, iter } => {
            let nested_builder = context.ident("type_join_builder");
            let index = context.ident("type_join_index");
            let item = context.ident("type_join_item");
            quote! {
                {
                    let mut #nested_builder =
                        ::sigil_stitch::code_block::CodeBlock::builder();
                    for (#index, #item) in (#iter).into_iter().enumerate() {
                        if #index > 0 {
                            #nested_builder.add(
                                "%L",
                                ::std::string::ToString::to_string(&(#separator)),
                            );
                        }
                        #nested_builder.add("%T", #item.clone());
                    }
                    #nested_builder.build()
                }
            }
        }
        QuoteArg::ParsedBlock(statements) => {
            generate_nested(statements, context, NestedKind::Block)
        }
        QuoteArg::ParsedSplice(statements) => {
            generate_nested(statements, context, NestedKind::Splice)
        }
        QuoteArg::Layout { code, spec } => match spec {
            LayoutPlan::Inline => {
                let block = generate_formatted_result(code, context);
                quote! { #block.map(::sigil_stitch::code_block::CodeBlock::__sigil_inline_layout) }
            }
            LayoutPlan::Delimited(layout) => {
                if let Some(block) = generate_delimited_loop(code, layout, context) {
                    return block;
                }
                let block = if code.args().iter().any(is_inline_soft_break_splice) {
                    generate_delimited_mixed_result(code, context)
                } else {
                    generate_formatted_result(code, context)
                };
                let layout_block = context.ident("layout_block");
                let trailing_comma = if has_unclassified_or_forbidden_splice(code) {
                    TrailingCommaPolicy::Never
                } else {
                    layout.trailing_comma
                };
                let wrap = generate_layout_call(
                    layout,
                    layout.edges,
                    &layout_block,
                    trailing_comma.runtime_value(),
                );
                quote! { #block.map(|#layout_block| #wrap) }
            }
            LayoutPlan::HuggingChoice { open, close } => {
                let block = generate_formatted_result(code, context);
                let layout_block = context.ident("layout_block");
                let open = Literal::string(open);
                let close = Literal::string(close);
                quote! {
                    #block.map(|#layout_block| {
                        ::sigil_stitch::code_block::CodeBlock::__sigil_hugging_layout(
                            #layout_block,
                            #open,
                            #close,
                        )
                    })
                }
            }
            LayoutPlan::LuaHuggingCall => {
                let block = generate_formatted_result(code, context);
                quote! {
                    #block.map(::sigil_stitch::lang::lua::__sigil_hugging_call)
                }
            }
            LayoutPlan::AttachedEqualsRhs => {
                let block = generate_formatted_result(code, context);
                quote! {
                    #block.map(::sigil_stitch::code_block::CodeBlock::__sigil_attached_equals_rhs)
                }
            }
            LayoutPlan::JavaDelimited(kind) => {
                if let Some(block) = generate_java_delimited_loop(code, *kind, context) {
                    return block;
                }
                let block = if code.args().iter().any(is_inline_soft_break_splice) {
                    generate_delimited_mixed_result(code, context)
                } else {
                    generate_formatted_result(code, context)
                };
                let layout_block = context.ident("layout_block");
                let runtime_kind = kind.runtime_value();
                quote! {
                    #block.map(|#layout_block| {
                        ::sigil_stitch::lang::java::__sigil_delimited_list(
                            #layout_block,
                            #runtime_kind,
                        )
                    })
                }
            }
            LayoutPlan::JavaAttachedAssignmentRhs { operator } => {
                let block = generate_formatted_result(code, context);
                let layout_block = context.ident("layout_block");
                let operator = Literal::string(operator);
                quote! {
                    #block.map(|#layout_block| {
                        ::sigil_stitch::lang::java::__sigil_attached_assignment_rhs(
                            #operator,
                            #layout_block,
                        )
                    })
                }
            }
            LayoutPlan::KotlinSubscript => {
                if let Some(block) = generate_kotlin_subscript_loop(code, context) {
                    return block;
                }
                let block = if code.args().iter().any(is_inline_soft_break_splice) {
                    generate_delimited_mixed_result(code, context)
                } else {
                    generate_formatted_result(code, context)
                };
                quote! {
                    #block.map(::sigil_stitch::lang::kotlin::__sigil_subscript)
                }
            }
            LayoutPlan::KotlinAttachedEqualsRhs => {
                let block = generate_formatted_result(code, context);
                quote! {
                    #block.map(::sigil_stitch::lang::kotlin::__sigil_attached_equals_rhs)
                }
            }
            LayoutPlan::KotlinCascadeBreakToTail => {
                let block = generate_formatted_result(code, context);
                quote! {
                    #block.map(::sigil_stitch::lang::kotlin::__sigil_cascade_break_to_tail)
                }
            }
            LayoutPlan::ScalaDefnDelimited { open, close } => {
                if let Some(block) = generate_scala_defn_delimited_loop(code, open, close, context)
                {
                    return block;
                }
                let block = if code.args().iter().any(is_inline_soft_break_splice) {
                    generate_delimited_mixed_result(code, context)
                } else {
                    generate_formatted_result(code, context)
                };
                let layout_block = context.ident("layout_block");
                let open = Literal::string(open);
                let close = Literal::string(close);
                quote! {
                    #block.map(|#layout_block| {
                        ::sigil_stitch::lang::scala::__sigil_defn_delimited(
                            #layout_block,
                            #open,
                            #close,
                        )
                    })
                }
            }
            LayoutPlan::ScalaAttachedOperatorRhs { operator } => {
                let block = generate_formatted_result(code, context);
                let layout_block = context.ident("layout_block");
                let operator = Literal::string(operator);
                quote! {
                    #block.map(|#layout_block| {
                        ::sigil_stitch::lang::scala::__sigil_attached_operator_rhs(
                            #operator,
                            #layout_block,
                        )
                    })
                }
            }
            LayoutPlan::CSharpAttachedEqualsRhs => {
                let block = generate_formatted_result(code, context);
                quote! {
                    #block.map(::sigil_stitch::lang::csharp::__sigil_attached_equals_rhs)
                }
            }
            LayoutPlan::CSharpAttachedEqualsNoInline => {
                let block = generate_formatted_result(code, context);
                quote! {
                    #block.map(::sigil_stitch::lang::csharp::__sigil_attached_equals_no_inline)
                }
            }
            LayoutPlan::CSharpAttachedArrowRhs => {
                let block = generate_formatted_result(code, context);
                quote! {
                    #block.map(::sigil_stitch::lang::csharp::__sigil_attached_arrow_rhs)
                }
            }
            LayoutPlan::CSharpHuggingCall => {
                let block = generate_formatted_result(code, context);
                quote! {
                    #block.map(::sigil_stitch::lang::csharp::__sigil_hugging_call)
                }
            }
            LayoutPlan::CSharpCatchWhen => {
                let block = generate_formatted_result(code, context);
                quote! {
                    #block.map(::sigil_stitch::lang::csharp::__sigil_catch_when)
                }
            }
            LayoutPlan::CSharpAttachedInitializer {
                trailing_comma,
                force_break,
            } => {
                if let Some(block) =
                    generate_csharp_attached_initializer_loop(code, *force_break, context)
                {
                    return block;
                }
                let block = if code.args().iter().any(is_inline_soft_break_splice) {
                    generate_delimited_mixed_result(code, context)
                } else {
                    generate_formatted_result(code, context)
                };
                let layout_block = context.ident("layout_block");
                let runtime_comma = trailing_comma.runtime_value();
                let runtime_force = match force_break {
                    CSharpInitializerBreakPolicy::Forced => LayoutForceBreak::Forced,
                    CSharpInitializerBreakPolicy::Automatic
                    | CSharpInitializerBreakPolicy::ForceIfAtLeastThree => {
                        LayoutForceBreak::Automatic
                    }
                }
                .runtime_value();
                quote! {
                    #block.map(|#layout_block| {
                        ::sigil_stitch::lang::csharp::__sigil_attached_initializer(
                            #layout_block,
                            #runtime_comma,
                            #runtime_force,
                        )
                    })
                }
            }
            LayoutPlan::CSharpCascadeBreakToTail => {
                let block = generate_formatted_result(code, context);
                quote! {
                    #block.map(::sigil_stitch::lang::csharp::__sigil_cascade_break_to_tail)
                }
            }
            LayoutPlan::DartAttachedEqualsRhs => {
                let block = generate_formatted_result(code, context);
                quote! {
                    #block.map(::sigil_stitch::lang::dart::__sigil_attached_equals_rhs)
                }
            }
            LayoutPlan::DartAttachedBlockEqualsRhs => {
                let block = generate_formatted_result(code, context);
                quote! {
                    #block.map(::sigil_stitch::lang::dart::__sigil_attached_block_equals_rhs)
                }
            }
            LayoutPlan::DartAttachedArrowRhs => {
                let block = generate_formatted_result(code, context);
                quote! {
                    #block.map(::sigil_stitch::lang::dart::__sigil_attached_arrow_rhs)
                }
            }
            LayoutPlan::DartAttachedBlockArrowRhs => {
                let block = generate_formatted_result(code, context);
                quote! {
                    #block.map(::sigil_stitch::lang::dart::__sigil_attached_block_arrow_rhs)
                }
            }
            LayoutPlan::DartCascade { force_break } => {
                let block = generate_formatted_result(code, context);
                let layout_block = context.ident("dart_cascade_block");
                let force_break = force_break.runtime_value();
                quote! {
                    #block.map(|#layout_block| {
                        ::sigil_stitch::lang::dart::__sigil_cascade(#layout_block, #force_break)
                    })
                }
            }
            LayoutPlan::ShellArray { force_break } => {
                if let Some(block) = generate_shell_array_loop(code, *force_break, context) {
                    return block;
                }
                let block = if code.args().iter().any(is_inline_space_for_splice) {
                    generate_shell_array_mixed_result(code, context)
                } else {
                    generate_formatted_result(code, context)
                };
                let layout_block = context.ident("shell_array_block");
                let force_break = force_break.runtime_value();
                quote! {
                    #block.map(|#layout_block| {
                        ::sigil_stitch::lang::bash::__sigil_array(#layout_block, #force_break)
                    })
                }
            }
            LayoutPlan::ShellCommandChain => {
                let block = generate_formatted_result(code, context);
                quote! {
                    #block.map(::sigil_stitch::lang::bash::__sigil_command_chain)
                }
            }
            LayoutPlan::PhpAttachedEqualsRhs(style) => {
                let block = generate_formatted_result(code, context);
                let layout_block = context.ident("php_eq_rhs");
                let style = style.runtime_value();
                quote! {
                    #block.map(|#layout_block| {
                        ::sigil_stitch::lang::php::__sigil_attached_equals_rhs(
                            #layout_block,
                            #style,
                        )
                    })
                }
            }
            LayoutPlan::PhpAttachedMatchArrowRhs => {
                let block = generate_formatted_result(code, context);
                quote! {
                    #block.map(::sigil_stitch::lang::php::__sigil_attached_match_arrow_rhs)
                }
            }
            LayoutPlan::PhpHuggingCall => {
                let block = generate_formatted_result(code, context);
                quote! {
                    #block.map(::sigil_stitch::lang::php::__sigil_hugging_call)
                }
            }
            LayoutPlan::PhpHeaderClause {
                leading_keyword,
                trailing_text,
            } => {
                if let Some(block) =
                    generate_php_header_clause_loop(code, leading_keyword, trailing_text, context)
                {
                    return block;
                }
                let block = if code.args().iter().any(is_inline_soft_break_splice) {
                    generate_delimited_mixed_result(code, context)
                } else {
                    generate_formatted_result(code, context)
                };
                let layout_block = context.ident("php_clause_block");
                let leading_keyword = Literal::string(leading_keyword);
                let trailing_text = Literal::string(trailing_text);
                quote! {
                    #block.map(|#layout_block| {
                        ::sigil_stitch::lang::php::__sigil_header_clause(
                            #leading_keyword,
                            #layout_block,
                            #trailing_text,
                        )
                    })
                }
            }
            LayoutPlan::OcamlCollection(kind) => {
                if let Some(block) = generate_ocaml_collection_loop(code, *kind, context) {
                    return block;
                }
                let block = if code
                    .args()
                    .iter()
                    .any(|arg| is_ocaml_mixed_splice(arg, OcamlMixedSeparator::Semicolon))
                {
                    generate_ocaml_mixed_result(code, OcamlMixedSeparator::Semicolon, context)
                } else {
                    generate_formatted_result(code, context)
                };
                let layout_block = context.ident("ocaml_collection_block");
                let runtime_kind = kind.runtime_value();
                quote! {
                    #block.map(|#layout_block| {
                        ::sigil_stitch::lang::ocaml::__sigil_collection(
                            #layout_block,
                            #runtime_kind,
                        )
                    })
                }
            }
            LayoutPlan::OcamlTuple => {
                if let Some(block) = generate_ocaml_tuple_loop(code, context) {
                    return block;
                }
                let block = if code
                    .args()
                    .iter()
                    .any(|arg| is_ocaml_mixed_splice(arg, OcamlMixedSeparator::Comma))
                {
                    generate_ocaml_mixed_result(code, OcamlMixedSeparator::Comma, context)
                } else {
                    generate_formatted_result(code, context)
                };
                quote! {
                    #block.map(::sigil_stitch::lang::ocaml::__sigil_tuple)
                }
            }
            LayoutPlan::OcamlConsistentGroup => {
                let block = generate_formatted_result(code, context);
                quote! {
                    #block.map(::sigil_stitch::lang::ocaml::__sigil_consistent_group)
                }
            }
            LayoutPlan::OcamlAttachedRhs(kind) => {
                let block = generate_formatted_result(code, context);
                let layout_block = context.ident("ocaml_rhs");
                let runtime_kind = kind.runtime_value();
                quote! {
                    #block.map(|#layout_block| {
                        ::sigil_stitch::lang::ocaml::__sigil_attached_rhs(
                            #layout_block,
                            #runtime_kind,
                        )
                    })
                }
            }
            LayoutPlan::TabRow { mode } => {
                let block = generate_formatted_result(code, context);
                let layout_block = context.ident("layout_block");
                let mode = mode.runtime_value();
                quote! {
                    #block.map(|#layout_block| {
                        ::sigil_stitch::code_block::CodeBlock::__sigil_tab_row(
                            #mode,
                            #layout_block,
                        )
                    })
                }
            }
        },
    }
}

struct SeparatedForLoop<'a> {
    pat: &'a syn::Pat,
    iter_expr: &'a syn::Expr,
    trailing: Option<&'a syn::Expr>,
    body: &'a FormattedCode,
}

fn extract_separated_for_loop(
    code: &FormattedCode,
    matches_intent: impl FnOnce(&SeparatorIntent) -> bool,
) -> Option<SeparatedForLoop<'_>> {
    if code.format() != "%L" {
        return None;
    }
    let [QuoteArg::ParsedSplice(statements)] = code.args() else {
        return None;
    };
    let [
        Statement::InlineFor {
            pat,
            iter_expr,
            separator: Some(LoopSeparator {
                intent, trailing, ..
            }),
            body,
        },
    ] = statements.as_slice()
    else {
        return None;
    };
    if !matches_intent(intent) {
        return None;
    }
    Some(SeparatedForLoop {
        pat,
        iter_expr,
        trailing: trailing.as_ref(),
        body,
    })
}

fn extract_comma_for_loop(code: &FormattedCode) -> Option<SeparatedForLoop<'_>> {
    extract_separated_for_loop(code, |intent| {
        matches!(intent, SeparatorIntent::CommaSpace { .. })
    })
}

fn emit_separated_for_loop(
    loop_info: SeparatedForLoop<'_>,
    separator_fmt: &str,
    context: &mut GenerateContext,
    finish: impl FnOnce(&Ident, &Ident, &Ident, TokenStream) -> (TokenStream, TokenStream),
) -> TokenStream {
    let builder = context.ident("loop_builder");
    let item = context.ident("loop_item");
    let count = context.ident("loop_count");
    let children = context.ident("loop_children");
    let loop_error = context.ident("loop_error");
    let captured = context.ident("loop_captured_error");
    let built = context.ident("loop_built");
    let item_code = generate_formatted_result(loop_info.body, context);
    let request = loop_info.trailing.map_or_else(
        || quote! { false },
        |expr| quote! { #count != 0 && (#expr) },
    );
    let (pre_build, wrap) = finish(&builder, &count, &children, request);
    let pat = loop_info.pat;
    let iter_expr = loop_info.iter_expr;
    let sep_lit = Literal::string(separator_fmt);
    quote! {
        {
            let mut #builder = ::sigil_stitch::code_block::CodeBlock::builder();
            let mut #count = 0u8;
            let mut #loop_error = ::std::option::Option::None;
            for #pat in #iter_expr {
                match #item_code {
                    ::std::result::Result::Ok(#item) => {
                        if !#item.is_empty() {
                            if #count != 0 {
                                #builder.add(#sep_lit, ());
                            }
                            #builder.add_code(#item);
                            #count = #count.saturating_add(1);
                        }
                    }
                    ::std::result::Result::Err(#captured) => {
                        #loop_error = ::std::option::Option::Some(#captured);
                        break;
                    }
                }
            }
            match #loop_error {
                ::std::option::Option::Some(#captured) => ::std::result::Result::Err(#captured),
                ::std::option::Option::None => {
                    #pre_build
                    match #builder.build() {
                        ::std::result::Result::Ok(#built) => {
                            let #children = #built.__sigil_trim_trailing_newline();
                            ::std::result::Result::Ok(#wrap)
                        }
                        ::std::result::Result::Err(#captured) => {
                            ::std::result::Result::Err(#captured)
                        }
                    }
                }
            }
        }
    }
}

fn emit_comma_for_loop(
    loop_info: SeparatedForLoop<'_>,
    context: &mut GenerateContext,
    finish: impl FnOnce(&Ident, &Ident, &Ident, TokenStream) -> (TokenStream, TokenStream),
) -> TokenStream {
    emit_separated_for_loop(loop_info, ",%W", context, finish)
}

fn generate_delimited_loop(
    code: &FormattedCode,
    spec: &DelimitedLayout,
    context: &mut GenerateContext,
) -> Option<TokenStream> {
    let plan = spec.delimited_loop?;
    let loop_info = extract_comma_for_loop(code)?;
    let comma = context.ident("loop_comma");
    let never = TrailingCommaPolicy::Never.runtime_value();
    let if_broken = TrailingCommaPolicy::IfBroken.runtime_value();
    let always = TrailingCommaPolicy::Always.runtime_value();

    Some(emit_comma_for_loop(
        loop_info,
        context,
        |builder, count, children, request| {
            let requested = match plan.singleton_comma {
                SingletonCommaPolicy::KeepInline => quote! {
                    if #count == 1 {
                        #builder.add(",", ());
                        #never
                    } else {
                        #always
                    }
                },
                SingletonCommaPolicy::ForceBroken => always,
            };
            let automatic_if_broken = match plan.single_item_trailing {
                SingleItemTrailingComma::Never => quote! {
                    if #count > 1 {
                        #if_broken
                    } else {
                        #never
                    }
                },
                SingleItemTrailingComma::IfBroken => quote! {
                    if #count >= 1 {
                        #if_broken
                    } else {
                        #never
                    }
                },
            };
            let comma_selection = match plan.trailing_comma_cap {
                LoopTrailingCommaCap::Forbidden => quote! {
                    {
                        let _ = #request;
                        #never
                    }
                },
                LoopTrailingCommaCap::Allowed => quote! {
                    if #request {
                        #requested
                    } else {
                        #automatic_if_broken
                    }
                },
            };
            let pre_build = quote! { let #comma = #comma_selection; };
            let wrap = generate_layout_call(spec, plan.edges, children, quote! { #comma });
            (pre_build, wrap)
        },
    ))
}

fn generate_php_function_tail_loop(
    params: &FormattedCode,
    tail: &FormattedCode,
    force_break: crate::ir::LayoutForceBreak,
    body_shape: crate::ir::PhpFunctionBodyShapePlan,
    context: &mut GenerateContext,
) -> Option<TokenStream> {
    let loop_info = extract_comma_for_loop(params)?;
    let comma = context.ident("php_loop_comma");
    let tail_block = generate_formatted_result(tail, context);
    let tail_ident = context.ident("php_loop_tail");
    let err_ident = context.ident("php_loop_tail_err");
    let never = TrailingCommaPolicy::Never.runtime_value();
    let if_broken = TrailingCommaPolicy::IfBroken.runtime_value();
    let force_break = force_break.runtime_value();
    let body_shape = body_shape.runtime_value();

    let params_stream =
        emit_comma_for_loop(loop_info, context, |_builder, count, children, request| {
            // Preserve `bool` type-checking of `trailing = expr` while following
            // PER-CS 2.0 / `mago 1.74.1`: omit trailing commas on flat lists and
            // emit exactly one trailing comma when the parameter list breaks.
            let pre_build = quote! {
                let #comma = {
                    let _ = #request;
                    if #count >= 1 {
                        #if_broken
                    } else {
                        #never
                    }
                };
            };
            let wrap = quote! { (#children, #comma) };
            (pre_build, wrap)
        });
    let pair_ident = context.ident("php_loop_pair");
    Some(quote! {
        match #params_stream {
            ::std::result::Result::Ok(#pair_ident) => match #tail_block {
                ::std::result::Result::Ok(#tail_ident) => ::std::result::Result::Ok(
                    ::sigil_stitch::lang::php::__sigil_function_tail(
                        #pair_ident.0,
                        #tail_ident,
                        #force_break,
                        #pair_ident.1,
                        #body_shape,
                    ),
                ),
                ::std::result::Result::Err(#err_ident) => {
                    ::std::result::Result::Err(#err_ident)
                }
            },
            ::std::result::Result::Err(#err_ident) => {
                ::std::result::Result::Err(#err_ident)
            }
        }
    })
}

fn generate_php_header_clause_loop(
    code: &FormattedCode,
    leading_keyword: &str,
    trailing_text: &str,
    context: &mut GenerateContext,
) -> Option<TokenStream> {
    let loop_info = extract_comma_for_loop(code)?;
    let leading_keyword = Literal::string(leading_keyword);
    let trailing_text = Literal::string(trailing_text);
    Some(emit_comma_for_loop(
        loop_info,
        context,
        |_builder, _count, children, request| {
            // Preserve `bool` type-checking of `trailing = expr` while enforcing
            // PHP's grammar cap (extends/implements clauses forbid trailing commas).
            let pre_build = quote! { let _ = #request; };
            let wrap = quote! {
                ::sigil_stitch::lang::php::__sigil_header_clause(
                    #leading_keyword,
                    #children,
                    #trailing_text,
                )
            };
            (pre_build, wrap)
        },
    ))
}

/// Return whether `code` contains an unclassified splice or an inline `$for`
/// with an explicit `trailing` clause or forbidden trailing-comma cap.
fn has_unclassified_or_forbidden_splice(code: &FormattedCode) -> bool {
    code.args().iter().any(|arg| match arg {
        QuoteArg::ParsedSplice(statements) => !matches!(
            statements.as_slice(),
            [Statement::InlineFor {
                separator: Some(LoopSeparator {
                    intent: SeparatorIntent::CommaSpace {
                        inline_soft_break: true,
                        trailing_comma_cap: LoopTrailingCommaCap::Allowed,
                    },
                    trailing: None,
                    ..
                }),
                ..
            }]
        ),
        _ => false,
    })
}

fn generate_java_delimited_loop(
    code: &FormattedCode,
    kind: crate::ir::JavaListKindPlan,
    context: &mut GenerateContext,
) -> Option<TokenStream> {
    let loop_info = extract_comma_for_loop(code)?;
    let runtime_kind = kind.runtime_value();
    Some(emit_comma_for_loop(
        loop_info,
        context,
        |_builder, _count, children, request| {
            // Preserve `bool` type-checking and short-circuiting of `trailing = expr`
            // while enforcing Java's grammar cap (never emit trailing commas).
            let pre_build = quote! { let _ = #request; };
            let wrap = quote! {
                ::sigil_stitch::lang::java::__sigil_delimited_list(#children, #runtime_kind)
            };
            (pre_build, wrap)
        },
    ))
}

fn generate_kotlin_subscript_loop(
    code: &FormattedCode,
    context: &mut GenerateContext,
) -> Option<TokenStream> {
    let loop_info = extract_comma_for_loop(code)?;
    Some(emit_comma_for_loop(
        loop_info,
        context,
        |_builder, _count, children, request| {
            let pre_build = quote! { let _ = #request; };
            let wrap = quote! {
                ::sigil_stitch::lang::kotlin::__sigil_subscript(#children)
            };
            (pre_build, wrap)
        },
    ))
}

fn generate_scala_defn_delimited_loop(
    code: &FormattedCode,
    open: &str,
    close: &str,
    context: &mut GenerateContext,
) -> Option<TokenStream> {
    let loop_info = extract_comma_for_loop(code)?;
    let open = Literal::string(open);
    let close = Literal::string(close);
    Some(emit_comma_for_loop(
        loop_info,
        context,
        |_builder, _count, children, request| {
            let pre_build = quote! { let _ = #request; };
            let wrap = quote! {
                ::sigil_stitch::lang::scala::__sigil_defn_delimited(#children, #open, #close)
            };
            (pre_build, wrap)
        },
    ))
}

fn generate_csharp_attached_initializer_loop(
    code: &FormattedCode,
    force_break: CSharpInitializerBreakPolicy,
    context: &mut GenerateContext,
) -> Option<TokenStream> {
    let loop_info = extract_comma_for_loop(code)?;
    let comma = context.ident("loop_comma");
    let force_ident = context.ident("loop_force");
    let never = TrailingCommaPolicy::Never.runtime_value();
    let if_broken = TrailingCommaPolicy::IfBroken.runtime_value();
    let automatic = LayoutForceBreak::Automatic.runtime_value();
    let forced = LayoutForceBreak::Forced.runtime_value();
    Some(emit_comma_for_loop(
        loop_info,
        context,
        |_builder, count, children, _request| {
            let force_expr = match force_break {
                CSharpInitializerBreakPolicy::Automatic => automatic.clone(),
                CSharpInitializerBreakPolicy::Forced => forced.clone(),
                CSharpInitializerBreakPolicy::ForceIfAtLeastThree => {
                    quote! { if #count >= 3 { #forced } else { #automatic } }
                }
            };
            let pre_build = quote! {
                let #comma = if #count >= 1 {
                    #if_broken
                } else {
                    #never
                };
                let #force_ident = #force_expr;
            };
            let wrap = quote! {
                ::sigil_stitch::lang::csharp::__sigil_attached_initializer(
                    #children,
                    #comma,
                    #force_ident,
                )
            };
            (pre_build, wrap)
        },
    ))
}

fn generate_shell_array_loop(
    code: &FormattedCode,
    force_break: LayoutForceBreak,
    context: &mut GenerateContext,
) -> Option<TokenStream> {
    let loop_info =
        extract_separated_for_loop(code, |intent| matches!(intent, SeparatorIntent::Space))?;
    let force_break = force_break.runtime_value();
    Some(emit_separated_for_loop(
        loop_info,
        "%W",
        context,
        |_builder, _count, children, request| {
            // Shell arrays never emit trailing separators; evaluate any
            // `trailing = expr` so caller expressions stay checked.
            let pre_build = quote! { let _ = #request; };
            let wrap = quote! {
                ::sigil_stitch::lang::bash::__sigil_array(#children, #force_break)
            };
            (pre_build, wrap)
        },
    ))
}

fn generate_ocaml_collection_loop(
    code: &FormattedCode,
    kind: crate::ir::OcamlCollectionKindPlan,
    context: &mut GenerateContext,
) -> Option<TokenStream> {
    let loop_info = extract_separated_for_loop(code, |intent| {
        matches!(intent, SeparatorIntent::SemicolonSpace)
    })?;
    let runtime_kind = kind.runtime_value();
    Some(emit_separated_for_loop(
        loop_info,
        ";%W",
        context,
        |_builder, _count, children, request| {
            // OCaml collections emit trailing `;` only when broken; evaluate
            // any explicit `trailing = expr` so caller types remain checked.
            let pre_build = quote! { let _ = #request; };
            let wrap = quote! {
                ::sigil_stitch::lang::ocaml::__sigil_collection(#children, #runtime_kind)
            };
            (pre_build, wrap)
        },
    ))
}

fn generate_ocaml_tuple_loop(
    code: &FormattedCode,
    context: &mut GenerateContext,
) -> Option<TokenStream> {
    let loop_info = extract_comma_for_loop(code)?;
    Some(emit_comma_for_loop(
        loop_info,
        context,
        |_builder, _count, children, request| {
            // OCaml tuples forbid trailing commas; evaluate any `trailing` expr.
            let pre_build = quote! { let _ = #request; };
            let wrap = quote! {
                ::sigil_stitch::lang::ocaml::__sigil_tuple(#children)
            };
            (pre_build, wrap)
        },
    ))
}

fn generate_layout_call(
    spec: &DelimitedLayout,
    edges_plan: LayoutEdgesPlan,
    children: &Ident,
    trailing_comma: TokenStream,
) -> TokenStream {
    let flat_prefix = Literal::string(&spec.flat_prefix);
    let flat_suffix = Literal::string(&spec.flat_suffix);
    let broken_prefix = Literal::string(&spec.broken_prefix);
    let broken_suffix = Literal::string(&spec.broken_suffix);
    let force_break = spec.force_break.runtime_value();
    let edges = match edges_plan {
        LayoutEdgesPlan::WithBreaks => {
            quote! { ::sigil_stitch::code_node::LayoutEdgeMode::WithBreaks }
        }
        LayoutEdgesPlan::Coupled => {
            quote! { ::sigil_stitch::code_node::LayoutEdgeMode::Coupled }
        }
    };
    quote! {
        ::sigil_stitch::code_block::CodeBlock::__sigil_layout_with_options(
            #children,
            ::sigil_stitch::code_block::LayoutOptions {
                group_mode: ::sigil_stitch::code_node::LayoutGroupMode::Consistent,
                break_mode: ::sigil_stitch::code_node::LayoutBreakMode::Space,
                edges: #edges,
                trailing_comma: #trailing_comma,
                force_break: #force_break,
                flat_prefix: #flat_prefix,
                flat_suffix: #flat_suffix,
                broken_prefix: #broken_prefix,
                broken_suffix: #broken_suffix,
            },
        )
    }
}

fn is_inline_space_for_splice(arg: &QuoteArg) -> bool {
    matches!(
        arg,
        QuoteArg::ParsedSplice(statements)
            if matches!(
                statements.as_slice(),
                [Statement::InlineFor {
                    separator: Some(LoopSeparator {
                        intent: SeparatorIntent::Space,
                        ..
                    }),
                    ..
                }]
            )
    )
}

enum MixedFormatPart<'a> {
    Static {
        format: String,
        args: Vec<&'a QuoteArg>,
    },
    SoftBreak,
    Splice(&'a [Statement]),
}

fn scan_mixed_format<'a>(
    formatted: &'a FormattedCode,
    split_soft_breaks: bool,
    is_splice: impl Fn(&QuoteArg) -> bool,
) -> Vec<MixedFormatPart<'a>> {
    let format_str = formatted.format();
    let args = formatted.args();
    let bytes = format_str.as_bytes();
    let mut parts = Vec::new();
    let mut chunk_start = 0usize;
    let mut pos = 0usize;
    let mut arg_index = 0usize;
    let mut pending_fmt = String::new();
    let mut pending_args: Vec<&'a QuoteArg> = Vec::new();

    let flush_static = |pending_fmt: &mut String,
                        pending_args: &mut Vec<&'a QuoteArg>,
                        parts: &mut Vec<MixedFormatPart<'a>>| {
        if !pending_fmt.is_empty() || !pending_args.is_empty() {
            parts.push(MixedFormatPart::Static {
                format: std::mem::take(pending_fmt),
                args: std::mem::take(pending_args),
            });
        }
    };

    while pos < bytes.len() {
        if bytes[pos] == b'%' && pos + 1 < bytes.len() {
            let next = bytes[pos + 1];
            if split_soft_breaks && next == b'W' {
                pending_fmt.push_str(&format_str[chunk_start..pos]);
                flush_static(&mut pending_fmt, &mut pending_args, &mut parts);
                parts.push(MixedFormatPart::SoftBreak);
                pos += 2;
                chunk_start = pos;
                continue;
            }
            if matches!(next, b'T' | b'N' | b'S' | b'V' | b'L' | b'R') {
                pending_fmt.push_str(&format_str[chunk_start..pos]);
                let arg = &args[arg_index];
                arg_index += 1;
                if let QuoteArg::ParsedSplice(statements) = arg
                    && is_splice(arg)
                {
                    flush_static(&mut pending_fmt, &mut pending_args, &mut parts);
                    parts.push(MixedFormatPart::Splice(statements));
                } else {
                    pending_fmt.push('%');
                    pending_fmt.push(char::from(next));
                    pending_args.push(arg);
                }
                pos += 2;
                chunk_start = pos;
                continue;
            }
            // Skip `%%`, `%W` (when not splitting), `%>`, `%<`, `%[`, `%]`.
            pos += 2;
            continue;
        }
        pos += 1;
    }
    pending_fmt.push_str(&format_str[chunk_start..]);
    flush_static(&mut pending_fmt, &mut pending_args, &mut parts);
    parts
}

fn is_only_line_suffix_comments(format: &str, args: &[&QuoteArg]) -> bool {
    if args.is_empty()
        || !args
            .iter()
            .all(|arg| matches!(arg, QuoteArg::LineSuffixComment { .. }))
        || format.len() != args.len() * 2
    {
        return false;
    }
    let mut rest = format;
    while let Some(next) = rest.strip_prefix("%L") {
        rest = next;
    }
    rest.is_empty()
}

/// Build a shell array body directly onto one `CodeBlockBuilder` when the body
/// mixes static elements with one or more `SeparatorIntent::Space` `$for`
/// loops, emitting `%W` only where the format string actually had `%W` and
/// both surrounding runtime chunks are non-empty.
fn generate_shell_array_mixed_result(
    formatted: &FormattedCode,
    context: &mut GenerateContext,
) -> TokenStream {
    let builder = context.ident("shell_mixed_builder");
    let helper_error = context.ident("shell_mixed_helper_error");
    let captured = context.ident("shell_mixed_build_error");
    let emitted = context.ident("shell_mixed_emitted");
    let pending_break = context.ident("shell_mixed_pending_break");
    let mut stmts: Vec<TokenStream> = Vec::new();

    for part in scan_mixed_format(formatted, true, is_inline_space_for_splice) {
        match part {
            MixedFormatPart::SoftBreak => {
                stmts.push(quote! {
                    if #emitted {
                        #pending_break = true;
                    }
                });
            }
            MixedFormatPart::Static { format, args } => {
                let lit = Literal::string(&format);
                let comment_only = is_only_line_suffix_comments(&format, &args);
                let call = generate_slice_call(&args, context, &helper_error, |args_tuple| {
                    if comment_only {
                        quote! { #builder.add(#lit, #args_tuple); }
                    } else {
                        quote! {
                            if #pending_break {
                                #builder.add("%W", ());
                                #pending_break = false;
                            }
                            #builder.add(#lit, #args_tuple);
                            #emitted = true;
                        }
                    }
                });
                stmts.push(call);
            }
            MixedFormatPart::Splice(statements) => {
                let [
                    Statement::InlineFor {
                        pat,
                        iter_expr,
                        separator: Some(LoopSeparator { trailing, .. }),
                        body,
                    },
                ] = statements
                else {
                    continue;
                };
                let item_code = generate_formatted_result(body, context);
                let item = context.ident("shell_mixed_item");
                let first_in_loop = context.ident("shell_mixed_first");
                let err_ident = context.ident("shell_mixed_item_error");
                let request = trailing
                    .as_ref()
                    .map_or_else(|| quote! { false }, |expr| quote! { #emitted && (#expr) });
                stmts.push(quote! {
                    if #helper_error.is_none() {
                        let mut #first_in_loop = true;
                        for #pat in #iter_expr {
                            match #item_code {
                                ::std::result::Result::Ok(#item) => {
                                    if !#item.is_empty() {
                                        if #first_in_loop {
                                            if #pending_break {
                                                #builder.add("%W", ());
                                                #pending_break = false;
                                            }
                                            #first_in_loop = false;
                                        } else {
                                            #builder.add("%W", ());
                                        }
                                        #builder.add_code(#item);
                                        #emitted = true;
                                    }
                                }
                                ::std::result::Result::Err(#err_ident) => {
                                    #helper_error = ::std::option::Option::Some(#err_ident);
                                    break;
                                }
                            }
                        }
                        if #helper_error.is_none() {
                            let _ = #request;
                        }
                    }
                });
            }
        }
    }

    quote! {
        {
            let mut #builder = ::sigil_stitch::code_block::CodeBlock::builder();
            let mut #helper_error: ::std::option::Option<::sigil_stitch::error::SigilStitchError> =
                ::std::option::Option::None;
            let mut #emitted = false;
            let mut #pending_break = false;
            #(#stmts)*
            match #helper_error {
                ::std::option::Option::Some(#captured) => ::std::result::Result::Err(#captured),
                ::std::option::Option::None => #builder.build(),
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OcamlMixedSeparator {
    Semicolon,
    Comma,
}

impl OcamlMixedSeparator {
    const fn byte(self) -> u8 {
        match self {
            Self::Semicolon => b';',
            Self::Comma => b',',
        }
    }

    const fn soft_break_format(self) -> &'static str {
        match self {
            Self::Semicolon => ";%W",
            Self::Comma => ",%W",
        }
    }
}

fn is_ocaml_mixed_splice(arg: &QuoteArg, separator: OcamlMixedSeparator) -> bool {
    matches!(
        arg,
        QuoteArg::ParsedSplice(statements)
            if matches!(
                (separator, statements.as_slice()),
                (
                    OcamlMixedSeparator::Semicolon,
                    [Statement::InlineFor {
                        separator: Some(LoopSeparator {
                            intent: SeparatorIntent::SemicolonSpace,
                            ..
                        }),
                        ..
                    }]
                ) | (
                    OcamlMixedSeparator::Comma,
                    [Statement::InlineFor {
                        separator: Some(LoopSeparator {
                            intent: SeparatorIntent::CommaSpace {
                                inline_soft_break: true,
                                ..
                            },
                            ..
                        }),
                        ..
                    }]
                )
            )
    )
}

enum OcamlMixedPart<'a> {
    Static {
        format: String,
        args: Vec<&'a QuoteArg>,
    },
    ItemSeparator,
    BareSoftBreak {
        reset_items: bool,
    },
    Splice(&'a [Statement]),
}

fn scan_ocaml_mixed_format<'a>(
    formatted: &'a FormattedCode,
    separator: OcamlMixedSeparator,
) -> Vec<OcamlMixedPart<'a>> {
    let format_str = formatted.format();
    let args = formatted.args();
    let bytes = format_str.as_bytes();
    let sep_byte = separator.byte();
    let mut parts = Vec::new();
    let mut chunk_start = 0usize;
    let mut pos = 0usize;
    let mut arg_index = 0usize;
    let mut pending_fmt = String::new();
    let mut pending_args: Vec<&'a QuoteArg> = Vec::new();

    let flush_static = |pending_fmt: &mut String,
                        pending_args: &mut Vec<&'a QuoteArg>,
                        parts: &mut Vec<OcamlMixedPart<'a>>| {
        if !pending_fmt.is_empty() || !pending_args.is_empty() {
            parts.push(OcamlMixedPart::Static {
                format: std::mem::take(pending_fmt),
                args: std::mem::take(pending_args),
            });
        }
    };

    while pos < bytes.len() {
        if bytes[pos] == sep_byte
            && pos + 2 < bytes.len()
            && bytes[pos + 1] == b'%'
            && bytes[pos + 2] == b'W'
        {
            pending_fmt.push_str(&format_str[chunk_start..pos]);
            flush_static(&mut pending_fmt, &mut pending_args, &mut parts);
            parts.push(OcamlMixedPart::ItemSeparator);
            pos += 3;
            chunk_start = pos;
            continue;
        }
        if bytes[pos] == b'%' && pos + 1 < bytes.len() {
            let next = bytes[pos + 1];
            if next == b'W' {
                pending_fmt.push_str(&format_str[chunk_start..pos]);
                let reset_items = pending_fmt.ends_with(" with");
                flush_static(&mut pending_fmt, &mut pending_args, &mut parts);
                parts.push(OcamlMixedPart::BareSoftBreak { reset_items });
                pos += 2;
                chunk_start = pos;
                continue;
            }
            if matches!(next, b'T' | b'N' | b'S' | b'V' | b'L' | b'R') {
                pending_fmt.push_str(&format_str[chunk_start..pos]);
                let arg = &args[arg_index];
                arg_index += 1;
                if let QuoteArg::ParsedSplice(statements) = arg
                    && is_ocaml_mixed_splice(arg, separator)
                {
                    flush_static(&mut pending_fmt, &mut pending_args, &mut parts);
                    parts.push(OcamlMixedPart::Splice(statements));
                } else {
                    pending_fmt.push('%');
                    pending_fmt.push(char::from(next));
                    pending_args.push(arg);
                }
                pos += 2;
                chunk_start = pos;
                continue;
            }
            pos += 2;
            continue;
        }
        pos += 1;
    }
    pending_fmt.push_str(&format_str[chunk_start..]);
    flush_static(&mut pending_fmt, &mut pending_args, &mut parts);
    parts
}

/// Build an OCaml collection, record update, or tuple body directly onto one
/// `CodeBlockBuilder` when mixing static items with one or more inline `$for`
/// loops, emitting `;%W` / `,%W` only between two non-empty runtime items so
/// empty iterators never leave dangling, doubled, or leading separators.
fn generate_ocaml_mixed_result(
    formatted: &FormattedCode,
    separator: OcamlMixedSeparator,
    context: &mut GenerateContext,
) -> TokenStream {
    let builder = context.ident("ocaml_mixed_builder");
    let helper_error = context.ident("ocaml_mixed_helper_error");
    let captured = context.ident("ocaml_mixed_build_error");
    let emitted = context.ident("ocaml_mixed_emitted");
    let pending_sep = context.ident("ocaml_mixed_pending_sep");
    let sep_lit = Literal::string(separator.soft_break_format());
    let mut stmts: Vec<TokenStream> = Vec::new();

    for part in scan_ocaml_mixed_format(formatted, separator) {
        match part {
            OcamlMixedPart::ItemSeparator => {
                stmts.push(quote! {
                    if #emitted {
                        #pending_sep = true;
                    }
                });
            }
            OcamlMixedPart::BareSoftBreak { reset_items } => {
                if reset_items {
                    stmts.push(quote! {
                        if #helper_error.is_none() {
                            #builder.add("%W", ());
                            #emitted = false;
                            #pending_sep = false;
                        }
                    });
                } else {
                    stmts.push(quote! {
                        if #helper_error.is_none() {
                            #builder.add("%W", ());
                        }
                    });
                }
            }
            OcamlMixedPart::Static { format, args } => {
                let lit = Literal::string(&format);
                let comment_only = is_only_line_suffix_comments(&format, &args);
                let call = generate_slice_call(&args, context, &helper_error, |args_tuple| {
                    if comment_only {
                        quote! { #builder.add(#lit, #args_tuple); }
                    } else {
                        quote! {
                            if #pending_sep {
                                #builder.add(#sep_lit, ());
                                #pending_sep = false;
                            }
                            #builder.add(#lit, #args_tuple);
                            #emitted = true;
                        }
                    }
                });
                stmts.push(call);
            }
            OcamlMixedPart::Splice(statements) => {
                let [
                    Statement::InlineFor {
                        pat,
                        iter_expr,
                        separator: Some(LoopSeparator { trailing, .. }),
                        body,
                    },
                ] = statements
                else {
                    continue;
                };
                let item_code = generate_formatted_result(body, context);
                let item = context.ident("ocaml_mixed_item");
                let first_in_loop = context.ident("ocaml_mixed_first");
                let err_ident = context.ident("ocaml_mixed_item_error");
                let request = trailing
                    .as_ref()
                    .map_or_else(|| quote! { false }, |expr| quote! { #emitted && (#expr) });
                stmts.push(quote! {
                    if #helper_error.is_none() {
                        let mut #first_in_loop = true;
                        for #pat in #iter_expr {
                            match #item_code {
                                ::std::result::Result::Ok(#item) => {
                                    if !#item.is_empty() {
                                        if #first_in_loop {
                                            if #pending_sep {
                                                #builder.add(#sep_lit, ());
                                                #pending_sep = false;
                                            }
                                            #first_in_loop = false;
                                        } else {
                                            #builder.add(#sep_lit, ());
                                        }
                                        #builder.add_code(#item);
                                        #emitted = true;
                                    }
                                }
                                ::std::result::Result::Err(#err_ident) => {
                                    #helper_error = ::std::option::Option::Some(#err_ident);
                                    break;
                                }
                            }
                        }
                        if #helper_error.is_none() {
                            let _ = #request;
                        }
                    }
                });
            }
        }
    }

    quote! {
        {
            let mut #builder = ::sigil_stitch::code_block::CodeBlock::builder();
            let mut #helper_error: ::std::option::Option<::sigil_stitch::error::SigilStitchError> =
                ::std::option::Option::None;
            let mut #emitted = false;
            let mut #pending_sep = false;
            #(#stmts)*
            match #helper_error {
                ::std::option::Option::Some(#captured) => ::std::result::Result::Err(#captured),
                ::std::option::Option::None => #builder.build(),
            }
        }
    }
}

fn is_inline_soft_break_splice(arg: &QuoteArg) -> bool {
    matches!(
        arg,
        QuoteArg::ParsedSplice(statements)
            if matches!(
                statements.as_slice(),
                [Statement::InlineFor {
                    separator: Some(LoopSeparator {
                        intent: SeparatorIntent::CommaSpace {
                            inline_soft_break: true,
                            ..
                        }
                        | SeparatorIntent::SemicolonSpace,
                        ..
                    }),
                    ..
                }]
            )
    )
}

/// Build a delimited layout body directly onto one `CodeBlockBuilder` when the
/// body mixes static items with an inline `CommaSpace { inline_soft_break: true }`
/// `$for` loop, so the loop's `,%W` soft breaks participate in the enclosing
/// `Consistent` group rather than being isolated inside `CodeNode::Nested`.
fn generate_delimited_mixed_result(
    formatted: &FormattedCode,
    context: &mut GenerateContext,
) -> TokenStream {
    let builder = context.ident("mixed_builder");
    let helper_error = context.ident("mixed_helper_error");
    let captured = context.ident("mixed_build_error");
    let mut stmts: Vec<TokenStream> = Vec::new();

    for part in scan_mixed_format(formatted, false, is_inline_soft_break_splice) {
        match part {
            MixedFormatPart::Static { format, args } => {
                let lit = Literal::string(&format);
                let call = generate_slice_call(&args, context, &helper_error, |args_tuple| {
                    quote! { #builder.add(#lit, #args_tuple); }
                });
                stmts.push(call);
            }
            MixedFormatPart::Splice(statements) => {
                stmts.push(generate_sequence(
                    statements,
                    context,
                    &builder,
                    &helper_error,
                ));
            }
            MixedFormatPart::SoftBreak => {}
        }
    }

    quote! {
        {
            let mut #builder = ::sigil_stitch::code_block::CodeBlock::builder();
            let mut #helper_error: ::std::option::Option<::sigil_stitch::error::SigilStitchError> =
                ::std::option::Option::None;
            #(#stmts)*
            match #helper_error {
                ::std::option::Option::Some(#captured) => ::std::result::Result::Err(#captured),
                ::std::option::Option::None => #builder.build(),
            }
        }
    }
}

fn generate_slice_call(
    args: &[&QuoteArg],
    context: &mut GenerateContext,
    helper_error: &Ident,
    emit: impl FnOnce(TokenStream) -> TokenStream,
) -> TokenStream {
    if !args.iter().any(|arg| argument_is_fallible(arg)) {
        let values = args.iter().map(|arg| generate_arg(arg, context));
        let tuple = if args.is_empty() {
            quote! { () }
        } else {
            quote! { (#(#values,)*) }
        };
        let call = emit(tuple);
        return quote! {
            if #helper_error.is_none() {
                #call
            }
        };
    }

    let idents: Vec<Ident> = args.iter().map(|_| context.ident("mixed_arg")).collect();
    let tuple = tuple_from_idents(&idents);
    let mut lowered = emit(tuple);
    for (arg, ident) in args.iter().zip(idents.iter()).rev() {
        let value = generate_arg(arg, context);
        if argument_is_fallible(arg) {
            let captured = context.ident("mixed_arg_error");
            lowered = quote! {
                match #value {
                    ::std::result::Result::Ok(#ident) => { #lowered }
                    ::std::result::Result::Err(#captured) => {
                        #helper_error = ::std::option::Option::Some(#captured);
                    }
                }
            };
        } else {
            lowered = quote! {
                match #value {
                    #ident => { #lowered }
                }
            };
        }
    }
    quote! {
        if #helper_error.is_none() {
            #lowered
        }
    }
}

fn generate_formatted_result(
    formatted: &FormattedCode,
    context: &mut GenerateContext,
) -> TokenStream {
    let format = Literal::string(formatted.format());
    if !formatted.args().iter().any(argument_is_fallible) {
        let tuple = inline_tuple(formatted.args(), context);
        return quote! {
            ::sigil_stitch::code_block::CodeBlock::of(#format, #tuple)
        };
    }

    let values: Vec<Ident> = formatted
        .args()
        .iter()
        .map(|_| context.ident("layout_arg"))
        .collect();
    let tuple = tuple_from_idents(&values);
    let mut lowered = quote! {
        ::sigil_stitch::code_block::CodeBlock::of(#format, #tuple)
    };
    for (arg, ident) in formatted.args().iter().zip(values.iter()).rev() {
        let value = generate_arg(arg, context);
        if argument_is_fallible(arg) {
            let captured = context.ident("layout_arg_error");
            lowered = quote! {
                match #value {
                    ::std::result::Result::Ok(#ident) => #lowered,
                    ::std::result::Result::Err(#captured) => {
                        ::std::result::Result::Err(#captured)
                    }
                }
            };
        } else {
            lowered = quote! {
                match #value {
                    #ident => {
                        #lowered
                    }
                }
            };
        }
    }
    quote! { { #lowered } }
}

enum NestedKind {
    Block,
    Splice,
}

fn generate_nested(
    statements: &[Statement],
    context: &mut GenerateContext,
    kind: NestedKind,
) -> TokenStream {
    let builder = context.ident("nested_builder");
    let helper_error = context.ident("nested_helper_error");
    let success = context.ident("nested_block");
    let captured = context.ident("nested_build_error");
    let finish = match kind {
        NestedKind::Block => quote! {
            #builder.end_control_flow_no_newline();
        },
        NestedKind::Splice => TokenStream::new(),
    };
    let body = generate_sequence(statements, context, &builder, &helper_error);
    let begin = match kind {
        NestedKind::Block => quote! {
            #builder.begin_control_flow_with_intent(
                ::sigil_stitch::code_node::BlockIntent::Generic,
                "",
                (),
            );
        },
        NestedKind::Splice => TokenStream::new(),
    };
    let on_success = match kind {
        NestedKind::Block => quote! { ::std::result::Result::Ok(#success) },
        NestedKind::Splice => quote! {
            ::std::result::Result::Ok(#success.__sigil_trim_trailing_newline())
        },
    };

    quote! {
        {
            let mut #builder = ::sigil_stitch::code_block::CodeBlock::builder();
            let mut #helper_error = ::std::option::Option::None;
            #begin
            #body
            if #helper_error.is_none() {
                #finish
            }
            match #helper_error {
                ::std::option::Option::Some(#captured) => {
                    ::std::result::Result::Err(#captured)
                }
                ::std::option::Option::None => {
                    match #builder.build() {
                        ::std::result::Result::Ok(#success) => #on_success,
                        ::std::result::Result::Err(#captured) => {
                            ::std::result::Result::Err(#captured)
                        }
                    }
                }
            }
        }
    }
}

enum StringMode {
    Literal,
    Owned,
}

pub(super) fn render_owned_string(value: &StringValue) -> TokenStream {
    render_string(value, StringMode::Owned)
}

fn render_string(value: &StringValue, mode: StringMode) -> TokenStream {
    match value {
        StringValue::Literal(value) => {
            let literal = Literal::string(value);
            quote! { ::std::string::String::from(#literal) }
        }
        StringValue::Interpolated {
            format_string,
            expressions,
            span,
        } => {
            let mut format = Literal::string(format_string);
            format.set_span(*span);
            quote_spanned! {*span=> ::std::format!(#format, #(#expressions),*) }
        }
        StringValue::Dynamic(expr) => match mode {
            StringMode::Literal => quote! { #expr },
            StringMode::Owned => {
                let span = Span::call_site().located_at(expr.span());
                quote_spanned! {span=> (#expr).to_string() }
            }
        },
    }
}
