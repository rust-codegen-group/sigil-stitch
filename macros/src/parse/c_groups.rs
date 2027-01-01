//! C-owned delimiter, initializer, cast, pointer, preprocessor, trailing-clause,
//! and inline-comment classification for `sigil_quote!(C { ... })`.
//!
//! Operates strictly on proc-macro token trees so C syntax-aware grouping,
//! coupled calls/parameters/braced initializers (with no automatic trailing
//! commas), designated `.field` spacing, `#include <...>` angle spacing,
//! preprocessor no-wrap protection, chained `int***` pointer stars, C-style
//! cast unary spacing, trailing `do ... while` / `typedef struct ... Name`
//! clauses, and alignable inline comments stay target-owned without leaking C
//! rules into the shared renderer or generic macro walker.

use proc_macro2::{Delimiter, Group, Spacing, TokenTree};

use super::annotate::{CONTROL_FLOW_KEYWORDS, TokenAnnotation};
use super::recovery::combine;
use super::spacing::{LineSuffixPlan, MacroSpacingPolicy};
use super::util::{
    consume_ident_or_name_interp, consume_ident_or_name_interp_backwards,
    contains_explicit_soft_break, contains_semicolon, group_has_explicit_newline, is_comma,
    is_ellipsis_start, is_ident, is_only_inline_comments, is_semicolon, is_single_equals,
    is_spans_adjacent, push_trailing_inline_comments_with_plan, starts_inline_comment,
    strip_trailing_inline_comments,
};
use crate::ir::{
    BranchIntent, ControlFlowEnding, DelimitedLayout, DelimitedLoopLayout, FormattedCode,
    LayoutEdgesPlan, LayoutForceBreak, LayoutPlan, LineSuffixBreakPolicy, LineSuffixWidthMode,
    LoopTrailingCommaCap, SingleItemTrailingComma, SingletonCommaPolicy, TrailingCommaPolicy,
    TrailingControlClause,
};

/// Active C syntactic context threaded through `MacroSpacingPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CContext {
    role: CGroupRole,
    layout: bool,
    in_control_header: bool,
}

/// Syntactic role of a C delimited token region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CGroupRole {
    Statement,
    CallArguments,
    FunctionParameters,
    BracedInitializer,
    Attribute,
    PreprocessorDirective { include_header: bool },
    Other,
}

/// Syntactic context in which a parenthesized C type name is recognized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CTypeParenContext {
    /// C-style cast `(T)expr`: never allows array-type brackets `[...]` or bare
    /// single-identifier expressions like `(x)*y`.
    Cast,
    /// C99 compound literal `(T){...}`: allows array types `(T[])` / `(T[N])`
    /// and typedef identifiers such as `(Point){...}` or `(point_t){...}`.
    CompoundLiteral,
}

const C_TYPE_KEYWORDS: &[&str] = &[
    "void",
    "char",
    "short",
    "int",
    "long",
    "float",
    "double",
    "signed",
    "unsigned",
    "bool",
    "_Bool",
    "const",
    "volatile",
    "restrict",
    "struct",
    "union",
    "enum",
    "_Atomic",
    "size_t",
    "ssize_t",
    "ptrdiff_t",
    "intptr_t",
    "uintptr_t",
    "int8_t",
    "int16_t",
    "int32_t",
    "int64_t",
    "uint8_t",
    "uint16_t",
    "uint32_t",
    "uint64_t",
    "FILE",
];

const C_ATTRIBUTE_KEYWORDS: &[&str] = &["__attribute__", "__attribute"];

const C_TYPE_QUALIFIER_PAREN_KEYWORDS: &[&str] =
    &["__attribute__", "__attribute", "_Alignas", "alignas"];

const C_NON_CALL_PARENS: &[&str] = &[
    "if",
    "while",
    "for",
    "switch",
    "sizeof",
    "_Alignof",
    "alignof",
    "typeof",
    "_Generic",
    "_Alignas",
    "alignas",
    "__attribute__",
    "__attribute",
];

impl CContext {
    pub(super) const fn statement() -> Self {
        Self {
            role: CGroupRole::Statement,
            layout: false,
            in_control_header: false,
        }
    }

    pub(super) const fn control_header() -> Self {
        Self {
            role: CGroupRole::Statement,
            layout: false,
            in_control_header: true,
        }
    }

    const fn preprocessor(include_header: bool) -> Self {
        Self {
            role: CGroupRole::PreprocessorDirective { include_header },
            layout: false,
            in_control_header: false,
        }
    }

    const fn in_preprocessor(self) -> bool {
        matches!(self.role, CGroupRole::PreprocessorDirective { .. })
    }

    const fn in_include_header(self) -> bool {
        matches!(
            self.role,
            CGroupRole::PreprocessorDirective {
                include_header: true
            }
        )
    }

