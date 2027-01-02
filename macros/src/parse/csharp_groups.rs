//! C#-owned delimiter, angle-generic, bracket, colon, brace, control-flow, and
//! attached `=`/`=>` classification for `sigil_quote!(CSharp { ... })`.
//!
//! Operates strictly on proc-macro token trees so C#'s `CSharpier 1.4.3`
//! layout policies (zero trailing commas on `(...)`/`<...>`/indexers,
//! `IfBroken` trailing commas on `[...]` collection expressions and
//! object/collection/array/`with`/anonymous initializers, Allman `\n{`
//! multiline initializers and collapsed empty `{ }` blocks, single-collection
//! hugging calls, 4-tier `= rhs` and 3-tier `=> rhs` attachment, contextual
//! ` : ` vs `: ` spacing, unary `^1` and `..` ranges, tight `?.`/`?[`/`!`/`::`/
//! `->`/`@`, `catch (...) when (...)` continuation, single-line auto-properties,
//! and `switch` statement vs expression disambiguation) stay target-owned
//! without leaking C# rules into the shared renderer or generic macro walker.

use proc_macro2::{Delimiter, Group, Spacing, TokenTree};

use super::annotate::TokenAnnotation;
use super::brace_classifier::{BraceKind, has_statement_marker, should_be_block_or_multiline};
use super::recovery::combine;
use super::spacing::{ColonSpacing, MacroSpacingPolicy};
use super::util::{
    AngleGroupMatch, angle_group_has_explicit_newline, consume_ident_or_name_interp_backwards,
    contains_explicit_soft_break, contains_semicolon, ends_with_fat_arrow,
    find_matching_generic_close, find_matching_generic_open, group_has_explicit_newline,
    has_blank_line_or_multiline_inline_meta, is_comma, is_double_colon_at, is_fat_arrow_at,
    is_ident, is_semicolon, is_single_comma_for_loop, is_single_equals, is_spans_adjacent,
    push_trailing_inline_comments, skip_balanced_angles, skip_balanced_angles_backwards,
    strip_trailing_inline_comments,
};
use crate::ir::{
    CSharpInitializerBreakPolicy, DelimitedLayout, DelimitedLoopLayout, FormattedCode,
    LayoutEdgesPlan, LayoutForceBreak, LayoutPlan, LoopTrailingCommaCap, NoArgMarker,
    SingleItemTrailingComma, SingletonCommaPolicy, TrailingCommaPolicy,
};

/// Active C# syntactic context threaded through `MacroSpacingPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CSharpContext {
    role: CSharpGroupRole,
    layout: bool,
    in_control_header: bool,
}

/// Syntactic role of a C# delimited token region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CSharpGroupRole {
    Statement,
    CallArguments,
    MethodParameters,
    LambdaParameters,
    AttributeArguments,
    TypeParameters,
    TypeArguments,
    Attribute,
    ArrayRank,
    Indexer,
    /// `[a, b, c]` collection expression inside calls, expressions, or nested collections.
    CollectionExpression,
    /// `[a, b, c]` collection expression directly after `=` or `return`,
    /// breaking onto `\n[` at the statement's indentation level.
    CollectionAfterAssign,
    /// `{ A = 1, B = 2 }` initializer attached to `new Foo`, `new[]`, `with`, or `new`,
    /// using `" { "` / `" }"` when flat and `"\n{"` / `"}"` when broken.
    AttachedInitializer(CSharpInitializerBreakPolicy),
    /// `{ "a", 1 }` nested initializer element inside an outer initializer,
    /// using `"{ "` / `" }"` when flat and `"{"` / `"}"` when broken.
    InlineInitializer,
    Tuple,
    ControlHeader,
    ForHeader,
    Parenthesized,
    UnstructuredBrace,
}

/// Matched top-level C# statement eligible for attached `= rhs`, `=> rhs`,
/// generic `new Type<...> { ... }` cascade, `catch (...) when (...)`, or
/// constructor `: base(...)`/`: this(...)` delegation layout.
enum SpecialMatch {
    AttachedEquals {
        eq_pos: usize,
        rhs_end: usize,
        plan: LayoutPlan,
    },
    AttachedArrow {
        arrow_pos: usize,
        rhs_end: usize,
    },
    GenericInitializerPrefix {
        prefix_end: usize,
        rhs_end: usize,
    },
    CatchWhen {
        when_pos: usize,
        end_pos: usize,
    },
    ConstructorDelegation {
        colon_pos: usize,
        arrow_pos: Option<usize>,
        end_pos: usize,
    },
    WhereClauses {
        where_positions: Vec<usize>,
        end_pos: usize,
    },
    AttributedParameters,
}

const CSHARP_MODIFIER_KEYWORDS: &[&str] = &[
    "public",
    "private",
    "protected",
    "internal",
    "static",
    "readonly",
    "abstract",
    "virtual",
    "override",
    "sealed",
    "extern",
    "unsafe",
    "volatile",
    "async",
    "partial",
    "new",
    "const",
    "ref",
    "required",
    "file",
    "scoped",
];

const CSHARP_SPACE_BEFORE_PAREN_KEYWORDS: &[&str] = &[
    "if", "for", "foreach", "while", "switch", "catch", "when", "using", "lock", "fixed",
];

const CSHARP_CONTROL_HEADER_KEYWORDS: &[&str] = &[
    "if", "foreach", "while", "switch", "catch", "when", "using", "lock", "fixed",
];

const CSHARP_NON_ASSIGN_START_KEYWORDS: &[&str] = &[
    "if",
    "else",
    "for",
    "foreach",
    "while",
    "do",
    "switch",
    "case",
    "default",
    "return",
    "throw",
    "try",
    "catch",
    "finally",
    "lock",
    "fixed",
    "checked",
    "unchecked",
    "class",
    "struct",
    "interface",
    "enum",
    "record",
    "namespace",
    "yield",
    "goto",
    "break",
    "continue",
];

const CSHARP_PREFIX_CARET_KEYWORDS: &[&str] = &[
    "return", "case", "in", "is", "and", "or", "not", "throw", "yield", "await",
];

const CSHARP_ACCESSOR_MODIFIERS: &[&str] = &["private", "protected", "internal"];

impl CSharpContext {
    pub(super) const fn statement() -> Self {
        Self {
            role: CSharpGroupRole::Statement,
            layout: false,
            in_control_header: false,
        }
    }

