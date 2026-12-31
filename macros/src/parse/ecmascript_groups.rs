//! ECMAScript-owned delimiter, angle-generic, and type-alias classification
//! for `sigil_quote!(JavaScript { ... })` and `sigil_quote!(TypeScript { ... })`.
//!
//! Operates strictly on proc-macro token trees so syntax-aware grouping and
//! trailing-comma limits stay target-owned without leaking ECMAScript rules
//! into the shared renderer or generic macro walker. TypeScript-only syntax
//! (angle generics, type aliases, mapped types, typed destructuring, optional
//! computed keys, and parameter/return type annotations) is strictly gated on
//! [`EcmaScriptDialect::TypeScript`].

use proc_macro2::{Delimiter, Group, Spacing, TokenTree};

use super::annotate::TokenAnnotation;
use super::recovery::combine;
use super::rust_interpolation::parse_expr;
use super::util::{
    AngleGroupMatch, angle_group_has_explicit_newline, consume_ident_or_name_interp,
    consume_ident_or_name_interp_backwards, contains_explicit_soft_break, contains_semicolon,
    ends_with_fat_arrow, find_matching_generic_close, find_matching_generic_open,
    group_has_explicit_newline, is_comma, is_fat_arrow_at, is_ident, is_js_var_decl_keyword,
    is_only_inline_comments, is_semicolon, is_single_equals, is_spans_adjacent,
    last_comma_item_starts_with, push_trailing_inline_comments, single_for_loop_body_starts_with,
    skip_balanced_angles, skip_balanced_angles_backwards, skip_inline_comments,
    strip_trailing_inline_comments,
};
use crate::ir::{
    DelimitedLayout, DelimitedLoopLayout, FormattedCode, LayoutEdgesPlan, LayoutForceBreak,
    LayoutPlan, LoopTrailingCommaCap, QuoteArg, SingleItemTrailingComma, SingletonCommaPolicy,
    TrailingCommaPolicy,
};

/// ECMAScript dialect handled by [`EcmaScriptContext`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EcmaScriptDialect {
    JavaScript,
    TypeScript,
}

impl EcmaScriptDialect {
    const fn is_typescript(self) -> bool {
        matches!(self, Self::TypeScript)
    }
}

/// Active ECMAScript syntactic context threaded through `MacroSpacingPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct EcmaScriptContext {
    dialect: EcmaScriptDialect,
    role: EcmaScriptGroupRole,
    layout: bool,
    in_control_header: bool,
}

/// Syntactic role of an ECMAScript delimited token region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EcmaScriptGroupRole {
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

/// Matched TypeScript `[export] [declare] type Name[<...>] = $T(expr) [$comment(...)]*` statement.
struct TypeAliasRhsMatch<'a> {
    lhs_end: usize,
    type_group: &'a Group,
    trailing_start: usize,
}

impl EcmaScriptContext {
    pub(super) const fn statement(dialect: EcmaScriptDialect) -> Self {
        Self {
            dialect,
            role: EcmaScriptGroupRole::Statement,
            layout: false,
            in_control_header: false,
        }
    }

