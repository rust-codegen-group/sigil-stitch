use super::tokens_to_format;
use crate::ir::{FormattedCode, LayoutPlan, QuoteArg, TabColumnKindPlan, TabRowModePlan};
use crate::parse::MacroLang;
use crate::parse::spacing::{python_default_equals, python_keyword_equals};
use proc_macro2::{TokenStream, TokenTree};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArgKind {
    Type,
    Name,
    StringLit,
    VerbatimStr,
    Literal,
    Code,
    Join,
    TypeJoin,
    Comment,
    LineSuffixComment,
    TypeScriptTypeAliasRhs,
    ParsedBlock,
    ParsedSplice,
}

fn arg_kind(arg: &QuoteArg) -> ArgKind {
    match arg {
        QuoteArg::Type(_) => ArgKind::Type,
        QuoteArg::Name(_) => ArgKind::Name,
        QuoteArg::StringLit(_) => ArgKind::StringLit,
        QuoteArg::VerbatimStr(_) => ArgKind::VerbatimStr,
        QuoteArg::Literal(_) => ArgKind::Literal,
        QuoteArg::Code(_) => ArgKind::Code,
        QuoteArg::Join { .. } => ArgKind::Join,
        QuoteArg::TypeJoin { .. } => ArgKind::TypeJoin,
        QuoteArg::Comment(_) => ArgKind::Comment,
        QuoteArg::LineSuffixComment { .. } => ArgKind::LineSuffixComment,
        QuoteArg::TabColumn { .. } => ArgKind::ParsedSplice,
        QuoteArg::TypeScriptTypeAliasRhs(_) => ArgKind::TypeScriptTypeAliasRhs,
        QuoteArg::DartMixedParams { .. } | QuoteArg::PhpFunctionTail { .. } => {
            ArgKind::ParsedSplice
        }
        QuoteArg::ParsedBlock(_) => ArgKind::ParsedBlock,
        QuoteArg::ParsedSplice(_) => ArgKind::ParsedSplice,
        QuoteArg::Layout { .. } => ArgKind::ParsedSplice,
    }
}

fn fmt(src: &str) -> String {
    let ts: TokenStream = src.parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let (format, _args) = tokens_to_format(&tokens, MacroLang::Unaware)
        .unwrap()
        .into_parts();
    format
}

fn fmt_lang(src: &str, lang: MacroLang) -> String {
    let ts: TokenStream = src.parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let (format, _args) = tokens_to_format(&tokens, lang).unwrap().into_parts();
    format
}