    pub(super) const fn with_layout(mut self) -> Self {
        self.layout = !self.in_preprocessor();
        self
    }

    const fn is_statement_root(self) -> bool {
        matches!(self.role, CGroupRole::Statement) && !self.layout && !self.in_control_header
    }

    pub(super) const fn break_after_comma(self) -> bool {
        self.layout && self.role.has_comma_items()
    }

    pub(super) const fn loop_trailing_comma_cap(self) -> LoopTrailingCommaCap {
        LoopTrailingCommaCap::Forbidden
    }

    pub(super) const fn inline_comment_suffix(self) -> LineSuffixPlan {
        LineSuffixPlan {
            leading_ws: " ",
            width_mode: LineSuffixWidthMode::IgnoreWidth,
            break_policy: if self.layout {
                LineSuffixBreakPolicy::BreakParent
            } else {
                LineSuffixBreakPolicy::KeepParent
            },
            alignable: true,
        }
    }

    pub(super) fn annotate_group(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
    ) -> TokenAnnotation {
        if group.delimiter() == Delimiter::Brace && is_compound_literal_brace(tokens, pos, group) {
            return TokenAnnotation::CallOpen;
        }
        annotation
    }

    pub(super) fn enter_group(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
        inner: &[TokenTree],
    ) -> Self {
        if self.in_preprocessor() {
            return Self::preprocessor(false);
        }
        if self.role == CGroupRole::Attribute {
            return Self {
                role: CGroupRole::Attribute,
                layout: false,
                in_control_header: false,
            };
        }
        let role = classify_group_role(self, tokens, pos, group, annotation, inner);
        Self {
            role,
            layout: self.layout,
            in_control_header: false,
        }
    }

    pub(super) fn annotate_punctuation(
        self,
        tokens: &[TokenTree],
        annotations: &[TokenAnnotation],
        pos: usize,
        annotation: TokenAnnotation,
    ) -> TokenAnnotation {
        let TokenTree::Punct(p) = &tokens[pos] else {
            return annotation;
        };
        let ch = p.as_char();

        // System `#include <...>` header angle delimiters: keep space before `<`,
        // suppress space after `<` and before `>`, without enabling C angle generics.
        if self.in_include_header()
            && matches!(ch, '<' | '>')
            && let Some((open_pos, close_pos)) = find_include_header_angles(tokens)
        {
            if pos == open_pos {
                return TokenAnnotation::PrefixOp;
            }
            if pos == close_pos {
                return TokenAnnotation::TightBefore;
            }
        }

        // Chained postfix pointer stars (`int** pp`, `int*** ppp`, `$T(ty)*** p`):
        // extend `PostfixStar` across contiguous `*` tokens so the final `Alone` `*`
        // preserves the separating space before the declared identifier.
        if ch == '*' && is_postfix_star_continuation(tokens, annotations, pos, p) {
            return TokenAnnotation::PostfixStar;
        }

        // Unary operators after a C-style cast (`(int)*ptr`, `(int) *ptr`,
        // `(int)**pp`, `(int)-x`, `(int) -(a + b)`, `(void*)&x`, `(void*) &x`,
        // `(int)+x`, `(int)++i`, `(int)--i`, including inside `#define` / `#if`):
        // attach tightly to the cast operand.
        if matches!(ch, '*' | '-' | '&' | '+') && is_unary_cast_operator(tokens, pos, p) {
            return TokenAnnotation::PrefixOp;
        }

        // Variadic ellipsis after `,` (`int printf(const char* fmt, ...)` or
        // `#define LOG(fmt, ...)`) and designated `.field` / `.$N(k)` initializers
        // (`{.host = "a", .port = 80}`): keep space after `,` while staying tight
        // before the field name or following `.` tokens.
        if ch == '.' && annotation == TokenAnnotation::Normal {
            if is_ellipsis_start(tokens, pos) && pos > 0 && is_comma(&tokens[pos - 1]) {
                return TokenAnnotation::PrefixOp;
            }
            let valid_dot_spacing = p.spacing() == Spacing::Alone
                || matches!(
                    tokens.get(pos + 1),
                    Some(TokenTree::Punct(np)) if np.as_char() == '$'
                );
            if valid_dot_spacing
                && consume_ident_or_name_interp(tokens, pos + 1).is_some()
                && ((pos == 0 && self.role == CGroupRole::BracedInitializer)
                    || (pos > 0
                        && matches!(
                            &tokens[pos - 1],
                            TokenTree::Punct(prev) if matches!(prev.as_char(), ',' | '=')
                        )))
            {
                return TokenAnnotation::PrefixOp;
            }
        }

        annotation
    }