    pub(super) const fn control_header(dialect: EcmaScriptDialect) -> Self {
        Self {
            dialect,
            role: EcmaScriptGroupRole::Statement,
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
        matches!(self.role, EcmaScriptGroupRole::Statement)
            && !self.layout
            && !self.in_control_header
    }

    pub(super) const fn is_object_like(self) -> bool {
        matches!(
            self.role,
            EcmaScriptGroupRole::ObjectLiteral | EcmaScriptGroupRole::ObjectDestructuring
        )
    }

    pub(super) const fn break_after_comma(self) -> bool {
        self.layout && self.role.has_comma_items()
    }

    pub(super) fn loop_trailing_comma_cap(self, body_tokens: &[TokenTree]) -> LoopTrailingCommaCap {
        if matches!(self.role, EcmaScriptGroupRole::TypeArguments)
            || (self.role.forbids_trailing_comma_after_rest() && is_spread_start(body_tokens, 0))
        {
            LoopTrailingCommaCap::Forbidden
        } else {
            LoopTrailingCommaCap::Allowed
        }
    }

    pub(super) fn enter_group(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
        inner: &[TokenTree],
    ) -> Self {
        let role = self.classify_group_role(tokens, pos, group, annotation, inner);
        Self {
            dialect: self.dialect,
            role,
            layout: self.layout,
            in_control_header: false,
        }
    }

    fn classify_group_role(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
        inner: &[TokenTree],
    ) -> EcmaScriptGroupRole {
        match group.delimiter() {
            Delimiter::None => EcmaScriptGroupRole::Parenthesized,
            Delimiter::Brace => {
                if is_object_destructuring(self.dialect, self.role, tokens, pos, inner) {
                    EcmaScriptGroupRole::ObjectDestructuring
                } else if is_object_literal(self.dialect, self.role, tokens, pos, inner) {
                    EcmaScriptGroupRole::ObjectLiteral
                } else {
                    EcmaScriptGroupRole::UnstructuredBrace
                }
            }
            Delimiter::Bracket => {
                if annotation == TokenAnnotation::CallOpen
                    || is_computed_or_mapped_key_bracket(
                        self.dialect,
                        self.role,
                        tokens,
                        pos,
                        inner,
                    )
                {
                    EcmaScriptGroupRole::Parenthesized
                } else if is_array_destructuring(self.dialect, self.role, tokens, pos) {
                    EcmaScriptGroupRole::ArrayDestructuring
                } else {
                    EcmaScriptGroupRole::ArrayLiteral
                }
            }
            Delimiter::Parenthesis => {
                if is_control_header_before(tokens, pos) {
                    EcmaScriptGroupRole::ControlHeader
                } else if is_function_parameter_group(
                    self.dialect,
                    tokens,
                    pos,
                    inner,
                    self.in_control_header,
                ) {
                    EcmaScriptGroupRole::FunctionParameters
                } else if annotation == TokenAnnotation::CallOpen {
                    EcmaScriptGroupRole::CallArguments
                } else {
                    EcmaScriptGroupRole::Parenthesized
                }
            }
        }
    }

    pub(super) fn annotate_punctuation(
        self,
        tokens: &[TokenTree],
        annotations: &[TokenAnnotation],
        pos: usize,
        annotation: TokenAnnotation,
    ) -> TokenAnnotation {
        // Downgrade non-generic `<`/`>` pairs (and every angle pair in JavaScript)
        // so `annotate_tokens`'s uppercase generic heuristic does not drop
        // comparison spaces (`Alpha < Beta && Gamma > Delta`).
        match annotation {
            TokenAnnotation::GenericOpen
                if !self.dialect.is_typescript()
                    || !is_valid_ts_generic_open(tokens, annotations, pos) =>
            {
                return TokenAnnotation::Normal;
            }
            TokenAnnotation::GenericClose
                if !self.dialect.is_typescript()
                    || !find_matching_generic_open(annotations, pos).is_some_and(|open| {
                        is_valid_ts_generic_open(tokens, annotations, open)
                    }) =>
            {
                return TokenAnnotation::Normal;
            }
            _ => {}
        }
        // Keep ECMAScript generator declarations tight (`function* gen()`).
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

        // Hug a single destructured parameter (`function connect({ a, b })`,
        // `function empty({})`, `const f = ({ a, ...rest }) => a`) so outer
        // `(` `)` stay glued to `{...}`/`[...]` while the inner destructuring
        // layout wraps fields. Parameters with a default (`{ a, b } = {}`) or
        // TS annotation (`{ a, b }: Options`) have >1 token and wrap normally.
        if self.role == EcmaScriptGroupRole::FunctionParameters
            && is_single_huggable_container(inner, EmptyContainerHugging::Allow, |param_inner| {
                is_object_destructuring(
                    self.dialect,
                    EcmaScriptGroupRole::FunctionParameters,
                    inner,
                    0,
                    param_inner,
                )
            })
        {
            return None;
        }

        if self.role == EcmaScriptGroupRole::CallArguments
            && is_single_huggable_container(inner, EmptyContainerHugging::Disallow, |arg_inner| {
                is_object_literal(
                    self.dialect,
                    EcmaScriptGroupRole::CallArguments,
                    inner,
                    0,
                    arg_inner,
                )
            })
        {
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
    ) -> Option<AngleGroupMatch<Self>> {
        if !self.dialect.is_typescript() || !is_valid_ts_generic_open(tokens, annotations, open_pos)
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

        let role =
            if is_declaration_type_params(tokens, open_pos, close_pos, self.in_control_header) {
                EcmaScriptGroupRole::TypeParameters
            } else {
                EcmaScriptGroupRole::TypeArguments
            };

        if role == EcmaScriptGroupRole::TypeArguments && !should_layout_type_arguments(inner) {
            return None;
        }

        let effective = strip_trailing_inline_comments(inner);
        let explicit_comma = effective.last().is_some_and(is_comma);
        let is_type_params = role == EcmaScriptGroupRole::TypeParameters;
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
                dialect: self.dialect,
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
        if !self.dialect.is_typescript() || !self.is_statement_root() {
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

/// Format a top-level TypeScript `[export] [declare] type Name[<...>] = $T(expr) [$comment(...)]*`
/// statement so its right-hand side reuses TypeScript's structured type-alias layout.
/// Always returns `None` for JavaScript.
pub(super) fn format_type_alias_statement(
    tokens: &[TokenTree],
    context: EcmaScriptContext,
    mut format_lhs: impl FnMut(&[TokenTree]) -> syn::Result<FormattedCode>,
) -> Option<syn::Result<FormattedCode>> {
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
        push_trailing_inline_comments(tokens, matched.trailing_start, &mut out, &mut errors);
        match errors {
            Some(error) => Err(error),
            None => Ok(out),
        }
    })
}

impl EcmaScriptGroupRole {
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

fn is_object_destructuring(
    dialect: EcmaScriptDialect,
    parent_role: EcmaScriptGroupRole,
    tokens: &[TokenTree],
    pos: usize,
    inner: &[TokenTree],
) -> bool {
    if contains_semicolon(inner) || (dialect.is_typescript() && contains_mapped_type_bracket(inner))
    {
        return false;
    }
    // A default value after `=` inside a destructuring pattern is an object
    // literal, never a nested destructuring pattern (`const [x = { a: 1 }] = arr`).
    if pos > 0 && is_single_equals(tokens, pos - 1) {
        return false;
    }
    // Assignment or variable-declaration destructuring:
    // `const { a, b } = person`, `({ a, b } = person)`.
    // Guard against TS type annotations before `=` (`const x: { a: number } = val`,
    // `function f(o: { host: string } = ...)`).
    if is_single_equals(tokens, pos + 1) && (pos == 0 || is_js_var_decl_keyword(&tokens[pos - 1])) {
        return true;
    }
    // `for (const { a, b } of items)` / `for (let { a, b } in obj)` destructuring.
    if parent_role == EcmaScriptGroupRole::ControlHeader
        && (pos == 0 || is_js_var_decl_keyword(&tokens[pos - 1]))
        && tokens
            .get(pos + 1)
            .is_some_and(|token| is_ident(token, "of") || is_ident(token, "in"))
    {
        return true;
    }
    // Typed variable destructuring (TypeScript only): `const { a, b }: Props = obj`.
    if dialect.is_typescript()
        && pos > 0
        && is_js_var_decl_keyword(&tokens[pos - 1])
        && matches!(tokens.get(pos + 1), Some(TokenTree::Punct(p)) if p.as_char() == ':')
    {
        return true;
    }
    // Nested destructuring inside object destructuring: `const { data: { users } } = response`.
    if parent_role == EcmaScriptGroupRole::ObjectDestructuring
        && pos > 0
        && matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == ':')
    {
        return true;
    }
    // Nested destructuring inside array destructuring: `const [{ a, ...rest }] = items`,
    // `const [first, { a, ...rest }] = items`.
    if parent_role == EcmaScriptGroupRole::ArrayDestructuring
        && (pos == 0 || matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == ','))
    {
        return true;
    }
    // Parameter destructuring: `({ a, b }) => ...`, `function f({ a, b })`,
    // or TS `({ a, b }: Props) => ...`.
    if parent_role == EcmaScriptGroupRole::FunctionParameters
        && (pos == 0 || matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == ','))
        && matches!(tokens.get(pos + 1), None | Some(TokenTree::Punct(_)))
    {
        return true;
    }
    false
}

fn is_object_literal(
    dialect: EcmaScriptDialect,
    parent_role: EcmaScriptGroupRole,
    tokens: &[TokenTree],
    pos: usize,
    inner: &[TokenTree],
) -> bool {
    if matches!(
        parent_role,
        EcmaScriptGroupRole::TypeArguments | EcmaScriptGroupRole::TypeParameters
    ) {
        return false;
    }
    if contains_semicolon(inner)
        || starts_with_statement_keyword(dialect, inner)
        || (dialect.is_typescript() && contains_mapped_type_bracket(inner))
    {
        return false;
    }
    if pos == 0 {
        return matches!(
            parent_role,
            EcmaScriptGroupRole::CallArguments
                | EcmaScriptGroupRole::ArrayLiteral
                | EcmaScriptGroupRole::Parenthesized
        ) || (parent_role == EcmaScriptGroupRole::Statement
            && strip_trailing_inline_comments(tokens).len() == 1
            && looks_like_standalone_object_literal(inner));
    }
    // Never treat arrow-function bodies `() => { ... }` as object literals.
    if ends_with_fat_arrow(&tokens[..pos]) {
        return false;
    }
    // Never treat TypeScript `type Foo = { ... }` as a JS object literal.
    if dialect.is_typescript()
        && parent_role == EcmaScriptGroupRole::Statement
        && starts_with_type_alias_header(tokens)
    {
        return false;
    }

    match &tokens[pos - 1] {
        TokenTree::Punct(p) => match p.as_char() {
            '=' => is_single_equals(tokens, pos - 1),
            ':' => {
                parent_role == EcmaScriptGroupRole::ObjectLiteral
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
    dialect: EcmaScriptDialect,
    parent_role: EcmaScriptGroupRole,
    tokens: &[TokenTree],
    pos: usize,
    inner: &[TokenTree],
) -> bool {
    if parent_role == EcmaScriptGroupRole::UnstructuredBrace {
        return true;
    }
    // TypeScript mapped-type `[K in keyof T]`. Skipped in JavaScript so array
    // literals containing the `in` operator (`[key in obj, other in obj]`) stay arrays.
    if dialect.is_typescript() && inner.iter().any(|token| is_ident(token, "in")) {
        return true;
    }
    // Computed property key `{ [expr]: value }` (and TS `{ [expr]?: value }`)
    // inside an object literal or object destructuring pattern, or computed
    // method key `{ [expr](params) { ... } }` inside an object literal.
    if matches!(
        parent_role,
        EcmaScriptGroupRole::ObjectLiteral | EcmaScriptGroupRole::ObjectDestructuring
    ) && (matches!(tokens.get(pos + 1), Some(TokenTree::Punct(p)) if p.as_char() == ':')
        || (dialect.is_typescript()
            && matches!(tokens.get(pos + 1), Some(TokenTree::Punct(p)) if p.as_char() == '?')
            && matches!(tokens.get(pos + 2), Some(TokenTree::Punct(p)) if p.as_char() == ':')))
    {
        return true;
    }
    parent_role == EcmaScriptGroupRole::ObjectLiteral
        && matches!(
            tokens.get(pos + 1),
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
        )
        && (pos == 0
            || matches!(
                &tokens[pos - 1],
                TokenTree::Punct(p) if matches!(p.as_char(), ',' | '*')
            )
            || matches!(
                &tokens[pos - 1],
                TokenTree::Ident(id)
                    if matches!(id.to_string().as_str(), "async" | "static" | "get" | "set")
            ))
}

fn is_array_destructuring(
    dialect: EcmaScriptDialect,
    parent_role: EcmaScriptGroupRole,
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
    // `for (const [first, ...rest] of items)` / `for (let [k] in obj)` destructuring.
    if parent_role == EcmaScriptGroupRole::ControlHeader
        && (pos == 0 || is_js_var_decl_keyword(&tokens[pos - 1]))
        && tokens
            .get(pos + 1)
            .is_some_and(|token| is_ident(token, "of") || is_ident(token, "in"))
    {
        return true;
    }
    if dialect.is_typescript()
        && pos > 0
        && is_js_var_decl_keyword(&tokens[pos - 1])
        && matches!(tokens.get(pos + 1), Some(TokenTree::Punct(p)) if p.as_char() == ':')
    {
        return true;
    }
    if parent_role == EcmaScriptGroupRole::ObjectDestructuring
        && pos > 0
        && matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == ':')
    {
        return true;
    }
    if parent_role == EcmaScriptGroupRole::ArrayDestructuring
        && (pos == 0 || matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == ','))
    {
        return true;
    }
    // Parameter array destructuring: `function f([first, ...rest])`,
    // `([first, ...rest]) => ...`, or TS `function f([first, ...rest]: string[])`.
    if parent_role == EcmaScriptGroupRole::FunctionParameters
        && (pos == 0 || matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == ','))
        && matches!(tokens.get(pos + 1), None | Some(TokenTree::Punct(_)))
    {
        return true;
    }
    false
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EmptyContainerHugging {
    Disallow,
    Allow,
}

fn is_single_huggable_container(
    inner: &[TokenTree],
    empty: EmptyContainerHugging,
    accept_brace: impl FnOnce(&[TokenTree]) -> bool,
) -> bool {
    let [TokenTree::Group(container)] = inner else {
        return false;
    };
    let container_inner: Vec<TokenTree> = container.stream().into_iter().collect();
    if (empty == EmptyContainerHugging::Disallow && container_inner.is_empty())
        || group_has_explicit_newline(container, &container_inner)
        || contains_explicit_soft_break(&container_inner)
    {
        return false;
    }
    match container.delimiter() {
        Delimiter::Brace => accept_brace(&container_inner),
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
    dialect: EcmaScriptDialect,
    tokens: &[TokenTree],
    pos: usize,
    inner: &[TokenTree],
    in_control_header: bool,
) -> bool {
    // Arrow function parameters: `(...) =>` (and TS `(...): Ret =>`).
    if followed_by_fat_arrow_or_return_arrow(dialect, tokens, pos + 1) {
        return true;
    }
    // `function[*][ name][<T>](...)` (`<T>` in TypeScript only).
    if preceded_by_function_header(dialect, tokens, pos) {
        return true;
    }
    // Constructor or method signature: `[modifiers] [*][#]name[<T>](...)`
    if preceded_by_method_header(dialect, tokens, pos)
        && (in_control_header
            || followed_by_method_body_brace(dialect, tokens, pos + 1)
            || (pos > 0 && is_ident(&tokens[pos - 1], "constructor"))
            || (dialect.is_typescript()
                && (matches!(tokens.get(pos + 1), Some(TokenTree::Punct(p)) if p.as_char() == ':')
                    || contains_parameter_colon(inner))))
    {
        return true;
    }
    false
}

fn followed_by_method_body_brace(
    dialect: EcmaScriptDialect,
    tokens: &[TokenTree],
    start: usize,
) -> bool {
    let start = skip_inline_comments(tokens, start);
    if matches!(
        tokens.get(start),
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace
    ) {
        return true;
    }
    if dialect.is_typescript()
        && matches!(tokens.get(start), Some(TokenTree::Punct(p)) if p.as_char() == ':')
    {
        for index in start + 1..tokens.len() {
            match &tokens[index] {
                TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => return true,
                TokenTree::Punct(p) if matches!(p.as_char(), ';' | ',') => return false,
                TokenTree::Punct(p) if p.as_char() == '=' && is_fat_arrow_at(tokens, index) => {
                    return false;
                }
                _ => {}
            }
        }
    }
    false
}

fn followed_by_fat_arrow_or_return_arrow(
    dialect: EcmaScriptDialect,
    tokens: &[TokenTree],
    start: usize,
) -> bool {
    if start >= tokens.len() {
        return false;
    }
    if is_fat_arrow_at(tokens, start) {
        return true;
    }
    if dialect.is_typescript()
        && matches!(&tokens[start], TokenTree::Punct(p) if p.as_char() == ':')
    {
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

fn preceded_by_function_header(
    dialect: EcmaScriptDialect,
    tokens: &[TokenTree],
    pos: usize,
) -> bool {
    let mut cursor = pos;
    // Skip optional TypeScript `<...>` type parameter list.
    if dialect.is_typescript()
        && cursor > 0
        && matches!(&tokens[cursor - 1], TokenTree::Punct(p) if p.as_char() == '>')
    {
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

fn preceded_by_method_header(dialect: EcmaScriptDialect, tokens: &[TokenTree], pos: usize) -> bool {
    let segment_start = tokens[..pos]
        .iter()
        .rposition(|token| is_comma(token) || is_semicolon(token))
        .map_or(0, |sep| sep + 1);
    let segment_start = skip_inline_comments(tokens, segment_start);
    let mut cursor = pos;
    if dialect.is_typescript()
        && cursor > segment_start
        && matches!(&tokens[cursor - 1], TokenTree::Punct(p) if p.as_char() == '>')
    {
        let Some(open) =
            skip_balanced_angles_backwards(&tokens[segment_start..], cursor - segment_start - 1)
        else {
            return false;
        };
        cursor = segment_start + open;
    }
    let mut before_name = if cursor > segment_start
        && matches!(&tokens[cursor - 1], TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket)
    {
        cursor - 1
    } else {
        let Some(before) = consume_ident_or_name_interp_backwards(
            &tokens[segment_start..],
            cursor - segment_start,
        ) else {
            return false;
        };
        if cursor - (segment_start + before) == 1
            && matches!(
                &tokens[segment_start + before],
                TokenTree::Ident(id)
                    if matches!(
                        id.to_string().as_str(),
                        "if" | "for" | "while" | "switch" | "catch" | "with"
                    )
            )
        {
            return false;
        }
        segment_start + before
    };
    // Optional ES2022 private method marker `#` (`#collect(...)`, `*#gen(...)`).
    if before_name > segment_start
        && matches!(&tokens[before_name - 1], TokenTree::Punct(p) if p.as_char() == '#')
    {
        before_name -= 1;
    }
    // Optional generator method marker `*` (`*gen(...)`, `async *gen(...)`, `*[sym](...)`).
    if before_name > segment_start
        && matches!(&tokens[before_name - 1], TokenTree::Punct(p) if p.as_char() == '*')
    {
        before_name -= 1;
    }
    tokens[segment_start..before_name].iter().all(|token| {
        let TokenTree::Ident(id) = token else {
            return false;
        };
        let word = id.to_string();
        matches!(
            word.as_str(),
            "export" | "default" | "async" | "static" | "get" | "set"
        ) || (dialect.is_typescript()
            && matches!(
                word.as_str(),
                "declare"
                    | "public"
                    | "private"
                    | "protected"
                    | "abstract"
                    | "override"
                    | "readonly"
            ))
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
    if followed_by_params
        && preceded_by_method_header(EcmaScriptDialect::TypeScript, tokens, close_pos + 1)
    {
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
    if !is_spans_adjacent(&tokens[open_pos - 1], &tokens[open_pos]) {
        return false;
    }
    !contains_non_generic_operator(&tokens[open_pos + 1..close_pos])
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
    last_comma_item_starts_with(tokens, is_spread_start)
}

fn loop_body_starts_with_rest(tokens: &[TokenTree]) -> bool {
    single_for_loop_body_starts_with(tokens, is_spread_start)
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

fn starts_with_statement_keyword(dialect: EcmaScriptDialect, tokens: &[TokenTree]) -> bool {
    let first_pos = skip_inline_comments(tokens, 0);
    let Some(TokenTree::Ident(id)) = tokens.get(first_pos) else {
        return false;
    };
    let next_pos = skip_inline_comments(tokens, first_pos + 1);
    // Property key (`{ type: 'click' }`, `{ class: 'btn' }`) or shorthand
    // (`{ type, id }`) is an object literal property, not a statement.
    if matches!(
        tokens.get(next_pos),
        Some(TokenTree::Punct(p)) if matches!(p.as_char(), ':' | ',')
    ) {
        return false;
    }
    let word = id.to_string();
    let is_common_kw = matches!(
        word.as_str(),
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
            | "enum"
            | "function"
    );
    let is_ts_only_kw = dialect.is_typescript()
        && next_pos < tokens.len()
        && matches!(word.as_str(), "interface" | "type");
    is_common_kw || is_ts_only_kw
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StandaloneObjectItemKind {
    BareIdentColon,
    UnambiguousProperty,
}

fn contains_semicolon_recursive(tokens: &[TokenTree]) -> bool {
    let mut index = 0;
    while index < tokens.len() {
        // Skip `$for(pat in expr; separator = ...)` header's `;` option separator.
        if matches!(&tokens[index], TokenTree::Punct(p) if p.as_char() == '$')
            && tokens.get(index + 1).is_some_and(|t| is_ident(t, "for"))
            && matches!(
                tokens.get(index + 2),
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
            )
        {
            index += 3;
            continue;
        }
        match &tokens[index] {
            TokenTree::Punct(p) if p.as_char() == ';' => return true,
            TokenTree::Group(g) => {
                let inner: Vec<TokenTree> = g.stream().into_iter().collect();
                if contains_semicolon_recursive(&inner) {
                    return true;
                }
            }
            _ => {}
        }
        index += 1;
    }
    false
}

fn starts_with_disallowed_property_value_keyword(tokens: &[TokenTree]) -> bool {
    let first = skip_inline_comments(tokens, 0);
    matches!(
        tokens.get(first),
        Some(TokenTree::Ident(id))
            if matches!(
                id.to_string().as_str(),
                "for"
                    | "while"
                    | "if"
                    | "switch"
                    | "try"
                    | "do"
                    | "with"
                    | "return"
                    | "throw"
                    | "const"
                    | "let"
                    | "var"
                    | "class"
                    | "function"
            )
    )
}

fn classify_standalone_object_item(item: &[TokenTree]) -> Option<StandaloneObjectItemKind> {
    let start = skip_inline_comments(item, 0);
    let trimmed = strip_trailing_inline_comments(&item[start..]);
    if trimmed.is_empty() {
        return None;
    }
    if is_spread_start(trimmed, 0) {
        return Some(StandaloneObjectItemKind::UnambiguousProperty);
    }
    // `$for(...) { ... }`, `$if(...) { ... }`, `$C(...)`, `$L(...)`
    if matches!(&trimmed[0], TokenTree::Punct(p) if p.as_char() == '$')
        && trimmed.get(1).is_some_and(|next| {
            is_ident(next, "for")
                || is_ident(next, "if")
                || is_ident(next, "C")
                || is_ident(next, "L")
        })
    {
        return Some(StandaloneObjectItemKind::UnambiguousProperty);
    }
    // Computed key `[expr]: value`, literal key `"a": value` / `0: value`, or `$S(...): value`.
    let (after_key, kind) = if matches!(
        &trimmed[0],
        TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket
    ) || matches!(&trimmed[0], TokenTree::Literal(_))
    {
        (1, StandaloneObjectItemKind::UnambiguousProperty)
    } else if matches!(&trimmed[0], TokenTree::Punct(p) if p.as_char() == '$')
        && trimmed.get(1).is_some_and(|next| is_ident(next, "S"))
        && matches!(
            trimmed.get(2),
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
        )
    {
        (3, StandaloneObjectItemKind::UnambiguousProperty)
    } else {
        let after_ident = consume_ident_or_name_interp(trimmed, 0)?;
        (after_ident, StandaloneObjectItemKind::BareIdentColon)
    };

    let colon_pos = skip_inline_comments(trimmed, after_key);
    if !matches!(trimmed.get(colon_pos), Some(TokenTree::Punct(p)) if p.as_char() == ':') {
        return None;
    }
    let value = strip_trailing_inline_comments(&trimmed[colon_pos + 1..]);
    let value_start = skip_inline_comments(value, 0);
    let value = &value[value_start..];
    if value.is_empty() || starts_with_disallowed_property_value_keyword(value) {
        return None;
    }
    Some(kind)
}

fn looks_like_standalone_object_literal(inner: &[TokenTree]) -> bool {
    if inner.is_empty() || contains_semicolon_recursive(inner) {
        return false;
    }
    let effective = strip_trailing_inline_comments(inner);
    let has_comma = effective.iter().any(is_comma);
    let effective_no_trailing_comma = if effective.last().is_some_and(is_comma) {
        &effective[..effective.len() - 1]
    } else {
        effective
    };
    if effective_no_trailing_comma.is_empty() {
        return false;
    }

    let mut count = 0usize;
    let mut single_kind = None;
    for part in effective_no_trailing_comma.split(is_comma) {
        let Some(kind) = classify_standalone_object_item(part) else {
            return false;
        };
        count += 1;
        if count == 1 {
            single_kind = Some(kind);
        }
    }
    if count == 0 {
        return false;
    }
    // Single bare `label: expr` with no comma is ambiguous with a JS labeled
    // statement (`{ label: veryLongFunctionCall() }`); stay conservative.
    !(count == 1 && !has_comma && single_kind == Some(StandaloneObjectItemKind::BareIdentColon))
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

    fn macro_lang_for(dialect: EcmaScriptDialect) -> MacroLang {
        match dialect {
            EcmaScriptDialect::JavaScript => MacroLang::JavaScript,
            EcmaScriptDialect::TypeScript => MacroLang::TypeScript,
        }
    }

    fn group_role_at(
        parent: EcmaScriptContext,
        source: &str,
        position: usize,
    ) -> EcmaScriptGroupRole {
        let toks = tokens(source);
        let annotations = annotate_tokens(&toks, macro_lang_for(parent.dialect));
        let TokenTree::Group(group) = &toks[position] else {
            panic!("expected group at position {position}");
        };
        let inner: Vec<TokenTree> = group.stream().into_iter().collect();
        parent
            .enter_group(&toks, position, group, annotations[position], &inner)
            .role
    }

    fn ts_brace_role(source: &str, position: usize) -> EcmaScriptGroupRole {
        group_role_at(
            EcmaScriptContext::statement(EcmaScriptDialect::TypeScript),
            source,
            position,
        )
    }

    fn js_brace_role(source: &str, position: usize) -> EcmaScriptGroupRole {
        group_role_at(
            EcmaScriptContext::statement(EcmaScriptDialect::JavaScript),
            source,
            position,
        )
    }

    #[test]
    fn classifies_object_literals_destructuring_and_conservative_braces() {
        assert_eq!(
            ts_brace_role("const config = { timeout: 5000, retries: 3 }", 3),
            EcmaScriptGroupRole::ObjectLiteral
        );
        assert_eq!(
            ts_brace_role("export default { host: 1 }", 2),
            EcmaScriptGroupRole::ObjectLiteral
        );
        assert_eq!(
            ts_brace_role("const { name, age } = person", 1),
            EcmaScriptGroupRole::ObjectDestructuring
        );
        assert_eq!(
            ts_brace_role("type Readonly = { readonly [K in keyof T]: T[K]; }", 3),
            EcmaScriptGroupRole::UnstructuredBrace
        );
        assert_eq!(
            ts_brace_role("const map: { [K in keyof T]: T[K] } = obj", 3),
            EcmaScriptGroupRole::UnstructuredBrace
        );
        assert_eq!(
            ts_brace_role("const x: { a: number } = val", 3),
            EcmaScriptGroupRole::UnstructuredBrace
        );
        assert_eq!(
            ts_brace_role("const f = () => { return 1; }", 6),
            EcmaScriptGroupRole::UnstructuredBrace
        );
        let type_args = EcmaScriptContext {
            dialect: EcmaScriptDialect::TypeScript,
            role: EcmaScriptGroupRole::TypeArguments,
            layout: true,
            in_control_header: false,
        };
        assert_eq!(
            group_role_at(type_args, "string, { a: string, b: number }", 2),
            EcmaScriptGroupRole::UnstructuredBrace
        );
    }

    #[test]
    fn treats_keyword_property_keys_as_object_literals_in_both_dialects() {
        assert_eq!(
            js_brace_role("const ev = { type: 1, id: 2 }", 3),
            EcmaScriptGroupRole::ObjectLiteral
        );
        assert_eq!(
            ts_brace_role("const ev = { type: 1, id: 2 }", 3),
            EcmaScriptGroupRole::ObjectLiteral
        );
        assert_eq!(
            js_brace_role("const ev = { type, id }", 3),
            EcmaScriptGroupRole::ObjectLiteral
        );
        assert_eq!(
            ts_brace_role("const ev = { type, id }", 3),
            EcmaScriptGroupRole::ObjectLiteral
        );
        assert_eq!(
            js_brace_role("const ev = { type }", 3),
            EcmaScriptGroupRole::ObjectLiteral
        );
        assert_eq!(
            ts_brace_role("const ev = { type }", 3),
            EcmaScriptGroupRole::ObjectLiteral
        );
        assert_eq!(
            js_brace_role("const ev = { class: 1, return: 2 }", 3),
            EcmaScriptGroupRole::ObjectLiteral
        );
        // `type` is an ordinary variable in JavaScript, not a TS type alias header.
        assert_eq!(
            js_brace_role("type = { host: 1 }", 2),
            EcmaScriptGroupRole::ObjectLiteral
        );
        // Standalone object literal fragment (e.g., parameter default or field initializer).
        assert_eq!(
            js_brace_role("{ host: 1, port: 2 }", 0),
            EcmaScriptGroupRole::ObjectLiteral
        );
        assert_eq!(
            js_brace_role("{ ...defaults, port: 2 }", 0),
            EcmaScriptGroupRole::ObjectLiteral
        );
        // Bare block without property colons or spread stays unstructured.
        assert_eq!(
            js_brace_role("{ run() }", 0),
            EcmaScriptGroupRole::UnstructuredBrace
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
                EcmaScriptContext::statement(EcmaScriptDialect::TypeScript)
                    .match_angle_group(&toks, &annotations, open)
                    .is_none(),
                "should reject {src}"
            );
            assert_eq!(
                EcmaScriptContext::statement(EcmaScriptDialect::TypeScript).annotate_punctuation(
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
    fn javascript_disables_ts_only_generics_aliases_and_mapped_types() {
        let js_ctx = EcmaScriptContext::statement(EcmaScriptDialect::JavaScript);

        // Angle groups are never matched in JavaScript, even with forced GenericOpen annotations.
        let generic_like = tokens("const r = Box<Alpha, Beta>(x)");
        let fake_annotations = annotate_tokens(&generic_like, MacroLang::TypeScript);
        let open = generic_like
            .iter()
            .position(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == '<'))
            .unwrap();
        let close = generic_like
            .iter()
            .position(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == '>'))
            .unwrap();
        assert!(
            js_ctx
                .match_angle_group(&generic_like, &fake_annotations, open)
                .is_none()
        );
        assert_eq!(
            js_ctx.annotate_punctuation(
                &generic_like,
                &fake_annotations,
                open,
                fake_annotations[open]
            ),
            TokenAnnotation::Normal
        );
        assert_eq!(
            js_ctx.annotate_punctuation(
                &generic_like,
                &fake_annotations,
                close,
                fake_annotations[close]
            ),
            TokenAnnotation::Normal
        );

        // Type aliases are never matched in JavaScript.
        let alias = tokens("export type Account = $T(ty)");
        assert!(js_ctx.match_type_alias_rhs(&alias).is_none());
        assert!(
            format_type_alias_statement(&alias, js_ctx, |_| Ok(FormattedCode::new())).is_none()
        );

        // `[key in obj, other in obj]` stays ArrayLiteral in JavaScript (not TS mapped type).
        assert_eq!(
            group_role_at(js_ctx, "const flags = [key in obj, other in obj]", 3),
            EcmaScriptGroupRole::ArrayLiteral
        );

        // Typed destructuring (`const { a }: T = x`) and `[k]?: v` are TS-only.
        assert_eq!(
            js_brace_role("const { a }: T = x", 1),
            EcmaScriptGroupRole::UnstructuredBrace
        );
        assert_eq!(
            group_role_at(js_ctx, "const [a]: T = x", 1),
            EcmaScriptGroupRole::ArrayLiteral
        );
        let js_obj = EcmaScriptContext {
            dialect: EcmaScriptDialect::JavaScript,
            role: EcmaScriptGroupRole::ObjectLiteral,
            layout: true,
            in_control_header: false,
        };
        assert_eq!(
            group_role_at(js_obj, "[key]: value", 0),
            EcmaScriptGroupRole::Parenthesized
        );
        assert_eq!(
            group_role_at(js_obj, "[key]?: value", 0),
            EcmaScriptGroupRole::ArrayLiteral
        );
        let ts_obj = EcmaScriptContext {
            dialect: EcmaScriptDialect::TypeScript,
            role: EcmaScriptGroupRole::ObjectLiteral,
            layout: true,
            in_control_header: false,
        };
        assert_eq!(
            group_role_at(ts_obj, "[key]?: value", 0),
            EcmaScriptGroupRole::Parenthesized
        );
    }

    #[test]
    fn distinguishes_type_parameters_from_type_arguments() {
        let ts_ctx = EcmaScriptContext::statement(EcmaScriptDialect::TypeScript);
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
            let matched = ts_ctx
                .match_angle_group(&fn_toks, &fn_ann, open)
                .unwrap_or_else(|| panic!("expected TypeParameters for {src}"));
            assert_eq!(
                matched.child_policy.role,
                EcmaScriptGroupRole::TypeParameters
            );
        }

        let call_toks = tokens("const res = identity<FirstType, SecondType>(x)");
        let call_ann = annotate_tokens(&call_toks, MacroLang::TypeScript);
        let open = call_toks
            .iter()
            .position(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == '<'))
            .unwrap();
        let matched = ts_ctx
            .match_angle_group(&call_toks, &call_ann, open)
            .expect("call type arguments should match");
        assert_eq!(
            matched.child_policy.role,
            EcmaScriptGroupRole::TypeArguments
        );
    }

    #[test]
    fn single_destructured_parameter_hugs_outer_parens() {
        let js_ctx = EcmaScriptContext::statement(EcmaScriptDialect::JavaScript);

        for (src, pos) in [
            ("function connect({ host, port })", 2),
            ("const f = ({ a, ...rest }) => a", 3),
            ("function unpack([first, ...rest])", 2),
        ] {
            let toks = tokens(src);
            let ann = annotate_tokens(&toks, MacroLang::JavaScript);
            let TokenTree::Group(group) = &toks[pos] else {
                panic!("expected param group at {pos} in {src}");
            };
            let inner: Vec<TokenTree> = group.stream().into_iter().collect();
            let ctx = js_ctx.enter_group(&toks, pos, group, ann[pos], &inner);
            assert_eq!(ctx.role, EcmaScriptGroupRole::FunctionParameters, "{src}");
            assert!(
                ctx.layout_spec(group, &inner, "(", ")").is_none(),
                "single destructured param should hug outer parens: {src}"
            );
        }

        // Default initializer (`{ a, b } = {}`) has >1 token and uses normal Delimited layout.
        let with_default = tokens("function connect({ host, port } = {})");
        let ann = annotate_tokens(&with_default, MacroLang::JavaScript);
        let TokenTree::Group(group) = &with_default[2] else {
            panic!("expected param group");
        };
        let inner: Vec<TokenTree> = group.stream().into_iter().collect();
        let ctx = js_ctx.enter_group(&with_default, 2, group, ann[2], &inner);
        assert!(matches!(
            ctx.layout_spec(group, &inner, "(", ")"),
            Some(LayoutPlan::Delimited(_))
        ));
    }

    #[test]
    fn recognizes_private_and_generator_method_headers_in_javascript() {
        let js_header = EcmaScriptContext::control_header(EcmaScriptDialect::JavaScript);
        for (src, pos) in [
            ("#collect(first, ...rest)", 2),
            ("*gen(first, ...rest)", 2),
            ("async *gen(first, ...rest)", 3),
            ("static async *#gen(first, ...rest)", 5),
        ] {
            let toks = tokens(src);
            let ann = annotate_tokens(&toks, MacroLang::JavaScript);
            let TokenTree::Group(group) = &toks[pos] else {
                panic!("expected param group at {pos} in {src}");
            };
            let inner: Vec<TokenTree> = group.stream().into_iter().collect();
            let ctx = js_header.enter_group(&toks, pos, group, ann[pos], &inner);
            assert_eq!(ctx.role, EcmaScriptGroupRole::FunctionParameters, "{src}");
            let Some(LayoutPlan::Delimited(layout)) = ctx.layout_spec(group, &inner, "(", ")")
            else {
                panic!("expected delimited layout for {src}");
            };
            assert_eq!(layout.trailing_comma, TrailingCommaPolicy::Never, "{src}");
        }

        // Private method CALL (`this.#collect(a, ...spread)`) stays CallArguments.
        let js_stmt = EcmaScriptContext::statement(EcmaScriptDialect::JavaScript);
        assert_eq!(
            group_role_at(js_stmt, "this.#collect(a, ...spread)", 4),
            EcmaScriptGroupRole::CallArguments
        );
    }

    #[test]
    fn rest_elements_forbid_trailing_commas_in_parameters_destructuring_and_loops() {
        let ts_ctx = EcmaScriptContext::statement(EcmaScriptDialect::TypeScript);
        let param_toks = tokens("function f(a: string, ...rest: string[]): void");
        let param_ann = annotate_tokens(&param_toks, MacroLang::TypeScript);
        let TokenTree::Group(group) = &param_toks[2] else {
            panic!("expected param group");
        };
        let inner: Vec<TokenTree> = group.stream().into_iter().collect();
        let ctx = ts_ctx.enter_group(&param_toks, 2, group, param_ann[2], &inner);
        assert_eq!(ctx.role, EcmaScriptGroupRole::FunctionParameters);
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
        let loop_ctx = ts_ctx.enter_group(&rest_loop, 2, loop_group, rest_ann[2], &loop_inner);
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
        let obj_destr = EcmaScriptContext {
            dialect: EcmaScriptDialect::TypeScript,
            role: EcmaScriptGroupRole::ObjectDestructuring,
            layout: true,
            in_control_header: false,
        };
        assert_eq!(
            group_role_at(obj_destr, "items = [first, ...spread]", 2),
            EcmaScriptGroupRole::ArrayLiteral
        );

        // Array destructuring inside function parameters forbids trailing comma after rest.
        let fn_params = EcmaScriptContext {
            dialect: EcmaScriptDialect::TypeScript,
            role: EcmaScriptGroupRole::FunctionParameters,
            layout: true,
            in_control_header: false,
        };
        assert_eq!(
            group_role_at(fn_params, "[first, ...rest]: string[]", 0),
            EcmaScriptGroupRole::ArrayDestructuring
        );
    }

    #[test]
    fn recognizes_ternary_object_literals_and_skips_manual_soft_breaks() {
        let ternary = tokens("cond ? { a: 1 } : { b: 2 }");
        assert_eq!(
            ts_brace_role("cond ? { a: 1 } : { b: 2 }", 2),
            EcmaScriptGroupRole::ObjectLiteral
        );
        assert_eq!(
            ts_brace_role("cond ? { a: 1 } : { b: 2 }", 4),
            EcmaScriptGroupRole::ObjectLiteral
        );
        assert_eq!(
            js_brace_role("cond ? { a: 1 } : { b: 2 }", 2),
            EcmaScriptGroupRole::ObjectLiteral
        );
        assert_eq!(
            js_brace_role("cond ? { a: 1 } : { b: 2 }", 4),
            EcmaScriptGroupRole::ObjectLiteral
        );
        assert!(!has_matching_ternary_question(&ternary[..1]));

        let manual = tokens("call($W first, $W second)");
        let annotations = annotate_tokens(&manual, MacroLang::TypeScript);
        let TokenTree::Group(group) = &manual[1] else {
            panic!("expected call group");
        };
        let inner: Vec<TokenTree> = group.stream().into_iter().collect();
        let ctx = EcmaScriptContext::statement(EcmaScriptDialect::TypeScript).enter_group(
            &manual,
            1,
            group,
            annotations[1],
            &inner,
        );
        assert!(ctx.layout_spec(group, &inner, "(", ")").is_none());

        // Single object containing manual `$W` must not be hugged.
        let manual_hug = tokens("createClient({ $W host: 1, $W port: 2 })");
        let TokenTree::Group(hug_group) = &manual_hug[1] else {
            panic!("expected hug call group");
        };
        let hug_inner: Vec<TokenTree> = hug_group.stream().into_iter().collect();
        assert!(!is_single_huggable_container(
            &hug_inner,
            EmptyContainerHugging::Disallow,
            |arg_inner| is_object_literal(
                EcmaScriptDialect::TypeScript,
                EcmaScriptGroupRole::CallArguments,
                &hug_inner,
                0,
                arg_inner,
            )
        ));
    }

    #[test]
    fn matches_type_alias_rhs_only_for_exact_type_interpolation() {
        let ts_ctx = EcmaScriptContext::statement(EcmaScriptDialect::TypeScript);
        let simple = tokens("export type Account<T> = $T(union_ty) $comment(\"note\")");
        let matched = ts_ctx
            .match_type_alias_rhs(&simple)
            .expect("exact $T RHS should match");
        assert_eq!(matched.lhs_end, 6);
        assert_eq!(matched.trailing_start, 10);

        let compound = tokens("type Account = $T(left) | $T(right)");
        assert!(ts_ctx.match_type_alias_rhs(&compound).is_none());
    }

    #[test]
    fn standalone_object_literals_reject_labeled_blocks_ternaries_and_loops() {
        // Valid standalone object literals (including trailing inline comments).
        for src in [
            "{ a: 1, b: 2 }",
            "{ a: 1, b: 2 } $comment(\"note\")",
            "{ \"a\": 1 }",
            "{ $S(\"a\"): 1 }",
            "{ [k]: 1 }",
            "{ ...defaults }",
            "{ $for(item in items; separator = \", \") { $N(*item): 1 } }",
            "{ a: 1, }",
        ] {
            assert_eq!(
                js_brace_role(src, 0),
                EcmaScriptGroupRole::ObjectLiteral,
                "expected ObjectLiteral for {src}"
            );
        }

        // Ambiguous labeled statements, loops, semicolons, and ternaries stay UnstructuredBrace.
        for src in [
            "{ label: veryLongFunctionCall() }",
            "{ loopLabel: for (const x of xs) { run(x); } }",
            "{ cond ? veryLongFirstBranch() : veryLongSecondBranch() }",
            "{ a: 1, b: for (const x of xs) {} }",
            "{ a: 1, , b: 2 }",
            "{ , }",
        ] {
            assert_eq!(
                js_brace_role(src, 0),
                EcmaScriptGroupRole::UnstructuredBrace,
                "expected UnstructuredBrace for {src}"
            );
        }
    }

    #[test]
    fn classifies_empty_body_object_literal_methods_for_of_destructuring_and_computed_keys() {
        let js_stmt = EcmaScriptContext::statement(EcmaScriptDialect::JavaScript);
        // Empty-body class method (`collect(a, ...rest) {}`).
        assert_eq!(
            group_role_at(js_stmt, "collect(first, ...rest) {}", 1),
            EcmaScriptGroupRole::FunctionParameters
        );
        // Empty-body TS method with return type (`collect(a: string, ...rest: string[]): void {}`).
        let ts_stmt = EcmaScriptContext::statement(EcmaScriptDialect::TypeScript);
        assert_eq!(
            group_role_at(ts_stmt, "collect(a: string, ...rest: string[]): void {}", 1),
            EcmaScriptGroupRole::FunctionParameters
        );
        // Object-literal method after prior property (`a: 1, collect(first, ...rest) { ... }`).
        let js_obj = EcmaScriptContext {
            dialect: EcmaScriptDialect::JavaScript,
            role: EcmaScriptGroupRole::ObjectLiteral,
            layout: true,
            in_control_header: false,
        };
        assert_eq!(
            group_role_at(js_obj, "a: 1, collect(first, ...rest) { return first; }", 5),
            EcmaScriptGroupRole::FunctionParameters
        );
        assert_eq!(
            group_role_at(js_obj, "[sym](first, ...rest) { return first; }", 0),
            EcmaScriptGroupRole::Parenthesized
        );
        assert_eq!(
            group_role_at(js_obj, "[sym](first, ...rest) { return first; }", 1),
            EcmaScriptGroupRole::FunctionParameters
        );
        // `with (obj) {}` must not become FunctionParameters.
        assert_eq!(
            group_role_at(js_stmt, "with (obj) {}", 1),
            EcmaScriptGroupRole::Parenthesized
        );

        // `for (const [...] of items)` and `for (const { ... } of items)` inside ControlHeader.
        let js_ctrl = EcmaScriptContext {
            dialect: EcmaScriptDialect::JavaScript,
            role: EcmaScriptGroupRole::ControlHeader,
            layout: false,
            in_control_header: false,
        };
        assert_eq!(
            group_role_at(js_ctrl, "const [first, ...rest] of items", 1),
            EcmaScriptGroupRole::ArrayDestructuring
        );
        assert_eq!(
            group_role_at(js_ctrl, "const { a, b } of items", 1),
            EcmaScriptGroupRole::ObjectDestructuring
        );

        // Computed key inside ObjectDestructuring stays Parenthesized (not ArrayLiteral).
        let js_destr = EcmaScriptContext {
            dialect: EcmaScriptDialect::JavaScript,
            role: EcmaScriptGroupRole::ObjectDestructuring,
            layout: true,
            in_control_header: false,
        };
        assert_eq!(
            group_role_at(js_destr, "[computedKey]: alias, ...rest", 0),
            EcmaScriptGroupRole::Parenthesized
        );

        // Empty single destructured parameter hugs outer parens (`function f({})`, `function f([])`).
        for src in ["function f({})", "function f([])"] {
            let toks = tokens(src);
            let ann = annotate_tokens(&toks, MacroLang::JavaScript);
            let TokenTree::Group(group) = &toks[2] else {
                panic!("expected param group in {src}");
            };
            let inner: Vec<TokenTree> = group.stream().into_iter().collect();
            let ctx = js_stmt.enter_group(&toks, 2, group, ann[2], &inner);
            assert_eq!(ctx.role, EcmaScriptGroupRole::FunctionParameters, "{src}");
            assert!(
                ctx.layout_spec(group, &inner, "(", ")").is_none(),
                "empty destructured param should hug outer parens: {src}"
            );
        }

        // `{ type $comment("kind") }` stays ObjectLiteral in TypeScript.
        assert_eq!(
            ts_brace_role("const ev = { type $comment(\"kind\") }", 3),
            EcmaScriptGroupRole::ObjectLiteral
        );
    }
}
