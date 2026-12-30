//! TypeScript-owned delimiter, angle-generic, and type-alias classification
//! for `sigil_quote!(TypeScript { ... })`.
//!
//! Operates strictly on proc-macro token trees so syntax-aware grouping and
//! trailing-comma limits stay target-owned without leaking TypeScript rules
//! into the shared renderer or generic macro walker.

use proc_macro2::{Delimiter, Group, Spacing, TokenTree};

use super::annotate::TokenAnnotation;
use super::recovery::combine;
use super::rust_interpolation::{parse_expr, parse_string_expr};
use super::spacing::MacroSpacingPolicy;
use super::util::{
    group_has_explicit_newline, is_comma, is_ident, is_js_var_decl_keyword,
    is_only_inline_comments, is_single_equals, strip_trailing_inline_comments,
};
use crate::ir::{
    DelimitedLayout, DelimitedLoopLayout, FormattedCode, LayoutEdgesPlan, LayoutForceBreak,
    LayoutPlan, LineSuffixBreakPolicy, LineSuffixWidthMode, LoopTrailingCommaCap, QuoteArg,
    SingleItemTrailingComma, SingletonCommaPolicy, TrailingCommaPolicy,
};

/// Active TypeScript syntactic context threaded through `MacroSpacingPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TypeScriptContext {
    role: TypeScriptGroupRole,
    layout: bool,
    in_control_header: bool,
}

/// Syntactic role of a TypeScript delimited token region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TypeScriptGroupRole {
    Statement,
    CallArguments,
    FunctionParameters,
    TypeParameters,
    TypeArguments,
    ObjectLiteral,
    ObjectDestructuring,
    ArrayLiteral,
    ArrayDestructuring,
    ControlHeader,
    Parenthesized,
    /// Conservative fallback for brace groups that are not provably object
    /// literals or destructuring patterns (type literals, mapped types, block bodies).
    UnstructuredBrace,
}

/// Matched TypeScript `<...>` generic span with its child policy and layout plan.
pub(super) struct AngleGroupMatch {
    pub(super) close_pos: usize,
    pub(super) child_policy: TypeScriptContext,
    pub(super) layout: LayoutPlan,
}

/// Matched `[export] [declare] type Name[<...>] = $T(expr) [$comment(...)]*` statement.
struct TypeAliasRhsMatch<'a> {
    lhs_end: usize,
    type_group: &'a Group,
    trailing_start: usize,
}

impl TypeScriptContext {
    pub(super) const fn statement() -> Self {
        Self {
            role: TypeScriptGroupRole::Statement,
            layout: false,
            in_control_header: false,
        }
    }

    pub(super) const fn control_header() -> Self {
        Self {
            role: TypeScriptGroupRole::Statement,
            layout: false,
            in_control_header: true,
        }
    }

    pub(super) const fn with_layout(mut self) -> Self {
        self.layout = true;
        self
    }

    pub(super) const fn in_layout(self) -> bool {
        self.layout
    }

    const fn is_statement_root(self) -> bool {
        matches!(self.role, TypeScriptGroupRole::Statement)
            && !self.layout
            && !self.in_control_header
    }

    pub(super) const fn is_object_like(self) -> bool {
        matches!(
            self.role,
            TypeScriptGroupRole::ObjectLiteral | TypeScriptGroupRole::ObjectDestructuring
        )
    }

    pub(super) const fn break_after_comma(self) -> bool {
        self.layout && self.role.has_comma_items()
    }

