//! Rust-owned delimiter, generic/turbofish, closure-pipe, and `= rhs`
//! classification for `sigil_quote!(Rust { ... })`.
//!
//! Operates strictly on proc-macro token trees so syntax-aware grouping,
//! trailing-comma caps (`..defaults`, `..`, non-`vec!` macros), single-argument
//! call hugging, closure pipe spacing, and inline brace padding stay
//! target-owned without leaking Rust rules into the shared renderer or generic
//! macro walker.

use proc_macro2::{Delimiter, Group, Spacing, TokenTree};

use super::annotate::{CONTROL_FLOW_KEYWORDS, TokenAnnotation};
use super::recovery::combine;
use super::spacing::MacroSpacingPolicy;
use super::util::{
    AngleGroupMatch, angle_group_has_explicit_newline, consume_ident_or_name_interp_backwards,
    contains_explicit_soft_break, contains_semicolon, find_matching_generic_close,
    find_matching_generic_open, group_has_explicit_newline, is_comma, is_fat_arrow_at, is_ident,
    is_single_comma_for_loop, is_single_equals, is_spans_adjacent, last_comma_item_starts_with,
    push_trailing_inline_comments, single_for_loop_body_starts_with, skip_balanced_angles,
    skip_balanced_angles_backwards, skip_inline_comments, strip_trailing_inline_comments,
};
use crate::ir::{
    DelimitedLayout, DelimitedLoopLayout, FormattedCode, LayoutEdgesPlan, LayoutForceBreak,
    LayoutPlan, LoopTrailingCommaCap, SingleItemTrailingComma, SingletonCommaPolicy,
    TrailingCommaPolicy,
};

/// Active Rust syntactic context threaded through `MacroSpacingPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RustContext {
    role: RustGroupRole,
    layout: bool,
    in_control_header: bool,
}

/// Syntactic role of a Rust delimited token region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RustGroupRole {
    Statement,
    CallArguments,
    FunctionParameters,
    TypeParameters,
    TypeArguments,
    /// Bare `vec![a, b, c]` — array-like macro invocation (allows `IfBroken` trailing comma).
    VecMacroArguments,
    /// Paren or non-bare-`vec!` bracket macro invocations (`format!(...)`, `println!(...)`,
    /// `assert_eq!(...)`, `std::vec![...]`, `my_macro![...]`) — wrap on commas without
    /// trailing commas.
    MacroArguments,
    StructLiteral,
    StructPattern,
    ArrayLiteral,
    Tuple,
    ControlHeader,
    /// Outer `#[...]` / `#![...]` attribute and any nested attribute arguments
    /// (`#[allow(...)]`, `#[cfg(all(...))]`) — kept conservatively unstructured.
    Attribute,
    Parenthesized,
    /// Conservative fallback for brace groups that are not struct literals or
    /// struct patterns (block expressions, closure bodies, `use a::{b, c}`,
    /// brace macros).
    UnstructuredBrace,
}

/// Matched top-level `let` / `const` / `static` / `type` `= rhs` statement.
struct AttachedEqualsMatch {
    eq_pos: usize,
    rhs_end: usize,
}

impl RustContext {
    pub(super) const fn statement() -> Self {
        Self {
            role: RustGroupRole::Statement,
            layout: false,
            in_control_header: false,
        }
    }