    pub(super) fn layout_spec(
        self,
        group: &Group,
        inner: &[TokenTree],
        open: &str,
        close: &str,
    ) -> Option<LayoutPlan> {
        if self.in_preprocessor()
            || group.delimiter() == Delimiter::None
            || inner.is_empty()
            || !self.role.has_comma_items()
            || contains_explicit_soft_break(inner)
        {
            return None;
        }

        let has_newline = group_has_explicit_newline(group, inner);
        if has_newline
            && (self.role != CGroupRole::BracedInitializer
                || has_blank_line_or_multiline_inline_meta(inner))
        {
            return None;
        }

        let effective = strip_trailing_inline_comments(inner);
        let explicit_comma = effective.last().is_some_and(is_comma);
        let force_break = if self.role == CGroupRole::BracedInitializer && explicit_comma {
            LayoutForceBreak::Forced
        } else {
            LayoutForceBreak::Automatic
        };

        Some(LayoutPlan::Delimited(DelimitedLayout {
            edges: LayoutEdgesPlan::Coupled,
            trailing_comma: TrailingCommaPolicy::Never,
            force_break,
            delimited_loop: Some(DelimitedLoopLayout {
                edges: LayoutEdgesPlan::Coupled,
                singleton_comma: SingletonCommaPolicy::ForceBroken,
                trailing_comma_cap: LoopTrailingCommaCap::Forbidden,
                single_item_trailing: SingleItemTrailingComma::Never,
            }),
            flat_prefix: open.to_owned(),
            flat_suffix: close.to_owned(),
            broken_prefix: open.to_owned(),
            broken_suffix: close.to_owned(),
        }))
    }
}

impl CGroupRole {
    const fn has_comma_items(self) -> bool {
        matches!(
            self,
            Self::CallArguments | Self::FunctionParameters | Self::BracedInitializer
        )
    }
}