    pub(super) fn enter_group(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
        inner: &[TokenTree],
    ) -> Self {
        let role = classify_group_role(
            self.role,
            self.in_control_header,
            tokens,
            pos,
            group,
            annotation,
            inner,
        );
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
        // Downgrade non-generic `<`/`>` pairs (e.g., `Alpha < Beta`,
        // `foo(Alpha < Beta, Gamma > Delta)`, `Alpha < 10 ? true : Beta > 20`)
        // so `annotate_tokens`'s uppercase generic heuristic does not drop
        // comparison spaces.
        match annotation {
            TokenAnnotation::GenericOpen if !is_valid_ts_generic_open(tokens, annotations, pos) => {
                return TokenAnnotation::Normal;
            }
            TokenAnnotation::GenericClose
                if !find_matching_generic_open(annotations, pos)
                    .is_some_and(|open| is_valid_ts_generic_open(tokens, annotations, open)) =>
            {
                return TokenAnnotation::Normal;
            }
            _ => {}
        }
        // Keep TypeScript generator declarations tight (`function* gen()`).
        if matches!(&tokens[pos], TokenTree::Punct(p) if p.as_char() == '*')
            && pos > 0
            && is_ident(&tokens[pos - 1], "function")
        {
            return TokenAnnotation::PostfixStar;
        }
        // Keep a space before `...` spread/rest after `,`, `=`, or `:` even
        // outside layout groups (e.g., explicit multiline destructuring).
        if annotation == TokenAnnotation::Normal
            && pos > 0
            && is_spread_start(tokens, pos)
            && matches!(
                &tokens[pos - 1],
                TokenTree::Punct(prev) if matches!(prev.as_char(), ',' | '=' | ':')
            )
        {
            return TokenAnnotation::DotArg;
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
            || group_has_explicit_newline(group, inner)
            || contains_explicit_soft_break(inner)
        {
            return None;
        }

        if self.role == TypeScriptGroupRole::CallArguments && is_single_huggable_argument(inner) {
            return Some(LayoutPlan::HuggingChoice {
                open: open.to_owned(),
                close: close.to_owned(),
            });
        }

        let effective = strip_trailing_inline_comments(inner);
        let explicit_comma = effective.last().is_some_and(is_comma);
        let forbids_trailing = self.role.forbids_trailing_comma_after_rest()
            && (ends_with_rest_element(effective) || loop_body_starts_with_rest(effective));

        let trailing_comma_cap = if forbids_trailing {
            LoopTrailingCommaCap::Forbidden
        } else {
            LoopTrailingCommaCap::Allowed
        };
        let auto_trailing_comma = if forbids_trailing || effective.is_empty() || explicit_comma {
            TrailingCommaPolicy::Never
        } else {
            TrailingCommaPolicy::IfBroken
        };

        let (flat_prefix, flat_suffix, broken_prefix, broken_suffix) = if self.is_object_like() {
            (
                "{ ".to_owned(),
                " }".to_owned(),
                "{".to_owned(),
                "}".to_owned(),
            )
        } else {
            (
                open.to_owned(),
                close.to_owned(),
                open.to_owned(),
                close.to_owned(),
            )
        };

        Some(LayoutPlan::Delimited(DelimitedLayout {
            edges: LayoutEdgesPlan::Coupled,
            trailing_comma: auto_trailing_comma,
            force_break: LayoutForceBreak::Automatic,
            delimited_loop: Some(DelimitedLoopLayout {
                edges: LayoutEdgesPlan::Coupled,
                singleton_comma: SingletonCommaPolicy::ForceBroken,
                trailing_comma_cap,
                single_item_trailing: SingleItemTrailingComma::IfBroken,
            }),
            flat_prefix,
            flat_suffix,
            broken_prefix,
            broken_suffix,
        }))
    }

    pub(super) fn match_angle_group(
        self,
        tokens: &[TokenTree],
        annotations: &[TokenAnnotation],
        open_pos: usize,
    ) -> Option<AngleGroupMatch> {
        if !is_valid_ts_generic_open(tokens, annotations, open_pos) {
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

        let role =
            if is_declaration_type_params(tokens, open_pos, close_pos, self.in_control_header) {
                TypeScriptGroupRole::TypeParameters
            } else {
                TypeScriptGroupRole::TypeArguments
            };

        if role == TypeScriptGroupRole::TypeArguments && !should_layout_type_arguments(inner) {
            return None;
        }

        let effective = strip_trailing_inline_comments(inner);
        let explicit_comma = effective.last().is_some_and(is_comma);
        let is_type_params = role == TypeScriptGroupRole::TypeParameters;
        let trailing_comma_cap = if is_type_params {
            LoopTrailingCommaCap::Allowed
        } else {
            LoopTrailingCommaCap::Forbidden
        };
        let auto_trailing_comma = if is_type_params && !effective.is_empty() && !explicit_comma {
            TrailingCommaPolicy::IfBroken
        } else {
            TrailingCommaPolicy::Never
        };

        Some(AngleGroupMatch {
            close_pos,
            child_policy: Self {
                role,
                layout: self.layout,
                in_control_header: false,
            },
            layout: LayoutPlan::Delimited(DelimitedLayout {
                edges: LayoutEdgesPlan::Coupled,
                trailing_comma: auto_trailing_comma,
                force_break: LayoutForceBreak::Automatic,
                delimited_loop: Some(DelimitedLoopLayout {
                    edges: LayoutEdgesPlan::Coupled,
                    singleton_comma: SingletonCommaPolicy::ForceBroken,
                    trailing_comma_cap,
                    single_item_trailing: SingleItemTrailingComma::IfBroken,
                }),
                flat_prefix: "<".to_owned(),
                flat_suffix: ">".to_owned(),
                broken_prefix: "<".to_owned(),
                broken_suffix: ">".to_owned(),
            }),
        })
    }

    fn match_type_alias_rhs<'a>(self, tokens: &'a [TokenTree]) -> Option<TypeAliasRhsMatch<'a>> {
        if !self.is_statement_root() {
            return None;
        }
        let mut index = 0;
        if tokens.get(index).is_some_and(|t| is_ident(t, "export")) {
            index += 1;
        }
        if tokens.get(index).is_some_and(|t| is_ident(t, "declare")) {
            index += 1;
        }
        if !tokens.get(index).is_some_and(|t| is_ident(t, "type")) {
            return None;
        }
        index += 1;

        // Alias name: either an identifier or `$N(...)`.
        index = consume_ident_or_name_interp(tokens, index)?;

        // Optional generic type parameters `<...>`.
        if matches!(tokens.get(index), Some(TokenTree::Punct(p)) if p.as_char() == '<') {
            index = skip_balanced_angles(tokens, index)?;
        }

        // Exact `=` token (not `==` or `=>`).
        let eq_pos = index;
        if !is_single_equals(tokens, eq_pos) {
            return None;
        }

        // Exact `$T(...)` immediately after `=`.
        let rhs_pos = eq_pos + 1;
        if !matches!(tokens.get(rhs_pos), Some(TokenTree::Punct(p)) if p.as_char() == '$')
            || !tokens.get(rhs_pos + 1).is_some_and(|t| is_ident(t, "T"))
        {
            return None;
        }
        let TokenTree::Group(type_group) = tokens.get(rhs_pos + 2)? else {
            return None;
        };
        if type_group.delimiter() != Delimiter::Parenthesis {
            return None;
        }

        let trailing_start = rhs_pos + 3;
        // Only allow trailing inline `$comment(...)` after `$T(...)`.
        if !is_only_inline_comments(&tokens[trailing_start..]) {
            return None;
        }

        Some(TypeAliasRhsMatch {
            lhs_end: eq_pos,
            type_group,
            trailing_start,
        })
    }
}

/// Format a top-level `[export] [declare] type Name[<...>] = $T(expr) [$comment(...)]*`
/// statement so its right-hand side reuses TypeScript's structured type-alias layout.
pub(super) fn format_type_alias_statement(
    tokens: &[TokenTree],
    policy: MacroSpacingPolicy,
    mut format_lhs: impl FnMut(&[TokenTree]) -> syn::Result<FormattedCode>,
) -> Option<syn::Result<FormattedCode>> {
    let context = policy.typescript_context()?;
    let matched = context.match_type_alias_rhs(tokens)?;
    Some({
        let mut errors = None;
        let mut out = match format_lhs(&tokens[..matched.lhs_end]) {
            Ok(out) => out,
            Err(error) => {
                combine(&mut errors, error);
                FormattedCode::new()
            }
        };
        match parse_expr(matched.type_group.stream(), "$T", matched.type_group.span()) {
            Ok(expr) => out.push_argument(QuoteArg::TypeScriptTypeAliasRhs(expr)),
            Err(error) => combine(&mut errors, error),
        }
        let mut cursor = matched.trailing_start;
        while cursor + 2 < tokens.len() {
            if let TokenTree::Group(comment_group) = &tokens[cursor + 2] {
                match parse_string_expr(comment_group.stream(), "$comment", comment_group.span()) {
                    Ok(value) => out.push_argument(QuoteArg::LineSuffixComment {
                        value,
                        leading_ws: " ",
                        width_mode: LineSuffixWidthMode::IgnoreWidth,
                        break_policy: LineSuffixBreakPolicy::KeepParent,
                    }),
                    Err(error) => combine(&mut errors, error),
                }
            }
            cursor += 3;
        }
        match errors {
            Some(error) => Err(error),
            None => Ok(out),
        }
    })
}