    pub(super) const fn control_header() -> Self {
        Self {
            role: RustGroupRole::Statement,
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
        matches!(self.role, RustGroupRole::Statement) && !self.layout && !self.in_control_header
    }

    pub(super) const fn is_struct_like(self) -> bool {
        matches!(
            self.role,
            RustGroupRole::StructLiteral | RustGroupRole::StructPattern
        )
    }

    pub(super) const fn break_after_comma(self) -> bool {
        self.layout && self.role.has_comma_items()
    }

    pub(super) fn loop_trailing_comma_cap(self, body_tokens: &[TokenTree]) -> LoopTrailingCommaCap {
        if matches!(self.role, RustGroupRole::MacroArguments)
            || (self.is_struct_like() && is_dot_dot_start(body_tokens, 0))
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
        let role = classify_group_role(self.role, tokens, pos, group, annotation, inner);
        Self {
            role,
            layout: self.layout,
            in_control_header: false,
        }
    }

    /// Return whether a non-layout Rust brace group should receive single-line
    /// inner padding spaces (`{ a + b }`, `unsafe { x }`, `my_macro! { a, b }`)
    /// while keeping empty `{}`, manual `$W` groups, and `use mod::{A, B}` tight.
    pub(super) fn pads_inline_braces(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        inner: &[TokenTree],
    ) -> bool {
        if group.delimiter() != Delimiter::Brace
            || inner.is_empty()
            || group_has_explicit_newline(group, inner)
            || contains_explicit_soft_break(inner)
        {
            return false;
        }
        // `use std::collections::{BTreeMap, HashMap};` keeps braces tight after `::`.
        !is_preceded_by_path_sep(tokens, pos)
    }

    pub(super) fn annotate_punctuation(
        self,
        tokens: &[TokenTree],
        annotations: &[TokenAnnotation],
        pos: usize,
        annotation: TokenAnnotation,
    ) -> TokenAnnotation {
        // Downgrade non-generic `<`/`>` pairs (`Alpha < Beta && Gamma > Delta`,
        // `MAX < limit`) so uppercase comparison spacing stays intact.
        match annotation {
            TokenAnnotation::GenericOpen
                if !is_valid_rust_generic_open(tokens, annotations, pos) =>
            {
                return TokenAnnotation::Normal;
            }
            TokenAnnotation::GenericClose
                if !find_matching_generic_open(annotations, pos)
                    .is_some_and(|open| is_valid_rust_generic_open(tokens, annotations, open)) =>
            {
                return TokenAnnotation::Normal;
            }
            _ => {}
        }

        // Classify single `|` tokens belonging to Rust closure parameter lists
        // (`|a: i32, b: i32|`, `move |x|`, `|x| |y|`, `|| |x|`, `for<'a> |x|`)
        // without affecting `||`, `|=`, bitwise OR `a | b`, or match OR patterns
        // (`Some(1) | Some(2) =>`, `| Some(1) | Some(2) =>`).
        if matches!(&tokens[pos], TokenTree::Punct(p) if p.as_char() == '|')
            && let Some(pipe_annotation) =
                classify_closure_pipe_at(tokens, annotations, pos, self.is_statement_root())
        {
            return pipe_annotation;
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

        if self.role == RustGroupRole::CallArguments && is_single_huggable_rust_argument(inner) {
            return Some(LayoutPlan::HuggingChoice {
                open: open.to_owned(),
                close: close.to_owned(),
            });
        }

        let effective = strip_trailing_inline_comments(inner);
        let explicit_comma = effective.last().is_some_and(is_comma);
        let forbids_trailing = self.role == RustGroupRole::MacroArguments
            || (self.is_struct_like()
                && (ends_with_struct_rest(effective)
                    || loop_body_starts_with_struct_rest(effective)));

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

        let (flat_prefix, flat_suffix, broken_prefix, broken_suffix) = if self.is_struct_like() {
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

        let singleton_comma = if self.role == RustGroupRole::Tuple {
            SingletonCommaPolicy::KeepInline
        } else {
            SingletonCommaPolicy::ForceBroken
        };

        Some(LayoutPlan::Delimited(DelimitedLayout {
            edges: LayoutEdgesPlan::Coupled,
            trailing_comma: auto_trailing_comma,
            force_break: LayoutForceBreak::Automatic,
            delimited_loop: Some(DelimitedLoopLayout {
                edges: LayoutEdgesPlan::Coupled,
                singleton_comma,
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
        if self.role == RustGroupRole::Attribute
            || !is_valid_rust_generic_open(tokens, annotations, open_pos)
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

        let role = if is_rust_declaration_type_params(tokens, open_pos) {
            RustGroupRole::TypeParameters
        } else {
            RustGroupRole::TypeArguments
        };

        let is_call_turbofish = is_preceded_by_path_sep(tokens, open_pos)
            && matches!(
                tokens.get(close_pos + 1),
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
            );
        if role == RustGroupRole::TypeArguments
            && !is_call_turbofish
            && !should_layout_rust_type_arguments(inner)
        {
            return None;
        }

        let effective = strip_trailing_inline_comments(inner);
        let explicit_comma = effective.last().is_some_and(is_comma);
        let auto_trailing_comma = if effective.is_empty() || explicit_comma {
            TrailingCommaPolicy::Never
        } else {
            TrailingCommaPolicy::IfBroken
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
                    trailing_comma_cap: LoopTrailingCommaCap::Allowed,
                    single_item_trailing: SingleItemTrailingComma::IfBroken,
                }),
                flat_prefix: "<".to_owned(),
                flat_suffix: ">".to_owned(),
                broken_prefix: "<".to_owned(),
                broken_suffix: ">".to_owned(),
            }),
        })
    }

    fn match_attached_equals(self, tokens: &[TokenTree]) -> Option<AttachedEqualsMatch> {
        if !self.is_statement_root() || tokens.len() < 3 {
            return None;
        }

        let mut index = 0;
        if tokens.get(index).is_some_and(|t| is_ident(t, "pub")) {
            index += 1;
            if matches!(
                tokens.get(index),
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
            ) {
                index += 1;
            }
        }

        let is_binding_or_alias = match tokens.get(index) {
            Some(token) if is_ident(token, "let") => index == 0,
            Some(token) if is_ident(token, "type") || is_ident(token, "static") => true,
            Some(token) if is_ident(token, "const") => {
                // Exclude `const fn` / `const unsafe fn` / `const extern`.
                !tokens.get(index + 1).is_some_and(|next| {
                    is_ident(next, "fn") || is_ident(next, "unsafe") || is_ident(next, "extern")
                })
            }
            _ => false,
        };
        if !is_binding_or_alias {
            return None;
        }
        let is_type_alias = tokens.get(index).is_some_and(|t| is_ident(t, "type"));

        // Find the first top-level `=`, skipping balanced `<...>` generic spans
        // so associated type bindings (`Iterator<Item = u32>`) are not mistaken
        // for the assignment `=`.
        let eq_pos = find_top_level_equals(tokens, index + 1)?;
        let raw_rhs = &tokens[eq_pos + 1..];
        let rhs = strip_trailing_inline_comments(raw_rhs);
        if rhs.is_empty() || contains_explicit_soft_break(rhs) {
            return None;
        }

        // Preserve explicit multiline RHS expressions and `let ... else { ... }`
        // or block/closure/control-flow RHS expressions.
        let eq_line = tokens[eq_pos].span().end().line;
        let first_line = rhs.first()?.span().start().line;
        let last_line = rhs.last()?.span().end().line;
        if first_line != eq_line || last_line != first_line {
            return None;
        }
        if rhs.iter().any(|t| is_ident(t, "else")) {
            return None;
        }
        if matches!(
            rhs.first(),
            Some(TokenTree::Ident(id))
                if matches!(
                    id.to_string().as_str(),
                    "if" | "match" | "loop" | "while" | "for" | "unsafe" | "async" | "move"
                )
        ) {
            return None;
        }
        if matches!(rhs.first(), Some(TokenTree::Punct(p)) if p.as_char() == '|') {
            return None;
        }
        if matches!(
            rhs,
            [TokenTree::Group(g)]
                if g.delimiter() == Delimiter::Brace
                    && contains_semicolon(&g.stream().into_iter().collect::<Vec<_>>())
        ) {
            return None;
        }
        // Leave bare `$C(...)` / `$L(...)` RHS splices untouched so caller-owned
        // multiline blocks (such as spliced `match` expressions) stay intact.
        if !is_type_alias
            && matches!(rhs.first(), Some(TokenTree::Punct(p)) if p.as_char() == '$')
            && rhs
                .get(1)
                .is_some_and(|t| is_ident(t, "C") || is_ident(t, "L"))
        {
            return None;
        }

        Some(AttachedEqualsMatch {
            eq_pos,
            rhs_end: eq_pos + 1 + rhs.len(),
        })
    }
}

/// Format a top-level Rust `let`, `const`, `static`, or `type` statement so its
/// `= rhs` right-hand side uses `rust_layout::attached_rhs` (4-tier `Flat` ->
/// `AllLinesFlat` -> `AdaptiveFirstLine` -> indented wrapped fallback).
pub(super) fn format_attached_equals_statement(
    tokens: &[TokenTree],
    context: RustContext,
    mut format_fragment: impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> Option<syn::Result<FormattedCode>> {
    let matched = context.match_attached_equals(tokens)?;
    Some({
        let mut errors = None;
        let mut out =
            match format_fragment(&tokens[..matched.eq_pos], MacroSpacingPolicy::Rust(context)) {
                Ok(out) => out,
                Err(error) => {
                    combine(&mut errors, error);
                    FormattedCode::new()
                }
            };
        let rhs_policy = MacroSpacingPolicy::Rust(RustContext {
            role: RustGroupRole::Parenthesized,
            layout: false,
            in_control_header: false,
        });
        match format_fragment(&tokens[matched.eq_pos + 1..matched.rhs_end], rhs_policy) {
            Ok(rhs) => out.push_layout(rhs, LayoutPlan::RustAttachedEqualsRhs),
            Err(error) => combine(&mut errors, error),
        }
        push_trailing_inline_comments(tokens, matched.rhs_end, &mut out, &mut errors);
        match errors {
            Some(error) => Err(error),
            None => Ok(out),
        }
    })
}

/// Return whether `prefix_tokens` before a single-line non-block `{ ... }`
/// brace group in `sigil_quote!(Rust { ... })` denotes a Rust struct literal
/// or struct pattern (such as a tail `Config { ... }`, `Self { ... }`,
/// `return Config { ... }`, `Some(x) => Config { ... }`, or match arm
/// `| Config { ... } => ...`) rather than control flow.
pub(super) fn is_rust_literal_brace_prefix(prefix_tokens: &[TokenTree], group: &Group) -> bool {
    if prefix_tokens.is_empty() {
        return false;
    }
    if prefix_tokens.first().is_some_and(|first| {
        matches!(
            first,
            TokenTree::Ident(id)
                if matches!(
                    id.to_string().as_str(),
                    "pub"
                        | "struct"
                        | "enum"
                        | "trait"
                        | "union"
                        | "impl"
                        | "fn"
                        | "mod"
                        | "extern"
                        | "if"
                        | "while"
                        | "for"
                        | "match"
                        | "loop"
                        | "else"
                        | "unsafe"
                        | "async"
                )
        )
    }) {
        return false;
    }
    if struct_path_start(prefix_tokens, true).is_none() {
        return false;
    }
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    !contains_semicolon(&inner)
        && !starts_with_rust_block_keyword(&inner)
        && looks_like_struct_fields(&inner)
}

impl RustGroupRole {
    const fn has_comma_items(self) -> bool {
        matches!(
            self,
            Self::CallArguments
                | Self::FunctionParameters
                | Self::TypeParameters
                | Self::TypeArguments
                | Self::VecMacroArguments
                | Self::MacroArguments
                | Self::StructLiteral
                | Self::StructPattern
                | Self::ArrayLiteral
                | Self::Tuple
        )
    }
}

fn classify_group_role(
    parent_role: RustGroupRole,
    tokens: &[TokenTree],
    pos: usize,
    group: &Group,
    annotation: TokenAnnotation,
    inner: &[TokenTree],
) -> RustGroupRole {
    if parent_role == RustGroupRole::Attribute {
        return RustGroupRole::Attribute;
    }
    match group.delimiter() {
        Delimiter::None => RustGroupRole::Parenthesized,
        Delimiter::Brace => {
            if is_preceded_by_path_sep(tokens, pos) || is_preceded_by_macro_bang(tokens, pos) {
                RustGroupRole::UnstructuredBrace
            } else if is_struct_pattern(parent_role, tokens, pos, inner) {
                RustGroupRole::StructPattern
            } else if is_struct_literal(parent_role, tokens, pos, inner) {
                RustGroupRole::StructLiteral
            } else {
                RustGroupRole::UnstructuredBrace
            }
        }
        Delimiter::Bracket => {
            if is_attribute_bracket(tokens, pos) {
                RustGroupRole::Attribute
            } else if is_preceded_by_macro_bang(tokens, pos) {
                if contains_semicolon(inner) {
                    RustGroupRole::Parenthesized
                } else if is_bare_vec_macro_bang(tokens, pos - 1) {
                    RustGroupRole::VecMacroArguments
                } else {
                    RustGroupRole::MacroArguments
                }
            } else if annotation == TokenAnnotation::CallOpen
                || contains_semicolon(inner)
                || matches!(
                    parent_role,
                    RustGroupRole::TypeArguments | RustGroupRole::TypeParameters
                )
            {
                RustGroupRole::Parenthesized
            } else if inner.iter().any(is_comma) || is_single_comma_for_loop(inner) {
                RustGroupRole::ArrayLiteral
            } else {
                RustGroupRole::Parenthesized
            }
        }
        Delimiter::Parenthesis => {
            if is_preceded_by_macro_bang(tokens, pos) {
                if contains_semicolon(inner) {
                    RustGroupRole::Parenthesized
                } else {
                    RustGroupRole::MacroArguments
                }
            } else if is_rust_control_header_before(tokens, pos) {
                RustGroupRole::ControlHeader
            } else if is_rust_function_parameter_group(tokens, pos) {
                RustGroupRole::FunctionParameters
            } else if annotation == TokenAnnotation::CallOpen {
                RustGroupRole::CallArguments
            } else if inner.iter().any(is_comma) || is_single_comma_for_loop(inner) {
                RustGroupRole::Tuple
            } else {
                RustGroupRole::Parenthesized
            }
        }
    }
}

fn is_preceded_by_path_sep(tokens: &[TokenTree], pos: usize) -> bool {
    pos >= 2
        && matches!(
            &tokens[pos - 2],
            TokenTree::Punct(first) if first.as_char() == ':' && first.spacing() == Spacing::Joint
        )
        && matches!(&tokens[pos - 1], TokenTree::Punct(second) if second.as_char() == ':')
}

fn is_preceded_by_macro_bang(tokens: &[TokenTree], pos: usize) -> bool {
    pos >= 2
        && matches!(&tokens[pos - 1], TokenTree::Punct(bang) if bang.as_char() == '!')
        && matches!(&tokens[pos - 2], TokenTree::Ident(_))
        && is_spans_adjacent(&tokens[pos - 2], &tokens[pos - 1])
}

/// Bare `vec![...]` (without a leading `::` path prefix) receives `IfBroken`
/// trailing commas in `rustfmt`, whereas qualified `std::vec![...]` behaves
/// like an ordinary macro call without trailing commas.
fn is_bare_vec_macro_bang(tokens: &[TokenTree], bang_pos: usize) -> bool {
    bang_pos > 0
        && is_ident(&tokens[bang_pos - 1], "vec")
        && !is_preceded_by_path_sep(tokens, bang_pos - 1)
}

fn is_attribute_bracket(tokens: &[TokenTree], pos: usize) -> bool {
    (pos > 0 && matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == '#'))
        || (pos >= 2
            && matches!(&tokens[pos - 2], TokenTree::Punct(p) if p.as_char() == '#')
            && matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == '!'))
}

fn is_struct_pattern(
    parent_role: RustGroupRole,
    tokens: &[TokenTree],
    pos: usize,
    inner: &[TokenTree],
) -> bool {
    if contains_semicolon(inner) || struct_path_start(&tokens[..pos], true).is_none() {
        return false;
    }
    // `let [mut] Config { host, port } = cfg` or `let Config { host, port }: Config = cfg`.
    if tokens.first().is_some_and(|t| is_ident(t, "let"))
        && (is_single_equals(tokens, pos + 1)
            || matches!(tokens.get(pos + 1), Some(TokenTree::Punct(p)) if p.as_char() == ':'))
    {
        return true;
    }
    // Match arm struct pattern: `Config { host, port } => ...`,
    // `| Config { host, port } => ...`, or `Foo { a } | Bar { a } => ...`.
    if is_fat_arrow_at(tokens, pos + 1)
        || matches!(tokens.get(pos + 1), Some(TokenTree::Punct(p)) if p.as_char() == '|' && p.spacing() == Spacing::Alone)
    {
        return true;
    }
    // Nested struct pattern inside struct pattern: `Outer { inner: Inner { a, b } }`.
    if parent_role == RustGroupRole::StructPattern
        && pos > 0
        && matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == ':')
    {
        return true;
    }
    // Function parameter destructuring: `fn f(Config { host, port }: Config)`.
    if parent_role == RustGroupRole::FunctionParameters
        && matches!(tokens.get(pos + 1), Some(TokenTree::Punct(p)) if p.as_char() == ':')
    {
        return true;
    }
    false
}

fn is_struct_literal(
    parent_role: RustGroupRole,
    tokens: &[TokenTree],
    pos: usize,
    inner: &[TokenTree],
) -> bool {
    if matches!(
        parent_role,
        RustGroupRole::TypeArguments | RustGroupRole::TypeParameters
    ) {
        return false;
    }
    if contains_semicolon(inner)
        || starts_with_rust_block_keyword(inner)
        || !looks_like_struct_fields(inner)
    {
        return false;
    }
    struct_path_start(&tokens[..pos], false).is_some()
}

/// If `prefix` ends with a valid Rust struct/variant path (`Config`, `Self`,
/// `crate::Config`, `Enum::Variant`, `Generic::<T>`, `Enum::<T>::Variant`,
/// `$N(name)`, `$T(ty)`), return the start index of that path.
///
/// Rejects type declarations, return types (`-> Config`), comparison operators
/// (`if a == FLAG`), and active control-flow headers (`if`, `while`, `for`,
/// `match`, `in`) in the current expression clause.
fn struct_path_start(prefix: &[TokenTree], allow_leading_or_pipe: bool) -> Option<usize> {
    let mut cursor = prefix.len();
    if cursor == 0 {
        return None;
    }

    // Optional trailing turbofish `::<...>` before `{`.
    if matches!(&prefix[cursor - 1], TokenTree::Punct(p) if p.as_char() == '>') {
        let open = skip_balanced_angles_backwards(prefix, cursor - 1)?;
        if !is_preceded_by_path_sep(prefix, open) {
            return None;
        }
        cursor = open - 2;
    }

    // Final segment must be an uppercase identifier (including `Self`), `$N(...)`, or `$T(...)`.
    cursor = consume_struct_segment_backwards(prefix, cursor)?;

    // Walk back across leading `::segment` components (allowing intermediate
    // turbofish `Enum::<T>::Variant` and lowercase module segments).
    while is_preceded_by_path_sep(prefix, cursor) {
        let mut before_sep = cursor - 2;
        if before_sep > 0
            && matches!(&prefix[before_sep - 1], TokenTree::Punct(p) if p.as_char() == '>')
            && let Some(open) = skip_balanced_angles_backwards(prefix, before_sep - 1)
            && is_preceded_by_path_sep(prefix, open)
        {
            before_sep = open - 2;
        }
        if let Some(prev_start) = consume_ident_or_name_interp_backwards(prefix, before_sep) {
            cursor = prev_start;
        } else {
            cursor = before_sep;
            break;
        }
    }

    // Reject if the path lies inside an active control-flow header
    // (e.g., `let x = if a == FLAG { ... }`, `for x in &ITEMS { ... }`).
    if inside_active_control_flow_header(&prefix[..cursor]) {
        return None;
    }

    if cursor == 0 {
        return Some(0);
    }
    let allowed = match &prefix[cursor - 1] {
        TokenTree::Ident(id) => matches!(
            id.to_string().as_str(),
            "return" | "break" | "yield" | "let" | "mut" | "ref"
        ),
        TokenTree::Punct(p) => match p.as_char() {
            '=' => is_single_equals(prefix, cursor - 1),
            '>' => cursor >= 2 && is_fat_arrow_at(prefix, cursor - 2),
            '|' => allow_leading_or_pipe && is_standalone_pipe(prefix, cursor - 1),
            ',' | ':' | ';' | '&' | '*' | '+' | '-' | '?' | '!' | '.' => true,
            _ => false,
        },
        _ => false,
    };
    allowed.then_some(cursor)
}

fn inside_active_control_flow_header(before_path: &[TokenTree]) -> bool {
    for index in (0..before_path.len()).rev() {
        match &before_path[index] {
            TokenTree::Punct(p)
                if matches!(p.as_char(), ';' | ',')
                    || is_single_equals(before_path, index)
                    || (p.as_char() == '>'
                        && index > 0
                        && is_fat_arrow_at(before_path, index - 1)) =>
            {
                return false;
            }
            TokenTree::Ident(id) => {
                let s = id.to_string();
                if matches!(s.as_str(), "if" | "while" | "for" | "match" | "in") {
                    return true;
                }
                if matches!(s.as_str(), "return" | "break" | "yield") {
                    return false;
                }
            }
            _ => {}
        }
    }
    false
}

/// Sanity check that a single-line brace body looks like Rust struct fields
/// (`field: expr`, shorthand `field`, `..base`, or `$for`/`$if` splice) rather
/// than an arbitrary expression block (`{ call(x) }`, `{ a + b }`).
fn looks_like_struct_fields(inner: &[TokenTree]) -> bool {
    let effective = strip_trailing_inline_comments(inner);
    if effective.is_empty() {
        return true;
    }
    let mut start = 0usize;
    while start < effective.len() {
        let end = effective[start..]
            .iter()
            .position(is_comma)
            .map_or(effective.len(), |offset| start + offset);
        let item_start = skip_inline_comments(effective, start);
        let item = strip_trailing_inline_comments(&effective[item_start..end]);
        if !item.is_empty() && !is_struct_field_item(item) {
            return false;
        }
        start = end + 1;
    }
    true
}

fn is_struct_field_item(item: &[TokenTree]) -> bool {
    // `..` or `..base`
    if is_dot_dot_start(item, 0) {
        return true;
    }
    // `$for(...) { ... }` / `$if(...) { ... }` / `$C(...)` / `$L(...)`
    if matches!(item.first(), Some(TokenTree::Punct(p)) if p.as_char() == '$')
        && item.get(1).is_some_and(|t| {
            is_ident(t, "for") || is_ident(t, "if") || is_ident(t, "C") || is_ident(t, "L")
        })
    {
        return true;
    }
    // Optional pattern binding modifiers (`ref`, `mut`, `ref mut`).
    let mut cursor = 0;
    if item.get(cursor).is_some_and(|t| is_ident(t, "ref")) {
        cursor += 1;
    }
    if item.get(cursor).is_some_and(|t| is_ident(t, "mut")) {
        cursor += 1;
    }
    let field = &item[cursor..];
    // Shorthand `ident` / `$N(...)`, or keyed `ident: expr` / `$N(...): expr`.
    let name_end = if matches!(field.first(), Some(TokenTree::Ident(_))) {
        1
    } else if field.len() >= 3
        && matches!(&field[0], TokenTree::Punct(p) if p.as_char() == '$')
        && is_ident(&field[1], "N")
        && matches!(&field[2], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
    {
        3
    } else {
        return false;
    };
    if name_end == field.len() {
        return true;
    }
    // Single `:` (not `::`) followed by a field value expression.
    matches!(
        field.get(name_end),
        Some(TokenTree::Punct(colon))
            if colon.as_char() == ':'
                && !(colon.spacing() == Spacing::Joint
                    && matches!(field.get(name_end + 1), Some(TokenTree::Punct(next)) if next.as_char() == ':'))
    )
}

fn consume_struct_segment_backwards(tokens: &[TokenTree], end: usize) -> Option<usize> {
    if end > 0
        && let TokenTree::Ident(id) = &tokens[end - 1]
    {
        let s = id.to_string();
        if s.starts_with(|c: char| c.is_uppercase()) {
            return Some(end - 1);
        }
        return None;
    }
    if end >= 3
        && matches!(&tokens[end - 1], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
        && (is_ident(&tokens[end - 2], "N") || is_ident(&tokens[end - 2], "T"))
        && matches!(&tokens[end - 3], TokenTree::Punct(p) if p.as_char() == '$')
    {
        return Some(end - 3);
    }
    None
}

fn starts_with_rust_block_keyword(tokens: &[TokenTree]) -> bool {
    tokens.first().is_some_and(|token| {
        matches!(
            token,
            TokenTree::Ident(id)
                if matches!(
                    id.to_string().as_str(),
                    "let"
                        | "return"
                        | "if"
                        | "for"
                        | "while"
                        | "loop"
                        | "match"
                        | "fn"
                        | "struct"
                        | "enum"
                        | "trait"
                        | "impl"
                        | "mod"
                        | "use"
                        | "pub"
                        | "unsafe"
                        | "async"
                        | "const"
                        | "static"
                        | "type"
                        | "break"
                        | "continue"
                )
        )
    })
}

fn is_single_huggable_rust_argument(inner: &[TokenTree]) -> bool {
    // Array literal `[a, b]` or bare/qualified `vec![a, b]` / `std::vec![a, b]`.
    if let Some(bracket_group) = single_huggable_bracket_group(inner) {
        let arg_inner: Vec<TokenTree> = bracket_group.stream().into_iter().collect();
        return !arg_inner.is_empty()
            && !contains_semicolon(&arg_inner)
            && !group_has_explicit_newline(bracket_group, &arg_inner)
            && !contains_explicit_soft_break(&arg_inner)
            && (arg_inner.iter().any(is_comma) || is_single_comma_for_loop(&arg_inner));
    }

    // Single struct literal `Path { field: value, ... }` spanning the entire argument list.
    if inner.len() >= 2
        && let Some(TokenTree::Group(g)) = inner.last()
        && g.delimiter() == Delimiter::Brace
        && struct_path_start(&inner[..inner.len() - 1], false) == Some(0)
    {
        let arg_inner: Vec<TokenTree> = g.stream().into_iter().collect();
        return !arg_inner.is_empty()
            && !contains_semicolon(&arg_inner)
            && !starts_with_rust_block_keyword(&arg_inner)
            && looks_like_struct_fields(&arg_inner)
            && !group_has_explicit_newline(g, &arg_inner)
            && !contains_explicit_soft_break(&arg_inner);
    }

    false
}

fn single_huggable_bracket_group(inner: &[TokenTree]) -> Option<&Group> {
    if let [TokenTree::Group(g)] = inner {
        return (g.delimiter() == Delimiter::Bracket).then_some(g);
    }
    let last_pos = inner.len().checked_sub(1)?;
    let TokenTree::Group(g) = &inner[last_pos] else {
        return None;
    };
    if g.delimiter() != Delimiter::Bracket || !is_preceded_by_macro_bang(inner, last_pos) {
        return None;
    }
    let bang_pos = last_pos - 1;
    if !is_ident(&inner[bang_pos - 1], "vec") {
        return None;
    }
    // Confirm everything before `vec!` is at most a module path (`std::`, `alloc::`, `::alloc::`).
    let mut cursor = bang_pos - 1;
    while is_preceded_by_path_sep(inner, cursor) {
        let before_sep = cursor - 2;
        if let Some(prev_start) = consume_ident_or_name_interp_backwards(inner, before_sep) {
            cursor = prev_start;
        } else {
            cursor = before_sep;
            break;
        }
    }
    (cursor == 0).then_some(g)
}

fn is_rust_control_header_before(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Ident(keyword)
                if matches!(keyword.to_string().as_str(), "if" | "while" | "match")
        )
}

fn is_rust_function_parameter_group(tokens: &[TokenTree], pos: usize) -> bool {
    let mut cursor = pos;
    // Skip optional `<...>` generic parameters (`fn foo<T>(...)`).
    if cursor > 0 && matches!(&tokens[cursor - 1], TokenTree::Punct(p) if p.as_char() == '>') {
        let Some(open) = skip_balanced_angles_backwards(tokens, cursor - 1) else {
            return false;
        };
        cursor = open;
    }
    // Function pointer type `fn(...)`.
    if cursor > 0 && is_ident(&tokens[cursor - 1], "fn") {
        return true;
    }
    // Named function `fn name(...)` or `fn $N(name)(...)`.
    if let Some(before_name) = consume_ident_or_name_interp_backwards(tokens, cursor) {
        return before_name > 0 && is_ident(&tokens[before_name - 1], "fn");
    }
    false
}

fn is_rust_declaration_type_params(tokens: &[TokenTree], open_pos: usize) -> bool {
    if open_pos == 0 {
        return false;
    }
    if is_ident(&tokens[open_pos - 1], "impl") || is_ident(&tokens[open_pos - 1], "for") {
        return true;
    }
    let Some(name_start) = consume_ident_or_name_interp_backwards(tokens, open_pos) else {
        return false;
    };
    name_start > 0
        && matches!(
            &tokens[name_start - 1],
            TokenTree::Ident(kw)
                if matches!(
                    kw.to_string().as_str(),
                    "fn" | "struct" | "enum" | "trait" | "union" | "type"
                )
        )
}

fn should_layout_rust_type_arguments(inner: &[TokenTree]) -> bool {
    inner.iter().enumerate().any(|(index, token)| match token {
        TokenTree::Punct(p) if matches!(p.as_char(), ',' | '<' | '+' | '*') => true,
        TokenTree::Ident(_) if is_ident(token, "dyn") || is_ident(token, "impl") => true,
        TokenTree::Punct(p)
            if p.as_char() == '$'
                && inner
                    .get(index + 1)
                    .is_some_and(|next| is_ident(next, "for")) =>
        {
            true
        }
        TokenTree::Group(g) => {
            // Keep unit tuple `Option<()>` / `Vec<()>` and interpolation arg parens `$T(x)` inline.
            let is_unit_tuple = g.delimiter() == Delimiter::Parenthesis && g.stream().is_empty();
            let is_interp_arg = index >= 2
                && matches!(&inner[index - 2], TokenTree::Punct(p) if p.as_char() == '$')
                && matches!(&inner[index - 1], TokenTree::Ident(_))
                && g.delimiter() == Delimiter::Parenthesis;
            !is_unit_tuple && !is_interp_arg
        }
        _ => false,
    })
}

fn is_valid_rust_generic_open(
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
    let inner = &tokens[open_pos + 1..close_pos];
    !(0..inner.len()).any(|index| is_non_generic_or_closure_operator(inner, index))
}

fn is_non_generic_or_closure_operator(tokens: &[TokenTree], pos: usize) -> bool {
    let TokenTree::Punct(p) = &tokens[pos] else {
        return false;
    };
    if p.as_char() == ';' {
        return true;
    }
    if p.spacing() == Spacing::Joint
        && let Some(TokenTree::Punct(next)) = tokens.get(pos + 1)
    {
        return matches!(
            (p.as_char(), next.as_char()),
            ('&', '&')
                | ('|', '|')
                | ('=', '=')
                | ('!', '=')
                | ('<', '=')
                | ('>', '=')
                | ('=', '>')
        );
    }
    false
}

fn ends_with_struct_rest(tokens: &[TokenTree]) -> bool {
    last_comma_item_starts_with(tokens, is_dot_dot_start)
}

fn loop_body_starts_with_struct_rest(tokens: &[TokenTree]) -> bool {
    single_for_loop_body_starts_with(tokens, is_dot_dot_start)
}

fn is_dot_dot_start(tokens: &[TokenTree], pos: usize) -> bool {
    matches!(
        (tokens.get(pos), tokens.get(pos + 1)),
        (Some(TokenTree::Punct(a)), Some(TokenTree::Punct(b)))
            if a.as_char() == '.' && a.spacing() == Spacing::Joint && b.as_char() == '.'
    )
}

fn is_standalone_pipe(tokens: &[TokenTree], pos: usize) -> bool {
    let Some(TokenTree::Punct(p)) = tokens.get(pos) else {
        return false;
    };
    if p.as_char() != '|' {
        return false;
    }
    let joint_with_next = p.spacing() == Spacing::Joint
        && matches!(
            tokens.get(pos + 1),
            Some(TokenTree::Punct(next)) if matches!(next.as_char(), '|' | '=')
        );
    let second_of_or = pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Punct(prev) if prev.as_char() == '|' && prev.spacing() == Spacing::Joint
        );
    !joint_with_next && !second_of_or
}

fn find_top_level_equals(tokens: &[TokenTree], start: usize) -> Option<usize> {
    let mut index = start;
    while index < tokens.len() {
        if let TokenTree::Punct(p) = &tokens[index] {
            if p.as_char() == '<'
                && index > 0
                && is_spans_adjacent(&tokens[index - 1], &tokens[index])
                && let Some(after) = skip_balanced_angles(tokens, index)
            {
                index = after;
                continue;
            }
            if is_single_equals(tokens, index) {
                return Some(index);
            }
        }
        index += 1;
    }
    None
}

fn classify_closure_pipe_at(
    tokens: &[TokenTree],
    annotations: &[TokenAnnotation],
    target_pos: usize,
    is_statement_root: bool,
) -> Option<TokenAnnotation> {
    let mut open_pipe: Option<usize> = None;
    let mut last_closed_pipe: Option<usize> = None;
    let mut i = 0;

    while i < tokens.len() {
        if let TokenTree::Punct(p) = &tokens[i] {
            if p.as_char() == ';' {
                open_pipe = None;
                last_closed_pipe = None;
                i += 1;
                continue;
            }
            if p.as_char() == '|' {
                let is_empty_closure_or = p.spacing() == Spacing::Joint
                    && matches!(
                        tokens.get(i + 1),
                        Some(TokenTree::Punct(next)) if next.as_char() == '|'
                    );
                if is_empty_closure_or {
                    // Record empty closure `||` as a closed closure header so
                    // curried `|| |x| x` and `move || |x| x` recognize `|x|`.
                    if open_pipe.is_none()
                        && can_open_rust_closure(
                            tokens,
                            annotations,
                            i,
                            last_closed_pipe,
                            is_statement_root,
                        )
                    {
                        last_closed_pipe = Some(i + 1);
                    }
                    open_pipe = None;
                    i += 2;
                    continue;
                }
                if !is_standalone_pipe(tokens, i) {
                    open_pipe = None;
                    i += 1;
                    continue;
                }

                if let Some(open) = open_pipe {
                    if !has_top_level_fat_arrow_in_arm(&tokens[i + 1..])
                        && !closure_params_contain_literal(&tokens[open + 1..i])
                    {
                        if target_pos == open {
                            return Some(TokenAnnotation::ClosurePipeOpen);
                        }
                        if target_pos == i {
                            return Some(TokenAnnotation::ClosurePipeClose);
                        }
                        last_closed_pipe = Some(i);
                    }
                    open_pipe = None;
                } else if can_open_rust_closure(
                    tokens,
                    annotations,
                    i,
                    last_closed_pipe,
                    is_statement_root,
                ) {
                    open_pipe = Some(i);
                }
            } else if open_pipe.is_some() && is_non_generic_or_closure_operator(tokens, i) {
                open_pipe = None;
            }
        }
        i += 1;
    }

    None
}

fn can_open_rust_closure(
    tokens: &[TokenTree],
    annotations: &[TokenAnnotation],
    pos: usize,
    last_closed_pipe: Option<usize>,
    is_statement_root: bool,
) -> bool {
    if pos == 0 {
        // A top-level Rust statement starting with `|` is a leading-pipe match
        // arm pattern (`| Some(1) | Some(2)`), not a closure expression.
        return !is_statement_root;
    }
    if last_closed_pipe == Some(pos - 1) {
        return true;
    }
    match &tokens[pos - 1] {
        TokenTree::Ident(id) => {
            let s = id.to_string();
            matches!(
                s.as_str(),
                "move" | "async" | "static" | "break" | "return" | "yield" | "in"
            ) || CONTROL_FLOW_KEYWORDS.contains(&s.as_str())
        }
        TokenTree::Punct(prev) => {
            // Higher-ranked closure binder `for<'a> |x: &'a str| ...`.
            if annotations[pos - 1] == TokenAnnotation::GenericClose {
                return find_matching_generic_open(annotations, pos - 1)
                    .and_then(|open| open.checked_sub(1))
                    .is_some_and(|kw| is_ident(&tokens[kw], "for"));
            }
            let ends_value = matches!(
                annotations[pos - 1],
                TokenAnnotation::PostfixQuestion | TokenAnnotation::MacroBang
            );
            !ends_value && prev.as_char() != '|'
        }
        TokenTree::Literal(_) | TokenTree::Group(_) => false,
    }
}

fn closure_params_contain_literal(tokens: &[TokenTree]) -> bool {
    tokens.iter().any(|token| match token {
        TokenTree::Literal(_) => true,
        TokenTree::Group(group) => {
            let inner: Vec<TokenTree> = group.stream().into_iter().collect();
            closure_params_contain_literal(&inner)
        }
        _ => false,
    })
}

fn has_top_level_fat_arrow_in_arm(tokens: &[TokenTree]) -> bool {
    for (index, token) in tokens.iter().enumerate() {
        if let TokenTree::Punct(p) = token {
            if matches!(p.as_char(), ',' | ';') {
                return false;
            }
            if is_fat_arrow_at(tokens, index) {
                return true;
            }
        }
    }
    false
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

    fn group_role_at(parent: RustContext, source: &str, position: usize) -> RustGroupRole {
        let toks = tokens(source);
        let annotations = annotate_tokens(&toks, MacroLang::Rust);
        let TokenTree::Group(group) = &toks[position] else {
            panic!("expected group at position {position}");
        };
        let inner: Vec<TokenTree> = group.stream().into_iter().collect();
        parent
            .enter_group(&toks, position, group, annotations[position], &inner)
            .role
    }

    #[test]
    fn classifies_rust_structs_macros_arrays_tuples_slices_attributes_and_blocks() {
        assert_eq!(
            group_role_at(
                RustContext::statement(),
                "let cfg = Config { host: 1, port: 2 }",
                4
            ),
            RustGroupRole::StructLiteral
        );
        assert_eq!(
            group_role_at(
                RustContext::statement(),
                "let x = MyEnum::<T>::StructVariant { host: 1, port: 2 }",
                12
            ),
            RustGroupRole::StructLiteral
        );
        assert_eq!(
            group_role_at(
                RustContext::statement(),
                "let Config { host, port } = cfg",
                2
            ),
            RustGroupRole::StructPattern
        );
        assert_eq!(
            group_role_at(
                RustContext::statement(),
                "use std::collections::{BTreeMap, HashMap}",
                7
            ),
            RustGroupRole::UnstructuredBrace
        );
        assert_eq!(
            group_role_at(RustContext::statement(), "let items = vec![1, 2, 3]", 5),
            RustGroupRole::VecMacroArguments
        );
        assert_eq!(
            group_role_at(
                RustContext::statement(),
                "let items = std::vec![1, 2, 3]",
                8
            ),
            RustGroupRole::MacroArguments
        );
        assert_eq!(
            group_role_at(RustContext::statement(), "let rep = vec![0; 10]", 5),
            RustGroupRole::Parenthesized
        );
        assert_eq!(
            group_role_at(RustContext::statement(), "println!(\"{}\", x)", 2),
            RustGroupRole::MacroArguments
        );
        assert_eq!(
            group_role_at(RustContext::statement(), "my_macro![a, b]", 2),
            RustGroupRole::MacroArguments
        );
        assert_eq!(
            group_role_at(RustContext::statement(), "let arr = [1, 2, 3]", 3),
            RustGroupRole::ArrayLiteral
        );
        assert_eq!(
            group_role_at(RustContext::statement(), "let arr = [0; 10]", 3),
            RustGroupRole::Parenthesized
        );
        assert_eq!(
            group_role_at(RustContext::statement(), "let single = [only]", 3),
            RustGroupRole::Parenthesized
        );
        assert_eq!(
            group_role_at(RustContext::statement(), "pub type Bytes = &'static [T]", 7),
            RustGroupRole::Parenthesized
        );
        assert_eq!(
            group_role_at(RustContext::statement(), "#[allow(dead_code, unused)]", 1),
            RustGroupRole::Attribute
        );
        assert_eq!(
            group_role_at(
                RustContext {
                    role: RustGroupRole::Attribute,
                    layout: false,
                    in_control_header: false,
                },
                "allow(dead_code, unused)",
                1
            ),
            RustGroupRole::Attribute
        );
        assert_eq!(
            group_role_at(RustContext::statement(), "let t = (a, b)", 3),
            RustGroupRole::Tuple
        );
        assert_eq!(
            group_role_at(RustContext::statement(), "let s = (only,)", 3),
            RustGroupRole::Tuple
        );
        assert_eq!(
            group_role_at(
                RustContext::statement(),
                "let t = ($for(x in &xs; separator = \", \") { $L(*x) })",
                3
            ),
            RustGroupRole::Tuple
        );
        assert_eq!(
            group_role_at(RustContext::statement(), "let p = (a + b)", 3),
            RustGroupRole::Parenthesized
        );
        // Control-flow expression braces ending in uppercase idents stay UnstructuredBrace.
        assert_eq!(
            group_role_at(
                RustContext::statement(),
                "let x = if a == FLAG { very_long_call() } else { 0 }",
                8
            ),
            RustGroupRole::UnstructuredBrace
        );
        assert_eq!(
            group_role_at(
                RustContext::statement(),
                "let x = if !READY { very_long_expr } else { 0 }",
                6
            ),
            RustGroupRole::UnstructuredBrace
        );
    }

    #[test]
    fn forbids_trailing_commas_on_struct_update_and_non_vec_macros() {
        for (src, pos) in [
            ("let c = Config { host: 1, ..defaults }", 4),
            ("let Config { host, .. } = cfg", 2),
            ("format!(\"{}\", first, second)", 2),
            ("my_macro![first, second]", 2),
            ("std::vec![first, second]", 5),
        ] {
            let toks = tokens(src);
            let ann = annotate_tokens(&toks, MacroLang::Rust);
            let TokenTree::Group(group) = &toks[pos] else {
                panic!("expected group in {src}");
            };
            let inner: Vec<TokenTree> = group.stream().into_iter().collect();
            let ctx = RustContext::statement().enter_group(&toks, pos, group, ann[pos], &inner);
            let Some(LayoutPlan::Delimited(layout)) = ctx.layout_spec(group, &inner, "(", ")")
            else {
                panic!("expected delimited layout for {src}");
            };
            assert_eq!(layout.trailing_comma, TrailingCommaPolicy::Never, "{src}");
            assert_eq!(
                layout.delimited_loop.unwrap().trailing_comma_cap,
                LoopTrailingCommaCap::Forbidden,
                "{src}"
            );
        }
    }

    #[test]
    fn single_arg_hugging_rejects_multi_arg_calls_and_accepts_qualified_vec() {
        let multi = tokens("env, Config { host: 1, port: 2 }");
        assert!(!is_single_huggable_rust_argument(&multi));

        let single_struct = tokens("Config { host: 1, port: 2 }");
        assert!(is_single_huggable_rust_argument(&single_struct));

        let qualified_vec = tokens("std::vec![first, second]");
        assert!(is_single_huggable_rust_argument(&qualified_vec));

        let bare_vec = tokens("vec![first, second]");
        assert!(is_single_huggable_rust_argument(&bare_vec));
    }

    #[test]
    fn classifies_closure_pipes_including_curried_empty_and_hrtb() {
        let closure = tokens("let add = |a: i32, b: i32| -> i32 { a + b }");
        let ann = annotate_tokens(&closure, MacroLang::Rust);
        assert_eq!(
            RustContext::statement().annotate_punctuation(&closure, &ann, 3, ann[3]),
            TokenAnnotation::ClosurePipeOpen
        );
        assert_eq!(
            RustContext::statement().annotate_punctuation(&closure, &ann, 11, ann[11]),
            TokenAnnotation::ClosurePipeClose
        );

        let curried_empty = tokens("let f = || |x| x");
        let ce_ann = annotate_tokens(&curried_empty, MacroLang::Rust);
        assert_eq!(
            RustContext::statement().annotate_punctuation(&curried_empty, &ce_ann, 5, ce_ann[5]),
            TokenAnnotation::ClosurePipeOpen
        );
        assert_eq!(
            RustContext::statement().annotate_punctuation(&curried_empty, &ce_ann, 7, ce_ann[7]),
            TokenAnnotation::ClosurePipeClose
        );

        let hrtb = tokens("let f = for<'a> |x: &'a str| x");
        let hrtb_ann = annotate_tokens(&hrtb, MacroLang::Rust);
        let pipe_open = hrtb
            .iter()
            .position(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == '|'))
            .unwrap();
        assert_eq!(
            RustContext::statement().annotate_punctuation(
                &hrtb,
                &hrtb_ann,
                pipe_open,
                hrtb_ann[pipe_open]
            ),
            TokenAnnotation::ClosurePipeOpen
        );

        let bitwise = tokens("let flags = FLAG_A | FLAG_B");
        let bit_ann = annotate_tokens(&bitwise, MacroLang::Rust);
        assert_eq!(
            RustContext::statement().annotate_punctuation(&bitwise, &bit_ann, 4, bit_ann[4]),
            TokenAnnotation::Normal
        );

        // Leading-pipe match arm (even when split across lines without `=>`).
        for src in ["| Some(1) | Some(2) => run()", "| Some(1) | Some(2)"] {
            let match_arm = tokens(src);
            let arm_ann = annotate_tokens(&match_arm, MacroLang::Rust);
            assert_eq!(
                RustContext::statement().annotate_punctuation(&match_arm, &arm_ann, 0, arm_ann[0]),
                TokenAnnotation::Normal,
                "{src}"
            );
            assert_eq!(
                RustContext::statement().annotate_punctuation(&match_arm, &arm_ann, 3, arm_ann[3]),
                TokenAnnotation::Normal,
                "{src}"
            );
        }
    }

    #[test]
    fn rejects_comparison_expressions_as_rust_angle_groups() {
        for src in [
            "let ok = Alpha < Beta && Gamma > Delta",
            "let ok = MAX_LEN < limit",
        ] {
            let toks = tokens(src);
            let ann = annotate_tokens(&toks, MacroLang::Rust);
            let open = toks
                .iter()
                .position(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == '<'))
                .unwrap();
            assert!(
                RustContext::statement()
                    .match_angle_group(&toks, &ann, open)
                    .is_none(),
                "{src}"
            );
            assert_eq!(
                RustContext::statement().annotate_punctuation(&toks, &ann, open, ann[open]),
                TokenAnnotation::Normal,
                "{src}"
            );
        }
    }
}