/// Format top-level C constructs requiring statement-level context:
/// - Preprocessor directive lines (`#include`, `#define`, `#if`, etc.) with
///   layout wrapping disabled so macros never emit bare line breaks.
/// - Braced initializer assignments (`lhs = { a, b, c }`) with 3 or more items
///   (and no explicit trailing comma or inner inline comments) using 4-tier
///   `AttachedEqualsRhs` layout so `clang-format`'s `lhs =\n    {a, b, c};`
///   tier matches across widths and indentation settings.
pub(super) fn format_special(
    tokens: &[TokenTree],
    context: CContext,
    mut format_fragment: impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> Option<syn::Result<FormattedCode>> {
    if !context.is_statement_root() {
        return None;
    }
    if is_preprocessor_directive(tokens) {
        let pp_policy = MacroSpacingPolicy::C(CContext::preprocessor(is_include_directive(tokens)));
        return Some(format_fragment(tokens, pp_policy));
    }
    if let Some((eq_pos, rhs_end)) = match_multi_item_braced_initializer_assign(tokens) {
        let mut errors = None;
        let mut out = match format_fragment(&tokens[..eq_pos], MacroSpacingPolicy::C(context)) {
            Ok(out) => out,
            Err(error) => {
                combine(&mut errors, error);
                FormattedCode::new()
            }
        };
        let rhs_policy = MacroSpacingPolicy::C(CContext {
            role: CGroupRole::BracedInitializer,
            layout: false,
            in_control_header: false,
        });
        match format_fragment(&tokens[eq_pos + 1..rhs_end], rhs_policy) {
            Ok(rhs) => out.push_layout(rhs, LayoutPlan::AttachedEqualsRhs),
            Err(error) => combine(&mut errors, error),
        }
        push_trailing_inline_comments_with_plan(
            tokens,
            rhs_end,
            context.inline_comment_suffix(),
            &mut out,
            &mut errors,
        );
        return Some(match errors {
            Some(error) => Err(error),
            None => Ok(out),
        });
    }
    None
}

/// Parse an optional C trailing clause attached to the closing `}` of a
/// single-branch control-flow or type-definition block:
/// - `do { ... } while (cond)` (absorbing only same-line trailing `$comment(...)`)
/// - `typedef struct/union/enum ... { ... } Name;` / `struct S { ... } var;` /
///   `struct S { ... } $comment("...");`
#[expect(
    clippy::too_many_arguments,
    reason = "threads statement parser context without cloning token slices"
)]
pub(super) fn parse_c_trailing_clause(
    tokens: &[TokenTree],
    mut pos: usize,
    condition_tokens: &[TokenTree],
    first_brace: &Group,
    branch_intent: BranchIntent,
    header_policy: MacroSpacingPolicy,
    policy: MacroSpacingPolicy,
    format_fragment: impl Fn(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
    errors: &mut Option<syn::Error>,
) -> (ControlFlowEnding, usize) {
    // C `do { ... } while (cond);` chains the trailing `while (...)` clause
    // onto the closing brace instead of starting a new statement.
    if branch_intent == BranchIntent::Do
        && tokens.get(pos).is_some_and(|t| is_ident(t, "while"))
        && let Some(TokenTree::Group(while_paren)) = tokens.get(pos + 1)
        && while_paren.delimiter() == Delimiter::Parenthesis
        && !matches!(
            tokens.get(pos + 2),
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace
        )
    {
        let clause_end =
            skip_same_line_inline_comments(tokens, pos + 2, while_paren.span().end().line);
        let terminated = clause_end < tokens.len() && is_semicolon(&tokens[clause_end]);
        let next_pos = if terminated {
            clause_end + 1
        } else {
            clause_end
        };
        let ending = match format_fragment(&tokens[pos..clause_end], header_policy) {
            Ok(mut code) => {
                code.format_mut().insert(0, ' ');
                ControlFlowEnding::TrailingClause(TrailingControlClause { code, terminated })
            }
            Err(error) => {
                combine(errors, error);
                ControlFlowEnding::Default
            }
        };
        pos = next_pos;
        return (ending, pos);
    }

    // C `typedef struct ... { ... } Name;`, `typedef enum ... { ... } Name;`,
    // `struct S { ... } var;`, and `struct S { ... } $comment("...");` keep
    // their trailing declarator or comment attached to `}`.
    if is_c_type_def_header(condition_tokens)
        && pos < tokens.len()
        && !is_semicolon(&tokens[pos])
        && let Some(semi_pos) = find_same_line_semicolon(tokens, pos, first_brace.span().end().line)
    {
        let clause_tokens = &tokens[pos..semi_pos];
        let ending = match format_fragment(clause_tokens, policy) {
            Ok(mut code) => {
                if !is_only_inline_comments(clause_tokens) {
                    code.format_mut().insert(0, ' ');
                }
                ControlFlowEnding::TrailingClause(TrailingControlClause {
                    code,
                    terminated: true,
                })
            }
            Err(error) => {
                combine(errors, error);
                ControlFlowEnding::Default
            }
        };
        pos = semi_pos + 1;
        return (ending, pos);
    }

    (ControlFlowEnding::Default, pos)
}

fn skip_same_line_inline_comments(
    tokens: &[TokenTree],
    mut pos: usize,
    mut prev_end_line: usize,
) -> usize {
    while pos < tokens.len()
        && tokens[pos].span().start().line == prev_end_line
        && starts_inline_comment(tokens, pos)
    {
        prev_end_line = tokens[pos + 2].span().end().line;
        pos += 3;
    }
    pos
}

fn find_same_line_semicolon(
    tokens: &[TokenTree],
    start: usize,
    mut prev_end_line: usize,
) -> Option<usize> {
    let mut k = start;
    while k < tokens.len() {
        if tokens[k].span().start().line > prev_end_line {
            return None;
        }
        if is_semicolon(&tokens[k]) {
            return Some(k);
        }
        prev_end_line = tokens[k].span().end().line;
        k += 1;
    }
    None
}

fn match_multi_item_braced_initializer_assign(tokens: &[TokenTree]) -> Option<(usize, usize)> {
    let effective = strip_trailing_inline_comments(tokens);
    if effective.len() < 3 {
        return None;
    }
    let eq_pos = effective.len() - 2;
    if !is_single_equals(effective, eq_pos) {
        return None;
    }
    let TokenTree::Group(brace) = effective.last()? else {
        return None;
    };
    if brace.delimiter() != Delimiter::Brace {
        return None;
    }
    let inner: Vec<TokenTree> = brace.stream().into_iter().collect();
    if inner.is_empty()
        || contains_semicolon(&inner)
        || contains_explicit_soft_break(&inner)
        || has_blank_line_or_multiline_inline_meta(&inner)
    {
        return None;
    }
    // Any inline comment or explicit trailing comma forces the braced list to
    // break internally rather than moving flat onto the line after `=`.
    if inner
        .iter()
        .enumerate()
        .any(|(idx, _)| starts_inline_comment(&inner, idx))
    {
        return None;
    }
    if inner.last().is_some_and(is_comma) {
        return None;
    }
    let comma_count = inner.iter().filter(|t| is_comma(t)).count();
    if comma_count < 2 {
        return None;
    }
    Some((eq_pos, effective.len()))
}

/// Return whether `tokens` begins a C preprocessor directive (`#...`).
pub(super) fn is_preprocessor_directive(tokens: &[TokenTree]) -> bool {
    matches!(tokens.first(), Some(TokenTree::Punct(p)) if p.as_char() == '#')
}

/// Return whether `prefix_tokens` followed by `group` in
/// `sigil_quote!(C { ... })` is a C braced initializer or compound literal
/// (`= { ... };`, `return (struct T){ ... };`, `p = (point_t){ ... };`) or
/// inline `#define` brace rather than a statement block.
pub(super) fn is_c_literal_brace(prefix_tokens: &[TokenTree], group: &Group) -> bool {
    if prefix_tokens.is_empty() {
        return false;
    }
    if is_preprocessor_directive(prefix_tokens) {
        return true;
    }
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    if contains_semicolon(&inner) {
        return false;
    }
    let last_idx = prefix_tokens.len() - 1;
    is_single_equals(prefix_tokens, last_idx)
        || is_c_cast_group_in_slice(prefix_tokens, last_idx, CTypeParenContext::CompoundLiteral)
}

/// Return whether `collected` introduces a C `struct`, `union`, or `enum`
/// definition header whose closing brace may be followed by `;` or a trailing
/// declarator (excluding function definitions returning `struct S`).
pub(super) fn is_c_type_def_header(collected: &[TokenTree]) -> bool {
    if collected.is_empty() || is_preprocessor_directive(collected) {
        return false;
    }
    let mut saw_aggregate = false;
    let mut i = 0;
    while i < collected.len() {
        match &collected[i] {
            TokenTree::Ident(id) => {
                let s = id.to_string();
                if matches!(s.as_str(), "struct" | "union" | "enum") {
                    saw_aggregate = true;
                } else if C_TYPE_QUALIFIER_PAREN_KEYWORDS.contains(&s.as_str())
                    && matches!(
                        collected.get(i + 1),
                        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
                    )
                {
                    i += 2;
                    continue;
                }
            }
            TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis => {
                // Allow `$N(...)` / `$T(...)` interpolation parens, reject function parameter lists.
                let is_interp = i >= 2
                    && matches!(&collected[i - 2], TokenTree::Punct(p) if p.as_char() == '$')
                    && matches!(&collected[i - 1], TokenTree::Ident(_));
                if !is_interp {
                    return false;
                }
            }
            TokenTree::Punct(p) if p.as_char() == '=' => return false,
            _ => {}
        }
        i += 1;
    }
    saw_aggregate
}

/// Return whether `tokens[pos]` is a C cast parenthesized type group that is
/// followed by a unary `*`, `-`, `&`, `+`, `++`, or `--` operator, so
/// `prev_after_group_close` suppresses the space between `)` and that operator
/// when they are span-adjacent.
pub(super) fn is_c_cast_before_unary_op(tokens: &[TokenTree], pos: usize) -> bool {
    if !is_c_cast_group_in_slice(tokens, pos, CTypeParenContext::Cast) {
        return false;
    }
    let Some(TokenTree::Punct(op)) = tokens.get(pos + 1) else {
        return false;
    };
    matches!(op.as_char(), '*' | '-' | '&' | '+') && is_unary_cast_operator(tokens, pos + 1, op)
}

fn is_include_directive(tokens: &[TokenTree]) -> bool {
    matches!(tokens.first(), Some(TokenTree::Punct(p)) if p.as_char() == '#')
        && tokens.get(1).is_some_and(|t| is_ident(t, "include"))
}

fn find_include_header_angles(tokens: &[TokenTree]) -> Option<(usize, usize)> {
    let open = tokens.iter().enumerate().skip(2).find_map(|(idx, tt)| {
        matches!(tt, TokenTree::Punct(p) if p.as_char() == '<').then_some(idx)
    })?;
    let close = tokens
        .iter()
        .enumerate()
        .skip(open + 1)
        .find_map(|(idx, tt)| {
            matches!(tt, TokenTree::Punct(p) if p.as_char() == '>').then_some(idx)
        })?;
    Some((open, close))
}

fn is_compound_literal_brace(tokens: &[TokenTree], pos: usize, group: &Group) -> bool {
    if pos == 0 || group.delimiter() != Delimiter::Brace {
        return false;
    }
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    !contains_semicolon(&inner)
        && is_c_cast_group_in_slice(tokens, pos - 1, CTypeParenContext::CompoundLiteral)
}

fn is_preceded_by_keyword_list(tokens: &[TokenTree], pos: usize, keywords: &[&str]) -> bool {
    pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Ident(id) if keywords.contains(&id.to_string().as_str())
        )
}