impl TypeScriptGroupRole {
    const fn has_comma_items(self) -> bool {
        matches!(
            self,
            Self::CallArguments
                | Self::FunctionParameters
                | Self::TypeParameters
                | Self::TypeArguments
                | Self::ObjectLiteral
                | Self::ObjectDestructuring
                | Self::ArrayLiteral
                | Self::ArrayDestructuring
        )
    }

    const fn forbids_trailing_comma_after_rest(self) -> bool {
        matches!(
            self,
            Self::FunctionParameters | Self::ObjectDestructuring | Self::ArrayDestructuring
        )
    }
}

fn classify_group_role(
    parent_role: TypeScriptGroupRole,
    in_control_header: bool,
    tokens: &[TokenTree],
    pos: usize,
    group: &Group,
    annotation: TokenAnnotation,
    inner: &[TokenTree],
) -> TypeScriptGroupRole {
    match group.delimiter() {
        Delimiter::None => TypeScriptGroupRole::Parenthesized,
        Delimiter::Brace => {
            if is_object_destructuring(parent_role, tokens, pos, inner) {
                TypeScriptGroupRole::ObjectDestructuring
            } else if is_object_literal(parent_role, tokens, pos, inner) {
                TypeScriptGroupRole::ObjectLiteral
            } else {
                TypeScriptGroupRole::UnstructuredBrace
            }
        }
        Delimiter::Bracket => {
            if annotation == TokenAnnotation::CallOpen
                || is_computed_or_mapped_key_bracket(parent_role, tokens, pos, inner)
            {
                TypeScriptGroupRole::Parenthesized
            } else if is_array_destructuring(parent_role, tokens, pos) {
                TypeScriptGroupRole::ArrayDestructuring
            } else {
                TypeScriptGroupRole::ArrayLiteral
            }
        }
        Delimiter::Parenthesis => {
            if is_control_header_before(tokens, pos) {
                TypeScriptGroupRole::ControlHeader
            } else if is_function_parameter_group(tokens, pos, inner, in_control_header) {
                TypeScriptGroupRole::FunctionParameters
            } else if annotation == TokenAnnotation::CallOpen {
                TypeScriptGroupRole::CallArguments
            } else {
                TypeScriptGroupRole::Parenthesized
            }
        }
    }
}

fn is_object_destructuring(
    parent_role: TypeScriptGroupRole,
    tokens: &[TokenTree],
    pos: usize,
    inner: &[TokenTree],
) -> bool {
    if contains_semicolon(inner) || contains_mapped_type_bracket(inner) {
        return false;
    }
    // A default value after `=` inside a destructuring pattern is an object
    // literal, never a nested destructuring pattern (`const [x = { a: 1 }] = arr`).
    if pos > 0 && is_single_equals(tokens, pos - 1) {
        return false;
    }
    // Assignment or variable-declaration destructuring:
    // `const { a, b } = person`, `({ a, b } = person)`.
    // Guard against type annotations before `=` (`const x: { a: number } = val`,
    // `function f(o: { host: string } = ...)`).
    if is_single_equals(tokens, pos + 1) && (pos == 0 || is_js_var_decl_keyword(&tokens[pos - 1])) {
        return true;
    }
    // Typed variable destructuring: `const { a, b }: Props = obj`.
    if pos > 0
        && is_js_var_decl_keyword(&tokens[pos - 1])
        && matches!(tokens.get(pos + 1), Some(TokenTree::Punct(p)) if p.as_char() == ':')
    {
        return true;
    }
    // Nested destructuring inside object destructuring: `const { data: { users } } = response`.
    if parent_role == TypeScriptGroupRole::ObjectDestructuring
        && pos > 0
        && matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == ':')
    {
        return true;
    }
    // Nested destructuring inside array destructuring: `const [{ a, ...rest }] = items`,
    // `const [first, { a, ...rest }] = items`.
    if parent_role == TypeScriptGroupRole::ArrayDestructuring
        && (pos == 0 || matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == ','))
    {
        return true;
    }
    // Parameter destructuring: `({ a, b }: Props) => ...` or `function f({ a, b }: Props)`.
    if parent_role == TypeScriptGroupRole::FunctionParameters
        && (pos == 0 || matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == ','))
        && matches!(tokens.get(pos + 1), None | Some(TokenTree::Punct(_)))
    {
        return true;
    }
    false
}

fn is_object_literal(
    parent_role: TypeScriptGroupRole,
    tokens: &[TokenTree],
    pos: usize,
    inner: &[TokenTree],
) -> bool {
    if matches!(
        parent_role,
        TypeScriptGroupRole::TypeArguments | TypeScriptGroupRole::TypeParameters
    ) {
        return false;
    }
    if contains_semicolon(inner)
        || starts_with_statement_keyword(inner)
        || contains_mapped_type_bracket(inner)
    {
        return false;
    }
    if pos == 0 {
        return matches!(
            parent_role,
            TypeScriptGroupRole::CallArguments
                | TypeScriptGroupRole::ArrayLiteral
                | TypeScriptGroupRole::Parenthesized
        );
    }
    // Never treat arrow-function bodies `() => { ... }` as object literals.
    if ends_with_fat_arrow(&tokens[..pos]) {
        return false;
    }
    // Never treat `type Foo = { ... }` as a JS object literal.
    if parent_role == TypeScriptGroupRole::Statement && starts_with_type_alias_header(tokens) {
        return false;
    }

    match &tokens[pos - 1] {
        TokenTree::Punct(p) => match p.as_char() {
            '=' => is_single_equals(tokens, pos - 1),
            ':' => {
                parent_role == TypeScriptGroupRole::ObjectLiteral
                    || has_matching_ternary_question(&tokens[..pos - 1])
            }
            ',' | '?' | '(' | '[' => true,
            '&' | '|' => {
                pos >= 2
                    && matches!(
                        &tokens[pos - 2],
                        TokenTree::Punct(prev)
                            if prev.as_char() == p.as_char() && prev.spacing() == Spacing::Joint
                    )
            }
            _ => false,
        },
        TokenTree::Ident(id) => matches!(
            id.to_string().as_str(),
            "return" | "yield" | "await" | "throw" | "default"
        ),
        _ => false,
    }
}

