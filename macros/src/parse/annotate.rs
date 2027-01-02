use proc_macro2::{Delimiter, Spacing, TokenTree};

use super::MacroLang;
use super::util::is_ident;

/// Annotations computed by pre-scanning the token stream.
/// Indexed by token position — each token gets one annotation.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(super) enum TokenAnnotation {
    #[default]
    Normal,
    /// Second `:` of `::` — suppress space after it.
    PathSepComplete,
    /// `<` used as generic opener (matched via stack).
    GenericOpen,
    /// `>` used as generic closer (matched via stack).
    GenericClose,
    /// `<` used as Ruby inheritance operator (`class Dog < Animal`).
    InheritanceAngle,
    /// `&` or `*` used as prefix operator (not binary).
    PrefixOp,
    /// `!` used as macro-call or postfix bang (span-adjacent to ident, paren/bracket group, or generic close).
    MacroBang,
    /// `?` in `?.` safe-call — suppress space before it.
    SafeCallQ,
    /// First `+` of `++` or first `-` of `--` used as postfix — suppress space before.
    PostfixIncDec,
    /// `*` used as postfix pointer marker (e.g. `Config*`) — suppress space before.
    PostfixStar,
    /// `&` used as postfix reference marker (e.g. `auto&`, `int&`) — suppress space before.
    PostfixAmpersand,
    /// `?` used as postfix nullable type or Rust try marker (e.g. `Int?`, `foo()?`) — suppress space before.
    PostfixQuestion,
    /// `?` used as nullable prefix (e.g. `?User`, `?string`) — suppress space after.
    NullablePrefix,
    /// `-` starting `->` when adjacent to preceding token (member access, not type arrow).
    ArrowOp,
    /// First `:` of `::` used as operator (not path separator) — space before it.
    DoubleColonOp,
    /// Group open (paren/bracket, or brace after `MacroBang`) that is span-adjacent
    /// to preceding token — suppress space (function call, array index, macro invocation).
    CallOpen,
    /// `=` span-adjacent to preceding token (shell-style `NAME=val`) — suppress space.
    AssignAdjacent,
    /// `:` inside a Python subscript slice (`items[start:stop]`).
    SliceColon,
    /// `:` span-adjacent to both neighbors (Lua method call `obj:method()`).
    MethodCallColon,
    /// `:` used as Ruby symbol prefix (`:name`, `:foo`).
    SymbolColon,
    /// `-` that acts as flag prefix (like `-q`, `-f`). Does NOT suppress space
    /// before (so `declare -q` keeps the space). Only suppresses space after via
    /// `PrevTokenKind::PrefixOp`.
    DashFlag,
    /// `-` span-adjacent to both neighbors where prev is ident/literal
    /// (hyphenated word like `from-oci-layout`).
    DashSep,
    /// `/` span-adjacent to both neighbors (path separator like `linux/amd64`).
    SlashSep,
    /// `.` used as standalone argument in shell (e.g. `find .`), not member access.
    DotArg,
    /// Punctuation token ending a spaced binary or vararg operator (`..`, `...`,
    /// Lua binary `~`): permits space before (including for `.`) and forces a
    /// following space (`PrevTokenKind::Literal`) even when `Spacing::Joint` with
    /// adjacent punctuation or `$` interpolations.
    SpacedBinaryPunct,
    /// Opening `|` of a Rust closure parameter list (`|a, b|`) — suppress space after.
    ClosurePipeOpen,
    /// Closing `|` of a Rust closure parameter list (`|a, b|`) — suppress space before.
    ClosurePipeClose,
    /// Suppress space before this punctuation token without changing space after it
    /// (e.g., `<` of Go send-only channel direction `chan<- int`).
    TightBefore,
}

#[rustfmt::skip]
pub(super) const CONTROL_FLOW_KEYWORDS: &[&str] = &[
    "if", "else", "for", "while", "do", "switch", "catch",
    "synchronized", "when", "guard", "unless", "until",
    "elif", "elsif", "match", "case", "try", "with",
    "return", "throw", "yield", "await", "typeof", "instanceof",
    "in", "as", "is",
];

#[rustfmt::skip]
pub(super) const DECLARATION_KEYWORDS: &[&str] = &[
    "const", "let", "var", "val", "type", "fun", "def",
    "pub", "public", "private", "protected", "internal", "static", "final",
    "abstract", "async", "export", "import", "mut", "ref", "override",
    "virtual", "sealed", "lazy", "unsafe", "inline",
    "suspend", "defer", "go",
    "declare", "typeset", "local", "read", "readonly", "unset",
];