fn classify_group_role(
    context: CContext,
    tokens: &[TokenTree],
    pos: usize,
    group: &Group,
    annotation: TokenAnnotation,
    inner: &[TokenTree],
) -> CGroupRole {
    match group.delimiter() {
        Delimiter::None | Delimiter::Bracket => CGroupRole::Other,
        Delimiter::Brace => {
            if is_c_braced_initializer(context.role, tokens, pos, inner) {
                CGroupRole::BracedInitializer
            } else {
                CGroupRole::Other
            }
        }
        Delimiter::Parenthesis => {
            if is_preceded_by_keyword_list(tokens, pos, C_ATTRIBUTE_KEYWORDS) {
                CGroupRole::Attribute
            } else if is_preceded_by_keyword_list(tokens, pos, C_NON_CALL_PARENS) {
                CGroupRole::Other
            } else if is_c_function_parameter_group(tokens, pos) {
                CGroupRole::FunctionParameters
            } else if is_c_cast_group_in_slice(tokens, pos, CTypeParenContext::Cast) {
                CGroupRole::Other
            } else if annotation == TokenAnnotation::CallOpen {
                CGroupRole::CallArguments
            } else {
                CGroupRole::Other
            }
        }
    }
}

fn is_c_braced_initializer(
    parent_role: CGroupRole,
    tokens: &[TokenTree],
    pos: usize,
    inner: &[TokenTree],
) -> bool {
    if contains_semicolon(inner) {
        return false;
    }
    if pos > 0 && is_single_equals(tokens, pos - 1) {
        return true;
    }
    if pos > 0 && is_c_cast_group_in_slice(tokens, pos - 1, CTypeParenContext::CompoundLiteral) {
        return true;
    }
    if parent_role == CGroupRole::BracedInitializer {
        return true;
    }
    parent_role == CGroupRole::CallArguments && (pos == 0 || is_comma(&tokens[pos - 1]))
}