fn is_computed_or_mapped_key_bracket(
    parent_role: TypeScriptGroupRole,
    tokens: &[TokenTree],
    pos: usize,
    inner: &[TokenTree],
) -> bool {
    if parent_role == TypeScriptGroupRole::UnstructuredBrace {
        return true;
    }
    if inner.iter().any(|token| is_ident(token, "in")) {
        return true;
    }
    // Computed property key `{ [expr]: value }` or `{ [expr]?: value }` inside an object literal.
    parent_role == TypeScriptGroupRole::ObjectLiteral
        && (matches!(tokens.get(pos + 1), Some(TokenTree::Punct(p)) if p.as_char() == ':')
            || (matches!(tokens.get(pos + 1), Some(TokenTree::Punct(p)) if p.as_char() == '?')
                && matches!(tokens.get(pos + 2), Some(TokenTree::Punct(p)) if p.as_char() == ':')))
}

fn is_array_destructuring(
    parent_role: TypeScriptGroupRole,
    tokens: &[TokenTree],
    pos: usize,
) -> bool {
    // A default value after `=` inside a destructuring pattern is an array
    // literal (`const { items = [a, ...spread] } = obj`), not destructuring.
    if pos > 0 && is_single_equals(tokens, pos - 1) {
        return false;
    }
    if is_single_equals(tokens, pos + 1) && (pos == 0 || is_js_var_decl_keyword(&tokens[pos - 1])) {
        return true;
    }
    if pos > 0
        && is_js_var_decl_keyword(&tokens[pos - 1])
        && matches!(tokens.get(pos + 1), Some(TokenTree::Punct(p)) if p.as_char() == ':')
    {
        return true;
    }
    if parent_role == TypeScriptGroupRole::ObjectDestructuring
        && pos > 0
        && matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == ':')
    {
        return true;
    }
    if parent_role == TypeScriptGroupRole::ArrayDestructuring
        && (pos == 0 || matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == ','))
    {
        return true;
    }
    // Parameter array destructuring: `function f([first, ...rest]: string[])`
    // or `([first, ...rest]) => ...`.
    if parent_role == TypeScriptGroupRole::FunctionParameters
        && (pos == 0 || matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == ','))
        && matches!(tokens.get(pos + 1), None | Some(TokenTree::Punct(_)))
    {
        return true;
    }
    false
}

fn is_single_huggable_argument(inner: &[TokenTree]) -> bool {
    let [TokenTree::Group(arg_group)] = inner else {
        return false;
    };
    let arg_inner: Vec<TokenTree> = arg_group.stream().into_iter().collect();
    if arg_inner.is_empty()
        || group_has_explicit_newline(arg_group, &arg_inner)
        || contains_explicit_soft_break(&arg_inner)
    {
        return false;
    }
    match arg_group.delimiter() {
        Delimiter::Brace => {
            is_object_literal(TypeScriptGroupRole::CallArguments, inner, 0, &arg_inner)
        }
        Delimiter::Bracket => true,
        _ => false,
    }
}

fn is_control_header_before(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Ident(keyword)
                if matches!(
                    keyword.to_string().as_str(),
                    "if" | "for" | "while" | "switch" | "catch"
                )
        )
}

fn is_function_parameter_group(
    tokens: &[TokenTree],
    pos: usize,
    inner: &[TokenTree],
    in_control_header: bool,
) -> bool {
    // Arrow function parameters: `(...) =>` or `(...): Ret =>`
    if followed_by_fat_arrow_or_return_arrow(tokens, pos + 1) {
        return true;
    }
    // `function[*][ name][<T>](...)`
    if preceded_by_function_header(tokens, pos) {
        return true;
    }
    // Constructor or method signature: `[modifiers] name[<T>](...)`
    if preceded_by_method_header(tokens, pos)
        && (in_control_header
            || (pos > 0 && is_ident(&tokens[pos - 1], "constructor"))
            || matches!(tokens.get(pos + 1), Some(TokenTree::Punct(p)) if p.as_char() == ':')
            || contains_parameter_colon(inner))
    {
        return true;
    }
    false
}

fn followed_by_fat_arrow_or_return_arrow(tokens: &[TokenTree], start: usize) -> bool {
    if start >= tokens.len() {
        return false;
    }
    if is_fat_arrow_at(tokens, start) {
        return true;
    }
    if matches!(&tokens[start], TokenTree::Punct(p) if p.as_char() == ':') {
        for index in start + 1..tokens.len() {
            if is_fat_arrow_at(tokens, index) {
                return true;
            }
            if matches!(&tokens[index], TokenTree::Punct(p) if p.as_char() == ';' || p.as_char() == ',')
            {
                return false;
            }
        }
    }
    false
}

fn preceded_by_function_header(tokens: &[TokenTree], pos: usize) -> bool {
    let mut cursor = pos;
    // Skip optional `<...>` type parameter list.
    if cursor > 0 && matches!(&tokens[cursor - 1], TokenTree::Punct(p) if p.as_char() == '>') {
        let Some(open) = skip_balanced_angles_backwards(tokens, cursor - 1) else {
            return false;
        };
        cursor = open;
    }
    // Optional function name (`ident` or `$N(...)`), checking anonymous `function` first.
    if cursor > 0 && is_ident(&tokens[cursor - 1], "function") {
        return true;
    }
    if let Some(before_name) = consume_ident_or_name_interp_backwards(tokens, cursor) {
        cursor = before_name;
    }
    // Optional generator `*` (`function* gen(...)`).
    if cursor > 0 && matches!(&tokens[cursor - 1], TokenTree::Punct(p) if p.as_char() == '*') {
        cursor -= 1;
    }
    cursor > 0 && is_ident(&tokens[cursor - 1], "function")
}

