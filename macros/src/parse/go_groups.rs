//! Go-owned delimiter, composite-literal, paren-block, and spacing
//! classification for `sigil_quote!(Go { ... })`.
//!
//! Operates strictly on proc-macro token trees so Go syntax-aware grouping,
//! single-argument call hugging, keyed composite-literal tabular alignment,
//! `const`/`var`/`type` paren-block alignment, channel/variadic/slice spacing,
//! and inline comment alignment stay target-owned without leaking Go rules into
//! the shared renderer or generic macro walker.

use proc_macro2::{Delimiter, Group, Spacing, TokenTree};

use super::annotate::TokenAnnotation;
use super::recovery::combine;
use super::spacing::{LineSuffixPlan, MacroSpacingPolicy};
use super::util::{
    consume_ident_or_name_interp, consume_ident_or_name_interp_backwards,
    contains_explicit_soft_break, contains_semicolon, group_has_explicit_newline, is_comma,
    is_ident, is_single_comma_for_loop, is_single_equals, is_spans_adjacent,
    push_trailing_inline_comments_with_plan, single_for_loop_body_matches, starts_inline_comment,
    strip_trailing_inline_comments,
};
use crate::ir::{
    DelimitedLayout, DelimitedLoopLayout, FormattedCode, LayoutEdgesPlan, LayoutForceBreak,
    LayoutPlan, LineSuffixBreakPolicy, LineSuffixWidthMode, LoopTrailingCommaCap, NoArgMarker,
    QuoteArg, SingleItemTrailingComma, SingletonCommaPolicy, TabColumnKindPlan, TabRowModePlan,
    TrailingCommaPolicy,
};

/// Declaration category of a Go parenthesized declaration block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GoParenDeclKind {
    /// `const ( ... )` or `var ( ... )` value specification block.
    Value,
    /// `type ( ... )` type specification block.
    Type,
}

/// Declaration owner of a Go `[...]` generic type parameter list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GoTypeParamDeclKind {
    /// `type Box[T *int,] struct{}` — single pointer constraint retains its inline comma.
    TypeDecl,
    /// `func F[T *int](x T)` — inline trailing comma is not valid in `gofmt`.
    FuncDecl,
}

/// Active Go syntactic context threaded through `MacroSpacingPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct GoContext {
    role: GoGroupRole,
    layout: bool,
    in_control_header: bool,
}

/// Syntactic role of a Go delimited token region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GoGroupRole {
    Statement,
    CallArguments,
    FunctionParameters,
    ReturnList,
    TypeParameters(GoTypeParamDeclKind),
    TypeArguments,
    CompositeLiteralKeyed,
    CompositeLiteralPositional,
    IndexOrSlice,
    ParenDeclBlock(GoParenDeclKind),
    ControlHeader,
    Parenthesized,
    UnstructuredBrace,
}

struct KeyedItem<'a> {
    tokens: &'a [TokenTree],
    has_comma: bool,
    comments_start: usize,
    comments_end: usize,
}

const GO_NON_TYPE_KEYWORDS: &[&str] = &[
    "break",
    "case",
    "chan",
    "const",
    "continue",
    "default",
    "defer",
    "else",
    "fallthrough",
    "for",
    "func",
    "go",
    "goto",
    "if",
    "import",
    "interface",
    "map",
    "package",
    "range",
    "return",
    "select",
    "struct",
    "switch",
    "type",
    "var",
];

const GO_BLOCK_START_KEYWORDS: &[&str] = &[
    "break",
    "case",
    "const",
    "continue",
    "default",
    "defer",
    "fallthrough",
    "for",
    "go",
    "goto",
    "if",
    "return",
    "select",
    "switch",
    "type",
    "var",
];

impl GoContext {
    pub(super) const fn statement() -> Self {
        Self {
            role: GoGroupRole::Statement,
            layout: false,
            in_control_header: false,
        }
    }

    pub(super) const fn control_header() -> Self {
        Self {
            role: GoGroupRole::Statement,
            layout: false,
            in_control_header: true,
        }
    }

    pub(super) const fn paren_decl_block(kind: GoParenDeclKind) -> Self {
        Self {
            role: GoGroupRole::ParenDeclBlock(kind),
            layout: false,
            in_control_header: false,
        }
    }

    pub(super) const fn for_control_header(self) -> Self {
        match self.role {
            GoGroupRole::ParenDeclBlock(kind) => Self {
                role: GoGroupRole::ParenDeclBlock(kind),
                layout: false,
                in_control_header: true,
            },
            _ => Self::control_header(),
        }
    }

    pub(super) const fn with_layout(mut self) -> Self {
        self.layout = true;
        self
    }

    pub(super) const fn is_keyed_literal(self) -> bool {
        matches!(self.role, GoGroupRole::CompositeLiteralKeyed)
    }

    pub(super) const fn break_after_comma(self) -> bool {
        self.layout && self.role.has_comma_items()
    }