fn is_c_function_parameter_group(tokens: &[TokenTree], pos: usize) -> bool {
    if pos < 2 {
        return false;
    }
    if let Some(name_start) = consume_ident_or_name_interp_backwards(tokens, pos) {
        if name_start == 0 {
            return false;
        }
        if let TokenTree::Ident(name_id) = &tokens[name_start]
            && CONTROL_FLOW_KEYWORDS.contains(&name_id.to_string().as_str())
        {
            return false;
        }
        return prefix_looks_like_return_type(&tokens[..name_start]);
    }
    // Function-pointer typedef or declarator: `typedef void (*Callback)(int, const char*)`
    // or `int (*fn)(int a, int b)`.
    if let TokenTree::Group(prev_group) = &tokens[pos - 1]
        && prev_group.delimiter() == Delimiter::Parenthesis
    {
        let prev_inner: Vec<TokenTree> = prev_group.stream().into_iter().collect();
        if matches!(prev_inner.first(), Some(TokenTree::Punct(p)) if p.as_char() == '*') {
            return prefix_looks_like_return_type(&tokens[..pos - 1]);
        }
    }
    false
}

fn prefix_looks_like_return_type(prefix: &[TokenTree]) -> bool {
    if prefix.is_empty() {
        return false;
    }
    let mut i = 0;
    while i < prefix.len() {
        match &prefix[i] {
            TokenTree::Ident(id) => {
                let s = id.to_string();
                if C_ATTRIBUTE_KEYWORDS.contains(&s.as_str())
                    && matches!(
                        prefix.get(i + 1),
                        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
                    )
                {
                    i += 2;
                    continue;
                }
                if CONTROL_FLOW_KEYWORDS.contains(&s.as_str()) || s == "goto" {
                    return false;
                }
            }
            TokenTree::Punct(p) => {
                let ch = p.as_char();
                if ch == '$'
                    && prefix.get(i + 1).is_some_and(|t| is_ident(t, "T"))
                    && matches!(
                        prefix.get(i + 2),
                        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
                    )
                {
                    i += 3;
                    continue;
                }
                if ch != '*' {
                    return false;
                }
            }
            TokenTree::Group(_) | TokenTree::Literal(_) => return false,
        }
        i += 1;
    }
    true
}