fn preceded_by_method_header(tokens: &[TokenTree], pos: usize) -> bool {
    let mut cursor = pos;
    if cursor > 0 && matches!(&tokens[cursor - 1], TokenTree::Punct(p) if p.as_char() == '>') {
        let Some(open) = skip_balanced_angles_backwards(tokens, cursor - 1) else {
            return false;
        };
        cursor = open;
    }
    let Some(before_name) = consume_ident_or_name_interp_backwards(tokens, cursor) else {
        return false;
    };
    tokens[..before_name].iter().all(|token| {
        matches!(
            token,
            TokenTree::Ident(id)
                if matches!(
                    id.to_string().as_str(),
                    "export"
                        | "default"
                        | "declare"
                        | "async"
                        | "public"
                        | "private"
                        | "protected"
                        | "static"
                        | "abstract"
                        | "override"
                        | "readonly"
                        | "get"
                        | "set"
                )
        )
    })
}

fn contains_parameter_colon(inner: &[TokenTree]) -> bool {
    let mut ternary_depth = 0usize;
    for (index, token) in inner.iter().enumerate() {
        let TokenTree::Punct(p) = token else {
            continue;
        };
        if p.as_char() == '?' {
            // Skip `?:` optional parameter marker (not a ternary).
            let next_is_colon = matches!(
                inner.get(index + 1),
                Some(TokenTree::Punct(next)) if next.as_char() == ':'
            );
            let next_is_dot_or_q = matches!(
                inner.get(index + 1),
                Some(TokenTree::Punct(next)) if matches!(next.as_char(), '.' | '?')
            );
            if !next_is_colon && !next_is_dot_or_q {
                ternary_depth += 1;
            }
        } else if p.as_char() == ':' {
            if ternary_depth > 0 {
                ternary_depth -= 1;
            } else {
                return true;
            }
        }
    }
    false
}

fn is_declaration_type_params(
    tokens: &[TokenTree],
    open_pos: usize,
    close_pos: usize,
    in_control_header: bool,
) -> bool {
    if open_pos == 0 {
        return false;
    }
    // Anonymous generic function (`function<T, U>(...)`) or generator (`function*<T, U>(...)`).
    if is_ident(&tokens[open_pos - 1], "function")
        || (open_pos >= 2
            && matches!(&tokens[open_pos - 1], TokenTree::Punct(p) if p.as_char() == '*')
            && is_ident(&tokens[open_pos - 2], "function"))
    {
        return true;
    }

    let Some(name_start) = consume_ident_or_name_interp_backwards(tokens, open_pos) else {
        return false;
    };

    // Named declaration: `function[*] name<T>`, `class Name<T>`, `interface Name<T>`, `type Name<T>`.
    let decl_kw_pos = if name_start >= 2
        && matches!(&tokens[name_start - 1], TokenTree::Punct(p) if p.as_char() == '*')
        && is_ident(&tokens[name_start - 2], "function")
    {
        Some(name_start - 2)
    } else {
        name_start.checked_sub(1)
    };
    if let Some(kw_pos) = decl_kw_pos
        && matches!(
            &tokens[kw_pos],
            TokenTree::Ident(kw)
                if matches!(
                    kw.to_string().as_str(),
                    "function" | "class" | "interface" | "type"
                )
        )
    {
        return true;
    }

    // Method generic header: `[modifiers] name<T>(params): Return`
    let followed_by_params = matches!(
        tokens.get(close_pos + 1),
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
    );
    if followed_by_params && preceded_by_method_header(tokens, close_pos + 1) {
        let TokenTree::Group(param_group) = &tokens[close_pos + 1] else {
            return false;
        };
        let param_inner: Vec<TokenTree> = param_group.stream().into_iter().collect();
        return in_control_header
            || matches!(tokens.get(close_pos + 2), Some(TokenTree::Punct(p)) if p.as_char() == ':')
            || contains_parameter_colon(&param_inner);
    }

    false
}

fn should_layout_type_arguments(inner: &[TokenTree]) -> bool {
    inner.iter().enumerate().any(|(index, token)| match token {
        TokenTree::Punct(p) if matches!(p.as_char(), ',' | '<' | '|' | '&') => true,
        TokenTree::Punct(p)
            if p.as_char() == '$'
                && inner
                    .get(index + 1)
                    .is_some_and(|next| is_ident(next, "for")) =>
        {
            true
        }
        TokenTree::Group(g) => {
            // Skip interpolation argument parens like `$T(foo)` or `$N(foo)`.
            let is_interp_arg = index >= 2
                && matches!(&inner[index - 2], TokenTree::Punct(p) if p.as_char() == '$')
                && matches!(&inner[index - 1], TokenTree::Ident(_))
                && g.delimiter() == Delimiter::Parenthesis;
            !is_interp_arg
        }
        _ => false,
    })
}

/// Verify that a `GenericOpen` `<` in TypeScript is a real generic delimiter
/// rather than a comparison operator (`Alpha < Beta`, `foo(Alpha < Beta, Gamma > Delta)`).
fn is_valid_ts_generic_open(
    tokens: &[TokenTree],
    annotations: &[TokenAnnotation],
    open_pos: usize,
) -> bool {
    if open_pos == 0 {
        return false;
    }
    let Some(close_pos) = find_matching_generic_close(annotations, open_pos) else {
        return false;
    };
    let prev = &tokens[open_pos - 1];
    let prev_end = prev.span().end();
    let lt_start = tokens[open_pos].span().start();
    let is_adjacent = prev_end.line == lt_start.line && prev_end.column == lt_start.column;
    if !is_adjacent {
        return false;
    }
    !contains_non_generic_operator(&tokens[open_pos + 1..close_pos])
}