    pub(super) const fn inline_comment_suffix(self) -> LineSuffixPlan {
        let alignable = !matches!(
            self.role,
            GoGroupRole::FunctionParameters
                | GoGroupRole::TypeParameters(_)
                | GoGroupRole::ReturnList
        );
        LineSuffixPlan {
            leading_ws: if alignable { "" } else { " " },
            width_mode: LineSuffixWidthMode::IgnoreWidth,
            break_policy: if self.layout {
                LineSuffixBreakPolicy::BreakParent
            } else {
                LineSuffixBreakPolicy::KeepParent
            },
            alignable,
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
        _annotations: &[TokenAnnotation],
        pos: usize,
        annotation: TokenAnnotation,
    ) -> TokenAnnotation {
        let Some(TokenTree::Punct(p)) = tokens.get(pos) else {
            return annotation;
        };
        let ch = p.as_char();

        // Slice colons inside Go index/slice brackets (`a[1:2]`, `a[:2]`, `a[1:]`, `a[:]`, `a[1:2:3]`).
        if ch == ':' && self.role == GoGroupRole::IndexOrSlice && !is_walrus_at(tokens, pos) {
            return TokenAnnotation::SliceColon;
        }

        // Send-only channel direction arrow `chan<- T` / `chan<- <-chan T`:
        // require span adjacency after `chan` so `<-chan <-chan int` keeps its
        // separating space before the inner receive arrow.
        if ch == '<'
            && p.spacing() == Spacing::Joint
            && pos > 0
            && is_ident(&tokens[pos - 1], "chan")
            && is_spans_adjacent(&tokens[pos - 1], &tokens[pos])
            && matches!(
                tokens.get(pos + 1),
                Some(TokenTree::Punct(dash)) if dash.as_char() == '-'
            )
        {
            return TokenAnnotation::TightBefore;
        }

        // Logical `&&` after a composite literal brace (`Config{A: 1} && y`):
        // Go has no prefix `&&` operator, so the second `&` is always binary.
        if ch == '&'
            && annotation == TokenAnnotation::PrefixOp
            && p.spacing() == Spacing::Alone
            && pos > 0
            && matches!(
                &tokens[pos - 1],
                TokenTree::Punct(prev) if prev.as_char() == '&' && prev.spacing() == Spacing::Joint
            )
        {
            return TokenAnnotation::Normal;
        }

        // Variadic parameter ellipsis `args ...string` needs a space before `...`,
        // while variadic call spread `args...` and array length `[...]int` stay tight.
        if ch == '.'
            && annotation == TokenAnnotation::Normal
            && is_ellipsis_start(tokens, pos)
            && is_variadic_param_ellipsis(self.role, tokens, pos)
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

        if self.role == GoGroupRole::CallArguments && is_single_huggable_go_argument(inner) {
            return Some(LayoutPlan::HuggingChoice {
                open: open.to_owned(),
                close: close.to_owned(),
            });
        }

        let effective = strip_trailing_inline_comments(inner);
        let explicit_comma = effective.last().is_some_and(is_comma);
        let auto_trailing_comma = if effective.is_empty() || explicit_comma {
            TrailingCommaPolicy::Never
        } else {
            TrailingCommaPolicy::IfBroken
        };

        // Explicit trailing comma forces multiline layout (matching `gofmt`, which
        // strips inline trailing commas except for single pointer type constraints
        // on type declarations like `type Box[T *int,] struct{}`).
        let keep_inline_pointer_comma = self.role
            == GoGroupRole::TypeParameters(GoTypeParamDeclKind::TypeDecl)
            && explicit_comma
            && is_single_pointer_type_param(effective);
        let force_break = if explicit_comma && !keep_inline_pointer_comma {
            LayoutForceBreak::Forced
        } else {
            LayoutForceBreak::Automatic
        };

        Some(LayoutPlan::Delimited(DelimitedLayout {
            edges: LayoutEdgesPlan::Coupled,
            trailing_comma: auto_trailing_comma,
            force_break,
            delimited_loop: Some(DelimitedLoopLayout {
                edges: LayoutEdgesPlan::Coupled,
                singleton_comma: SingletonCommaPolicy::ForceBroken,
                trailing_comma_cap: LoopTrailingCommaCap::Allowed,
                single_item_trailing: SingleItemTrailingComma::IfBroken,
            }),
            flat_prefix: open.to_owned(),
            flat_suffix: close.to_owned(),
            broken_prefix: open.to_owned(),
            broken_suffix: close.to_owned(),
        }))
    }
}

impl GoGroupRole {
    const fn has_comma_items(self) -> bool {
        matches!(
            self,
            Self::CallArguments
                | Self::FunctionParameters
                | Self::ReturnList
                | Self::TypeParameters(_)
                | Self::TypeArguments
                | Self::CompositeLiteralKeyed
                | Self::CompositeLiteralPositional
        )
    }
}

/// Format Go constructs that require structured tabular alignment:
/// - Keyed composite literal items (`Config{Host: "a", Port: 80}`) wrapped in
///   `TabRow(SingleLineOnly)` with `TabColumn(SpaceWhenExpanded)` after `:`.
/// - Structured `const` / `var` / `type` entries inside a Go `ParenBlock` wrapped
///   in `TabRow(FlushAfterMultiline)` with `TabColumn(Space)` (and
///   `TabColumn(OptionalSpacer)` on untyped `Name = Value` entries so they align
///   with neighboring typed `Name Type = Value` rows without stray double spaces).
pub(super) fn format_special(
    tokens: &[TokenTree],
    context: GoContext,
    format_fragment: impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> Option<syn::Result<FormattedCode>> {
    if context.role == GoGroupRole::CompositeLiteralKeyed && context.layout {
        return format_keyed_composite_literal(tokens, context, format_fragment);
    }
    if let GoGroupRole::ParenDeclBlock(kind) = context.role
        && !context.layout
    {
        return format_paren_decl_entry(tokens, kind, context, format_fragment);
    }
    None
}

fn format_keyed_composite_literal(
    tokens: &[TokenTree],
    context: GoContext,
    mut format_fragment: impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> Option<syn::Result<FormattedCode>> {
    if tokens.is_empty()
        || is_single_comma_for_loop(tokens)
        || is_single_inline_meta_directive(tokens)
    {
        return None;
    }

    let mut errors = None;
    let mut out = FormattedCode::new();
    let comment_plan = context.inline_comment_suffix();
    // Preserve `CompositeLiteralKeyed` (without re-entering `format_special`) so
    // elided-type inner literals like `map[string]Config{"a": {Host: "x"}}` are
    // still recognized as nested composite literals.
    let item_policy = MacroSpacingPolicy::Go(GoContext {
        role: GoGroupRole::CompositeLiteralKeyed,
        layout: false,
        in_control_header: false,
    });

    // Split top-level comma-separated entries while retaining each item's
    // trailing comma and inline comments.
    let mut items: Vec<KeyedItem<'_>> = Vec::new();
    let mut pos = 0;
    while pos < tokens.len() {
        let item_start = pos;
        while pos < tokens.len() && !is_comma(&tokens[pos]) {
            pos += 1;
        }
        let item_end = pos;
        let has_comma = pos < tokens.len() && is_comma(&tokens[pos]);
        if has_comma {
            pos += 1;
        }
        let comments_start = pos;
        while pos < tokens.len() && starts_inline_comment(tokens, pos) {
            pos += 3;
        }
        let comments_end = pos;
        items.push(KeyedItem {
            tokens: &tokens[item_start..item_end],
            has_comma,
            comments_start,
            comments_end,
        });
    }

    let last_non_empty = items
        .iter()
        .rposition(|item| !item.tokens.is_empty() || item.comments_start < item.comments_end);

    for (index, item) in items.iter().enumerate() {
        let effective = strip_trailing_inline_comments(item.tokens);
        let inline_comments_offset = effective.len();
        if !effective.is_empty() {
            if let Some(colon_pos) = find_top_level_standalone_colon(effective) {
                let mut row = FormattedCode::new();
                match format_fragment(&effective[..=colon_pos], item_policy) {
                    Ok(key_code) => row.append(key_code),
                    Err(error) => combine(&mut errors, error),
                }
                row.push_argument(QuoteArg::TabColumn {
                    kind: TabColumnKindPlan::SpaceWhenExpanded,
                });
                let value_tokens = &effective[colon_pos + 1..];
                if !value_tokens.is_empty() {
                    match format_fragment(value_tokens, item_policy) {
                        Ok(val_code) => row.append(val_code),
                        Err(error) => combine(&mut errors, error),
                    }
                }
                out.push_layout(
                    row,
                    LayoutPlan::TabRow {
                        mode: TabRowModePlan::SingleLineOnly,
                    },
                );
            } else {
                // Mixed inline `$for` / `$if` inside a keyed literal keeps the
                // full keyed layout context so loop/branch bodies still emit
                // aligned `TabRow` entries.
                let fallback_policy = if is_single_inline_meta_directive(effective) {
                    MacroSpacingPolicy::Go(context)
                } else {
                    item_policy
                };
                match format_fragment(effective, fallback_policy) {
                    Ok(code) => out.append(code),
                    Err(error) => combine(&mut errors, error),
                }
            }
        }

        if item.has_comma {
            out.format_mut().push(',');
        }
        // Comments written before `,` or immediately after `,` both flush as
        // deferred line suffixes after `,`.
        if inline_comments_offset < item.tokens.len() {
            push_trailing_inline_comments_with_plan(
                item.tokens,
                inline_comments_offset,
                comment_plan,
                &mut out,
                &mut errors,
            );
        }
        if item.comments_start < item.comments_end {
            push_trailing_inline_comments_with_plan(
                &tokens[..item.comments_end],
                item.comments_start,
                comment_plan,
                &mut out,
                &mut errors,
            );
        }

        if last_non_empty.is_some_and(|last| index < last) {
            out.push_marker(NoArgMarker::SoftBreak);
        }
    }

    Some(match errors {
        Some(error) => Err(error),
        None => Ok(out),
    })
}

fn format_paren_decl_entry(
    tokens: &[TokenTree],
    kind: GoParenDeclKind,
    context: GoContext,
    mut format_fragment: impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> Option<syn::Result<FormattedCode>> {
    let effective = strip_trailing_inline_comments(tokens);
    if effective.is_empty() || contains_explicit_soft_break(effective) {
        return None;
    }

    let comment_plan = context.inline_comment_suffix();
    let stmt_policy = MacroSpacingPolicy::Go(GoContext::statement());

    match kind {
        GoParenDeclKind::Type => {
            let name_end = consume_go_type_decl_name(effective)?;
            if name_end >= effective.len() {
                return None;
            }
            let mut errors = None;
            let mut row = FormattedCode::new();
            // Keep `ParenDeclBlock(Type)` while formatting the declared name so
            // `[T any]` generic parameters on `type ( Box[T any] struct{} )` are
            // classified as `TypeParameters(TypeDecl)`.
            let name_policy = MacroSpacingPolicy::Go(GoContext {
                role: GoGroupRole::ParenDeclBlock(GoParenDeclKind::Type),
                layout: false,
                in_control_header: false,
            });
            match format_fragment(&effective[..name_end], name_policy) {
                Ok(code) => row.append(code),
                Err(error) => combine(&mut errors, error),
            }
            row.push_argument(QuoteArg::TabColumn {
                kind: TabColumnKindPlan::Space,
            });
            match format_fragment(&effective[name_end..], stmt_policy) {
                Ok(code) => row.append(code),
                Err(error) => combine(&mut errors, error),
            }

            let mut out = FormattedCode::new();
            if context.in_control_header {
                // Control-flow headers (`type ( A struct { ... } )`) open a block
                // outside the header; emit the aligned row directly without wrapping
                // across the block body.
                out.append(row);
            } else {
                out.push_layout(
                    row,
                    LayoutPlan::TabRow {
                        mode: TabRowModePlan::FlushAfterMultiline,
                    },
                );
            }
            push_trailing_inline_comments_with_plan(
                tokens,
                effective.len(),
                comment_plan,
                &mut out,
                &mut errors,
            );
            Some(match errors {
                Some(error) => Err(error),
                None => Ok(out),
            })
        }
        GoParenDeclKind::Value => {
            let names_end = consume_go_value_spec_names(effective)?;
            if names_end >= effective.len() {
                return None;
            }
            let eq_pos = find_top_level_equals(effective, names_end);
            let mut errors = None;
            let mut row = FormattedCode::new();
            match format_fragment(&effective[..names_end], stmt_policy) {
                Ok(code) => row.append(code),
                Err(error) => combine(&mut errors, error),
            }
            match eq_pos {
                Some(pos) if pos == names_end => {
                    row.push_argument(QuoteArg::TabColumn {
                        kind: TabColumnKindPlan::Space,
                    });
                    // Optional second column aligns untyped `a = 1` with typed
                    // `b int = 2` in the same contiguous run without inserting
                    // stray double spaces when no typed initializer shares the run.
                    row.push_argument(QuoteArg::TabColumn {
                        kind: TabColumnKindPlan::OptionalSpacer,
                    });
                    match format_fragment(&effective[names_end..], stmt_policy) {
                        Ok(code) => row.append(code),
                        Err(error) => combine(&mut errors, error),
                    }
                }
                Some(pos) => {
                    row.push_argument(QuoteArg::TabColumn {
                        kind: TabColumnKindPlan::Space,
                    });
                    match format_fragment(&effective[names_end..pos], stmt_policy) {
                        Ok(code) => row.append(code),
                        Err(error) => combine(&mut errors, error),
                    }
                    row.push_argument(QuoteArg::TabColumn {
                        kind: TabColumnKindPlan::Space,
                    });
                    match format_fragment(&effective[pos..], stmt_policy) {
                        Ok(code) => row.append(code),
                        Err(error) => combine(&mut errors, error),
                    }
                }
                None => {
                    row.push_argument(QuoteArg::TabColumn {
                        kind: TabColumnKindPlan::Space,
                    });
                    match format_fragment(&effective[names_end..], stmt_policy) {
                        Ok(code) => row.append(code),
                        Err(error) => combine(&mut errors, error),
                    }
                }
            }

            let mut out = FormattedCode::new();
            if context.in_control_header {
                // Control-flow headers (`var ( f = func() int { ... } )`) open a
                // block outside the header; keep column breaks on the header line
                // so it aligns with preceding entries while the body flushes.
                out.append(row);
            } else {
                out.push_layout(
                    row,
                    LayoutPlan::TabRow {
                        mode: TabRowModePlan::FlushAfterMultiline,
                    },
                );
            }
            push_trailing_inline_comments_with_plan(
                tokens,
                effective.len(),
                comment_plan,
                &mut out,
                &mut errors,
            );
            Some(match errors {
                Some(error) => Err(error),
                None => Ok(out),
            })
        }
    }
}

/// Return whether the brace group at `pos` in a Go token stream should have no
/// separating space before `{` (composite literals `Config{...}`, `[]T{...}`,
/// `[N]T{...}`, `map[K]V{...}`, `Generic[T, U]{...}`, `[]func() int{...}`,
/// `$T(ty){...}`, and empty `struct{}` / `interface{}`).
pub(super) fn is_tight_go_brace(
    context: GoContext,
    tokens: &[TokenTree],
    pos: usize,
    group: &Group,
) -> bool {
    if pos == 0 || group.delimiter() != Delimiter::Brace {
        return false;
    }
    if group.stream().is_empty() && is_empty_struct_or_interface_prefix(&tokens[..pos]) {
        return true;
    }
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    is_go_composite_literal_brace(context, tokens, pos, &inner, &tokens[pos + 1..])
}

/// Return whether `prefix_tokens` before a single-line brace group in
/// `sigil_quote!(Go { ... })` denotes a Go composite literal or empty
/// `struct{}` / `interface{}` type rather than a control-flow block.
pub(super) fn is_go_literal_brace_prefix(
    prefix_tokens: &[TokenTree],
    group: &Group,
    after_tokens: &[TokenTree],
) -> bool {
    if prefix_tokens.is_empty() || group.delimiter() != Delimiter::Brace {
        return false;
    }
    // Empty `struct{}` / `interface{}` when written tight (span-adjacent).
    if group.stream().is_empty()
        && is_empty_struct_or_interface_prefix(prefix_tokens)
        && is_spans_adjacent(
            prefix_tokens.last().expect("non-empty"),
            &TokenTree::Group(group.clone()),
        )
    {
        return true;
    }
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    is_go_composite_literal_brace(
        GoContext::statement(),
        prefix_tokens,
        prefix_tokens.len(),
        &inner,
        after_tokens,
    )
}

fn is_empty_struct_or_interface_prefix(prefix: &[TokenTree]) -> bool {
    prefix
        .last()
        .is_some_and(|token| is_ident(token, "struct") || is_ident(token, "interface"))
}

fn classify_group_role(
    context: GoContext,
    tokens: &[TokenTree],
    pos: usize,
    group: &Group,
    annotation: TokenAnnotation,
    inner: &[TokenTree],
) -> GoGroupRole {
    let parent_role = context.role;
    match group.delimiter() {
        Delimiter::None => GoGroupRole::Parenthesized,
        Delimiter::Brace => {
            if is_go_composite_literal_brace(context, tokens, pos, inner, &tokens[pos + 1..]) {
                if looks_like_keyed_composite_literal(inner) {
                    GoGroupRole::CompositeLiteralKeyed
                } else {
                    GoGroupRole::CompositeLiteralPositional
                }
            } else {
                GoGroupRole::UnstructuredBrace
            }
        }
        Delimiter::Bracket => {
            if inner.is_empty() {
                GoGroupRole::Parenthesized
            } else if let Some(decl_kind) =
                classify_go_declaration_type_params(parent_role, tokens, pos)
            {
                GoGroupRole::TypeParameters(decl_kind)
            } else if annotation == TokenAnnotation::CallOpen && !is_map_key_bracket(tokens, pos) {
                if !contains_top_level_standalone_colon(inner)
                    && (inner.iter().any(is_comma) || is_single_comma_for_loop(inner))
                {
                    GoGroupRole::TypeArguments
                } else {
                    GoGroupRole::IndexOrSlice
                }
            } else {
                GoGroupRole::Parenthesized
            }
        }
        Delimiter::Parenthesis => {
            if is_go_return_list_group(tokens, pos) {
                if inner.iter().any(is_comma) || is_single_comma_for_loop(inner) {
                    GoGroupRole::ReturnList
                } else {
                    GoGroupRole::Parenthesized
                }
            } else if is_go_function_parameter_group(tokens, pos, inner) {
                GoGroupRole::FunctionParameters
            } else if is_go_control_header_before(tokens, pos) {
                GoGroupRole::ControlHeader
            } else if annotation == TokenAnnotation::CallOpen {
                GoGroupRole::CallArguments
            } else {
                GoGroupRole::Parenthesized
            }
        }
    }
}

fn is_map_key_bracket(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0 && is_ident(&tokens[pos - 1], "map")
}

fn classify_go_declaration_type_params(
    parent_role: GoGroupRole,
    tokens: &[TokenTree],
    pos: usize,
) -> Option<GoTypeParamDeclKind> {
    let name_start = consume_ident_or_name_interp_backwards(tokens, pos)?;
    if name_start == 0 {
        return matches!(
            parent_role,
            GoGroupRole::ParenDeclBlock(GoParenDeclKind::Type)
        )
        .then_some(GoTypeParamDeclKind::TypeDecl);
    }
    if is_ident(&tokens[name_start - 1], "type") {
        Some(GoTypeParamDeclKind::TypeDecl)
    } else if is_ident(&tokens[name_start - 1], "func") {
        Some(GoTypeParamDeclKind::FuncDecl)
    } else {
        None
    }
}

fn is_go_function_parameter_group(tokens: &[TokenTree], pos: usize, inner: &[TokenTree]) -> bool {
    if pos == 0 {
        return false;
    }
    // `func(...)` (anonymous func literal or function type)
    if is_ident(&tokens[pos - 1], "func") {
        return true;
    }
    let mut cursor = pos;
    // Skip optional `[T any, U comparable]` type parameters before `(`.
    if matches!(&tokens[cursor - 1], TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket) {
        cursor -= 1;
        if cursor == 0 {
            return false;
        }
    }
    // Skip function / method name (`Ident` or `$N(...)`).
    let Some(name_start) = consume_ident_or_name_interp_backwards(tokens, cursor) else {
        return false;
    };
    if name_start == 0 {
        // Interface method at statement root:
        // - `Method(a int, b string) (int, error)` or `Method(a int) error` / `*User` / `[]byte`
        // - 0-return method whose parameter list carries Go typed/variadic parameter syntax
        //   (`Printf(format string, args ...any)`, `Write(p []byte)`).
        if is_go_interface_method_return_start(tokens, pos) {
            return true;
        }
        let trailing = strip_trailing_inline_comments(&tokens[pos + 1..]);
        return trailing.is_empty() && looks_like_go_typed_param_list(inner);
    }
    // `func Name(...)` or `func Name[...](...)`
    if is_ident(&tokens[name_start - 1], "func") {
        return true;
    }
    // `func (r *Recv) Name(...)`
    name_start >= 2
        && matches!(&tokens[name_start - 1], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
        && is_ident(&tokens[name_start - 2], "func")
}

fn is_go_interface_method_return_start(tokens: &[TokenTree], pos: usize) -> bool {
    let Some(next) = tokens.get(pos + 1) else {
        return false;
    };
    if starts_inline_comment(tokens, pos + 1) || is_spans_adjacent(&tokens[pos], next) {
        return false;
    }
    match next {
        TokenTree::Group(g) => matches!(g.delimiter(), Delimiter::Parenthesis | Delimiter::Bracket),
        TokenTree::Ident(id) => !matches!(
            id.to_string().as_str(),
            "break"
                | "case"
                | "continue"
                | "default"
                | "defer"
                | "else"
                | "fallthrough"
                | "for"
                | "go"
                | "goto"
                | "if"
                | "return"
                | "select"
                | "switch"
        ),
        TokenTree::Punct(p) if p.as_char() == '*' => tokens
            .get(pos + 2)
            .is_some_and(|after| is_spans_adjacent(next, after)),
        TokenTree::Punct(p) if p.as_char() == '<' && p.spacing() == Spacing::Joint => {
            matches!(tokens.get(pos + 2), Some(TokenTree::Punct(d)) if d.as_char() == '-')
                && tokens.get(pos + 3).is_some_and(|t| is_ident(t, "chan"))
        }
        TokenTree::Punct(p) if p.as_char() == '$' => {
            tokens.get(pos + 2).is_some_and(|t| is_ident(t, "T"))
        }
        _ => false,
    }
}

fn looks_like_go_typed_param_list(inner: &[TokenTree]) -> bool {
    if inner.is_empty() {
        return false;
    }
    for raw_item in inner.split(is_comma) {
        let item = strip_trailing_inline_comments(raw_item);
        if item.is_empty() {
            continue;
        }
        let Some(after_name) = consume_ident_or_name_interp(item, 0) else {
            continue;
        };
        if after_name >= item.len() {
            continue;
        }
        let name_tok = &item[after_name - 1];
        let type_start = &item[after_name];
        // Variadic parameter: `args ...any` (`...` followed by a type token).
        if is_ellipsis_start(item, after_name) && after_name + 3 < item.len() {
            return true;
        }
        // Reject span-adjacent forms (`arr[0]`, `Config{...}`, `pkg.Fn`, `fn()`).
        if is_spans_adjacent(name_tok, type_start) {
            continue;
        }
        match type_start {
            // `a int`, `ctx context.Context`, `m map[K]V`, `ch chan<- int`, `fn func(...)`
            TokenTree::Ident(id)
                if !matches!(
                    id.to_string().as_str(),
                    "in" | "if" | "for" | "else" | "return"
                ) =>
            {
                return true;
            }
            // `p []byte`, `a [4]int`
            TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket => return true,
            // `u *User` (tight `*` before type, distinct from binary `a * b`)
            TokenTree::Punct(p)
                if p.as_char() == '*'
                    && item
                        .get(after_name + 1)
                        .is_some_and(|after| is_spans_adjacent(type_start, after)) =>
            {
                return true;
            }
            // `ch <-chan int`
            TokenTree::Punct(p)
                if p.as_char() == '<'
                    && p.spacing() == Spacing::Joint
                    && matches!(item.get(after_name + 1), Some(TokenTree::Punct(d)) if d.as_char() == '-')
                    && item
                        .get(after_name + 2)
                        .is_some_and(|t| is_ident(t, "chan")) =>
            {
                return true;
            }
            // `x $T(ty)`
            TokenTree::Punct(p)
                if p.as_char() == '$'
                    && item.get(after_name + 1).is_some_and(|t| is_ident(t, "T")) =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

fn is_go_return_list_group(tokens: &[TokenTree], pos: usize) -> bool {
    if pos == 0 {
        return false;
    }
    let TokenTree::Group(prev_group) = &tokens[pos - 1] else {
        return false;
    };
    if prev_group.delimiter() != Delimiter::Parenthesis
        || is_spans_adjacent(&tokens[pos - 1], &tokens[pos])
    {
        return false;
    }
    let prev_inner: Vec<TokenTree> = prev_group.stream().into_iter().collect();
    is_go_function_parameter_group(tokens, pos - 1, &prev_inner)
}

fn is_go_control_header_before(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Ident(id) if matches!(id.to_string().as_str(), "if" | "for" | "switch")
        )
}

fn is_go_composite_literal_brace(
    context: GoContext,
    tokens: &[TokenTree],
    pos: usize,
    inner: &[TokenTree],
    after_tokens: &[TokenTree],
) -> bool {
    if contains_semicolon(inner) || starts_with_go_block_keyword(inner) {
        return false;
    }
    let parent_role = context.role;
    // Elided-type inner composite literal inside slice/map literal:
    // `[]Config{{Host: "a"}, {Host: "b"}}` or `map[string]Config{"a": {Host: "x"}}`.
    if pos == 0
        && matches!(
            parent_role,
            GoGroupRole::CompositeLiteralPositional | GoGroupRole::CompositeLiteralKeyed
        )
    {
        return true;
    }
    if pos > 0
        && matches!(
            parent_role,
            GoGroupRole::CompositeLiteralPositional | GoGroupRole::CompositeLiteralKeyed
        )
        && matches!(&tokens[pos - 1], TokenTree::Punct(p) if matches!(p.as_char(), ',' | ':'))
    {
        return true;
    }
    go_composite_literal_type_start(&tokens[..pos], context, after_tokens).is_some()
}

/// If `prefix` ends with a valid Go composite literal type (`Config`,
/// `pkg.Config`, `[]T`, `[N]T`, `[...]T`, `map[K]V`, `Generic[T, U]`,
/// `[]func() int`, `struct{}`, `$T(ty)`, `$N(name)`), return the start index of
/// that type.
///
/// Rejects `func` / `type` declarations and ambiguous control-flow block
/// headers (`if x == y {`, `for _, x := range items {`), while allowing
/// unambiguous composite prefixes (`[]T`, `[N]T`, `[...]T`, `map[K]V`,
/// `struct{}`) and continued literals inside headers (`if x == Config{A: 1} {`,
/// `case Config{A: 1}:`).
fn go_composite_literal_type_start(
    prefix: &[TokenTree],
    context: GoContext,
    after_tokens: &[TokenTree],
) -> Option<usize> {
    let mut cursor = prefix.len();
    if cursor == 0 {
        return None;
    }

    // Parse the trailing base type before `{`.
    let mut starts_with_composite_type_prefix = false;
    let mut base_is_func_type = false;
    if let Some(func_start) = consume_go_func_type_backwards(prefix, cursor) {
        cursor = func_start;
        base_is_func_type = true;
    } else {
        match &prefix[cursor - 1] {
            // `struct{}{...}` or `interface{}{...}`
            TokenTree::Group(g) if g.delimiter() == Delimiter::Brace && g.stream().is_empty() => {
                if cursor >= 2 && is_empty_struct_or_interface_prefix(&prefix[..cursor - 1]) {
                    cursor -= 2;
                    starts_with_composite_type_prefix = true;
                } else {
                    return None;
                }
            }
            // `Generic[T, U]{...}` or `pkg.Generic[T, U]{...}`
            TokenTree::Group(g)
                if g.delimiter() == Delimiter::Bracket && !g.stream().is_empty() =>
            {
                cursor -= 1;
                cursor = consume_go_qualified_type_name_backwards(prefix, cursor)?;
            }
            // `Config{...}`, `pkg.Config{...}`, `[]int{...}`, `map[K]V{...}`, `$T(ty){...}`, `$N(ty){...}`
            _ => {
                cursor = consume_go_qualified_type_name_backwards(prefix, cursor)?;
            }
        }
    }

    // Peel leading Go composite type prefixes: `[]`, `[N]`, `[...]`, `map[K]`, `*` after `]`.
    loop {
        if cursor == 0 {
            break;
        }
        match &prefix[cursor - 1] {
            TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket => {
                // `map[K]`
                if cursor >= 2 && is_ident(&prefix[cursor - 2], "map") {
                    cursor -= 2;
                    starts_with_composite_type_prefix = true;
                    continue;
                }
                // `[]`, `[N]`, `[...]` (must not be an index on an expression ident)
                let preceded_by_non_map_expr = cursor >= 2
                    && matches!(
                        &prefix[cursor - 2],
                        TokenTree::Ident(id) if !GO_NON_TYPE_KEYWORDS.contains(&id.to_string().as_str())
                    );
                if !preceded_by_non_map_expr {
                    cursor -= 1;
                    starts_with_composite_type_prefix = true;
                    continue;
                }
                break;
            }
            TokenTree::Punct(p) if p.as_char() == '*' => {
                // Pointer element inside `[]*T` or `map[K]*T` (not standalone `*Config{}`).
                if cursor >= 2
                    && matches!(
                        &prefix[cursor - 2],
                        TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket
                    )
                {
                    cursor -= 1;
                    continue;
                }
                break;
            }
            _ => break,
        }
    }

    // A bare `func() int { ... }` is a function literal, never a composite literal;
    // it is a composite literal only as an element of `[]func() int{...}` / `map[K]func() int{...}`.
    if base_is_func_type && !starts_with_composite_type_prefix {
        return None;
    }

    let before_type = &prefix[..cursor];
    // `func` and `type` declaration headers never end in a top-level composite literal
    // (e.g., `func foo() []int { return nil }` is a function body, not a slice literal).
    if before_type
        .first()
        .is_some_and(|first| is_ident(first, "func") || is_ident(first, "type"))
    {
        return None;
    }

    let in_block_header = inside_active_go_control_header(before_type);
    if in_block_header
        && !starts_with_composite_type_prefix
        && !followed_by_go_literal_continuation(after_tokens, context.in_control_header)
    {
        return None;
    }

    if cursor == 0 {
        let in_expr_parent = !matches!(
            context.role,
            GoGroupRole::Statement | GoGroupRole::UnstructuredBrace
        );
        if in_expr_parent || starts_with_composite_type_prefix {
            return Some(0);
        }
        // Standalone statement-root composite literal like `Config{Host: "a"}`,
        // `pkg.Config{...}`, or `$T(ty){...}`.
        let first_is_type_like = match &prefix[0] {
            TokenTree::Ident(id) => {
                let s = id.to_string();
                s.starts_with(|c: char| c.is_uppercase())
                    || prefix
                        .get(1)
                        .is_some_and(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == '.'))
            }
            TokenTree::Punct(p) if p.as_char() == '$' => true,
            _ => false,
        };
        return first_is_type_like.then_some(0);
    }

    let allowed = match &prefix[cursor - 1] {
        TokenTree::Ident(id) => matches!(id.to_string().as_str(), "return" | "range" | "case"),
        TokenTree::Punct(p) => match p.as_char() {
            '=' => {
                // Allow `=`, `:=`, `==`, `!=`; reject `<=`, `>=`.
                is_single_equals(prefix, cursor - 1)
                    || (cursor >= 2
                        && matches!(
                            &prefix[cursor - 2],
                            TokenTree::Punct(prev)
                                if matches!(prev.as_char(), ':' | '=' | '!')
                                    && prev.spacing() == Spacing::Joint
                        ))
            }
            '-' => {
                // Channel send `ch <- Event{...}`
                cursor >= 2
                    && matches!(
                        &prefix[cursor - 2],
                        TokenTree::Punct(lt)
                            if lt.as_char() == '<' && lt.spacing() == Spacing::Joint
                    )
            }
            ',' | ':' | '&' | '|' | '+' | '!' => true,
            _ => false,
        },
        _ => false,
    };
    allowed.then_some(cursor)
}

/// Match a Go function type (`func()`, `func(int) error`, `func() (int, error)`,
/// `func() *User`, `func() []byte`) ending at `end`, returning the index of `func`.
fn consume_go_func_type_backwards(prefix: &[TokenTree], end: usize) -> Option<usize> {
    if end < 2 {
        return None;
    }
    // Zero-return `func(...)`
    if matches!(&prefix[end - 1], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
        && is_ident(&prefix[end - 2], "func")
    {
        return Some(end - 2);
    }
    // Single- or multi-return `func(...) Ret`
    let ret_start = match &prefix[end - 1] {
        TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis => end - 1,
        TokenTree::Group(g) if g.delimiter() == Delimiter::Brace && g.stream().is_empty() => {
            if end >= 2 && is_empty_struct_or_interface_prefix(&prefix[..end - 1]) {
                end - 2
            } else {
                return None;
            }
        }
        _ => {
            let mut start = consume_go_qualified_type_name_backwards(prefix, end)?;
            while start > 0 {
                match &prefix[start - 1] {
                    TokenTree::Punct(p) if p.as_char() == '*' => start -= 1,
                    TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket => start -= 1,
                    _ => break,
                }
            }
            start
        }
    };
    if ret_start >= 2
        && matches!(
            &prefix[ret_start - 1],
            TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis
        )
        && is_ident(&prefix[ret_start - 2], "func")
    {
        Some(ret_start - 2)
    } else {
        None
    }
}

fn consume_go_qualified_type_name_backwards(prefix: &[TokenTree], end: usize) -> Option<usize> {
    // Reject Go non-type keywords (`if`, `for`, `switch`, `struct`, `interface`, `func`, ...).
    if end > 0
        && let TokenTree::Ident(id) = &prefix[end - 1]
        && GO_NON_TYPE_KEYWORDS.contains(&id.to_string().as_str())
    {
        return None;
    }
    let mut cursor = consume_ident_or_type_or_name_interp_backwards(prefix, end)?;
    if cursor >= 2
        && matches!(&prefix[cursor - 1], TokenTree::Punct(p) if p.as_char() == '.')
        && let Some(pkg_start) = consume_ident_or_name_interp_backwards(prefix, cursor - 1)
    {
        cursor = pkg_start;
    }
    Some(cursor)
}

fn consume_ident_or_type_or_name_interp_backwards(
    tokens: &[TokenTree],
    end: usize,
) -> Option<usize> {
    if let Some(start) = consume_ident_or_name_interp_backwards(tokens, end) {
        return Some(start);
    }
    if end >= 3
        && matches!(&tokens[end - 1], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
        && is_ident(&tokens[end - 2], "T")
        && matches!(&tokens[end - 3], TokenTree::Punct(p) if p.as_char() == '$')
    {
        return Some(end - 3);
    }
    None
}

fn inside_active_go_control_header(before_type: &[TokenTree]) -> bool {
    before_type.first().is_some_and(|first| {
        matches!(
            first,
            TokenTree::Ident(id)
                if matches!(
                    id.to_string().as_str(),
                    "if" | "for" | "switch" | "select" | "else" | "case" | "default"
                )
        )
    })
}

fn followed_by_go_literal_continuation(
    after_tokens: &[TokenTree],
    in_control_header: bool,
) -> bool {
    let Some(first) = after_tokens.first() else {
        // Inside an already-separated control-flow header, the opening block `{`
        // immediately follows the end of the header token slice.
        return in_control_header;
    };
    match first {
        TokenTree::Group(g) => g.delimiter() == Delimiter::Brace,
        TokenTree::Punct(p) => match p.as_char() {
            ';' | ':' | ',' | '.' => true,
            '&' => {
                p.spacing() == Spacing::Joint
                    && matches!(after_tokens.get(1), Some(TokenTree::Punct(n)) if n.as_char() == '&')
            }
            '|' => {
                p.spacing() == Spacing::Joint
                    && matches!(after_tokens.get(1), Some(TokenTree::Punct(n)) if n.as_char() == '|')
            }
            '=' => {
                p.spacing() == Spacing::Joint
                    && matches!(after_tokens.get(1), Some(TokenTree::Punct(n)) if n.as_char() == '=')
            }
            '!' => {
                p.spacing() == Spacing::Joint
                    && matches!(after_tokens.get(1), Some(TokenTree::Punct(n)) if n.as_char() == '=')
            }
            _ => false,
        },
        _ => false,
    }
}

fn starts_with_go_block_keyword(inner: &[TokenTree]) -> bool {
    matches!(
        inner.first(),
        Some(TokenTree::Ident(id)) if GO_BLOCK_START_KEYWORDS.contains(&id.to_string().as_str())
    )
}

fn looks_like_keyed_composite_literal(inner: &[TokenTree]) -> bool {
    contains_top_level_standalone_colon(inner)
        || single_for_loop_body_matches(inner, contains_top_level_standalone_colon)
}

fn is_single_inline_meta_directive(tokens: &[TokenTree]) -> bool {
    let effective = strip_trailing_inline_comments(tokens);
    if effective.len() < 4 || !matches!(&effective[0], TokenTree::Punct(p) if p.as_char() == '$') {
        return false;
    }
    if is_ident(&effective[1], "for") {
        return effective.len() == 4
            && matches!(&effective[2], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
            && matches!(&effective[3], TokenTree::Group(g) if g.delimiter() == Delimiter::Brace);
    }
    if is_ident(&effective[1], "if") {
        let mut pos = 4;
        if !matches!(&effective[2], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
            || !matches!(&effective[3], TokenTree::Group(g) if g.delimiter() == Delimiter::Brace)
        {
            return false;
        }
        while pos < effective.len() {
            if !matches!(&effective[pos], TokenTree::Punct(p) if p.as_char() == '$') {
                return false;
            }
            if effective
                .get(pos + 1)
                .is_some_and(|t| is_ident(t, "else_if"))
            {
                if !matches!(effective.get(pos + 2), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis)
                    || !matches!(effective.get(pos + 3), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace)
                {
                    return false;
                }
                pos += 4;
            } else if effective.get(pos + 1).is_some_and(|t| is_ident(t, "else")) {
                return pos + 3 == effective.len()
                    && matches!(effective.get(pos + 2), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace);
            } else {
                return false;
            }
        }
        return true;
    }
    false
}

fn is_single_huggable_go_argument(inner: &[TokenTree]) -> bool {
    let effective = strip_trailing_inline_comments(inner);
    if effective.is_empty() || effective.iter().any(is_comma) {
        return false;
    }
    let Some(TokenTree::Group(last_group)) = effective.last() else {
        return false;
    };
    if last_group.delimiter() != Delimiter::Brace {
        return false;
    }
    let brace_inner: Vec<TokenTree> = last_group.stream().into_iter().collect();
    if brace_inner.is_empty()
        || group_has_explicit_newline(last_group, &brace_inner)
        || contains_explicit_soft_break(&brace_inner)
    {
        return false;
    }
    let prefix = &effective[..effective.len() - 1];
    // Optional leading `&` (`foo(&Config{...})`).
    let type_prefix = if matches!(prefix.first(), Some(TokenTree::Punct(p)) if p.as_char() == '&') {
        &prefix[1..]
    } else {
        prefix
    };
    let call_ctx = GoContext {
        role: GoGroupRole::CallArguments,
        layout: false,
        in_control_header: false,
    };
    go_composite_literal_type_start(type_prefix, call_ctx, &[]) == Some(0)
        && is_go_composite_literal_brace(
            call_ctx,
            effective,
            effective.len() - 1,
            &brace_inner,
            &[],
        )
}

fn is_single_pointer_type_param(effective: &[TokenTree]) -> bool {
    let trimmed = if effective.last().is_some_and(is_comma) {
        &effective[..effective.len() - 1]
    } else {
        effective
    };
    if trimmed.is_empty() || trimmed.iter().any(is_comma) {
        return false;
    }
    let Some(after_name) = consume_ident_or_name_interp(trimmed, 0) else {
        return false;
    };
    matches!(trimmed.get(after_name), Some(TokenTree::Punct(p)) if p.as_char() == '*')
}

fn is_walrus_at(tokens: &[TokenTree], pos: usize) -> bool {
    matches!(
        (tokens.get(pos), tokens.get(pos + 1)),
        (Some(TokenTree::Punct(colon)), Some(TokenTree::Punct(eq)))
            if colon.as_char() == ':' && colon.spacing() == Spacing::Joint && eq.as_char() == '='
    )
}

fn find_top_level_standalone_colon(tokens: &[TokenTree]) -> Option<usize> {
    for (index, token) in tokens.iter().enumerate() {
        if let TokenTree::Punct(p) = token
            && p.as_char() == ':'
            && !is_walrus_at(tokens, index)
        {
            return Some(index);
        }
    }
    None
}

fn contains_top_level_standalone_colon(tokens: &[TokenTree]) -> bool {
    find_top_level_standalone_colon(tokens).is_some()
}

fn find_top_level_equals(tokens: &[TokenTree], start: usize) -> Option<usize> {
    (start..tokens.len()).find(|&index| is_single_equals(tokens, index))
}

fn is_ellipsis_start(tokens: &[TokenTree], pos: usize) -> bool {
    matches!(
        (tokens.get(pos), tokens.get(pos + 1), tokens.get(pos + 2)),
        (
            Some(TokenTree::Punct(p1)),
            Some(TokenTree::Punct(p2)),
            Some(TokenTree::Punct(p3)),
        ) if p1.as_char() == '.'
            && p1.spacing() == Spacing::Joint
            && p2.as_char() == '.'
            && p2.spacing() == Spacing::Joint
            && p3.as_char() == '.'
    )
}

fn is_variadic_param_ellipsis(role: GoGroupRole, tokens: &[TokenTree], pos: usize) -> bool {
    if !matches!(
        role,
        GoGroupRole::FunctionParameters | GoGroupRole::Statement | GoGroupRole::Parenthesized
    ) {
        return false;
    }
    // Must be preceded by an identifier (e.g. `args ...string`) and followed by
    // a type token (not `,`, `)`, or EOF, which would be a variadic call spread `args...`).
    if pos == 0 || consume_ident_or_name_interp_backwards(tokens, pos).is_none() {
        return false;
    }
    match tokens.get(pos + 3) {
        None => false,
        Some(TokenTree::Punct(p)) if matches!(p.as_char(), ',' | ';' | ')') => false,
        Some(_) => true,
    }
}

fn consume_go_type_decl_name(tokens: &[TokenTree]) -> Option<usize> {
    let mut cursor = consume_ident_or_name_interp(tokens, 0)?;
    if matches!(
        tokens.get(cursor),
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Bracket
    ) {
        cursor += 1;
    }
    Some(cursor)
}

fn consume_go_value_spec_names(tokens: &[TokenTree]) -> Option<usize> {
    let mut cursor = consume_ident_or_name_interp(tokens, 0)?;
    while cursor < tokens.len() && is_comma(&tokens[cursor]) {
        let next = consume_ident_or_name_interp(tokens, cursor + 1)?;
        cursor = next;
    }
    Some(cursor)
}