fn is_c_cast_group_in_slice(tokens: &[TokenTree], pos: usize, ctx: CTypeParenContext) -> bool {
    let Some(TokenTree::Group(group)) = tokens.get(pos) else {
        return false;
    };
    if group.delimiter() != Delimiter::Parenthesis {
        return false;
    }
    if pos > 0 {
        match (ctx, &tokens[pos - 1]) {
            (CTypeParenContext::CompoundLiteral, TokenTree::Ident(id)) => {
                if *id != "return" {
                    return false;
                }
            }
            (CTypeParenContext::CompoundLiteral, TokenTree::Punct(p)) => {
                if !matches!(
                    p.as_char(),
                    '=' | ','
                        | '?'
                        | ':'
                        | '&'
                        | '*'
                        | '+'
                        | '-'
                        | '!'
                        | '~'
                        | '|'
                        | '^'
                        | '<'
                        | '>'
                        | '/'
                        | '%'
                ) {
                    return false;
                }
            }
            (CTypeParenContext::CompoundLiteral, TokenTree::Group(prev)) => {
                if prev.delimiter() != Delimiter::Parenthesis
                    || !is_c_cast_group_in_slice(tokens, pos - 1, CTypeParenContext::Cast)
                {
                    return false;
                }
            }
            (CTypeParenContext::Cast, TokenTree::Ident(id)) => {
                let s = id.to_string();
                if C_NON_CALL_PARENS.contains(&s.as_str()) {
                    return false;
                }
                // Span-adjacent identifier before `(` (like `foo(int)`) is a call,
                // unless it is a keyword like `return` (`return(int)*p`).
                if !CONTROL_FLOW_KEYWORDS.contains(&s.as_str())
                    && is_spans_adjacent(&tokens[pos - 1], &tokens[pos])
                {
                    return false;
                }
            }
            (CTypeParenContext::Cast, TokenTree::Group(prev))
                if is_spans_adjacent(&tokens[pos - 1], &tokens[pos]) =>
            {
                // Allow chained casts `(void*)(int)*p`, reject `foo()(int)*2` and `arr[0](int)*2`.
                if prev.delimiter() != Delimiter::Parenthesis
                    || !is_c_cast_group_in_slice(tokens, pos - 1, CTypeParenContext::Cast)
                {
                    return false;
                }
            }
            (_, TokenTree::Literal(_)) => return false,
            (CTypeParenContext::Cast, _) => {}
        }
    }
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    if inner.is_empty() {
        return false;
    }
    looks_like_c_type_name(&inner, ctx)
}

fn looks_like_c_type_name(inner: &[TokenTree], ctx: CTypeParenContext) -> bool {
    // Reject expressions containing binary/statement operators at the top level.
    // Brackets (`[N]` / `[]`) are only valid in compound literal array types,
    // never in C-style unary casts (prevents `(arr[0])*n` misclassification).
    let mut i = 0;
    while i < inner.len() {
        match &inner[i] {
            TokenTree::Punct(p) => {
                let ch = p.as_char();
                if ch == '$'
                    && inner
                        .get(i + 1)
                        .is_some_and(|t| is_ident(t, "T") || is_ident(t, "N"))
                    && matches!(
                        inner.get(i + 2),
                        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
                    )
                {
                    i += 3;
                    continue;
                }
                if ch != '*' {
                    return false;
                }
            }
            TokenTree::Literal(_) => return false,
            TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => return false,
            TokenTree::Group(g)
                if ctx == CTypeParenContext::Cast && g.delimiter() == Delimiter::Bracket =>
            {
                return false;
            }
            _ => {}
        }
        i += 1;
    }

    // Starts with a known C type keyword/qualifier (`int`, `void`, `const`, `struct`, `size_t`, ...).
    if let Some(TokenTree::Ident(first)) = inner.first()
        && C_TYPE_KEYWORDS.contains(&first.to_string().as_str())
    {
        return true;
    }

    // Pointer type (`(Config*)`, `(MyType**)`, `($T(ty)*)`) or, for compound
    // literals only, array type (`(int[])`, `(point_t[2])`).
    if matches!(inner.last(), Some(TokenTree::Punct(p)) if p.as_char() == '*')
        || (ctx == CTypeParenContext::CompoundLiteral
            && matches!(
                inner.last(),
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Bracket
            ))
    {
        return true;
    }

    // Starts with `$T(...)`.
    if matches!(inner.first(), Some(TokenTree::Punct(p)) if p.as_char() == '$')
        && inner.get(1).is_some_and(|t| is_ident(t, "T"))
        && matches!(
            inner.get(2),
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
        )
    {
        return true;
    }

    // Compound literal typedef identifier (`(Point){...}`, `(point_t){...}`, `($N(ty)){...}`).
    if ctx == CTypeParenContext::CompoundLiteral
        && consume_ident_or_name_interp(inner, 0) == Some(inner.len())
    {
        return !matches!(
            &inner[0],
            TokenTree::Ident(id) if CONTROL_FLOW_KEYWORDS.contains(&id.to_string().as_str())
        );
    }

    false
}

/// Return the inclusive `(start, end)` token range of contiguous `*` tokens
/// containing `pos`.
fn contiguous_star_run(tokens: &[TokenTree], pos: usize) -> (usize, usize) {
    let mut start = pos;
    while start > 0
        && matches!(
            &tokens[start - 1],
            TokenTree::Punct(prev) if prev.as_char() == '*' && prev.spacing() == Spacing::Joint
        )
    {
        start -= 1;
    }
    let mut end = pos;
    while matches!(
        &tokens[end],
        TokenTree::Punct(cur) if cur.as_char() == '*' && cur.spacing() == Spacing::Joint
    ) && matches!(
        tokens.get(end + 1),
        Some(TokenTree::Punct(next)) if next.as_char() == '*'
    ) {
        end += 1;
    }
    (start, end)
}

