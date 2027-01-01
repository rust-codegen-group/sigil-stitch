//! C++-owned delimiter, template-angle, braced-initializer, lambda, type
//! header, and spacing classification for `sigil_quote!(Cpp { ... })`.
//!
//! Operates strictly on proc-macro token trees so C++ syntax-aware grouping,
//! angle-bracket validation (distinguishing templates from comparisons),
//! tight C++11 braced-initializer spacing, designated-initializer `.field`
//! spacing, parameter-pack `...` spacing, C++ prefix keywords, preprocessor
//! directives, and aligned trailing comments stay target-owned without leaking
//! C++ rules into the shared renderer or generic macro walker.

use proc_macro2::{Delimiter, Group, Spacing, TokenTree};

use super::annotate::TokenAnnotation;
use super::spacing::LineSuffixPlan;
use super::util::{
    AngleGroupMatch, angle_group_has_explicit_newline, consume_ident_or_name_interp,
    consume_ident_or_name_interp_backwards, contains_explicit_soft_break, contains_semicolon,
    find_matching_generic_close, find_matching_generic_open, group_has_explicit_newline,
    is_arrow_gt_at, is_comma, is_ellipsis_start, is_ident, is_only_inline_comments,
    is_single_comma_for_loop, is_single_equals, is_spans_adjacent, skip_balanced_angles,
    skip_balanced_angles_backwards, starts_inline_comment, strip_trailing_inline_comments,
};
use crate::ir::{
    DelimitedLayout, DelimitedLoopLayout, LayoutEdgesPlan, LayoutForceBreak, LayoutPlan,
    LineSuffixBreakPolicy, LineSuffixWidthMode, LoopTrailingCommaCap, SingleItemTrailingComma,
    SingletonCommaPolicy, TrailingCommaPolicy,
};

/// Active C++ syntactic context threaded through `MacroSpacingPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CppContext {
    role: CppGroupRole,
    layout: bool,
    in_control_header: bool,
}

/// Syntactic role of a C++ delimited token region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CppGroupRole {
    Statement,
    CallArguments,
    FunctionParameters,
    TemplateParameters,
    TemplateArguments,
    BracedInitializer,
    ControlHeader,
    Parenthesized,
    Attribute,
    PreprocessorDirective,
    UnstructuredBrace,
}

const CPP_PREFIX_OP_KEYWORDS: &[&str] = &["co_return", "co_await", "co_yield", "delete", "new"];

const CPP_BLOCK_STMT_START_KEYWORDS: &[&str] = &[
    "break",
    "case",
    "class",
    "co_return",
    "continue",
    "default",
    "delete",
    "do",
    "enum",
    "for",
    "goto",
    "if",
    "namespace",
    "return",
    "struct",
    "switch",
    "throw",
    "try",
    "typedef",
    "union",
    "using",
    "while",
];

impl CppContext {
    pub(super) const fn statement() -> Self {
        Self {
            role: CppGroupRole::Statement,
            layout: false,
            in_control_header: false,
        }
    }

    pub(super) const fn control_header() -> Self {
        Self {
            role: CppGroupRole::Statement,
            layout: false,
            in_control_header: true,
        }
    }

    pub(super) const fn with_layout(mut self) -> Self {
        self.layout = true;
        self
    }