    pub(super) const fn control_header() -> Self {
        Self {
            role: CSharpGroupRole::Statement,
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
        matches!(self.role, CSharpGroupRole::Statement) && !self.layout && !self.in_control_header
    }

    pub(super) const fn break_after_comma(self) -> bool {
        self.layout && self.role.has_comma_items()
    }

    pub(super) const fn break_after_semicolon(self) -> bool {
        self.layout && matches!(self.role, CSharpGroupRole::ForHeader)
    }

    pub(super) const fn loop_trailing_comma_cap(self) -> LoopTrailingCommaCap {
        if self.role.allows_trailing_comma() {
            LoopTrailingCommaCap::Allowed
        } else {
            LoopTrailingCommaCap::Forbidden
        }
    }

    pub(super) fn annotate_group(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
    ) -> TokenAnnotation {
        match group.delimiter() {
            Delimiter::Parenthesis => {
                // Always insert a space before `(` after C# control keywords
                // (`foreach (`, `using (`, `lock (`, `fixed (`, `when (`) even
                // when written span-adjacent, unless accessed as a member (`.using(`).
                if is_space_before_paren_keyword(tokens, pos) {
                    return TokenAnnotation::Normal;
                }
                // Keep `typeof(T)`, `sizeof(T)`, `nameof(x)`, and `default(T)` tight
                // even though `typeof` is in shared `CONTROL_FLOW_KEYWORDS`.
                if is_tight_operator_paren_keyword(tokens, pos)
                    && is_spans_adjacent(&tokens[pos - 1], &tokens[pos])
                {
                    return TokenAnnotation::CallOpen;
                }
                annotation
            }
            Delimiter::Brace => {
                let inner: Vec<TokenTree> = group.stream().into_iter().collect();
                if attached_initializer_owns_leading_whitespace(tokens, pos, &inner) {
                    return TokenAnnotation::CallOpen;
                }
                annotation
            }
            Delimiter::Bracket => {
                let inner: Vec<TokenTree> = group.stream().into_iter().collect();
                if self.collection_after_assign_owns_leading_whitespace(
                    tokens, pos, group, annotation, &inner,
                ) {
                    return TokenAnnotation::CallOpen;
                }
                annotation
            }
            Delimiter::None => annotation,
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

    /// Return whether a non-layout C# brace group should receive single-line
    /// padding spaces: empty `{ }`, single-line auto-properties (`{ get; set; }`),
    /// single-line accessors (`get { return _x; }`), and property patterns
    /// (`{ Length: > 0 }`).
    pub(super) fn pads_inline_braces(self, group: &Group, inner: &[TokenTree]) -> bool {
        if group.delimiter() != Delimiter::Brace {
            return false;
        }
        if inner.is_empty() {
            return true;
        }
        !group_has_explicit_newline(group, inner) && !contains_explicit_soft_break(inner)
    }

    pub(super) fn annotate_punctuation(
        self,
        tokens: &[TokenTree],
        annotations: &[TokenAnnotation],
        pos: usize,
        annotation: TokenAnnotation,
    ) -> TokenAnnotation {
        match annotation {
            TokenAnnotation::GenericOpen
                if !is_valid_csharp_generic_open(tokens, annotations, pos) =>
            {
                return TokenAnnotation::Normal;
            }
            TokenAnnotation::GenericClose
                if !find_matching_generic_open(annotations, pos).is_some_and(|open| {
                    is_valid_csharp_generic_open(tokens, annotations, open)
                }) =>
            {
                return TokenAnnotation::Normal;
            }
            _ => {}
        }

        let Some(TokenTree::Punct(p)) = tokens.get(pos) else {
            return annotation;
        };
        let ch = p.as_char();

        // C# has no tight single-colon syntax like Lua `obj:method()`; downgrade
        // `MethodCallColon` so compact `[return:NotNull]` or `Connect(host:"x")`
        // still emits `: `.
        if ch == ':' && annotation == TokenAnnotation::MethodCallColon {
            return TokenAnnotation::Normal;
        }

        // Unary index-from-end `^` (`arr[^1]`, `arr[1..^1]`, `var idx = ^1;`),
        // keeping binary XOR (`a ^ b`) and compound (`a ^= b`) spaced.
        if ch == '^' && is_unary_caret(tokens, annotations, pos, p) {
            return TokenAnnotation::PrefixOp;
        }

        // Prefix range `..` (`var r = ..5;`, `return ..^1;`) allows a space
        // before the first dot while keeping `..` attached to its upper bound.
        // Inside C# 12 collection expressions (`[.. first, .. second]`), the
        // second `.` of a spread element ALSO carries `DotArg` so a single space
        // follows `..`.
        if ch == '.' {
            if p.spacing() == Spacing::Joint
                && matches!(
                    tokens.get(pos + 1),
                    Some(TokenTree::Punct(next)) if next.as_char() == '.'
                )
                && !is_range_lower_bound(tokens, annotations, pos)
            {
                return TokenAnnotation::DotArg;
            }
            if matches!(
                self.role,
                CSharpGroupRole::CollectionExpression | CSharpGroupRole::CollectionAfterAssign
            ) && p.spacing() == Spacing::Alone
                && pos >= 1
                && matches!(
                    tokens.get(pos - 1),
                    Some(TokenTree::Punct(prev))
                        if prev.as_char() == '.' && prev.spacing() == Spacing::Joint
                )
                && !is_range_lower_bound(tokens, annotations, pos - 1)
            {
                return TokenAnnotation::DotArg;
            }
        }

        annotation
    }

    /// Return an explicit single-token spacing override for `:` in C#:
    /// ` : ` for type inheritance (`class A : B`, `enum E : byte`), `where`
    /// constraints (`where T : IComparable<T>`), and constructor delegation
    /// (`: base(x)`, `: this(x)`), while keeping named arguments, `case`/`default`,
    /// attribute targets, labels, and property patterns compact (`: `).
    pub(super) fn colon_spacing(
        self,
        tokens: &[TokenTree],
        annotations: &[TokenAnnotation],
        pos: usize,
    ) -> Option<ColonSpacing> {
        if matches!(
            annotations.get(pos),
            Some(
                TokenAnnotation::MethodCallColon
                    | TokenAnnotation::PathSepComplete
                    | TokenAnnotation::DoubleColonOp
            )
        ) {
            return None;
        }
        if matches!(
            self.role,
            CSharpGroupRole::Statement | CSharpGroupRole::UnstructuredBrace
        ) && (is_where_constraint_colon(tokens, pos)
            || is_constructor_delegation_colon(tokens, pos)
            || is_type_inheritance_colon(tokens, pos))
        {
            return Some(ColonSpacing::SpaceBefore);
        }
        None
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
            || contains_explicit_soft_break(inner)
        {
            return None;
        }

        if let CSharpGroupRole::AttachedInitializer(force_break) = self.role {
            if has_blank_line_or_multiline_inline_meta(inner) {
                return None;
            }
            return Some(LayoutPlan::CSharpAttachedInitializer {
                trailing_comma: trailing_comma_for_items(inner),
                force_break,
            });
        }

        if self.role == CSharpGroupRole::InlineInitializer {
            if has_blank_line_or_multiline_inline_meta(inner) {
                return None;
            }
            return Some(coupled_trailing_comma_layout(inner, "{ ", " }", "{", "}"));
        }

        if group_has_explicit_newline(group, inner) {
            return None;
        }

        if matches!(
            self.role,
            CSharpGroupRole::ControlHeader | CSharpGroupRole::ForHeader
        ) {
            return Some(LayoutPlan::Delimited(DelimitedLayout {
                edges: LayoutEdgesPlan::Coupled,
                trailing_comma: TrailingCommaPolicy::Never,
                force_break: LayoutForceBreak::Automatic,
                delimited_loop: None,
                flat_prefix: open.to_owned(),
                flat_suffix: close.to_owned(),
                broken_prefix: open.to_owned(),
                broken_suffix: close.to_owned(),
            }));
        }

        if self.role == CSharpGroupRole::CallArguments && is_sole_collection_argument(inner) {
            return Some(LayoutPlan::CSharpHuggingCall);
        }

        if self.role == CSharpGroupRole::CollectionAfterAssign {
            return Some(coupled_trailing_comma_layout(inner, " [", "]", "\n[", "]"));
        }

        if self.role == CSharpGroupRole::CollectionExpression {
            return Some(coupled_trailing_comma_layout(inner, "[", "]", "[", "]"));
        }

        if self.role == CSharpGroupRole::Indexer
            && !inner.iter().any(is_comma)
            && !is_single_comma_for_loop(inner)
        {
            return None;
        }

        if !self.role.has_comma_items() {
            return None;
        }

        Some(coupled_no_trailing_comma_layout(open, close))
    }

    pub(super) fn match_angle_group(
        self,
        tokens: &[TokenTree],
        annotations: &[TokenAnnotation],
        open_pos: usize,
    ) -> Option<AngleGroupMatch<Self>> {
        if !is_valid_csharp_generic_open(tokens, annotations, open_pos) {
            return None;
        }
        let close_pos = find_matching_generic_close(annotations, open_pos)?;
        let inner = &tokens[open_pos + 1..close_pos];
        if inner.is_empty()
            || is_only_commas(inner)
            || angle_group_has_explicit_newline(tokens, open_pos, close_pos)
            || contains_explicit_soft_break(inner)
        {
            return None;
        }

        let role = if is_csharp_declaration_type_params(tokens, open_pos, self.in_control_header) {
            CSharpGroupRole::TypeParameters
        } else {
            CSharpGroupRole::TypeArguments
        };

        // `CSharpier 1.4.3` keeps single simple generic arguments/parameters
        // (`List<VeryLongType>`, `Task<IReadOnlyList<T>?>`, `List<Outer<T>.Inner>`,
        // `void M<T>`) flat while allowing 2+ items or plain nested generic
        // arguments (`List<Dictionary<K, V>>`, `Task<IReadOnlyList<T>>`) to break.
        let has_multiple_or_nested = inner.iter().any(is_comma)
            || is_single_comma_for_loop(inner)
            || (role == CSharpGroupRole::TypeArguments && is_plain_nested_generic_arg(inner));
        if !has_multiple_or_nested {
            return None;
        }

        Some(AngleGroupMatch {
            close_pos,
            child_policy: Self {
                role,
                layout: self.layout,
                in_control_header: false,
            },
            layout: coupled_no_trailing_comma_layout("<", ">"),
        })
    }

    fn collection_after_assign_owns_leading_whitespace(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
        inner: &[TokenTree],
    ) -> bool {
        if annotation == TokenAnnotation::CallOpen
            || inner.is_empty()
            || is_only_commas(inner)
            || group_has_explicit_newline(group, inner)
            || contains_explicit_soft_break(inner)
            || is_initializer_indexer_key(self.role, tokens, pos)
        {
            return false;
        }
        is_collection_after_assign_or_return(tokens, pos)
    }

    fn match_special(self, tokens: &[TokenTree]) -> Option<SpecialMatch> {
        if self.in_control_header {
            return match_catch_when(tokens)
                .or_else(|| match_constructor_delegation(tokens))
                .or_else(|| match_where_clauses(tokens));
        }
        if matches!(
            self.role,
            CSharpGroupRole::MethodParameters | CSharpGroupRole::LambdaParameters
        ) && self.layout
            && has_parameter_attribute_bracket(tokens)
        {
            return Some(SpecialMatch::AttributedParameters);
        }
        if !self.is_statement_root() || tokens.len() < 3 {
            return None;
        }
        if tokens.first().is_some_and(|t| is_ident(t, "catch"))
            && let Some(when_match) = match_catch_when(tokens)
        {
            return Some(when_match);
        }
        if let Some(ctor) = match_constructor_delegation(tokens) {
            return Some(ctor);
        }
        if let Some(where_clauses) = match_where_clauses(tokens) {
            return Some(where_clauses);
        }
        if let Some(gen_init) = match_generic_initializer_prefix(tokens) {
            return Some(gen_init);
        }
        if let Some(arrow) = match_attached_arrow(tokens) {
            return Some(arrow);
        }
        match_attached_equals(tokens)
    }
}

fn attached_initializer_owns_leading_whitespace(
    tokens: &[TokenTree],
    pos: usize,
    inner: &[TokenTree],
) -> bool {
    if inner.is_empty()
        || contains_semicolon(inner)
        || contains_explicit_soft_break(inner)
        || has_blank_line_or_multiline_inline_meta(inner)
    {
        return false;
    }
    is_attached_initializer_prefix(&tokens[..pos])
}

/// Format special top-level C# statements and control headers:
/// - `= rhs` (4-tier `Flat -> AdaptiveFirstLine -> AllLinesFlat -> Fallback`,
///   or 3-tier `Flat -> AllLinesFlat -> Fallback` for generic `new T<...>()`
///   and auto-property initializers),
/// - `=> rhs` (3-tier `Flat -> AllLinesFlat -> Fallback`, with generic
///   `new Dict<...> { ... }` break cascading),
/// - `return` / `yield return` / `throw` generic `new Dict<...> { ... }`
///   break cascading,
/// - `catch (...) when (...)` (`+1x` continuation before `when`), and
/// - constructor `: base(...)` / `: this(...)` delegation (including `=> rhs`).
///
/// Accumulates all `syn::Error` diagnostics across LHS, RHS, and trailing
/// inline `$comment(...)` arguments without dropping any errors.
pub(super) fn format_special(
    tokens: &[TokenTree],
    context: CSharpContext,
    mut format_fragment: impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> Option<syn::Result<FormattedCode>> {
    let matched = context.match_special(tokens)?;
    Some(match matched {
        SpecialMatch::AttachedEquals {
            eq_pos,
            rhs_end,
            plan,
        } => {
            let mut errors = None;
            let mut out =
                match format_fragment(&tokens[..eq_pos], MacroSpacingPolicy::CSharp(context)) {
                    Ok(out) => out,
                    Err(error) => {
                        combine(&mut errors, error);
                        FormattedCode::new()
                    }
                };
            let rhs_policy = MacroSpacingPolicy::CSharp(CSharpContext {
                role: CSharpGroupRole::Parenthesized,
                layout: false,
                in_control_header: false,
            });
            let rhs_tokens = &tokens[eq_pos + 1..rhs_end];
            let rhs_result = format_rhs_with_generic_initializer_cascade(
                rhs_tokens,
                rhs_policy,
                &mut format_fragment,
            );
            match rhs_result {
                Ok(rhs) => out.push_layout(rhs, plan),
                Err(error) => combine(&mut errors, error),
            }
            push_trailing_inline_comments(tokens, rhs_end, &mut out, &mut errors);
            match errors {
                Some(error) => Err(error),
                None => Ok(out),
            }
        }
        SpecialMatch::AttachedArrow { arrow_pos, rhs_end } => {
            let mut errors = None;
            let mut out =
                match format_fragment(&tokens[..arrow_pos], MacroSpacingPolicy::CSharp(context)) {
                    Ok(out) => out,
                    Err(error) => {
                        combine(&mut errors, error);
                        FormattedCode::new()
                    }
                };
            let rhs_policy = MacroSpacingPolicy::CSharp(CSharpContext {
                role: CSharpGroupRole::Parenthesized,
                layout: false,
                in_control_header: false,
            });
            let rhs_result = format_rhs_with_generic_initializer_cascade(
                &tokens[arrow_pos + 2..rhs_end],
                rhs_policy,
                &mut format_fragment,
            );
            match rhs_result {
                Ok(rhs) => out.push_layout(rhs, LayoutPlan::CSharpAttachedArrowRhs),
                Err(error) => combine(&mut errors, error),
            }
            push_trailing_inline_comments(tokens, rhs_end, &mut out, &mut errors);
            match errors {
                Some(error) => Err(error),
                None => Ok(out),
            }
        }
        SpecialMatch::GenericInitializerPrefix {
            prefix_end,
            rhs_end,
        } => {
            let mut errors = None;
            let prefix_policy = MacroSpacingPolicy::CSharp(CSharpContext {
                role: CSharpGroupRole::Statement,
                layout: false,
                in_control_header: false,
            });
            let mut out = match format_fragment(&tokens[..prefix_end], prefix_policy) {
                Ok(out) => out,
                Err(error) => {
                    combine(&mut errors, error);
                    FormattedCode::new()
                }
            };
            let rhs_policy = MacroSpacingPolicy::CSharp(CSharpContext {
                role: CSharpGroupRole::Parenthesized,
                layout: false,
                in_control_header: false,
            });
            let rhs_result = format_rhs_with_generic_initializer_cascade(
                &tokens[prefix_end..rhs_end],
                rhs_policy,
                &mut format_fragment,
            );
            match rhs_result {
                Ok(rhs) => {
                    out.format_mut().push(' ');
                    out.append(rhs);
                }
                Err(error) => combine(&mut errors, error),
            }
            push_trailing_inline_comments(tokens, rhs_end, &mut out, &mut errors);
            match errors {
                Some(error) => Err(error),
                None => Ok(out),
            }
        }
        SpecialMatch::CatchWhen { when_pos, end_pos } => {
            let mut errors = None;
            let header_policy = MacroSpacingPolicy::CSharp(CSharpContext {
                role: CSharpGroupRole::Statement,
                layout: false,
                in_control_header: false,
            });
            let mut out = match format_fragment(&tokens[..when_pos], header_policy) {
                Ok(out) => out,
                Err(error) => {
                    combine(&mut errors, error);
                    FormattedCode::new()
                }
            };
            match format_fragment(&tokens[when_pos..end_pos], header_policy) {
                Ok(when_clause) => out.push_layout(when_clause, LayoutPlan::CSharpCatchWhen),
                Err(error) => combine(&mut errors, error),
            }
            push_trailing_inline_comments(tokens, end_pos, &mut out, &mut errors);
            match errors {
                Some(error) => Err(error),
                None => Ok(out),
            }
        }
        SpecialMatch::ConstructorDelegation {
            colon_pos,
            arrow_pos,
            end_pos,
        } => {
            let mut errors = None;
            let header_policy = MacroSpacingPolicy::CSharp(CSharpContext {
                role: CSharpGroupRole::Statement,
                layout: false,
                in_control_header: false,
            });
            let mut out = match format_fragment(&tokens[..colon_pos], header_policy) {
                Ok(out) => out,
                Err(error) => {
                    combine(&mut errors, error);
                    FormattedCode::new()
                }
            };
            let delegation_end = arrow_pos.unwrap_or(end_pos);
            match format_fragment(&tokens[colon_pos..delegation_end], header_policy) {
                Ok(delegation) => {
                    out.push_marker(NoArgMarker::Indent);
                    out.format_mut().push('\n');
                    out.append(delegation);
                    out.push_marker(NoArgMarker::Dedent);
                }
                Err(error) => combine(&mut errors, error),
            }
            if let Some(arrow_pos) = arrow_pos {
                let rhs_policy = MacroSpacingPolicy::CSharp(CSharpContext {
                    role: CSharpGroupRole::Parenthesized,
                    layout: false,
                    in_control_header: false,
                });
                let rhs_result = format_rhs_with_generic_initializer_cascade(
                    &tokens[arrow_pos + 2..end_pos],
                    rhs_policy,
                    &mut format_fragment,
                );
                match rhs_result {
                    Ok(rhs) => out.push_layout(rhs, LayoutPlan::CSharpAttachedArrowRhs),
                    Err(error) => combine(&mut errors, error),
                }
            }
            push_trailing_inline_comments(tokens, end_pos, &mut out, &mut errors);
            match errors {
                Some(error) => Err(error),
                None => Ok(out),
            }
        }
        SpecialMatch::WhereClauses {
            where_positions,
            end_pos,
        } => {
            let mut errors = None;
            let header_policy = MacroSpacingPolicy::CSharp(CSharpContext {
                role: CSharpGroupRole::Statement,
                layout: false,
                in_control_header: false,
            });
            let mut out = match format_fragment(&tokens[..where_positions[0]], header_policy) {
                Ok(out) => out,
                Err(error) => {
                    combine(&mut errors, error);
                    FormattedCode::new()
                }
            };
            out.push_marker(NoArgMarker::Indent);
            for (idx, &start) in where_positions.iter().enumerate() {
                let stop = where_positions.get(idx + 1).copied().unwrap_or(end_pos);
                match format_fragment(&tokens[start..stop], header_policy) {
                    Ok(clause) => {
                        out.format_mut().push('\n');
                        out.append(clause);
                    }
                    Err(error) => combine(&mut errors, error),
                }
            }
            out.push_marker(NoArgMarker::Dedent);
            push_trailing_inline_comments(tokens, end_pos, &mut out, &mut errors);
            match errors {
                Some(error) => Err(error),
                None => Ok(out),
            }
        }
        SpecialMatch::AttributedParameters => {
            let mut errors = None;
            let mut out = FormattedCode::new();
            let param_policy = MacroSpacingPolicy::CSharp(CSharpContext {
                role: context.role,
                layout: false,
                in_control_header: false,
            });
            let mut start = 0;
            let mut index = 0;
            while index <= tokens.len() {
                if index == tokens.len() || is_comma(&tokens[index]) {
                    let slice = &tokens[start..index];
                    if !slice.is_empty() {
                        if !out.format().is_empty() {
                            out.format_mut().push(',');
                            out.push_marker(NoArgMarker::SoftBreak);
                        }
                        match format_attributed_parameter(slice, param_policy, &mut format_fragment)
                        {
                            Ok(param) => out.append(param),
                            Err(error) => combine(&mut errors, error),
                        }
                    }
                    start = index + 1;
                }
                index += 1;
            }
            match errors {
                Some(error) => Err(error),
                None => Ok(out),
            }
        }
    })
}

fn has_parameter_attribute_bracket(tokens: &[TokenTree]) -> bool {
    // Keep top-level `$comment`/`$for`/`$if` parameter lists on the normal path.
    for (idx, tok) in tokens.iter().enumerate() {
        if matches!(tok, TokenTree::Punct(p) if p.as_char() == '$')
            && tokens.get(idx + 1).is_some_and(|next| {
                is_ident(next, "comment") || is_ident(next, "for") || is_ident(next, "if")
            })
        {
            return false;
        }
    }
    let mut at_start = true;
    for tok in tokens {
        if is_comma(tok) {
            at_start = true;
            continue;
        }
        if at_start
            && matches!(tok, TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket && !g.stream().is_empty())
        {
            return true;
        }
        at_start = false;
    }
    false
}

fn format_attributed_parameter(
    slice: &[TokenTree],
    param_policy: MacroSpacingPolicy,
    format_fragment: &mut impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> syn::Result<FormattedCode> {
    let mut attr_end = 0;
    while attr_end < slice.len()
        && matches!(
            &slice[attr_end],
            TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket && !g.stream().is_empty()
        )
    {
        attr_end += 1;
    }
    if attr_end == 0 || attr_end == slice.len() {
        return format_fragment(slice, param_policy);
    }
    let attrs_result = format_fragment(&slice[..attr_end], param_policy);
    let tail_result = format_fragment(&slice[attr_end..], param_policy);
    let (attrs_code, tail_code) = match (attrs_result, tail_result) {
        (Ok(a), Ok(t)) => (a, t),
        (Err(mut first), Err(second)) => {
            first.combine(second);
            return Err(first);
        }
        (Err(error), Ok(_)) | (Ok(_), Err(error)) => return Err(error),
    };
    let mut wrapped = FormattedCode::new();
    wrapped.push_layout(attrs_code, LayoutPlan::Inline);
    wrapped.push_layout(tail_code, LayoutPlan::CSharpCatchWhen);
    let mut cascaded = FormattedCode::new();
    cascaded.push_layout(wrapped, LayoutPlan::CSharpCascadeBreakToTail);
    Ok(cascaded)
}

/// Classify a statement-level brace group in `sigil_quote!(CSharp { ... })`.
pub(super) fn classify_csharp_brace(
    prefix_tokens: &[TokenTree],
    group: &Group,
    after_tokens: &[TokenTree],
) -> BraceKind {
    if super::util::ends_with_sigil_directive(prefix_tokens) {
        return BraceKind::Literal;
    }
    if has_statement_marker(group) {
        return BraceKind::ControlFlow;
    }
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();

    // Empty `{ }` blocks collapse onto the header line (`if (c) { }`,
    // `class Empty { }`, `public void Noop() { }`, `new User { }`, `() => { };`).
    if inner.is_empty() {
        return BraceKind::Literal;
    }

    // Object, collection, array, `with`, and anonymous initializers stay
    // literal even when written across multiple lines, unless they contain
    // semicolons or statement markers.
    if !contains_semicolon(&inner) && is_attached_initializer_prefix(prefix_tokens) {
        return BraceKind::Literal;
    }

    // Single-line property patterns (`obj is { Length: > 0 }`).
    if !contains_semicolon(&inner)
        && !group_has_explicit_newline(group, &inner)
        && is_property_pattern_prefix(prefix_tokens)
    {
        return BraceKind::Literal;
    }

    // Single-line auto-properties (`public string Name { get; set; }`,
    // `public string Title { get; init; } = "";`, `public int Count { get; private set; }`)
    // and single-line property accessors (`get { return _count; }`).
    if !group_has_explicit_newline(group, &inner)
        && (is_single_line_auto_property_body(&inner)
            || is_single_line_accessor_block(prefix_tokens))
    {
        return BraceKind::Literal;
    }

    // Explicit C# control-flow headers, blocks, declarations, lambdas, and
    // `switch` expressions.
    if should_be_block_or_multiline(group)
        || group_has_explicit_newline(group, &inner)
        || is_csharp_control_or_decl_header(prefix_tokens, after_tokens)
    {
        return BraceKind::ControlFlow;
    }

    BraceKind::Literal
}

/// Return whether a brace group immediately followed by `;` in
/// `sigil_quote!(CSharp { ... })` must be parsed as a control-flow block
/// (block lambdas `() => { Work(); };` and `switch` expressions `x switch { ... };`)
/// rather than flattened as an inline literal.
pub(super) fn is_csharp_block_before_semicolon(prefix_tokens: &[TokenTree], group: &Group) -> bool {
    if super::util::ends_with_sigil_directive(prefix_tokens) {
        return false;
    }
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    if inner.is_empty() {
        return false;
    }
    if !contains_semicolon(&inner) && is_attached_initializer_prefix(prefix_tokens) {
        return false;
    }
    if !group_has_explicit_newline(group, &inner) && is_single_line_auto_property_body(&inner) {
        return false;
    }
    is_csharp_expression_control_flow(prefix_tokens)
}

/// Return whether `prefix_tokens` opens a C# expression-level control-flow block
/// that preserves a trailing `;` after `}` (block lambdas `Action a = () => { ... };`
/// and `switch` expressions `var r = shape switch { ... };`).
pub(super) fn is_csharp_expression_control_flow(prefix_tokens: &[TokenTree]) -> bool {
    let core = strip_trailing_inline_comments(prefix_tokens);
    ends_with_fat_arrow(core) || core.last().is_some_and(|t| is_ident(t, "switch"))
}

/// Return whether a normalized C# control-flow header introduces a `switch`
/// statement (`switch (x)`), excluding `switch` expressions (`var r = x switch`).
pub(super) fn is_csharp_switch_statement_header(tokens: &[TokenTree]) -> bool {
    tokens.first().is_some_and(|t| is_ident(t, "switch"))
}

/// Return whether an empty `{ }` brace on `prefix_tokens` closes a C#
/// branch header that must split before a same-line `else`/`catch`/`finally`
/// (`if (cond) { } else { }`, `try { } catch { } finally { }`).
pub(super) fn is_csharp_empty_branch_before_chain(
    prefix_tokens: &[TokenTree],
    after_tokens: &[TokenTree],
) -> bool {
    let starts_branch = prefix_tokens.first().is_some_and(|t| {
        is_ident(t, "if")
            || is_ident(t, "else")
            || is_ident(t, "try")
            || is_ident(t, "catch")
            || is_ident(t, "finally")
    });
    starts_branch
        && after_tokens
            .first()
            .is_some_and(|t| is_ident(t, "else") || is_ident(t, "catch") || is_ident(t, "finally"))
}

/// Return whether the brace body of a chained `else`/`catch`/`finally` branch
/// starting at `after_keyword` is empty (`{ }`), so C# stops chaining and emits
/// `}\nelse { }` instead of `}\nelse\n{\n}`.
pub(super) fn next_branch_brace_is_empty(tokens: &[TokenTree], after_keyword: usize) -> bool {
    for token in &tokens[after_keyword..] {
        if let TokenTree::Group(g) = token
            && g.delimiter() == Delimiter::Brace
        {
            return g.stream().is_empty();
        }
    }
    false
}

fn coupled_no_trailing_comma_layout(open: &str, close: &str) -> LayoutPlan {
    LayoutPlan::Delimited(DelimitedLayout {
        edges: LayoutEdgesPlan::Coupled,
        trailing_comma: TrailingCommaPolicy::Never,
        force_break: LayoutForceBreak::Automatic,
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
    })
}

fn trailing_comma_for_items(inner: &[TokenTree]) -> TrailingCommaPolicy {
    let effective = strip_trailing_inline_comments(inner);
    if effective.is_empty() || effective.last().is_some_and(is_comma) {
        TrailingCommaPolicy::Never
    } else {
        TrailingCommaPolicy::IfBroken
    }
}

fn coupled_trailing_comma_layout(
    inner: &[TokenTree],
    flat_prefix: &str,
    flat_suffix: &str,
    broken_prefix: &str,
    broken_suffix: &str,
) -> LayoutPlan {
    LayoutPlan::Delimited(DelimitedLayout {
        edges: LayoutEdgesPlan::Coupled,
        trailing_comma: trailing_comma_for_items(inner),
        force_break: LayoutForceBreak::Automatic,
        delimited_loop: Some(DelimitedLoopLayout {
            edges: LayoutEdgesPlan::Coupled,
            singleton_comma: SingletonCommaPolicy::ForceBroken,
            trailing_comma_cap: LoopTrailingCommaCap::Allowed,
            single_item_trailing: SingleItemTrailingComma::IfBroken,
        }),
        flat_prefix: flat_prefix.to_owned(),
        flat_suffix: flat_suffix.to_owned(),
        broken_prefix: broken_prefix.to_owned(),
        broken_suffix: broken_suffix.to_owned(),
    })
}

impl CSharpGroupRole {
    const fn has_comma_items(self) -> bool {
        matches!(
            self,
            Self::CallArguments
                | Self::MethodParameters
                | Self::LambdaParameters
                | Self::AttributeArguments
                | Self::TypeParameters
                | Self::TypeArguments
                | Self::Indexer
                | Self::CollectionExpression
                | Self::CollectionAfterAssign
                | Self::AttachedInitializer(_)
                | Self::InlineInitializer
                | Self::Tuple
        )
    }

    const fn allows_trailing_comma(self) -> bool {
        matches!(
            self,
            Self::CollectionExpression
                | Self::CollectionAfterAssign
                | Self::AttachedInitializer(_)
                | Self::InlineInitializer
        )
    }
}

fn classify_group_role(
    parent: CSharpContext,
    tokens: &[TokenTree],
    pos: usize,
    group: &Group,
    annotation: TokenAnnotation,
    inner: &[TokenTree],
) -> CSharpGroupRole {
    match group.delimiter() {
        Delimiter::None => CSharpGroupRole::Parenthesized,
        Delimiter::Brace => {
            if !contains_semicolon(inner) {
                if is_attached_initializer_prefix(&tokens[..pos]) {
                    return CSharpGroupRole::AttachedInitializer(
                        attached_initializer_forces_break(&tokens[..pos], inner),
                    );
                }
                if matches!(
                    parent.role,
                    CSharpGroupRole::AttachedInitializer(_) | CSharpGroupRole::InlineInitializer
                ) {
                    return CSharpGroupRole::InlineInitializer;
                }
            }
            CSharpGroupRole::UnstructuredBrace
        }
        Delimiter::Bracket => {
            if inner.is_empty() || is_only_commas(inner) {
                CSharpGroupRole::ArrayRank
            } else if is_initializer_indexer_key(parent.role, tokens, pos)
                || (annotation == TokenAnnotation::CallOpen
                    && !is_collection_after_assign_or_return(tokens, pos))
            {
                CSharpGroupRole::Indexer
            } else if is_attribute_bracket(parent.role, tokens, pos, inner) {
                CSharpGroupRole::Attribute
            } else if is_collection_after_assign_or_return(tokens, pos) {
                CSharpGroupRole::CollectionAfterAssign
            } else {
                CSharpGroupRole::CollectionExpression
            }
        }
        Delimiter::Parenthesis => {
            if is_for_header_before(tokens, pos) {
                CSharpGroupRole::ForHeader
            } else if is_control_header_before(tokens, pos) {
                CSharpGroupRole::ControlHeader
            } else if is_tight_operator_paren_keyword(tokens, pos) {
                CSharpGroupRole::Parenthesized
            } else if parent.role == CSharpGroupRole::Attribute {
                CSharpGroupRole::AttributeArguments
            } else if is_fat_arrow_at(tokens, pos + 1) {
                CSharpGroupRole::LambdaParameters
            } else if is_method_parameter_group(tokens, pos, parent.in_control_header) {
                CSharpGroupRole::MethodParameters
            } else if annotation == TokenAnnotation::CallOpen {
                CSharpGroupRole::CallArguments
            } else if inner.iter().any(is_comma) || is_single_comma_for_loop(inner) {
                CSharpGroupRole::Tuple
            } else {
                CSharpGroupRole::Parenthesized
            }
        }
    }
}

fn is_only_commas(tokens: &[TokenTree]) -> bool {
    !tokens.is_empty() && tokens.iter().all(is_comma)
}

fn is_sole_collection_argument(inner: &[TokenTree]) -> bool {
    let effective = strip_trailing_inline_comments(inner);
    matches!(
        effective,
        [TokenTree::Group(g)]
            if g.delimiter() == Delimiter::Bracket && !g.stream().is_empty()
    )
}

fn is_member_or_verbatim_ident(tokens: &[TokenTree], ident_pos: usize) -> bool {
    if ident_pos == 0 {
        return false;
    }
    matches!(
        &tokens[ident_pos - 1],
        TokenTree::Punct(p) if matches!(p.as_char(), '.' | '@' | '>')
    )
}

fn is_space_before_paren_keyword(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0
        && !is_member_or_verbatim_ident(tokens, pos - 1)
        && matches!(
            &tokens[pos - 1],
            TokenTree::Ident(id)
                if CSHARP_SPACE_BEFORE_PAREN_KEYWORDS.contains(&id.to_string().as_str())
        )
}

fn is_tight_operator_paren_keyword(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0
        && !is_member_or_verbatim_ident(tokens, pos - 1)
        && matches!(
            &tokens[pos - 1],
            TokenTree::Ident(id)
                if matches!(
                    id.to_string().as_str(),
                    "typeof" | "sizeof" | "nameof" | "default"
                )
        )
}

fn is_for_header_before(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0 && !is_member_or_verbatim_ident(tokens, pos - 1) && is_ident(&tokens[pos - 1], "for")
}

fn is_control_header_before(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0
        && !is_member_or_verbatim_ident(tokens, pos - 1)
        && matches!(
            &tokens[pos - 1],
            TokenTree::Ident(id)
                if CSHARP_CONTROL_HEADER_KEYWORDS.contains(&id.to_string().as_str())
        )
}

fn is_initializer_indexer_key(
    parent_role: CSharpGroupRole,
    tokens: &[TokenTree],
    pos: usize,
) -> bool {
    matches!(
        parent_role,
        CSharpGroupRole::AttachedInitializer(_) | CSharpGroupRole::InlineInitializer
    ) && is_single_equals(tokens, pos + 1)
}

fn is_attribute_bracket(
    parent_role: CSharpGroupRole,
    tokens: &[TokenTree],
    pos: usize,
    inner: &[TokenTree],
) -> bool {
    let Some(first) = inner.first() else {
        return false;
    };
    // Parameter attributes inside `MethodParameters` / `LambdaParameters`
    // (`[NotNullWhen(true)] out string? value`, `[A] [B] int x`) appear at the
    // start of a parameter slot (start of list, after `,`, or after another
    // `[Attr]` bracket), never after `=` (default collection initializer).
    if matches!(
        parent_role,
        CSharpGroupRole::MethodParameters | CSharpGroupRole::LambdaParameters
    ) {
        let at_param_start = pos == 0
            || is_comma(&tokens[pos - 1])
            || matches!(
                &tokens[pos - 1],
                TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket
            );
        return at_param_start
            && matches!(first, TokenTree::Ident(_) | TokenTree::Punct(_))
            && !matches!(first, TokenTree::Punct(p) if p.as_char() == '.');
    }

    if parent_role != CSharpGroupRole::Statement {
        return false;
    }
    // Statement-leading `[Attr]` or consecutive `[Attr1] [Attr2]`.
    if !tokens[..pos]
        .iter()
        .all(|t| matches!(t, TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket))
    {
        return false;
    }
    // Reject collection expressions such as `[1, 2, 3]`, `["a", "b"]`,
    // `[Color.Red, Color.Green, Color.Blue]`, or `[Create(1), Create(2)]`
    // authored standalone (e.g. inside `FieldSpec::initializer(...)`).
    let has_following_tokens = pos + 1 < tokens.len();
    match first {
        TokenTree::Ident(_) => {
            if has_following_tokens {
                true
            } else {
                // Standalone attributes either carry a target specifier
                // (`[return: NotNull]`, `[assembly: ...]`) or contain a single
                // top-level attribute (`[Serializable]`, `[JsonProperty("id", X = 1)]`),
                // whereas standalone multi-element `[Color.Red, Color.Green]`
                // and `[Create(1), Create(2)]` are collection expressions.
                let has_target_colon = matches!(
                    inner.get(1),
                    Some(TokenTree::Punct(p)) if p.as_char() == ':'
                );
                has_target_colon || !inner.iter().any(is_comma)
            }
        }
        TokenTree::Punct(p) if p.as_char() == '$' => has_following_tokens,
        _ => false,
    }
}

fn is_collection_after_assign_or_return(tokens: &[TokenTree], pos: usize) -> bool {
    let Some(prev_pos) = pos.checked_sub(1) else {
        return false;
    };
    is_single_equals(tokens, prev_pos) || is_ident(&tokens[prev_pos], "return")
}

fn is_method_parameter_group(tokens: &[TokenTree], pos: usize, in_control_header: bool) -> bool {
    if !in_control_header {
        return false;
    }
    let mut head = pos;
    if head > 0
        && matches!(&tokens[head - 1], TokenTree::Punct(p) if p.as_char() == '>')
        && let Some(open) = skip_balanced_angles_backwards(tokens, head - 1)
    {
        head = open;
    }
    let Some(name_start) = consume_ident_or_name_interp_backwards(tokens, head) else {
        return false;
    };
    if name_start == 0 {
        return false;
    }
    if matches!(&tokens[name_start - 1], TokenTree::Punct(p) if p.as_char() == '.') {
        return false;
    }
    if matches!(
        &tokens[name_start - 1],
        TokenTree::Ident(id)
            if matches!(
                id.to_string().as_str(),
                "new" | "return" | "throw" | "yield" | "await" | "typeof" | "sizeof" | "nameof"
            )
    ) {
        return false;
    }
    true
}

fn is_csharp_declaration_type_params(
    tokens: &[TokenTree],
    open_pos: usize,
    in_control_header: bool,
) -> bool {
    let Some(name_start) = consume_ident_or_name_interp_backwards(tokens, open_pos) else {
        return false;
    };
    if name_start > 0
        && matches!(
            &tokens[name_start - 1],
            TokenTree::Ident(id)
                if matches!(
                    id.to_string().as_str(),
                    "class" | "struct" | "interface" | "record" | "delegate"
                )
        )
    {
        return true;
    }
    in_control_header
        && tokens.get(open_pos).is_some()
        && skip_balanced_angles(tokens, open_pos).is_some_and(|after_close| {
            matches!(
                tokens.get(after_close),
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
            )
        })
}

fn is_attached_initializer_prefix(prefix: &[TokenTree]) -> bool {
    let core = strip_trailing_inline_comments(prefix);
    let Some(last) = core.last() else {
        return false;
    };
    // `u with { ... }`.
    if is_ident(last, "with") {
        return true;
    }
    // `new { ... }`, `new() { ... }`, `new[] { ... }`, `new int[] { ... }`,
    // `new Foo { ... }`, `new List<string> { ... }`, `new Foo(1, 2) { ... }`.
    find_recent_new_keyword(core).is_some()
}

/// Return whether `tokens[..new_pos]` + `tokens[new_pos + 1..]` forms a C#
/// object/collection/array/anonymous creation expression (`new ... { ... }`)
/// rather than a `where T : new()` constraint or `new` member-hiding modifier
/// (`public new void Work() { ... }`, `public new int Value { ... }`).
fn is_valid_new_initializer_target(after_new: &[TokenTree]) -> bool {
    if after_new.is_empty() {
        return true;
    }
    // Target-typed `new(...) { ... }`.
    if matches!(&after_new[0], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis) {
        return after_new.len() == 1;
    }
    // Implicitly typed array `new[] { ... }` / `new[,] { ... }`.
    if matches!(&after_new[0], TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket) {
        return after_new[1..]
            .iter()
            .all(|t| matches!(t, TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket));
    }
    // Parse one type path: `(ident|@ident|$T|$N)(<...>)? ((.|::) ...)*`.
    let mut i = 0;
    loop {
        match after_new.get(i) {
            Some(TokenTree::Ident(id)) => {
                let name = id.to_string();
                if CSHARP_MODIFIER_KEYWORDS.contains(&name.as_str())
                    || matches!(
                        name.as_str(),
                        "void"
                            | "class"
                            | "struct"
                            | "interface"
                            | "enum"
                            | "record"
                            | "delegate"
                            | "event"
                    )
                {
                    return false;
                }
                i += 1;
            }
            Some(TokenTree::Punct(p))
                if p.as_char() == '@'
                    && matches!(after_new.get(i + 1), Some(TokenTree::Ident(_))) =>
            {
                i += 2;
            }
            Some(TokenTree::Punct(p))
                if p.as_char() == '$'
                    && matches!(after_new.get(i + 1), Some(t) if is_ident(t, "T") || is_ident(t, "N"))
                    && matches!(
                        after_new.get(i + 2),
                        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
                    ) =>
            {
                i += 3;
            }
            _ => return false,
        }
        if matches!(after_new.get(i), Some(TokenTree::Punct(p)) if p.as_char() == '<') {
            let Some(after_angle) = skip_balanced_angles(after_new, i) else {
                return false;
            };
            i = after_angle;
        }
        if matches!(after_new.get(i), Some(TokenTree::Punct(p)) if p.as_char() == '.') {
            i += 1;
            continue;
        }
        if is_double_colon_at(after_new, i) {
            i += 2;
            continue;
        }
        break;
    }
    if matches!(after_new.get(i), Some(TokenTree::Punct(p)) if p.as_char() == '?') {
        i += 1;
    }
    while matches!(after_new.get(i), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Bracket)
    {
        i += 1;
    }
    if matches!(after_new.get(i), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis)
    {
        i += 1;
    }
    i == after_new.len()
}

fn find_recent_new_keyword(tokens: &[TokenTree]) -> Option<usize> {
    let mut i = tokens.len();
    while i > 0 {
        i -= 1;
        match &tokens[i] {
            TokenTree::Ident(id) if *id == "new" => {
                // Reject `new` preceded by a declaration modifier or attribute
                // (`public new ...`, `[Attr] new ...`) or inside a declaration /
                // `where T : new()` header.
                let preceded_by_decl_modifier = i > 0
                    && matches!(
                        &tokens[i - 1],
                        TokenTree::Ident(prev)
                            if CSHARP_MODIFIER_KEYWORDS.contains(&prev.to_string().as_str())
                    );
                let preceded_by_decl_or_where = tokens[..i].iter().any(|t| {
                    matches!(
                        t,
                        TokenTree::Ident(prev)
                            if matches!(
                                prev.to_string().as_str(),
                                "where"
                                    | "class"
                                    | "struct"
                                    | "interface"
                                    | "enum"
                                    | "record"
                                    | "namespace"
                            )
                    )
                });
                if !preceded_by_decl_modifier
                    && !preceded_by_decl_or_where
                    && is_valid_new_initializer_target(&tokens[i + 1..])
                {
                    return Some(i);
                }
                return None;
            }
            TokenTree::Ident(id)
                if matches!(
                    id.to_string().as_str(),
                    "if" | "for"
                        | "foreach"
                        | "while"
                        | "switch"
                        | "catch"
                        | "when"
                        | "using"
                        | "lock"
                        | "fixed"
                        | "class"
                        | "struct"
                        | "interface"
                        | "enum"
                        | "record"
                        | "namespace"
                        | "where"
                ) =>
            {
                return None;
            }
            TokenTree::Punct(p) if p.as_char() == '>' => {
                if let Some(open) = skip_balanced_angles_backwards(tokens, i) {
                    i = open;
                }
            }
            TokenTree::Punct(p)
                if matches!(p.as_char(), '=' | ';' | ',') || is_fat_arrow_at(tokens, i) =>
            {
                return None;
            }
            _ => {}
        }
    }
    None
}

fn is_property_pattern_prefix(prefix: &[TokenTree]) -> bool {
    let core = strip_trailing_inline_comments(prefix);
    let Some(last) = core.last() else {
        return false;
    };
    is_ident(last, "is")
        || is_ident(last, "and")
        || is_ident(last, "or")
        || is_ident(last, "not")
        || is_ident(last, "case")
}

fn is_single_line_auto_property_body(inner: &[TokenTree]) -> bool {
    if inner.is_empty() || !contains_semicolon(inner) {
        return false;
    }
    let mut index = 0;
    let mut accessor_count = 0usize;
    while index < inner.len() {
        while index < inner.len()
            && matches!(
                &inner[index],
                TokenTree::Ident(id)
                    if CSHARP_ACCESSOR_MODIFIERS.contains(&id.to_string().as_str())
            )
        {
            index += 1;
        }
        let Some(accessor) = inner.get(index) else {
            return false;
        };
        if !(is_ident(accessor, "get") || is_ident(accessor, "set") || is_ident(accessor, "init")) {
            return false;
        }
        index += 1;
        if !inner.get(index).is_some_and(is_semicolon) {
            return false;
        }
        index += 1;
        accessor_count += 1;
    }
    accessor_count > 0
}

fn is_single_line_accessor_block(prefix: &[TokenTree]) -> bool {
    let core = strip_trailing_inline_comments(prefix);
    let mut idx = 0;
    while idx < core.len()
        && matches!(
            &core[idx],
            TokenTree::Ident(id)
                if CSHARP_ACCESSOR_MODIFIERS.contains(&id.to_string().as_str())
        )
    {
        idx += 1;
    }
    matches!(
        &core[idx..],
        [accessor] if is_ident(accessor, "get") || is_ident(accessor, "set") || is_ident(accessor, "init")
    )
}

fn is_csharp_control_or_decl_header(prefix: &[TokenTree], after_tokens: &[TokenTree]) -> bool {
    let core = strip_trailing_inline_comments(prefix);
    if core.is_empty() {
        return false;
    }
    if ends_with_fat_arrow(core) {
        return true;
    }
    if core.last().is_some_and(|t| is_ident(t, "switch")) {
        return true;
    }
    if matches!(
        core.first(),
        Some(TokenTree::Ident(id))
            if matches!(
                id.to_string().as_str(),
                "if" | "else"
                    | "for"
                    | "foreach"
                    | "while"
                    | "do"
                    | "switch"
                    | "try"
                    | "catch"
                    | "finally"
                    | "using"
                    | "lock"
                    | "fixed"
                    | "checked"
                    | "unchecked"
                    | "unsafe"
                    | "namespace"
                    | "class"
                    | "struct"
                    | "interface"
                    | "enum"
                    | "record"
                    | "case"
                    | "default"
            )
    ) {
        return true;
    }
    if after_tokens.first().is_some_and(|t| {
        is_ident(t, "else")
            || is_ident(t, "catch")
            || is_ident(t, "finally")
            || is_ident(t, "while")
    }) {
        return true;
    }
    // Declaration headers starting with modifiers or `[Attr]`, or member signatures ending with `)`.
    if matches!(
        core.first(),
        Some(TokenTree::Ident(id)) if CSHARP_MODIFIER_KEYWORDS.contains(&id.to_string().as_str())
    ) {
        return true;
    }
    if matches!(core.last(), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis)
        && core.len() > 2
    {
        return true;
    }
    false
}

fn is_unary_caret(
    tokens: &[TokenTree],
    annotations: &[TokenAnnotation],
    pos: usize,
    p: &proc_macro2::Punct,
) -> bool {
    if p.spacing() == Spacing::Joint
        && matches!(
            tokens.get(pos + 1),
            Some(TokenTree::Punct(next)) if next.as_char() == '='
        )
    {
        return false;
    }
    if pos == 0 {
        return true;
    }
    match &tokens[pos - 1] {
        TokenTree::Ident(id) => CSHARP_PREFIX_CARET_KEYWORDS.contains(&id.to_string().as_str()),
        TokenTree::Literal(_) => false,
        TokenTree::Group(g) => {
            !matches!(g.delimiter(), Delimiter::Parenthesis | Delimiter::Bracket)
        }
        TokenTree::Punct(_) => {
            let prev_ends_postfix = (pos >= 2
                && annotations[pos - 2] == TokenAnnotation::PostfixIncDec)
                || matches!(
                    annotations[pos - 1],
                    TokenAnnotation::PostfixQuestion | TokenAnnotation::MacroBang
                );
            !prev_ends_postfix
        }
    }
}

fn is_range_lower_bound(tokens: &[TokenTree], annotations: &[TokenAnnotation], pos: usize) -> bool {
    if pos == 0 {
        return false;
    }
    match &tokens[pos - 1] {
        TokenTree::Ident(id) => !CSHARP_PREFIX_CARET_KEYWORDS.contains(&id.to_string().as_str()),
        TokenTree::Literal(_) => true,
        TokenTree::Group(g) => {
            matches!(g.delimiter(), Delimiter::Parenthesis | Delimiter::Bracket)
        }
        TokenTree::Punct(_) => matches!(
            annotations[pos - 1],
            TokenAnnotation::PostfixQuestion | TokenAnnotation::MacroBang
        ),
    }
}

fn is_where_constraint_colon(tokens: &[TokenTree], pos: usize) -> bool {
    let mut i = pos;
    while i > 0 {
        i -= 1;
        match &tokens[i] {
            TokenTree::Ident(id) if *id == "where" => return true,
            TokenTree::Punct(p) if matches!(p.as_char(), ';' | '{' | '}' | '(' | ')') => {
                return false;
            }
            _ => {}
        }
    }
    false
}

fn is_constructor_delegation_colon(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0
        && matches!(&tokens[pos - 1], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
        && tokens
            .get(pos + 1)
            .is_some_and(|next| is_ident(next, "base") || is_ident(next, "this"))
}

fn is_type_inheritance_colon(tokens: &[TokenTree], pos: usize) -> bool {
    if pos == 0 {
        return false;
    }
    if tokens[..pos]
        .first()
        .is_some_and(|t| is_ident(t, "case") || is_ident(t, "default"))
    {
        return false;
    }
    tokens[..pos].iter().any(|t| {
        matches!(
            t,
            TokenTree::Ident(id)
                if matches!(
                    id.to_string().as_str(),
                    "class" | "struct" | "interface" | "enum" | "record"
                )
        )
    })
}

fn is_valid_csharp_generic_open(
    tokens: &[TokenTree],
    annotations: &[TokenAnnotation],
    open_pos: usize,
) -> bool {
    let Some(close_pos) = find_matching_generic_close(annotations, open_pos) else {
        return false;
    };
    if open_pos == 0 {
        return false;
    }
    let valid_prefix = match &tokens[open_pos - 1] {
        TokenTree::Ident(_) => is_spans_adjacent(&tokens[open_pos - 1], &tokens[open_pos]),
        TokenTree::Group(g) => {
            g.delimiter() == Delimiter::Parenthesis
                && open_pos >= 3
                && matches!(&tokens[open_pos - 3], TokenTree::Punct(p) if p.as_char() == '$')
                && (is_ident(&tokens[open_pos - 2], "T")
                    || (is_ident(&tokens[open_pos - 2], "N")
                        && is_spans_adjacent(&tokens[open_pos - 1], &tokens[open_pos])))
        }
        _ => false,
    };
    if !valid_prefix {
        return false;
    }
    let inner = &tokens[open_pos + 1..close_pos];
    if inner.is_empty() {
        return false;
    }
    is_valid_csharp_generic_inner(inner)
}

fn is_valid_csharp_generic_inner(tokens: &[TokenTree]) -> bool {
    let mut index = 0;
    while index < tokens.len() {
        match &tokens[index] {
            TokenTree::Ident(_) => index += 1,
            TokenTree::Literal(_) => return false,
            TokenTree::Group(g) => match g.delimiter() {
                Delimiter::Bracket => {
                    let inner: Vec<TokenTree> = g.stream().into_iter().collect();
                    if !inner.is_empty() && !is_only_commas(&inner) {
                        return false;
                    }
                    index += 1;
                }
                Delimiter::Parenthesis => {
                    let inner: Vec<TokenTree> = g.stream().into_iter().collect();
                    if inner.is_empty() || !is_valid_csharp_generic_inner(&inner) {
                        return false;
                    }
                    index += 1;
                }
                Delimiter::Brace | Delimiter::None => return false,
            },
            TokenTree::Punct(p) => {
                let ch = p.as_char();
                if ch == '$' {
                    index += 1;
                    if index >= tokens.len() {
                        return false;
                    }
                    if is_ident(&tokens[index], "W") {
                        index += 1;
                        continue;
                    }
                    if let TokenTree::Ident(id) = &tokens[index] {
                        let name = id.to_string();
                        index += 1;
                        if matches!(name.as_str(), "for" | "if") {
                            if index + 1 < tokens.len()
                                && matches!(&tokens[index], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
                                && matches!(&tokens[index + 1], TokenTree::Group(g) if g.delimiter() == Delimiter::Brace)
                            {
                                index += 2;
                                continue;
                            }
                            return false;
                        }
                        if matches!(
                            name.as_str(),
                            "T" | "N" | "L" | "C" | "T_join" | "join" | "comment"
                        ) && matches!(
                            tokens.get(index),
                            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
                        ) {
                            index += 1;
                            continue;
                        }
                    }
                    return false;
                }
                if ch == ':' {
                    if is_double_colon_at(tokens, index) {
                        index += 2;
                        continue;
                    }
                    return false;
                }
                if matches!(ch, ',' | '.' | '?' | '*' | '<' | '>' | '@') {
                    index += 1;
                } else {
                    return false;
                }
            }
        }
    }
    true
}

/// Return whether a single generic type argument is a plain nested generic
/// application (`IReadOnlyList<T>`, `global::System.Collections.Generic.List<T>`,
/// `$T(list)<T>`) with no trailing `?` nullable or `.Inner` member suffix,
/// matching `CSharpier 1.4.3` (where `Task<IReadOnlyList<T>>` can break outer
/// `<...>` while `Task<IReadOnlyList<T>?>` and `List<Outer<T>.Inner>` cannot).
fn is_plain_nested_generic_arg(inner: &[TokenTree]) -> bool {
    let effective = strip_trailing_inline_comments(inner);
    let Some(last) = effective.last() else {
        return false;
    };
    if !matches!(last, TokenTree::Punct(p) if p.as_char() == '>') {
        return false;
    }
    let Some(open_pos) = skip_balanced_angles_backwards(effective, effective.len() - 1) else {
        return false;
    };
    open_pos > 0
}

fn match_catch_when(tokens: &[TokenTree]) -> Option<SpecialMatch> {
    let trimmed = strip_trailing_inline_comments(tokens);
    let when_pos = trimmed.iter().position(|t| is_ident(t, "when"))?;
    if when_pos == 0 {
        return None;
    }
    if !matches!(
        trimmed.get(when_pos + 1),
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
    ) {
        return None;
    }
    Some(SpecialMatch::CatchWhen {
        when_pos,
        end_pos: trimmed.len(),
    })
}

/// Match a C# constructor delegation (`public Ctor(...) : base(...)` or
/// `: this(...)`, optionally followed by an empty `{ }` or `=> rhs`) so
/// `: base(...)` / `: this(...)` always sits on its own `+1x`-indented line,
/// matching `CSharpier 1.4.3`.
fn match_constructor_delegation(tokens: &[TokenTree]) -> Option<SpecialMatch> {
    let effective = strip_trailing_inline_comments(tokens);
    let end_pos = effective.len();
    if end_pos < 4 {
        return None;
    }
    let mut index = 1;
    while index + 2 < end_pos {
        if matches!(&effective[index], TokenTree::Punct(p) if p.as_char() == ':')
            && !is_double_colon_at(effective, index)
            && is_constructor_delegation_colon(effective, index)
            && matches!(
                &effective[index + 2],
                TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis
            )
            && !effective[..index].iter().any(|token| {
                matches!(
                    token,
                    TokenTree::Punct(p) if matches!(p.as_char(), '=' | '?')
                ) || matches!(
                    token,
                    TokenTree::Ident(id)
                        if matches!(id.to_string().as_str(), "return" | "throw" | "yield")
                )
            })
        {
            if index + 3 == end_pos
                || (index + 4 == end_pos
                    && matches!(
                        &effective[index + 3],
                        TokenTree::Group(g)
                            if g.delimiter() == Delimiter::Brace && g.stream().is_empty()
                    ))
            {
                return Some(SpecialMatch::ConstructorDelegation {
                    colon_pos: index,
                    arrow_pos: None,
                    end_pos,
                });
            }
            if index + 5 < end_pos && is_fat_arrow_at(effective, index + 3) {
                let rhs = &effective[index + 5..];
                let arrow_line = effective[index + 4].span().end().line;
                if !contains_explicit_soft_break(rhs)
                    && rhs
                        .first()
                        .is_some_and(|t| t.span().start().line == arrow_line)
                    && rhs
                        .last()
                        .is_some_and(|t| t.span().end().line == arrow_line)
                {
                    return Some(SpecialMatch::ConstructorDelegation {
                        colon_pos: index,
                        arrow_pos: Some(index + 3),
                        end_pos,
                    });
                }
            }
        }
        index += 1;
    }
    None
}

/// Match one or more generic `where T : ...` clauses on a quoted C# type or
/// method header (`public class Factory<T> where T : new()`), placing each
/// `where` clause on its own `+1x`-indented line to match `CSharpier 1.4.3`.
///
/// Requires `where <Ident> :` (single `:`) so LINQ `from x in xs where x > 0`
/// queries are never affected.
fn match_where_clauses(tokens: &[TokenTree]) -> Option<SpecialMatch> {
    let effective = strip_trailing_inline_comments(tokens);
    let end_pos = effective.len();
    if end_pos < 5 {
        return None;
    }
    let mut where_positions = Vec::new();
    for index in 1..end_pos.saturating_sub(2) {
        if is_ident(&effective[index], "where")
            && matches!(&effective[index + 1], TokenTree::Ident(_))
            && matches!(&effective[index + 2], TokenTree::Punct(p) if p.as_char() == ':')
            && !is_double_colon_at(effective, index + 2)
        {
            where_positions.push(index);
        }
    }
    let first = *where_positions.first()?;
    if effective[..first].iter().any(|token| {
        matches!(token, TokenTree::Punct(p) if p.as_char() == '=')
            || matches!(
                token,
                TokenTree::Ident(id)
                    if matches!(id.to_string().as_str(), "return" | "throw" | "yield" | "from")
            )
    }) {
        return None;
    }
    Some(SpecialMatch::WhereClauses {
        where_positions,
        end_pos,
    })
}

/// Match `return new Type<...> { ... }`, `yield return new Type<...> { ... }`,
/// or `throw new Type<...> { ... }` so breaking `<...>` cascades into breaking
/// `{ ... }`, matching `CSharpier 1.4.3`.
fn match_generic_initializer_prefix(tokens: &[TokenTree]) -> Option<SpecialMatch> {
    let effective = strip_trailing_inline_comments(tokens);
    let prefix_end = if effective.len() >= 5
        && is_ident(&effective[0], "yield")
        && is_ident(&effective[1], "return")
        && is_ident(&effective[2], "new")
    {
        2
    } else if effective.len() >= 4
        && (is_ident(&effective[0], "return") || is_ident(&effective[0], "throw"))
        && is_ident(&effective[1], "new")
    {
        1
    } else {
        return None;
    };
    let rhs = &effective[prefix_end..];
    let (TokenTree::Group(brace), head) = rhs.split_last()? else {
        return None;
    };
    if brace.delimiter() != Delimiter::Brace
        || brace.stream().is_empty()
        || !head
            .iter()
            .any(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == '<'))
        || !is_attached_initializer_prefix(head)
        || contains_explicit_soft_break(head)
    {
        return None;
    }
    let inner: Vec<TokenTree> = brace.stream().into_iter().collect();
    if contains_semicolon(&inner)
        || contains_explicit_soft_break(&inner)
        || has_blank_line_or_multiline_inline_meta(&inner)
    {
        return None;
    }
    Some(SpecialMatch::GenericInitializerPrefix {
        prefix_end,
        rhs_end: effective.len(),
    })
}

fn match_attached_arrow(tokens: &[TokenTree]) -> Option<SpecialMatch> {
    let first = tokens.first()?;
    if matches!(first, TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket) {
        return None;
    }
    if let TokenTree::Ident(id) = first
        && CSHARP_NON_ASSIGN_START_KEYWORDS.contains(&id.to_string().as_str())
    {
        return None;
    }
    let arrow_pos = find_top_level_fat_arrow(tokens)?;
    if arrow_pos == 0 {
        return None;
    }
    let raw_rhs = &tokens[arrow_pos + 2..];
    let rhs = strip_trailing_inline_comments(raw_rhs);
    if rhs.is_empty() || contains_explicit_soft_break(rhs) {
        return None;
    }
    let arrow_line = tokens[arrow_pos + 1].span().end().line;
    let first_line = rhs.first()?.span().start().line;
    let last_line = rhs.last()?.span().end().line;
    if first_line != arrow_line || last_line != first_line {
        return None;
    }
    // Leave bare `{ ... }` block lambdas and bare `$C`/`$L` splices untouched;
    // bare `[...]` collections DO attach after `=>` (`+1x` indent in CSharpier).
    if matches!(
        rhs,
        [TokenTree::Group(g)] if g.delimiter() == Delimiter::Brace
    ) {
        return None;
    }
    if starts_with_code_or_literal_splice(rhs) {
        return None;
    }
    Some(SpecialMatch::AttachedArrow {
        arrow_pos,
        rhs_end: arrow_pos + 2 + rhs.len(),
    })
}

fn match_attached_equals(tokens: &[TokenTree]) -> Option<SpecialMatch> {
    let first = tokens.first()?;
    if matches!(first, TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket) {
        return None;
    }
    if let TokenTree::Ident(id) = first
        && CSHARP_NON_ASSIGN_START_KEYWORDS.contains(&id.to_string().as_str())
    {
        return None;
    }

    let eq_pos = find_top_level_equals(tokens)?;
    if eq_pos == 0 {
        return None;
    }
    // Allow single-line auto-property `{ get; init; } = rhs;` headers on the
    // LHS (using 3-tier `BreakAfterEqualsFirst`), while rejecting other braces.
    let mut has_auto_property_brace = false;
    for token in &tokens[..eq_pos] {
        if let TokenTree::Group(g) = token
            && g.delimiter() == Delimiter::Brace
        {
            let inner: Vec<TokenTree> = g.stream().into_iter().collect();
            if !group_has_explicit_newline(g, &inner) && is_single_line_auto_property_body(&inner) {
                has_auto_property_brace = true;
            } else {
                return None;
            }
        }
    }

    let raw_rhs = &tokens[eq_pos + 1..];
    let rhs = strip_trailing_inline_comments(raw_rhs);
    if rhs.is_empty() || contains_explicit_soft_break(rhs) {
        return None;
    }

    let eq_line = tokens[eq_pos].span().end().line;
    let first_line = rhs.first()?.span().start().line;
    if first_line != eq_line {
        return None;
    }
    // Allow multiline trailing `{ ... }` initializers (`new User {\n ... \n}`)
    // whose opening `{` begins on the `=` line while rejecting other multiline RHS.
    let trailing_init_brace = matches!(
        rhs.last(),
        Some(TokenTree::Group(g))
            if g.delimiter() == Delimiter::Brace
                && is_attached_initializer_prefix(&rhs[..rhs.len() - 1])
    );
    let check_end = if trailing_init_brace {
        if rhs.last()?.span().start().line != eq_line {
            return None;
        }
        rhs.len() - 1
    } else {
        rhs.len()
    };
    if rhs[..check_end]
        .last()
        .is_some_and(|t| t.span().end().line != eq_line)
    {
        return None;
    }

    // Bare `[...]` collection expressions break onto `\n[` at statement indent
    // via `CollectionAfterAssign` instead of indenting under `=`.
    if matches!(
        rhs,
        [TokenTree::Group(g)] if g.delimiter() == Delimiter::Bracket
    ) {
        return None;
    }
    // Leave bare `$C(...)`/`$L(...)` splices and `switch` expressions untouched.
    if starts_with_code_or_literal_splice(rhs) || rhs.iter().any(|t| is_ident(t, "switch")) {
        return None;
    }

    let plan = if has_auto_property_brace || is_empty_arg_generic_new(rhs) {
        LayoutPlan::CSharpAttachedEqualsNoInline
    } else {
        LayoutPlan::CSharpAttachedEqualsRhs
    };
    Some(SpecialMatch::AttachedEquals {
        eq_pos,
        rhs_end: eq_pos + 1 + rhs.len(),
        plan,
    })
}

/// Return whether `rhs` is a generic `new Type<A, B>()` with empty `()`
/// arguments and no `{ ... }` initializer, which `CSharpier 1.4.3` breaks after
/// `=` before breaking `<...>`.
fn is_empty_arg_generic_new(rhs: &[TokenTree]) -> bool {
    if !rhs.first().is_some_and(|t| is_ident(t, "new")) {
        return false;
    }
    let Some(TokenTree::Group(last_paren)) = rhs.last() else {
        return false;
    };
    if last_paren.delimiter() != Delimiter::Parenthesis || !last_paren.stream().is_empty() {
        return false;
    }
    rhs[1..rhs.len() - 1]
        .last()
        .is_some_and(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == '>'))
}

fn starts_with_code_or_literal_splice(tokens: &[TokenTree]) -> bool {
    matches!(tokens.first(), Some(TokenTree::Punct(p)) if p.as_char() == '$')
        && tokens
            .get(1)
            .is_some_and(|t| is_ident(t, "C") || is_ident(t, "L"))
}

fn find_top_level_equals(tokens: &[TokenTree]) -> Option<usize> {
    let mut i = 0;
    while i < tokens.len() {
        if is_single_equals(tokens, i) {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn find_top_level_fat_arrow(tokens: &[TokenTree]) -> Option<usize> {
    let mut i = 0;
    while i + 1 < tokens.len() {
        if is_fat_arrow_at(tokens, i) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Format an `= rhs` fragment, coupling `new Type<...> { ... }` so breaking
/// `<...>` cascades into breaking the trailing `{ ... }` initializer.
fn format_rhs_with_generic_initializer_cascade(
    rhs_tokens: &[TokenTree],
    rhs_policy: MacroSpacingPolicy,
    format_fragment: &mut impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> syn::Result<FormattedCode> {
    let Some((TokenTree::Group(brace), head)) = rhs_tokens.split_last() else {
        return format_fragment(rhs_tokens, rhs_policy);
    };
    if brace.delimiter() != Delimiter::Brace
        || brace.stream().is_empty()
        || !head.first().is_some_and(|t| is_ident(t, "new"))
        || !head
            .iter()
            .any(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == '<'))
    {
        return format_fragment(rhs_tokens, rhs_policy);
    }
    let inner: Vec<TokenTree> = brace.stream().into_iter().collect();
    if contains_semicolon(&inner)
        || contains_explicit_soft_break(&inner)
        || has_blank_line_or_multiline_inline_meta(&inner)
    {
        return format_fragment(rhs_tokens, rhs_policy);
    }

    let head_result = format_fragment(head, rhs_policy);
    let force_break = attached_initializer_forces_break(head, &inner);
    let init_policy = MacroSpacingPolicy::CSharp(CSharpContext {
        role: CSharpGroupRole::AttachedInitializer(force_break),
        layout: true,
        in_control_header: false,
    });
    let init_result = format_fragment(&inner, init_policy);
    let (head_code, init_code) = match (head_result, init_result) {
        (Ok(head_code), Ok(init_code)) => (head_code, init_code),
        (Err(mut first), Err(second)) => {
            first.combine(second);
            return Err(first);
        }
        (Err(error), Ok(_)) | (Ok(_), Err(error)) => return Err(error),
    };
    let trailing_comma = trailing_comma_for_items(&inner);
    let mut wrapped = FormattedCode::new();
    wrapped.push_layout(head_code, LayoutPlan::Inline);
    wrapped.push_layout(
        init_code,
        LayoutPlan::CSharpAttachedInitializer {
            trailing_comma,
            force_break,
        },
    );
    let mut cascaded = FormattedCode::new();
    cascaded.push_layout(wrapped, LayoutPlan::CSharpCascadeBreakToTail);
    Ok(cascaded)
}

/// `CSharpier 1.4.3` forces object, anonymous, and complex-element dictionary
/// initializers (`new Foo { ... }`, `new { ... }`, `new Dict<K, V> { ... }`)
/// onto multiple lines whenever they have 3 or more assignment / nested-brace
/// entries, while leaving `u with { ... }` and plain value initializers
/// (`new int[] { 1, 2, 3 }`, `new List<int> { 1, 2, 3 }`) width-adaptive.
fn attached_initializer_forces_break(
    prefix: &[TokenTree],
    inner: &[TokenTree],
) -> CSharpInitializerBreakPolicy {
    let trimmed_prefix = strip_trailing_inline_comments(prefix);
    if trimmed_prefix.last().is_some_and(|t| is_ident(t, "with")) {
        return CSharpInitializerBreakPolicy::Automatic;
    }
    let effective = strip_trailing_inline_comments(inner);
    if is_single_comma_for_loop(effective)
        && let Some(TokenTree::Group(loop_body)) = effective.get(3)
    {
        let body_tokens: Vec<TokenTree> = loop_body.stream().into_iter().collect();
        let emits_complex_entry = trimmed_prefix.last().is_some_and(|t| is_ident(t, "new"))
            || body_tokens.iter().enumerate().any(|(idx, tok)| {
                is_single_equals(&body_tokens, idx)
                    || matches!(tok, TokenTree::Group(g) if g.delimiter() == Delimiter::Brace)
            });
        return if emits_complex_entry {
            CSharpInitializerBreakPolicy::ForceIfAtLeastThree
        } else {
            CSharpInitializerBreakPolicy::Automatic
        };
    }

    let mut item_count = 0usize;
    let mut has_assignment_or_nested_brace = false;
    let mut item_start = 0usize;
    for (idx, tok) in effective.iter().enumerate() {
        if is_comma(tok) {
            if idx > item_start {
                item_count += 1;
            }
            item_start = idx + 1;
        } else if is_single_equals(effective, idx)
            || matches!(tok, TokenTree::Group(g) if g.delimiter() == Delimiter::Brace)
        {
            has_assignment_or_nested_brace = true;
        }
    }
    if item_start < effective.len() {
        item_count += 1;
    }
    if has_assignment_or_nested_brace && item_count >= 3 {
        CSharpInitializerBreakPolicy::Forced
    } else {
        CSharpInitializerBreakPolicy::Automatic
    }
}