fn is_postfix_star_continuation(
    tokens: &[TokenTree],
    annotations: &[TokenAnnotation],
    pos: usize,
    cur: &proc_macro2::Punct,
) -> bool {
    let is_compound_assign = cur.spacing() == Spacing::Joint
        && matches!(
            tokens.get(pos + 1),
            Some(TokenTree::Punct(next)) if next.as_char() == '='
        );
    if is_compound_assign {
        return false;
    }
    let (start, _) = contiguous_star_run(tokens, pos);
    start < pos && annotations.get(start) == Some(&TokenAnnotation::PostfixStar)
}

fn is_same_line_c_cast(tokens: &[TokenTree], cast_pos: usize, op_pos: usize) -> bool {
    is_c_cast_group_in_slice(tokens, cast_pos, CTypeParenContext::Cast)
        && tokens[cast_pos].span().end().line == tokens[op_pos].span().start().line
}

fn is_unary_cast_operator(tokens: &[TokenTree], pos: usize, p: &proc_macro2::Punct) -> bool {
    let ch = p.as_char();
    if ch == '*' {
        let (start, end) = contiguous_star_run(tokens, pos);
        if start == 0 || !is_same_line_c_cast(tokens, start - 1, start) {
            return false;
        }
        let is_compound_assign = matches!(&tokens[end], TokenTree::Punct(ep) if ep.spacing() == Spacing::Joint)
            && matches!(
                tokens.get(end + 1),
                Some(TokenTree::Punct(np)) if np.as_char() == '='
            );
        return !is_compound_assign
            && tokens
                .get(end + 1)
                .is_some_and(|next| is_spans_adjacent(&tokens[end], next));
    }

    // Prefix `++` / `--` after a C-style cast (`(int)++i`, `(int)--i`,
    // `(int) ++i`, `(int) --i`): match both punctuation tokens so the second
    // character becomes `PrefixOp` and suppresses the space before the operand.
    if matches!(ch, '+' | '-') {
        // First char of `++` / `--`.
        if p.spacing() == Spacing::Joint
            && let Some(TokenTree::Punct(second)) = tokens.get(pos + 1)
            && second.as_char() == ch
            && pos > 0
            && is_same_line_c_cast(tokens, pos - 1, pos)
        {
            let is_longer_punct = second.spacing() == Spacing::Joint
                && matches!(
                    tokens.get(pos + 2),
                    Some(TokenTree::Punct(after)) if after.as_char() == '=' || after.as_char() == ch
                );
            return !is_longer_punct
                && tokens
                    .get(pos + 2)
                    .is_some_and(|next| is_spans_adjacent(&tokens[pos + 1], next));
        }
        // Second char of `++` / `--`.
        if pos >= 2
            && matches!(
                &tokens[pos - 1],
                TokenTree::Punct(first) if first.as_char() == ch && first.spacing() == Spacing::Joint
            )
            && is_same_line_c_cast(tokens, pos - 2, pos - 1)
        {
            let is_longer_punct = p.spacing() == Spacing::Joint
                && matches!(
                    tokens.get(pos + 1),
                    Some(TokenTree::Punct(after)) if after.as_char() == '=' || after.as_char() == ch
                );
            return !is_longer_punct
                && tokens
                    .get(pos + 1)
                    .is_some_and(|next| is_spans_adjacent(&tokens[pos], next));
        }
    }

    if pos == 0 || !is_same_line_c_cast(tokens, pos - 1, pos) {
        return false;
    }
    let is_compound = p.spacing() == Spacing::Joint
        && matches!(
            tokens.get(pos + 1),
            Some(TokenTree::Punct(np))
                if matches!(
                    (ch, np.as_char()),
                    ('-' | '&' | '+', '=') | ('-', '>') | ('&', '&')
                )
        );
    !is_compound
        && tokens
            .get(pos + 1)
            .is_some_and(|next| is_spans_adjacent(&tokens[pos], next))
}

fn has_blank_line_or_multiline_inline_meta(inner: &[TokenTree]) -> bool {
    let mut prev_end_line: Option<usize> = None;
    for (idx, tt) in inner.iter().enumerate() {
        let start_line = tt.span().start().line;
        if let Some(prev_line) = prev_end_line {
            if start_line.saturating_sub(prev_line) > 1 {
                return true;
            }
            if start_line > prev_line
                && matches!(tt, TokenTree::Punct(p) if p.as_char() == '$')
                && inner
                    .get(idx + 1)
                    .is_some_and(|next| is_ident(next, "for") || is_ident(next, "if"))
            {
                return true;
            }
        }
        prev_end_line = Some(tt.span().end().line);
    }
    false
}