    pub(super) const fn break_after_comma(self) -> bool {
        self.layout && self.role.has_comma_items()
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

    pub(super) const fn after_punctuation(self, punctuation: char) -> Self {
        if punctuation == '#' && matches!(self.role, CppGroupRole::Statement) {
            Self {
                role: CppGroupRole::PreprocessorDirective,
                layout: self.layout,
                in_control_header: self.in_control_header,
            }
        } else {
            self
        }
    }

    pub(super) fn pads_inline_braces(self, group: &Group, inner: &[TokenTree]) -> bool {
        self.role == CppGroupRole::PreprocessorDirective
            && group.delimiter() == Delimiter::Brace
            && !inner.is_empty()
            && contains_semicolon(inner)
    }

    pub(super) fn enter_group(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
        inner: &[TokenTree],
    ) -> Self {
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
        // 1. Downgrade non-template `<`/`>` pairs (`MAX < LIMIT && FOO > BAR`,
        // `foo(ns::a < b, ns::c > d)`, `matrix[i][j]<limit && other>0`) so
        // comparison operators keep normal binary spacing.
        match annotation {
            TokenAnnotation::GenericOpen if !is_valid_cpp_angle_open(tokens, annotations, pos) => {
                return TokenAnnotation::Normal;
            }
            TokenAnnotation::GenericClose
                if !find_matching_generic_open(annotations, pos)
                    .is_some_and(|open| is_valid_cpp_angle_open(tokens, annotations, open)) =>
            {
                return TokenAnnotation::Normal;
            }
            _ => {}
        }

        let Some(TokenTree::Punct(p)) = tokens.get(pos) else {
            return annotation;
        };
        let ch = p.as_char();

        // Inheritance (`class D : public B`), enum underlying type
        // (`enum : uint8_t`, `enum class E : uint8_t`), and constructor
        // initializer (`Ctor() : Base()`) colons in control headers take
        // spaces on both sides, while `::`, `case ...:`, `default:`, and
        // single-ident labels (`outer:`) keep tight colons.
        let valid_header_colon_pos = pos >= 2 || (pos == 1 && is_ident(&tokens[0], "enum"));
        if ch == ':'
            && self.in_control_header
            && annotation == TokenAnnotation::Normal
            && valid_header_colon_pos
            && is_standalone_colon(tokens, pos)
            && !is_only_inline_comments(&tokens[pos + 1..])
            && !tokens
                .first()
                .is_some_and(|t| is_ident(t, "case") || is_ident(t, "default"))
        {
            return TokenAnnotation::DoubleColonOp;
        }

        // 2. Parameter pack / variadic ellipsis `...`:
        // - `fmt, ...` keeps space before the first `.` when separated by whitespace.
        // - `typename... Ts`, `class... Args`, `Args... args` keep space after `...`
        //   before the following identifier while `Ts...>`, `args...)`, `args...,`,
        //   and `sizeof...(Ts)` remain tight.
        if ch == '.' && annotation == TokenAnnotation::Normal {
            if is_ellipsis_start(tokens, pos) {
                if pos > 0 && !is_spans_adjacent(&tokens[pos - 1], &tokens[pos]) {
                    return TokenAnnotation::DotArg;
                }
                return annotation;
            }
            if is_ellipsis_end(tokens, pos) {
                let followed_by_adjacent_paren = matches!(
                    tokens.get(pos + 1),
                    Some(TokenTree::Group(g))
                        if g.delimiter() == Delimiter::Parenthesis
                            && is_spans_adjacent(&tokens[pos], &tokens[pos + 1])
                );
                if !followed_by_adjacent_paren {
                    return TokenAnnotation::DotArg;
                }
                return annotation;
            }
            // 3. Designated initializer `.field` after `,` (e.g. `{.a = 1, .b = 2}`).
            if self.role == CppGroupRole::BracedInitializer
                && is_designated_initializer_dot(tokens, pos)
            {
                return TokenAnnotation::PrefixOp;
            }
        }

        // 4. C++ prefix keywords (`co_return *ptr`, `co_return **pp`,
        // `co_await *task`, `co_yield *val`, `delete *ptr`, `delete **pp`,
        // `delete[] *ptr`, `new *ptr`) keep unary `*`/`&`/`-` attached.
        if matches!(ch, '*' | '&' | '-')
            && annotation == TokenAnnotation::Normal
            && !is_compound_assign(tokens, pos, p)
            && follows_cpp_prefix_keyword(tokens, pos)
        {
            return TokenAnnotation::PrefixOp;
        }

        // 5. Binary operators following a braced initializer (`Config{.a = 1} && ok`,
        // `Config{.a = 1} - other`, `Config{.a = 1} * 2`) are not prefix operators.
        if matches!(ch, '*' | '&' | '-') && annotation == TokenAnnotation::PrefixOp && pos > 0 {
            let after_brace = matches!(
                &tokens[pos - 1],
                TokenTree::Group(g) if g.delimiter() == Delimiter::Brace
            );
            let second_of_brace_logical_and = ch == '&'
                && p.spacing() == Spacing::Alone
                && pos >= 2
                && matches!(
                    &tokens[pos - 1],
                    TokenTree::Punct(prev_p)
                        if prev_p.as_char() == '&' && prev_p.spacing() == Spacing::Joint
                )
                && matches!(
                    &tokens[pos - 2],
                    TokenTree::Group(g) if g.delimiter() == Delimiter::Brace
                );
            if after_brace || second_of_brace_logical_and {
                return TokenAnnotation::Normal;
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
        if group.delimiter() == Delimiter::None
            || inner.is_empty()
            || !self.role.has_comma_items()
            || (self.role != CppGroupRole::BracedInitializer
                && group_has_explicit_newline(group, inner))
            || contains_explicit_soft_break(inner)
        {
            return None;
        }

        let effective = strip_trailing_inline_comments(inner);
        let explicit_comma = effective.last().is_some_and(is_comma);
        let force_break = if self.role == CppGroupRole::BracedInitializer && explicit_comma {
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

    pub(super) fn match_angle_group(
        self,
        tokens: &[TokenTree],
        annotations: &[TokenAnnotation],
        open_pos: usize,
    ) -> Option<AngleGroupMatch<Self>> {
        if matches!(
            self.role,
            CppGroupRole::Attribute | CppGroupRole::PreprocessorDirective
        ) || is_include_angle(tokens, open_pos)
            || !is_valid_cpp_angle_open(tokens, annotations, open_pos)
        {
            return None;
        }

        let close_pos = find_matching_generic_close(annotations, open_pos)?;
        let inner = &tokens[open_pos + 1..close_pos];
        if inner.is_empty()
            || angle_group_has_explicit_newline(tokens, open_pos, close_pos)
            || contains_explicit_soft_break(inner)
        {
            return None;
        }

        let role = if is_cpp_template_param_list(tokens, open_pos) {
            CppGroupRole::TemplateParameters
        } else {
            CppGroupRole::TemplateArguments
        };

        // Keep single template arguments attached to `<` and `>` (matching
        // `clang-format` for `std::vector<T>`, `std::optional<T>`,
        // `std::vector<std::tuple<A, B>>`, `static_cast<int>`).
        if role == CppGroupRole::TemplateArguments
            && !has_top_level_comma(inner)
            && !is_single_comma_for_loop(inner)
        {
            return None;
        }

        Some(AngleGroupMatch {
            close_pos,
            child_policy: Self {
                role,
                layout: self.layout,
                in_control_header: false,
            },
            layout: LayoutPlan::Delimited(DelimitedLayout {
                edges: LayoutEdgesPlan::Coupled,
                trailing_comma: TrailingCommaPolicy::Never,
                force_break: LayoutForceBreak::Automatic,
                delimited_loop: Some(DelimitedLoopLayout {
                    edges: LayoutEdgesPlan::Coupled,
                    singleton_comma: SingletonCommaPolicy::ForceBroken,
                    trailing_comma_cap: LoopTrailingCommaCap::Forbidden,
                    single_item_trailing: SingleItemTrailingComma::Never,
                }),
                flat_prefix: "<".to_owned(),
                flat_suffix: ">".to_owned(),
                broken_prefix: "<".to_owned(),
                broken_suffix: ">".to_owned(),
            }),
        })
    }
}

impl CppGroupRole {
    const fn has_comma_items(self) -> bool {
        matches!(
            self,
            Self::CallArguments
                | Self::FunctionParameters
                | Self::TemplateParameters
                | Self::TemplateArguments
                | Self::BracedInitializer
        )
    }
}

/// Return whether the `<` at `pos` takes a separating space before `<`
/// (`template <...>` and `#include <...>`).
pub(super) fn is_cpp_spaced_angle_open(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0 && (is_ident(&tokens[pos - 1], "template") || is_include_angle(tokens, pos))
}

/// Return whether the `{ ... }` brace group at `pos` in a C++ token stream
/// should attach tightly to its preceding type/declarator without a space
/// (`Config{...}`, `std::vector<int>{...}`, `int a[]{...}`, `int g[2][3]{...}`,
/// `int $N(name)[]{...}`, `$T(ty){...}`), matching `SpaceBeforeCpp11BracedList: false`.
pub(super) fn is_tight_cpp_brace(tokens: &[TokenTree], pos: usize, group: &Group) -> bool {
    if pos == 0 || group.delimiter() != Delimiter::Brace {
        return false;
    }
    let prefix = &tokens[..pos];
    if !is_cpp_braced_initializer(prefix, group, &tokens[pos + 1..]) {
        return false;
    }
    match &tokens[pos - 1] {
        TokenTree::Ident(id) => !matches!(
            id.to_string().as_str(),
            "return"
                | "co_return"
                | "co_yield"
                | "throw"
                | "else"
                | "do"
                | "try"
                | "case"
                | "default"
                | "class"
                | "struct"
                | "union"
                | "enum"
                | "namespace"
        ),
        TokenTree::Punct(p) => p.as_char() == '>' && !is_arrow_gt_at(tokens, pos - 1),
        TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket => {
            is_array_declarator_bracket(tokens, pos - 1)
        }
        TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis => {
            is_type_or_name_interp(tokens, pos)
        }
        _ => false,
    }
}

/// Return whether `group` preceded by `prefix_tokens` and followed by
/// `after_tokens` is a C++ braced initializer (`Config{.host = "a"}`,
/// `std::vector<int>{1, 2}`, `int a[]{1, 2}`, `int grid[2][3]{1, 2}`,
/// `int $N(name)[]{1, 2}`, `$T(ty){...}`, `{1, 2}`, `Config{.a = 1}.build()`)
/// rather than a control-flow, declaration, function, or lambda block.
pub(super) fn is_cpp_braced_initializer(
    prefix_tokens: &[TokenTree],
    group: &Group,
    after_tokens: &[TokenTree],
) -> bool {
    if group.delimiter() != Delimiter::Brace {
        return false;
    }
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    if contains_semicolon(&inner) || starts_with_cpp_block_stmt_keyword(&inner) {
        return false;
    }
    if is_cpp_declaration_or_block_prefix(prefix_tokens) {
        return false;
    }
    if after_tokens
        .first()
        .is_some_and(|t| is_ident(t, "else") || is_ident(t, "catch") || is_ident(t, "while"))
    {
        return false;
    }
    if prefix_tokens.is_empty() {
        return true;
    }
    match prefix_tokens.last().expect("non-empty") {
        TokenTree::Punct(p) => matches!(
            p.as_char(),
            '=' | ',' | '(' | ':' | '?' | '+' | '-' | '*' | '/' | '%' | '&' | '|' | '<' | '>' | '!'
        ),
        TokenTree::Ident(_) => true,
        TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket => {
            is_array_declarator_bracket(prefix_tokens, prefix_tokens.len() - 1)
        }
        TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis => {
            is_type_or_name_interp(prefix_tokens, prefix_tokens.len())
        }
        _ => false,
    }
}

/// Return whether `tokens` introduces a C++ lambda block header:
/// ordinary (`[&](int x)`), parameterless (`[&]`, `[&] mutable`, `[&] -> int`,
/// `[&] [[nodiscard]] mutable`, `[] static`), or C++20 templated
/// (`[&]<typename T>(T x)`, `[&]<typename T>(T x) -> T`).
pub(super) fn is_cpp_lambda_header(tokens: &[TokenTree]) -> bool {
    match_cpp_lambda_header(tokens, false)
}

/// Return whether `tokens` introduces a C++ type declaration block
/// (`class Foo { ... };`, `struct Point { ... };`, `struct alignas(16) A { ... };`,
/// `union U { ... };`, `enum class Color : uint8_t { ... };`,
/// `enum : uint8_t { ... };`, `template <typename T> struct Box<T> final : public Base`),
/// excluding C-style struct-returning functions (`struct Point make(int x)`) and
/// variable initializations (`struct Point p{1, 2}`, `struct ns::Point p{1, 2}`,
/// `struct Point p = {1, 2}`).
pub(super) fn is_cpp_type_declaration_header(tokens: &[TokenTree]) -> bool {
    let tokens = strip_trailing_inline_comments(tokens);
    let mut index = skip_cpp_decl_prefix(tokens);
    let Some(TokenTree::Ident(kw)) = tokens.get(index) else {
        return false;
    };
    let kw_str = kw.to_string();
    if !matches!(kw_str.as_str(), "class" | "struct" | "union" | "enum") {
        return false;
    }
    // Reject variable declarations with `=` (e.g. `struct Point p = {1, 2}`).
    for i in index + 1..tokens.len() {
        if is_single_equals(tokens, i) {
            return false;
        }
    }
    index += 1;
    if kw_str == "enum"
        && tokens
            .get(index)
            .is_some_and(|t| is_ident(t, "class") || is_ident(t, "struct"))
    {
        index += 1;
    }
    // Attributes `[[...]]` and `alignas(...)` may appear between the type keyword and name.
    index = skip_cpp_type_specifiers(tokens, index);
    // Anonymous `struct { ... }` / `enum { ... }` / `enum : uint8_t { ... }`.
    if index >= tokens.len() || (kw_str == "enum" && is_standalone_colon(tokens, index)) {
        return true;
    }
    // Consume optional leading `::` and qualified type name (`Point`, `ns::Point`, `$N(cls)`).
    if is_double_colon_at(tokens, index) {
        index += 2;
    }
    let Some(after_first) = consume_ident_or_name_interp(tokens, index) else {
        return false;
    };
    index = after_first;
    while is_double_colon_at(tokens, index) {
        let Some(after_seg) = consume_ident_or_name_interp(tokens, index + 2) else {
            return false;
        };
        index = after_seg;
    }
    // Optional template specialization `<...>`.
    if matches!(tokens.get(index), Some(TokenTree::Punct(p)) if p.as_char() == '<')
        && let Some(after_angles) = skip_balanced_angles(tokens, index)
    {
        index = after_angles;
    }
    if tokens.get(index).is_some_and(|t| is_ident(t, "final")) {
        index += 1;
    }
    // End of header or standalone `:` (inheritance / enum underlying type) -> type
    // declaration block. Another identifier (e.g. `struct ns::Point p{1, 2}` or
    // `struct Point make_point(int x)`) -> variable braced-init or function!
    index >= tokens.len() || is_standalone_colon(tokens, index)
}

/// Return whether `group` is a C++ attribute group `[[...]]`.
pub(super) fn is_cpp_attribute_group(group: &Group) -> bool {
    if group.delimiter() != Delimiter::Bracket {
        return false;
    }
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    inner.len() == 1
        && matches!(&inner[0], TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket)
}

fn classify_group_role(
    context: CppContext,
    tokens: &[TokenTree],
    pos: usize,
    group: &Group,
    annotation: TokenAnnotation,
    inner: &[TokenTree],
) -> CppGroupRole {
    if matches!(
        context.role,
        CppGroupRole::Attribute | CppGroupRole::PreprocessorDirective
    ) {
        return context.role;
    }
    match group.delimiter() {
        Delimiter::None => CppGroupRole::Parenthesized,
        Delimiter::Brace => {
            if is_cpp_braced_initializer(&tokens[..pos], group, &tokens[pos + 1..]) {
                CppGroupRole::BracedInitializer
            } else {
                CppGroupRole::UnstructuredBrace
            }
        }
        Delimiter::Bracket => {
            if is_cpp_attribute_group(group) {
                CppGroupRole::Attribute
            } else {
                CppGroupRole::Parenthesized
            }
        }
        Delimiter::Parenthesis => {
            if is_cpp_control_header_before(tokens, pos) {
                CppGroupRole::ControlHeader
            } else if is_cpp_function_parameter_group(tokens, pos, annotation, inner) {
                CppGroupRole::FunctionParameters
            } else if annotation == TokenAnnotation::CallOpen {
                CppGroupRole::CallArguments
            } else {
                CppGroupRole::Parenthesized
            }
        }
    }
}

fn is_cpp_control_header_before(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Ident(id)
                if matches!(
                    id.to_string().as_str(),
                    "for"
                        | "if"
                        | "while"
                        | "switch"
                        | "catch"
                        | "sizeof"
                        | "alignof"
                        | "alignas"
                        | "decltype"
                        | "noexcept"
                )
        )
}

fn is_cpp_function_parameter_group(
    tokens: &[TokenTree],
    pos: usize,
    annotation: TokenAnnotation,
    inner: &[TokenTree],
) -> bool {
    if pos == 0 || contains_semicolon(inner) {
        return false;
    }
    // Lambda parameters: `[&](int x)` or `[&]<typename T>(T x)`.
    if is_cpp_lambda_capture_bracket(tokens, pos - 1, true) {
        return true;
    }
    if matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == '>')
        && let Some(open) = skip_balanced_angles_backwards(tokens, pos - 1)
        && open > 0
        && is_cpp_lambda_capture_bracket(tokens, open - 1, true)
    {
        return true;
    }
    if annotation != TokenAnnotation::CallOpen {
        return false;
    }
    // Destructor: `~Name()` or `Class::~Name()`.
    if pos >= 2
        && matches!(&tokens[pos - 1], TokenTree::Ident(_))
        && matches!(&tokens[pos - 2], TokenTree::Punct(p) if p.as_char() == '~')
    {
        return true;
    }
    // Function/method declaration: `[qualifiers] ReturnType name(...)` with no `=` or
    // member access (`.` / `->`) immediately before the name.
    if pos >= 2 && matches!(&tokens[pos - 1], TokenTree::Ident(_)) {
        match &tokens[pos - 2] {
            TokenTree::Ident(prev) => {
                let s = prev.to_string();
                !matches!(
                    s.as_str(),
                    "return" | "co_return" | "co_await" | "co_yield" | "throw" | "new" | "delete"
                )
            }
            TokenTree::Punct(p) => matches!(p.as_char(), '*' | '&' | '>'),
            _ => false,
        }
    } else {
        false
    }
}

fn is_cpp_declaration_or_block_prefix(prefix: &[TokenTree]) -> bool {
    let effective = strip_trailing_inline_comments(prefix);
    if effective.is_empty() {
        return false;
    }

    // Trailing control-flow keywords `else`, `do`, `try`.
    if effective
        .last()
        .is_some_and(|t| is_ident(t, "else") || is_ident(t, "do") || is_ident(t, "try"))
    {
        return true;
    }

    // Trailing non-interpolation `(...)` group: function, method, constructor,
    // `if (...)`, `for (...)`, `while (...)`, `switch (...)`, `catch (...)`.
    if matches!(effective.last(), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis)
        && !is_type_or_name_interp(effective, effective.len())
    {
        return true;
    }

    // Lambda headers (ordinary, parameterless, attributed, static, templated):
    // `[&]`, `[&] [[nodiscard]] mutable`, `[] static`, `[&]<typename T>(T x) -> T`.
    if match_cpp_lambda_header(effective, true) {
        return true;
    }

    // Function / method / constructor trailing specifiers after `(...)`:
    // e.g. `void f() const {`, `void f() [[nodiscard]] {`, `int g() noexcept -> int {`,
    // `Hound(int x) : Base(x) {`.
    if has_function_header_before_trailing_specifiers(effective) {
        return true;
    }

    // Declaration blocks: `namespace`, `extern`, `class`, `struct`, `union`, `enum`.
    is_cpp_namespace_or_extern_header(effective) || is_cpp_type_declaration_header(effective)
}

fn is_cpp_lambda_capture_bracket(
    tokens: &[TokenTree],
    bracket_pos: usize,
    allow_expr_punct: bool,
) -> bool {
    let Some(TokenTree::Group(capture)) = tokens.get(bracket_pos) else {
        return false;
    };
    if capture.delimiter() != Delimiter::Bracket || is_cpp_attribute_group(capture) {
        return false;
    }
    if bracket_pos == 0 {
        return true;
    }
    if is_single_equals(tokens, bracket_pos - 1)
        || matches!(
            &tokens[bracket_pos - 1],
            TokenTree::Ident(id)
                if matches!(id.to_string().as_str(), "return" | "co_return" | "co_yield")
        )
    {
        return true;
    }
    if allow_expr_punct {
        return matches!(
            &tokens[bracket_pos - 1],
            TokenTree::Punct(p)
                if matches!(p.as_char(), ',' | '(' | '?' | ';')
                    || (p.as_char() == ':' && is_standalone_colon(tokens, bracket_pos - 1))
        );
    }
    false
}

fn match_cpp_lambda_header(tokens: &[TokenTree], allow_expr_punct: bool) -> bool {
    let effective = strip_trailing_inline_comments(tokens);
    for index in 0..effective.len() {
        if !is_cpp_lambda_capture_bracket(effective, index, allow_expr_punct) {
            continue;
        }
        let mut cursor = index + 1;
        // Optional C++20 template parameter list `<...>`.
        if matches!(effective.get(cursor), Some(TokenTree::Punct(p)) if p.as_char() == '<')
            && let Some(after_angles) = skip_balanced_angles(effective, cursor)
        {
            cursor = after_angles;
        }
        // Optional parameter list `(...)`.
        if matches!(
            effective.get(cursor),
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
        ) {
            cursor += 1;
        }
        // Remaining tokens may only be C++ lambda specifiers / trailing return type.
        if is_valid_lambda_trailer(&effective[cursor..]) {
            return true;
        }
    }
    false
}

fn is_valid_lambda_trailer(trailer: &[TokenTree]) -> bool {
    let mut index = 0;
    while index < trailer.len() {
        match &trailer[index] {
            TokenTree::Ident(id)
                if matches!(
                    id.to_string().as_str(),
                    "mutable" | "constexpr" | "consteval" | "static"
                ) =>
            {
                index += 1;
            }
            TokenTree::Ident(id) if *id == "noexcept" => {
                index += 1;
                if matches!(
                    trailer.get(index),
                    Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
                ) {
                    index += 1;
                }
            }
            TokenTree::Group(g) if is_cpp_attribute_group(g) => {
                index += 1;
            }
            TokenTree::Punct(p)
                if p.as_char() == '-'
                    && p.spacing() == Spacing::Joint
                    && matches!(
                        trailer.get(index + 1),
                        Some(TokenTree::Punct(gt)) if gt.as_char() == '>'
                    ) =>
            {
                return is_valid_trailing_return_type(&trailer[index + 2..]);
            }
            _ => return false,
        }
    }
    true
}

fn has_function_header_before_trailing_specifiers(tokens: &[TokenTree]) -> bool {
    // A function or constructor declaration never begins with a statement
    // expression keyword.
    if tokens.first().is_some_and(|t| {
        matches!(
            t,
            TokenTree::Ident(id)
                if matches!(
                    id.to_string().as_str(),
                    "return" | "co_return" | "co_yield" | "throw" | "delete" | "case"
                )
        )
    }) {
        return false;
    }

    let mut index = 0;
    while index < tokens.len() {
        match &tokens[index] {
            TokenTree::Ident(id) if *id == "operator" => {
                // Skip `operator` and its immediately following operator punctuation
                // or `()`/`[]` so `operator=`, `operator&&`, `operator->`, etc. do
                // not trigger the expression-operator rejection below.
                index += 1;
                if matches!(
                    tokens.get(index),
                    Some(TokenTree::Group(g))
                        if matches!(g.delimiter(), Delimiter::Parenthesis | Delimiter::Bracket)
                ) {
                    index += 1;
                    continue;
                }
                while let Some(TokenTree::Punct(p)) = tokens.get(index) {
                    let is_joint = p.spacing() == Spacing::Joint;
                    index += 1;
                    if !is_joint {
                        break;
                    }
                }
                continue;
            }
            TokenTree::Punct(p) if p.as_char() == '<' && !is_shift_or_le_lt(tokens, index, p) => {
                if let Some(after) = skip_balanced_angles(tokens, index) {
                    index = after;
                    continue;
                }
            }
            // Top-level assignment, ternary, comma, or logical connectives before
            // the parameter list prove this prefix is an expression, not a
            // function/constructor declaration header.
            TokenTree::Punct(p)
                if is_single_equals(tokens, index)
                    || matches!(p.as_char(), '?' | ',')
                    || (matches!(p.as_char(), '&' | '|')
                        && p.spacing() == Spacing::Joint
                        && matches!(
                            tokens.get(index + 1),
                            Some(TokenTree::Punct(n)) if n.as_char() == p.as_char()
                        )) =>
            {
                return false;
            }
            TokenTree::Group(g)
                if g.delimiter() == Delimiter::Parenthesis
                    && !is_type_or_name_interp(tokens, index + 1) =>
            {
                let rest = &tokens[index + 1..];
                if is_valid_function_trailer(rest) {
                    return true;
                }
            }
            _ => {}
        }
        index += 1;
    }
    false
}

fn is_valid_function_trailer(rest: &[TokenTree]) -> bool {
    if rest.is_empty() {
        return false;
    }
    let mut index = 0;
    while index < rest.len() {
        match &rest[index] {
            TokenTree::Ident(id) => match id.to_string().as_str() {
                "const" | "volatile" | "override" | "final" | "mutable" | "constexpr"
                | "consteval" | "static" => {
                    index += 1;
                }
                "noexcept" => {
                    index += 1;
                    if matches!(
                        rest.get(index),
                        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
                    ) {
                        index += 1;
                    }
                }
                "requires" => return index + 1 < rest.len(),
                _ => return false,
            },
            TokenTree::Group(g) if is_cpp_attribute_group(g) => {
                index += 1;
            }
            TokenTree::Punct(p) => match p.as_char() {
                '&' => {
                    // C++ ref-qualifier (`&` or `&&`): valid only if any remaining
                    // tokens are themselves valid function trailers (not an operand
                    // like `ready() && Config{.a = 1}`).
                    if p.spacing() == Spacing::Joint
                        && matches!(rest.get(index + 1), Some(TokenTree::Punct(n)) if n.as_char() == '&')
                    {
                        index += 2;
                    } else {
                        index += 1;
                    }
                }
                '-' if p.spacing() == Spacing::Joint
                    && matches!(rest.get(index + 1), Some(TokenTree::Punct(gt)) if gt.as_char() == '>') =>
                {
                    return is_valid_trailing_return_type(&rest[index + 2..]);
                }
                ':' if is_standalone_colon(rest, index) => {
                    // Constructor initializer list `: Base(x), field_{y}`: the final
                    // initializer before the constructor body `{` ends with `(...)`,
                    // `{...}`, or `...` (pack expansion), never a bare identifier
                    // (which is either a member brace-init `Ctor() : field_{x}` or
                    // a ternary `cond ? a() : Config{...}`).
                    let init_list = &rest[index + 1..];
                    return match init_list.last() {
                        Some(TokenTree::Group(g)) => {
                            matches!(g.delimiter(), Delimiter::Parenthesis | Delimiter::Brace)
                        }
                        Some(TokenTree::Punct(dot)) if dot.as_char() == '.' => {
                            init_list.len() >= 3 && is_ellipsis_end(init_list, init_list.len() - 1)
                        }
                        _ => false,
                    };
                }
                _ => return false,
            },
            _ => return false,
        }
    }
    true
}

fn is_valid_trailing_return_type(tokens: &[TokenTree]) -> bool {
    if tokens.is_empty() {
        return false;
    }
    let mut index = 0;
    while index < tokens.len() {
        match &tokens[index] {
            TokenTree::Ident(_) => index += 1,
            TokenTree::Group(g)
                if matches!(g.delimiter(), Delimiter::Parenthesis | Delimiter::Bracket) =>
            {
                index += 1;
            }
            TokenTree::Punct(p) => match p.as_char() {
                ':' if is_double_colon_at(tokens, index) => index += 2,
                '<' => {
                    let Some(after) = skip_balanced_angles(tokens, index) else {
                        return false;
                    };
                    index = after;
                }
                '*' | '$' => index += 1,
                '&' => {
                    if p.spacing() == Spacing::Joint
                        && matches!(tokens.get(index + 1), Some(TokenTree::Punct(n)) if n.as_char() == '&')
                    {
                        index += 2;
                    } else {
                        index += 1;
                    }
                    // After `&`/`&&` in a return type, only qualifiers/attributes/end may follow.
                    if tokens.get(index).is_some_and(|next| {
                        !matches!(
                            next,
                            TokenTree::Ident(id)
                                if matches!(
                                    id.to_string().as_str(),
                                    "const" | "volatile" | "override" | "final"
                                )
                        ) && !matches!(next, TokenTree::Group(g) if is_cpp_attribute_group(g))
                    }) {
                        return false;
                    }
                }
                _ => return false,
            },
            _ => return false,
        }
    }
    true
}

fn skip_cpp_decl_prefix(tokens: &[TokenTree]) -> usize {
    let mut index = 0;
    if tokens.get(index).is_some_and(|t| is_ident(t, "template")) {
        index += 1;
        if matches!(tokens.get(index), Some(TokenTree::Punct(p)) if p.as_char() == '<')
            && let Some(after) = skip_balanced_angles(tokens, index)
        {
            index = after;
        }
    }
    while tokens.get(index).is_some_and(|t| {
        matches!(t, TokenTree::Group(g) if is_cpp_attribute_group(g))
            || is_ident(t, "export")
            || is_ident(t, "inline")
            || is_ident(t, "typedef")
    }) {
        index += 1;
    }
    index
}

fn skip_cpp_type_specifiers(tokens: &[TokenTree], mut index: usize) -> usize {
    loop {
        if matches!(tokens.get(index), Some(TokenTree::Group(g)) if is_cpp_attribute_group(g)) {
            index += 1;
        } else if tokens.get(index).is_some_and(|t| is_ident(t, "alignas"))
            && matches!(
                tokens.get(index + 1),
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
            )
        {
            index += 2;
        } else {
            break;
        }
    }
    index
}

fn is_cpp_namespace_or_extern_header(tokens: &[TokenTree]) -> bool {
    let index = skip_cpp_decl_prefix(tokens);
    tokens
        .get(index)
        .is_some_and(|t| is_ident(t, "namespace") || is_ident(t, "extern"))
}

fn bracket_chain_head(tokens: &[TokenTree], mut bracket_pos: usize) -> usize {
    while bracket_pos > 0
        && matches!(
            &tokens[bracket_pos - 1],
            TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket
        )
    {
        bracket_pos -= 1;
    }
    bracket_pos
}

fn is_array_declarator_bracket(tokens: &[TokenTree], bracket_pos: usize) -> bool {
    let head = bracket_chain_head(tokens, bracket_pos);
    let Some(base_start) = consume_ident_or_name_interp_backwards(tokens, head) else {
        return false;
    };
    !matches!(
        &tokens[base_start],
        TokenTree::Ident(id)
            if matches!(
                id.to_string().as_str(),
                "return" | "co_return" | "co_yield" | "throw" | "case" | "else" | "do" | "try"
            )
    )
}

fn is_type_or_name_interp(tokens: &[TokenTree], end: usize) -> bool {
    end >= 3
        && matches!(&tokens[end - 1], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
        && tokens
            .get(end - 2)
            .is_some_and(|t| is_ident(t, "T") || is_ident(t, "N"))
        && matches!(&tokens[end - 3], TokenTree::Punct(p) if p.as_char() == '$')
}

fn starts_with_cpp_block_stmt_keyword(inner: &[TokenTree]) -> bool {
    matches!(
        inner.first(),
        Some(TokenTree::Ident(id)) if CPP_BLOCK_STMT_START_KEYWORDS.contains(&id.to_string().as_str())
    )
}

fn is_include_angle(tokens: &[TokenTree], open_pos: usize) -> bool {
    open_pos >= 2
        && matches!(&tokens[open_pos - 2], TokenTree::Punct(p) if p.as_char() == '#')
        && is_ident(&tokens[open_pos - 1], "include")
}

fn is_cpp_template_param_list(tokens: &[TokenTree], open_pos: usize) -> bool {
    if open_pos == 0 {
        return false;
    }
    is_ident(&tokens[open_pos - 1], "template")
        || is_cpp_lambda_capture_bracket(tokens, open_pos - 1, true)
}

fn is_valid_cpp_angle_open(
    tokens: &[TokenTree],
    annotations: &[TokenAnnotation],
    open_pos: usize,
) -> bool {
    if annotations.get(open_pos) != Some(&TokenAnnotation::GenericOpen) {
        return false;
    }
    let Some(close_pos) = find_matching_generic_close(annotations, open_pos) else {
        return false;
    };
    if is_include_angle(tokens, open_pos) || is_cpp_template_param_list(tokens, open_pos) {
        return true;
    }
    // A bracket group before `<` is only valid as a C++20 templated lambda
    // capture (handled above), never as an array subscript (`matrix[i][j]<limit`).
    if open_pos == 0
        || matches!(
            &tokens[open_pos - 1],
            TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket
        )
    {
        return false;
    }
    // Outside `template <...>` and `#include <...>`, reject comparison bodies
    // (`MAX < LIMIT && FOO > BAR`, `A<B << 1 && C > D`, `ns::a < b ? y : z > w`)
    // and require `<` to either be span-adjacent (`std::vector<int>`, `Pair<A, B>`,
    // `static_cast<int>`) or follow a qualified path whose angle brackets hug
    // their interior (`std::map <int, int>`, not `foo(ns::a < b, ns::c > d)`).
    let inner = &tokens[open_pos + 1..close_pos];
    if contains_top_level_comparison_operator(inner) {
        return false;
    }
    if is_spans_adjacent(&tokens[open_pos - 1], &tokens[open_pos]) {
        return true;
    }
    let qualified_callee =
        open_pos >= 2 && annotations[open_pos - 2] == TokenAnnotation::PathSepComplete;
    qualified_callee
        && !inner.is_empty()
        && is_spans_adjacent(&tokens[open_pos], &tokens[open_pos + 1])
        && is_spans_adjacent(&tokens[close_pos - 1], &tokens[close_pos])
}

fn is_shift_or_le_lt(tokens: &[TokenTree], index: usize, p: &proc_macro2::Punct) -> bool {
    let next_is_lt_or_eq = p.spacing() == Spacing::Joint
        && matches!(
            tokens.get(index + 1),
            Some(TokenTree::Punct(next)) if matches!(next.as_char(), '<' | '=')
        );
    let prev_is_joint_lt = index > 0
        && matches!(
            &tokens[index - 1],
            TokenTree::Punct(prev) if prev.as_char() == '<' && prev.spacing() == Spacing::Joint
        );
    next_is_lt_or_eq || prev_is_joint_lt
}

fn is_non_closing_gt(tokens: &[TokenTree], index: usize, p: &proc_macro2::Punct) -> bool {
    let next_is_eq = p.spacing() == Spacing::Joint
        && matches!(
            tokens.get(index + 1),
            Some(TokenTree::Punct(next)) if next.as_char() == '='
        );
    let prev_is_spaceship = index >= 2
        && matches!(
            &tokens[index - 2],
            TokenTree::Punct(lt) if lt.as_char() == '<' && lt.spacing() == Spacing::Joint
        )
        && matches!(
            &tokens[index - 1],
            TokenTree::Punct(eq) if eq.as_char() == '=' && eq.spacing() == Spacing::Joint
        );
    is_arrow_gt_at(tokens, index) || next_is_eq || prev_is_spaceship
}

fn any_at_top_angle_depth(
    tokens: &[TokenTree],
    mut predicate: impl FnMut(usize, &TokenTree) -> bool,
) -> bool {
    let mut angle_depth = 0usize;
    for (index, token) in tokens.iter().enumerate() {
        if let TokenTree::Punct(p) = token {
            match p.as_char() {
                '<' if !is_shift_or_le_lt(tokens, index, p) => {
                    angle_depth += 1;
                    continue;
                }
                '>' if angle_depth > 0 && !is_non_closing_gt(tokens, index, p) => {
                    angle_depth -= 1;
                    continue;
                }
                _ => {}
            }
        }
        if angle_depth == 0 && predicate(index, token) {
            return true;
        }
    }
    false
}

fn contains_top_level_comparison_operator(tokens: &[TokenTree]) -> bool {
    let mut saw_question = false;
    any_at_top_angle_depth(tokens, |index, token| {
        let TokenTree::Punct(p) = token else {
            return false;
        };
        match p.as_char() {
            ';' => true,
            '?' => {
                saw_question = true;
                false
            }
            ':' if saw_question && is_standalone_colon(tokens, index) => true,
            '&' | '|'
                if p.spacing() == Spacing::Joint
                    && matches!(
                        tokens.get(index + 1),
                        Some(TokenTree::Punct(next)) if next.as_char() == p.as_char()
                    ) =>
            {
                true
            }
            _ => false,
        }
    })
}

fn has_top_level_comma(tokens: &[TokenTree]) -> bool {
    any_at_top_angle_depth(tokens, |_, token| is_comma(token))
}

fn is_double_colon_at(tokens: &[TokenTree], pos: usize) -> bool {
    matches!(
        (tokens.get(pos), tokens.get(pos + 1)),
        (Some(TokenTree::Punct(first)), Some(TokenTree::Punct(second)))
            if first.as_char() == ':'
                && first.spacing() == Spacing::Joint
                && second.as_char() == ':'
    )
}

fn is_standalone_colon(tokens: &[TokenTree], pos: usize) -> bool {
    let Some(TokenTree::Punct(p)) = tokens.get(pos) else {
        return false;
    };
    if p.as_char() != ':' {
        return false;
    }
    let next_is_colon = p.spacing() == Spacing::Joint
        && matches!(tokens.get(pos + 1), Some(TokenTree::Punct(n)) if n.as_char() == ':');
    let prev_is_joint_colon = pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Punct(prev) if prev.as_char() == ':' && prev.spacing() == Spacing::Joint
        );
    !next_is_colon && !prev_is_joint_colon
}

fn follows_cpp_prefix_keyword(tokens: &[TokenTree], pos: usize) -> bool {
    let mut head = pos;
    // Walk backwards past chained unary dereferences (`delete **pp`, `co_return **pp`).
    while head > 0
        && matches!(&tokens[head - 1], TokenTree::Punct(prev_p) if prev_p.as_char() == '*')
    {
        head -= 1;
    }
    if head == 0 {
        return false;
    }
    // `delete[] *ptr` / `delete[] **pp`.
    if head >= 2
        && matches!(
            &tokens[head - 1],
            TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket && g.stream().is_empty()
        )
        && is_ident(&tokens[head - 2], "delete")
    {
        return true;
    }
    matches!(
        &tokens[head - 1],
        TokenTree::Ident(prev_id) if CPP_PREFIX_OP_KEYWORDS.contains(&prev_id.to_string().as_str())
    )
}

fn is_ellipsis_end(tokens: &[TokenTree], pos: usize) -> bool {
    pos >= 2 && is_ellipsis_start(tokens, pos - 2)
}

fn is_designated_initializer_dot(tokens: &[TokenTree], pos: usize) -> bool {
    let Some(TokenTree::Punct(p)) = tokens.get(pos) else {
        return false;
    };
    if p.as_char() != '.' {
        return false;
    }
    let mut prev_pos = pos;
    while prev_pos >= 3 && starts_inline_comment(tokens, prev_pos - 3) {
        prev_pos -= 3;
    }
    let at_item_start = prev_pos == 0 || is_comma(&tokens[prev_pos - 1]);
    if !at_item_start {
        return false;
    }
    (p.spacing() == Spacing::Alone && matches!(tokens.get(pos + 1), Some(TokenTree::Ident(_))))
        || (matches!(tokens.get(pos + 1), Some(TokenTree::Punct(d)) if d.as_char() == '$')
            && tokens.get(pos + 2).is_some_and(|t| is_ident(t, "N")))
}

fn is_compound_assign(tokens: &[TokenTree], pos: usize, p: &proc_macro2::Punct) -> bool {
    p.spacing() == Spacing::Joint
        && matches!(
            tokens.get(pos + 1),
            Some(TokenTree::Punct(next)) if next.as_char() == '='
        )
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use proc_macro2::{Delimiter, Group, TokenStream, TokenTree};

    use super::*;
    use crate::parse::{MacroLang, parse_input};

    fn toks(source: &str) -> Vec<TokenTree> {
        TokenStream::from_str(source)
            .expect("valid tokens")
            .into_iter()
            .collect()
    }

    #[test]
    fn cpp_groups_helper_boundaries_and_declaration_headers() {
        let ctx = CppContext::statement();
        let ident = toks("foo");
        assert_eq!(
            ctx.annotate_punctuation(&ident, &[], 0, TokenAnnotation::Normal),
            TokenAnnotation::Normal
        );
        assert!(!is_designated_initializer_dot(&ident, 0));
        assert!(!is_cpp_template_param_list(&ident, 0));
        assert!(!is_valid_cpp_angle_open(
            &ident,
            &[TokenAnnotation::Normal],
            0
        ));

        let paren = Group::new(Delimiter::Parenthesis, TokenStream::new());
        assert!(!is_tight_cpp_brace(&ident, 0, &paren));
        assert!(!is_cpp_braced_initializer(&ident, &paren, &[]));
        assert!(!is_cpp_attribute_group(&paren));

        let none_group = Group::new(Delimiter::None, TokenStream::new());
        let entered = ctx.enter_group(&ident, 0, &none_group, TokenAnnotation::Normal, &[]);
        assert_eq!(entered.role, CppGroupRole::Parenthesized);

        // Brace after an operator/group-close and bare nested `{1, 2}`.
        let nested = toks("{{1, 2}}");
        let TokenTree::Group(outer_brace) = &nested[0] else {
            panic!("expected brace");
        };
        let outer_inner: Vec<TokenTree> = outer_brace.stream().into_iter().collect();
        let TokenTree::Group(inner_brace) = &outer_inner[0] else {
            panic!("expected inner brace");
        };
        assert!(!is_tight_cpp_brace(&outer_inner, 0, inner_brace));
        assert!(is_cpp_braced_initializer(&[], inner_brace, &[]));

        let empty_brace = Group::new(Delimiter::Brace, TokenStream::new());
        // Exercise `is_cpp_braced_initializer` rejection of every C++ block header form
        // when the brace body itself contains no semicolons.
        for block_prefix in [
            "else",
            "void f() const",
            "void f() &",
            "void f() &&",
            "void f() noexcept",
            "void f() noexcept(true)",
            "void f() [[nodiscard]]",
            "void f() requires true",
            "template <typename T> void f(T x) const",
            "auto f() -> int",
            "auto f() -> decltype(auto)",
            "auto f() -> const std::vector<int>&",
            "auto f() -> T& const",
            "auto f() -> T&& const",
            "Foo operator+(const Foo& rhs) const",
            "Foo operator==(const Foo& rhs) const",
            "Foo operator()() const",
            "Hound(int x) : Base(x)",
            "Hound(int x) : Base(x)...",
            "auto f = [&]<typename T>(T x) mutable",
            "auto f = [&] noexcept(true) -> int",
            "auto f = [&] [[nodiscard]] mutable",
            "auto f = [] static",
            "a, [&] mutable",
            "cond ? [&]",
            "return [&]",
            "co_yield [&]",
            "template <typename T> struct Box<T> final : public ns::Base",
            "struct alignas(16) Aligned",
            "struct ::ns::Point",
            "enum : uint8_t",
            "class $N(cls) : public ns::Base",
            "typedef struct",
        ] {
            let prefix = toks(block_prefix);
            assert!(
                !is_cpp_braced_initializer(&prefix, &empty_brace, &[]),
                "should not classify `{block_prefix} {{}}` as braced initializer"
            );
        }

        // Expression prefixes before braced initializers MUST classify as BracedInitializer.
        for init_prefix in [
            "auto x = ready() && Config",
            "auto x = ready() & Config",
            "auto x = cond ? make_a() : Config",
            "auto x = get_ptr()->val + Config",
            "return get_ptr()->val + Config",
            "ready() && Config",
            "struct ns::Point p",
            "int grid[2][3]",
            "int $N(name)[]",
            "Hound(int x) : member_",
        ] {
            let prefix = toks(init_prefix);
            assert!(
                is_cpp_braced_initializer(&prefix, &empty_brace, &[]),
                "should classify `{init_prefix} {{}}` as braced initializer"
            );
        }

        assert!(contains_top_level_comparison_operator(&toks("a; b")));
        assert!(contains_top_level_comparison_operator(&toks("B << 1 && C")));
        assert!(contains_top_level_comparison_operator(&toks("b ? y : z")));
        assert!(has_top_level_comma(&toks("A << 1, int")));
        assert!(has_top_level_comma(&toks("A >= 0, int")));
        assert!(has_top_level_comma(&toks("A <=> B, int")));
        assert!(has_top_level_comma(&toks("Inner<A >= 0>, int")));
        assert!(has_top_level_comma(&toks("Inner<A <=> B>, int")));
        assert!(!is_designated_initializer_dot(&toks(","), 0));
        assert!(is_designated_initializer_dot(
            &toks(".a = 1, $comment(\"c\") .b = 2"),
            8
        ));
        assert!(!is_array_declarator_bracket(&toks("(p)[0]"), 1));
        assert!(!is_valid_function_trailer(&[]));
        assert!(!is_valid_trailing_return_type(&[]));
        assert!(!is_valid_trailing_return_type(&toks("val + Config")));
        assert!(!is_valid_trailing_return_type(&toks("flag && Config")));
        assert!(!is_valid_trailing_return_type(&toks("Foo<int")));
        assert!(!is_valid_trailing_return_type(&toks("123")));
        assert!(!is_standalone_colon(&toks("foo"), 0));
        assert!(!is_cpp_type_declaration_header(&toks("struct ns::")));
        assert!(is_cpp_type_declaration_header(&toks(
            "struct alignas(16) Aligned"
        )));
        assert!(!follows_cpp_prefix_keyword(&toks("*ptr"), 0));

        // Direct check that multiline non-BracedInitializer call arguments bail out of layout_spec.
        let multiline_call = toks("call(\n    a,\n    b\n)");
        let TokenTree::Group(call_group) = &multiline_call[1] else {
            panic!("expected call paren group");
        };
        let call_inner: Vec<TokenTree> = call_group.stream().into_iter().collect();
        let call_ctx = ctx.enter_group(
            &multiline_call,
            1,
            call_group,
            TokenAnnotation::CallOpen,
            &call_inner,
        );
        assert!(
            call_ctx
                .layout_spec(call_group, &call_inner, "(", ")")
                .is_none()
        );

        // Exercise `is_tight_cpp_brace` false path for literal token before `{`.
        let lit_brace = toks("1 {1}");
        if let TokenTree::Group(lb) = &lit_brace[1] {
            assert!(!is_tight_cpp_brace(&lit_brace, 1, lb));
        }

        // Direct exercise of `parse_input` across C++ control headers, trailing specifiers,
        // inheritance colons, anonymous enums, `alignas`, lambdas, and braced initializers.
        for src in [
            "Cpp { namespace api { extern \"C\" { void c_entry(); } } }",
            "Cpp { template <typename T> struct Box<T> final : public ns::Base { T v; }; }",
            "Cpp { struct alignas(16) Aligned { int x; }; }",
            "Cpp { struct alignas(16) Empty {}; }",
            "Cpp { enum : uint8_t { A, B }; }",
            "Cpp { class $N(cls) : public ns::Base { int x; }; }",
            "Cpp { typedef struct { int raw; }; }",
            "Cpp { struct ns::Point p{1, 2}; }",
            "Cpp { void f() const { return; } }",
            "Cpp { void f() & { return; } }",
            "Cpp { void f() && { return; } }",
            "Cpp { auto f() -> int { return 0; } }",
            "Cpp { Hound(int x) : Base(x) { work(x); } }",
            "Cpp { auto f = [&]<typename T>(T x) mutable { return x; }; }",
            "Cpp { auto f = [&] [[nodiscard]] mutable {}; }",
            "Cpp { auto f = [] static {}; }",
            "Cpp { co_yield [&] { return 1; }; }",
            "Cpp { auto match = [&](int x) { return x + 1; }; }",
            "Cpp { auto cfg = Config{.$N(a) = 1, .$N(b) = 2}; }",
            "Cpp { auto x = ready() && Config{.a = 1}; }",
            "Cpp { auto x = cond ? make_a() : Config{.a = 1}; }",
            "Cpp { auto x = get_ptr()->val + Config{.a = 1}; }",
            "Cpp { int grid[2][3]{1, 2, 3}; }",
            "Cpp { int $N(name)[]{1, 2, 3}; }",
            "Cpp { if (matrix[i][j]<limit && other>0) { a(); } }",
            "Cpp { foo(ns::a < b, ns::c > d); }",
            "Cpp { auto x = ns::a < b ? y : z > w; }",
            "Cpp { delete **pp; co_return **pp; delete[] *ptr; }",
            "Cpp { switch (n) { case 1: { break; } case Color::Red: { break; } } }",
            "Cpp { #define ASSIGN_PAIR(a, b) a = 1; b = 2\n }",
            "Cpp { #define DO_STEP(x) do { step(x); } while (0)\n }",
            "Cpp { struct Point { int x; } $comment(\"note\"); }",
            "Cpp { if (ok) { a(); } else { b(); } }",
            "Cpp { try { a(); } catch (...) { b(); } }",
            "Cpp { auto x = (1 + 2) foo(a); }",
            "Cpp { auto x = {{1, 2}}; }",
            "Cpp { auto y = -x; }",
            "Cpp { auto m = a < b; }",
        ] {
            let input = TokenStream::from_str(src).unwrap();
            assert!(parse_input(input).is_ok(), "failed on {src}");
        }
        assert!(MacroLang::Cpp.is_cpp());
    }
}