fn flatten_layout_format(formatted: &FormattedCode) -> String {
    let mut out = String::new();
    let format = formatted.format();
    let args = formatted.args();
    let mut arg_index = 0usize;
    let mut chars = format.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '%'
            && let Some(&next) = chars.peek()
        {
            chars.next();
            match next {
                'W' => out.push(' '),
                'T' | 'N' | 'S' | 'V' | 'L' | 'R' => {
                    if let Some(QuoteArg::Layout { code, spec }) = args.get(arg_index) {
                        match spec {
                            LayoutPlan::Inline => out.push_str(&flatten_layout_format(code)),
                            LayoutPlan::Delimited(layout) => {
                                out.push_str(&layout.flat_prefix);
                                out.push_str(&flatten_layout_format(code));
                                out.push_str(&layout.flat_suffix);
                            }
                            LayoutPlan::HuggingChoice { open, close, .. } => {
                                out.push_str(open);
                                out.push_str(&flatten_layout_format(code));
                                out.push_str(close);
                            }
                            LayoutPlan::LuaHuggingCall => {
                                out.push('(');
                                out.push_str(&flatten_layout_format(code));
                                out.push(')');
                            }
                            LayoutPlan::AttachedEqualsRhs => {
                                out.push_str(" = ");
                                out.push_str(&flatten_layout_format(code));
                            }
                            LayoutPlan::JavaDelimited(kind) => {
                                let (open, close) = kind.delimiters();
                                out.push_str(open);
                                out.push_str(&flatten_layout_format(code));
                                out.push_str(close);
                            }
                            LayoutPlan::JavaAttachedAssignmentRhs { operator } => {
                                out.push(' ');
                                out.push_str(operator);
                                out.push(' ');
                                out.push_str(&flatten_layout_format(code));
                            }
                            LayoutPlan::KotlinSubscript => {
                                out.push('[');
                                out.push_str(&flatten_layout_format(code));
                                out.push(']');
                            }
                            LayoutPlan::KotlinAttachedEqualsRhs => {
                                out.push_str(" = ");
                                out.push_str(&flatten_layout_format(code));
                            }
                            LayoutPlan::KotlinCascadeBreakToTail => {
                                out.push_str(&flatten_layout_format(code));
                            }
                            LayoutPlan::ScalaDefnDelimited { open, close } => {
                                out.push_str(open);
                                out.push_str(&flatten_layout_format(code));
                                out.push_str(close);
                            }
                            LayoutPlan::ScalaAttachedOperatorRhs { operator } => {
                                out.push_str(operator);
                                out.push(' ');
                                out.push_str(&flatten_layout_format(code));
                            }
                            LayoutPlan::CSharpAttachedEqualsRhs
                            | LayoutPlan::CSharpAttachedEqualsNoInline => {
                                out.push_str(" = ");
                                out.push_str(&flatten_layout_format(code));
                            }
                            LayoutPlan::CSharpAttachedArrowRhs => {
                                out.push_str(" => ");
                                out.push_str(&flatten_layout_format(code));
                            }
                            LayoutPlan::CSharpHuggingCall => {
                                out.push('(');
                                out.push_str(&flatten_layout_format(code));
                                out.push(')');
                            }
                            LayoutPlan::CSharpCatchWhen => {
                                out.push(' ');
                                out.push_str(&flatten_layout_format(code));
                            }
                            LayoutPlan::CSharpAttachedInitializer { .. } => {
                                out.push_str(" { ");
                                out.push_str(&flatten_layout_format(code));
                                out.push_str(" }");
                            }
                            LayoutPlan::CSharpCascadeBreakToTail => {
                                out.push_str(&flatten_layout_format(code));
                            }
                            LayoutPlan::DartAttachedEqualsRhs
                            | LayoutPlan::DartAttachedBlockEqualsRhs => {
                                out.push_str(" = ");
                                out.push_str(&flatten_layout_format(code));
                            }
                            LayoutPlan::DartAttachedArrowRhs
                            | LayoutPlan::DartAttachedBlockArrowRhs => {
                                out.push_str(" => ");
                                out.push_str(&flatten_layout_format(code));
                            }
                            LayoutPlan::DartCascade { .. } => {
                                out.push_str(&flatten_layout_format(code));
                            }
                            LayoutPlan::ShellArray { .. } | LayoutPlan::PhpHuggingCall => {
                                out.push('(');
                                out.push_str(&flatten_layout_format(code));
                                out.push(')');
                            }
                            LayoutPlan::ShellCommandChain => {
                                out.push_str(&flatten_layout_format(code));
                            }
                            LayoutPlan::PhpAttachedEqualsRhs(_) => {
                                out.push_str(" = ");
                                out.push_str(&flatten_layout_format(code));
                            }
                            LayoutPlan::PhpAttachedMatchArrowRhs => {
                                out.push_str(" => ");
                                out.push_str(&flatten_layout_format(code));
                            }
                            LayoutPlan::PhpHeaderClause {
                                leading_keyword,
                                trailing_text,
                            } => {
                                out.push_str(leading_keyword);
                                out.push(' ');
                                out.push_str(&flatten_layout_format(code));
                                out.push_str(trailing_text);
                            }
                            LayoutPlan::OcamlCollection(kind) => {
                                let (open, close) = match kind {
                                    crate::ir::OcamlCollectionKindPlan::List => ("[ ", " ]"),
                                    crate::ir::OcamlCollectionKindPlan::Array => ("[| ", " |]"),
                                    crate::ir::OcamlCollectionKindPlan::Record => ("{ ", " }"),
                                };
                                out.push_str(open);
                                out.push_str(&flatten_layout_format(code));
                                out.push_str(close);
                            }
                            LayoutPlan::OcamlTuple => {
                                out.push('(');
                                out.push_str(&flatten_layout_format(code));
                                out.push(')');
                            }
                            LayoutPlan::OcamlConsistentGroup => {
                                out.push_str(&flatten_layout_format(code));
                            }
                            LayoutPlan::OcamlAttachedRhs(kind) => {
                                let (prefix, suffix) = match kind {
                                    crate::ir::OcamlAttachedRhsKindPlan::Equals => (" = ", ""),
                                    crate::ir::OcamlAttachedRhsKindPlan::EqualsWithIn => {
                                        (" = ", " in")
                                    }
                                    crate::ir::OcamlAttachedRhsKindPlan::Colon => (" : ", ""),
                                    crate::ir::OcamlAttachedRhsKindPlan::ConstructorArg => {
                                        (" ", "")
                                    }
                                };
                                out.push_str(prefix);
                                out.push_str(&flatten_layout_format(code));
                                out.push_str(suffix);
                            }
                            LayoutPlan::TabRow { .. } => {
                                out.push_str(&flatten_layout_format(code));
                            }
                        }
                    } else if let Some(QuoteArg::DartMixedParams {
                        positional,
                        optional,
                        open,
                        close,
                    }) = args.get(arg_index)
                    {
                        out.push('(');
                        out.push_str(&flatten_layout_format(positional));
                        out.push_str(", ");
                        out.push_str(open);
                        out.push_str(&flatten_layout_format(optional));
                        out.push_str(close);
                        out.push(')');
                    } else if let Some(QuoteArg::PhpFunctionTail {
                        params,
                        tail,
                        body_shape,
                        ..
                    }) = args.get(arg_index)
                    {
                        out.push('(');
                        out.push_str(&flatten_layout_format(params));
                        out.push(')');
                        out.push_str(&flatten_layout_format(tail));
                        match body_shape {
                            crate::ir::PhpFunctionBodyShapePlan::SignatureOnly => {}
                            crate::ir::PhpFunctionBodyShapePlan::EmptyBody => out.push_str(" {}"),
                            crate::ir::PhpFunctionBodyShapePlan::NonEmptyBody => {
                                out.push_str("\n{")
                            }
                        }
                    } else if let Some(QuoteArg::TabColumn { kind }) = args.get(arg_index) {
                        if *kind != TabColumnKindPlan::OptionalSpacer {
                            out.push(' ');
                        }
                    } else {
                        out.push('%');
                        out.push(next);
                    }
                    arg_index += 1;
                }
                other => {
                    out.push('%');
                    out.push(other);
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn fmt_flat_lang(src: &str, lang: MacroLang) -> String {
    let ts: TokenStream = src.parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let formatted = tokens_to_format(&tokens, lang).unwrap();
    flatten_layout_format(&formatted)
}

fn fmt_with_args(src: &str) -> (String, Vec<ArgKind>) {
    let ts: TokenStream = src.parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let (format, args) = tokens_to_format(&tokens, MacroLang::Unaware)
        .unwrap()
        .into_parts();
    let kinds: Vec<ArgKind> = args.iter().map(arg_kind).collect();
    (format, kinds)
}

fn fmt_err(src: &str) -> String {
    let ts: TokenStream = src.parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    match tokens_to_format(&tokens, MacroLang::Unaware) {
        Ok(_) => panic!("expected error for {src}"),
        Err(err) => err.to_string(),
    }
}

fn fmt_errors(src: &str) -> Vec<String> {
    let ts: TokenStream = src.parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    match tokens_to_format(&tokens, MacroLang::Unaware) {
        Ok(_) => panic!("expected errors for {src}"),
        Err(err) => err.into_iter().map(|error| error.to_string()).collect(),
    }
}

#[test]
fn python_equals_predicates_distinguish_keyword_defaults_and_operators() {
    let tokens: Vec<TokenTree> = "name = value"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    assert!(python_keyword_equals(&tokens, 1));
    assert!(python_default_equals(&tokens, 1));

    let tokens: Vec<TokenTree> = "name == value"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    assert!(!python_keyword_equals(&tokens, 1));

    let tokens: Vec<TokenTree> = "name != value"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    assert!(!python_keyword_equals(&tokens, 2));

    let tokens: Vec<TokenTree> = "name + value"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    assert!(!python_keyword_equals(&tokens, 1));

    let tokens: Vec<TokenTree> = "$N(name) = True"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    assert!(python_keyword_equals(&tokens, 3));

    let tokens: Vec<TokenTree> = "value: int = 1"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    assert!(!python_default_equals(&tokens, 3));
}

#[test]
fn simple_assignment() {
    assert_eq!(fmt("const x = 42"), "const x = 42");
}

#[test]
fn function_call() {
    assert_eq!(fmt("foo(x, y)"), "foo(x, y)");
}

#[test]
fn method_chain() {
    assert_eq!(fmt("a.b.c()"), "a.b.c()");
}

#[test]
fn generic_type() {
    assert_eq!(fmt("Vec<T>"), "Vec<T>");
}

#[test]
fn nested_generics() {
    assert_eq!(fmt("Map<String, Vec<T>>"), "Map<String, Vec<T>>");
}

#[test]
fn path_separator() {
    assert_eq!(fmt("std::mem::replace"), "std::mem::replace");
}

#[test]
fn percent_escaped() {
    assert_eq!(fmt("x % y"), "x %% y");
}

#[test]
fn interpolation_type() {
    let (format, kinds) = fmt_with_args("$T(user_type)");
    assert_eq!(format, "%T");
    assert_eq!(kinds.len(), 1);
    assert!(matches!(kinds[0], ArgKind::Type));
}

#[test]
fn interpolation_name() {
    let (format, kinds) = fmt_with_args("$N(field)");
    assert_eq!(format, "%N");
    assert!(matches!(kinds[0], ArgKind::Name));
}

#[test]
fn interpolation_string() {
    let (format, kinds) = fmt_with_args("$S(\"hello\")");
    assert_eq!(format, "%S");
    assert!(matches!(kinds[0], ArgKind::StringLit));
}

#[test]
fn interpolation_literal() {
    let (format, kinds) = fmt_with_args("$L(value)");
    assert_eq!(format, "%L");
    assert!(matches!(kinds[0], ArgKind::Literal));
}

#[test]
fn interpolation_code() {
    let (format, kinds) = fmt_with_args("$C(block)");
    assert_eq!(format, "%L");
    assert!(matches!(kinds[0], ArgKind::Code));
}

#[test]
fn specialized_arguments_derive_their_format_specifiers() {
    let (format, kinds) =
        fmt_with_args("$V(text) $comment(note) $join(\",\", values) $T_join(\" | \", types)");
    assert_eq!(format, "%V %R %L %L");
    assert_eq!(
        kinds,
        [
            ArgKind::VerbatimStr,
            ArgKind::Comment,
            ArgKind::Join,
            ArgKind::TypeJoin,
        ]
    );
}

#[test]
fn soft_break() {
    let format = fmt("$W");
    assert_eq!(format, "%W");
}

#[test]
fn dollar_escape() {
    let format = fmt("$$");
    assert_eq!(format, "$");
}

#[test]
fn mixed_interpolation_and_text() {
    let (format, kinds) = fmt_with_args("const x: $T(t) = $L(v)");
    assert_eq!(format, "const x: %T = %L");
    assert_eq!(kinds.len(), 2);
    assert!(matches!(kinds[0], ArgKind::Type));
    assert!(matches!(kinds[1], ArgKind::Literal));
}

#[test]
fn independent_interpolation_errors_are_combined() {
    let errors = fmt_errors("pair($L(let), $N(struct))");
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors[0].contains("invalid $L expression"), "{errors:?}");
    assert!(errors[1].contains("invalid $N expression"), "{errors:?}");
}

#[test]
fn delimited_unknown_marker_recovers_to_the_next_interpolation() {
    let errors = fmt_errors("$Bogus(value) $N(struct)");

    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(
        errors[0].contains("unknown interpolation kind"),
        "{errors:?}"
    );
    assert!(errors[1].contains("invalid $N expression"), "{errors:?}");
}

#[test]
fn join_argument_errors_are_combined() {
    let errors = fmt_errors("$join(let, struct)");
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors[0].contains("$join separator"), "{errors:?}");
    assert!(errors[1].contains("$join iterable"), "{errors:?}");
}

#[test]
fn arrow_no_space_between_parts() {
    let format = fmt("a -> b");
    assert_eq!(format, "a -> b");
}

#[test]
fn comma_no_space_before() {
    assert_eq!(fmt("(a, b, c)"), "(a, b, c)");
}

#[test]
fn ternary_colon_spaced() {
    assert_eq!(fmt("x ? a : b"), "x ? a : b");
}

#[test]
fn type_annotation_colon_no_space_before() {
    assert_eq!(fmt("name: String"), "name: String");
}

#[test]
fn prefix_operators() {
    assert_eq!(fmt("!x"), "!x");
    assert_eq!(fmt("~bits"), "~bits");
}

#[test]
fn array_index() {
    assert_eq!(fmt("arr[0]"), "arr[0]");
}

#[test]
fn comparison_operators() {
    assert_eq!(fmt("a === b"), "a === b");
    assert_eq!(fmt("a !== b"), "a !== b");
}

#[test]
fn return_keyword_spacing() {
    assert_eq!(fmt("return x"), "return x");
}

#[test]
fn if_with_parens() {
    assert_eq!(fmt("if (x > 0)"), "if (x > 0)");
}

#[test]
fn go_slice_type() {
    assert_eq!(fmt_lang("[]byte", MacroLang::Go), "[]byte");
}

#[test]
fn go_map_type() {
    assert_eq!(fmt_lang("map[string]int", MacroLang::Go), "map[string]int");
}

#[test]
fn ruby_symbol_colon_spacing() {
    // space before :, none after
    assert_eq!(
        fmt_lang("attr_reader :name", MacroLang::Ruby),
        "attr_reader :name"
    );
}

#[test]
fn inline_for_emits_parsed_splice() {
    let (format, kinds) = fmt_with_args("($for(x in items) { $N(*x) })");
    assert_eq!(format, "(%L)");
    assert_eq!(kinds.len(), 1);
    assert!(matches!(kinds[0], ArgKind::ParsedSplice));
}

#[test]
fn inline_for_mixed_with_literals() {
    let (format, kinds) = fmt_with_args("prefix $for(x in items) { $N(*x) } suffix");
    assert!(format.starts_with("prefix "));
    assert!(format.contains(" %L "));
    assert!(format.ends_with(" suffix"));
    assert!(matches!(kinds[0], ArgKind::ParsedSplice));
}

#[test]
fn inline_if_emits_parsed_splice() {
    let (format, kinds) = fmt_with_args("($if(cond) { a } $else { b })");
    assert_eq!(format, "(%L)");
    assert_eq!(kinds.len(), 1);
    assert!(matches!(kinds[0], ArgKind::ParsedSplice));
}

#[test]
fn inline_if_preserves_source_newline_before_next_inline_if() {
    let (format, kinds) = fmt_with_args("($if(a) { a }\n$if(b) { b })");
    assert_eq!(format, "(%L\n%L)");
    assert_eq!(kinds.len(), 2);
    assert!(matches!(kinds[0], ArgKind::ParsedSplice));
    assert!(matches!(kinds[1], ArgKind::ParsedSplice));
}

#[test]
fn inline_if_after_assignment_continuation_collapses_newline() {
    let (format, kinds) = fmt_with_args("value =\n  $if(flag) { enabled } $else { disabled }");
    assert_eq!(format, "value = %L");
    assert_eq!(kinds.len(), 1);
    assert!(matches!(kinds[0], ArgKind::ParsedSplice));
}

#[test]
fn inline_else_if_standalone_rejected() {
    let ts: TokenStream = "$else_if(cond) { body }".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let result = tokens_to_format(&tokens, MacroLang::Unaware);
    assert!(result.is_err());
}

#[test]
fn inline_else_standalone_rejected() {
    let ts: TokenStream = "$else { body }".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let result = tokens_to_format(&tokens, MacroLang::Unaware);
    assert!(result.is_err());
}

#[test]
fn inline_let_rejected() {
    let ts: TokenStream = "($let(x = 1))".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let result = tokens_to_format(&tokens, MacroLang::Unaware);
    assert!(result.is_err());
}

#[test]
fn inline_c_each_rejected() {
    let message = fmt_err("($C_each(blocks))");
    assert!(
        message.contains("$C_each() must appear at the start of a line"),
        "got: {message}"
    );
}

#[test]
fn inline_for_missing_body_rejected() {
    let message = fmt_err("($for(x in items))");
    assert!(
        message.contains("$for requires a brace body"),
        "got: {message}"
    );
}

#[test]
fn inline_if_empty_condition_rejected() {
    let message = fmt_err("($if() { body })");
    assert!(
        message.contains("$if condition cannot be empty"),
        "got: {message}"
    );
}

#[test]
fn inline_for_adjacent_to_prev_specifier() {
    // $T(type)$for(x in items) { $N(*x) } — no space between specifiers
    let ts: TokenStream = "$T(my_type)$for(x in items) { $N(*x) }".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let (format, args) = tokens_to_format(&tokens, MacroLang::Unaware)
        .unwrap()
        .into_parts();
    assert_eq!(format, "%T%L");
    assert_eq!(args.len(), 2);
    assert_eq!(arg_kind(&args[0]), ArgKind::Type);
    assert_eq!(arg_kind(&args[1]), ArgKind::ParsedSplice);
}

#[test]
fn blank_line_preserved_inside_parens() {
    // Blank line (double-newline gap) between tokens inside a group.
    let src = "(\nhello\n\nworld\n)";
    let ts: TokenStream = src.parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let (format, _) = tokens_to_format(&tokens, MacroLang::Unaware)
        .unwrap()
        .into_parts();
    // At minimum, the format should separate hello and world
    assert!(format.contains("hello"), "format: {format:?}");
    assert!(format.contains("world"), "format: {format:?}");
}

#[test]
fn blank_line_preserved_before_inline_for() {
    // Newline between `[` and `$for` in a multiline array literal.
    let (format, _) = fmt_with_args("[\n$for(x in items) { $L(*x), }]");
    // The inline $for handler processes the tokens; verify format structure.
    assert!(
        format.contains("[") && format.contains("%L"),
        "format: {format:?}"
    );
}

#[test]
fn no_blank_line_for_same_line() {
    let (format, _) = fmt_with_args("(hello world)");
    assert!(!format.contains('\n'), "no newline expected: {format:?}");
}

#[test]
fn postfix_question_does_not_switch_following_colon_to_ternary() {
    assert_eq!(
        fmt_flat_lang("fun foo(x: Int?, y: String)", MacroLang::Kotlin),
        "fun foo(x: Int?, y: String)"
    );
    assert_eq!(
        fmt_flat_lang("function foo(?User $$a): string", MacroLang::Php),
        "function foo(?User $a): string"
    );
    assert_eq!(
        fmt_flat_lang("function f(x = a ?? b, y: string)", MacroLang::TypeScript),
        "function f(x = a ?? b, y: string)"
    );
    assert_eq!(
        fmt_flat_lang("fn foo<T: ?Sized, U: Clone>()", MacroLang::Rust),
        "fn foo<T: ? Sized, U: Clone>()"
    );
}

#[test]
fn postfix_decrement_and_generic_arrows_format_cleanly() {
    assert_eq!(fmt_lang("a-- > 0", MacroLang::JavaScript), "a-- > 0");
    assert_eq!(fmt_lang("a-- - 1", MacroLang::JavaScript), "a-- - 1");
    assert_eq!(fmt_lang("self.0? - 1", MacroLang::Rust), "self.0? - 1");
    assert_eq!(
        fmt_lang("Box<fn() -> T>", MacroLang::Rust),
        "Box<fn() -> T>"
    );
    assert_eq!(
        fmt_flat_lang("Record<string, () => boolean>", MacroLang::TypeScript),
        "Record<string, () => boolean>"
    );
    assert_eq!(
        fmt_flat_lang("EnableIf<N >= 0, int>", MacroLang::Cpp),
        "EnableIf<N >= 0, int>"
    );
    assert_eq!(
        fmt_flat_lang("type Foo<T>=Bar<T>", MacroLang::TypeScript),
        "type Foo<T> = Bar<T>"
    );
    assert_eq!(
        fmt_flat_lang("let x: Map<K, Vec<V>>=m", MacroLang::Rust),
        "let x: Map<K, Vec<V>> = m"
    );
    assert_eq!(
        fmt_lang("std::vector<int>* p", MacroLang::Cpp),
        "std::vector<int>* p"
    );
    assert_eq!(
        fmt_lang("std::vector<int>& r", MacroLang::Cpp),
        "std::vector<int>& r"
    );
    assert_eq!(fmt_lang("Foo<A >> 1>", MacroLang::Cpp), "Foo<A >> 1>");
    assert_eq!(fmt_lang("Foo<A >>= 1>", MacroLang::Cpp), "Foo<A >>= 1>");
    assert_eq!(fmt_lang("a?? - 1", MacroLang::Rust), "a?? - 1");
    assert_eq!(fmt_lang("x??y", MacroLang::TypeScript), "x ?? y");
    assert_eq!(fmt_lang("x??=1", MacroLang::TypeScript), "x ??= 1");
    assert_eq!(fmt_lang("x?-1 : 2", MacroLang::TypeScript), "x ? -1 : 2");
    assert_eq!(fmt_lang("x?!a : b", MacroLang::TypeScript), "x ? !a : b");
    assert_eq!(fmt_lang("x ?-1 : 2", MacroLang::TypeScript), "x ? -1 : 2");
    assert_eq!(
        fmt_lang("case int? x: break;", MacroLang::CSharp),
        "case int? x: break;"
    );
    assert_eq!(
        fmt_flat_lang("val x: Int?=a ? b : c", MacroLang::Kotlin),
        "val x: Int? = a ? b : c"
    );
    assert_eq!(
        fmt_lang("x?a+=1 : b", MacroLang::TypeScript),
        "x ? a += 1 : b"
    );
    assert_eq!(
        fmt_lang("x?a=1 : b", MacroLang::TypeScript),
        "x ? a = 1 : b"
    );
    assert_eq!(
        fmt_lang("x?a??=1 : b", MacroLang::TypeScript),
        "x ? a ??= 1 : b"
    );
    assert_eq!(
        fmt_flat_lang(
            "type X = Box<T extends Foo?Bar<T> : Baz>",
            MacroLang::TypeScript
        ),
        "type X = Box<T extends Foo ? Bar<T> : Baz>"
    );
}

#[test]
fn python_comprehension_ternary_emits_single_soft_breaks() {
    let ts: TokenStream = "[a if cond else b for x in xs]".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let formatted = tokens_to_format(&tokens, MacroLang::Python).unwrap();
    let [QuoteArg::Layout { code, .. }] = formatted.args() else {
        panic!("expected single layout argument");
    };
    assert_eq!(code.format(), "a%Wif cond%Welse b%Wfor x in xs");
}

#[test]
fn python_decorator_keyword_args_have_no_spaces_around_equals() {
    let ts: TokenStream = "@dataclass(frozen=True, slots=True)".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let formatted = tokens_to_format(&tokens, MacroLang::Python).unwrap();
    let [QuoteArg::Layout { code, .. }] = formatted.args() else {
        panic!("expected single layout argument");
    };
    assert_eq!(code.format(), "frozen=True,%Wslots=True");
}

#[test]
fn multiline_interpolations_do_not_insert_spurious_blank_lines() {
    for src in [
        "[\n$T(\n    ty\n),\nnext\n]",
        "[\n$join(\n    \", \",\n    items\n),\nnext\n]",
        "[\n$T_join(\n    \" | \",\n    types\n),\nnext\n]",
        "[\n$for(x in items) {\n    $N(x),\n}\nnext\n]",
        "[\n$if(flag) {\n    a,\n}\nnext\n]",
    ] {
        let (format, _) = fmt_with_args(src);
        assert!(
            !format.contains('\n'),
            "unexpected spurious newline in {format:?} for {src:?}"
        );
    }

    let (with_blank, _) = fmt_with_args("[\n$T(\n    ty\n),\n\nnext\n]");
    assert_eq!(
        with_blank.matches('\n').count(),
        1,
        "expected genuine blank line to be preserved: {with_blank:?}"
    );

    assert_eq!(fmt("a $> b $<"), "a%> b%<");
    assert_eq!(fmt("[\na $>\nb $<\n]"), "[a%> b%<]");
}

#[test]
fn early_return_format_errors_preserve_prior_accumulated_errors() {
    let cases = [
        ("$L(let) $", "unexpected `$` at end of input"),
        (
            "$L(let) $C_each(xs)",
            "$C_each() must appear at the start of a line",
        ),
        ("$L(let) $for", "$for requires a parenthesized pattern"),
        ("$L(let) $for(x in xs)", "$for requires a brace body"),
        ("$L(let) $if", "$if requires a parenthesized condition"),
        ("$L(let) $if(cond)", "$if requires a brace body"),
        (
            "$L(let) $else { a }",
            "$else_if/$else must immediately follow",
        ),
        (
            "$L(let) $let(x = 1);",
            "$let must appear at the start of a line",
        ),
        (
            "$L(let) $T_join",
            "$T_join requires parenthesized arguments",
        ),
        (
            "$L(let) $T_join x",
            "$T_join requires parenthesized arguments",
        ),
        ("$L(let) $join", "$join requires parenthesized arguments"),
        ("$L(let) $join x", "$join requires parenthesized arguments"),
        ("$L(let) $N", "$N requires a parenthesized expression"),
        ("$L(let) $N x", "$N requires a parenthesized expression"),
        ("$L(let) $Bogus", "unknown interpolation kind"),
        ("$L(let) $!", "expected interpolation kind after `$`"),
    ];
    for (src, second_expected) in cases {
        let errors = fmt_errors(src);
        assert_eq!(errors.len(), 2, "for {src:?}, got {errors:?}");
        assert!(
            errors[0].contains("invalid $L expression"),
            "missing prior error for {src:?}: {errors:?}"
        );
        assert!(
            errors[1].contains(second_expected),
            "missing fatal error {second_expected:?} for {src:?}: {errors:?}"
        );
    }
}

#[test]
fn python_layout_group_errors_combine_with_surrounding_errors() {
    let ts: TokenStream = "$T(let) + call($L(match)) + $N(struct)".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let err = match tokens_to_format(&tokens, MacroLang::Python) {
        Ok(_) => panic!("expected combined errors"),
        Err(err) => err,
    };
    let errors: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(errors.len(), 3, "{errors:?}");
    assert!(errors[0].contains("invalid $T expression"), "{errors:?}");
    assert!(errors[1].contains("invalid $L expression"), "{errors:?}");
    assert!(errors[2].contains("invalid $N expression"), "{errors:?}");
}

#[test]
fn python_expression_branches_combine_multiple_interpolation_errors() {
    for src in [
        "x = $L(let) if cond else $N(struct)",
        "$N(let) = a if cond else $L(struct)",
        "raise $L(let) if cond else err from $N(struct)",
        "call($L(let) if cond else a, $N(struct))",
        "[$L(let) if cond else a for x in $N(struct)]",
    ] {
        let ts: TokenStream = src.parse().unwrap();
        let tokens: Vec<TokenTree> = ts.into_iter().collect();
        let err = match tokens_to_format(&tokens, MacroLang::Python) {
            Ok(_) => panic!("expected combined errors for {src}"),
            Err(err) => err,
        };
        let errors: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
        assert_eq!(errors.len(), 2, "for {src:?}, got {errors:?}");
        assert!(
            errors[0].contains("invalid $L expression")
                || errors[0].contains("invalid $N expression"),
            "for {src:?}, got {errors:?}"
        );
        assert!(
            errors[1].contains("invalid $L expression")
                || errors[1].contains("invalid $N expression"),
            "for {src:?}, got {errors:?}"
        );
    }
}

#[test]
fn generic_close_adjacent_interpolations_keep_tight_spacing_across_languages() {
    for lang in [
        MacroLang::TypeScript,
        MacroLang::Rust,
        MacroLang::Java,
        MacroLang::CSharp,
        MacroLang::Cpp,
        MacroLang::Kotlin,
        MacroLang::Swift,
        MacroLang::Dart,
        MacroLang::Unaware,
    ] {
        assert_eq!(
            fmt_flat_lang(r#"A<unknown>$L("[]")"#, lang),
            "A<unknown>%L",
            "adjacent $L after GenericClose in {lang:?}"
        );
        assert_eq!(
            fmt_flat_lang("A<unknown>$C(suffix)", lang),
            "A<unknown>%L",
            "adjacent $C after GenericClose in {lang:?}"
        );
        assert_eq!(
            fmt_flat_lang(r#"A<$T(inner)>$L(" & ")$T(rhs)"#, lang),
            "A<%T>%L%T",
            "adjacent generic suffix chain in {lang:?}"
        );
        assert_eq!(
            fmt_flat_lang(r#"A<unknown> $L("[]")"#, lang),
            "A<unknown> %L",
            "explicit space before $L preserved in {lang:?}"
        );
        assert_eq!(
            fmt_flat_lang("A<unknown>$+ = B", lang),
            "A<unknown> = B",
            "line continuation after GenericClose keeps operator space in {lang:?}"
        );
        assert_eq!(
            fmt_flat_lang("A<unknown>$for(x in xs) { $N(*x) }", lang),
            "A<unknown>%L",
            "adjacent inline $for after GenericClose in {lang:?}"
        );
        assert_eq!(
            fmt_flat_lang("A<unknown>$if(cond) { [] }", lang),
            "A<unknown>%L",
            "adjacent inline $if after GenericClose in {lang:?}"
        );
        assert_eq!(
            fmt_flat_lang("A<unknown>$$", lang),
            "A<unknown>$",
            "adjacent $$ after GenericClose in {lang:?}"
        );
    }
}

#[test]
fn postfix_question_adjacent_interpolations_and_suffixes_stay_tight() {
    for lang in [
        MacroLang::TypeScript,
        MacroLang::CSharp,
        MacroLang::Kotlin,
        MacroLang::Swift,
        MacroLang::Dart,
        MacroLang::Rust,
    ] {
        assert_eq!(
            fmt_lang(r#"Int?$L("[]")"#, lang),
            "Int?%L",
            "adjacent $L after PostfixQuestion in {lang:?}"
        );
        assert_eq!(
            fmt_flat_lang("List<Int>?$C(suffix)", lang),
            "List<Int>?%L",
            "adjacent $C after generic PostfixQuestion in {lang:?}"
        );
        assert_eq!(
            fmt_lang(r#"Int? $L("[]")"#, lang),
            "Int? %L",
            "explicit space after PostfixQuestion preserved in {lang:?}"
        );
        assert_eq!(
            fmt_lang("Int?[]", lang),
            "Int?[]",
            "adjacent brackets after PostfixQuestion in {lang:?}"
        );
    }

    assert_eq!(
        fmt_lang(r#"foo()?$L(".bar()")"#, MacroLang::Rust),
        "foo()?%L"
    );
    assert_eq!(fmt_lang("foo()?()", MacroLang::Rust), "foo()?()");
    assert_eq!(fmt_lang("foo()?[0]", MacroLang::Rust), "foo()?[0]");
    assert_eq!(
        fmt_flat_lang("x?[0] : y", MacroLang::TypeScript),
        "x ? [0] : y"
    );
}

#[test]
fn nullable_prefix_with_interpolation_in_php_and_ocaml_stays_tight() {
    assert_eq!(
        fmt_flat_lang("function foo(?$T(user) $$a): string", MacroLang::Php),
        "function foo(?%T $a): string"
    );
    assert_eq!(
        fmt_flat_lang("function findUser(int $$id): ?$T(user)", MacroLang::Php),
        "function findUser(int $id): ?%T"
    );
    assert_eq!(
        fmt_flat_lang("public ?$T(user) $$u;", MacroLang::Php),
        "public ?%T $u;"
    );
    assert_eq!(
        fmt_flat_lang("foo(a: ?$T(user), b: int)", MacroLang::Php),
        "foo(a: ?%T, b: int)"
    );
    assert_eq!(
        fmt_flat_lang("let f ?$N(label) x = x", MacroLang::OCaml),
        "let f ?%N x = x"
    );
    assert_eq!(
        fmt_lang(r#"$$x = $$cond ? $L("a") : $L("b")"#, MacroLang::Php),
        "$x = $cond ? %L : %L"
    );
}

#[test]
fn binary_operators_after_generic_close_preserve_spaces() {
    assert_eq!(
        fmt_lang("type X = A<unknown> & B", MacroLang::TypeScript),
        "type X = A<unknown> & B"
    );
    assert_eq!(
        fmt_lang("type X = A<$T(inner)> & $T(rhs)", MacroLang::TypeScript),
        "type X = A<%T> & %T"
    );
    assert_eq!(
        fmt_lang("type X = A<unknown>&B", MacroLang::TypeScript),
        "type X = A<unknown> & B"
    );
    assert_eq!(
        fmt_flat_lang(
            "class Foo<T extends Comparable<T> & Serializable>",
            MacroLang::Java
        ),
        "class Foo<T extends Comparable<T> & Serializable>"
    );
    assert_eq!(fmt_lang("Foo<T> - 1", MacroLang::Rust), "Foo<T> - 1");
    assert_eq!(fmt_lang("Foo<T> * 2", MacroLang::Rust), "Foo<T> * 2");
}

#[test]
fn unary_and_postfix_bang_spacing_across_languages() {
    // Unary `!` after keywords keeps leading space; non-shell `! flag` stays tight after `!`.
    assert_eq!(fmt_lang("if !flag", MacroLang::TypeScript), "if !flag");
    assert_eq!(fmt_lang("if ! flag", MacroLang::TypeScript), "if !flag");
    assert_eq!(fmt_lang("if ! flag", MacroLang::Rust), "if !flag");
    assert_eq!(fmt_lang("return !flag;", MacroLang::Rust), "return !flag;");
    assert_eq!(
        fmt_lang("while !done", MacroLang::JavaScript),
        "while !done"
    );
    assert_eq!(fmt_lang("await !p", MacroLang::TypeScript), "await !p");
    assert_eq!(fmt_lang("throw !e", MacroLang::TypeScript), "throw !e");
    assert_eq!(fmt_lang("assert !ok;", MacroLang::Java), "assert !ok;");
    assert_eq!(fmt_lang("then ! cmd", MacroLang::Bash), "then ! cmd");
    assert_eq!(fmt_lang("then !cmd", MacroLang::Bash), "then !cmd");
    assert_eq!(fmt_lang("! cmd", MacroLang::Bash), "! cmd");
    assert_eq!(fmt_lang("!cmd", MacroLang::Bash), "!cmd");
    assert_eq!(
        fmt_lang("if ! grep -q foo bar", MacroLang::Bash),
        "if ! grep -q foo bar"
    );
    assert_eq!(fmt_lang("if ! cmd", MacroLang::Zsh), "if ! cmd");
    assert_eq!(fmt_lang("[ ! -f foo ]", MacroLang::Bash), "[ ! -f foo ]");
    assert_eq!(
        fmt_lang("[[ ! -f foo ]]", MacroLang::Bash),
        "[[ ! -f foo ]]"
    );
    assert_eq!(fmt_lang("$$(( !flag ))", MacroLang::Bash), "$((!flag))");
    assert_eq!(
        fmt_lang("#!/usr/bin/env bash", MacroLang::Bash),
        "#!/usr/bin/env bash"
    );
    assert_eq!(fmt_lang("$${!var}", MacroLang::Bash), "${!var}");

    // Postfix `!` and macro `!` preserve tight leading spacing and proper trailing spacing.
    assert_eq!(
        fmt_flat_lang("try! decode(data)", MacroLang::Swift),
        "try! decode(data)"
    );
    assert_eq!(
        fmt_flat_lang("obj as! User", MacroLang::Swift),
        "obj as! User"
    );
    assert_eq!(
        fmt_flat_lang("let s: String! = nil", MacroLang::Swift),
        "let s: String! = nil"
    );
    assert_eq!(
        fmt_flat_lang("List<String!>", MacroLang::Swift),
        "List<String!>"
    );
    assert_eq!(
        fmt_flat_lang("Array<String>! = nil", MacroLang::Swift),
        "Array<String>! = nil"
    );
    assert_eq!(
        fmt_lang("ref!.current", MacroLang::TypeScript),
        "ref!.current"
    );
    assert_eq!(fmt_lang("val!.foo", MacroLang::TypeScript), "val!.foo");
    assert_eq!(fmt_lang("foo()!.bar", MacroLang::TypeScript), "foo()!.bar");
    assert_eq!(fmt_lang("arr[0]!", MacroLang::TypeScript), "arr[0]!");
    assert_eq!(fmt_lang("foo!.bar", MacroLang::TypeScript), "foo!.bar");
    assert_eq!(fmt_lang("foo!;", MacroLang::TypeScript), "foo!;");
    assert_eq!(
        fmt_lang("name!: string;", MacroLang::TypeScript),
        "name!: string;"
    );
    assert_eq!(fmt_lang("foo! + 1", MacroLang::TypeScript), "foo! + 1");
    assert_eq!(fmt_lang("foo! - 1", MacroLang::TypeScript), "foo! - 1");
    assert_eq!(fmt_lang("foo! * 2", MacroLang::TypeScript), "foo! * 2");
    assert_eq!(
        fmt_lang("foo! & mask", MacroLang::TypeScript),
        "foo! & mask"
    );
    assert_eq!(
        fmt_lang("foo! as number", MacroLang::TypeScript),
        "foo! as number"
    );
    assert_eq!(fmt_lang("x ? a! : b", MacroLang::TypeScript), "x ? a! : b");
    assert_eq!(
        fmt_lang("macro_rules! foo {}", MacroLang::Rust),
        "macro_rules! foo {}"
    );
    assert_eq!(fmt_lang("println!()", MacroLang::Rust), "println!()");
    assert_eq!(fmt_flat_lang("vec![1, 2]", MacroLang::Rust), "vec![1, 2]");
    assert_eq!(fmt_lang("println!{}", MacroLang::Rust), "println!{}");
    assert_eq!(fmt_lang("println! {}", MacroLang::Rust), "println! {}");
    assert_eq!(
        fmt_lang(r#"println!$L("()")"#, MacroLang::Rust),
        "println!%L"
    );
    assert_eq!(
        fmt_lang(r#"println! $L("()")"#, MacroLang::Rust),
        "println! %L"
    );
    assert_eq!(fmt_lang("foo!$+ + 1", MacroLang::TypeScript), "foo! + 1");

    // Compound operators stay intact.
    assert_eq!(fmt_lang("a!=b", MacroLang::TypeScript), "a != b");
    assert_eq!(fmt_lang("a!==b", MacroLang::TypeScript), "a !== b");
    assert_eq!(fmt_lang("a!~b", MacroLang::Ruby), "a !~ b");
    assert_eq!(
        fmt_lang("name!!.length", MacroLang::Kotlin),
        "name!!.length"
    );
    assert_eq!(fmt_lang("x!! + 1", MacroLang::Kotlin), "x!! + 1");
    assert_eq!(fmt_lang("x!! as Int", MacroLang::Kotlin), "x!! as Int");
    assert_eq!(
        fmt_flat_lang("foo()!!.bar", MacroLang::Kotlin),
        "foo()!!.bar"
    );
}

#[test]
fn colon_contexts_path_sep_walrus_for_range_and_nested_ternaries() {
    assert_eq!(
        fmt_flat_lang("x ? std::min(a, b) : std::max(a, b)", MacroLang::Cpp),
        "x ? std::min(a, b) : std::max(a, b)"
    );
    assert_eq!(
        fmt_lang("x ? ::foo() : ::bar()", MacroLang::Cpp),
        "x ? ::foo() : ::bar()"
    );
    assert_eq!(
        fmt_lang("for (std::string s : items)", MacroLang::Cpp),
        "for (std::string s : items)"
    );
    assert_eq!(
        fmt_lang("$$x ? Foo::bar() : Baz::qux()", MacroLang::Php),
        "$x ? Foo::bar() : Baz::qux()"
    );
    for lang in [MacroLang::Bash, MacroLang::Zsh] {
        assert_eq!(fmt_lang("foo::bar", lang), "foo::bar", "for {lang:?}");
    }
    assert_eq!(fmt_lang("foo::bar", MacroLang::OCaml), "foo :: bar");
    assert_eq!(
        fmt_flat_lang("let x = foo::bar : int", MacroLang::OCaml),
        "let x = foo :: bar : int"
    );

    // Nested and compact ternaries.
    assert_eq!(fmt_lang("x?a:b", MacroLang::TypeScript), "x ? a : b");
    assert_eq!(
        fmt_lang("a ? b ? 1 : 2 : 3", MacroLang::TypeScript),
        "a ? b ? 1 : 2 : 3"
    );
    assert_eq!(
        fmt_lang("a?b?1:2:3", MacroLang::TypeScript),
        "a ? b ? 1 : 2 : 3"
    );
    assert_eq!(
        fmt_lang("x?Foo::bar:Baz::qux", MacroLang::Cpp),
        "x ? Foo::bar : Baz::qux"
    );
    assert_eq!(
        fmt_flat_lang("std::map<int, int>", MacroLang::Cpp),
        "std::map<int, int>"
    );
    assert_eq!(
        fmt_flat_lang("std::map <int, int>", MacroLang::Cpp),
        "std::map<int, int>"
    );
    assert_eq!(
        fmt_lang("cond ? obj:method() : other", MacroLang::Lua),
        "cond ? obj:method() : other"
    );
    assert_eq!(fmt_lang("a ? b ?: c : d", MacroLang::Php), "a ? b ?: c : d");
    assert_eq!(
        fmt_flat_lang("cond ? (x: number) => x : y", MacroLang::TypeScript),
        "cond ? (x: number) => x : y"
    );
    assert_eq!(
        fmt_flat_lang("cond ? { a: 1 } : { b: 2 }", MacroLang::TypeScript),
        "cond ? { a: 1 } : { b: 2 }"
    );
    assert_eq!(
        fmt_lang("cond ? (a ? 1 : 2) : (b ? 3 : 4)", MacroLang::TypeScript),
        "cond ? (a ? 1 : 2) : (b ? 3 : 4)"
    );
    assert_eq!(
        fmt_lang("a ? b := 1 : 2", MacroLang::Unaware),
        "a ? b := 1 : 2"
    );
    assert_eq!(
        fmt_lang("a ? b; c: number", MacroLang::TypeScript),
        "a ? b; c: number"
    );
    assert_eq!(
        fmt_lang("a ? b : c; d: number", MacroLang::TypeScript),
        "a ? b : c; d: number"
    );
    for (src, expected_inner) in [
        ("items[start:stop]", "start:stop"),
        ("items[i := 0]", "i := 0"),
        ("items[i := 0 : j := 1]", "i := 0:j := 1"),
    ] {
        let ts: TokenStream = src.parse().unwrap();
        let tokens: Vec<TokenTree> = ts.into_iter().collect();
        let formatted = tokens_to_format(&tokens, MacroLang::Python).unwrap();
        assert!(
            matches!(formatted.args(), [QuoteArg::Layout { code, .. }] if code.format() == expected_inner),
            "expected layout {expected_inner:?} for {src} (format: {:?})",
            formatted.format()
        );
    }
}

#[test]
fn nullable_prefix_preserves_leading_space_in_php_and_ocaml() {
    assert_eq!(
        fmt_lang("public ?User $$user;", MacroLang::Php),
        "public ?User $user;"
    );
    assert_eq!(
        fmt_flat_lang("function foo(int $$x, ?User $$y)", MacroLang::Php),
        "function foo(int $x, ?User $y)"
    );
    assert_eq!(fmt_lang("(?User)", MacroLang::Php), "(?User)");
    assert_eq!(
        fmt_flat_lang("function findUser(int $$id): ?User", MacroLang::Php),
        "function findUser(int $id): ?User"
    );
    assert_eq!(
        fmt_flat_lang("let f ?label x = x", MacroLang::OCaml),
        "let f ?label x = x"
    );
}

#[test]
fn ruby_symbol_interpolation_spacing() {
    assert_eq!(
        fmt_lang("attr_reader :$N(sym)", MacroLang::Ruby),
        "attr_reader :%N"
    );
    assert_eq!(
        fmt_flat_lang("[:$N(a), :$N(b)]", MacroLang::Ruby),
        "[:%N, :%N]"
    );
    assert_eq!(
        fmt_flat_lang("{ key:$N(val) }", MacroLang::Ruby),
        "{key: %N}"
    );
    assert_eq!(
        fmt_flat_lang("{ key: :$N(val) }", MacroLang::Ruby),
        "{key: :%N}"
    );
    assert_eq!(fmt_lang("Foo::$N(bar)", MacroLang::Ruby), "Foo::%N");
    assert_eq!(
        fmt_lang("cond ? :$N(a) : :$N(b)", MacroLang::Ruby),
        "cond ? :%N : :%N"
    );
    assert_eq!(fmt_lang(r#"a :$comment("x")"#, MacroLang::Ruby), "a:%L");
}

#[test]
fn cast_unary_bang_shell_words_swift_try_neg_and_non_ternary_question_boundaries() {
    // Casts and parenthesized conditions keep unary `!` attached to its operand.
    assert_eq!(fmt_lang("(bool)!x", MacroLang::C), "(bool)!x");
    assert_eq!(fmt_lang("(int)!0", MacroLang::Cpp), "(int)!0");
    assert_eq!(fmt_lang("(boolean)!ok", MacroLang::Java), "(boolean)!ok");
    assert_eq!(fmt_lang("if(a)!b", MacroLang::TypeScript), "if (a)!b");
    assert_eq!(
        fmt_lang("(a ?? b)! + 1", MacroLang::TypeScript),
        "(a ?? b)! + 1"
    );
    assert_eq!(
        fmt_lang("(a ?? b)! as number", MacroLang::TypeScript),
        "(a ?? b)! as number"
    );
    assert_eq!(fmt_lang("foo()!()", MacroLang::TypeScript), "foo()!()");
    assert_eq!(fmt_lang("foo()![0]", MacroLang::TypeScript), "foo()![0]");

    // Swift `try! -(a + b)` keeps unary minus tight while postfix `!` keeps binary subtraction spaced.
    assert_eq!(fmt_lang("try! -(a + b)", MacroLang::Swift), "try! -(a + b)");
    assert_eq!(
        fmt_lang("foo! - (a + b)", MacroLang::TypeScript),
        "foo! - (a + b)"
    );

    // Shell words containing `!` stay unsplit, while space-separated `!` keeps trailing space.
    for lang in [MacroLang::Bash, MacroLang::Zsh] {
        assert_eq!(fmt_lang("sed s!foo!bar!g", lang), "sed s!foo!bar!g");
        assert_eq!(fmt_lang("echo a!b", lang), "echo a!b");
        assert_eq!(fmt_lang("echo foo!-bar", lang), "echo foo!-bar");
        assert_eq!(fmt_lang("echo foo! bar", lang), "echo foo! bar");
        assert_eq!(fmt_lang("echo foo!", lang), "echo foo!");
        assert_eq!(fmt_lang("echo $$! done", lang), "echo $! done");
    }

    // OCaml optional arguments and Haskell implicit params do not leak ternary depth.
    assert_eq!(
        fmt_flat_lang("let f ?(x = 1) ~y:z = x", MacroLang::OCaml),
        "let f ?(x = 1) ~y:z = x"
    );
    assert_eq!(
        fmt_flat_lang("val f : ?$N(label):int -> int", MacroLang::OCaml),
        "val f : ?%N:int -> int"
    );
    assert_eq!(
        fmt_flat_lang("val f : ?label:int -> int", MacroLang::OCaml),
        "val f : ?label:int -> int"
    );
    assert_eq!(fmt_lang("f ?x = a:bs", MacroLang::Haskell), "f ? x = a:bs");

    // PHP compact ternaries and nullsafe `?->` inside ternaries.
    assert_eq!(fmt_lang("$$x ?a : b", MacroLang::Php), "$x ? a : b");
    assert_eq!(fmt_lang("$$x?a:b", MacroLang::Php), "$x ? a : b");
    assert_eq!(
        fmt_lang("$$x ?Foo::bar() : Baz::qux()", MacroLang::Php),
        "$x ? Foo::bar() : Baz::qux()"
    );
    assert_eq!(
        fmt_flat_lang("foo(res: $$x ? $$a?->b() : $$c, next: 1)", MacroLang::Php),
        "foo(res: $x ? $a?->b() : $c, next: 1)"
    );
    assert_eq!(
        fmt_flat_lang("$$x?$$a?->b() : $$c", MacroLang::Php),
        "$x ? $a?->b() : $c"
    );
    assert_eq!(
        fmt_flat_lang("$$x?$$a?->b:c", MacroLang::Php),
        "$x ? $a?->b : c"
    );

    // Java generic wildcards (including comma-separated) do not leak ternary depth.
    assert_eq!(
        fmt_flat_lang(
            "case Foo f when f instanceof List<?> ? true : false:",
            MacroLang::Java
        ),
        "case Foo f when f instanceof List<?> ? true : false:"
    );
    assert_eq!(
        fmt_flat_lang("case List<? extends Foo> x:", MacroLang::Java),
        "case List<? extends Foo> x:"
    );
    assert_eq!(
        fmt_flat_lang("case Map<? super A, ? extends B> m:", MacroLang::Java),
        "case Map<? super A, ? extends B> m:"
    );
    assert_eq!(
        fmt_flat_lang("case Map<?, String> m:", MacroLang::Java),
        "case Map<?, String> m:"
    );
    assert_eq!(
        fmt_flat_lang("case Map<?, ?> m:", MacroLang::Java),
        "case Map<?, ?> m:"
    );
    assert_eq!(
        fmt_lang("cond ? super.foo() : other", MacroLang::Java),
        "cond ? super.foo() : other"
    );

    // Ruby predicate methods keep tight `?` and do not leak ternary depth onto following keyword args.
    assert_eq!(
        fmt_flat_lang("foo(res: x.empty? ? a : b, next: 1)", MacroLang::Ruby),
        "foo(res: x.empty? ? a : b, next: 1)"
    );
    assert_eq!(
        fmt_flat_lang("foo(x.empty?, y.nil?, a: 1, b: 2)", MacroLang::Ruby),
        "foo(x.empty?, y.nil?, a: 1, b: 2)"
    );
    assert_eq!(
        fmt_flat_lang(
            "foo(status: items.empty? ? :none : :some, limit: 10)",
            MacroLang::Ruby
        ),
        "foo(status: items.empty? ? :none : :some, limit: 10)"
    );
    assert_eq!(
        fmt_flat_lang(
            "foo(status: items.empty? ? :$N(a) : :$N(b), limit: 10)",
            MacroLang::Ruby
        ),
        "foo(status: items.empty? ? :%N : :%N, limit: 10)"
    );
    assert_eq!(
        fmt_flat_lang("foo(x.empty? && status == :ok, limit: 10)", MacroLang::Ruby),
        "foo(x.empty? && status == :ok, limit: 10)"
    );
    assert_eq!(
        fmt_flat_lang("foo(x.empty? or status == :ok, limit: 10)", MacroLang::Ruby),
        "foo(x.empty? or status == :ok, limit: 10)"
    );
    assert_eq!(
        fmt_flat_lang(
            "foo(status: items.include?(x) ? :none : :some, limit: 10)",
            MacroLang::Ruby
        ),
        "foo(status: items.include?(x) ? :none : :some, limit: 10)"
    );
    assert_eq!(
        fmt_flat_lang(
            "foo(status: items.include?(x) ? :$N(a) : :$N(b), limit: 10)",
            MacroLang::Ruby
        ),
        "foo(status: items.include?(x) ? :%N : :%N, limit: 10)"
    );
    assert_eq!(
        fmt_flat_lang(
            "foo(x.is_a?(String) && status == :ok, limit: 10)",
            MacroLang::Ruby
        ),
        "foo(x.is_a?(String) && status == :ok, limit: 10)"
    );
    assert_eq!(
        fmt_flat_lang(
            "foo(items.include?(x) or status == :ok, limit: 10)",
            MacroLang::Ruby
        ),
        "foo(items.include?(x) or status == :ok, limit: 10)"
    );
    assert_eq!(fmt_lang("a?b:c", MacroLang::Ruby), "a ? b : c");
    assert_eq!(fmt_lang("a ? (x) : b", MacroLang::Ruby), "a ? (x) : b");
    assert_eq!(fmt_lang("a ? b : c", MacroLang::Ruby), "a ? b : c");
}

#[test]
fn specifier_group_spacing_preserves_explicit_spaces() {
    // Span-adjacent groups after interpolations stay tight.
    assert_eq!(fmt_lang("$T(http_server){}", MacroLang::Go), "%T{}");
    assert_eq!(
        fmt_flat_lang("$T(err)(msg)", MacroLang::TypeScript),
        "%T(msg)"
    );
    assert_eq!(
        fmt_flat_lang("$T(err) (msg)", MacroLang::TypeScript),
        "%T (msg)"
    );
    assert_eq!(fmt_lang("$N(name)()", MacroLang::Rust), "%N()");
    assert_eq!(fmt_lang("$T(arr)[0]", MacroLang::TypeScript), "%T[0]");
    assert_eq!(
        fmt_lang("$for(x in xs) { $N(x) }()", MacroLang::Rust),
        "%L()"
    );
    assert_eq!(fmt_lang("$if(cond) { $N(x) }()", MacroLang::Rust), "%L()");

    // Explicit space between an interpolation and a group is preserved.
    assert_eq!(
        fmt_lang("if $L(\"test\") [ -f foo ]", MacroLang::Bash),
        "if %L [ -f foo ]"
    );
    assert_eq!(
        fmt_lang("if $L(\"test\") [ -f foo ]", MacroLang::Zsh),
        "if %L [ -f foo ]"
    );
    assert_eq!(
        fmt_flat_lang("let u = $T(user) { id: 1 };", MacroLang::Rust),
        "let u = %T { id: 1 };"
    );
    assert_eq!(
        fmt_lang("let y = $N(f) (a + b)", MacroLang::Haskell),
        "let y = %N (a + b)"
    );
    assert_eq!(
        fmt_flat_lang("let y = $N(f) (a + b)", MacroLang::OCaml),
        "let y = %N (a + b)"
    );
    assert_eq!(
        fmt_lang(
            "class User extends BaseModel with $T_join(\", \", &mixins) {}",
            MacroLang::Dart
        ),
        "class User extends BaseModel with %L {}"
    );
    assert_eq!(
        fmt_lang("$for(x in xs) { $N(x) } {}", MacroLang::Rust),
        "%L {}"
    );
    assert_eq!(fmt_lang("$if(cond) { $N(x) } ()", MacroLang::Rust), "%L ()");
    assert_eq!(
        fmt_flat_lang("$T(user)$+ { id: 1 }", MacroLang::Rust),
        "%T { id: 1 }"
    );
    // Python layout groups also honor adjacency vs explicit space after interpolations.
    assert_eq!(fmt_lang("$T(callable)(a, b)", MacroLang::Python), "%T(%L");
    assert_eq!(fmt_lang("$T(callable) (a, b)", MacroLang::Python), "%T (%L");
    assert_eq!(fmt_lang("$N(f)(a, b)", MacroLang::Python), "%N(%L");
    assert_eq!(fmt_lang("$N(f) (a, b)", MacroLang::Python), "%N (%L");
    // `$>(x)` keeps tight CallOpen after span-adjacent `>`, while `$> (x)` preserves the space.
    assert_eq!(fmt_flat_lang("$>(x)", MacroLang::Rust), "%>(x)");
    assert_eq!(fmt_flat_lang("$> (x)", MacroLang::Rust), "%> (x)");
}

#[test]
fn name_and_type_interpolation_generics_formatting() {
    assert_eq!(
        fmt_flat_lang("function $N(name)<T>(x: T)", MacroLang::TypeScript),
        "function %N<T>(x: T)"
    );
    assert_eq!(
        fmt_flat_lang("class $N(name)<$T(t)>", MacroLang::TypeScript),
        "class %N<%T>"
    );
    assert_eq!(
        fmt_flat_lang("fn $N(name)<T>(x: T)", MacroLang::Rust),
        "fn %N<T>(x: T)"
    );
    assert_eq!(fmt_lang("$T(vec)<$T(elem)>", MacroLang::Rust), "%T<%T>");
    assert_eq!(
        fmt_flat_lang("$N(a)<$T(b)<C>>", MacroLang::TypeScript),
        "%N<%T<C>>"
    );
    assert_eq!(fmt_lang("$L(a)<b", MacroLang::TypeScript), "%L < b");
    assert_eq!(fmt_lang("$N(a) < $N(b)", MacroLang::TypeScript), "%N < %N");
    assert_eq!(fmt_lang("$N(a)<=b", MacroLang::TypeScript), "%N <= b");
    assert_eq!(
        fmt_lang("$N(a) <= $N(b)", MacroLang::TypeScript),
        "%N <= %N"
    );
    assert_eq!(fmt_lang("$N(a)<<1", MacroLang::TypeScript), "%N << 1");
    assert_eq!(fmt_lang("$T(a) <= $T(b)", MacroLang::Rust), "%T <= %T");
    assert_eq!(fmt_lang("$T(a)<<1", MacroLang::Rust), "%T << 1");
}

#[test]
fn type_pointer_reference_and_compound_assign_formatting() {
    for lang in [MacroLang::C, MacroLang::Cpp, MacroLang::CSharp] {
        assert_eq!(fmt_flat_lang("$T(ty)* ptr;", lang), "%T* ptr;");
        assert_eq!(fmt_flat_lang("$T(ty)** pp;", lang), "%T** pp;");
        assert_eq!(fmt_flat_lang("$$T(x)*2;", lang), "$T(x) * 2;");
        assert_eq!(fmt_flat_lang("a*=2;", lang), "a *= 2;");
        assert_eq!(fmt_flat_lang("arr[0]*=2;", lang), "arr[0] *= 2;");
    }

    assert_eq!(fmt_lang("const $T(ty)& r;", MacroLang::Cpp), "const %T& r;");
    assert_eq!(
        fmt_lang("const $T(ty)&& r;", MacroLang::Cpp),
        "const %T&& r;"
    );
    assert_eq!(fmt_lang("a&=mask;", MacroLang::Cpp), "a &= mask;");
    assert_eq!(fmt_lang("arr[0]&=mask;", MacroLang::Cpp), "arr[0] &= mask;");
    assert_eq!(
        fmt_lang("std::vector<$T(ty)*> items;", MacroLang::Cpp),
        "std::vector<%T*> items;"
    );
}

#[test]
fn group_close_compact_operators_and_tight_followers() {
    // Compact binary operators after groups preserve symmetric spaces.
    assert_eq!(fmt_lang("arr[0]=1;", MacroLang::TypeScript), "arr[0] = 1;");
    assert_eq!(
        fmt_lang("arr[0]+=1;", MacroLang::TypeScript),
        "arr[0] += 1;"
    );
    assert_eq!(fmt_lang("(a+b)+c", MacroLang::TypeScript), "(a + b) + c");
    assert_eq!(fmt_lang("(a+b)*c", MacroLang::TypeScript), "(a + b) * c");
    assert_eq!(fmt_lang("(a+b)-c", MacroLang::TypeScript), "(a + b) - c");
    assert_eq!(fmt_lang("arr[0]-1", MacroLang::TypeScript), "arr[0] - 1");
    assert_eq!(fmt_lang("(a+b)/c", MacroLang::TypeScript), "(a + b) / c");
    assert_eq!(fmt_lang("arr[0]/2", MacroLang::TypeScript), "arr[0] / 2");
    assert_eq!(fmt_lang("(a)&b", MacroLang::Cpp), "(a) & b");
    assert_eq!(
        fmt_lang("foo()==bar()", MacroLang::TypeScript),
        "foo() == bar()"
    );
    assert_eq!(
        fmt_lang("foo()!=bar()", MacroLang::TypeScript),
        "foo() != bar()"
    );
    assert_eq!(
        fmt_lang("foo()!==bar()", MacroLang::TypeScript),
        "foo() !== bar()"
    );
    assert_eq!(
        fmt_lang("foo()&&bar()", MacroLang::TypeScript),
        "foo() && bar()"
    );
    assert_eq!(
        fmt_lang("foo()||bar()", MacroLang::TypeScript),
        "foo() || bar()"
    );
    assert_eq!(fmt_lang("(a+b)>c", MacroLang::TypeScript), "(a + b) > c");
    assert_eq!(fmt_lang("(a+b)<=c", MacroLang::TypeScript), "(a + b) <= c");
    assert_eq!(
        fmt_lang("(a + b)$+\n= c", MacroLang::TypeScript),
        "(a + b) = c"
    );
    assert_eq!(fmt_lang("(a)~=b", MacroLang::Lua), "(a) ~= b");
    assert_eq!(fmt_lang("foo()!~bar", MacroLang::Ruby), "foo() !~ bar");

    // Python layout groups also apply the tightened group-close rule.
    assert_eq!(fmt_lang("arr[0]=1", MacroLang::Python), "arr[%L = 1");
    assert_eq!(fmt_lang("(a+b)*c", MacroLang::Python), "(%L * c");
    assert_eq!(fmt_lang("(a+b)-c", MacroLang::Python), "(%L - c");
    assert_eq!(
        fmt_lang("foo()==bar()", MacroLang::Python),
        "foo(%L == bar(%L"
    );

    // Legitimate tight followers stay attached.
    assert_eq!(fmt_lang("(int)x", MacroLang::C), "(int)x");
    assert_eq!(fmt_lang("(int)0", MacroLang::C), "(int)0");
    assert_eq!(fmt_lang("(int)~x", MacroLang::C), "(int)~x");
    assert_eq!(fmt_lang("(bool)!x", MacroLang::C), "(bool)!x");
    assert_eq!(fmt_lang("foo()!.bar", MacroLang::TypeScript), "foo()!.bar");
    assert_eq!(fmt_lang("arr[0]!", MacroLang::TypeScript), "arr[0]!");
    assert_eq!(fmt_lang("foo()!!.bar", MacroLang::Kotlin), "foo()!!.bar");
    assert_eq!(fmt_lang("foo()()", MacroLang::TypeScript), "foo()()");
    assert_eq!(
        fmt_lang("foo()$L(\".x\")", MacroLang::TypeScript),
        "foo()%L"
    );
    assert_eq!(fmt_lang("Box<fn()>", MacroLang::Rust), "Box<fn()>");

    // Go type brackets stay tight while index expressions get spaces.
    for (src, expected) in [
        ("[]byte", "[]byte"),
        ("[]$T(e)", "[]%T"),
        ("[]*T", "[]*T"),
        ("[]**T", "[]**T"),
        ("[]*[]byte", "[]*[]byte"),
        ("[]*$T(t)", "[]*%T"),
        ("[3]*int", "[3]*int"),
        ("[][3]*int", "[][3]*int"),
        ("var m [2][3]*int", "var m [2][3]*int"),
        ("x:=[2][3]*int{}", "x := [2][3]*int{}"),
        ("map[string]*T", "map[string]*T"),
        ("map[string]*$T(t)", "map[string]*%T"),
        ("map[string][3]*int", "map[string][3]*int"),
        ("[]<-chan T", "[]<-chan T"),
        ("map[string]<-chan T", "map[string]<-chan T"),
        ("[3]<-chan int", "[3]<-chan int"),
        ("[]<-chan $T(t)", "[]<-chan %T"),
        ("[]byte{}", "[]byte{}"),
        ("struct{}{}", "struct{}{}"),
        ("arr[0]*2", "arr[0] * 2"),
        ("arr[0]*b", "arr[0] * b"),
        ("arr[0][1]*b", "arr[0][1] * b"),
        ("get()[0]*b", "get()[0] * b"),
        ("(a+b)*c", "(a + b) * c"),
        ("arr[0]*=2", "arr[0] *= 2"),
        ("arr[0]<1", "arr[0] < 1"),
        ("[]<1", "[] < 1"),
        ("[]*2", "[] * 2"),
        ("[]* T", "[] * T"),
        ("[]*$+ T", "[] *T"),
        ("chans[0]<-v", "chans[0] <-v"),
    ] {
        assert_eq!(fmt_lang(src, MacroLang::Go), expected, "for Go `{src}`");
    }

    // Shell paths, globs, colons, hyphenated expansions, and adjacent assignment stay tight,
    // while leading `/$...`, `/?`, `/.env`, and arithmetic `/=` keep separating spaces.
    for lang in [MacroLang::Bash, MacroLang::Zsh] {
        for (src, expected) in [
            ("$${name}-suffix", "${name}-suffix"),
            ("$${name}-$L(\"a\")", "${name}-%L"),
            ("$$(cmd)-suffix", "$(cmd)-suffix"),
            ("echo $N(pkg)-suffix", "echo %N-suffix"),
            ("echo $L(\"foo\")-bar", "echo %L-bar"),
            ("echo $L(\"foo\")-$L(\"bar\")", "echo %L-%L"),
            ("echo $N(pkg) -suffix", "echo %N -suffix"),
            ("$${dir}/$L(\"a\")", "${dir}/%L"),
            ("ls /$$dir", "ls /$dir"),
            ("ls /$N(dir)", "ls /%N"),
            ("cd /$L(\"tmp\")", "cd /%L"),
            ("ls /?", "ls /?"),
            ("ls /.env", "ls /.env"),
            ("rm -rf $${dir}/?", "rm -rf ${dir}/?"),
            ("ls $${dir}/?.txt", "ls ${dir}/?.txt"),
            ("cd $${dir}/..", "cd ${dir}/.."),
            ("rm $${dir}/.env", "rm ${dir}/.env"),
            ("ls $${dir}/-file", "ls ${dir}/-file"),
            ("rsync $${src}/ $${dst}/", "rsync ${src}/ ${dst}/"),
            ("rsync $$(pwd)/ $${dst}/", "rsync $(pwd)/ ${dst}/"),
            ("ls $$(pwd)/?.rs", "ls $(pwd)/?.rs"),
            ("ls $N(dir)/?.txt", "ls %N/?.txt"),
            ("$$(( a /= 2 ))", "$((a /= 2))"),
            ("$$(( (a+b)/2 ))", "$(((a + b) / 2))"),
            ("(a+b)/ c", "(a + b) / c"),
            ("PATH=$${DIR}:$$PATH", "PATH=${DIR}:$PATH"),
            ("docker pull $${img}:$$tag", "docker pull ${img}:$tag"),
            ("docker pull $${img}:$N(tag)", "docker pull ${img}:%N"),
            ("chown $${USER}:$$GROUP file", "chown ${USER}:$GROUP file"),
            ("export PATH=$${DIR}:", "export PATH=${DIR}:"),
            ("PATH=$$HOME/bin:$$PATH", "PATH=$HOME/bin:$PATH"),
            ("myapp:$N(tag)", "myapp:%N"),
            ("foo::bar", "foo::bar"),
            ("$${foo:-bar}", "${foo:-bar}"),
            ("$${foo:+alt}", "${foo:+alt}"),
            ("$${foo:=bar}", "${foo:=bar}"),
            ("arr[0]=val", "arr[0]=val"),
        ] {
            assert_eq!(fmt_lang(src, lang), expected, "for `{src}` in {lang:?}");
        }
    }
}

#[test]
fn postfix_inc_dec_interpolation_and_binary_concat_formatting() {
    for lang in [
        MacroLang::TypeScript,
        MacroLang::C,
        MacroLang::Cpp,
        MacroLang::Java,
        MacroLang::Go,
        MacroLang::Unaware,
    ] {
        assert_eq!(fmt_lang("a++$L(\";\")", lang), "a++%L", "{lang:?}");
        if lang == MacroLang::Unaware {
            assert_eq!(fmt_lang("a++ $L(\";\")", lang), "a ++ %L", "{lang:?}");
        } else {
            assert_eq!(fmt_lang("a++ $L(\";\")", lang), "a++ %L", "{lang:?}");
        }
        assert_eq!(fmt_lang("a--$L(\";\")", lang), "a--%L", "{lang:?}");
        assert_eq!(
            fmt_lang("arr[0]++$L(\";\")", lang),
            "arr[0]++%L",
            "{lang:?}"
        );
        assert_eq!(fmt_lang("a++ - 1", lang), "a++ - 1", "{lang:?}");
        assert_eq!(fmt_lang("a-- > 0", lang), "a-- > 0", "{lang:?}");
        assert_eq!(fmt_lang("a++$+ + 1", lang), "a++ + 1", "{lang:?}");
    }

    for lang in [MacroLang::Haskell, MacroLang::Scala] {
        assert_eq!(fmt_lang("xs ++ $N(ys)", lang), "xs ++ %N", "{lang:?}");
        assert_eq!(fmt_lang("xs -- $N(ys)", lang), "xs -- %N", "{lang:?}");
        assert_eq!(fmt_lang("xs++$N(ys)", lang), "xs ++%N", "{lang:?}");
    }

    assert_eq!(fmt_lang("xs++ $N(ys)", MacroLang::Unaware), "xs ++ %N");
    assert_eq!(fmt_lang("a++ $W", MacroLang::Unaware), "a++%W");
    assert_eq!(
        fmt_lang("a++ $comment(\"inc\")", MacroLang::Unaware),
        "a++ %R"
    );

    for lang in [MacroLang::Bash, MacroLang::Zsh] {
        assert_eq!(fmt_lang("cmd --$L(\"flag\")", lang), "cmd --%L", "{lang:?}");
        assert_eq!(
            fmt_lang("git commit --amend", lang),
            "git commit --amend",
            "{lang:?}"
        );
        assert_eq!(
            fmt_lang("git checkout -- file.txt", lang),
            "git checkout -- file.txt",
            "{lang:?}"
        );
        assert_eq!(
            fmt_lang("git checkout -- $N(file)", lang),
            "git checkout -- %N",
            "{lang:?}"
        );
    }
}

#[test]
fn go_structured_groups_and_tab_row_plans() {
    assert!(
        !LayoutPlan::TabRow {
            mode: TabRowModePlan::SingleLineOnly
        }
        .owns_open_delimiter()
    );
    assert!(
        !LayoutPlan::TabRow {
            mode: TabRowModePlan::FlushAfterMultiline
        }
        .owns_open_delimiter()
    );

    assert_eq!(fmt_flat_lang("chan<- int", MacroLang::Go), "chan<- int");
    assert_eq!(
        fmt_flat_lang("chan<- <-chan int", MacroLang::Go),
        "chan<- <-chan int"
    );
    assert_eq!(
        fmt_flat_lang("<-chan <-chan int", MacroLang::Go),
        "<-chan <-chan int"
    );
    assert_eq!(fmt_flat_lang("a[1:2:3]", MacroLang::Go), "a[1:2:3]");
    assert_eq!(
        fmt_flat_lang("func f(args ...string)", MacroLang::Go),
        "func f(args ...string)"
    );
    assert_eq!(
        fmt_flat_lang("call(args...)", MacroLang::Go),
        "call(args...)"
    );
    assert_eq!(
        fmt_flat_lang("Config{Host: \"a\", Port: 80}", MacroLang::Go),
        "Config{Host: \"a\", Port: 80}"
    );
    assert_eq!(
        fmt_flat_lang("type Box[T *int,] struct{}", MacroLang::Go),
        "type Box[T *int,] struct{}"
    );
    assert_eq!(
        fmt_flat_lang("ok := x == Config{A: 1}", MacroLang::Go),
        "ok := x == Config{A: 1}"
    );
    assert_eq!(
        fmt_flat_lang("fns := []func() int{nil}", MacroLang::Go),
        "fns := []func() int{nil}"
    );
}

#[test]
fn go_keyed_literal_and_paren_block_accumulate_errors() {
    let keyed_tokens: Vec<TokenTree> = "Config{$L(let): $N(struct), $L(enum)}"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    let keyed_err = match tokens_to_format(&keyed_tokens, MacroLang::Go) {
        Ok(_) => panic!("expected errors inside Go keyed composite literal"),
        Err(err) => err,
    };
    let keyed_errors: Vec<String> = keyed_err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(keyed_errors.len(), 3, "{keyed_errors:?}");
    assert!(keyed_errors[0].contains("invalid $L expression"));
    assert!(keyed_errors[1].contains("invalid $N expression"));
    assert!(keyed_errors[2].contains("invalid $L expression"));

    for (src, expected_count) in [
        ("Go { type (\n $N(struct) $T(let)\n) }", 2),
        ("Go { const (\n $N(struct) = $L(let)\n) }", 2),
        ("Go { var (\n $N(struct) $T(let) = $L(enum)\n) }", 3),
        ("Go { var (\n $N(struct) $T(let)\n) }", 2),
    ] {
        let input: TokenStream = src.parse().unwrap();
        let err = match super::super::parse_input(input) {
            Ok(_) => panic!("expected accumulated errors for {src}"),
            Err(err) => err,
        };
        let messages: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
        assert_eq!(messages.len(), expected_count, "for {src}: {messages:?}");
    }
}

#[test]
fn go_group_classification_and_literal_boundaries() {
    // Paren block fallbacks (explicit $W or bare name without RHS/type) still parse cleanly.
    for src in [
        "Go { const (\n $W a = 1\n OnlyName\n) }",
        "Go { type (\n OnlyName\n) }",
        "Go { if eq := Config{A: 1} == Config{A: 2}; eq && x == Config{A: 3} || ok {\n x := 1\n} }",
        "Go { if neq := Config{A: 1} != Config{A: 2}; neq {\n x := 1\n} }",
        "Go { if x == Config{A: 1} + 1 {\n x := 1\n} }",
        "Go { if (ready) {\n run()\n} }",
        "Go { func (r *Recv) Run(a int) (int) {\n return a\n} }",
        "Go { f := func() int {\n return 1\n} }",
        "Go { cfg := Config{Host: \"a\", $if(flag) { Port: 80, }} }",
        "Go { cfg := Config{Host: \"a\", $if(flag) { Port: 80, } $else_if(other) { Port: 81, } $else { Port: 82, }} }",
        "Go { type I interface {\n Do(x $T(ty))\n Alt(arr[0], a int)\n} }",
    ] {
        let input: TokenStream = src.parse().unwrap();
        assert!(
            super::super::parse_input(input).is_ok(),
            "failed to parse Go input: {src}"
        );
    }

    // Inline token formatting edge cases covering non-composite braces, variadics,
    // interface method guards, and pointer type-param checks.
    assert_eq!(fmt_flat_lang("Do(x) + 1", MacroLang::Go), "Do(x) + 1");
    assert_eq!(
        fmt_flat_lang("call(a..., b)", MacroLang::Go),
        "call(a..., b)"
    );
    assert_eq!(fmt_flat_lang("args...", MacroLang::Go), "args...");
    assert_eq!(
        fmt_flat_lang("x := Generic[T]{}", MacroLang::Go),
        "x := Generic[T]{}"
    );
    assert_eq!(
        fmt_flat_lang("x := arr[0]int{}", MacroLang::Go),
        "x := arr[0]int {}"
    );
    assert_eq!(fmt_flat_lang("x := *ptr{}", MacroLang::Go), "x := *ptr {}");
    assert_eq!(
        fmt_flat_lang("x := a <= Config{}", MacroLang::Go),
        "x := a <= Config {}"
    );
    assert_eq!(
        fmt_flat_lang("type Box[T any, U any,] struct{}", MacroLang::Go),
        "type Box[T any, U any,] struct{}"
    );
    assert_eq!(
        fmt_flat_lang("type Box[$L(x),] struct{}", MacroLang::Go),
        "type Box[%L,] struct{}"
    );
    assert_eq!(
        fmt_flat_lang("Config{Host: \"a\", $L(raw)}", MacroLang::Go),
        "Config{Host: \"a\", %L}"
    );
    // Malformed / non-matching `$if` tails inside keyed literals fall back safely
    // (still valid syntax when followed by normal tokens or tested as non-directive).
    assert_eq!(
        fmt_flat_lang("x := struct{}{}", MacroLang::Go),
        "x := struct{}{}"
    );
    assert_eq!(
        fmt_flat_lang("x := []func() int{nil}", MacroLang::Go),
        "x := []func() int{nil}"
    );
    assert_eq!(
        fmt_flat_lang("x := func() int{return 1}", MacroLang::Go),
        "x := func() int {return 1}"
    );
    assert_eq!(
        fmt_flat_lang("x := (1 + 2){}", MacroLang::Go),
        "x := (1 + 2){}"
    );
    assert_eq!(fmt_flat_lang("x := a{} + b", MacroLang::Go), "x := a{} + b");
}

#[test]
fn c_structured_groups_casts_pointers_preprocessor_and_error_accumulation() {
    // Preprocessor directives keep `#include <...>` tight while disabling layout wrapping.
    assert_eq!(
        fmt_lang("#include <stdio.h>", MacroLang::C),
        "#include <stdio.h>"
    );
    assert_eq!(
        fmt_lang("#include <sys/types.h>", MacroLang::C),
        "#include <sys/types.h>"
    );
    assert_eq!(
        fmt_lang("#include \"config.h\"", MacroLang::C),
        "#include \"config.h\""
    );
    assert_eq!(
        fmt_lang("#define MIN(a, b) ((a) < (b) ? (a) : (b))", MacroLang::C),
        "#define MIN(a, b) ((a) < (b) ? (a) : (b))"
    );
    assert_eq!(
        fmt_lang(
            "#define LOG(fmt, ...) printf(fmt, __VA_ARGS__)",
            MacroLang::C
        ),
        "#define LOG(fmt, ...) printf(fmt, __VA_ARGS__)"
    );
    assert_eq!(
        fmt_lang("#define BLOCK(x) do { use(x); } while (0)", MacroLang::C),
        "#define BLOCK(x) do {use(x);} while (0)"
    );
    assert_eq!(
        fmt_lang("#define DEREF(p) ((int)*p)", MacroLang::C),
        "#define DEREF(p) ((int)*p)"
    );
    assert_eq!(
        fmt_lang("#define ADDR(x) ((void*)&x)", MacroLang::C),
        "#define ADDR(x) ((void*)&x)"
    );
    assert_eq!(
        fmt_lang("#define NEG(x) ((int)-(x))", MacroLang::C),
        "#define NEG(x) ((int)-(x))"
    );
    assert_eq!(
        fmt_lang("#define POS(x) ((int)+x)", MacroLang::C),
        "#define POS(x) ((int)+x)"
    );
    assert_eq!(
        fmt_lang(
            "#define SWAP(a, b) int _t = (a); (a) = (b); (b) = _t",
            MacroLang::C
        ),
        "#define SWAP(a, b) int _t = (a); (a) = (b); (b) = _t"
    );
    // Ordinary comparisons outside `#include` stay spaced.
    assert_eq!(fmt_lang("a < b && c > d", MacroLang::C), "a < b && c > d");

    // Chained pointer stars and C-style unary casts.
    assert_eq!(
        fmt_lang("int*** ppp = NULL;", MacroLang::C),
        "int*** ppp = NULL;"
    );
    assert_eq!(
        fmt_lang("$T(ty)*** ppp = NULL;", MacroLang::C),
        "%T*** ppp = NULL;"
    );
    assert_eq!(
        fmt_lang("int a = (int)*ptr;", MacroLang::C),
        "int a = (int)*ptr;"
    );
    assert_eq!(
        fmt_lang("int mask = (int)~bits;", MacroLang::C),
        "int mask = (int)~bits;"
    );
    assert_eq!(
        fmt_lang("int aa = (int)**pp;", MacroLang::C),
        "int aa = (int)**pp;"
    );
    assert_eq!(
        fmt_lang("int b = (int)-x;", MacroLang::C),
        "int b = (int)-x;"
    );
    assert_eq!(
        fmt_lang("void* c = (void*)&x;", MacroLang::C),
        "void* c = (void*)&x;"
    );
    assert_eq!(
        fmt_lang("int d = (int)+x;", MacroLang::C),
        "int d = (int)+x;"
    );
    assert_eq!(
        fmt_lang("int e = ($T(ty))*ptr;", MacroLang::C),
        "int e = (%T)*ptr;"
    );
    assert_eq!(
        fmt_lang("int* f = (Config*)*pp;", MacroLang::C),
        "int* f = (Config*)*pp;"
    );
    assert_eq!(
        fmt_lang("int x = (void*)(int)*ptr;", MacroLang::C),
        "int x = (void*)(int)*ptr;"
    );
    assert_eq!(
        fmt_lang("int s1 = (int) *ptr;", MacroLang::C),
        "int s1 = (int) *ptr;"
    );
    assert_eq!(
        fmt_lang("void* s2 = (void*) &x;", MacroLang::C),
        "void* s2 = (void*) &x;"
    );
    assert_eq!(
        fmt_lang("int s3 = (int) -(a + b);", MacroLang::C),
        "int s3 = (int) -(a + b);"
    );
    assert_eq!(
        fmt_lang("int i1 = (int)++i;", MacroLang::C),
        "int i1 = (int)++i;"
    );
    assert_eq!(
        fmt_lang("int i2 = (int)--i;", MacroLang::C),
        "int i2 = (int)--i;"
    );
    assert_eq!(
        fmt_lang("int i3 = (int) ++i;", MacroLang::C),
        "int i3 = (int) ++i;"
    );
    assert_eq!(
        fmt_lang("int i4 = (int) --i;", MacroLang::C),
        "int i4 = (int) --i;"
    );
    // Parenthesized array subscripts and non-cast expressions keep binary spaces.
    assert_eq!(
        fmt_lang("int a1 = (arr[0])*n;", MacroLang::C),
        "int a1 = (arr[0]) * n;"
    );
    assert_eq!(
        fmt_lang("int a2 = (arr[i])-1;", MacroLang::C),
        "int a2 = (arr[i]) - 1;"
    );
    assert_eq!(
        fmt_lang("int a3 = (arr[i])+1;", MacroLang::C),
        "int a3 = (arr[i]) + 1;"
    );
    assert_eq!(
        fmt_lang("int a4 = (arr[i])&mask;", MacroLang::C),
        "int a4 = (arr[i]) & mask;"
    );
    assert_eq!(
        fmt_flat_lang("int a5 = (foo(a)[0])*2;", MacroLang::C),
        "int a5 = (foo(a)[0]) * 2;"
    );
    assert_eq!(
        fmt_lang("int a6 = (int)++=1;", MacroLang::C),
        "int a6 = (int)++ = 1;"
    );
    // Binary operators after non-cast parentheses remain spaced.
    assert_eq!(
        fmt_lang("int p = (a + b) * c;", MacroLang::C),
        "int p = (a + b) * c;"
    );
    assert_eq!(
        fmt_lang("int m = (a) & b;", MacroLang::C),
        "int m = (a) & b;"
    );
    assert_eq!(
        fmt_lang("int s = sizeof(int) * n;", MacroLang::C),
        "int s = sizeof(int) * n;"
    );
    assert_eq!(
        fmt_lang("int k = (int)*=2;", MacroLang::C),
        "int k = (int) *= 2;"
    );
    assert_eq!(
        fmt_lang("int k = (int)&&x;", MacroLang::C),
        "int k = (int) && x;"
    );

    // Designated initializers, compound literals, attributes, and variadic params.
    assert_eq!(
        fmt_flat_lang(
            "struct Config c = {.host = \"a\", .port = 80};",
            MacroLang::C
        ),
        "struct Config c = {.host = \"a\", .port = 80};"
    );
    assert_eq!(
        fmt_flat_lang("struct Config c = {.$N(k) = 1, .b = 2};", MacroLang::C),
        "struct Config c = {.%N = 1, .b = 2};"
    );
    assert_eq!(
        fmt_flat_lang(
            "struct Point p = (struct Point) {.x = 1, .y = 2};",
            MacroLang::C
        ),
        "struct Point p = (struct Point){.x = 1, .y = 2};"
    );
    assert_eq!(
        fmt_flat_lang("int* arr = (int[]){1, 2, 3};", MacroLang::C),
        "int* arr = (int[]){1, 2, 3};"
    );
    assert_eq!(
        fmt_flat_lang("point_t p = (point_t){.x = 1, .y = 2};", MacroLang::C),
        "point_t p = (point_t){.x = 1, .y = 2};"
    );
    assert_eq!(
        fmt_flat_lang(
            "return (config_t){.host = \"a\", .port = 80};",
            MacroLang::C
        ),
        "return (config_t){.host = \"a\", .port = 80};"
    );
    assert_eq!(
        fmt_flat_lang("struct __attribute__((packed)) S x;", MacroLang::C),
        "struct __attribute__((packed)) S x;"
    );
    assert_eq!(
        fmt_flat_lang("struct alignas(16) S x;", MacroLang::C),
        "struct alignas(16) S x;"
    );
    assert_eq!(
        fmt_flat_lang("int printf(const char* fmt, ...);", MacroLang::C),
        "int printf(const char* fmt, ...);"
    );
    assert_eq!(
        fmt_flat_lang("typedef void (*Callback)(int, const char*);", MacroLang::C),
        "typedef void (*Callback)(int, const char*);"
    );
    assert_eq!(
        fmt_flat_lang("void run(int a, int b)", MacroLang::C),
        "void run(int a, int b)"
    );
    assert_eq!(
        fmt_flat_lang(
            "__attribute__((unused)) static int f(int a, int b)",
            MacroLang::C
        ),
        "__attribute__((unused)) static int f(int a, int b)"
    );
    assert_eq!(
        fmt_flat_lang("$T(ret) $N(name)(int a, int b)", MacroLang::C),
        "%T %N(int a, int b)"
    );
    assert_eq!(fmt_flat_lang("(*cb)(1, 2)", MacroLang::C), "(*cb)(1, 2)");

    // Control-flow / switch / typedef struct / do-while parsing and error accumulation.
    for src in [
        "C { typedef struct Point { int x; } Point; }",
        "C { struct __attribute__((packed)) S { int x; }; }",
        "C { struct alignas(16) S { int x; }; }",
        "C { enum Flag {\n    FLAG_NONE = 0\n}; }",
        "C { #define SWAP(a, b) int _t = (a); (a) = (b); (b) = _t\nint after = 1; }",
        "C { p = (point_t){\n    .x = 1,\n    .y = 2\n}; }",
        "C { return (config_t){\n    .host = \"a\",\n    .port = 80\n}; }",
        "C { int x = (void*)(point_t){.x = 1}; }",
        "C { int x = foo()(point_t){.x = 1}; }",
        "C { int x = foo(point_t) { int y = 1; } }",
        "C { int x = cond ? (point_t){.x = 1} : (point_t){.x = 2}; }",
        "C { int x = (foo)(1) * 2; }",
        "C { int x = 1 (point_t){.x = 1}; }",
        "C { int x = foo. (point_t){.x = 1}; }",
        "C { do { x++; } while (x < 10)\n$comment(\"next\")\nreturn x; }",
        "C { do { x++; } while (x < 10) $comment(\"same\")\n$comment(\"next\")\nreturn x; }",
        "C { switch (x) { $comment(\"arm\")\n$for(t in ts) { case $N(t): a(); break; }\n$comment(\"cond\")\n$if(a) { case 1: b(); break; } $else_if(b) { case 2: c(); break; } $else { default: d(); break; }\n$comment(\"else-if arm\")\n$if(a) { work(); } $else_if(b) { $comment(\"inner\")\ncase 3: c(); break; }\n$comment(\"else arm\")\n$if(a) { work(); } $else { default: d(); break; }\n$comment(\"inner\")\n$for(t in ts) { work($N(t)); } } }",
        "C { struct $N(name) { int x; } $comment(\"decl\"); }",
        "C { struct NoSemi { int x; }\nint after = 1; }",
        "C { struct EofTrail { int x; } unclosed_name }",
        "C { #define BLOCK(x) do { use(x); } while (0) }",
        "C { do { x++; } while (x < 10); }",
        "C { do { x++; } while (x < 10) }",
        "C { do { x++; } while (cond) { y(); } }",
        "C { switch (x) { $comment(\"line1\"); $comment(\"line2\"); case 1: a(); break; $if(flag) { case 2: b(); break; } $else_if(other) { case 3: c(); break; } $else { default: d(); break; } } }",
        "C { switch (x) { case 1: { break; } } }",
        "C { struct Config c = {\n.host = \"a\",\n\n.port = 80\n}; }",
        "C { struct Config c = {\n.host = \"a\",\n$for(k in ks) { .$N(k) = 1 }\n}; }",
        "C { Point p = (Point){.x = 1, .y = 2}; }",
        "C { int x = (1 + 2); }",
        "C { int x = arr[0](1); }",
        "C { int x = 1(2); }",
        "C { int x = (void*)(int)*ptr; }",
        "C { int x = () + 1; }",
        "C { int x = ({ int y = 1; y; }); }",
        "C { int x = foo({1, 2}); }",
        "C { int x = foo(a, {1, 2}); }",
        "C { int x = (int){1; 2;}; }",
        "C { int x = f(int); }",
        "C { int x = (int)*=2; }",
        "C { int x = foo() * 2; }",
        "C { int x = (foo)(1); }",
        "C { int x = a(1, 2) + (b)(3); }",
        "C { int x = return(1); }",
        "C { int x = foo() + 1; }",
        "C { #include <stdio.h> <extra> }",
        "C { struct Config c = {.$N(k) = 1, .$N(v) = 2}; }",
        "C { $N(fn_name)(a, b); }",
        "C { int a = (1) * b; }",
        "C { (int) + 1; }",
        "C { struct S s = {.a = 1}; }",
        "C { if (ok) { a(); } }",
        "C { int x = (a + b); }",
        "C { int x = (foo); }",
        "C { int x = ((int)*p); }",
    ] {
        let input: TokenStream = src.parse().unwrap();
        assert!(
            super::super::parse_input(input).is_ok(),
            "failed to parse C input: {src}"
        );
    }

    // Error accumulation across C calls, braced initializers, control flow, and preprocessor lines.
    for (src, expected_count) in [
        ("C { foo($L(let), $N(struct)); }", 2),
        (
            "C { struct Config c = {.$N(struct) = $L(let), .port = $L(enum)}; }",
            3,
        ),
        (
            "C { $T(let) c = {.a = $L(struct), .b = 2, .c = $N(enum)} $comment(let); }",
            4,
        ),
        ("C { #define PAIR(a, b) ($L(let) + $N(struct)) }", 2),
        (
            "C { typedef struct Point { int $N(struct); } $N(enum); }",
            2,
        ),
        ("C { do { $L(let); } while ($N(struct)); }", 2),
        (
            "C { if ($L(let)) { $N(struct); } else if ($L(enum)) { $N(fn); } else { $L(type); } }",
            5,
        ),
    ] {
        let input: TokenStream = src.parse().unwrap();
        let err = match super::super::parse_input(input) {
            Ok(_) => panic!("expected accumulated errors for {src}"),
            Err(err) => err,
        };
        let messages: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
        assert_eq!(messages.len(), expected_count, "for {src}: {messages:?}");
    }
}

#[test]
fn cpp_structured_groups_angles_packs_braces_and_keywords() {
    // Template headers (both spaced and unspaced) normalize to `template <...>`.
    assert_eq!(
        fmt_flat_lang("template <typename T, typename U>", MacroLang::Cpp),
        "template <typename T, typename U>"
    );
    assert_eq!(
        fmt_flat_lang("template<class... Args>", MacroLang::Cpp),
        "template <class... Args>"
    );
    // False-positive comparisons downgrade to Normal, while valid templates stay tight.
    assert_eq!(
        fmt_flat_lang("MAX < LIMIT && FOO > BAR", MacroLang::Cpp),
        "MAX < LIMIT && FOO > BAR"
    );
    assert_eq!(
        fmt_flat_lang("a < b && c > d", MacroLang::Cpp),
        "a < b && c > d"
    );
    assert_eq!(
        fmt_flat_lang("std::vector<std::map<K, V>>", MacroLang::Cpp),
        "std::vector<std::map<K, V>>"
    );
    assert_eq!(
        fmt_flat_lang("static_cast<int>(x)", MacroLang::Cpp),
        "static_cast<int>(x)"
    );
    // Parameter packs & sizeof...
    assert_eq!(
        fmt_flat_lang("template <typename... Ts>", MacroLang::Cpp),
        "template <typename... Ts>"
    );
    assert_eq!(
        fmt_flat_lang("void f(Args... args)", MacroLang::Cpp),
        "void f(Args... args)"
    );
    assert_eq!(
        fmt_flat_lang("Bundle<Ts...>", MacroLang::Cpp),
        "Bundle<Ts...>"
    );
    assert_eq!(
        fmt_flat_lang("sizeof...(Ts)", MacroLang::Cpp),
        "sizeof...(Ts)"
    );
    assert_eq!(
        fmt_flat_lang("void log(const char* fmt, ...)", MacroLang::Cpp),
        "void log(const char* fmt, ...)"
    );
    // Braced initializers, designated fields, and tight C++11 braced-list spacing.
    assert_eq!(
        fmt_flat_lang("Config{.host = \"a\", .port = 80}", MacroLang::Cpp),
        "Config{.host = \"a\", .port = 80}"
    );
    assert_eq!(
        fmt_flat_lang("std::vector<int>{1, 2, 3}", MacroLang::Cpp),
        "std::vector<int>{1, 2, 3}"
    );
    assert_eq!(
        fmt_flat_lang("int a[]{1, 2, 3}", MacroLang::Cpp),
        "int a[]{1, 2, 3}"
    );
    assert_eq!(
        fmt_flat_lang("$T(ty){.a = 1, .b = 2}", MacroLang::Cpp),
        "%T{.a = 1, .b = 2}"
    );
    assert_eq!(
        fmt_flat_lang("return {1, 2}", MacroLang::Cpp),
        "return {1, 2}"
    );
    assert_eq!(
        fmt_flat_lang("auto x = Config{.a = 1} && ok", MacroLang::Cpp),
        "auto x = Config{.a = 1} && ok"
    );
    assert_eq!(
        fmt_flat_lang("auto x = Config{.a = 1} - other", MacroLang::Cpp),
        "auto x = Config{.a = 1} - other"
    );
    // C++ prefix keywords (`co_return`, `co_await`, `co_yield`, `delete`, `new`).
    assert_eq!(
        fmt_flat_lang("co_return *ptr", MacroLang::Cpp),
        "co_return *ptr"
    );
    assert_eq!(
        fmt_flat_lang("co_await *task", MacroLang::Cpp),
        "co_await *task"
    );
    assert_eq!(
        fmt_flat_lang("co_yield *val", MacroLang::Cpp),
        "co_yield *val"
    );
    assert_eq!(fmt_flat_lang("delete *ptr", MacroLang::Cpp), "delete *ptr");
    assert_eq!(
        fmt_flat_lang("delete[] ptr", MacroLang::Cpp),
        "delete[] ptr"
    );
    // Preprocessor directives stay unwrapped and keep `#include <...>` tight.
    assert_eq!(
        fmt_lang("#include <iostream>", MacroLang::Cpp),
        "#include <iostream>"
    );
    assert_eq!(
        fmt_lang("#define ADD(a, b) ((a) + (b))", MacroLang::Cpp),
        "#define ADD(a, b) ((a) + (b))"
    );
    // Attributes `[[...]]` stay unstructured.
    assert_eq!(
        fmt_lang("[[deprecated(\"old\")]]", MacroLang::Cpp),
        "[[deprecated(\"old\")]]"
    );
    // C++20 templated lambdas and destructors.
    assert_eq!(
        fmt_flat_lang("[&]<typename T>(T x)", MacroLang::Cpp),
        "[&]<typename T>(T x)"
    );
    assert_eq!(
        fmt_flat_lang("Class::~Class()", MacroLang::Cpp),
        "Class::~Class()"
    );
    // Additional C++ angle, brace, and operator boundaries.
    assert_eq!(
        fmt_flat_lang("EnableIf<A <= B, int>", MacroLang::Cpp),
        "EnableIf<A <= B, int>"
    );
    assert_eq!(
        fmt_flat_lang("EnableIf<A << 1, int>", MacroLang::Cpp),
        "EnableIf<A << 1, int>"
    );
    assert_eq!(
        fmt_lang("EnableIf<A << 1, int>", MacroLang::Cpp),
        "EnableIf%L"
    );
    assert_eq!(
        fmt_flat_lang("A<B << 1 && C > D", MacroLang::Cpp),
        "A < B << 1 && C > D"
    );
    assert_eq!(
        fmt_flat_lang("foo(ns::a < b, ns::c > d)", MacroLang::Cpp),
        "foo(ns::a < b, ns::c > d)"
    );
    assert_eq!(
        fmt_flat_lang("auto x = ns::a < b ? y : z > w", MacroLang::Cpp),
        "auto x = ns::a < b ? y : z > w"
    );
    assert_eq!(
        fmt_flat_lang("if (matrix[i][j]<limit && other>0)", MacroLang::Cpp),
        "if (matrix[i][j] < limit && other > 0)"
    );
    assert_eq!(
        fmt_flat_lang("int grid[2][3]{1, 2, 3}", MacroLang::Cpp),
        "int grid[2][3]{1, 2, 3}"
    );
    assert_eq!(
        fmt_flat_lang("int $N(name)[]{1, 2, 3}", MacroLang::Cpp),
        "int %N[]{1, 2, 3}"
    );
    assert_eq!(
        fmt_flat_lang("struct ns::Point p{1, 2}", MacroLang::Cpp),
        "struct ns::Point p{1, 2}"
    );
    assert_eq!(
        fmt_flat_lang("struct alignas(16) Empty {}", MacroLang::Cpp),
        "struct alignas(16) Empty {}"
    );
    assert_eq!(
        fmt_flat_lang("auto x = ready() && Config{.a = 1}", MacroLang::Cpp),
        "auto x = ready() && Config{.a = 1}"
    );
    assert_eq!(
        fmt_flat_lang("auto x = cond ? make_a() : Config{.a = 1}", MacroLang::Cpp),
        "auto x = cond ? make_a() : Config{.a = 1}"
    );
    assert_eq!(
        fmt_flat_lang("auto x = get_ptr()->val + Config{.a = 1}", MacroLang::Cpp),
        "auto x = get_ptr()->val + Config{.a = 1}"
    );
    assert_eq!(
        fmt_flat_lang("auto f = [&] [[nodiscard]] mutable {}", MacroLang::Cpp),
        "auto f = [&] [[nodiscard]] mutable {}"
    );
    assert_eq!(
        fmt_flat_lang("auto f = [] static {}", MacroLang::Cpp),
        "auto f = [] static {}"
    );
    assert_eq!(fmt_flat_lang("delete **pp", MacroLang::Cpp), "delete **pp");
    assert_eq!(
        fmt_flat_lang("co_return **pp", MacroLang::Cpp),
        "co_return **pp"
    );
    assert_eq!(
        fmt_flat_lang("delete[] *ptr", MacroLang::Cpp),
        "delete[] *ptr"
    );
    assert_eq!(
        fmt_lang("#define ASSIGN_PAIR(a, b) a = 1; b = 2", MacroLang::Cpp),
        "#define ASSIGN_PAIR(a, b) a = 1; b = 2"
    );
    assert_eq!(
        fmt_lang(
            "#define DO_STEP(x) do { step(x); } while (0)",
            MacroLang::Cpp
        ),
        "#define DO_STEP(x) do { step(x); } while (0)"
    );
    assert_eq!(fmt_flat_lang("Foo<a; b>", MacroLang::Cpp), "Foo < a; b >");
    assert_eq!(
        fmt_flat_lang("Foo<a || b>", MacroLang::Cpp),
        "Foo < a || b >"
    );
    assert_eq!(
        fmt_flat_lang("auto x = {1, 2}", MacroLang::Cpp),
        "auto x = {1, 2}"
    );
    assert_eq!(
        fmt_flat_lang("auto x = {return 1;}", MacroLang::Cpp),
        "auto x = {return 1;}"
    );
    assert_eq!(
        fmt_flat_lang("if (ok) {work();} else {other();}", MacroLang::Cpp),
        "if (ok) {work();} else {other();}"
    );
    assert_eq!(
        fmt_flat_lang("for (int i = 0; i < n; i++)", MacroLang::Cpp),
        "for (int i = 0; i < n; i++)"
    );
    assert_eq!(
        fmt_flat_lang("auto x = 1{}", MacroLang::Cpp),
        "auto x = 1 {}"
    );
    assert_eq!(
        fmt_flat_lang("template <typename T> class Box {}", MacroLang::Cpp),
        "template <typename T> class Box {}"
    );
    assert_eq!(
        fmt_flat_lang(
            "[[nodiscard]] struct [[maybe_unused]] Item {}",
            MacroLang::Cpp
        ),
        "[[nodiscard]] struct [[maybe_unused]] Item {}"
    );
    assert_eq!(
        fmt_flat_lang("export struct Item final {}", MacroLang::Cpp),
        "export struct Item final {}"
    );
    assert_eq!(
        fmt_flat_lang("struct 123 {}", MacroLang::Cpp),
        "struct 123 {}"
    );
    assert_eq!(
        fmt_flat_lang("auto x = [a] {1, 2}", MacroLang::Cpp),
        "auto x = [a] {1, 2}"
    );
    assert_eq!(
        fmt_flat_lang("auto x = [&]<typename T> {1, 2}", MacroLang::Cpp),
        "auto x = [&]<typename T> {1, 2}"
    );
    assert_eq!(
        fmt_flat_lang(
            "auto x = [&]<typename T>(T a) mutable {1, 2}",
            MacroLang::Cpp
        ),
        "auto x = [&]<typename T>(T a) mutable {1, 2}"
    );
    assert_eq!(
        fmt_flat_lang("void f() ::ns {1}", MacroLang::Cpp),
        "void f() ::ns{1}"
    );
    assert_eq!(
        fmt_flat_lang("void f() + {1}", MacroLang::Cpp),
        "void f() + {1}"
    );
    assert_eq!(
        fmt_flat_lang("void f() 1 {1}", MacroLang::Cpp),
        "void f() 1 {1}"
    );
    assert_eq!(
        fmt_flat_lang("std::vector<int>{1, 2}", MacroLang::Cpp),
        "std::vector<int>{1, 2}"
    );
    assert_eq!(
        fmt_flat_lang("Foo<int> + 1", MacroLang::Cpp),
        "Foo<int> + 1"
    );
    assert_eq!(
        fmt_flat_lang("Foo<Bar<int>, Baz<double>>", MacroLang::Cpp),
        "Foo<Bar<int>, Baz<double>>"
    );
    assert_eq!(
        fmt_flat_lang("struct Point p = {1, 2}", MacroLang::Cpp),
        "struct Point p = {1, 2}"
    );
    assert_eq!(
        fmt_flat_lang("Config{.$N(k) = 1, .b = 2}", MacroLang::Cpp),
        "Config{.%N = 1, .b = 2}"
    );
    assert_eq!(
        fmt_flat_lang("Config{a.b, .c = 1}", MacroLang::Cpp),
        "Config{a.b, .c = 1}"
    );
    assert_eq!(
        fmt_flat_lang("auto x = {1, 2} else", MacroLang::Cpp),
        "auto x = {1, 2} else"
    );
    assert_eq!(
        fmt_flat_lang("template <typename T>\n", MacroLang::Cpp),
        "template <typename T>"
    );
    assert_eq!(fmt_flat_lang("Foo<A < B>", MacroLang::Cpp), "Foo < A < B >");
    // Non-lambda `[&] foo { ... }` is not misclassified as a lambda.
    let non_lambda_input: TokenStream = "Cpp { auto x = [&] foo { return 1; }; }".parse().unwrap();
    assert!(super::super::parse_input(non_lambda_input).is_ok());
    // `template <typename T> [[nodiscard]] export class Box { ... };`
    let templated_class: TokenStream =
        "Cpp { template <typename T> [[nodiscard]] export class $N(c) { int x; }; }"
            .parse()
            .unwrap();
    assert!(super::super::parse_input(templated_class).is_ok());
    // Malformed `do { step(); } while` without parens still parses cleanly.
    let bare_do_while: TokenStream = "Cpp { do { step(); } while cond; }".parse().unwrap();
    assert!(super::super::parse_input(bare_do_while).is_ok());
    // `if (ok) { ... }` with invalid braced init inside tests `is_cpp_braced_initializer` false paths.
    let empty_angle: TokenStream = "Cpp { Bundle<> b; }".parse().unwrap();
    assert!(super::super::parse_input(empty_angle).is_ok());
}

#[test]
fn cpp_layout_groups_accumulate_errors_without_dropping_siblings() {
    let tokens: Vec<TokenTree> =
        "send($L(let), Config{.a = $N(struct), .b = $L(enum)}, std::pair<$T(if), $T(while)>)"
            .parse::<TokenStream>()
            .unwrap()
            .into_iter()
            .collect();
    let err = match tokens_to_format(&tokens, MacroLang::Cpp) {
        Ok(_) => panic!("expected five accumulated errors across C++ layout groups"),
        Err(err) => err,
    };
    let messages: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(messages.len(), 5, "{messages:?}");
    assert!(
        messages[0].contains("invalid $L expression"),
        "{messages:?}"
    );
    assert!(
        messages[1].contains("invalid $N expression"),
        "{messages:?}"
    );
    assert!(
        messages[2].contains("invalid $L expression"),
        "{messages:?}"
    );
    assert!(
        messages[3].contains("invalid $T expression"),
        "{messages:?}"
    );
    assert!(
        messages[4].contains("invalid $T expression"),
        "{messages:?}"
    );
}

#[test]
fn java_formatting_varargs_lambdas_witnesses_arrays_and_control_flow() {
    assert_eq!(
        fmt_flat_lang("void run(String... args)", MacroLang::Java),
        "void run(String... args)"
    );
    assert_eq!(
        fmt_flat_lang("u->u.isActive()", MacroLang::Java),
        "u -> u.isActive()"
    );
    assert_eq!(
        fmt_flat_lang("(a, b)->a + b", MacroLang::Java),
        "(a, b) -> a + b"
    );
    assert_eq!(
        fmt_flat_lang("Collections.<String, Integer>emptyMap()", MacroLang::Java),
        "Collections.<String, Integer>emptyMap()"
    );
    assert_eq!(
        fmt_flat_lang("int x = MAX < LIMIT && FOO > BAR ? 1 : 0", MacroLang::Java),
        "int x = MAX < LIMIT && FOO > BAR ? 1 : 0"
    );
    assert_eq!(
        fmt_flat_lang(
            "@RequestMapping(path = \"/users\", method = RequestMethod.GET)",
            MacroLang::Java
        ),
        "@RequestMapping(path = \"/users\", method = RequestMethod.GET)"
    );
    assert_eq!(
        fmt_flat_lang("int[] xs = {1, 2, 3}", MacroLang::Java),
        "int[] xs = {1, 2, 3}"
    );
    assert_eq!(
        fmt_flat_lang("int[] xs = new int[] {1, 2, 3}", MacroLang::Java),
        "int[] xs = new int[] {1, 2, 3}"
    );
    assert_eq!(
        fmt_flat_lang("Map<String, Integer> m = new HashMap<>()", MacroLang::Java),
        "Map<String, Integer> m = new HashMap<>()"
    );
    assert_eq!(
        fmt_flat_lang("Collections.<\nString\n>emptyList()", MacroLang::Java),
        "Collections.<String>emptyList()"
    );
    assert_eq!(
        fmt_flat_lang("Collections::<String>singletonList", MacroLang::Java),
        "Collections::<String>singletonList"
    );
    assert_eq!(
        fmt_flat_lang("<T> T work(T x)", MacroLang::Java),
        "<T> T work(T x)"
    );
    assert_eq!(
        fmt_flat_lang("default <T> T map(T x)", MacroLang::Java),
        "default <T> T map(T x)"
    );
    assert_eq!(
        fmt_flat_lang("default <\nT\n> T map(T x)", MacroLang::Java),
        "default <T> T map(T x)"
    );
    assert_eq!(
        fmt_flat_lang("@ann <T> T lowerAnnWork(T x)", MacroLang::Java),
        "@ann <T> T lowerAnnWork(T x)"
    );
    assert_eq!(
        fmt_flat_lang("synchronized <T> void sync(T x)", MacroLang::Java),
        "synchronized <T> void sync(T x)"
    );
    assert_eq!(
        fmt_flat_lang("native <T> T nativeWork(T x)", MacroLang::Java),
        "native <T> T nativeWork(T x)"
    );
    assert_eq!(
        fmt_flat_lang("strictfp <T> void fp(T x)", MacroLang::Java),
        "strictfp <T> void fp(T x)"
    );
    assert_eq!(
        fmt_flat_lang("@Override <T> T work(T x)", MacroLang::Java),
        "@Override <T> T work(T x)"
    );
    assert_eq!(
        fmt_flat_lang("public @Ann(1) <T> T work(T x)", MacroLang::Java),
        "public @Ann(1) <T> T work(T x)"
    );
    for compound in [
        "total += computeValue(a, b)",
        "count -= 1",
        "scale *= 2",
        "ratio /= 2",
        "rem %= 5",
        "bits &= mask",
        "flags |= mask",
        "xor ^= mask",
        "bits <<= 2",
        "bits >>= 2",
        "bits >>>= 2",
    ] {
        assert_eq!(fmt_flat_lang(compound, MacroLang::Java), compound);
    }
    assert_eq!(
        fmt_flat_lang("@Roles({\"admin\", \"user\"})", MacroLang::Java),
        "@Roles({\"admin\", \"user\"})"
    );
    assert_eq!(
        fmt_flat_lang("@Roles(value = {\"admin\", \"user\"})", MacroLang::Java),
        "@Roles(value = {\"admin\", \"user\"})"
    );

    for src in [
        "Java { try { work(); } catch (IOException e) { handle(e); } finally { cleanup(); } }",
        "Java { do { step(); } while (running); }",
        "Java { do { step(); } while (running) }",
        "Java { Runnable cb = () -> { work(); }; }",
        "Java { Runnable anon = new Runnable() { @Override public void run() { work(); } }; }",
        "Java { int[] xs = {\n 1,\n 2\n}; }",
        "Java { int[] ys = new int[] {\n 1,\n 2\n}; }",
        "Java { var x = $C(expr); }",
        "Java { var x = $L(\"1\"); }",
        "Java { return 1; }",
    ] {
        let input: TokenStream = src.parse().unwrap();
        assert!(
            super::super::parse_input(input).is_ok(),
            "failed to parse Java input: {src}"
        );
    }

    // Missing `{` after `catch` or `finally` reports a clear error.
    for bad in [
        "Java { try { work(); } catch (IOException e) }",
        "Java { try { work(); } finally }",
    ] {
        let input: TokenStream = bad.parse().unwrap();
        let err = match super::super::parse_input(input) {
            Ok(_) => panic!("expected parse error for {bad}"),
            Err(err) => err,
        };
        assert!(
            err.to_string()
                .contains("expected `{` after `catch`/`finally`"),
            "unexpected error for {bad}: {err}"
        );
    }
}

#[test]
fn java_attached_equals_and_layout_accumulate_multiple_errors() {
    let input: TokenStream =
        "Java { $T(let) $N(struct) = compute($L(enum), $N(impl)) $comment(for); }"
            .parse()
            .unwrap();
    let err = match super::super::parse_input(input) {
        Ok(_) => panic!("expected accumulated errors in Java attached-equals statement"),
        Err(err) => err,
    };
    let messages: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(messages.len(), 5, "{messages:?}");
    assert!(
        messages[0].contains("invalid $T expression"),
        "{messages:?}"
    );
    assert!(
        messages[1].contains("invalid $N expression"),
        "{messages:?}"
    );
    assert!(
        messages[2].contains("invalid $L expression"),
        "{messages:?}"
    );
    assert!(
        messages[3].contains("invalid $N expression"),
        "{messages:?}"
    );
    assert!(
        messages[4].contains("invalid $comment expression"),
        "{messages:?}"
    );
}

#[test]
fn lua_structured_groups_spacing_and_table_classification() {
    assert!(LayoutPlan::LuaHuggingCall.owns_open_delimiter());

    // Python relative-import regression: `DotArg` must keep `.$N(pkg)` tight.
    assert_eq!(
        fmt_flat_lang("from .$N(pkg) import sibling", MacroLang::Python),
        "from .%N import sibling"
    );
    assert_eq!(
        fmt_flat_lang("from ..$N(pkg) import sibling", MacroLang::Python),
        "from ..%N import sibling"
    );

    assert_eq!(
        fmt_flat_lang("\"Hello, \"..name..\"!\"", MacroLang::Lua),
        "\"Hello, \" .. name .. \"!\""
    );
    assert_eq!(
        fmt_flat_lang("\"Hello, \"..$N(name)", MacroLang::Lua),
        "\"Hello, \" .. %N"
    );
    assert_eq!(fmt_flat_lang("$N(a)..$N(b)", MacroLang::Lua), "%N .. %N");
    assert_eq!(fmt_flat_lang("a..#b", MacroLang::Lua), "a .. #b");
    assert_eq!(fmt_flat_lang("a..-1", MacroLang::Lua), "a .. -1");
    assert_eq!(fmt_flat_lang("a..~b", MacroLang::Lua), "a .. ~b");
    assert_eq!(fmt_flat_lang("a~~b", MacroLang::Lua), "a ~ ~b");
    assert_eq!(fmt_flat_lang("a~-b", MacroLang::Lua), "a ~ -b");
    assert_eq!(fmt_flat_lang("a~#b", MacroLang::Lua), "a ~ #b");
    assert_eq!(fmt_flat_lang("...+1", MacroLang::Lua), "... + 1");
    assert_eq!(fmt_flat_lang("...~1", MacroLang::Lua), "... ~ 1");
    assert_eq!(fmt_flat_lang("...==nil", MacroLang::Lua), "... == nil");
    assert_eq!(fmt_flat_lang("... - 1", MacroLang::Lua), "... - 1");
    assert_eq!(fmt_flat_lang("...-1", MacroLang::Lua), "... - 1");
    assert_eq!(fmt_flat_lang("... * 2", MacroLang::Lua), "... * 2");
    assert_eq!(fmt_flat_lang("... & 1", MacroLang::Lua), "... & 1");
    assert_eq!(
        fmt_flat_lang("not(a and b)", MacroLang::Lua),
        "not (a and b)"
    );
    assert_eq!(
        fmt_flat_lang("a and(b or c)", MacroLang::Lua),
        "a and (b or c)"
    );
    assert_eq!(fmt_flat_lang("a or(b)", MacroLang::Lua), "a or (b)");
    assert_eq!(
        fmt_flat_lang("not({ a = 1 })", MacroLang::Lua),
        "not ({ a = 1 })"
    );
    assert_eq!(
        fmt_flat_lang("elseif(x > 0) then", MacroLang::Lua),
        "elseif (x > 0) then"
    );
    assert_eq!(fmt_flat_lang("until(done)", MacroLang::Lua), "until (done)");
    assert_eq!(fmt_flat_lang("a.b.c", MacroLang::Lua), "a.b.c");
    assert_eq!(
        fmt_flat_lang("function printf(fmt, ...)", MacroLang::Lua),
        "function printf(fmt, ...)"
    );
    assert_eq!(
        fmt_flat_lang("local args = {...}", MacroLang::Lua),
        "local args = { ... }"
    );
    assert_eq!(
        fmt_flat_lang("local v = ... or 1", MacroLang::Lua),
        "local v = ... or 1"
    );
    assert_eq!(
        fmt_flat_lang("local s = ... .. \"!\"", MacroLang::Lua),
        "local s = ... .. \"!\""
    );
    assert_eq!(
        fmt_flat_lang("local t = a .. ...", MacroLang::Lua),
        "local t = a .. ..."
    );
    assert_eq!(
        fmt_flat_lang("local neq = x ~= 0", MacroLang::Lua),
        "local neq = x ~= 0"
    );
    assert_eq!(
        fmt_flat_lang("local bxor = a ~ b", MacroLang::Lua),
        "local bxor = a ~ b"
    );
    assert_eq!(
        fmt_flat_lang("local bxor_lit = 1 ~ 2", MacroLang::Lua),
        "local bxor_lit = 1 ~ 2"
    );
    assert_eq!(
        fmt_flat_lang("local neg_bnot = -~x", MacroLang::Lua),
        "local neg_bnot = -~x"
    );
    assert_eq!(
        fmt_flat_lang("local semi_tbl = { a = 1; b = 2 }", MacroLang::Lua),
        "local semi_tbl = {a = 1; b = 2}"
    );
    assert_eq!(
        fmt_flat_lang("foo((a + b))", MacroLang::Lua),
        "foo((a + b))"
    );
    assert_eq!(
        fmt_flat_lang("local x = $W a", MacroLang::Lua),
        "local x = a"
    );
    assert_eq!(
        fmt_flat_lang("local function f(a, b)", MacroLang::Lua),
        "local function f(a, b)"
    );
    assert_eq!(fmt_flat_lang("local = 1", MacroLang::Lua), "local = 1");
    assert_eq!(fmt_flat_lang("local x =", MacroLang::Lua), "local x =");
    assert_eq!(
        fmt_flat_lang("local bxor = (a + b)~c", MacroLang::Lua),
        "local bxor = (a + b) ~ c"
    );
    assert_eq!(
        fmt_flat_lang("local bnot = ~x", MacroLang::Lua),
        "local bnot = ~x"
    );
    assert_eq!(
        fmt_flat_lang("local combo = a ~ ~b", MacroLang::Lua),
        "local combo = a ~ ~b"
    );
    assert_eq!(
        fmt_flat_lang("local neg = a and -(b + c)", MacroLang::Lua),
        "local neg = a and -(b + c)"
    );
    assert_eq!(
        fmt_flat_lang("local sub = #{ 1, 2 } - 1", MacroLang::Lua),
        "local sub = #{ 1, 2 } - 1"
    );
    assert_eq!(fmt_flat_lang("::done::", MacroLang::Lua), "::done::");
    assert_eq!(
        fmt_flat_lang("::$N(label):: return 1", MacroLang::Lua),
        "::%N:: return 1"
    );
    assert_eq!(
        fmt_flat_lang("local f = function (a, b)", MacroLang::Lua),
        "local f = function(a, b)"
    );
    assert_eq!(
        fmt_flat_lang(
            "create_client({ host = \"localhost\", port = 8080 })",
            MacroLang::Lua
        ),
        "create_client({ host = \"localhost\", port = 8080 })"
    );

    // Table calls and operators classify `{ ... }` as Literal while keeping
    // `function ...(...) { ... }` and control flow as ControlFlow.
    for src in [
        "Lua { foo { a = 1, b = 2 } }",
        "Lua { M.foo { a = 1, b = 2 } }",
        "Lua { obj:method { a = 1, b = 2 } }",
        "Lua { M.foo(x) { a = 1, b = 2 } }",
        "Lua { handlers[k] { a = 1, b = 2 } }",
        "Lua { $N(fn_name) { a = 1, b = 2 } }",
        "Lua { M.$N(fn_name) { a = 1, b = 2 } }",
        "Lua { local r = M.foo { a = 1, b = 2 } }",
        "Lua { return foo { a = 1, b = 2 } }",
        "Lua { local r = 1 + foo { a = 1, b = 2 } }",
        "Lua { M.foo {\n a = 1,\n b = 2,\n}; }",
        "Lua { local x = $if(flag) { 1 } $else { 2 } }",
        "Lua { local t = {\n a = 1,\n $for(item in items) { $N(item) }\n} }",
        "Lua { local t = { $for(item in items; separator = \", \", trailing = true) { $N(item) } } }",
        "Lua { local q = total $L(\"//\") page_size }",
        "Lua { if foo { a = 1 } and bar { b = 2 } then { start() } }",
        "Lua { if foo { a = 1 } $+\n then { start() } }",
        "Lua { if foo { a = 1 } and\n bar { b = 2 } then { start() } }",
        "Lua { if foo { a = 1 } +\n bar then { start() } }",
        "Lua { local val = $N(callee)(first_arg, second_arg) }",
        "Lua { function f() { print(1) } }",
        "Lua { for k, v in iter { a = 1 } do { print(k, v) } }",
        "Lua { while check { a = 1 } do { tick() } }",
        "Lua { repeat { x = x - 1 } until x == 0; }",
        "Lua { repeat { step() } until a $+\n and b\n next_call() }",
        "Lua { local n = #{ 1, 2, 3 } }",
        "Lua { local c = cfg or { a = 1 } }",
        "Lua { local c = cond and { a = 1 } or { b = 2 } }",
        "Lua { local t = { a = 1 }; }",
        "Lua { local t = {\n a = 1,\n b = 2,\n} }",
        "Lua { local t = {\n a = 1,\n\n b = 2,\n} }",
        "Lua { local x = $C(expr) }",
        "Lua { local x = $L(\"1\") }",
        "Lua { local x = (a + b) }",
        "Lua { local x = a, b }",
        "Lua { local f = function(a, b) { return a + b } }",
        "Lua { function M.f(a, b) { return a + b } }",
        "Lua { function M:f(a, b) { return a + b } }",
        "Lua { local function f(a, b) { return a + b } }",
        "Lua { if foo { a = 1 } then { return 1 } }",
        "Lua { if ready { start() } }",
        "Lua { repeat { x = x - 1 } until x == 0 }",
    ] {
        let input: TokenStream = src.parse().unwrap();
        assert!(
            super::super::parse_input(input).is_ok(),
            "failed to parse Lua input: {src}"
        );
    }
}

#[test]
fn lua_attached_equals_tables_calls_and_repeat_accumulate_multiple_errors() {
    let assign_input: TokenStream =
        "Lua { local $N(struct) = compute($L(enum), { key = $L(impl) }) $comment(for) }"
            .parse()
            .unwrap();
    let assign_err = match super::super::parse_input(assign_input) {
        Ok(_) => panic!("expected accumulated errors in Lua attached-equals statement"),
        Err(err) => err,
    };
    let assign_messages: Vec<String> = assign_err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(assign_messages.len(), 4, "{assign_messages:?}");
    assert!(
        assign_messages[0].contains("invalid $N expression"),
        "{assign_messages:?}"
    );
    assert!(
        assign_messages[1].contains("invalid $L expression"),
        "{assign_messages:?}"
    );
    assert!(
        assign_messages[2].contains("invalid $L expression"),
        "{assign_messages:?}"
    );
    assert!(
        assign_messages[3].contains("invalid $comment expression"),
        "{assign_messages:?}"
    );

    let repeat_input: TokenStream =
        "Lua { repeat $comment(let) { local a = $L(struct) } until $N(enum) == 0 }"
            .parse()
            .unwrap();
    let repeat_err = match super::super::parse_input(repeat_input) {
        Ok(_) => panic!("expected accumulated errors in Lua repeat-until"),
        Err(err) => err,
    };
    let repeat_messages: Vec<String> = repeat_err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(repeat_messages.len(), 3, "{repeat_messages:?}");
    assert!(
        repeat_messages[0].contains("invalid $comment expression"),
        "{repeat_messages:?}"
    );
    assert!(
        repeat_messages[1].contains("invalid $L expression"),
        "{repeat_messages:?}"
    );
    assert!(
        repeat_messages[2].contains("invalid $N expression"),
        "{repeat_messages:?}"
    );
}

#[test]
fn swift_policy_handles_groups_generics_spacing_and_attached_equals() {
    // Leading-dot implicit member expressions vs member access chains.
    for (src, expected) in [
        ("case .a:", "case .a:"),
        ("return .none", "return .none"),
        ("let c: Color = .red", "let c: Color = .red"),
        ("foo(bar: .baz)", "foo(bar: .baz)"),
        ("foo(bar:.baz)", "foo(bar: .baz)"),
        ("x == .done", "x == .done"),
        ("try? .none", "try? .none"),
        ("try! .none", "try! .none"),
        ("x as? .Sub", "x as? .Sub"),
        ("user.profile.name", "user.profile.name"),
        ("user?.profile?.name", "user?.profile?.name"),
        ("url!.path", "url!.path"),
        ("self.count", "self.count"),
        ("Self.defaultValue", "Self.defaultValue"),
        ("Box<Int>.empty", "Box<Int>.empty"),
        ("case .$N(variant):", "case .%N:"),
        ("[.red, .blue]", "[.red, .blue]"),
    ] {
        assert_eq!(fmt_flat_lang(src, MacroLang::Swift), expected, "{src}");
    }

    // Range operators `...` and `..<` (binary, prefix partial, postfix partial).
    for (src, expected) in [
        ("0..<10", "0..<10"),
        ("a..<b", "a..<b"),
        ("...10", "...10"),
        ("..<10", "..<10"),
        ("0...10", "0...10"),
        ("case ...10:", "case ...10:"),
        ("case ..<10:", "case ..<10:"),
        (
            "let r = 1... as PartialRangeFrom<Int>",
            "let r = 1... as PartialRangeFrom<Int>",
        ),
        ("arr[0..<count]", "arr[0..<count]"),
        ("arr[...index]", "arr[...index]"),
        ("arr[..<index]", "arr[..<index]"),
        ("func sum(_ xs: Int...)", "func sum(_ xs: Int...)"),
    ] {
        assert_eq!(fmt_flat_lang(src, MacroLang::Swift), expected, "{src}");
    }

    // Spaced `->`, compact `:` normalization vs `#selector`/unapplied labels, `try?` unary minus,
    // `for (...)` colon context, inline closure padding, and comparison downgrading.
    for (src, expected) in [
        (
            "let f: (Int) -> Int = { item in item * 2 }",
            "let f: (Int) -> Int = { item in item * 2 }",
        ),
        ("let f: (Int)->Int", "let f: (Int) -> Int"),
        ("func f()->Int", "func f() -> Int"),
        ("foo(label:value)", "foo(label: value)"),
        (
            "let d: [String:Int] = [\"a\":1]",
            "let d: [String: Int] = [\"a\": 1]",
        ),
        ("#selector(Foo.bar(_:baz:))", "#selector(Foo.bar(_:baz:))"),
        ("foo(a:b:)", "foo(a:b:)"),
        ("@objc(myMethod:)", "@objc(myMethod:)"),
        ("try? -(a + b)", "try? -(a + b)"),
        ("try! -(a + b)", "try! -(a + b)"),
        (
            "let x = cond ? try? work() : nil",
            "let x = cond ? try? work() : nil",
        ),
        (
            "for (k: String, v: Int) in pairs",
            "for (k: String, v: Int) in pairs",
        ),
        ("MAX < LIMIT && FOO > BAR", "MAX < LIMIT && FOO > BAR"),
        ("foo(A < B, C > D)", "foo(A < B, C > D)"),
        ("A<B && C>D", "A < B && C > D"),
        ("Box<Int> + 1", "Box<Int> + 1"),
        ("Box<(Int) -> String>", "Box<(Int) -> String>"),
        ("$T(base)<Int, String>", "%T<Int, String>"),
        (
            "private(set) var value = compute(a: 1, b: 2)",
            "private(set) var value = compute(a: 1, b: 2)",
        ),
        (
            "typealias Pair<A, B> = (A, B)",
            "typealias Pair<A, B> = (A, B)",
        ),
        ("init?<T>(value: T)", "init?<T>(value: T)"),
        (
            "subscript(row: Int, col: Int) -> Int",
            "subscript(row: Int, col: Int) -> Int",
        ),
        ("let empty = {}", "let empty = {}"),
        ("let emptyDict = [:]", "let emptyDict = [:]"),
        ("let emptyArr: [Int] = []", "let emptyArr: [Int] = []"),
        ("let ctor = [String: Int]()", "let ctor = [String: Int]()"),
        ("let meta = [Int].self", "let meta = [Int].self"),
        ("init<T>(value: T)", "init<T>(value: T)"),
        ("init!<T>(value: T)", "init!<T>(value: T)"),
        (
            "let boxed: Box<[Int]> = Box()",
            "let boxed: Box<[Int]> = Box()",
        ),
        ("let cast = value as? [Int]", "let cast = value as? [Int]"),
        (
            "let matrixVal = matrix[row, col]",
            "let matrixVal = matrix[row, col]",
        ),
        ("let single = arr[0]", "let single = arr[0]"),
        ("let xs = [a, b,]", "let xs = [a, b,]"),
        ("let one = [a,]", "let one = [a,]"),
        ("let x = $C(expr)", "let x = %L"),
        ("let x = $L(\"1\")", "let x = %L"),
        (
            "let x = if cond { a } else { b }",
            "let x = if cond { a } else { b }",
        ),
        ("let x = do { work() }", "let x = do { work() }"),
        (
            "let x = { (n: Int) -> Int in n * 2 }",
            "let x = { (n: Int) -> Int in n * 2 }",
        ),
        ("let x = { a in a }", "let x = { a in a }"),
        (
            "let capture = { [weak self] item in self?.run(item) }",
            "let capture = { [weak self] item in self?.run(item) }",
        ),
        ("let spaced = a + $W b", "let spaced = a + b"),
        ("let multi = Box<\nInt\n>()", "let multi = Box<Int>()"),
        ("let cmpLit = A<B> 1", "let cmpLit = A < B > 1"),
        ("let cmpIdent = A<B> C", "let cmpIdent = A < B > C"),
        ("let cmpKw = A<if> B", "let cmpKw = A < if > B"),
        ("let cmpSemi = A<B; C>", "let cmpSemi = A < B; C >"),
        (
            "struct Box<T> where T: Comparable",
            "struct Box<T> where T: Comparable",
        ),
        ("public func work() -> Int", "public func work() -> Int"),
        (
            "let multiLine = first\n+ second",
            "let multiLine = first + second",
        ),
        (
            "foo($for(x in xs; separator = \", \") { $L(x) })",
            "foo(%L)",
        ),
        ("x = compute(a: 1, b: 2)", "x = compute(a: 1, b: 2)"),
        ("return value", "return value"),
        (
            "FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)",
            "FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)",
        ),
        (
            "NotificationCenter.default.post(name: .changed, object: nil)",
            "NotificationCenter.default.post(name: .changed, object: nil)",
        ),
        (
            "let range = obj.default...end",
            "let range = obj.default...end",
        ),
        (
            "guard let x = raw as? Box<Int> else",
            "guard let x = raw as? Box<Int> else",
        ),
        ("struct Box<T: ~Copyable>", "struct Box<T: ~Copyable>"),
        (
            "typealias Items = [VeryLongElementTypeName]",
            "typealias Items = [VeryLongElementTypeName]",
        ),
        (
            "typealias Lookup = [VeryLongKeyTypeName: VeryLongValueTypeName]",
            "typealias Lookup = [VeryLongKeyTypeName: VeryLongValueTypeName]",
        ),
        (
            "let cb: ([VeryLongElementTypeName]) -> Void",
            "let cb: ([VeryLongElementTypeName]) -> Void",
        ),
        (
            "let asyncCb: ([VeryLongElementTypeName]) async throws -> Void",
            "let asyncCb: ([VeryLongElementTypeName]) async throws -> Void",
        ),
        (
            "func f() -> ([VeryLongElementTypeName], Int)",
            "func f() -> ([VeryLongElementTypeName], Int)",
        ),
        (
            "let picked = cond ? [a] : [b]",
            "let picked = cond ? [a] : [b]",
        ),
        ("return cond ? ([a]) : ([b])", "return cond ? ([a]) : ([b])"),
        (
            "public typealias MultiLineAlias =\n[VeryLongElementTypeName]",
            "public typealias MultiLineAlias = [VeryLongElementTypeName]",
        ),
        (
            "([VeryLongElementTypeName]) async throws(MyError) -> Void",
            "([VeryLongElementTypeName]) async throws(MyError) -> Void",
        ),
    ] {
        assert_eq!(fmt_flat_lang(src, MacroLang::Swift), expected, "{src}");
    }

    // `typealias Name = [T]` uses `AttachedEqualsRhs` and does NOT wrap `[T]` as a CollectionLiteral.
    let ts: TokenStream = "typealias Items = [VeryLongElementTypeName]"
        .parse()
        .unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let (_, args) = tokens_to_format(&tokens, MacroLang::Swift)
        .unwrap()
        .into_parts();
    assert!(matches!(
        args.as_slice(),
        [QuoteArg::Layout {
            spec: LayoutPlan::AttachedEqualsRhs,
            code,
        }] if code.format() == "[VeryLongElementTypeName]" && code.args().is_empty()
    ));

    // Callable parameter `[VeryLongType]` stays unstructured type bracket, not CollectionLiteral.
    let ts: TokenStream = "let cb: ([VeryLongType]) -> Void".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let formatted = tokens_to_format(&tokens, MacroLang::Swift).unwrap();
    assert_eq!(formatted.format(), "let cb: ([VeryLongType]) -> Void");
    assert!(formatted.args().is_empty());

    // Tuple return type `([VeryLongType], Int)` wraps on commas while keeping `[VeryLongType]` unstructured.
    let ts: TokenStream = "func f() -> ([VeryLongType], Int)".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let (_, args) = tokens_to_format(&tokens, MacroLang::Swift)
        .unwrap()
        .into_parts();
    assert!(matches!(
        args.as_slice(),
        [QuoteArg::Layout {
            spec: LayoutPlan::Delimited(layout),
            code,
        }] if layout.flat_prefix == "("
            && layout.trailing_comma == crate::ir::TrailingCommaPolicy::Never
            && code.format() == "[VeryLongType],%WInt"
            && code.args().is_empty()
    ));

    // `guard let x = raw as? Box<Int> else` keeps `<Int>` as structured generic layout.
    let ts: TokenStream = "guard let x = raw as? Box<Int> else".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let (_, args) = tokens_to_format(&tokens, MacroLang::Swift)
        .unwrap()
        .into_parts();
    assert!(matches!(
        args.as_slice(),
        [QuoteArg::Layout {
            spec: LayoutPlan::Delimited(layout),
            ..
        }] if layout.flat_prefix == "<" && layout.flat_suffix == ">"
    ));

    // `struct Box<T: ~Copyable>` keeps `<T: ~Copyable>` as structured generic layout.
    let ts: TokenStream = "struct Box<T: ~Copyable>".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let (_, args) = tokens_to_format(&tokens, MacroLang::Swift)
        .unwrap()
        .into_parts();
    assert!(matches!(
        args.as_slice(),
        [QuoteArg::Layout {
            spec: LayoutPlan::Delimited(layout),
            ..
        }] if layout.flat_prefix == "<" && layout.flat_suffix == ">"
    ));

    // Verify trailing-comma and layout plans directly.
    let ts: TokenStream = "[first, second]".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let (_, args) = tokens_to_format(&tokens, MacroLang::Swift)
        .unwrap()
        .into_parts();
    assert!(matches!(
        args.as_slice(),
        [QuoteArg::Layout {
            spec: LayoutPlan::Delimited(layout),
            ..
        }] if layout.trailing_comma == crate::ir::TrailingCommaPolicy::IfBroken
    ));

    let ts: TokenStream = "[onlyOne]".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let (_, args) = tokens_to_format(&tokens, MacroLang::Swift)
        .unwrap()
        .into_parts();
    assert!(matches!(
        args.as_slice(),
        [QuoteArg::Layout {
            spec: LayoutPlan::Delimited(layout),
            ..
        }] if layout.trailing_comma == crate::ir::TrailingCommaPolicy::Never
    ));

    // Inline comment uses 2 spaces (`spacesBeforeEndOfLineComments: 2`) and `BreakParent` in layout.
    let ts: TokenStream = "let x = 1 $comment(\"note\")".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let (_, args) = tokens_to_format(&tokens, MacroLang::Swift)
        .unwrap()
        .into_parts();
    assert!(matches!(
        args.last(),
        Some(QuoteArg::LineSuffixComment {
            leading_ws: "  ",
            width_mode: crate::ir::LineSuffixWidthMode::IgnoreWidth,
            break_policy: crate::ir::LineSuffixBreakPolicy::KeepParent,
            alignable: false,
            ..
        })
    ));

    let ts: TokenStream = "foo(a: 1, $comment(\"a\") b: 2)".parse().unwrap();
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let (_, args) = tokens_to_format(&tokens, MacroLang::Swift)
        .unwrap()
        .into_parts();
    let Some(QuoteArg::Layout { code, .. }) = args.first() else {
        panic!("expected delimited call layout");
    };
    assert!(matches!(
        code.args().first(),
        Some(QuoteArg::LineSuffixComment {
            leading_ws: "  ",
            width_mode: crate::ir::LineSuffixWidthMode::IgnoreWidth,
            break_policy: crate::ir::LineSuffixBreakPolicy::BreakParent,
            alignable: false,
            ..
        })
    ));
}

#[test]
fn swift_attached_equals_and_layout_accumulate_multiple_errors() {
    let input: TokenStream =
        "Swift { let $N(struct): $T(let) = compute($L(enum), $N(impl)) $comment(for) }"
            .parse()
            .unwrap();
    let err = match super::super::parse_input(input) {
        Ok(_) => panic!("expected accumulated errors in Swift attached-equals statement"),
        Err(err) => err,
    };
    let messages: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(messages.len(), 5, "{messages:?}");
    assert!(
        messages[0].contains("invalid $N expression"),
        "{messages:?}"
    );
    assert!(
        messages[1].contains("invalid $T expression"),
        "{messages:?}"
    );
    assert!(
        messages[2].contains("invalid $L expression"),
        "{messages:?}"
    );
    assert!(
        messages[3].contains("invalid $N expression"),
        "{messages:?}"
    );
    assert!(
        messages[4].contains("invalid $comment expression"),
        "{messages:?}"
    );

    // Multi-error accumulation inside Swift generic and collection layout groups.
    let input: TokenStream =
        "Swift { let m: Dictionary<$T(let), $T(struct)> = [$L(enum), $N(impl)] }"
            .parse()
            .unwrap();
    let err = match super::super::parse_input(input) {
        Ok(_) => panic!("expected accumulated errors across Swift generic and array groups"),
        Err(err) => err,
    };
    let messages: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(messages.len(), 4, "{messages:?}");
}

#[test]
fn kotlin_formatting_generics_operators_labels_colons_and_lambdas() {
    // Supertype, generic bound, where, and constructor delegation ` : ` spacing.
    assert_eq!(
        fmt_flat_lang("class Child : Base(), Contract", MacroLang::Kotlin),
        "class Child : Base(), Contract"
    );
    assert_eq!(
        fmt_flat_lang(
            "data class Success<T>(val value: T) : Result<T>()",
            MacroLang::Kotlin
        ),
        "data class Success<T>(val value: T) : Result<T>()"
    );
    assert_eq!(
        fmt_flat_lang("object Singleton : Runnable", MacroLang::Kotlin),
        "object Singleton : Runnable"
    );
    assert_eq!(
        fmt_flat_lang("val r: Runnable = object : Runnable", MacroLang::Kotlin),
        "val r: Runnable = object : Runnable"
    );
    assert_eq!(
        fmt_flat_lang(
            "constructor(name: String) : this(name, 0)",
            MacroLang::Kotlin
        ),
        "constructor(name: String) : this(name, 0)"
    );
    assert_eq!(
        fmt_flat_lang(
            "fun <T : Comparable<T>, U> work(x: T): U where T : Serializable, U : Closeable",
            MacroLang::Kotlin
        ),
        "fun <T : Comparable<T>, U> work(x: T): U where T : Serializable, U : Closeable"
    );
    assert_eq!(
        fmt_flat_lang("fun <\nT : Bound\n> work(x: T): T", MacroLang::Kotlin),
        "fun <T : Bound> work(x: T): T"
    );
    assert_eq!(
        fmt_flat_lang("val <T> List<T>.lastIndex: Int", MacroLang::Kotlin),
        "val <T> List<T>.lastIndex: Int"
    );

    // Kotlin modifiers before generic declarations and comparison downgrading.
    for modifier in [
        "operator", "infix", "tailrec", "external", "expect", "actual", "open", "inline", "suspend",
    ] {
        let src = format!("{modifier} fun <T> work(x: T): T");
        assert_eq!(fmt_flat_lang(&src, MacroLang::Kotlin), src);
    }
    for modifier in ["data", "inner", "value", "enum", "annotation", "sealed"] {
        let src = format!("{modifier} class Box<T>");
        assert_eq!(fmt_flat_lang(&src, MacroLang::Kotlin), src);
    }
    assert_eq!(
        fmt_flat_lang(
            "inline fun <reified T> parse(raw: String): T",
            MacroLang::Kotlin
        ),
        "inline fun <reified T> parse(raw: String): T"
    );
    assert_eq!(
        fmt_flat_lang("val check = MAX < LIMIT && FOO > BAR", MacroLang::Kotlin),
        "val check = MAX < LIMIT && FOO > BAR"
    );
    assert_eq!(
        fmt_flat_lang("val cmp = MAX < 10 && FOO > 0", MacroLang::Kotlin),
        "val cmp = MAX < 10 && FOO > 0"
    );

    // Tight `!!`, spaced `->`, tight `..<`, use-site `@field:$T(...)`, labels, and `::`.
    assert_eq!(
        fmt_flat_lang("val len = name!!.length", MacroLang::Kotlin),
        "val len = name!!.length"
    );
    assert_eq!(
        fmt_flat_lang("val next = x!! + 1", MacroLang::Kotlin),
        "val next = x!! + 1"
    );
    assert_eq!(
        fmt_flat_lang("val diff = x!! - 1", MacroLang::Kotlin),
        "val diff = x!! - 1"
    );
    assert_eq!(
        fmt_flat_lang("val cast = x!! as Int", MacroLang::Kotlin),
        "val cast = x!! as Int"
    );
    assert_eq!(
        fmt_flat_lang("val chained = foo()!!.bar", MacroLang::Kotlin),
        "val chained = foo()!!.bar"
    );
    assert_eq!(
        fmt_flat_lang("val negated = !!flag", MacroLang::Kotlin),
        "val negated = !!flag"
    );
    assert_eq!(
        fmt_flat_lang(
            "val fnType: (Int) -> Unit = { x->x + 1 }",
            MacroLang::Kotlin
        ),
        "val fnType: (Int) -> Unit = { x -> x + 1 }"
    );
    assert_eq!(
        fmt_flat_lang("val range = 0..<n", MacroLang::Kotlin),
        "val range = 0..<n"
    );
    assert_eq!(
        fmt_flat_lang("val dynRange = 0..<$N(limit)", MacroLang::Kotlin),
        "val dynRange = 0..<%N"
    );
    assert_eq!(
        fmt_flat_lang("@field:$T(ann)(\"id\") val id: String", MacroLang::Kotlin),
        "@field:%T(\"id\") val id: String"
    );
    assert_eq!(
        fmt_flat_lang("@pkg.Ann(\"a\", \"b\") fun f()", MacroLang::Kotlin),
        "@pkg.Ann(\"a\", \"b\") fun f()"
    );
    assert_eq!(
        fmt_flat_lang("return@forEach", MacroLang::Kotlin),
        "return@forEach"
    );
    assert_eq!(
        fmt_flat_lang("return@$N(label)", MacroLang::Kotlin),
        "return@%N"
    );
    assert_eq!(
        fmt_flat_lang("loop@ for (x in xs)", MacroLang::Kotlin),
        "loop@ for (x in xs)"
    );
    assert_eq!(
        fmt_flat_lang("$N(lbl)@ for (x in xs)", MacroLang::Kotlin),
        "%N@ for (x in xs)"
    );
    assert_eq!(
        fmt_flat_lang("val ref1 = ::helper", MacroLang::Kotlin),
        "val ref1 = ::helper"
    );
    assert_eq!(
        fmt_flat_lang("val ref2 = ::$N(helper)", MacroLang::Kotlin),
        "val ref2 = ::%N"
    );
    assert_eq!(
        fmt_flat_lang("val ref3 = String::length", MacroLang::Kotlin),
        "val ref3 = String::length"
    );

    // Subscripts, trailing lambdas, and inline brace padding.
    assert_eq!(
        fmt_flat_lang("val cell = matrix[row, col]", MacroLang::Kotlin),
        "val cell = matrix[row, col]"
    );
    assert_eq!(
        fmt_flat_lang(
            "val evens = items.filter { it > 0 }.map { it * 2 }",
            MacroLang::Kotlin
        ),
        "val evens = items.filter { it > 0 }.map { it * 2 }"
    );
    assert_eq!(
        fmt_flat_lang("val empty = {}", MacroLang::Kotlin),
        "val empty = {}"
    );
    assert_eq!(
        fmt_flat_lang("with(builder) { append(1) }", MacroLang::Kotlin),
        "with(builder) { append(1) }"
    );
    assert_eq!(
        fmt_flat_lang("val f = { x: Int -> x + 1 }", MacroLang::Kotlin),
        "val f = { x: Int -> x + 1 }"
    );
    assert_eq!(
        fmt_flat_lang("val alias = List<(Int) -> String>", MacroLang::Kotlin),
        "val alias = List<(Int) -> String>"
    );
    assert_eq!(
        fmt_flat_lang(
            "fun expr(a: Int, b: Int): Int = compute(a, b)",
            MacroLang::Kotlin
        ),
        "fun expr(a: Int, b: Int): Int = compute(a, b)"
    );
    assert_eq!(
        fmt_flat_lang(
            "typealias PairList<K, V> = Map<K, List<V>>",
            MacroLang::Kotlin
        ),
        "typealias PairList<K, V> = Map<K, List<V>>"
    );

    // Control-flow and bare `$C`/`$L` RHS stay out of attached-equals wrapping.
    for src in [
        "Kotlin { val x = $C(expr) }",
        "Kotlin { val x = $L(\"1\") }",
        "Kotlin { val x = if (ok) 1 else 2 }",
        "Kotlin { val x = when (k) { 0 -> 1 } }",
        "Kotlin { try { work() } catch (e: IOException) { handle(e) } finally { cleanup() } }",
        "Kotlin { do { step() } while (running) }",
        "Kotlin { do { step() } while (running); }",
        "Kotlin { with(b) {\n append(1)\n } }",
        "Kotlin { get() {\n return 1\n } }",
        "Kotlin { set(v) {\n field = v\n } }",
        "Kotlin { constructor(x: Int) {\n value = x\n } }",
        "Kotlin { val f = {\n val x = 1\n x + 2\n } }",
        "Kotlin { fun noop() {} }",
        "Kotlin { class Empty {} }",
    ] {
        let input: TokenStream = src.parse().unwrap();
        assert!(
            super::super::parse_input(input).is_ok(),
            "failed to parse Kotlin input: {src}"
        );
    }

    // Missing `{` after Kotlin `catch`/`finally` reports a clear error.
    for bad in [
        "Kotlin { try { work() } catch (e: IOException) }",
        "Kotlin { try { work() } finally }",
    ] {
        let input: TokenStream = bad.parse().unwrap();
        let err = match super::super::parse_input(input) {
            Ok(_) => panic!("expected parse error for {bad}"),
            Err(err) => err,
        };
        assert!(
            err.to_string()
                .contains("expected `{` after `catch`/`finally`"),
            "unexpected error for {bad}: {err}"
        );
    }
}

#[test]
fn kotlin_attached_equals_and_layout_groups_accumulate_multiple_errors() {
    let input: TokenStream =
        "Kotlin { val $N(struct): Map<$T(let), $T(while)> = compute($L(enum), arr[$N(impl)]) $comment(for) }"
            .parse()
            .unwrap();
    let err = match super::super::parse_input(input) {
        Ok(_) => panic!("expected accumulated errors in Kotlin attached-equals statement"),
        Err(err) => err,
    };
    let messages: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(messages.len(), 6, "{messages:?}");
    assert!(
        messages[0].contains("invalid $N expression"),
        "{messages:?}"
    );
    assert!(
        messages[1].contains("invalid $T expression"),
        "{messages:?}"
    );
    assert!(
        messages[2].contains("invalid $T expression"),
        "{messages:?}"
    );
    assert!(
        messages[3].contains("invalid $L expression"),
        "{messages:?}"
    );
    assert!(
        messages[4].contains("invalid $N expression"),
        "{messages:?}"
    );
    assert!(
        messages[5].contains("invalid $comment expression"),
        "{messages:?}"
    );
}

#[test]
fn kotlin_generic_validation_edge_cases_and_explicit_trailing_commas() {
    // Explicit trailing commas in `(...)` and `<...>` stay single-comma.
    assert_eq!(
        fmt_flat_lang("foo(firstArg, secondArg,)", MacroLang::Kotlin),
        "foo(firstArg, secondArg,)"
    );
    assert_eq!(
        fmt_flat_lang("val m: Map<String, Int,> = emptyMap()", MacroLang::Kotlin),
        "val m: Map<String, Int,> = emptyMap()"
    );

    // Interpolated function/type generic targets and complex valid generic args.
    assert_eq!(
        fmt_flat_lang("fun $N(fn_name)(a: Int, b: String) {}", MacroLang::Kotlin),
        "fun %N(a: Int, b: String) {}"
    );
    assert_eq!(
        fmt_flat_lang("val a: $T(ty)<String> = x", MacroLang::Kotlin),
        "val a: %T<String> = x"
    );
    assert_eq!(
        fmt_flat_lang("val b = $N(make)<Int>()", MacroLang::Kotlin),
        "val b = %N<Int>()"
    );
    assert_eq!(
        fmt_flat_lang("val c: List<((Int) -> Unit)?> = xs", MacroLang::Kotlin),
        "val c: List<((Int) -> Unit)?> = xs"
    );
    assert_eq!(
        fmt_flat_lang("val d: List<@Ann(\"k\") String> = xs", MacroLang::Kotlin),
        "val d: List<@Ann(\"k\") String> = xs"
    );
    assert_eq!(
        fmt_flat_lang("val e: List<$W String> = xs", MacroLang::Kotlin),
        "val e: List< String> = xs"
    );
    assert_eq!(
        fmt_flat_lang(
            "@Suppress(\"UNUSED\") val x = compute(a, b)",
            MacroLang::Kotlin
        ),
        "@Suppress(\"UNUSED\") val x = compute(a, b)"
    );
    assert_eq!(
        fmt_flat_lang("val raw = foo@bar", MacroLang::Kotlin),
        "val raw = foo @bar"
    );

    // Tight comparisons that must be downgraded from GenericOpen/GenericClose.
    for expr in [
        "a<1 && b>2",
        "a<(b + c) && d>e",
        "a<(b; c)->d && e>f",
        "a<arr[0] && b>c",
        "a<b + c && d>e",
        "a<$S(x) && b>c",
        "a<b<1> && c>d",
    ] {
        let input: TokenStream = format!("Kotlin {{ val ok = {expr} }}").parse().unwrap();
        assert!(
            super::super::parse_input(input).is_ok(),
            "comparison must parse cleanly: {expr}"
        );
    }

    // Valid `$for`/`$if` inside `<...>`, multiline `=` RHS, `$if` inside blocks,
    // labeled single-line headers, `return if (...) { ... }`, and empty `{}` chains.
    for src in [
        "Kotlin { val t: Tuple<$for(t in ts) { $T(t) }> = make() }",
        "Kotlin { val u: Box<$if(flag) { String }> = make() }",
        "Kotlin { val multi =\n    compute(a, b) }",
        "Kotlin { if (ok) { $if(flag) { val x = 1 } } }",
        "Kotlin { if (a) {} else {} }",
        "Kotlin { try {} catch (e: Exception) {} finally {} }",
        "Kotlin { loop@ for (x in xs) { work(x) } }",
        "Kotlin { return if (ok) { a } else { b } }",
        "Kotlin { val chosen = if (ok) { a } else { b } }",
    ] {
        let input: TokenStream = src.parse().unwrap();
        assert!(
            super::super::parse_input(input).is_ok(),
            "failed to parse Kotlin edge case: {src}"
        );
    }

    // Labeled lambdas (`lit@{ ... }`), typed `for` loops, `object :` inside
    // calls/parens/defaults, `val where: String`, `fun interface : Base`,
    // modifier-named comparisons (`data < limit`, `value < limit`), and
    // expression-body `fun`/`get` trailing lambdas.
    assert_eq!(
        fmt_flat_lang(
            "items.forEach lit@{ if (it == 0) return@lit }",
            MacroLang::Kotlin
        ),
        "items.forEach lit@{ if (it == 0) return@lit }"
    );
    assert_eq!(
        fmt_flat_lang(
            "items.forEach $N(lbl)@{ if (it == 0) return@$N(lbl) }",
            MacroLang::Kotlin
        ),
        "items.forEach %N@{ if (it == 0) return@%N }"
    );
    assert_eq!(
        fmt_flat_lang("for (item: String in items)", MacroLang::Kotlin),
        "for (item: String in items)"
    );
    assert_eq!(
        fmt_flat_lang("for ((k: String, v: Int) in map)", MacroLang::Kotlin),
        "for ((k: String, v: Int) in map)"
    );
    assert_eq!(
        fmt_flat_lang("register(object : Listener {})", MacroLang::Kotlin),
        "register(object : Listener {})"
    );
    assert_eq!(
        fmt_flat_lang("val grouped = (object : Listener {})", MacroLang::Kotlin),
        "val grouped = (object : Listener {})"
    );
    assert_eq!(
        fmt_flat_lang(
            "fun demo(l: Listener = object : Listener {}) {}",
            MacroLang::Kotlin
        ),
        "fun demo(l: Listener = object : Listener {}) {}"
    );
    assert_eq!(
        fmt_flat_lang("val where: String = \"here\"", MacroLang::Kotlin),
        "val where: String = \"here\""
    );
    assert_eq!(
        fmt_flat_lang("fun interface Predicate<T> : Base<T>", MacroLang::Kotlin),
        "fun interface Predicate<T> : Base<T>"
    );
    assert_eq!(
        fmt_flat_lang("val ok = data < limit && value < limit", MacroLang::Kotlin),
        "val ok = data < limit && value < limit"
    );
    assert_eq!(
        fmt_flat_lang(
            "fun getEvens(items: List<Int>) = items.filter { it > 0 }.map { it * 2 }",
            MacroLang::Kotlin
        ),
        "fun getEvens(items: List<Int>) = items.filter { it > 0 }.map { it * 2 }"
    );
    assert_eq!(
        fmt_flat_lang("fun makeAdder() = { x: Int -> x + 1 }", MacroLang::Kotlin),
        "fun makeAdder() = { x: Int -> x + 1 }"
    );
    assert_eq!(
        fmt_flat_lang("get() = items.filter { it > 0 }", MacroLang::Kotlin),
        "get() = items.filter { it > 0 }"
    );
}

#[test]
fn scala_policy_handles_operators_colons_groups_and_attached_statements() {
    for (src, expected) in [
        (
            "private[pkg] val hidden: Int = 1",
            "private[pkg] val hidden: Int = 1",
        ),
        (
            "protected[this] var x_ : Int = 2",
            "protected[this] var x_ : Int = 2",
        ),
        (
            "type Applied = [X] =>> List[X]",
            "type Applied = [X] =>> List[X]",
        ),
        (
            "type Wild = Map[? >: String, ? <: AnyRef]",
            "type Wild = Map[? >: String, ? <: AnyRef]",
        ),
        (
            "def byName(block: => Int): Int = block",
            "def byName(block: => Int): Int = block",
        ),
        (
            "def ev[A, B](a: A =:= B, b: A <:< AnyVal): Unit = {}",
            "def ev[A, B](a: A =:= B, b: A <:< AnyVal): Unit = {}",
        ),
        ("val cons = 1 :: 2 :: Nil", "val cons = 1 :: 2 :: Nil"),
        (
            "val compactCons = 1::2::Nil",
            "val compactCons = 1 :: 2 :: Nil",
        ),
        ("val concat = xs ::: ys", "val concat = xs ::: ys"),
        (
            "val compactConcat = xs:::ys",
            "val compactConcat = xs ::: ys",
        ),
        ("val appended = init :+ last", "val appended = init :+ last"),
        (
            "val prepended = head +: tail",
            "val prepended = head +: tail",
        ),
        ("val pair = k->v", "val pair = k -> v"),
        ("val spread2 = foo(xs: _*)", "val spread2 = foo(xs: _*)"),
        ("val spread3 = foo(xs*)", "val spread3 = foo(xs*)"),
        ("val spreadMid = foo(xs*, y)", "val spreadMid = foo(xs*, y)"),
        ("val mul = a * b", "val mul = a * b"),
        (
            "val neg = if cond then -x else -y",
            "val neg = if cond then -x else -y",
        ),
        (
            "val inlineLambda = list.map { x => x + 1 }",
            "val inlineLambda = list.map { x => x + 1 }",
        ),
        (
            "val emptyLambda = list.map {}",
            "val emptyLambda = list.map {}",
        ),
        (
            "case list @ head :: tail => list",
            "case list @ head :: tail => list",
        ),
        (
            "@tailrec def loop(n: Int): Int = n",
            "@tailrec def loop(n: Int): Int = n",
        ),
        (
            "@JsonCodec(a, b) case class User(name: String, age: Int)",
            "@JsonCodec(a, b) case class User(name: String, age: Int)",
        ),
        ("for (x: Int <- xs)", "for (x: Int <- xs)"),
        ("for (x_ : Int <- xs)", "for (x_ : Int <- xs)"),
        (
            "def curried(a: Int)(b: String): Unit = {}",
            "def curried(a: Int)(b: String): Unit = {}",
        ),
        (
            "case Completed(id: String, count: Int)",
            "case Completed(id: String, count: Int)",
        ),
        ("val tuple = (a, b, c)", "val tuple = (a, b, c)"),
        (
            "val fn = (a: Int, b: String) => a",
            "val fn = (a: Int, b: String) => a",
        ),
        ("x <- fetchX()", "x <- fetchX()"),
        ("val x = $C(body)", "val x = %L"),
        ("val x = $L(\"1\")", "val x = %L"),
        ("val x = if (c) 1 else 2", "val x = if (c) 1 else 2"),
        (
            "val x = a match { case 1 => 2 }",
            "val x = a match { case 1 => 2 }",
        ),
        ("val x = { y => y }", "val x = { y => y }"),
        ("case 1 =>", "case 1 =>"),
        ("case 1 => $C(body)", "case 1 => %L"),
        ("val grouped = (a + b)", "val grouped = (a + b)"),
        ("val product = a*b", "val product = a * b"),
        ("* 2", "*2"),
        (
            "@scala.annotation.tailrec def f(x: Int): Int = x",
            "@scala.annotation.tailrec def f(x: Int): Int = x",
        ),
        (
            "@com.example.Ann(\"a\") class C",
            "@com.example.Ann(\"a\") class C",
        ),
        (
            "private[pkg] def scoped(x: Int): Int = x",
            "private[pkg] def scoped(x: Int): Int = x",
        ),
        ("a == b", "a == b"),
        ("case [X] =>> List[X] => ok", "case [X] =>> List[X] => ok"),
        ("val x = a $W b", "val x = a b"),
        ("val x =\n  1", "val x = 1"),
        ("val x =", "val x ="),
        ("x <- a $W b", "x <- a b"),
        ("x <-\n  xs", "x <- xs"),
        ("x <-", "x <-"),
        ("val x = a <- b", "val x = a <- b"),
        ("def ()", "def ()"),
        ("case _: String => 1", "case _: String => 1"),
        ("(_: Int) + 1", "(_: Int) + 1"),
        ("(_: Int) => 1", "(_: Int) => 1"),
        ("for (_: Int <- xs)", "for (_: Int <- xs)"),
        (
            "import scala.collection.mutable.{ListBuffer, ArrayBuffer}",
            "import scala.collection.mutable.{ListBuffer, ArrayBuffer}",
        ),
        ("foo(xs* $comment(\"spread\"), y)", "foo(xs*%L, y)"),
        ("foo(xs: _* $comment(\"spread\"))", "foo(xs: _*%L)"),
        ("val x = a + $C(body)", "val x = a + %L"),
        ("type T = $L(\"Int\")", "type T = %L"),
        ("case 1 => if (c) 1 else 2", "case 1 => if (c) 1 else 2"),
        (
            "case 1 => x match { case 0 => 0 }",
            "case 1 => x match { case 0 => 0 }",
        ),
        (
            "x <- y match { case 0 => Nil }",
            "x <- y match { case 0 => Nil }",
        ),
        ("val consTuple = 1 :: (a, b)", "val consTuple = 1 :: (a, b)"),
        (
            "type Unsplit = (A, B) | $L(\"C\")",
            "type Unsplit = (A, B) | %L",
        ),
    ] {
        assert_eq!(fmt_flat_lang(src, MacroLang::Scala), expected, "{src}");
    }

    // Verify defnSite (`ScalaDefnDelimited`) vs callSite (`Delimited`) plan selection.
    let def_ts: TokenStream = "def work[T, U](a: T, b: U): Unit = {}".parse().unwrap();
    let def_tokens: Vec<TokenTree> = def_ts.into_iter().collect();
    let (_, def_args) = tokens_to_format(&def_tokens, MacroLang::Scala)
        .unwrap()
        .into_parts();
    assert!(
        def_args.iter().any(|arg| matches!(
            arg,
            QuoteArg::Layout {
                spec: LayoutPlan::ScalaDefnDelimited {
                    open: "[",
                    close: "]"
                },
                ..
            }
        )),
        "expected ScalaDefnDelimited for def type params"
    );
    assert!(
        def_args.iter().any(|arg| matches!(
            arg,
            QuoteArg::Layout {
                spec: LayoutPlan::ScalaDefnDelimited {
                    open: "(",
                    close: ")"
                },
                ..
            }
        )),
        "expected ScalaDefnDelimited for def params"
    );

    let call_ts: TokenStream = "create[A, B](x, y)".parse().unwrap();
    let call_tokens: Vec<TokenTree> = call_ts.into_iter().collect();
    let (_, call_args) = tokens_to_format(&call_tokens, MacroLang::Scala)
        .unwrap()
        .into_parts();
    assert_eq!(
        call_args
            .iter()
            .filter(|arg| matches!(
                arg,
                QuoteArg::Layout {
                    spec: LayoutPlan::Delimited(_),
                    ..
                }
            ))
            .count(),
        2
    );

    // `@$T(ann) def foo(a: Int, b: Int)` classifies `(a: Int, b: Int)` as `ScalaDefnDelimited`.
    let ann_def_ts: TokenStream = "@$T(ann) def foo(a: Int, b: Int): Unit = {}"
        .parse()
        .unwrap();
    let ann_def_tokens: Vec<TokenTree> = ann_def_ts.into_iter().collect();
    let (_, ann_def_args) = tokens_to_format(&ann_def_tokens, MacroLang::Scala)
        .unwrap()
        .into_parts();
    assert!(
        ann_def_args.iter().any(|arg| matches!(
            arg,
            QuoteArg::Layout {
                spec: LayoutPlan::ScalaDefnDelimited {
                    open: "(",
                    close: ")"
                },
                ..
            }
        )),
        "expected ScalaDefnDelimited after @$T(ann) def"
    );

    // Quoted tuple types use `ScalaDefnDelimited` (`+2x`) while tuple values use `Delimited` (`+1x`).
    let tuple_type_ts: TokenStream = "val pair: (A, B) = (a, b)".parse().unwrap();
    let tuple_type_tokens: Vec<TokenTree> = tuple_type_ts.into_iter().collect();
    let (_, tuple_type_args) = tokens_to_format(&tuple_type_tokens, MacroLang::Scala)
        .unwrap()
        .into_parts();
    assert!(
        tuple_type_args.iter().any(|arg| matches!(
            arg,
            QuoteArg::Layout {
                spec: LayoutPlan::ScalaDefnDelimited {
                    open: "(",
                    close: ")"
                },
                ..
            }
        )),
        "expected ScalaDefnDelimited for tuple type annotation"
    );
    assert!(
        tuple_type_args.iter().any(|arg| matches!(
            arg,
            QuoteArg::Layout {
                spec: LayoutPlan::ScalaAttachedOperatorRhs { operator: "=" },
                ..
            }
        )),
        "expected ScalaAttachedOperatorRhs for Scala val = rhs"
    );
}

#[test]
fn scala_special_statements_accumulate_multiple_errors() {
    // Attached `=` statement accumulates LHS, RHS, and trailing `$comment` errors.
    let eq_input: TokenStream = "Scala { val $N(struct) = compute($L(let)) $comment(enum); }"
        .parse()
        .unwrap();
    let eq_err = match super::super::parse_input(eq_input) {
        Ok(_) => panic!("expected accumulated errors in Scala val = rhs"),
        Err(err) => err,
    };
    let eq_messages: Vec<String> = eq_err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(eq_messages.len(), 3, "{eq_messages:?}");
    assert!(
        eq_messages[0].contains("invalid $N expression"),
        "{eq_messages:?}"
    );
    assert!(
        eq_messages[1].contains("invalid $L expression"),
        "{eq_messages:?}"
    );
    assert!(
        eq_messages[2].contains("invalid $comment expression"),
        "{eq_messages:?}"
    );

    // `for`-generator `<-` accumulates LHS, RHS, and trailing `$comment` errors.
    let gen_input: TokenStream = "Scala { $N(struct) <- fetch($L(let)) $comment(enum); }"
        .parse()
        .unwrap();
    let gen_err = match super::super::parse_input(gen_input) {
        Ok(_) => panic!("expected accumulated errors in Scala generator"),
        Err(err) => err,
    };
    let gen_messages: Vec<String> = gen_err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(gen_messages.len(), 3, "{gen_messages:?}");

    // `case ... => ...` accumulates LHS, RHS, and trailing `$comment` errors.
    let case_input: TokenStream = "Scala { case $N(struct) => handle($L(let)) $comment(enum); }"
        .parse()
        .unwrap();
    let case_err = match super::super::parse_input(case_input) {
        Ok(_) => panic!("expected accumulated errors in Scala case clause"),
        Err(err) => err,
    };
    let case_messages: Vec<String> = case_err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(case_messages.len(), 3, "{case_messages:?}");

    // RHS-only errors preserve LHS formatting and report the RHS diagnostic.
    let eq_rhs_only: TokenStream = "Scala { val ok = $L(let); }".parse().unwrap();
    assert!(super::super::parse_input(eq_rhs_only).is_err());

    let gen_rhs_only: TokenStream = "Scala { ok <- $L(let); }".parse().unwrap();
    assert!(super::super::parse_input(gen_rhs_only).is_err());
}

#[test]
fn csharp_spacing_generics_brackets_colons_and_error_accumulation() {
    // Delimiters, operators, unary caret, ranges, nullability, null-forgiving,
    // `??=`, `global::`, pointer `->`, verbatim `@`, `typeof`/`sizeof`/`nameof`/`default`.
    assert_eq!(fmt_flat_lang("arr[^1]", MacroLang::CSharp), "arr[^1]");
    assert_eq!(fmt_flat_lang("arr[1..^1]", MacroLang::CSharp), "arr[1..^1]");
    assert_eq!(
        fmt_flat_lang("var r = ..5", MacroLang::CSharp),
        "var r = ..5"
    );
    assert_eq!(
        fmt_flat_lang("var x = a ^ b", MacroLang::CSharp),
        "var x = a ^ b"
    );
    assert_eq!(fmt_flat_lang("a ^= b", MacroLang::CSharp), "a ^= b");
    assert_eq!(
        fmt_flat_lang("name ??= \"fallback\"", MacroLang::CSharp),
        "name ??= \"fallback\""
    );
    assert_eq!(
        fmt_flat_lang("user?.Profile?.Name", MacroLang::CSharp),
        "user?.Profile?.Name"
    );
    assert_eq!(fmt_flat_lang("arr?[0]", MacroLang::CSharp), "arr?[0]");
    assert_eq!(fmt_flat_lang("user!.Name", MacroLang::CSharp), "user!.Name");
    assert_eq!(fmt_flat_lang("default!", MacroLang::CSharp), "default!");
    assert_eq!(
        fmt_flat_lang("global::System.Console.WriteLine(x)", MacroLang::CSharp),
        "global::System.Console.WriteLine(x)"
    );
    assert_eq!(fmt_flat_lang("ptr->Value", MacroLang::CSharp), "ptr->Value");
    assert_eq!(
        fmt_flat_lang("var @class = 1", MacroLang::CSharp),
        "var @class = 1"
    );
    assert_eq!(
        fmt_flat_lang("typeof(Dictionary<,>)", MacroLang::CSharp),
        "typeof(Dictionary<,>)"
    );
    assert_eq!(
        fmt_flat_lang("typeof(ValueTuple<,,>)", MacroLang::CSharp),
        "typeof(ValueTuple<,,>)"
    );
    assert_eq!(
        fmt_flat_lang("sizeof(int)", MacroLang::CSharp),
        "sizeof(int)"
    );
    assert_eq!(
        fmt_flat_lang("nameof(Foo)", MacroLang::CSharp),
        "nameof(Foo)"
    );
    assert_eq!(
        fmt_flat_lang("default(int)", MacroLang::CSharp),
        "default(int)"
    );
    assert_eq!(
        fmt_flat_lang("int[,] grid = new int[2, 3]", MacroLang::CSharp),
        "int[,] grid = new int[2, 3]"
    );
    assert_eq!(
        fmt_flat_lang("int[,,] cube = new int[1, 2, 3]", MacroLang::CSharp),
        "int[,,] cube = new int[1, 2, 3]"
    );

    // Contextual `:` spacing (` : ` for inheritance, `where`, `: base`/`: this`;
    // compact `: ` for named args, `case`, `default`, attributes, property patterns).
    assert_eq!(
        fmt_flat_lang("public class Derived : Base, IService", MacroLang::CSharp),
        "public class Derived : Base, IService"
    );
    assert_eq!(
        fmt_flat_lang("public enum Mode : byte", MacroLang::CSharp),
        "public enum Mode : byte"
    );
    assert_eq!(
        fmt_flat_lang("where T : IComparable<T>, new()", MacroLang::CSharp),
        "where T : IComparable<T>, new()"
    );
    assert_eq!(
        fmt_flat_lang("public Derived(int x) : base(x)", MacroLang::CSharp),
        "public Derived(int x)%>\n: base(x)%<"
    );
    assert_eq!(
        fmt_flat_lang("public Derived() : this(0)", MacroLang::CSharp),
        "public Derived()%>\n: this(0)%<"
    );
    assert_eq!(
        fmt_flat_lang("Connect(host:\"x\", port:80)", MacroLang::CSharp),
        "Connect(host: \"x\", port: 80)"
    );
    assert_eq!(
        fmt_flat_lang("[return:NotNull]", MacroLang::CSharp),
        "[return: NotNull]"
    );
    assert_eq!(
        fmt_flat_lang("obj is { Length: > 0 }", MacroLang::CSharp),
        "obj is { Length: > 0 }"
    );
    assert_eq!(fmt_flat_lang("case 1:", MacroLang::CSharp), "case 1:");
    assert_eq!(fmt_flat_lang("default:", MacroLang::CSharp), "default:");

    // Space before `(` after C# control keywords even when written adjacent.
    for kw in ["foreach", "using", "lock", "fixed"] {
        assert_eq!(
            fmt_flat_lang(&format!("{kw}(x)"), MacroLang::CSharp),
            format!("{kw} (x)")
        );
    }
    // Member calls named like keywords stay tight.
    assert_eq!(
        fmt_flat_lang("builder.using(x)", MacroLang::CSharp),
        "builder.using(x)"
    );

    // Relational comparisons downgrade from GenericOpen/GenericClose while
    // valid generics (including variance, tuples, arrays, global::, `$T`, `$N`) stay generic.
    assert_eq!(
        fmt_flat_lang("var ok = MAX < LIMIT && FOO > BAR", MacroLang::CSharp),
        "var ok = MAX < LIMIT && FOO > BAR"
    );
    assert_eq!(
        fmt_flat_lang("var bad = a<1 && b>2", MacroLang::CSharp),
        "var bad = a < 1 && b > 2"
    );
    assert_eq!(
        fmt_flat_lang("var t = $T(list)<string>", MacroLang::CSharp),
        "var t = %T<string>"
    );
    assert_eq!(
        fmt_flat_lang("var m = $N(call)<int, string>(1)", MacroLang::CSharp),
        "var m = %N<int, string>(1)"
    );
    assert_eq!(
        fmt_flat_lang("List<global::System.String?> xs", MacroLang::CSharp),
        "List<global::System.String?> xs"
    );
    assert_eq!(
        fmt_flat_lang("List<(int, string[])> pairs", MacroLang::CSharp),
        "List<(int, string[])> pairs"
    );
    assert_eq!(
        fmt_flat_lang("interface IRepo<in TIn, out TOut>", MacroLang::CSharp),
        "interface IRepo<in TIn, out TOut>"
    );

    // LayoutPlan::owns_open_delimiter for all C# layout plans.
    assert!(LayoutPlan::CSharpAttachedEqualsRhs.owns_open_delimiter());
    assert!(LayoutPlan::CSharpAttachedEqualsNoInline.owns_open_delimiter());
    assert!(LayoutPlan::CSharpAttachedArrowRhs.owns_open_delimiter());
    assert!(LayoutPlan::CSharpHuggingCall.owns_open_delimiter());
    assert!(LayoutPlan::CSharpCatchWhen.owns_open_delimiter());
    assert!(
        LayoutPlan::CSharpAttachedInitializer {
            trailing_comma: crate::ir::TrailingCommaPolicy::IfBroken,
            force_break: crate::ir::CSharpInitializerBreakPolicy::Automatic,
        }
        .owns_open_delimiter()
    );
    assert!(LayoutPlan::CSharpCascadeBreakToTail.owns_open_delimiter());

    // Multi-error accumulation across attached `=`, generic `new Dict<...> { ... }`
    // cascade, attached `=>`, and trailing inline `$comment(...)`.
    let toks =
        |src: &str| -> Vec<TokenTree> { src.parse::<TokenStream>().unwrap().into_iter().collect() };

    let eq_err = tokens_to_format(
        &toks("var $N(let) = Foo($L(struct)) $comment(enum)"),
        MacroLang::CSharp,
    )
    .err()
    .expect("expected 3 accumulated errors in C# attached `=`");
    assert_eq!(eq_err.into_iter().count(), 3);

    let cascade_err = tokens_to_format(
        &toks("var $N(let) = new Dict<$T(struct), int> { A = $L(enum) }"),
        MacroLang::CSharp,
    )
    .err()
    .expect("expected 3 accumulated errors in C# generic initializer cascade");
    assert_eq!(cascade_err.into_iter().count(), 3);

    let arrow_err = tokens_to_format(
        &toks("public int $N(let)() => Bar($L(struct)) $comment(enum)"),
        MacroLang::CSharp,
    )
    .err()
    .expect("expected 3 accumulated errors in C# attached `=>`");
    assert_eq!(arrow_err.into_iter().count(), 3);

    let when_err = super::tokens_to_format_with_policy(
        &toks("($T(let) ex) when ($L(struct)) $comment(enum)"),
        MacroLang::CSharp,
        crate::parse::spacing::MacroSpacingPolicy::for_language(MacroLang::CSharp)
            .for_control_header(MacroLang::CSharp),
    )
    .err()
    .expect("expected 3 accumulated errors in C# catch-when header");
    assert_eq!(when_err.into_iter().count(), 3);

    let ctor_err = tokens_to_format(
        &toks("public $N(let)(int x) : base($L(struct)) { } $comment(enum)"),
        MacroLang::CSharp,
    )
    .err()
    .expect("expected 3 accumulated errors in C# constructor delegation");
    assert_eq!(ctor_err.into_iter().count(), 3);
}

#[test]
fn csharp_layout_edge_cases_and_bailouts() {
    let toks =
        |src: &str| -> Vec<TokenTree> { src.parse::<TokenStream>().unwrap().into_iter().collect() };

    // Explicit trailing commas in initializers and collection expressions clamp
    // `TrailingCommaPolicy` to `Never` so duplicate commas are never emitted.
    assert_eq!(
        fmt_flat_lang("var a = new User { A = 1, B = 2, }", MacroLang::CSharp),
        "var a = new User { A = 1, B = 2, }"
    );
    assert_eq!(
        fmt_flat_lang(
            "var d = new Dictionary<string, int> { { \"a\", 1 }, { \"b\", 2 }, }",
            MacroLang::CSharp
        ),
        "var d = new Dictionary<string, int> { { \"a\", 1 }, { \"b\", 2 }, }"
    );
    assert_eq!(
        fmt_flat_lang("int[] xs = [1, 2,]", MacroLang::CSharp),
        "int[] xs = [1, 2,]"
    );

    // Inline `$comment` after `;` in a `for` header defers the `;` soft break.
    let for_header = tokens_to_format(
        &toks("for (var i = 0; $comment(\"init\") i < n; i++)"),
        MacroLang::CSharp,
    )
    .unwrap();
    assert_eq!(
        flatten_layout_format(&for_header),
        "for (var i = 0;%L i < n; i++)"
    );

    // Standalone attributes, member-qualified calls, operators, and `where` colon guards.
    assert_eq!(
        fmt_flat_lang("[Attr] int x", MacroLang::CSharp),
        "[Attr] int x"
    );
    assert_eq!(
        fmt_flat_lang("[$L(a)] int x", MacroLang::CSharp),
        "[%L] int x"
    );
    assert_eq!(
        fmt_flat_lang("var ok = a.b(c) + (1) ^ 2", MacroLang::CSharp),
        "var ok = a.b(c) + (1) ^ 2"
    );
    assert_eq!(
        fmt_flat_lang("var xor = 1 ^ 2", MacroLang::CSharp),
        "var xor = 1 ^ 2"
    );
    assert_eq!(
        fmt_flat_lang("var r1 = start..end", MacroLang::CSharp),
        "var r1 = start..end"
    );
    assert_eq!(
        fmt_flat_lang("var r2 = (a)..(b)", MacroLang::CSharp),
        "var r2 = (a)..(b)"
    );
    assert_eq!(
        fmt_flat_lang("var r3 = a!..b", MacroLang::CSharp),
        "var r3 = a!..b"
    );
    assert_eq!(
        fmt_flat_lang("var c = Foo(a: 1)", MacroLang::CSharp),
        "var c = Foo(a: 1)"
    );
    assert_eq!(
        fmt_flat_lang(
            "where T : IComparable; var k = Foo(a: 1)",
            MacroLang::CSharp
        ),
        "where T : IComparable; var k = Foo(a: 1)"
    );

    // Generic validation edge cases (comparisons, `$if`/`$for`/`$W`, invalid tokens).
    assert_eq!(
        fmt_flat_lang("var x = (a)<b && c>d", MacroLang::CSharp),
        "var x = (a) < b && c > d"
    );
    assert_eq!(
        fmt_flat_lang("var x = a<int[0]>b", MacroLang::CSharp),
        "var x = a < int[0] > b"
    );
    assert_eq!(
        fmt_flat_lang("var x = a<()>b", MacroLang::CSharp),
        "var x = a < () > b"
    );
    assert_eq!(
        fmt_flat_lang("var x = a<{ 1 }>b", MacroLang::CSharp),
        "var x = a < { 1 } > b"
    );
    assert_eq!(
        fmt_flat_lang("var x = a<b: c>d", MacroLang::CSharp),
        "var x = a < b: c > d"
    );
    assert_eq!(
        fmt_flat_lang("var x = a<b + c>d", MacroLang::CSharp),
        "var x = a < b + c > d"
    );
    assert_eq!(
        fmt_lang("List<$W int> xs", MacroLang::CSharp),
        "List<%Wint> xs"
    );
    assert_eq!(
        fmt_flat_lang(
            "Dict<$for(t in ts; separator = \", \") { $T(t) }> d",
            MacroLang::CSharp
        ),
        "Dict<%L> d"
    );
    assert_eq!(
        fmt_flat_lang("List<$if(flag) { string }> xs", MacroLang::CSharp),
        "List<%L> xs"
    );
    assert!(
        fmt_flat_lang(
            "var d = new Dictionary<string, int> { $W A = 1 }",
            MacroLang::CSharp
        )
        .contains("new Dictionary<string, int>")
    );
    assert_eq!(
        fmt_flat_lang("var d = new User { A = 1, , B = 2 }", MacroLang::CSharp),
        "var d = new User { A = 1, , B = 2 }"
    );

    // `[Attr] => 1` and `[Attr] = 1` bail out of attached `=>`/`=` matching.
    let attr_arrow = tokens_to_format(&toks("[Attr] => 1"), MacroLang::CSharp).unwrap();
    assert!(
        !attr_arrow.args().iter().any(|arg| matches!(
            arg,
            QuoteArg::Layout {
                spec: LayoutPlan::CSharpAttachedArrowRhs,
                ..
            }
        )),
        "leading [Attr] must bail out of CSharpAttachedArrowRhs"
    );
    let attr_eq = tokens_to_format(&toks("[Attr] = 1"), MacroLang::CSharp).unwrap();
    assert!(
        !attr_eq.args().iter().any(|arg| matches!(
            arg,
            QuoteArg::Layout {
                spec: LayoutPlan::CSharpAttachedEqualsRhs
                    | LayoutPlan::CSharpAttachedEqualsNoInline,
                ..
            }
        )),
        "leading [Attr] must bail out of CSharpAttachedEquals*"
    );

    // C# 12 spreads, verbatim/member keyword calls, empty-clause `for`,
    // expression-bodied constructor delegation, return generic initializer,
    // parameter attributes, auto-property initializers, and single-arg generic
    // nullable/member rules.
    assert_eq!(
        fmt_flat_lang("int[] xs = [.. first, .. second, third]", MacroLang::CSharp),
        "int[] xs = [.. first, .. second, third]"
    );
    assert_eq!(
        fmt_flat_lang("var u = @using(x)", MacroLang::CSharp),
        "var u = @using(x)"
    );
    assert_eq!(
        fmt_flat_lang("var p = ptr->lock(x)", MacroLang::CSharp),
        "var p = ptr->lock(x)"
    );
    assert_eq!(fmt_flat_lang("for (;;)", MacroLang::CSharp), "for (; ; )");
    assert_eq!(
        fmt_flat_lang("for (var i = 0; i < 10; )", MacroLang::CSharp),
        "for (var i = 0; i < 10; )"
    );
    assert_eq!(
        fmt_flat_lang("public Ctor(int a) : base(a) => Init(a)", MacroLang::CSharp),
        "public Ctor(int a)%>\n: base(a)%< => Init(a)"
    );
    assert_eq!(
        fmt_flat_lang(
            "return new Dictionary<string, int> { { \"a\", 1 }, { \"b\", 2 } }",
            MacroLang::CSharp
        ),
        "return new Dictionary<string, int> { { \"a\", 1 }, { \"b\", 2 } }"
    );
    assert_eq!(
        fmt_flat_lang(
            "yield return new Dictionary<string, int> { { \"a\", 1 } }",
            MacroLang::CSharp
        ),
        "yield return new Dictionary<string, int> { { \"a\", 1 } }"
    );
    assert_eq!(
        fmt_flat_lang("[Color.Red, Color.Green, Color.Blue]", MacroLang::CSharp),
        "[Color.Red, Color.Green, Color.Blue]"
    );
    assert_eq!(
        fmt_flat_lang("[Create(1), Create(2)]", MacroLang::CSharp),
        "[Create(1), Create(2)]"
    );
    assert_eq!(
        fmt_flat_lang(
            "public string LongInit { get; init; } = Compute(a, b)",
            MacroLang::CSharp
        ),
        "public string LongInit { get; init; } = Compute(a, b)"
    );
    assert_eq!(
        fmt_flat_lang("public int[] ArrowCol => [a, b, c]", MacroLang::CSharp),
        "public int[] ArrowCol => [a, b, c]"
    );
    assert_eq!(
        fmt_flat_lang(
            "catch (InvalidOperationException ex) when (ex.Message.Length > 0) { }",
            MacroLang::CSharp
        ),
        "catch (InvalidOperationException ex) when (ex.Message.Length > 0) { }"
    );
    // Single generic args with trailing `?` or `.Inner` do NOT get outer layout groups.
    let nullable_gen =
        tokens_to_format(&toks("Task<IReadOnlyList<VeryLong>?> t"), MacroLang::CSharp).unwrap();
    assert!(
        nullable_gen.args().is_empty(),
        "Task<IReadOnlyList<VeryLong>?> should stay flat without outer angle layout"
    );
    let inner_gen =
        tokens_to_format(&toks("List<Outer<VeryLong>.Inner> xs"), MacroLang::CSharp).unwrap();
    assert!(
        inner_gen.args().is_empty(),
        "List<Outer<VeryLong>.Inner> should stay flat without outer angle layout"
    );
    // Parameter attribute multi-error accumulation, consecutive attributes, and `$comment` bypass.
    let ctrl_policy = crate::parse::spacing::MacroSpacingPolicy::for_language(MacroLang::CSharp)
        .for_control_header(MacroLang::CSharp);
    let param_attr_ok = super::tokens_to_format_with_policy(
        &toks("public bool TryGet([NotNullWhen(true)] out string? val, [A] [B] int x)"),
        MacroLang::CSharp,
        ctrl_policy,
    )
    .unwrap();
    assert_eq!(
        flatten_layout_format(&param_attr_ok),
        "public bool TryGet([NotNullWhen(true)] out string? val, [A] [B] int x)"
    );
    let _ = super::tokens_to_format_with_policy(
        &toks("public void M([Attr] int a, $comment(\"note\") int b)"),
        MacroLang::CSharp,
        ctrl_policy,
    )
    .unwrap();
    let param_attr_err = super::tokens_to_format_with_policy(
        &toks("public bool TryGet([$L(let)] $T(struct) val, int $N(enum))"),
        MacroLang::CSharp,
        ctrl_policy,
    )
    .err()
    .expect("expected 3 accumulated errors in attributed C# parameters");
    assert_eq!(param_attr_err.into_iter().count(), 3);
    let single_head_err = tokens_to_format(
        &toks("var x = new Dict<$T(let), int> { A = 1 }"),
        MacroLang::CSharp,
    )
    .err()
    .expect("expected head-only error in generic initializer cascade");
    assert_eq!(single_head_err.into_iter().count(), 1);
    let single_init_err = tokens_to_format(
        &toks("var x = new Dict<string, int> { A = $L(let) }"),
        MacroLang::CSharp,
    )
    .err()
    .expect("expected init-only error in generic initializer cascade");
    assert_eq!(single_init_err.into_iter().count(), 1);
    let ret_err = tokens_to_format(
        &toks("return new Dict<$T(let), int> { A = $L(struct) } $comment(enum)"),
        MacroLang::CSharp,
    )
    .err()
    .expect("expected 3 accumulated errors in return generic initializer");
    assert_eq!(ret_err.into_iter().count(), 3);
    let ctor_arrow_err = tokens_to_format(
        &toks("public $N(let)(int x) : base($L(struct)) => Init($L(enum))"),
        MacroLang::CSharp,
    )
    .err()
    .expect("expected 3 accumulated errors in expression-bodied constructor delegation");
    assert_eq!(ctor_arrow_err.into_iter().count(), 3);
    let where_err = tokens_to_format(
        &toks("public class $N(let)<T> where T : $T(struct) $comment(enum)"),
        MacroLang::CSharp,
    )
    .err()
    .expect("expected 3 accumulated errors in quoted C# where clause");
    assert_eq!(where_err.into_iter().count(), 3);

    // Special-matcher bailout paths (`=`, `=>`, `catch ... when`, multiline RHS,
    // `$C`/`$L` splices, `switch`, attributes, empty/leading `=`/`=>`).
    for src in [
        "=> 1",
        "int X => $W 1",
        "int X =>\n    1",
        "int X => $C(body)",
        "= 1",
        "var x = $W 1",
        "var x =\n    1",
        "var x = new User\n{\n    A = 1\n}",
        "var x = $L(raw)",
        "var x = v switch { 1 => 2 }",
        "var x = new Foo",
        "var x = new Dictionary<string, int> { A = 1,\n\n    B = 2 }",
        "var x = new Dictionary<string, int> { { \"a\", 1,\n\n    2 } }",
        "var x = new global::Ns.Dict<string, int>(10) { A = 1 }",
        "var x = new @model { A = 1 }",
        "var x = new @1 { A = 1 }",
        "var x = new $T(ty) { A = 1 }",
        "var x = new $S(\"a\") { A = 1 }",
        "var x = new 1 { A = 1 }",
        "var x = new Foo<int { A = 1 }",
        "var x = new[][] { new[] { 1 } }",
        "new void Work() { }",
        "var x = new string?[] { \"a\" }",
        "public int Prop { get { return 1; } } = 2",
        "public Ctor(int a) : base(a) =>\n    Init(a)",
        "var q = from a in xs where a : b",
        "return new Dictionary<string, int>()",
        "return new Dict<string, int> { $W A = 1 }",
    ] {
        let _ = tokens_to_format(&toks(src), MacroLang::CSharp).unwrap();
    }

    // `when` guard without preceding catch or without `(cond)` stays plain.
    let _ = super::tokens_to_format_with_policy(&toks("when (x)"), MacroLang::CSharp, ctrl_policy)
        .unwrap();
    let _ = super::tokens_to_format_with_policy(
        &toks("catch (Ex e) when x"),
        MacroLang::CSharp,
        ctrl_policy,
    )
    .unwrap();
}

#[test]
fn dart_structured_groups_spacing_and_error_accumulation() {
    // Generics vs comparisons, collection type arguments, spread, generators,
    // operator declarations, nullable casts/subscripts, records, and constructor colons.
    assert_eq!(
        fmt_flat_lang("MAX < LIMIT && FOO > BAR", MacroLang::Dart),
        "MAX < LIMIT && FOO > BAR"
    );
    assert_eq!(
        fmt_flat_lang("List<Map<String, int?>> xs", MacroLang::Dart),
        "List<Map<String, int?>> xs"
    );
    assert_eq!(
        fmt_flat_lang("final m = <String, Object?>{\"a\": 1};", MacroLang::Dart),
        "final m = <String, Object?>{\"a\": 1};"
    );
    assert_eq!(
        fmt_flat_lang("final c = const <String, int>{};", MacroLang::Dart),
        "final c = const <String, int>{};"
    );
    assert_eq!(
        fmt_flat_lang("final xs = <int>[1, ...a, ...?b];", MacroLang::Dart),
        "final xs = <int>[1, ...a, ...?b];"
    );
    assert_eq!(
        fmt_flat_lang("final s = if (cond) ...a;", MacroLang::Dart),
        "final s = if (cond) ...a;"
    );
    assert_eq!(
        fmt_flat_lang("final r1 = (only,);", MacroLang::Dart),
        "final r1 = (only,);"
    );
    assert_eq!(
        fmt_flat_lang("final r2 = (host: \"x\", port: 80);", MacroLang::Dart),
        "final r2 = (host: \"x\", port: 80);"
    );
    assert_eq!(
        fmt_flat_lang("final t1 = cond ? a?[0] : b;", MacroLang::Dart),
        "final t1 = cond ? a?[0] : b;"
    );
    assert_eq!(
        fmt_flat_lang("final t2 = cond ? x as int? : null;", MacroLang::Dart),
        "final t2 = cond ? x as int? : null;"
    );
    assert_eq!(
        fmt_flat_lang(
            "final t3 = cond ? x is! List<int>? : false;",
            MacroLang::Dart
        ),
        "final t3 = cond ? x is! List<int>? : false;"
    );
    assert_eq!(
        fmt_flat_lang("final t4 = cond ? x as pkg.User? : null;", MacroLang::Dart),
        "final t4 = cond ? x as pkg.User? : null;"
    );
    assert_eq!(
        fmt_flat_lang("Stream<int> f() async*", MacroLang::Dart),
        "Stream<int> f() async*"
    );
    assert_eq!(
        fmt_flat_lang("Iterable<int> f() sync*", MacroLang::Dart),
        "Iterable<int> f() sync*"
    );
    assert_eq!(
        fmt_flat_lang("yield* stream;", MacroLang::Dart),
        "yield* stream;"
    );
    assert_eq!(
        fmt_flat_lang("bool operator ==(Object other)", MacroLang::Dart),
        "bool operator ==(Object other)"
    );
    assert_eq!(
        fmt_flat_lang("int operator [](int index)", MacroLang::Dart),
        "int operator [](int index)"
    );
    assert_eq!(
        fmt_flat_lang("void operator []=(int index, int value)", MacroLang::Dart),
        "void operator []=(int index, int value)"
    );
    assert_eq!(
        fmt_flat_lang("Vector operator +(Vector other)", MacroLang::Dart),
        "Vector operator +(Vector other)"
    );
    assert_eq!(
        fmt_flat_lang("const Foo(int a) : super(a);", MacroLang::Dart),
        "const Foo(int a) : super(a);"
    );
    assert_eq!(
        fmt_flat_lang("for (final (a: x, b: y) in pairs)", MacroLang::Dart),
        "for (final (a: x, b: y) in pairs)"
    );
    assert_eq!(
        fmt_flat_lang("list ??= [];", MacroLang::Dart),
        "list ??= [];"
    );
    assert_eq!(
        fmt_flat_lang(
            "void connect(String url, {required String host, int port = 8080})",
            MacroLang::Dart
        ),
        "void connect(String url, {required String host, int port = 8080})"
    );
    assert_eq!(
        fmt_flat_lang("void named({required int a, int b = 0})", MacroLang::Dart),
        "void named({required int a, int b = 0})"
    );
    assert_eq!(
        fmt_flat_lang("void opt([int? a, String? b])", MacroLang::Dart),
        "void opt([int? a, String? b])"
    );
    assert_eq!(
        fmt_flat_lang("final x = foo(a:1, b:2);", MacroLang::Dart),
        "final x = foo(a: 1, b: 2);"
    );
    assert_eq!(
        fmt_flat_lang("@JsonKey(name: \"id\")", MacroLang::Dart),
        "@JsonKey(name: \"id\")"
    );
    assert_eq!(
        fmt_flat_lang(
            "final s = StringBuffer()..write(\"a\")..write(\"b\");",
            MacroLang::Dart
        ),
        "final s = StringBuffer()..write(\"a\")..write(\"b\");"
    );
    assert_eq!(
        fmt_flat_lang("final s = maybe?..write(\"a\");", MacroLang::Dart),
        "final s = maybe?..write(\"a\");"
    );
    assert_eq!(
        fmt_flat_lang("typedef Pair<T, U> = (T, U);", MacroLang::Dart),
        "typedef Pair<T, U> = (T, U);"
    );
    assert_eq!(
        fmt_flat_lang("void empty() {}", MacroLang::Dart),
        "void empty() {}"
    );
    assert_eq!(
        fmt_flat_lang("final fn = (int a, int b) => a + b;", MacroLang::Dart),
        "final fn = (int a, int b) => a + b;"
    );

    // Multi-error accumulation across attached `=`/`=>`, cascades, mixed params,
    // collections, generics, and trailing comments.
    for (src, expected_count) in [
        ("Dart { final $N(struct) = compute($L(let), $T(enum)); }", 3),
        (
            "Dart { String $N(struct)(int x) => build($L(let), $T(enum)); }",
            3,
        ),
        (
            "Dart { final $N(struct) = StringBuffer()..write($L(let))..write($T(enum)); }",
            3,
        ),
        ("Dart { void f($T(let) a, {required $T(struct) b}) {} }", 2),
        (
            "Dart { final $N(struct) = foo($L(let)) $comment(enum); }",
            3,
        ),
        ("Dart { final $N(struct) = <$T(let), $T(enum)>{}; }", 3),
    ] {
        let input: TokenStream = src.parse().unwrap();
        let err = match super::super::parse_input(input) {
            Ok(_) => panic!("expected accumulated errors for {src}"),
            Err(err) => err,
        };
        let messages: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
        assert_eq!(messages.len(), expected_count, "for {src}: {messages:?}");
    }

    // Additional Dart classification, spacing, ternary, and fallback boundaries.
    assert_eq!(
        fmt_flat_lang("final singleNamed = (host: \"x\");", MacroLang::Dart),
        "final singleNamed = (host: \"x\");"
    );
    assert_eq!(
        fmt_flat_lang("T id<T>(T x) => x;", MacroLang::Dart),
        "T id<T>(T x) => x;"
    );
    assert_eq!(
        fmt_flat_lang("final t = cond ? foo() : bar();", MacroLang::Dart),
        "final t = cond ? foo() : bar();"
    );
    assert_eq!(
        fmt_flat_lang("final t = cond ? a?.b() : c();", MacroLang::Dart),
        "final t = cond ? a?.b() : c();"
    );
    assert_eq!(
        fmt_flat_lang("final t = cond ? a ?? b() : c();", MacroLang::Dart),
        "final t = cond ? a ?? b() : c();"
    );
    assert_eq!(
        fmt_flat_lang("final idx = items?[0];", MacroLang::Dart),
        "final idx = items?[0];"
    );
    assert_eq!(
        fmt_flat_lang("final ok = a < 1 && b > 2;", MacroLang::Dart),
        "final ok = a < 1 && b > 2;"
    );
    assert_eq!(
        fmt_flat_lang("final ok = a < b + c && d > e;", MacroLang::Dart),
        "final ok = a < b + c && d > e;"
    );
    assert_eq!(
        fmt_flat_lang("final s = x << 1;", MacroLang::Dart),
        "final s = x << 1;"
    );
    assert_eq!(
        fmt_flat_lang("final m = const {\"a\": 1};", MacroLang::Dart),
        "final m = const {\"a\": 1};"
    );
    assert_eq!(
        fmt_flat_lang("return {\"a\": 1};", MacroLang::Dart),
        "return {\"a\": 1};"
    );
    assert_eq!(
        fmt_flat_lang("case (1, 2):", MacroLang::Dart),
        "case (1, 2):"
    );
    assert_eq!(
        fmt_flat_lang("final x = foo(a, b) + 1;", MacroLang::Dart),
        "final x = foo(a, b) + 1;"
    );
    assert_eq!(
        fmt_flat_lang("final x = $T(ty)<$T(arg)>();", MacroLang::Dart),
        "final x = %T<%T>();"
    );
    for src in [
        "Dart { void f({required int a,}) {} }",
        "Dart { void f({\n    required int a,\n}) {} }",
        "Dart { void f(int a, {\n    required int b,\n}) {} }",
        "Dart { final x =\n    compute(a, b); }",
        "Dart { int f() =>\n    compute(a, b); }",
        "Dart { final x = $L(raw); }",
        "Dart { int f() => $L(raw); }",
        "Dart { final x = Foo<$T(a)>(); }",
        "Dart { final x = Foo<a < b>(); }",
        "Dart { final x = Foo<>(); }",
        "Dart { final x = 1<int>[]; }",
        "Dart { final x = cond ? a?.b : c; }",
        "Dart { final x = a?.b()..c(); }",
        "Dart { final x = a ?..b(); }",
        "Dart { final x = $if(flag) { 1 }; }",
        "Dart { class Empty<T> {} }",
        "Dart { final f = (int x) sync* { yield x; }; }",
        "Dart { final m = <String, int>{\n    \"a\": 1,\n}; }",
        "Dart { final a = b + foo(c, d); }",
        "Dart { final f = () { return 1; }; }",
    ] {
        let input: TokenStream = src.parse().unwrap();
        assert!(
            super::super::parse_input(input).is_ok(),
            "failed to parse Dart edge case: {src}"
        );
    }

    // Top-level `$C(...)`/`$L(...)` anywhere in `=`/`=>` RHS is excluded from
    // attached RHS wrapping so raw/multiline splices are never reparsed.
    for expr in [
        "final x = await $C(block)",
        "final x = const $C(block)",
        "final x = prefix + $L(raw)",
        "String f() => await $C(block)",
        "typedef Foo = $L(raw)",
    ] {
        let tokens: Vec<TokenTree> = expr.parse::<TokenStream>().unwrap().into_iter().collect();
        let formatted = tokens_to_format(&tokens, MacroLang::Dart).unwrap();
        assert!(
            formatted.args().iter().all(|arg| !matches!(
                arg,
                QuoteArg::Layout {
                    spec: LayoutPlan::DartAttachedEqualsRhs
                        | LayoutPlan::DartAttachedBlockEqualsRhs
                        | LayoutPlan::DartAttachedArrowRhs
                        | LayoutPlan::DartAttachedBlockArrowRhs,
                    ..
                }
            )),
            "expected no attached RHS layout for `{expr}`"
        );
    }

    // `class Box<T>{}` keeps space before `{`, constructor initializer list
    // `Pair(...) : _a = a, _b = b` does not split `=`, collection-if `<String>{}`
    // stays tight, single-field named records with `?` classify cleanly, and
    // bare/method calls with trailing maps/lists are CallArguments (not DartMixedParams).
    assert_eq!(
        fmt_flat_lang("class Box<T>{}", MacroLang::Dart),
        "class Box<T> {}"
    );
    assert_eq!(
        fmt_flat_lang("Pair(int a, int b) : _a = a, _b = b;", MacroLang::Dart),
        "Pair(int a, int b) : _a = a, _b = b;"
    );
    assert_eq!(
        fmt_flat_lang("[if (cond) <String>{\"a\", \"b\"}]", MacroLang::Dart),
        "[if (cond) <String>{\"a\", \"b\"}]"
    );
    assert_eq!(
        fmt_flat_lang("(name: user?.name)", MacroLang::Dart),
        "(name: user?.name)"
    );
    assert_eq!(
        fmt_flat_lang("(host: maybe ?? \"x\")", MacroLang::Dart),
        "(host: maybe ?? \"x\")"
    );
    let call_tokens: Vec<TokenTree> = "client.post(url, {\"host\": \"x\"})"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    let call_fmt = tokens_to_format(&call_tokens, MacroLang::Dart).unwrap();
    assert!(
        call_fmt
            .args()
            .iter()
            .all(|arg| !matches!(arg, QuoteArg::DartMixedParams { .. })),
        "method call must not classify as DartMixedParams"
    );
    let super_tokens: Vec<TokenTree> = "super(a, [1, 2])"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    let super_fmt = tokens_to_format(&super_tokens, MacroLang::Dart).unwrap();
    assert!(
        super_fmt
            .args()
            .iter()
            .all(|arg| !matches!(arg, QuoteArg::DartMixedParams { .. })),
        "super call must not classify as DartMixedParams"
    );

    // Additional Dart classification edge cases: named/const/factory constructors,
    // nested collections (`[[]]`, `[foo([1, 2])]`), non-huggable calls (`$for`,
    // empty `[]`), generic vs comparison/literal rejection, `is! pkg.Type?` /
    // `is Box<int>?` / `cond ? foo() : bar()`, `if`-expression RHS, and
    // single-side error propagation in mixed params and cascades.
    for src in [
        "Dart { const Foo.named(int a, {required int b}); }",
        "Dart { factory $T(cls).fromJson(Map<String, Object> data); }",
        "Dart { final x = () => 1; }",
        "Dart { final x = [if (cond) 1, []]; }",
        "Dart { final x = [foo([1, 2])]; }",
        "Dart { client.post(url, $for(x in xs; separator = \", \") { $L(x) }); }",
        "Dart { client.post(url, []); }",
        "Dart { final x = cond ? v is! pkg.Foo? : false; }",
        "Dart { final x = cond ? v is Box<int>? : false; }",
        "Dart { final x = cond ? foo() : bar(); }",
        "Dart { final x = a?.b() ?? c; }",
        "Dart { final x = Foo<Bar<int>>(); }",
        "Dart { final x = Foo<1>(); }",
        "Dart { final x = Foo<a + b>(); }",
        "Dart { final x = a << 1; }",
        "Dart { final x = a <= b; }",
        "Dart { final x = a > { 1 }; }",
        "Dart { final x = if (c) 1; }",
        "Dart { void f() { return; } }",
        "Dart { final x = a ?..b(); }",
    ] {
        let input: TokenStream = src.parse().unwrap();
        assert!(
            super::super::parse_input(input).is_ok(),
            "failed to parse Dart classification edge case: {src}"
        );
    }

    for invalid in [
        "Dart { void f(int $N(struct), {required int b}) {} }",
        "Dart { void f(int a, {required int $N(struct)}) {} }",
        "Dart { $N(struct)..write(\"a\"); }",
    ] {
        let input: TokenStream = invalid.parse().unwrap();
        assert!(
            super::super::parse_input(input).is_err(),
            "expected error for invalid Dart input: {invalid}"
        );
    }
}

#[test]
fn php_structured_groups_spacing_and_error_accumulation() {
    assert!(LayoutPlan::PhpHuggingCall.owns_open_delimiter());

    // Operators: concatenation, compound concat, variadic/unpack/callable,
    // nullsafe, declare, casts, references, error-suppress, null-coalescing,
    // spaceship, static access, arrow, and fn/function/foreach/elseif spacing.
    assert_eq!(
        fmt_flat_lang("$$out = $$a.$$b;", MacroLang::Php),
        "$out = $a . $b;"
    );
    assert_eq!(
        fmt_flat_lang("$$out .= $$suffix;", MacroLang::Php),
        "$out .= $suffix;"
    );
    assert_eq!(
        fmt_flat_lang("function f(int ...$$args): void", MacroLang::Php),
        "function f(int ...$args): void"
    );
    assert_eq!(
        fmt_flat_lang("call($$a, ...$$rest);", MacroLang::Php),
        "call($a, ...$rest);"
    );
    assert_eq!(
        fmt_flat_lang("$$fn = strlen(...);", MacroLang::Php),
        "$fn = strlen(...);"
    );
    assert_eq!(
        fmt_flat_lang("$$name = $$user?->profile()?->name;", MacroLang::Php),
        "$name = $user?->profile()?->name;"
    );
    assert_eq!(
        fmt_flat_lang("declare(strict_types=1);", MacroLang::Php),
        "declare(strict_types=1);"
    );
    assert_eq!(
        fmt_flat_lang("$$n = (int)$$x;", MacroLang::Php),
        "$n = (int) $x;"
    );
    assert_eq!(
        fmt_flat_lang("$$s = (string) $$x;", MacroLang::Php),
        "$s = (string) $x;"
    );
    assert_eq!(
        fmt_flat_lang("$$ref = &$$target;", MacroLang::Php),
        "$ref = &$target;"
    );
    assert_eq!(
        fmt_flat_lang("$$ok = @file_get_contents($$path);", MacroLang::Php),
        "$ok = @file_get_contents($path);"
    );
    assert_eq!(
        fmt_flat_lang("$$v = $$a ?? $$b;", MacroLang::Php),
        "$v = $a ?? $b;"
    );
    assert_eq!(
        fmt_flat_lang("$$a ??= $$default;", MacroLang::Php),
        "$a ??= $default;"
    );
    assert_eq!(
        fmt_flat_lang("$$cmp = $$a <=> $$b;", MacroLang::Php),
        "$cmp = $a <=> $b;"
    );
    assert_eq!(
        fmt_flat_lang("$$r = Foo::create($$a, $$b);", MacroLang::Php),
        "$r = Foo::create($a, $b);"
    );
    assert_eq!(
        fmt_flat_lang("foreach($$items as $$k => $$v)", MacroLang::Php),
        "foreach ($items as $k => $v)"
    );
    assert_eq!(
        fmt_flat_lang("elseif($$a > 0)", MacroLang::Php),
        "elseif ($a > 0)"
    );
    assert_eq!(
        fmt_flat_lang("$$f = function(int $$x) use($$y): int", MacroLang::Php),
        "$f = function (int $x) use ($y): int"
    );
    assert_eq!(
        fmt_flat_lang("$$f = fn(int $$x): int => $$x + 1;", MacroLang::Php),
        "$f = fn(int $x): int => $x + 1;"
    );
    assert_eq!(
        fmt_flat_lang("$$o = new class($$a, $$b)", MacroLang::Php),
        "$o = new class($a, $b)"
    );

    // Compact union/intersection/DNF in type positions vs spaced bitwise `|` / `&`.
    assert_eq!(
        fmt_flat_lang("public int|string $$id;", MacroLang::Php),
        "public int|string $id;"
    );
    assert_eq!(
        fmt_flat_lang(
            "public (Countable&Iterator)|null $$iter = null;",
            MacroLang::Php
        ),
        "public (Countable&Iterator)|null $iter = null;"
    );
    assert_eq!(
        fmt_flat_lang("public const int|string VERSION = 1;", MacroLang::Php),
        "public const int|string VERSION = 1;"
    );
    assert_eq!(
        fmt_flat_lang(
            "function handle(int|string $$id, (A&B)|null $$x): Countable&Iterator",
            MacroLang::Php
        ),
        "function handle(int|string $id, (A&B)|null $x): Countable&Iterator"
    );
    assert_eq!(
        fmt_flat_lang("$$bits = $$a | $$b;", MacroLang::Php),
        "$bits = $a | $b;"
    );
    assert_eq!(
        fmt_flat_lang("$$mask = FLAG_A & FLAG_B;", MacroLang::Php),
        "$mask = FLAG_A & FLAG_B;"
    );
    assert_eq!(
        fmt_flat_lang("$$m1 = FLAG_A & $$mask;", MacroLang::Php),
        "$m1 = FLAG_A & $mask;"
    );
    assert_eq!(
        fmt_flat_lang("$$m2 = self::MASK & $$flags;", MacroLang::Php),
        "$m2 = self::MASK & $flags;"
    );
    assert_eq!(
        fmt_flat_lang("$$m3 = $$this->flags & $$mask;", MacroLang::Php),
        "$m3 = $this->flags & $mask;"
    );
    assert_eq!(
        fmt_flat_lang("$$m4 = $$obj?->flags & $$mask;", MacroLang::Php),
        "$m4 = $obj?->flags & $mask;"
    );
    assert_eq!(fmt_flat_lang("return &$$x;", MacroLang::Php), "return &$x;");
    assert_eq!(
        fmt_flat_lang("foreach ($$xs as &$$v)", MacroLang::Php),
        "foreach ($xs as &$v)"
    );
    assert_eq!(
        fmt_flat_lang(
            "function foo(array &$$items, (A&B) &$$pair, int $$n = FLAG_A & $$mask): void",
            MacroLang::Php
        ),
        "function foo(array &$items, (A&B) &$pair, int $n = FLAG_A & $mask): void"
    );
    assert_eq!(
        fmt_flat_lang("return $$cond ? getA() : $$b | $$c;", MacroLang::Php),
        "return $cond ? getA() : $b | $c;"
    );
    assert_eq!(
        fmt_flat_lang("$$x = $$cond ? ($$a) : $$b & $$c;", MacroLang::Php),
        "$x = $cond ? ($a) : $b & $c;"
    );
    assert_eq!(
        fmt_flat_lang(
            "return $$cond ? getA() : (FLAG_A & FLAG_B) | FLAG_C;",
            MacroLang::Php
        ),
        "return $cond ? getA() : (FLAG_A & FLAG_B) | FLAG_C;"
    );
    assert_eq!(
        fmt_flat_lang("$$g = fn&(int $$x): int => $$x;", MacroLang::Php),
        "$g = fn&(int $x): int => $x;"
    );
    assert_eq!(
        fmt_flat_lang("public ($T(a)&$T(b))|null $$x;", MacroLang::Php),
        "public (%T&%T)|null $x;"
    );
    assert_eq!(
        fmt_flat_lang("$$f = function (){};", MacroLang::Php),
        "$f = function () {};"
    );
    assert_eq!(
        fmt_flat_lang("$$o = new class($$a){};", MacroLang::Php),
        "$o = new class($a) {};"
    );
    assert_eq!(
        fmt_flat_lang("$$ok = $$a || $$b && $$c;", MacroLang::Php),
        "$ok = $a || $b && $c;"
    );

    // `for (;;)` stays tight and named arguments inside `for (...)` keep `start: 0`.
    assert_eq!(fmt_flat_lang("for (;;)", MacroLang::Php), "for (;;)");
    assert_eq!(
        fmt_flat_lang(
            "for ($$i = init(start: 0); $$i < 10; $$i++)",
            MacroLang::Php
        ),
        "for ($i = init(start: 0); $i < 10; $i++)"
    );

    // Arrays, attributes, and class/interface/enum headers.
    assert_eq!(
        fmt_flat_lang("#[Route(\"/api\", methods: [\"GET\"])]", MacroLang::Php),
        "#[Route(\"/api\", methods: [\"GET\"])]"
    );
    assert_eq!(
        fmt_flat_lang("$$arr = [\"a\" => 1, \"b\" => 2];", MacroLang::Php),
        "$arr = [\"a\" => 1, \"b\" => 2];"
    );
    assert_eq!(
        fmt_flat_lang("class Foo extends Base implements A, B", MacroLang::Php),
        "class Foo extends Base implements A, B"
    );
    assert_eq!(
        fmt_flat_lang("interface Bar extends A, B", MacroLang::Php),
        "interface Bar extends A, B"
    );

    // Single-argument compound hugging call vs non-hugging multi-arg call.
    let hug_tokens: Vec<TokenTree> = "dispatch([\"a\", \"b\"])"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    let hug_fmt = tokens_to_format(&hug_tokens, MacroLang::Php).unwrap();
    assert!(
        hug_fmt.args().iter().any(|arg| matches!(
            arg,
            QuoteArg::Layout {
                spec: LayoutPlan::PhpHuggingCall,
                ..
            }
        )),
        "expected PhpHuggingCall for single-array call"
    );

    // Exclusions from attached `=` RHS: `.=`, `??=`, bare `$C`/`$L`, control-flow headers,
    // and scalar/array/non-new call RHS (which stay attached without `PhpAttachedEqualsRhs`).
    for expr in [
        "$$a .= compute()",
        "$$a ??= compute()",
        "$$x = $C(block)",
        "$$x = $L(raw)",
        "$$x = $$a + $C(block)",
        "$$x = \"literal\"",
        "$$x = 42",
        "$$x = true",
        "$$x = [1, 2, 3]",
        "$$x = Foo::create($$a, $$b)",
        "if ($$x = next())",
    ] {
        let tokens: Vec<TokenTree> = expr.parse::<TokenStream>().unwrap().into_iter().collect();
        let formatted = tokens_to_format(&tokens, MacroLang::Php).unwrap();
        assert!(
            formatted.args().iter().all(|arg| !matches!(
                arg,
                QuoteArg::Layout {
                    spec: LayoutPlan::PhpAttachedEqualsRhs(_),
                    ..
                }
            )),
            "expected no PhpAttachedEqualsRhs for `{expr}`"
        );
    }

    // Standard `= rhs` (variable / constant / `new` / zero-arg call) and `match` arm `=>`
    // attach via `PhpAttachedEqualsRhs` / `PhpAttachedMatchArrowRhs`.
    for expr in [
        "$$x = $$veryLongVariableName;",
        "$$x = new Service($$a, $$b);",
        "$$x = compute();",
    ] {
        let tokens: Vec<TokenTree> = expr.parse::<TokenStream>().unwrap().into_iter().collect();
        let formatted = tokens_to_format(&tokens, MacroLang::Php).unwrap();
        assert!(
            formatted.args().iter().any(|arg| matches!(
                arg,
                QuoteArg::Layout {
                    spec: LayoutPlan::PhpAttachedEqualsRhs(_),
                    ..
                }
            )),
            "expected PhpAttachedEqualsRhs for `{expr}`"
        );
    }
    let arm_tokens: Vec<TokenTree> = "1 => $$veryLongVariableName,"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    let arm_fmt = tokens_to_format(&arm_tokens, MacroLang::Php).unwrap();
    assert!(
        arm_fmt.args().iter().any(|arg| matches!(
            arg,
            QuoteArg::Layout {
                spec: LayoutPlan::PhpAttachedMatchArrowRhs,
                ..
            }
        )),
        "expected PhpAttachedMatchArrowRhs for match arm"
    );

    // Valid PHP edge cases covering empty collapsed declarations, interface method
    // signatures, promoted constructors, multiline arrays, closures, and comments.
    for src in [
        "Php { class Empty {} }",
        "Php { class Sub extends Base {} }",
        "Php { readonly class ReadonlyEmpty {} }",
        "Php { interface Service { public function run(int $$a, string $$b): void; } }",
        "Php { public function __construct(public readonly string $$host, private int $$port) {} }",
        "Php { function &getRef(): int { return $$x; } }",
        "Php { $$f = function &(int $$x): int { return $$x; }; }",
        "Php { $$g = fn&(int $$x): int => $$x; }",
        "Php { $$o = new readonly class extends Base { public int $$n = 1; }; }",
        "Php { $$a = [\n    \"k\" => \"v\",\n]; }",
        "Php { $$a = [\n    1,\n\n    2,\n]; }",
        "Php { $$a = [\"k\" => \"v\"]; }",
        "Php { $$n = -42; }",
        "Php { $$v = $$arr[$$i]; }",
        "Php { $$b1 = $$arr[0] & $$mask; }",
        "Php { $$b2 = ($$a) & $$b; }",
        "Php { $$b3 = 1 & $$mask; }",
        "Php { $$ref = &$N(target); }",
        "Php { $$trailingCall = foo($$a, $$b,); }",
        "Php { $$gtCall = outer($$a > inner($$b)); }",
        "Php { $$refUnion = function &(int $$x): int|string { return $$x; }; }",
        "Php { $$arrowRefUnion = fn&(int $$x): int|string => $$x; }",
        "Php { $$nonDnf = function (int $$x = ($$a & $$b)): int { return $$x; }; }",
        "Php { $$ok = isset($$x) && empty($$y); }",
        "Php { $$non_cast = $$fn(int); }",
        "Php { $$non_new = foo(class(1)); }",
        "Php { $$non_new2 = return class(1); }",
        "Php { readonly class Foo extends Bar }",
        "Php { 1 => $$veryLongVariableName }",
        "Php { $$c = foo(host:\"x\"); }",
        "Php { $$p = ($for(x in xs; separator = \", \", trailing = true) { $$x }); }",
        "Php { for ($for(x in xs; separator = \"; \", trailing = true) { $$x = 0 }) { work(); } }",
        "Php { $$f = fn(int $$x): int => $$x + 1; }",
        "Php { $$x = $$y $comment(\"note\"); }",
        "Php { $N(a) = $N(b); }",
        "Php { enum Status: string implements A, B { case Ok = \"ok\"; } }",
    ] {
        let input: TokenStream = src.parse().unwrap();
        assert!(
            super::super::parse_input(input).is_ok(),
            "failed to parse PHP edge case: {src}"
        );
    }

    // Direct `catch (A|B $$e)` header formatting in `tokens_to_format`.
    assert_eq!(
        fmt_flat_lang("catch (FirstEx|SecondEx $$e)", MacroLang::Php),
        "catch (FirstEx|SecondEx $e)"
    );

    // Multi-error accumulation across attached `=`, `match` `=>`, header clauses,
    // anonymous class headers, function signatures, empty declarations, and comments.
    for (src, expected_count) in [
        (
            "Php { $$$N(struct) = new $T(let)($L(enum)) $comment(for); }",
            4,
        ),
        ("Php { $L(let) => $N(struct) $comment(for), }", 3),
        ("Php { $N(struct) = new $T(let)($L(enum)); }", 3),
        ("Php { $N(struct) = $N(enum); }", 2),
        ("Php { $N(struct) => $N(enum) $comment(for), }", 3),
        ("Php { $$x = new $T(let)($L(enum)); }", 2),
        ("Php { 1 => $N(struct), }", 1),
        ("Php { class A extends $T(let) {} }", 1),
        ("Php { class A implements $T(let) {} }", 1),
        (
            "Php { class $N(struct) extends $T(let) implements $T(enum) {} }",
            3,
        ),
        (
            "Php { $$o = new class extends $T(let) implements $T(enum) { public int $$x = 1; }; }",
            2,
        ),
        (
            "Php { public function $N(struct)($T(let) $$a): $T(enum); }",
            3,
        ),
        (
            "Php { public function $N(struct)($T(let) $$a): $T(enum) {} }",
            3,
        ),
    ] {
        let input: TokenStream = src.parse().unwrap();
        let err = match super::super::parse_input(input) {
            Ok(_) => panic!("expected accumulated errors for {src}"),
            Err(err) => err,
        };
        let messages: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
        assert_eq!(messages.len(), expected_count, "for {src}: {messages:?}");
    }
}

#[test]
fn ocaml_policy_collections_operators_pipes_vals_and_error_recovery() {
    let fmt_ocaml_literal = |src: &str| {
        let tokens: Vec<TokenTree> = src.parse::<TokenStream>().unwrap().into_iter().collect();
        let fc = tokens_to_format(&tokens, MacroLang::OCaml).unwrap();
        assert_eq!(fc.format(), "%L", "for {src}");
        let [QuoteArg::Literal(crate::ir::StringValue::Literal(text))] = fc.args() else {
            panic!(
                "expected single QuoteArg::Literal for {src} (got {} args)",
                fc.args().len()
            );
        };
        text.clone()
    };

    // Collections, record updates, tuples, and trailing separator normalization.
    assert_eq!(fmt_ocaml_literal("[]"), "[]");
    assert_eq!(fmt_flat_lang("[1; 2; 3]", MacroLang::OCaml), "[ 1; 2; 3 ]");
    assert_eq!(fmt_flat_lang("[1; 2;]", MacroLang::OCaml), "[ 1; 2 ]");
    assert_eq!(fmt_ocaml_literal("[||]"), "[||]");
    assert_eq!(
        fmt_flat_lang("[|1; 2; 3|]", MacroLang::OCaml),
        "[| 1; 2; 3 |]"
    );
    assert_eq!(fmt_flat_lang("[|1; 2;|]", MacroLang::OCaml), "[| 1; 2 |]");
    assert_eq!(fmt_ocaml_literal("{}"), "{}");
    assert_eq!(
        fmt_flat_lang("{ a = 1; b = 2; }", MacroLang::OCaml),
        "{ a = 1; b = 2 }"
    );
    assert_eq!(
        fmt_flat_lang("{ name; age }", MacroLang::OCaml),
        "{ name; age }"
    );
    assert_eq!(
        fmt_flat_lang("{ user with name = \"Bob\"; age = 30; }", MacroLang::OCaml),
        "{ user with name = \"Bob\"; age = 30 }"
    );
    assert_eq!(fmt_flat_lang("(a, b, c,)", MacroLang::OCaml), "(a, b, c)");

    // Operator sections always pad interior spaces, preventing `(*)` comment hazard.
    for (src, expected) in [
        ("(*)", "( * )"),
        ("( * )", "( * )"),
        ("(+)", "( + )"),
        ("(+.)", "( +. )"),
        ("(|>)", "( |> )"),
        ("(@)", "( @ )"),
        ("(@@)", "( @@ )"),
        ("(<>)", "( <> )"),
    ] {
        assert_eq!(fmt_ocaml_literal(src), expected, "for {src}");
    }

    // Float operators, `@`/`@@` vs attributes, `#` method calls vs polymorphic
    // variants, labeled args/types, `:=`/`:>`, unary `-`, binary after `{...}`, `s.[0]`.
    assert_eq!(
        fmt_flat_lang("a +. b -. c *. d /. e", MacroLang::OCaml),
        "a +. b -. c *. d /. e"
    );
    assert_eq!(
        fmt_flat_lang("List.map f p.name", MacroLang::OCaml),
        "List.map f p.name"
    );
    assert_eq!(
        fmt_flat_lang("f @@ (xs @ ys)", MacroLang::OCaml),
        "f @@ (xs @ ys)"
    );
    assert_eq!(
        fmt_flat_lang("x [@inline] [@@warning \"-32\"]", MacroLang::OCaml),
        "x [@inline] [@@warning \"-32\"]"
    );
    assert_eq!(
        fmt_flat_lang("obj #call arg", MacroLang::OCaml),
        "obj#call arg"
    );
    assert_eq!(
        fmt_flat_lang("(get_obj ())#call arg", MacroLang::OCaml),
        "(get_obj ())#call arg"
    );
    assert_eq!(
        fmt_flat_lang("fun #color -> 1", MacroLang::OCaml),
        "fun #color -> 1"
    );
    assert_eq!(
        fmt_flat_lang("val f : #point -> int", MacroLang::OCaml),
        "val f : #point -> int"
    );
    assert_eq!(
        fmt_flat_lang("f ~lbl: 10 ?opt:(Some 2) ~x:$N(v)", MacroLang::OCaml),
        "f ~lbl:10 ?opt:(Some 2) ~x:%N"
    );
    assert_eq!(
        fmt_flat_lang("let r = (v :> super)", MacroLang::OCaml),
        "let r = (v :> super)"
    );
    assert_eq!(
        fmt_flat_lang("r := !r - 1", MacroLang::OCaml),
        "r := !r - 1"
    );
    assert_eq!(
        fmt_flat_lang("if cond then -(a + b) else -c", MacroLang::OCaml),
        "if cond then -(a + b) else -c"
    );
    assert_eq!(
        fmt_flat_lang("{ a = 1 } - 2", MacroLang::OCaml),
        "{ a = 1 } - 2"
    );
    assert_eq!(
        fmt_flat_lang("{ a = 1 } * 2", MacroLang::OCaml),
        "{ a = 1 } * 2"
    );
    assert_eq!(fmt_flat_lang("s.[0]", MacroLang::OCaml), "s.[0]");

    // LayoutPlan verification for pipe chains, attached `let =` / `let = ... in`,
    // `type =` alias vs record type, `val : a -> b`, and `Some { ... }`.
    let pipe_tokens: Vec<TokenTree> = "a |> b |> c"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    let pipe_fmt = tokens_to_format(&pipe_tokens, MacroLang::OCaml).unwrap();
    assert!(pipe_fmt.args().iter().any(|arg| matches!(
        arg,
        QuoteArg::Layout {
            spec: LayoutPlan::OcamlConsistentGroup,
            ..
        }
    )));

    let let_in_tokens: Vec<TokenTree> = "let x = 1 in"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    let let_in_fmt = tokens_to_format(&let_in_tokens, MacroLang::OCaml).unwrap();
    assert!(let_in_fmt.args().iter().any(|arg| matches!(
        arg,
        QuoteArg::Layout {
            spec: LayoutPlan::OcamlAttachedRhs(crate::ir::OcamlAttachedRhsKindPlan::EqualsWithIn),
            ..
        }
    )));

    let type_rec_tokens: Vec<TokenTree> = "type t = { a : int; b : string }"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    let type_rec_fmt = tokens_to_format(&type_rec_tokens, MacroLang::OCaml).unwrap();
    assert!(
        !type_rec_fmt.args().iter().any(|arg| matches!(
            arg,
            QuoteArg::Layout {
                spec: LayoutPlan::OcamlAttachedRhs(_),
                ..
            }
        )),
        "record type must keep `{{` on the `type ... =` line"
    );

    let val_tokens: Vec<TokenTree> = "val lookup : label:string -> ?fallback:int -> int"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    let val_fmt = tokens_to_format(&val_tokens, MacroLang::OCaml).unwrap();
    assert!(val_fmt.args().iter().any(|arg| matches!(
        arg,
        QuoteArg::Layout {
            spec: LayoutPlan::OcamlAttachedRhs(crate::ir::OcamlAttachedRhsKindPlan::Colon),
            code,
        } if code.args().iter().any(|inner| matches!(
            inner,
            QuoteArg::Layout {
                spec: LayoutPlan::OcamlConsistentGroup,
                ..
            }
        ))
    )));

    let ctor_tokens: Vec<TokenTree> = "Some { a = 1; b = 2 }"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    let ctor_fmt = tokens_to_format(&ctor_tokens, MacroLang::OCaml).unwrap();
    assert!(ctor_fmt.args().iter().any(|arg| matches!(
        arg,
        QuoteArg::Layout {
            spec: LayoutPlan::OcamlAttachedRhs(crate::ir::OcamlAttachedRhsKindPlan::ConstructorArg),
            ..
        }
    )));

    // Deferred inline comments and `$for` loops with `; ` / `, ` separators.
    let comment_tokens: Vec<TokenTree> = "let x = 42 $comment(\"note\")"
        .parse::<TokenStream>()
        .unwrap()
        .into_iter()
        .collect();
    let comment_fmt = tokens_to_format(&comment_tokens, MacroLang::OCaml).unwrap();
    assert!(
        comment_fmt
            .args()
            .iter()
            .any(|arg| matches!(arg, QuoteArg::LineSuffixComment { .. }))
    );

    for src in [
        "OCaml { let xs = [$for(x in xs; separator = \"; \") { $N(x) }] }",
        "OCaml { let arr = [|$for(x in xs; separator = \"; \") { $N(x) }|] }",
        "OCaml { let rec = { $for((k, v) in fs; separator = \"; \") { $N(k) = $N(v) } } }",
        "OCaml { let tup = ($for(x in xs; separator = \", \") { $N(x) }) }",
        "OCaml { let raw = $L(\"opaque\") }",
        "OCaml { let x = { a = 1; b = 2 $comment(\"tail\") } }",
        "OCaml { let x = (a, b $comment(\"tail\")) }",
        "OCaml { let x = Some { a = 1; b = 2 } $comment(\"tail\") }",
        "OCaml { let x = a |> b $comment(\"tail\") }",
        "OCaml { val x : int $comment(\"tail\") }",
        "OCaml { let f = fun x -> -x }",
        "OCaml { let x = { a = 1\n\nb = 2 } }",
        "OCaml { let m = obj #$N(meth) arg }",
        "OCaml { val empty_rhs : }",
        "OCaml { val raw_ty : $L(\"int\") }",
        "OCaml { let e = Some {} }",
        "OCaml { let m = Some { a = 1\n\nb = 2 } }",
        "OCaml { let x = a $comment(\"mid\") |> b }",
        "OCaml { val f : a $comment(\"mid\") -> b }",
        "OCaml { let x = a |> }",
        "OCaml { let x = |> a }",
        "OCaml { val f : -> int }",
        "OCaml { val f : int -> }",
        "OCaml { let x = [ 0; $for(it in xs; separator = \"; \") { $N(it) } ] }",
        "OCaml { let t = (first, $for(it in xs; separator = \", \") { $N(it) }) }",
        "OCaml { let rec = { a = 1; b = 2 } }",
    ] {
        let input: TokenStream = src.parse().unwrap();
        assert!(
            super::super::parse_input(input).is_ok(),
            "failed to parse OCaml edge case: {src}"
        );
    }

    // Multi-error accumulation across OCaml groups, record updates, attached `=`,
    // `val : a -> b`, pipe chains, and constructor record applications.
    for (src, expected_count) in [
        (
            "OCaml { let x = { $N(struct) with $N(let) = $L(enum) } }",
            3,
        ),
        ("OCaml { let x = { $N(struct) with a = 1 } }", 1),
        ("OCaml { let x = { u with $N(let) = 1 } }", 1),
        ("OCaml { let $N(struct) = $N(let) $comment(for) }", 3),
        (
            "OCaml { val $N(struct) : $T(let) -> $T(enum) $comment(for) }",
            4,
        ),
        (
            "OCaml { let $N(struct) = $N(let) |> $N(enum) $comment(for) }",
            4,
        ),
        ("OCaml { Some { $N(struct) = $L(let) } $comment(for) }", 3),
        ("OCaml { [| $N(struct); $L(let) |] }", 2),
        // Trailing `$comment(for)` in non-statement-root pipe/ctor contexts must
        // never be dropped or swallow its `syn::Error`.
        ("OCaml { let x = a |> b $comment(for) in }", 1),
        ("OCaml { let x = Some { a = 1 } $comment(for) in }", 1),
        ("OCaml { $if(flag) { a |> b $comment(for) } }", 1),
    ] {
        let input: TokenStream = src.parse().unwrap();
        let err = match super::super::parse_input(input) {
            Ok(_) => panic!("expected accumulated errors for {src}"),
            Err(err) => err,
        };
        let messages: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
        assert_eq!(messages.len(), expected_count, "for {src}: {messages:?}");
    }

    // Operators adjacent to `$` interpolations, unary float negation, and
    // tilde operator sections.
    for (src, expected) in [
        ("$N(head)::$N(tail)", "%N :: %N"),
        ("1::$N(tail)", "1 :: %N"),
        ("xs@$N(ys)", "xs @ %N"),
        ("f@@$N(y)", "f @@ %N"),
        ("r:=$N(v)", "r := %N"),
        ("fun x ->$N(y)", "fun x -> %N"),
        ("(~-)", "%L"),
        ("(~-.)", "%L"),
        ("(~+)", "%L"),
        ("if true then -.x else -.y", "if true then -.x else -.y"),
        ("a -. b +. c", "a -. b +. c"),
    ] {
        let tokens: Vec<TokenTree> = src.parse::<TokenStream>().unwrap().into_iter().collect();
        let fmt = tokens_to_format(&tokens, MacroLang::OCaml).unwrap();
        assert_eq!(fmt.format(), expected, "for OCaml source {src:?}");
    }
}
