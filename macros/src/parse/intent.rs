use proc_macro2::{Delimiter, TokenTree};

use crate::ir::BranchIntent;

use super::lang::MacroLang;

/// Classify a parsed control-flow condition into a language-neutral block
/// role. Language-specific branches add only their own token shapes; common
/// keyword recognition is shared.
pub(super) fn classify_branch(tokens: &[TokenTree], lang: MacroLang) -> BranchIntent {
    match lang {
        MacroLang::Go => go_intent(tokens),
        MacroLang::Cpp => cpp_intent(tokens),
        MacroLang::Swift => swift_intent(tokens),
        MacroLang::Kotlin => kotlin_intent(tokens),
        MacroLang::Scala => scala_intent(tokens),
        MacroLang::Haskell => haskell_intent(tokens),
        MacroLang::OCaml => ocaml_intent(tokens),
        MacroLang::Bash | MacroLang::Zsh => shell_intent(tokens, lang),
        _ => common_intent(tokens),
    }
}

fn swift_intent(tokens: &[TokenTree]) -> BranchIntent {
    common_intent(super::swift_groups::strip_swift_label(tokens))
}

fn kotlin_intent(tokens: &[TokenTree]) -> BranchIntent {
    let start = if let Some(after_ident) = super::util::consume_ident_or_name_interp(tokens, 0)
        && matches!(
            tokens.get(after_ident),
            Some(TokenTree::Punct(p)) if p.as_char() == '@'
        ) {
        after_ident + 1
    } else {
        0
    };
    common_intent(&tokens[start..])
}

fn scala_intent(tokens: &[TokenTree]) -> BranchIntent {
    if super::scala_groups::is_scala_for_header(tokens) {
        BranchIntent::For
    } else {
        common_intent(tokens)
    }
}

fn go_intent(tokens: &[TokenTree]) -> BranchIntent {
    if first_ident_is(tokens, "go") && second_ident_is(tokens, "func") {
        BranchIntent::Function
    } else {
        common_intent(tokens)
    }
}

fn cpp_intent(tokens: &[TokenTree]) -> BranchIntent {
    if super::cpp_groups::is_cpp_lambda_header(tokens) {
        BranchIntent::Lambda
    } else {
        common_intent(tokens)
    }
}

fn haskell_intent(tokens: &[TokenTree]) -> BranchIntent {
    let common = common_intent(tokens);
    if common != BranchIntent::Generic {
        return common;
    }
    if last_ident_is(tokens, "do") {
        BranchIntent::Do
    } else {
        BranchIntent::Generic
    }
}

fn ocaml_intent(tokens: &[TokenTree]) -> BranchIntent {
    let common = common_intent(tokens);
    if common != BranchIntent::Generic {
        return common;
    }
    // `let f x = match/try/if ...` opens an OCaml control-flow expression
    // whose leading token is `let` or `and`, so check the keyword immediately
    // following the first top-level `=` before falling back to nested scans.
    if let Some(eq_pos) = tokens
        .iter()
        .enumerate()
        .position(|(index, _)| super::util::is_single_equals(tokens, index))
        && let Some(rhs_first) = tokens.get(eq_pos + 1)
    {
        if super::util::is_ident(rhs_first, "match") {
            return BranchIntent::Match;
        }
        if super::util::is_ident(rhs_first, "try") {
            return BranchIntent::Try;
        }
        if super::util::is_ident(rhs_first, "if") {
            return BranchIntent::If;
        }
    }
    if contains_ident(tokens, "match") {
        BranchIntent::Match
    } else if contains_ident(tokens, "try") {
        BranchIntent::Try
    } else {
        BranchIntent::Generic
    }
}

fn shell_intent(tokens: &[TokenTree], lang: MacroLang) -> BranchIntent {
    // Shell maps `select` to `For` (both emit `; do` / `done`) and POSIX
    // `name()` / `my-func()` (plus Zsh anonymous `()`) declarations to
    // `Function`. Delimiter punctuation is handled by the runtime shell adapters.
    if first_ident_is(tokens, "select") {
        BranchIntent::For
    } else if super::shell_groups::is_shell_posix_function_header(tokens, lang) {
        BranchIntent::Function
    } else {
        common_intent(tokens)
    }
}

fn common_intent(tokens: &[TokenTree]) -> BranchIntent {
    let Some(first) = first_ident(tokens) else {
        return BranchIntent::Generic;
    };
    match first.as_str() {
        "if" => BranchIntent::If,
        "elif" | "elseif" | "elsif" => BranchIntent::ElseIf,
        "else" => {
            if second_ident_is(tokens, "if") {
                BranchIntent::ElseIf
            } else {
                BranchIntent::Else
            }
        }
        "for" => BranchIntent::For,
        "while" => BranchIntent::While,
        "until" => BranchIntent::Until,
        "case" => BranchIntent::Case,
        "match" => BranchIntent::Match,
        "try" => BranchIntent::Try,
        "class" => BranchIntent::Class,
        "instance" => BranchIntent::Instance,
        "do" => BranchIntent::Do,
        "module" => {
            if second_ident_is(tokens, "type") {
                BranchIntent::ModuleType
            } else {
                BranchIntent::Module
            }
        }
        "function" | "func" | "fn" | "def" | "fun" => BranchIntent::Function,
        _ => BranchIntent::Generic,
    }
}

fn first_ident(tokens: &[TokenTree]) -> Option<String> {
    tokens.iter().find_map(|tt| match tt {
        TokenTree::Ident(id) => Some(id.to_string()),
        TokenTree::Group(g) if g.delimiter() == Delimiter::None => {
            let inner: Vec<TokenTree> = g.stream().into_iter().collect();
            first_ident(&inner)
        }
        _ => None,
    })
}

fn first_ident_is(tokens: &[TokenTree], expected: &str) -> bool {
    first_ident(tokens).as_deref() == Some(expected)
}

fn second_ident_is(tokens: &[TokenTree], expected: &str) -> bool {
    let mut idents = tokens.iter().filter_map(|tt| match tt {
        TokenTree::Ident(id) => Some(id.to_string()),
        TokenTree::Group(g) if g.delimiter() == Delimiter::None => {
            let inner: Vec<TokenTree> = g.stream().into_iter().collect();
            first_ident(&inner)
        }
        _ => None,
    });
    let _first = idents.next();
    idents.next().as_deref() == Some(expected)
}

fn last_ident_is(tokens: &[TokenTree], expected: &str) -> bool {
    tokens.iter().rev().find_map(|tt| match tt {
        TokenTree::Ident(id) => Some(id.to_string()),
        TokenTree::Group(g) if g.delimiter() == Delimiter::None => {
            let inner: Vec<TokenTree> = g.stream().into_iter().collect();
            last_ident_is(&inner, expected).then(|| expected.to_string())
        }
        _ => None,
    }) == Some(expected.to_string())
}

fn contains_ident(tokens: &[TokenTree], expected: &str) -> bool {
    tokens.iter().any(|tt| match tt {
        TokenTree::Ident(id) => id == expected,
        TokenTree::Group(g) => {
            let inner: Vec<TokenTree> = g.stream().into_iter().collect();
            contains_ident(&inner, expected)
        }
        _ => false,
    })
}