/// Pre-scan a token slice to classify each token for spacing decisions.
///
/// Skips `$`-prefixed interpolation markers (their contents are Rust
/// expressions, not target-language tokens).
pub(super) fn annotate_tokens(tokens: &[TokenTree], lang: MacroLang) -> Vec<TokenAnnotation> {
    let mut annotations = vec![TokenAnnotation::Normal; tokens.len()];
    let mut generic_stack: Vec<usize> = Vec::new();
    let mut ternary_depth = 0usize;
    let mut i = 0;

    while i < tokens.len() {
        let tt = &tokens[i];

        // Skip $ interpolation markers — mirrors the main pass logic.
        if let TokenTree::Punct(p) = tt
            && p.as_char() == '$'
        {
            i += 1;
            if i >= tokens.len() {
                break;
            }
            let next = &tokens[i];
            // $$ or $> or $< or $+ — skip one more token
            if let TokenTree::Punct(p2) = next
                && matches!(p2.as_char(), '$' | '>' | '<' | '+')
            {
                i += 1;
                continue;
            }
            // $W — skip one ident
            if is_ident(next, "W") {
                i += 1;
                continue;
            }
            // $join(expr) or $T(expr) etc — skip ident + group
            if let TokenTree::Ident(id) = next {
                let is_type_interp = *id == "T";
                let is_name_interp = *id == "N";
                i += 1;
                let mut interp_end = None;
                if i < tokens.len() && matches!(&tokens[i], TokenTree::Group(_)) {
                    interp_end = Some(tokens[i].span().end());
                    i += 1;
                }
                // `$T(...)` always produces a type and span-adjacent `$N(...)<`
                // opens a generic parameter/argument list (matching lowercase `ident<`),
                // excluding `<<` and `<=` and only for angle-generic languages.
                if (is_type_interp || is_name_interp)
                    && lang.has_angle_generics()
                    && i < tokens.len()
                    && let TokenTree::Punct(p) = &tokens[i]
                    && p.as_char() == '<'
                {
                    let is_adjacent = interp_end.is_some_and(|end| {
                        let lt_start = p.span().start();
                        end.line == lt_start.line && end.column == lt_start.column
                    });
                    let is_shift_or_le = p.spacing() == Spacing::Joint
                        && matches!(
                            tokens.get(i + 1),
                            Some(TokenTree::Punct(np)) if matches!(np.as_char(), '<' | '=')
                        );
                    if (is_type_interp || is_adjacent) && !is_shift_or_le {
                        annotations[i] = TokenAnnotation::GenericOpen;
                        generic_stack.push(i);
                        i += 1;
                    }
                }
                continue;
            }
            continue;
        }

        match tt {
            TokenTree::Punct(p) => {
                let ch = p.as_char();
                match ch {
                    ':' => {
                        let prev_is_joint_q = i > 0
                            && matches!(
                                &tokens[i - 1],
                                TokenTree::Punct(pp)
                                    if pp.as_char() == '?' && pp.spacing() == Spacing::Joint
                            );
                        let is_double_colon_start = p.spacing() == Spacing::Joint
                            && matches!(
                                tokens.get(i + 1),
                                Some(TokenTree::Punct(next_p)) if next_p.as_char() == ':'
                            );
                        let is_walrus = p.spacing() == Spacing::Joint
                            && matches!(
                                tokens.get(i + 1),
                                Some(TokenTree::Punct(next_p)) if next_p.as_char() == '='
                            );
                        let prev_is_double_colon_op =
                            i > 0 && annotations[i - 1] == TokenAnnotation::DoubleColonOp;

                        // PathSepComplete: first `:` is Joint, next is `:`, and
                        // the `::` is span-adjacent to the preceding token
                        // (no whitespace before `::` → path separator like `std::fmt`).
                        // When user writes `fmap :: Type` with space, it's an operator.
                        // In OCaml, `::` is always the list cons operator (`x :: xs`).
                        if is_double_colon_start {
                            let is_path_sep = lang != MacroLang::OCaml && i > 0 && {
                                let prev_end = tokens[i - 1].span().end();
                                let colon_start = p.span().start();
                                prev_end.line == colon_start.line
                                    && prev_end.column == colon_start.column
                            };
                            if is_path_sep {
                                annotations[i + 1] = TokenAnnotation::PathSepComplete;
                            } else {
                                annotations[i] = TokenAnnotation::DoubleColonOp;
                            }
                        }
                        // MethodCallColon: single `:` span-adjacent to both neighbors
                        // (Lua `obj:method()`, shell `myapp:latest`, `PATH=${DIR}:$PATH`,
                        // OCaml `~lbl:val`, `~lbl:$N(v)`, `lbl:'a`, global `::std`).
                        // Preserve existing annotations (`PathSepComplete`) and do not
                        // hijack Elvis `?:`, coercion `:>`, walrus `:=`, or compact
                        // ternary colons (`a?b?1:2:3`).
                        else if annotations[i] == TokenAnnotation::Normal
                            && !prev_is_joint_q
                            && !(lang == MacroLang::OCaml && prev_is_double_colon_op)
                            && (ternary_depth == 0 || prev_is_double_colon_op)
                            && i > 0
                            && i + 1 < tokens.len()
                            && (p.spacing() == Spacing::Alone
                                || ((lang.is_shell() || lang == MacroLang::OCaml)
                                    && p.spacing() == Spacing::Joint
                                    && matches!(
                                        &tokens[i + 1],
                                        TokenTree::Punct(np) if np.as_char() == '$'
                                    )
                                    && !matches!(
                                        tokens.get(i + 2),
                                        Some(TokenTree::Punct(after)) if after.as_char() == '+'
                                    ))
                                || (lang == MacroLang::OCaml
                                    && p.spacing() == Spacing::Joint
                                    && matches!(
                                        &tokens[i + 1],
                                        TokenTree::Punct(np) if np.as_char() == '\''
                                    )))
                        {
                            let prev_end = tokens[i - 1].span().end();
                            let colon_start = p.span().start();
                            let colon_end = p.span().end();
                            let next_start = tokens[i + 1].span().start();
                            if prev_end.line == colon_start.line
                                && prev_end.column == colon_start.column
                                && colon_end.line == next_start.line
                                && colon_end.column == next_start.column
                            {
                                annotations[i] = TokenAnnotation::MethodCallColon;
                            }
                        }

                        // Ruby symbol prefix: `:foo` or `:$N(sym)` — space before, no space after.
                        if lang == MacroLang::Ruby
                            && annotations[i] == TokenAnnotation::Normal
                            && !prev_is_joint_q
                            && i + 1 < tokens.len()
                        {
                            let colon_start = p.span().start();
                            let colon_end = p.span().end();
                            let next_start = tokens[i + 1].span().start();
                            let prev_adjacent = i > 0 && {
                                let prev_end = tokens[i - 1].span().end();
                                prev_end.line == colon_start.line
                                    && prev_end.column == colon_start.column
                            };
                            let next_adjacent = colon_end.line == next_start.line
                                && colon_end.column == next_start.column;
                            let next_is_symbol_name = (p.spacing() == Spacing::Alone
                                && matches!(&tokens[i + 1], TokenTree::Ident(_)))
                                || (p.spacing() == Spacing::Joint
                                    && matches!(
                                        &tokens[i + 1],
                                        TokenTree::Punct(np) if np.as_char() == '$'
                                    )
                                    && matches!(
                                        tokens.get(i + 2),
                                        Some(TokenTree::Ident(id))
                                            if matches!(
                                                id.to_string().as_str(),
                                                "T" | "N"
                                                    | "S"
                                                    | "V"
                                                    | "L"
                                                    | "C"
                                                    | "join"
                                                    | "T_join"
                                                    | "for"
                                                    | "if"
                                            )
                                    ));
                            if !prev_adjacent && next_adjacent && next_is_symbol_name {
                                annotations[i] = TokenAnnotation::SymbolColon;
                            }
                        }

                        if ternary_depth > 0
                            && annotations[i] == TokenAnnotation::Normal
                            && !prev_is_joint_q
                            && !is_double_colon_start
                            && !is_walrus
                            && !prev_is_double_colon_op
                        {
                            ternary_depth -= 1;
                        }
                    }
                    '!' if i > 0 => {
                        let prev_end = tokens[i - 1].span().end();
                        let bang_start = p.span().start();
                        let is_adjacent = prev_end.line == bang_start.line
                            && prev_end.column == bang_start.column;
                        // Kotlin postfix not-null assertion `!!` (`name!!.length`,
                        // `x!! + 1`, `x!! as Int`, `foo()!!.bar`). Both `!` tokens
                        // stay tight to the receiver while leaving following binary
                        // operators and keywords spaced.
                        if lang == MacroLang::Kotlin
                            && is_adjacent
                            && p.spacing() == Spacing::Joint
                            && let Some(TokenTree::Punct(next_p)) = tokens.get(i + 1)
                            && next_p.as_char() == '!'
                        {
                            let followed_by_compound = next_p.spacing() == Spacing::Joint
                                && matches!(
                                    tokens.get(i + 2),
                                    Some(TokenTree::Punct(after_p))
                                        if matches!(after_p.as_char(), '=' | '!' | '~')
                                );
                            let after_is_adjacent_operand =
                                tokens.get(i + 2).is_some_and(|after| {
                                    matches!(after, TokenTree::Ident(_) | TokenTree::Literal(_))
                                        && {
                                            let second_end = next_p.span().end();
                                            let after_start = after.span().start();
                                            second_end.line == after_start.line
                                                && second_end.column == after_start.column
                                        }
                                });
                            let prev_allows_not_null = match &tokens[i - 1] {
                                TokenTree::Ident(_) => !after_is_adjacent_operand,
                                TokenTree::Group(g) => {
                                    matches!(
                                        g.delimiter(),
                                        Delimiter::Parenthesis | Delimiter::Bracket
                                    ) && !after_is_adjacent_operand
                                }
                                TokenTree::Punct(_) => {
                                    annotations[i - 1] == TokenAnnotation::GenericClose
                                        && !after_is_adjacent_operand
                                }
                                TokenTree::Literal(_) => false,
                            };
                            if !followed_by_compound && prev_allows_not_null {
                                annotations[i] = TokenAnnotation::MacroBang;
                                annotations[i + 1] = TokenAnnotation::MacroBang;
                                i += 2;
                                continue;
                            }
                        }
                        let is_compound_op = p.spacing() == Spacing::Joint
                            && matches!(
                                tokens.get(i + 1),
                                Some(TokenTree::Punct(np))
                                    if matches!(np.as_char(), '=' | '!' | '~')
                            );
                        let next_is_adjacent_operand = tokens.get(i + 1).is_some_and(|next| {
                            matches!(next, TokenTree::Ident(_) | TokenTree::Literal(_)) && {
                                let bang_end = p.span().end();
                                let next_start = next.span().start();
                                bang_end.line == next_start.line
                                    && bang_end.column == next_start.column
                            }
                        });
                        let prev_allows_bang = match &tokens[i - 1] {
                            TokenTree::Ident(_) => true,
                            TokenTree::Group(g) => {
                                matches!(g.delimiter(), Delimiter::Parenthesis | Delimiter::Bracket)
                                    && !next_is_adjacent_operand
                            }
                            TokenTree::Punct(_) => {
                                annotations[i - 1] == TokenAnnotation::GenericClose
                                    && !next_is_adjacent_operand
                            }
                            TokenTree::Literal(_) => false,
                        };
                        if is_adjacent && !is_compound_op && prev_allows_bang {
                            annotations[i] = TokenAnnotation::MacroBang;
                        }
                    }
                    '+' | '-'
                        if p.spacing() == Spacing::Joint
                            && i + 1 < tokens.len()
                            && matches!(&tokens[i + 1], TokenTree::Punct(np) if np.as_char() == ch) =>
                    {
                        // ++ or -- : check if postfix (span-adjacent to preceding ident,
                        // literal, or paren/bracket group close).
                        let is_postfix = i > 0 && {
                            let prev_end = tokens[i - 1].span().end();
                            let op_start = p.span().start();
                            prev_end.line == op_start.line
                                && prev_end.column == op_start.column
                                && match &tokens[i - 1] {
                                    TokenTree::Ident(id) => {
                                        let s = id.to_string();
                                        !CONTROL_FLOW_KEYWORDS.contains(&s.as_str())
                                    }
                                    TokenTree::Literal(_) => true,
                                    TokenTree::Group(g) => matches!(
                                        g.delimiter(),
                                        Delimiter::Parenthesis | Delimiter::Bracket
                                    ),
                                    TokenTree::Punct(_) => false,
                                }
                        };
                        if is_postfix {
                            // Look-ahead: if the token after `++`/`--` is an operand
                            // (ident, literal, group, or binary-op `$` interpolation in
                            // Haskell/Scala/shell/non-adjacent Unaware), this is a binary
                            // operator or shell flag rather than postfix inc/dec.
                            let after_second = i + 2;
                            let followed_by_operand = if after_second < tokens.len() {
                                match &tokens[after_second] {
                                    TokenTree::Ident(_)
                                    | TokenTree::Literal(_)
                                    | TokenTree::Group(_) => true,
                                    TokenTree::Punct(p2) if p2.as_char() == '$' => {
                                        let is_non_operand_directive =
                                            matches!(
                                                tokens.get(after_second + 1),
                                                Some(TokenTree::Punct(after_dollar))
                                                    if after_dollar.as_char() == '+'
                                            ) || tokens.get(after_second + 1).is_some_and(|t| {
                                                is_ident(t, "W") || is_ident(t, "comment")
                                            });
                                        if is_non_operand_directive {
                                            false
                                        } else if matches!(
                                            lang,
                                            MacroLang::Haskell | MacroLang::Scala
                                        ) || lang.is_shell()
                                        {
                                            true
                                        } else if lang == MacroLang::Unaware {
                                            let second_end = tokens[i + 1].span().end();
                                            let dollar_start = p2.span().start();
                                            !(second_end.line == dollar_start.line
                                                && second_end.column == dollar_start.column)
                                        } else {
                                            false
                                        }
                                    }
                                    TokenTree::Punct(_) => false,
                                }
                            } else {
                                false
                            };
                            if !followed_by_operand {
                                annotations[i] = TokenAnnotation::PostfixIncDec;
                            }
                        }
                    }
                    '&' | '*' | '-' => {
                        // ArrowOp: `-` that forms `->` and is span-adjacent to
                        // preceding token (member access like `cfg->host`).
                        // In Java, Ruby, Swift, Kotlin, Scala, and OCaml, `->` is always
                        // a spaced arrow (lambda, match/switch/when, or function type).
                        if ch == '-'
                            && !matches!(
                                lang,
                                MacroLang::Java
                                    | MacroLang::Ruby
                                    | MacroLang::Swift
                                    | MacroLang::Kotlin
                                    | MacroLang::Scala
                                    | MacroLang::OCaml
                            )
                            && p.spacing() == Spacing::Joint
                            && i + 1 < tokens.len()
                            && matches!(&tokens[i + 1], TokenTree::Punct(np) if np.as_char() == '>')
                            && i > 0
                        {
                            let prev_end = tokens[i - 1].span().end();
                            let cur_start = p.span().start();
                            if prev_end.line == cur_start.line
                                && prev_end.column == cur_start.column
                            {
                                annotations[i] = TokenAnnotation::ArrowOp;
                                annotations[i + 1] = TokenAnnotation::ArrowOp;
                                i += 2;
                                continue;
                            }
                        }

                        // `<-` compound operator: when `-` follows Joint `<` that
                        // isn't GenericOpen, the pair forms a binary operator (Haskell
                        // bind, Go channel). Don't mark as PrefixOp.
                        if ch == '-'
                            && i > 0
                            && let TokenTree::Punct(prev_p) = &tokens[i - 1]
                            && prev_p.as_char() == '<'
                            && prev_p.spacing() == Spacing::Joint
                            && annotations[i - 1] != TokenAnnotation::GenericOpen
                        {
                            // Go: `<-ch` is prefix receive — suppress space after
                            // if span-adjacent to next token. `ch <- 42` (send) has
                            // whitespace after `-`, and `chan<- int` (where `<` is
                            // span-adjacent to `chan`) is a send-only channel type,
                            // so both keep the space after `<-`, whereas
                            // `<-chan <-chan int` has whitespace before the second
                            // `<-` and still marks it as prefix receive.
                            let preceded_by_adjacent_chan = i >= 2
                                && is_ident(&tokens[i - 2], "chan")
                                && super::util::is_spans_adjacent(&tokens[i - 2], &tokens[i - 1]);
                            if lang == MacroLang::Go
                                && !preceded_by_adjacent_chan
                                && i + 1 < tokens.len()
                            {
                                let dash_end = p.span().end();
                                let next_start = tokens[i + 1].span().start();
                                if dash_end.line == next_start.line
                                    && dash_end.column == next_start.column
                                {
                                    annotations[i] = TokenAnnotation::PrefixOp;
                                }
                            }
                            i += 1;
                            continue;
                        }

                        // DashSep: `-` span-adjacent to both neighbors (hyphenated word like
                        // `from-oci-layout`, or shell `${name}-suffix` / `$N(pkg)-suffix`).
                        // Requires prev to be Ident/Literal (or shell `${...}`/`$(...)`/
                        // value-producing `$Ident(...)`) to avoid false positives
                        // (e.g. `-- file` where prev `-` is Punct, or plain `(a+b)-c`).
                        let dash_next_is_shell_interp = lang.is_shell()
                            && p.spacing() == Spacing::Joint
                            && matches!(
                                tokens.get(i + 1),
                                Some(TokenTree::Punct(np)) if np.as_char() == '$'
                            )
                            && !matches!(
                                tokens.get(i + 2),
                                Some(TokenTree::Punct(after)) if after.as_char() == '+'
                            );
                        let dash_prev_ok = i > 0
                            && match &tokens[i - 1] {
                                TokenTree::Ident(_) | TokenTree::Literal(_) => true,
                                TokenTree::Group(g) if lang.is_shell() => {
                                    g.delimiter() == Delimiter::Brace
                                        || (g.delimiter() == Delimiter::Parenthesis
                                            && ((i >= 2
                                                && matches!(
                                                    &tokens[i - 2],
                                                    TokenTree::Punct(pp) if pp.as_char() == '$'
                                                ))
                                                || prev_is_value_interp(tokens, i)))
                                }
                                _ => false,
                            };
                        if ch == '-'
                            && dash_prev_ok
                            && i + 1 < tokens.len()
                            && ((p.spacing() == Spacing::Alone
                                && matches!(
                                    &tokens[i + 1],
                                    TokenTree::Ident(_) | TokenTree::Literal(_)
                                ))
                                || dash_next_is_shell_interp)
                        {
                            let prev_end = tokens[i - 1].span().end();
                            let dash_start = p.span().start();
                            let dash_end = p.span().end();
                            let next_start = tokens[i + 1].span().start();
                            if prev_end.line == dash_start.line
                                && prev_end.column == dash_start.column
                                && dash_end.line == next_start.line
                                && dash_end.column == next_start.column
                            {
                                annotations[i] = TokenAnnotation::DashSep;
                                i += 1;
                                continue;
                            }
                        }

                        let is_compound_assign = p.spacing() == Spacing::Joint
                            && matches!(
                                tokens.get(i + 1),
                                Some(TokenTree::Punct(np)) if np.as_char() == '='
                            );

                        // PostfixStar: `*` span-adjacent to preceding ident, generic close,
                        // or `$T(...)` type interpolation (pointer type like `Config*`,
                        // `std::vector<int>*`, `$T(ty)*`), excluding compound `*=`.
                        // Only for languages with postfix pointer syntax (C, C++, C#).
                        if ch == '*'
                            && lang.has_postfix_star()
                            && !is_compound_assign
                            && i > 0
                            && (matches!(&tokens[i - 1], TokenTree::Ident(_))
                                || annotations[i - 1] == TokenAnnotation::GenericClose
                                || prev_is_type_interp(tokens, i))
                        {
                            let prev_end = tokens[i - 1].span().end();
                            let star_start = p.span().start();
                            if prev_end.line == star_start.line
                                && prev_end.column == star_start.column
                            {
                                annotations[i] = TokenAnnotation::PostfixStar;
                                i += 1;
                                continue;
                            }
                        }

                        // Go pointer types use prefix `*T`. Treat `*` as prefix
                        // when it is span-adjacent to the following type token,
                        // while preserving binary multiplication (`a*b`, `a * b`,
                        // `(a+b)*c`, `arr[0]*b`).
                        if ch == '*'
                            && lang == MacroLang::Go
                            && i + 1 < tokens.len()
                            && matches!(&tokens[i + 1], TokenTree::Ident(_) | TokenTree::Group(_))
                        {
                            let has_adjacent_expr_left = i > 0 && {
                                let prev_end = tokens[i - 1].span().end();
                                let star_start = p.span().start();
                                prev_end.line == star_start.line
                                    && prev_end.column == star_start.column
                                    && match &tokens[i - 1] {
                                        TokenTree::Ident(id) => {
                                            let s = id.to_string();
                                            !CONTROL_FLOW_KEYWORDS.contains(&s.as_str())
                                                && !DECLARATION_KEYWORDS.contains(&s.as_str())
                                        }
                                        TokenTree::Literal(_) => true,
                                        TokenTree::Group(g) => match g.delimiter() {
                                            Delimiter::Parenthesis => true,
                                            Delimiter::Bracket => {
                                                !is_go_type_bracket(tokens, &annotations, i - 1, g)
                                            }
                                            _ => false,
                                        },
                                        _ => false,
                                    }
                            };
                            let star_end = p.span().end();
                            let next_start = tokens[i + 1].span().start();
                            if star_end.line == next_start.line
                                && star_end.column == next_start.column
                                && !has_adjacent_expr_left
                            {
                                annotations[i] = TokenAnnotation::PrefixOp;
                                i += 1;
                                continue;
                            }
                        }

                        // PostfixAmpersand: `&` span-adjacent to preceding ident/keyword,
                        // generic close, or `$T(...)` type interpolation (reference type like
                        // `auto&`, `int&`, `std::vector<int>&`, `$T(ty)&`), excluding `&=`.
                        // C++ only.
                        if ch == '&'
                            && lang.has_postfix_ampersand()
                            && !is_compound_assign
                            && i > 0
                            && (matches!(&tokens[i - 1], TokenTree::Ident(_))
                                || annotations[i - 1] == TokenAnnotation::GenericClose
                                || prev_is_type_interp(tokens, i))
                        {
                            let prev_end = tokens[i - 1].span().end();
                            let amp_start = p.span().start();
                            if prev_end.line == amp_start.line
                                && prev_end.column == amp_start.column
                            {
                                annotations[i] = TokenAnnotation::PostfixAmpersand;
                                i += 1;
                                continue;
                            }
                        }

                        // Second `-` of a postfix `--` (e.g. `a-- > 0`, `a-- - 1`):
                        // keep Normal so space before the following token is preserved.
                        if ch == '-'
                            && i > 0
                            && annotations[i - 1] == TokenAnnotation::PostfixIncDec
                        {
                            i += 1;
                            continue;
                        }

                        // Compound-operator second char (&&, **):
                        // When preceded by same-char Joint punct and current
                        // is Alone, normalize for infix/separator/postfix.
                        // Note: `--` is NOT included — the shell downgrade
                        // below already handles the separator case, and prefix
                        // `--x` in C-like languages needs PrefixOp preserved.
                        if matches!(ch, '&' | '*')
                            && i > 0
                            && let TokenTree::Punct(prev_p) = &tokens[i - 1]
                            && prev_p.as_char() == ch
                            && prev_p.spacing() == Spacing::Joint
                            && annotations[i - 1] != TokenAnnotation::PrefixOp
                            && p.spacing() != Spacing::Joint
                        {
                            i += 1;
                            continue;
                        }

                        // PrefixOp: NOT preceded by non-keyword ident, literal, `)`, or `]`
                        // After keywords like `return`, `-` is prefix (unary minus)
                        let is_prefix = if i == 0 {
                            true
                        } else {
                            let prev = &tokens[i - 1];
                            match prev {
                                TokenTree::Ident(id) => {
                                    // After keyword → prefix; after variable → binary
                                    let s = id.to_string();
                                    CONTROL_FLOW_KEYWORDS.contains(&s.as_str())
                                        || DECLARATION_KEYWORDS.contains(&s.as_str())
                                }
                                TokenTree::Literal(_) => false,
                                TokenTree::Group(g) => !matches!(
                                    g.delimiter(),
                                    Delimiter::Parenthesis | Delimiter::Bracket
                                ),
                                TokenTree::Punct(pp) => {
                                    let prev_ends_postfix = (i >= 2
                                        && annotations[i - 2] == TokenAnnotation::PostfixIncDec)
                                        || annotations[i - 1] == TokenAnnotation::GenericClose
                                        || (annotations[i - 1] == TokenAnnotation::PostfixQuestion
                                            && !(lang == MacroLang::Swift
                                                && i >= 2
                                                && is_ident(&tokens[i - 2], "try")))
                                        || (annotations[i - 1] == TokenAnnotation::MacroBang
                                            && !(i >= 2 && is_ident(&tokens[i - 2], "try")));
                                    !matches!(pp.as_char(), ')' | ']') && !prev_ends_postfix
                                }
                            }
                        };
                        if is_prefix {
                            annotations[i] = TokenAnnotation::PrefixOp;
                        }

                        // Shell/Haskell/Scala: `-- <next>` (separator or binary operator).
                        // The second `-` of `--` gets PrefixOp above (prev is Punct '-').
                        // If NOT span-adjacent to the next token, downgrade to Normal so
                        // the space is preserved (separator or binary op, not flag/prefix).
                        if (lang.is_shell()
                            || matches!(lang, MacroLang::Haskell | MacroLang::Scala))
                            && ch == '-'
                            && annotations[i] == TokenAnnotation::PrefixOp
                            && i > 0
                            && matches!(&tokens[i - 1], TokenTree::Punct(pp) if pp.as_char() == '-')
                            && i + 1 < tokens.len()
                        {
                            let dash_end = p.span().end();
                            let next_start = tokens[i + 1].span().start();
                            if !(dash_end.line == next_start.line
                                && dash_end.column == next_start.column)
                            {
                                annotations[i] = TokenAnnotation::Normal;
                            }
                        }

                        // DashFlag: standalone `-` span-adjacent to following ident/literal.
                        // Overrides PrefixOp or Normal with DashFlag to suppress space after.
                        // Guards: must not be preceded by another `-` (avoids `-- file`
                        // false positive where proc_macro2 spans are unreliable) or a
                        // span-adjacent paren/bracket group (`(a+b)-c`, `arr[0]-1`).
                        let prev_is_adjacent_expr_group = i > 0
                            && matches!(
                                &tokens[i - 1],
                                TokenTree::Group(g)
                                    if matches!(
                                        g.delimiter(),
                                        Delimiter::Parenthesis | Delimiter::Bracket
                                    )
                            )
                            && {
                                let prev_end = tokens[i - 1].span().end();
                                let dash_start = p.span().start();
                                prev_end.line == dash_start.line
                                    && prev_end.column == dash_start.column
                            };
                        if ch == '-'
                            && p.spacing() == Spacing::Alone
                            && i + 1 < tokens.len()
                            && matches!(&tokens[i + 1], TokenTree::Ident(_) | TokenTree::Literal(_))
                            && !prev_is_adjacent_expr_group
                            && !(i > 0
                                && matches!(
                                    &tokens[i - 1],
                                    TokenTree::Punct(pp) if pp.as_char() == '-'
                                ))
                        {
                            let dash_end = p.span().end();
                            let next_start = tokens[i + 1].span().start();
                            if dash_end.line == next_start.line
                                && dash_end.column == next_start.column
                            {
                                annotations[i] = TokenAnnotation::DashFlag;
                                i += 1;
                                continue;
                            }
                        }
                    }
                    '/' if i + 1 < tokens.len()
                        && (p.spacing() == Spacing::Alone
                            || (lang.is_shell()
                                && p.spacing() == Spacing::Joint
                                && matches!(
                                    &tokens[i + 1],
                                    TokenTree::Punct(np)
                                        if matches!(np.as_char(), '.' | '?' | '-')
                                            || (np.as_char() == '$'
                                                && !matches!(
                                                    tokens.get(i + 2),
                                                    Some(TokenTree::Punct(after))
                                                        if after.as_char() == '+'
                                                ))
                                ))) =>
                    {
                        let slash_end = p.span().end();
                        let next_start = tokens[i + 1].span().start();
                        let next_adj = slash_end.line == next_start.line
                            && slash_end.column == next_start.column;

                        if i > 0 {
                            let prev_allows_slash = lang.is_shell()
                                || matches!(
                                    &tokens[i - 1],
                                    TokenTree::Ident(_) | TokenTree::Literal(_)
                                );
                            // SlashSep: `/` span-adjacent to both neighbors (path like
                            // `linux/amd64`, or shell `${dir}/$L("a")`, `${dir}/?.txt`).
                            let prev_end = tokens[i - 1].span().end();
                            let slash_start = p.span().start();
                            if prev_allows_slash
                                && prev_end.line == slash_start.line
                                && prev_end.column == slash_start.column
                                && next_adj
                            {
                                annotations[i] = TokenAnnotation::SlashSep;
                            }
                        }
                        // Shell: leading `/` (start of slice or after whitespace) —
                        // suppress space after `/` without fusing onto the preceding
                        // command (`ls /usr/local/bin`, `cat /etc/hosts`), while
                        // prev-adjacent paths (`#!/usr/bin/env`, `>/dev/null`, `a/b/c`,
                        // `./lib.sh`) keep `SlashSep` above.
                        if lang.is_shell()
                            && p.spacing() == Spacing::Alone
                            && annotations[i] != TokenAnnotation::SlashSep
                            && next_adj
                        {
                            annotations[i] = TokenAnnotation::PrefixOp;
                        }
                    }
                    '.' if lang.is_shell() => {
                        // Shell: `.` not span-adjacent to prev is a standalone argument
                        // (e.g. `find .`, `cd ..`), not member access. Handles both
                        // Alone (single `.`) and Joint (first `.` of `..`).
                        // Guard: if the dot IS span-adjacent to the next non-dot token,
                        // it's a dotfile prefix (`.gitignore`) — keep as Normal.
                        let not_adj_to_prev = if i > 0 {
                            let prev_end = tokens[i - 1].span().end();
                            let dot_start = p.span().start();
                            !(prev_end.line == dot_start.line
                                && prev_end.column == dot_start.column)
                        } else {
                            true
                        };

                        if not_adj_to_prev {
                            // Check if this dot (or `..` sequence) is adjacent to
                            // the following non-dot token — if so, it's a dotfile.
                            let seq_end = if p.spacing() == Spacing::Joint
                                && i + 1 < tokens.len()
                                && matches!(&tokens[i + 1], TokenTree::Punct(p2) if p2.as_char() == '.')
                            {
                                i + 2 // `..` — check token after second dot
                            } else {
                                i + 1 // single `.` — check next token
                            };

                            let adj_to_next = if seq_end < tokens.len() {
                                let dot_seq_end = tokens[seq_end - 1].span().end();
                                let next_start = tokens[seq_end].span().start();
                                dot_seq_end.line == next_start.line
                                    && dot_seq_end.column == next_start.column
                            } else {
                                false
                            };

                            if !adj_to_next {
                                annotations[i] = TokenAnnotation::DotArg;
                                // If Joint (first of `..`), also mark the second dot
                                if seq_end == i + 2 {
                                    annotations[i + 1] = TokenAnnotation::DotArg;
                                }
                            }
                        }
                    }
                    '?' => {
                        // SafeCallQ: Joint `?` followed by `.`
                        if p.spacing() == Spacing::Joint
                            && i + 1 < tokens.len()
                            && let TokenTree::Punct(next_p) = &tokens[i + 1]
                            && next_p.as_char() == '.'
                        {
                            annotations[i] = TokenAnnotation::SafeCallQ;
                        }
                        // Dart null-aware index `a?[0]` (even inside ternary
                        // `cond ? a?[0] : b`) and Ruby predicate method suffixes
                        // (`x.empty?`, `items.include?(x)`, `defined?(x)`,
                        // excluding compact ternaries `a?b:c`) attach tightly
                        // as `PostfixQuestion` before ternary classification.
                        else if (lang == MacroLang::Dart
                            && i > 0
                            && i + 1 < tokens.len()
                            && matches!(
                                &tokens[i + 1],
                                TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket
                            )
                            && super::util::is_spans_adjacent(&tokens[i - 1], &tokens[i])
                            && super::util::is_spans_adjacent(&tokens[i], &tokens[i + 1]))
                            || (lang == MacroLang::Ruby
                                && super::ruby_groups::is_ruby_predicate_question(tokens, i))
                        {
                            annotations[i] = TokenAnnotation::PostfixQuestion;
                        }
                        // PostfixQuestion: `?` span-adjacent to preceding ident, group-close,
                        // or generic close (e.g. `Int?`, `String?`, `(Int)?`, `List<Int>?`,
                        // or Rust `foo()?`, `self.0?`, `{ expr }?`, `a??`).
                        // Only for languages with postfix nullable or try `?` syntax
                        // (C#, TS, Swift, Kotlin, Dart, Rust).
                        else if lang.has_postfix_question() && i > 0 {
                            let is_nullish_coalesce = lang != MacroLang::Rust
                                && p.spacing() == Spacing::Joint
                                && i + 1 < tokens.len()
                                && matches!(
                                    &tokens[i + 1],
                                    TokenTree::Punct(np) if np.as_char() == '?'
                                );
                            let prev_end = tokens[i - 1].span().end();
                            let q_start = p.span().start();
                            let is_adjacent =
                                prev_end.line == q_start.line && prev_end.column == q_start.column;
                            if !is_nullish_coalesce && is_adjacent {
                                let is_postfix_target = match &tokens[i - 1] {
                                    TokenTree::Ident(_) => true,
                                    TokenTree::Literal(_) => lang == MacroLang::Rust,
                                    TokenTree::Group(g) => {
                                        matches!(
                                            g.delimiter(),
                                            Delimiter::Parenthesis | Delimiter::Bracket
                                        ) || (lang == MacroLang::Rust
                                            && g.delimiter() == Delimiter::Brace)
                                    }
                                    TokenTree::Punct(_) => {
                                        annotations[i - 1] == TokenAnnotation::GenericClose
                                            || (lang == MacroLang::Rust
                                                && annotations[i - 1]
                                                    == TokenAnnotation::PostfixQuestion)
                                    }
                                };
                                if is_postfix_target {
                                    let is_swift_try_or_as_q = lang == MacroLang::Swift
                                        && matches!(
                                            &tokens[i - 1],
                                            TokenTree::Ident(id) if *id == "try" || *id == "as"
                                        );
                                    let is_dart_type_test_q = lang == MacroLang::Dart
                                        && super::dart_groups::is_dart_type_test_nullable_q(
                                            tokens,
                                            &annotations,
                                            i,
                                        );
                                    let is_ternary = lang != MacroLang::Rust
                                        && !is_swift_try_or_as_q
                                        && !is_dart_type_test_q
                                        && has_ternary_colon(tokens, i, !generic_stack.is_empty());
                                    if !is_ternary {
                                        annotations[i] = TokenAnnotation::PostfixQuestion;
                                    }
                                }
                            }
                        }
                        // NullablePrefix: `?` span-adjacent to a following ident
                        // (or, in OCaml, `?(x = 1)` parenthesized optional default
                        // or `?$N(label)` interpolation) — suppress space after `?`.
                        // Only valid in languages that use `?` as nullable/optional prefix.
                        let next_allows_nullable_prefix = matches!(
                            tokens.get(i + 1),
                            Some(TokenTree::Ident(_))
                        ) || (lang == MacroLang::OCaml
                            && (matches!(
                                tokens.get(i + 1),
                                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
                            ) || (matches!(
                                tokens.get(i + 1),
                                Some(TokenTree::Punct(np)) if np.as_char() == '$'
                            ) && !matches!(
                                tokens.get(i + 2),
                                Some(TokenTree::Punct(after)) if after.as_char() == '+'
                            ))));
                        if lang.nullable_prefix_is_valid()
                            && annotations[i] == TokenAnnotation::Normal
                            && i + 1 < tokens.len()
                            && next_allows_nullable_prefix
                            && (lang != MacroLang::Php || !has_ternary_colon(tokens, i, false))
                        {
                            let q_end = p.span().end();
                            let next_start = tokens[i + 1].span().start();
                            if q_end.line == next_start.line && q_end.column == next_start.column {
                                annotations[i] = TokenAnnotation::NullablePrefix;
                            }
                        }
                        // Only track annotate-pass ternary depth outside shell/Lua so
                        // shell `?` globs (`ls foo? myapp:latest`) and Lua `obj:method()`
                        // still keep `MethodCallColon`, while `is_ternary_question` stays
                        // shared with `format.rs` for spaced ternary colons.
                        if !lang.is_shell()
                            && lang != MacroLang::Lua
                            && is_ternary_question(tokens, i, p, annotations[i], lang)
                        {
                            ternary_depth += 1;
                        }
                    }
                    '<' => {
                        // GenericOpen: preceded by uppercase Ident, PathSepComplete,
                        // or Joint `:` (turbofish).
                        // Joint `<` followed by another `<` is `<<` (shift), not generic.
                        let is_shift = p.spacing() == Spacing::Joint
                            && i + 1 < tokens.len()
                            && matches!(&tokens[i + 1], TokenTree::Punct(np) if np.as_char() == '<' || np.as_char() == '=');
                        let is_generic = if is_shift {
                            false
                        } else if lang == MacroLang::Dart
                            && super::dart_groups::is_dart_collection_type_args_open(tokens, i)
                        {
                            true
                        } else if i == 0 {
                            lang == MacroLang::Java
                        } else {
                            let prev = &tokens[i - 1];
                            match prev {
                                TokenTree::Ident(id) => {
                                    let s = id.to_string();
                                    // Uppercase ident (type name heuristic), OR
                                    // declaration keyword (e.g. `public <T>`), OR
                                    // Java method modifier (`default`/`synchronized`/`native`/`strictfp`), OR
                                    // any ident preceded by PathSepComplete
                                    // (e.g., `std::map<` — lowercase but qualified), OR
                                    // span-adjacent lowercase ident (`identity<T>`)
                                    s.starts_with(|c: char| c.is_uppercase())
                                        || DECLARATION_KEYWORDS.contains(&s.as_str())
                                        || (lang.is_cpp()
                                            && (s == "template"
                                                || (s == "include"
                                                    && i >= 2
                                                    && matches!(
                                                        &tokens[i - 2],
                                                        TokenTree::Punct(hash)
                                                            if hash.as_char() == '#'
                                                    ))))
                                        || (lang == MacroLang::Java
                                            && (super::java_groups::is_java_modifier_keyword(&s)
                                                || super::java_groups::is_java_annotation_end(
                                                    tokens,
                                                    i - 1,
                                                )))
                                        || (i >= 2
                                            && annotations[i - 2]
                                                == TokenAnnotation::PathSepComplete)
                                        || {
                                            let prev_end = id.span().end();
                                            let lt_start = p.span().start();
                                            prev_end.line == lt_start.line
                                                && prev_end.column == lt_start.column
                                        }
                                }
                                TokenTree::Group(g)
                                    if lang.is_cpp() && g.delimiter() == Delimiter::Bracket =>
                                {
                                    super::util::is_spans_adjacent(prev, tt)
                                }
                                TokenTree::Punct(pp) => {
                                    // After PathSepComplete or Joint `:` (turbofish),
                                    // Java explicit dot type witness (`Collections.<T>emptyList()`),
                                    // or Swift failable generic initializer (`init?<T>`, `init!<T>`).
                                    (pp.as_char() == ':'
                                        && annotations[i - 1] == TokenAnnotation::PathSepComplete)
                                        || (pp.as_char() == ':' && pp.spacing() == Spacing::Joint)
                                        || (lang == MacroLang::Java && pp.as_char() == '.')
                                        || (lang == MacroLang::Swift
                                            && matches!(pp.as_char(), '?' | '!')
                                            && i >= 2
                                            && is_ident(&tokens[i - 2], "init")
                                            && super::util::is_spans_adjacent(prev, tt))
                                }
                                TokenTree::Group(_) => {
                                    lang == MacroLang::Java
                                        && super::java_groups::is_java_annotation_end(tokens, i - 1)
                                }
                                _ => false,
                            }
                        };
                        if is_generic {
                            if lang == MacroLang::Ruby {
                                annotations[i] = TokenAnnotation::InheritanceAngle;
                            } else if lang.has_angle_generics() {
                                annotations[i] = TokenAnnotation::GenericOpen;
                                generic_stack.push(i);
                            }
                        }
                    }
                    '>' if !generic_stack.is_empty() => {
                        let is_arrow = i > 0
                            && matches!(
                                &tokens[i - 1],
                                TokenTree::Punct(pp)
                                    if pp.spacing() == Spacing::Joint
                                        && matches!(pp.as_char(), '-' | '=' | '|')
                            );
                        let prev_adjacent = i > 0 && {
                            let prev_end = tokens[i - 1].span().end();
                            let gt_start = p.span().start();
                            prev_end.line == gt_start.line && prev_end.column == gt_start.column
                        };
                        let is_shift_or_ge = (!prev_adjacent
                            && p.spacing() == Spacing::Joint
                            && i + 1 < tokens.len()
                            && matches!(
                                &tokens[i + 1],
                                TokenTree::Punct(np) if matches!(np.as_char(), '=' | '>')
                            ))
                            || (i > 0
                                && matches!(
                                    &tokens[i - 1],
                                    TokenTree::Punct(pp)
                                        if pp.as_char() == '>' && pp.spacing() == Spacing::Joint
                                )
                                && annotations[i - 1] != TokenAnnotation::GenericClose);
                        if !is_arrow && !is_shift_or_ge {
                            generic_stack.pop();
                            annotations[i] = TokenAnnotation::GenericClose;
                        }
                    }
                    ';' => {
                        // Reset generic stack and ternary depth at statement boundaries.
                        generic_stack.clear();
                        ternary_depth = 0;
                    }
                    '=' if lang.is_shell() && i > 0 => {
                        let prev_is_assignable = matches!(
                            &tokens[i - 1],
                            TokenTree::Ident(_) | TokenTree::Literal(_) | TokenTree::Group(_)
                        );
                        if prev_is_assignable {
                            let prev_end = tokens[i - 1].span().end();
                            let eq_start = p.span().start();
                            if prev_end.line == eq_start.line && prev_end.column == eq_start.column
                            {
                                // Don't mark as AssignAdjacent if this is part of
                                // ==, =>, <=, >= (Joint followed by = or >)
                                let is_compound = p.spacing() == Spacing::Joint
                                    && i + 1 < tokens.len()
                                    && matches!(&tokens[i + 1], TokenTree::Punct(np) if np.as_char() == '=' || np.as_char() == '>');
                                if !is_compound {
                                    annotations[i] = TokenAnnotation::AssignAdjacent;
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            TokenTree::Group(g)
                if i > 0
                    && matches!(
                        g.delimiter(),
                        Delimiter::Parenthesis | Delimiter::Bracket | Delimiter::Brace
                    ) =>
            {
                // Mark groups that are span-adjacent to the preceding callable token
                // as CallOpen (function call, array index, or macro invocation).
                // Non-adjacent groups or groups after operators/keywords get default spacing.
                // Go composite literals and empty `struct{}` / `interface{}` always attach `{`.
                if lang == MacroLang::Go
                    && g.delimiter() == Delimiter::Brace
                    && super::go_groups::is_tight_go_brace(
                        super::go_groups::GoContext::statement(),
                        tokens,
                        i,
                        g,
                    )
                {
                    annotations[i] = TokenAnnotation::CallOpen;
                    i += 1;
                    continue;
                }
                let prev_is_callable = if g.delimiter() == Delimiter::Brace {
                    annotations[i - 1] == TokenAnnotation::MacroBang
                } else {
                    match &tokens[i - 1] {
                        TokenTree::Ident(id) => {
                            let s = id.to_string();
                            let is_keyword = (CONTROL_FLOW_KEYWORDS.contains(&s.as_str())
                                && !(lang == MacroLang::Kotlin && s == "with"))
                                || DECLARATION_KEYWORDS.contains(&s.as_str());
                            if !is_keyword {
                                true
                            } else if i >= 2 {
                                matches!(&tokens[i - 2], TokenTree::Punct(p) if p.as_char() == '.')
                            } else {
                                false
                            }
                        }
                        TokenTree::Literal(_) | TokenTree::Group(_) => true,
                        TokenTree::Punct(p) => {
                            p.as_char() == '>'
                                || matches!(
                                    annotations[i - 1],
                                    TokenAnnotation::PostfixQuestion | TokenAnnotation::MacroBang
                                )
                        }
                    }
                };
                if prev_is_callable {
                    let prev_end = tokens[i - 1].span().end();
                    let group_start = g.span().start();
                    if prev_end.line == group_start.line && prev_end.column == group_start.column {
                        annotations[i] = TokenAnnotation::CallOpen;
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }

    annotations
}

/// Return whether the bracket group at `pos` is a Go slice/array/map type
/// bracket (`[]`, `[3]`, `map[K]`, `[][3]`, `map[K][3]`, `[2][3]`) rather than
/// an index expression (`arr[0]`, `arr[0][1]`, `get()[0]`).
pub(super) fn is_go_type_bracket(
    tokens: &[TokenTree],
    annotations: &[TokenAnnotation],
    pos: usize,
    g: &proc_macro2::Group,
) -> bool {
    if g.delimiter() != Delimiter::Bracket {
        return false;
    }
    let mut head = pos;
    loop {
        if let TokenTree::Group(cur_g) = &tokens[head]
            && cur_g.stream().is_empty()
        {
            return true;
        }
        if annotations[head] != TokenAnnotation::CallOpen {
            return true;
        }
        match &tokens[head - 1] {
            TokenTree::Ident(id) if *id == "map" => return true,
            TokenTree::Group(prev_g) if prev_g.delimiter() == Delimiter::Bracket => {
                head -= 1;
            }
            _ => return false,
        }
    }
}

/// Return whether `tokens[..pos]` ends with an unescaped `$<ident>(...)`
/// interpolation whose kind identifier satisfies `allow_ident`.
fn prev_is_interp(
    tokens: &[TokenTree],
    pos: usize,
    allow_ident: impl FnOnce(&str) -> bool,
) -> bool {
    if pos < 3
        || !matches!(
            &tokens[pos - 1],
            TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis
        )
    {
        return false;
    }
    let TokenTree::Ident(id) = &tokens[pos - 2] else {
        return false;
    };
    if !allow_ident(&id.to_string()) {
        return false;
    }
    let dollar_count = tokens[..pos - 2]
        .iter()
        .rev()
        .take_while(|tt| matches!(tt, TokenTree::Punct(p) if p.as_char() == '$'))
        .count();
    dollar_count % 2 == 1
}

/// Return whether `tokens[..pos]` ends with an unescaped `$T(...)` interpolation.
fn prev_is_type_interp(tokens: &[TokenTree], pos: usize) -> bool {
    prev_is_interp(tokens, pos, |name| name == "T")
}

/// Return whether `tokens[..pos]` ends with an unescaped value-producing
/// `$Ident(...)` interpolation (`$T`, `$N`, `$S`, `$V`, `$L`, `$C`, `$join`, `$T_join`).
fn prev_is_value_interp(tokens: &[TokenTree], pos: usize) -> bool {
    prev_is_interp(tokens, pos, |name| {
        matches!(name, "T" | "N" | "S" | "V" | "L" | "C" | "join" | "T_join")
    })
}

/// Return whether the `?` at `pos` starts a PHP nullsafe arrow (`?->`).
fn is_nullsafe_arrow_start(tokens: &[TokenTree], pos: usize, p: &proc_macro2::Punct) -> bool {
    p.spacing() == Spacing::Joint
        && matches!(
            tokens.get(pos + 1),
            Some(TokenTree::Punct(dash))
                if dash.as_char() == '-' && dash.spacing() == Spacing::Joint
        )
        && matches!(
            tokens.get(pos + 2),
            Some(TokenTree::Punct(gt)) if gt.as_char() == '>'
        )
}

/// Return whether the `?` punctuation token at `pos` opens a ternary expression.
pub(super) fn is_ternary_question(
    tokens: &[TokenTree],
    pos: usize,
    p: &proc_macro2::Punct,
    annotation: TokenAnnotation,
    lang: MacroLang,
) -> bool {
    if p.as_char() != '?'
        || annotation != TokenAnnotation::Normal
        || matches!(
            lang,
            MacroLang::Rust | MacroLang::OCaml | MacroLang::Haskell | MacroLang::Scala
        )
    {
        return false;
    }
    let prev_is_joint_q = pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Punct(prev_p)
                if prev_p.as_char() == '?' && prev_p.spacing() == Spacing::Joint
        );
    if prev_is_joint_q {
        return false;
    }
    if is_nullsafe_arrow_start(tokens, pos, p)
        || (p.spacing() == Spacing::Joint
            && matches!(
                tokens.get(pos + 1),
                Some(TokenTree::Punct(next_p)) if matches!(next_p.as_char(), '.' | '?' | ':')
            ))
    {
        return false;
    }
    if lang == MacroLang::Dart
        && ((pos >= 3
            && super::util::is_ellipsis_start(tokens, pos - 3)
            && matches!(
                &tokens[pos - 1],
                TokenTree::Punct(prev_dot) if prev_dot.spacing() == Spacing::Joint
            ))
            || (pos + 1 < tokens.len()
                && matches!(
                    &tokens[pos + 1],
                    TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket
                )
                && super::util::is_spans_adjacent(&tokens[pos], &tokens[pos + 1])))
    {
        return false;
    }
    if lang == MacroLang::Java {
        let is_wildcard = match tokens.get(pos + 1) {
            Some(TokenTree::Punct(next_p)) => matches!(next_p.as_char(), '>' | ','),
            Some(TokenTree::Ident(id)) if *id == "extends" => true,
            Some(TokenTree::Ident(id)) if *id == "super" => !matches!(
                tokens.get(pos + 2),
                Some(TokenTree::Punct(after)) if matches!(after.as_char(), '.' | ':')
            ),
            _ => false,
        };
        if is_wildcard {
            return false;
        }
    }
    let next_is_joint_dollar = p.spacing() == Spacing::Joint
        && matches!(
            tokens.get(pos + 1),
            Some(TokenTree::Punct(next_p)) if next_p.as_char() == '$'
        )
        && !matches!(
            tokens.get(pos + 2),
            Some(TokenTree::Punct(after_dollar)) if after_dollar.as_char() == '+'
        );
    !(lang.nullable_prefix_is_valid()
        && next_is_joint_dollar
        && !has_ternary_colon(tokens, pos, false))
}

/// Look ahead from a `?` at `question_pos` to distinguish a compact ternary
/// (`x?y:z`, `x?1:2`, `x?(a):b`) from a postfix nullable type (`Int?`, `x: Int?, y: String`).
///
/// `?:` (TS optional property, Kotlin Elvis) is not a ternary because `:` immediately
/// follows `?`. Scanning stops at line breaks, `;`, `,`, `where`, enclosing generic `>`,
/// and declaration initializers (`=` outside a compact `?`-adjacent expression).
pub(super) fn has_ternary_colon(
    tokens: &[TokenTree],
    question_pos: usize,
    in_generic: bool,
) -> bool {
    if question_pos + 1 >= tokens.len()
        || matches!(&tokens[question_pos + 1], TokenTree::Punct(p2) if p2.as_char() == ':')
    {
        return false;
    }

    let q_end = tokens[question_pos].span().end();
    let next_start = tokens[question_pos + 1].span().start();
    let question_adjacent_to_next =
        q_end.line == next_start.line && q_end.column == next_start.column;

    // A `case` label on the same line (e.g. C# `case int? x:`, Swift `case let x as? Int:`)
    // ends with a case `:`, not a ternary `:`, unless `?` is compactly glued to its consequent.
    if !question_adjacent_to_next && statement_starts_with_case(tokens, question_pos) {
        return false;
    }

    let mut j = question_pos + 1;
    let mut depth = 0usize;
    let mut angle_depth = 0usize;
    let mut prev_gt_was_shift = false;
    while j < tokens.len() {
        let prev_end = tokens[j - 1].span().end();
        let curr_start = tokens[j].span().start();
        if curr_start.line > prev_end.line {
            return false;
        }
        let mut current_gt_is_shift = false;
        match &tokens[j] {
            TokenTree::Ident(id) if id == "where" => return false,
            TokenTree::Punct(p2) if p2.as_char() == '<' => {
                let is_shift_or_le = p2.spacing() == Spacing::Joint
                    && j + 1 < tokens.len()
                    && matches!(
                        &tokens[j + 1],
                        TokenTree::Punct(p3) if matches!(p3.as_char(), '<' | '=')
                    );
                if !is_shift_or_le {
                    angle_depth += 1;
                }
            }
            TokenTree::Punct(p2) if p2.as_char() == '>' => {
                let is_arrow = matches!(
                    &tokens[j - 1],
                    TokenTree::Punct(prev_p)
                        if prev_p.spacing() == Spacing::Joint
                            && matches!(prev_p.as_char(), '-' | '=' | '|')
                );
                let prev_adj = {
                    let gt_start = p2.span().start();
                    prev_end.line == gt_start.line && prev_end.column == gt_start.column
                };
                let is_shift_or_ge = (!prev_adj
                    && p2.spacing() == Spacing::Joint
                    && j + 1 < tokens.len()
                    && matches!(
                        &tokens[j + 1],
                        TokenTree::Punct(p3) if matches!(p3.as_char(), '=' | '>')
                    ))
                    || (prev_gt_was_shift
                        && matches!(
                            &tokens[j - 1],
                            TokenTree::Punct(prev_p)
                                if prev_p.as_char() == '>' && prev_p.spacing() == Spacing::Joint
                        ));
                current_gt_is_shift = is_shift_or_ge;
                if !is_arrow && !is_shift_or_ge {
                    if angle_depth > 0 {
                        angle_depth -= 1;
                    } else if in_generic {
                        return false;
                    }
                }
            }
            TokenTree::Punct(p2) if p2.as_char() == '?' => {
                let is_non_ternary_q = is_nullsafe_arrow_start(tokens, j, p2)
                    || (p2.spacing() == Spacing::Joint
                        && j + 1 < tokens.len()
                        && matches!(
                            &tokens[j + 1],
                            TokenTree::Punct(p3) if matches!(p3.as_char(), '.' | '?' | ':')
                        ))
                    || matches!(
                        &tokens[j - 1],
                        TokenTree::Punct(prev_p)
                            if prev_p.as_char() == '?' && prev_p.spacing() == Spacing::Joint
                    );
                if !is_non_ternary_q {
                    depth += 1;
                }
            }
            TokenTree::Punct(p2) if p2.as_char() == ':' => {
                let is_non_ternary_colon = (p2.spacing() == Spacing::Joint
                    && j + 1 < tokens.len()
                    && matches!(
                        &tokens[j + 1],
                        TokenTree::Punct(p3) if p3.as_char() == ':'
                    ))
                    || matches!(
                        &tokens[j - 1],
                        TokenTree::Punct(prev_p)
                            if prev_p.spacing() == Spacing::Joint
                                && matches!(prev_p.as_char(), ':' | '?')
                    );
                if !is_non_ternary_colon {
                    if depth == 0 {
                        return true;
                    }
                    depth -= 1;
                }
            }
            TokenTree::Punct(p2) if matches!(p2.as_char(), ';' | ',') => return false,
            TokenTree::Punct(p2) if p2.as_char() == '=' => {
                let is_nullish_assign = j >= 2
                    && matches!(
                        &tokens[j - 1],
                        TokenTree::Punct(prev_p)
                            if prev_p.as_char() == '?' && prev_p.spacing() == Spacing::Joint
                    )
                    && matches!(
                        &tokens[j - 2],
                        TokenTree::Punct(prev2)
                            if prev2.as_char() == '?' && prev2.spacing() == Spacing::Joint
                    );
                let is_compound = is_nullish_assign
                    || (p2.spacing() == Spacing::Joint
                        && j + 1 < tokens.len()
                        && matches!(
                            &tokens[j + 1],
                            TokenTree::Punct(p3) if matches!(p3.as_char(), '=' | '>')
                        ))
                    || matches!(
                        &tokens[j - 1],
                        TokenTree::Punct(prev_p)
                            if prev_p.spacing() == Spacing::Joint
                                && matches!(
                                    prev_p.as_char(),
                                    '!' | '='
                                        | '<'
                                        | '>'
                                        | '+'
                                        | '-'
                                        | '*'
                                        | '/'
                                        | '%'
                                        | '&'
                                        | '|'
                                        | '^'
                                )
                    );
                if !is_compound && (j == question_pos + 1 || !question_adjacent_to_next) {
                    return false;
                }
            }
            TokenTree::Group(_) => {
                // skip — could be (a) in x?(a):b
            }
            _ => {}
        }
        prev_gt_was_shift = current_gt_is_shift;
        j += 1;
    }
    false
}

fn statement_starts_with_case(tokens: &[TokenTree], question_pos: usize) -> bool {
    let q_line = tokens[question_pos].span().start().line;
    let mut k = question_pos;
    while k > 0 {
        let prev = &tokens[k - 1];
        if prev.span().end().line < q_line
            || matches!(prev, TokenTree::Punct(p) if p.as_char() == ';')
        {
            break;
        }
        k -= 1;
    }
    is_ident(&tokens[k], "case")
}

#[cfg(test)]
#[path = "annotate_tests.rs"]
mod tests;