fn find_matching_generic_close(annotations: &[TokenAnnotation], open_pos: usize) -> Option<usize> {
    if annotations.get(open_pos) != Some(&TokenAnnotation::GenericOpen) {
        return None;
    }
    let mut depth = 0usize;
    for (index, &annotation) in annotations.iter().enumerate().skip(open_pos) {
        match annotation {
            TokenAnnotation::GenericOpen => depth += 1,
            TokenAnnotation::GenericClose => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

fn find_matching_generic_open(annotations: &[TokenAnnotation], close_pos: usize) -> Option<usize> {
    if annotations.get(close_pos) != Some(&TokenAnnotation::GenericClose) {
        return None;
    }
    let mut depth = 0usize;
    for index in (0..=close_pos).rev() {
        match annotations[index] {
            TokenAnnotation::GenericClose => depth += 1,
            TokenAnnotation::GenericOpen => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

fn contains_non_generic_operator(tokens: &[TokenTree]) -> bool {
    for (index, token) in tokens.iter().enumerate() {
        let TokenTree::Punct(p) = token else {
            continue;
        };
        let ch = p.as_char();
        if ch == ';' {
            return true;
        }
        if p.spacing() == Spacing::Joint
            && let Some(TokenTree::Punct(next)) = tokens.get(index + 1)
        {
            let pair = (ch, next.as_char());
            if matches!(
                pair,
                ('&', '&')
                    | ('|', '|')
                    | ('?', '?')
                    | ('=', '=')
                    | ('!', '=')
                    | ('<', '=')
                    | ('>', '=')
            ) {
                return true;
            }
        }
    }
    false
}

fn ends_with_rest_element(tokens: &[TokenTree]) -> bool {
    let trimmed = if tokens.last().is_some_and(is_comma) {
        &tokens[..tokens.len() - 1]
    } else {
        tokens
    };
    if trimmed.is_empty() {
        return false;
    }
    let last_item_start = trimmed
        .iter()
        .rposition(is_comma)
        .map_or(0, |comma| comma + 1);
    is_spread_start(trimmed, last_item_start)
}

fn loop_body_starts_with_rest(tokens: &[TokenTree]) -> bool {
    // Pattern: `$`, `for`, `(...)`, `{ ... }`
    if tokens.len() != 4
        || !matches!(&tokens[0], TokenTree::Punct(p) if p.as_char() == '$')
        || !is_ident(&tokens[1], "for")
    {
        return false;
    }
    let TokenTree::Group(body) = &tokens[3] else {
        return false;
    };
    if body.delimiter() != Delimiter::Brace {
        return false;
    }
    let body_tokens: Vec<TokenTree> = body.stream().into_iter().collect();
    is_spread_start(&body_tokens, 0)
}

fn is_spread_start(tokens: &[TokenTree], pos: usize) -> bool {
    matches!(
        (tokens.get(pos), tokens.get(pos + 1), tokens.get(pos + 2)),
        (
            Some(TokenTree::Punct(a)),
            Some(TokenTree::Punct(b)),
            Some(TokenTree::Punct(c))
        ) if a.as_char() == '.'
            && a.spacing() == Spacing::Joint
            && b.as_char() == '.'
            && b.spacing() == Spacing::Joint
            && c.as_char() == '.'
    )
}

fn angle_group_has_explicit_newline(
    tokens: &[TokenTree],
    open_pos: usize,
    close_pos: usize,
) -> bool {
    let inner = &tokens[open_pos + 1..close_pos];
    let Some(first) = inner.first() else {
        return false;
    };
    let Some(last) = inner.last() else {
        return false;
    };
    first.span().start().line > tokens[open_pos].span().start().line
        || tokens[close_pos].span().end().line > last.span().end().line
}

fn contains_explicit_soft_break(tokens: &[TokenTree]) -> bool {
    tokens.windows(2).any(|pair| {
        matches!(&pair[0], TokenTree::Punct(p) if p.as_char() == '$') && is_ident(&pair[1], "W")
    })
}

fn has_matching_ternary_question(prefix: &[TokenTree]) -> bool {
    let mut depth = 0usize;
    for (index, token) in prefix.iter().enumerate() {
        let TokenTree::Punct(p) = token else {
            continue;
        };
        if p.as_char() == '?' {
            let next_is_non_ternary = matches!(
                prefix.get(index + 1),
                Some(TokenTree::Punct(next)) if matches!(next.as_char(), '.' | '?' | ':')
            );
            let prev_is_q = index > 0
                && matches!(
                    &prefix[index - 1],
                    TokenTree::Punct(prev)
                        if prev.as_char() == '?' && prev.spacing() == Spacing::Joint
                );
            if !next_is_non_ternary && !prev_is_q {
                depth += 1;
            }
        } else if p.as_char() == ':' {
            depth = depth.saturating_sub(1);
        }
    }
    depth > 0
}

fn contains_semicolon(tokens: &[TokenTree]) -> bool {
    tokens
        .iter()
        .any(|token| matches!(token, TokenTree::Punct(p) if p.as_char() == ';'))
}

fn starts_with_statement_keyword(tokens: &[TokenTree]) -> bool {
    tokens.first().is_some_and(|token| {
        matches!(
            token,
            TokenTree::Ident(id)
                if matches!(
                    id.to_string().as_str(),
                    "return"
                        | "throw"
                        | "if"
                        | "for"
                        | "while"
                        | "switch"
                        | "try"
                        | "const"
                        | "let"
                        | "var"
                        | "break"
                        | "continue"
                        | "class"
                        | "interface"
                        | "enum"
                        | "function"
                        | "type"
                )
        )
    })
}

fn contains_mapped_type_bracket(tokens: &[TokenTree]) -> bool {
    tokens.iter().any(|token| {
        let TokenTree::Group(g) = token else {
            return false;
        };
        if g.delimiter() != Delimiter::Bracket {
            return false;
        }
        g.stream().into_iter().any(|inner| is_ident(&inner, "in"))
    })
}

fn starts_with_type_alias_header(tokens: &[TokenTree]) -> bool {
    let mut index = 0;
    if tokens.get(index).is_some_and(|t| is_ident(t, "export")) {
        index += 1;
    }
    if tokens.get(index).is_some_and(|t| is_ident(t, "declare")) {
        index += 1;
    }
    tokens.get(index).is_some_and(|t| is_ident(t, "type"))
}

fn is_fat_arrow_at(tokens: &[TokenTree], pos: usize) -> bool {
    matches!(
        (tokens.get(pos), tokens.get(pos + 1)),
        (Some(TokenTree::Punct(eq)), Some(TokenTree::Punct(gt)))
            if eq.as_char() == '=' && eq.spacing() == Spacing::Joint && gt.as_char() == '>'
    )
}

fn ends_with_fat_arrow(prefix: &[TokenTree]) -> bool {
    prefix.len() >= 2 && is_fat_arrow_at(prefix, prefix.len() - 2)
}

fn consume_ident_or_name_interp(tokens: &[TokenTree], start: usize) -> Option<usize> {
    if matches!(tokens.get(start), Some(TokenTree::Ident(_))) {
        return Some(start + 1);
    }
    if matches!(tokens.get(start), Some(TokenTree::Punct(p)) if p.as_char() == '$')
        && tokens.get(start + 1).is_some_and(|t| is_ident(t, "N"))
        && matches!(
            tokens.get(start + 2),
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
        )
    {
        return Some(start + 3);
    }
    None
}

fn consume_ident_or_name_interp_backwards(tokens: &[TokenTree], end: usize) -> Option<usize> {
    if end > 0 && matches!(&tokens[end - 1], TokenTree::Ident(_)) {
        return Some(end - 1);
    }
    if end >= 3
        && matches!(&tokens[end - 1], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
        && is_ident(&tokens[end - 2], "N")
        && matches!(&tokens[end - 3], TokenTree::Punct(p) if p.as_char() == '$')
    {
        return Some(end - 3);
    }
    None
}

fn skip_balanced_angles(tokens: &[TokenTree], open_pos: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(open_pos) {
        if let TokenTree::Punct(p) = token {
            if p.as_char() == '<' {
                depth += 1;
            } else if p.as_char() == '>' {
                if index > 0 && is_fat_arrow_at(tokens, index - 1) {
                    continue;
                }
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index + 1);
                }
            }
        }
    }
    None
}

fn skip_balanced_angles_backwards(tokens: &[TokenTree], close_pos: usize) -> Option<usize> {
    let mut depth = 0usize;
    for index in (0..=close_pos).rev() {
        if let TokenTree::Punct(p) = &tokens[index] {
            if p.as_char() == '>' {
                if index > 0 && is_fat_arrow_at(tokens, index - 1) {
                    continue;
                }
                depth += 1;
            } else if p.as_char() == '<' {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use proc_macro2::TokenStream;

    use super::*;
    use crate::parse::MacroLang;
    use crate::parse::annotate::annotate_tokens;

    fn tokens(source: &str) -> Vec<TokenTree> {
        TokenStream::from_str(source)
            .expect("test token stream parses")
            .into_iter()
            .collect()
    }

    fn group_role_at(
        parent: TypeScriptContext,
        source: &str,
        position: usize,
    ) -> TypeScriptGroupRole {
        let toks = tokens(source);
        let annotations = annotate_tokens(&toks, MacroLang::TypeScript);
        let TokenTree::Group(group) = &toks[position] else {
            panic!("expected group at position {position}");
        };
        let inner: Vec<TokenTree> = group.stream().into_iter().collect();
        parent
            .enter_group(&toks, position, group, annotations[position], &inner)
            .role
    }

    fn brace_role(source: &str, position: usize) -> TypeScriptGroupRole {
        group_role_at(TypeScriptContext::statement(), source, position)
    }

    #[test]
    fn classifies_object_literals_destructuring_and_conservative_braces() {
        assert_eq!(
            brace_role("const config = { timeout: 5000, retries: 3 }", 3),
            TypeScriptGroupRole::ObjectLiteral
        );
        assert_eq!(
            brace_role("export default { host: 1 }", 2),
            TypeScriptGroupRole::ObjectLiteral
        );
        assert_eq!(
            brace_role("const { name, age } = person", 1),
            TypeScriptGroupRole::ObjectDestructuring
        );
        assert_eq!(
            brace_role("type Readonly = { readonly [K in keyof T]: T[K]; }", 3),
            TypeScriptGroupRole::UnstructuredBrace
        );
        assert_eq!(
            brace_role("const map: { [K in keyof T]: T[K] } = obj", 3),
            TypeScriptGroupRole::UnstructuredBrace
        );
        assert_eq!(
            brace_role("const x: { a: number } = val", 3),
            TypeScriptGroupRole::UnstructuredBrace
        );
        assert_eq!(
            brace_role("const f = () => { return 1; }", 6),
            TypeScriptGroupRole::UnstructuredBrace
        );
        let type_args = TypeScriptContext {
            role: TypeScriptGroupRole::TypeArguments,
            layout: true,
            in_control_header: false,
        };
        assert_eq!(
            group_role_at(type_args, "string, { a: string, b: number }", 2),
            TypeScriptGroupRole::UnstructuredBrace
        );
    }

    #[test]
    fn rejects_comparison_expressions_as_angle_groups() {
        for src in [
            "const ok = Alpha < Beta && Gamma > Delta",
            "const ok = Alpha < Beta",
            "const ok = Alpha < 10 ? true : Beta > 20",
        ] {
            let toks = tokens(src);
            let annotations = annotate_tokens(&toks, MacroLang::TypeScript);
            let open = toks
                .iter()
                .position(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == '<'))
                .unwrap();
            assert!(
                TypeScriptContext::statement()
                    .match_angle_group(&toks, &annotations, open)
                    .is_none(),
                "should reject {src}"
            );
            assert_eq!(
                TypeScriptContext::statement().annotate_punctuation(
                    &toks,
                    &annotations,
                    open,
                    annotations[open],
                ),
                TokenAnnotation::Normal,
                "should downgrade comparison `<` in {src}"
            );
        }
    }

    #[test]
    fn distinguishes_type_parameters_from_type_arguments() {
        for src in [
            "function pair<T, U>(first: T, second: U): void",
            "const f = function<T, U>(first: T): void",
            "function* gen<T, U>(first: T): void",
        ] {
            let fn_toks = tokens(src);
            let fn_ann = annotate_tokens(&fn_toks, MacroLang::TypeScript);
            let open = fn_toks
                .iter()
                .position(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == '<'))
                .unwrap();
            let matched = TypeScriptContext::statement()
                .match_angle_group(&fn_toks, &fn_ann, open)
                .unwrap_or_else(|| panic!("expected TypeParameters for {src}"));
            assert_eq!(
                matched.child_policy.role,
                TypeScriptGroupRole::TypeParameters
            );
        }

        let call_toks = tokens("const res = identity<FirstType, SecondType>(x)");
        let call_ann = annotate_tokens(&call_toks, MacroLang::TypeScript);
        let open = call_toks
            .iter()
            .position(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == '<'))
            .unwrap();
        let matched = TypeScriptContext::statement()
            .match_angle_group(&call_toks, &call_ann, open)
            .expect("call type arguments should match");
        assert_eq!(
            matched.child_policy.role,
            TypeScriptGroupRole::TypeArguments
        );
    }

    #[test]
    fn rest_elements_forbid_trailing_commas_in_parameters_destructuring_and_loops() {
        let param_toks = tokens("function f(a: string, ...rest: string[]): void");
        let param_ann = annotate_tokens(&param_toks, MacroLang::TypeScript);
        let TokenTree::Group(group) = &param_toks[2] else {
            panic!("expected param group");
        };
        let inner: Vec<TokenTree> = group.stream().into_iter().collect();
        let ctx =
            TypeScriptContext::statement().enter_group(&param_toks, 2, group, param_ann[2], &inner);
        assert_eq!(ctx.role, TypeScriptGroupRole::FunctionParameters);
        let Some(LayoutPlan::Delimited(layout)) = ctx.layout_spec(group, &inner, "(", ")") else {
            panic!("expected delimited layout");
        };
        assert_eq!(layout.trailing_comma, TrailingCommaPolicy::Never);
        assert_eq!(
            layout.delimited_loop.unwrap().trailing_comma_cap,
            LoopTrailingCommaCap::Forbidden
        );

        // `$for` loop whose body starts with `...` clamps trailing commas to Forbidden.
        let rest_loop = tokens("function f($for(p in params; separator = \", \") { ...$N(p) })");
        let rest_ann = annotate_tokens(&rest_loop, MacroLang::TypeScript);
        let TokenTree::Group(loop_group) = &rest_loop[2] else {
            panic!("expected loop param group");
        };
        let loop_inner: Vec<TokenTree> = loop_group.stream().into_iter().collect();
        let loop_ctx = TypeScriptContext::statement().enter_group(
            &rest_loop,
            2,
            loop_group,
            rest_ann[2],
            &loop_inner,
        );
        let Some(LayoutPlan::Delimited(loop_layout)) =
            loop_ctx.layout_spec(loop_group, &loop_inner, "(", ")")
        else {
            panic!("expected delimited loop layout");
        };
        assert_eq!(
            loop_layout.delimited_loop.unwrap().trailing_comma_cap,
            LoopTrailingCommaCap::Forbidden
        );

        // Default spread array inside object destructuring stays ArrayLiteral (allows trailing comma).
        let obj_destr = TypeScriptContext {
            role: TypeScriptGroupRole::ObjectDestructuring,
            layout: true,
            in_control_header: false,
        };
        assert_eq!(
            group_role_at(obj_destr, "items = [first, ...spread]", 2),
            TypeScriptGroupRole::ArrayLiteral
        );

        // Array destructuring inside function parameters forbids trailing comma after rest.
        let fn_params = TypeScriptContext {
            role: TypeScriptGroupRole::FunctionParameters,
            layout: true,
            in_control_header: false,
        };
        assert_eq!(
            group_role_at(fn_params, "[first, ...rest]: string[]", 0),
            TypeScriptGroupRole::ArrayDestructuring
        );
    }

    #[test]
    fn recognizes_ternary_object_literals_and_skips_manual_soft_breaks() {
        let ternary = tokens("cond ? { a: 1 } : { b: 2 }");
        assert_eq!(
            brace_role("cond ? { a: 1 } : { b: 2 }", 2),
            TypeScriptGroupRole::ObjectLiteral
        );
        assert_eq!(
            brace_role("cond ? { a: 1 } : { b: 2 }", 4),
            TypeScriptGroupRole::ObjectLiteral
        );
        assert!(!has_matching_ternary_question(&ternary[..1]));

        let manual = tokens("call($W first, $W second)");
        let annotations = annotate_tokens(&manual, MacroLang::TypeScript);
        let TokenTree::Group(group) = &manual[1] else {
            panic!("expected call group");
        };
        let inner: Vec<TokenTree> = group.stream().into_iter().collect();
        let ctx =
            TypeScriptContext::statement().enter_group(&manual, 1, group, annotations[1], &inner);
        assert!(ctx.layout_spec(group, &inner, "(", ")").is_none());

        // Single object containing manual `$W` must not be hugged.
        let manual_hug = tokens("createClient({ $W host: 1, $W port: 2 })");
        let TokenTree::Group(hug_group) = &manual_hug[1] else {
            panic!("expected hug call group");
        };
        let hug_inner: Vec<TokenTree> = hug_group.stream().into_iter().collect();
        assert!(!is_single_huggable_argument(&hug_inner));
    }

    #[test]
    fn matches_type_alias_rhs_only_for_exact_type_interpolation() {
        let simple = tokens("export type Account<T> = $T(union_ty) $comment(\"note\")");
        let matched = TypeScriptContext::statement()
            .match_type_alias_rhs(&simple)
            .expect("exact $T RHS should match");
        assert_eq!(matched.lhs_end, 6);
        assert_eq!(matched.trailing_start, 10);

        let compound = tokens("type Account = $T(left) | $T(right)");
        assert!(
            TypeScriptContext::statement()
                .match_type_alias_rhs(&compound)
                .is_none()
        );
    }
}
