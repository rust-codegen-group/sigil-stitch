//! Dart-owned delimiter, angle-generic, collection-literal, operator, spread,
//! generator, colon, cascade, brace, and attached `=`/`=>` classification for
//! `sigil_quote!(Dart { ... })`.
//!
//! Operates strictly on proc-macro token trees so Dart's `dart format` (Dart
//! SDK `3.14.5`, `dart_style 3.1.14` tall style) layout policies (`IfBroken`
//! trailing commas on `(...)`, `[...]`, `{...}`, named `({ ... })`, optional
//! positional `([ ... ])`, mixed positional + named/optional parameter lists,
//! and multi-element/named records; zero trailing commas on `<...>` type
//! parameters and type arguments; single-element `(x,)` tuple comma retention;
//! tight `<K, V>{...}` and `operator ==(...)` spacing; `...`/`...?` spread;
//! `async*`/`sync*`/`yield*`; constructor `: ` vs map/named/record/for-pattern
//! `: `; `+1x` single/multi cascades; `+2x` attached `=`/`=>` RHS wrapping;
//! empty `{}` collapse; and `switch` statement vs `switch` expression
//! separation) stay target-owned without leaking Dart rules into the shared
//! renderer or generic macro walker.

use proc_macro2::{Delimiter, Group, Spacing, TokenTree};

use super::annotate::TokenAnnotation;
use super::brace_classifier::{BraceKind, has_statement_marker, should_be_block_or_multiline};
use super::recovery::combine;
use super::spacing::{ColonSpacing, MacroSpacingPolicy};
use super::util::{
    AngleGroupMatch, angle_group_has_explicit_newline, consume_ident_or_name_interp_backwards,
    contains_explicit_soft_break, contains_semicolon, find_matching_generic_close,
    find_matching_generic_open, group_has_explicit_newline, is_comma, is_ellipsis_start,
    is_fat_arrow_at, is_ident, is_single_comma_for_loop, is_single_equals, is_spans_adjacent,
    push_trailing_inline_comments, skip_balanced_angles, skip_balanced_angles_backwards,
    strip_trailing_inline_comments,
};
use crate::ir::{
    DelimitedLayout, DelimitedLoopLayout, FormattedCode, LayoutEdgesPlan, LayoutForceBreak,
    LayoutPlan, LoopTrailingCommaCap, QuoteArg, SingleItemTrailingComma, SingletonCommaPolicy,
    TrailingCommaPolicy,
};

/// Active Dart syntactic context threaded through `MacroSpacingPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DartContext {
    role: DartGroupRole,
    layout: bool,
    in_control_header: bool,
    special: StatementSpecialMode,
}

/// Which Dart statement-level special rewrites are active in the current fragment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StatementSpecialMode {
    /// Top-level statement: rewrite attached `=>`/`=` RHS or standalone cascades.
    Full,
    /// Plain fragment or nested group: no statement-level rewrites.
    None,
}

/// Syntactic role of a Dart delimited token region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DartGroupRole {
    Statement,
    CallArguments,
    FunctionParameters,
    NamedParameters,
    OptionalParameters,
    AnnotationArguments,
    TypeParameters,
    TypeArguments,
    ListLiteral,
    MapOrSetLiteral,
    Record,
    Subscript,
    ControlHeader,
    ForHeader,
    Parenthesized,
    UnstructuredBrace,
}

const DART_CONTROL_HEADER_KEYWORDS: &[&str] = &["if", "while", "switch", "catch", "assert"];

const DART_DECLARATION_MODIFIERS: &[&str] = &[
    "abstract",
    "base",
    "const",
    "covariant",
    "external",
    "factory",
    "final",
    "interface",
    "late",
    "mixin",
    "required",
    "sealed",
    "static",
    "var",
];

const DART_GENERATOR_KEYWORDS: &[&str] = &["async", "sync", "yield"];

const DART_COLLECTION_TYPE_ARG_PREFIX_KEYWORDS: &[&str] = &[
    "const", "return", "yield", "throw", "await", "in", "is", "as", "new", "else", "case", "final",
    "var",
];

struct CascadeMatch {
    /// Start index of each top-level `..` or `?..` cascade section.
    section_starts: Vec<usize>,
    content_end: usize,
}

struct AttachedRhsMatch {
    lhs_end: usize,
    rhs_start: usize,
    rhs_end: usize,
    plan: LayoutPlan,
}

impl DartContext {
    pub(super) const fn statement() -> Self {
        Self {
            role: DartGroupRole::Statement,
            layout: false,
            in_control_header: false,
            special: StatementSpecialMode::Full,
        }
    }

    pub(super) const fn control_header() -> Self {
        Self {
            role: DartGroupRole::Statement,
            layout: false,
            in_control_header: true,
            special: StatementSpecialMode::None,
        }
    }

    const fn statement_plain() -> Self {
        Self {
            role: DartGroupRole::Statement,
            layout: false,
            in_control_header: false,
            special: StatementSpecialMode::None,
        }
    }

    const fn expression() -> Self {
        Self {
            role: DartGroupRole::Parenthesized,
            layout: false,
            in_control_header: false,
            special: StatementSpecialMode::None,
        }
    }

    pub(super) const fn with_layout(mut self) -> Self {
        self.layout = true;
        self
    }

    pub(super) const fn in_layout(self) -> bool {
        self.layout
    }

    const fn allows_statement_special(self) -> bool {
        !self.layout
            && !self.in_control_header
            && !matches!(self.special, StatementSpecialMode::None)
    }

    pub(super) const fn break_after_comma(self) -> bool {
        self.layout && self.role.has_comma_items()
    }

    pub(super) const fn loop_trailing_comma_cap(self) -> LoopTrailingCommaCap {
        if matches!(
            self.role,
            DartGroupRole::TypeParameters | DartGroupRole::TypeArguments
        ) {
            LoopTrailingCommaCap::Forbidden
        } else {
            LoopTrailingCommaCap::Allowed
        }
    }

    pub(super) fn annotate_group(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
    ) -> TokenAnnotation {
        if pos == 0 || !is_spans_adjacent(&tokens[pos - 1], &tokens[pos]) {
            return annotation;
        }
        // Generic collection literals: `<String, Object>{...}`, `const <String>{}`,
        // `[if (cond) <String>{...}]`. Attach `{` directly to the closing `>` of
        // collection type arguments without gluing `class Box<T>{}`.
        if group.delimiter() == Delimiter::Brace
            && matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == '>')
            && skip_balanced_angles_backwards(tokens, pos - 1)
                .is_some_and(|open| is_dart_collection_type_args_open_prefix(tokens, open))
        {
            return TokenAnnotation::CallOpen;
        }
        // Operator declarations: `operator ==(...)`, `operator []=(...)`,
        // `operator +(...)`, `operator ~/(...)`, `operator -()`.
        if group.delimiter() == Delimiter::Parenthesis
            && is_after_dart_operator_keyword(tokens, pos)
        {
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
        let role = classify_group_role(tokens, pos, group, annotation, inner);
        Self {
            role,
            layout: self.layout,
            in_control_header: false,
            special: StatementSpecialMode::None,
        }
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
                if !is_valid_dart_generic_open(tokens, annotations, pos) =>
            {
                return TokenAnnotation::Normal;
            }
            TokenAnnotation::GenericClose
                if !find_matching_generic_open(annotations, pos)
                    .is_some_and(|open| is_valid_dart_generic_open(tokens, annotations, open)) =>
            {
                return TokenAnnotation::Normal;
            }
            _ => {}
        }

        let Some(TokenTree::Punct(p)) = tokens.get(pos) else {
            return annotation;
        };
        let ch = p.as_char();

        // Dart has no Lua-style `obj:method()` syntax; downgrade compact `:` so
        // `{'a':1}` and `foo(x:1)` normalize to `: `.
        if ch == ':' && annotation == TokenAnnotation::MethodCallColon {
            return TokenAnnotation::Normal;
        }

        // Spread operator `...b` and null-aware spread `...?c`:
        // - First `.` of `...` permits leading space (`if (cond) ...d`, `[a, ...b]`).
        // - `?` immediately after `...` stays glued to both `...` and its operand
        //   without opening a ternary.
        if ch == '.' && is_ellipsis_start(tokens, pos) {
            return TokenAnnotation::DotArg;
        }
        if ch == '?'
            && pos >= 3
            && is_ellipsis_start(tokens, pos - 3)
            && matches!(
                &tokens[pos - 1],
                TokenTree::Punct(prev_dot) if prev_dot.spacing() == Spacing::Joint
            )
        {
            return TokenAnnotation::PrefixOp;
        }

        // Generator modifiers `async*`, `sync*`, `yield*`: tight before `*`,
        // spaced after `*`.
        if ch == '*'
            && pos > 0
            && is_spans_adjacent(&tokens[pos - 1], &tokens[pos])
            && matches!(
                &tokens[pos - 1],
                TokenTree::Ident(id)
                    if DART_GENERATOR_KEYWORDS.contains(&id.to_string().as_str())
            )
        {
            return TokenAnnotation::PostfixStar;
        }

        // Operator index-assignment declaration `operator []=(...)`: keep `=`
        // glued to `[]`.
        if is_operator_index_assign_eq(tokens, pos) {
            return TokenAnnotation::AssignAdjacent;
        }

        annotation
    }

    pub(super) fn spaces_before_generic_open(self, tokens: &[TokenTree], open_pos: usize) -> bool {
        is_dart_collection_type_args_open(tokens, open_pos)
    }

    /// Return `Some(ColonSpacing::SpaceBefore)` for Dart constructor
    /// initializer / redirection colons (`Foo(int a) : super(a);`,
    /// `const Foo._() : super._();`, `Foo(int a) : _a = a { ... }`) while
    /// leaving map entries, named arguments, records, `case` labels, `for`
    /// record patterns, and ternaries under the default Dart colon rules.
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
            DartGroupRole::Statement | DartGroupRole::UnstructuredBrace
        ) && is_constructor_initializer_colon(tokens, annotations, pos)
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
            || !self.role.has_comma_items()
            || contains_explicit_soft_break(inner)
        {
            return None;
        }

        let has_newline = group_has_explicit_newline(group, inner);
        if has_newline && self.role != DartGroupRole::MapOrSetLiteral {
            return None;
        }

        // Preserve single-element tuple `(only,)` inline when it fits instead
        // of forcing a break on its required trailing comma.
        let effective = strip_trailing_inline_comments(inner);
        let explicit_comma = effective.last().is_some_and(is_comma);

        // `dart format` hugs a single trailing untyped collection argument
        // (`client.post(url, { ... })`, `foo(a, [ ... ])`, `foo(a, const { ... })`)
        // onto the call header line before breaking the call arguments.
        if self.role == DartGroupRole::CallArguments
            && !has_newline
            && !explicit_comma
            && effective.len() == inner.len()
            && is_dart_huggable_call_args(inner)
        {
            return Some(LayoutPlan::HuggingChoice {
                open: open.to_owned(),
                close: close.to_owned(),
            });
        }

        let trailing_comma = if effective.is_empty() || explicit_comma {
            TrailingCommaPolicy::Never
        } else {
            TrailingCommaPolicy::IfBroken
        };
        let singleton_comma = if self.role == DartGroupRole::Record {
            SingletonCommaPolicy::KeepInline
        } else {
            SingletonCommaPolicy::ForceBroken
        };
        let force_break = if has_newline
            || (matches!(
                self.role,
                DartGroupRole::ListLiteral | DartGroupRole::MapOrSetLiteral
            ) && contains_non_empty_nested_collection(inner))
        {
            LayoutForceBreak::Forced
        } else {
            LayoutForceBreak::Automatic
        };

        Some(LayoutPlan::Delimited(DelimitedLayout {
            edges: LayoutEdgesPlan::Coupled,
            trailing_comma,
            force_break,
            delimited_loop: Some(DelimitedLoopLayout {
                edges: LayoutEdgesPlan::Coupled,
                singleton_comma,
                trailing_comma_cap: LoopTrailingCommaCap::Allowed,
                single_item_trailing: SingleItemTrailingComma::IfBroken,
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
        if !is_valid_dart_generic_open(tokens, annotations, open_pos) {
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

        let role = if is_dart_declaration_type_params(tokens, open_pos) {
            DartGroupRole::TypeParameters
        } else {
            DartGroupRole::TypeArguments
        };

        Some(AngleGroupMatch {
            close_pos,
            child_policy: Self {
                role,
                layout: self.layout,
                in_control_header: false,
                special: StatementSpecialMode::None,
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

/// Format Dart statement-level attached `=> rhs`, attached `= rhs`, or
/// cascades (`..` / `?..`), preserving trailing inline `$comment(...)`
/// suffixes and accumulating independent `syn::Error`s.
pub(super) fn format_special(
    tokens: &[TokenTree],
    context: DartContext,
    mut format_fragment: impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> Option<syn::Result<FormattedCode>> {
    if !context.allows_statement_special() || tokens.len() < 3 {
        return None;
    }

    if let Some(matched) = match_attached_arrow(tokens) {
        return Some(format_attached_rhs_statement(
            tokens,
            matched,
            &mut format_fragment,
        ));
    }

    if let Some(matched) = match_attached_equals(tokens) {
        return Some(format_attached_rhs_statement(
            tokens,
            matched,
            &mut format_fragment,
        ));
    }

    if let Some(matched) = match_cascade_statement(tokens) {
        return Some(format_cascade_statement(
            tokens,
            context,
            matched,
            &mut format_fragment,
        ));
    }

    None
}

/// Format Dart named (`({ ... })`), optional positional (`([ ... ])`), or
/// mixed positional + named/optional parameter lists inside a `(...)`
/// `FunctionParameters` group.
pub(super) fn format_special_group(
    context: DartContext,
    group: &Group,
    inner: &[TokenTree],
    mut format_fragment: impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> Option<syn::Result<QuoteArg>> {
    if context.role != DartGroupRole::FunctionParameters
        || group.delimiter() != Delimiter::Parenthesis
        || inner.is_empty()
        || group_has_explicit_newline(group, inner)
        || contains_explicit_soft_break(inner)
    {
        return None;
    }

    // Sole named `{...}` or optional positional `[...]` parameter section:
    // `({required String host, int port = 8080})` or `([int? a, String? b])`.
    if let [TokenTree::Group(opt_group)] = inner
        && matches!(opt_group.delimiter(), Delimiter::Brace | Delimiter::Bracket)
    {
        let opt_inner: Vec<TokenTree> = opt_group.stream().into_iter().collect();
        if opt_inner.is_empty()
            || group_has_explicit_newline(opt_group, &opt_inner)
            || contains_explicit_soft_break(&opt_inner)
            || !is_valid_dart_optional_param_group(opt_group.delimiter(), &opt_inner)
        {
            return None;
        }
        let (open_delim, close_delim, inner_role) = if opt_group.delimiter() == Delimiter::Brace {
            ("({", "})", DartGroupRole::NamedParameters)
        } else {
            ("([", "])", DartGroupRole::OptionalParameters)
        };
        let effective = strip_trailing_inline_comments(&opt_inner);
        let explicit_comma = effective.last().is_some_and(is_comma);
        let trailing_comma = if effective.is_empty() || explicit_comma {
            TrailingCommaPolicy::Never
        } else {
            TrailingCommaPolicy::IfBroken
        };
        let inner_policy = MacroSpacingPolicy::Dart(DartContext {
            role: inner_role,
            layout: true,
            in_control_header: false,
            special: StatementSpecialMode::None,
        });
        return Some(
            format_fragment(&opt_inner, inner_policy).map(|code| QuoteArg::Layout {
                code: Box::new(code),
                spec: LayoutPlan::Delimited(DelimitedLayout {
                    edges: LayoutEdgesPlan::Coupled,
                    trailing_comma,
                    force_break: LayoutForceBreak::Automatic,
                    delimited_loop: Some(DelimitedLoopLayout {
                        edges: LayoutEdgesPlan::Coupled,
                        singleton_comma: SingletonCommaPolicy::ForceBroken,
                        trailing_comma_cap: LoopTrailingCommaCap::Allowed,
                        single_item_trailing: SingleItemTrailingComma::IfBroken,
                    }),
                    flat_prefix: open_delim.to_owned(),
                    flat_suffix: close_delim.to_owned(),
                    broken_prefix: open_delim.to_owned(),
                    broken_suffix: close_delim.to_owned(),
                }),
            }),
        );
    }

    // Mixed positional + trailing named `{...}` or optional positional `[...]`
    // parameter section: `(String url, {required String host, int port = 8080})`.
    if inner.len() >= 3
        && let Some(TokenTree::Group(opt_group)) = inner.last()
        && matches!(opt_group.delimiter(), Delimiter::Brace | Delimiter::Bracket)
        && is_comma(&inner[inner.len() - 2])
    {
        let pos_tokens = &inner[..inner.len() - 2];
        let opt_inner: Vec<TokenTree> = opt_group.stream().into_iter().collect();
        if pos_tokens.is_empty()
            || opt_inner.is_empty()
            || group_has_explicit_newline(opt_group, &opt_inner)
            || contains_explicit_soft_break(&opt_inner)
            || !is_valid_dart_optional_param_group(opt_group.delimiter(), &opt_inner)
        {
            return None;
        }
        let (open, close, opt_role) = if opt_group.delimiter() == Delimiter::Brace {
            ("{", "}", DartGroupRole::NamedParameters)
        } else {
            ("[", "]", DartGroupRole::OptionalParameters)
        };
        let pos_policy = MacroSpacingPolicy::Dart(DartContext {
            role: DartGroupRole::FunctionParameters,
            layout: true,
            in_control_header: false,
            special: StatementSpecialMode::None,
        });
        let opt_policy = MacroSpacingPolicy::Dart(DartContext {
            role: opt_role,
            layout: true,
            in_control_header: false,
            special: StatementSpecialMode::None,
        });
        return Some(
            match (
                format_fragment(pos_tokens, pos_policy),
                format_fragment(&opt_inner, opt_policy),
            ) {
                (Ok(positional), Ok(optional)) => Ok(QuoteArg::DartMixedParams {
                    positional: Box::new(positional),
                    optional: Box::new(optional),
                    open,
                    close,
                }),
                (Err(mut err), Err(opt_err)) => {
                    err.combine(opt_err);
                    Err(err)
                }
                (Err(err), Ok(_)) | (Ok(_), Err(err)) => Err(err),
            },
        );
    }

    None
}

fn format_cascade_statement(
    tokens: &[TokenTree],
    context: DartContext,
    matched: CascadeMatch,
    format_fragment: &mut impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> syn::Result<FormattedCode> {
    let mut errors = None;
    let receiver_policy = MacroSpacingPolicy::Dart(DartContext {
        role: context.role,
        layout: false,
        in_control_header: false,
        special: StatementSpecialMode::None,
    });
    let first_start = matched.section_starts[0];
    let mut out = match format_fragment(&tokens[..first_start], receiver_policy) {
        Ok(out) => out,
        Err(error) => {
            combine(&mut errors, error);
            FormattedCode::new()
        }
    };
    let force_break = if matched.section_starts.len() >= 2 {
        LayoutForceBreak::Forced
    } else {
        LayoutForceBreak::Automatic
    };
    let section_policy = MacroSpacingPolicy::Dart(DartContext::expression());
    for (index, &start) in matched.section_starts.iter().enumerate() {
        let end = matched
            .section_starts
            .get(index + 1)
            .copied()
            .unwrap_or(matched.content_end);
        match format_fragment(&tokens[start..end], section_policy) {
            Ok(section) => out.push_layout(section, LayoutPlan::DartCascade { force_break }),
            Err(error) => combine(&mut errors, error),
        }
    }
    push_trailing_inline_comments(tokens, matched.content_end, &mut out, &mut errors);
    match errors {
        Some(error) => Err(error),
        None => Ok(out),
    }
}

fn format_attached_rhs_statement(
    tokens: &[TokenTree],
    matched: AttachedRhsMatch,
    format_fragment: &mut impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> syn::Result<FormattedCode> {
    let mut errors = None;
    let lhs_policy = MacroSpacingPolicy::Dart(DartContext::statement_plain());
    let mut out = match format_fragment(&tokens[..matched.lhs_end], lhs_policy) {
        Ok(out) => out,
        Err(error) => {
            combine(&mut errors, error);
            FormattedCode::new()
        }
    };
    let rhs_slice = &tokens[matched.rhs_start..matched.rhs_end];
    let rhs_result = if let Some(cascade) = match_cascade_statement(rhs_slice) {
        format_cascade_statement(
            rhs_slice,
            DartContext::expression(),
            cascade,
            format_fragment,
        )
    } else {
        let rhs_policy = MacroSpacingPolicy::Dart(DartContext::expression());
        format_fragment(rhs_slice, rhs_policy)
    };
    match rhs_result {
        Ok(rhs) => out.push_layout(rhs, matched.plan),
        Err(error) => combine(&mut errors, error),
    }
    push_trailing_inline_comments(tokens, matched.rhs_end, &mut out, &mut errors);
    match errors {
        Some(error) => Err(error),
        None => Ok(out),
    }
}

/// Return whether `tokens[open_pos]` (`<`) opens a standalone Dart generic
/// collection literal (`<String, Object>{...}`, `const <String>{}`,
/// `<int>[...]`, `[if (cond) <String>{...}]`).
pub(super) fn is_dart_collection_type_args_open(tokens: &[TokenTree], open_pos: usize) -> bool {
    let Some(TokenTree::Punct(p)) = tokens.get(open_pos) else {
        return false;
    };
    if p.as_char() != '<'
        || (p.spacing() == Spacing::Joint
            && matches!(
                tokens.get(open_pos + 1),
                Some(TokenTree::Punct(next)) if matches!(next.as_char(), '<' | '=')
            ))
    {
        return false;
    }
    if !is_dart_collection_type_args_open_prefix(tokens, open_pos) {
        return false;
    }
    let Some(after_gt) = skip_balanced_angles(tokens, open_pos) else {
        return false;
    };
    let close_pos = after_gt - 1;
    let Some(next) = tokens.get(after_gt) else {
        return false;
    };
    let next_is_collection_group = matches!(
        next,
        TokenTree::Group(g) if matches!(g.delimiter(), Delimiter::Brace | Delimiter::Bracket)
    );
    next_is_collection_group
        && is_spans_adjacent(&tokens[close_pos], next)
        && is_valid_dart_type_list(&tokens[open_pos + 1..close_pos])
}

/// Return whether `tokens[pos]` (`?`) is a Dart nullable type suffix after
/// `as` / `is` / `is!` (such as `cond ? x is int? && y : null`) rather than a
/// nested ternary `?`.
pub(super) fn is_dart_type_test_nullable_q(
    tokens: &[TokenTree],
    annotations: &[TokenAnnotation],
    pos: usize,
) -> bool {
    if pos < 2 || !is_spans_adjacent(&tokens[pos - 1], &tokens[pos]) {
        return false;
    }
    if tokens
        .get(pos + 1)
        .is_some_and(|next| is_spans_adjacent(&tokens[pos], next))
    {
        return false;
    }
    let mut head = pos;
    if annotations[head - 1] == TokenAnnotation::GenericClose {
        let Some(open) = find_matching_generic_open(annotations, head - 1) else {
            return false;
        };
        head = open;
    }
    let Some(name_start) = consume_ident_or_type_interp_backwards(tokens, head) else {
        return false;
    };
    head = name_start;
    // Skip optional `prefix.Type`.
    while head >= 2 && matches!(&tokens[head - 1], TokenTree::Punct(p) if p.as_char() == '.') {
        let Some(prev) = consume_ident_or_type_interp_backwards(tokens, head - 1) else {
            break;
        };
        head = prev;
    }
    if head == 0 {
        return false;
    }
    if is_ident(&tokens[head - 1], "as") || is_ident(&tokens[head - 1], "is") {
        return true;
    }
    // `is! Type?`
    head >= 2
        && matches!(&tokens[head - 1], TokenTree::Punct(p) if p.as_char() == '!')
        && is_ident(&tokens[head - 2], "is")
}

/// Return whether a brace group in `sigil_quote!(Dart { ... })` is a map or
/// set literal (`{ 'a': 1 }`, `<K, V>{ ... }`, `const { ... }`, `=> { ... }`,
/// `{...{ ... }}`) rather than a control-flow/function/switch block.
pub(super) fn is_dart_collection_brace(prefix_tokens: &[TokenTree], group: &Group) -> bool {
    if group.delimiter() != Delimiter::Brace
        || super::util::ends_with_sigil_directive(prefix_tokens)
        || has_statement_marker(group)
    {
        return false;
    }
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    if contains_semicolon(&inner) {
        return false;
    }
    if super::util::ends_with_fat_arrow(prefix_tokens)
        || (prefix_tokens.len() >= 3 && is_ellipsis_start(prefix_tokens, prefix_tokens.len() - 3))
    {
        return true;
    }
    let Some(last) = prefix_tokens.last() else {
        return false;
    };
    if is_ident(last, "const") || is_ident(last, "return") || is_ident(last, "yield") {
        return true;
    }
    if matches!(
        last,
        TokenTree::Punct(p) if matches!(p.as_char(), '=' | ',' | '?' | ':' | '>')
    ) {
        // Reject `switch (...) {` (ends with `)`), `() {` (ends with `)`), and
        // `class Foo<T> {` (generic class header ends with `>` preceded by class/mixin/extension).
        if matches!(last, TokenTree::Punct(p) if p.as_char() == '>') {
            let Some(open) = skip_balanced_angles_backwards(prefix_tokens, prefix_tokens.len() - 1)
            else {
                return false;
            };
            return is_dart_collection_type_args_open_prefix(prefix_tokens, open);
        }
        return true;
    }
    false
}

fn is_dart_collection_type_args_open_prefix(prefix_tokens: &[TokenTree], open_pos: usize) -> bool {
    open_pos == 0
        || match &prefix_tokens[open_pos - 1] {
            TokenTree::Ident(id) => {
                DART_COLLECTION_TYPE_ARG_PREFIX_KEYWORDS.contains(&id.to_string().as_str())
            }
            TokenTree::Punct(_) => true,
            // Collection-if / collection-for typed literals:
            // `[if (cond) <String>{"a", "b"}]`, `[for (final x in xs) <String>{x}]`.
            TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis => {
                open_pos >= 2
                    && (is_ident(&prefix_tokens[open_pos - 2], "if")
                        || is_ident(&prefix_tokens[open_pos - 2], "for"))
            }
            TokenTree::Literal(_) | TokenTree::Group(_) => false,
        }
}

/// Return whether a semicolon-terminated Dart brace group is an expression
/// block (multiline or semicolon-bearing anonymous function `final f = () { ... };`
/// or `switch` expression `final x = switch (v) { ... };`) that must enter
/// `parse_control_flow` rather than staying inline.
pub(super) fn is_dart_expression_block(prefix_tokens: &[TokenTree], group: &Group) -> bool {
    if super::util::ends_with_sigil_directive(prefix_tokens) || group.stream().is_empty() {
        return false;
    }
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    let is_block = should_be_block_or_multiline(group)
        || group_has_explicit_newline(group, &inner)
        || has_statement_marker(group);
    is_block && is_dart_expression_control_flow(prefix_tokens)
}

/// Return whether `collected` is an expression-level Dart control-flow header
/// (`final f = (...) { ... };`, `final x = switch (v) { ... };`,
/// `return switch (v) { ... };`, `return (...) { ... };`) that owns a trailing
/// `;` when terminated in source.
pub(super) fn is_dart_expression_control_flow(collected: &[TokenTree]) -> bool {
    if collected.is_empty() {
        return false;
    }
    // `final x = switch (v)`, `return switch (v)`, `var x = switch (v)` —
    // NOT a top-level statement `switch (v)` or labeled `outer: switch (v)`.
    if let Some(switch_pos) = collected.iter().position(|t| is_ident(t, "switch"))
        && switch_pos > 0
        && !is_labeled_prefix(&collected[..switch_pos])
    {
        return true;
    }
    // Closure / function expression: `final f = (...) [async|async*|sync*] { ... };`,
    // `callback ??= (...) { ... };`, or `return (...) [async|async*|sync*] { ... };`
    let has_value_prefix = collected.first().is_some_and(|t| is_ident(t, "return"))
        || collected.iter().enumerate().any(|(i, _)| {
            is_dart_single_equals(collected, i)
                || is_null_coalescing_assign_at(collected, i)
                || is_fat_arrow_at(collected, i)
        });
    if !has_value_prefix {
        return false;
    }
    let mut end = collected.len();
    // Strip trailing `async` / `async*` / `sync*`.
    if end >= 2
        && matches!(&collected[end - 1], TokenTree::Punct(p) if p.as_char() == '*')
        && matches!(
            &collected[end - 2],
            TokenTree::Ident(id) if matches!(id.to_string().as_str(), "async" | "sync")
        )
    {
        end -= 2;
    } else if end >= 1 && is_ident(&collected[end - 1], "async") {
        end -= 1;
    }
    end >= 1
        && matches!(
            &collected[end - 1],
            TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis
        )
}

/// Classify a brace group in `sigil_quote!(Dart { ... })`.
pub(super) fn classify_dart_brace(
    prefix_tokens: &[TokenTree],
    group: &Group,
    after_tokens: &[TokenTree],
) -> BraceKind {
    if super::util::ends_with_sigil_directive(prefix_tokens) {
        return BraceKind::Literal;
    }
    if is_dart_collection_brace(prefix_tokens, group) {
        return BraceKind::Literal;
    }
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    if should_be_block_or_multiline(group)
        || group_has_explicit_newline(group, &inner)
        || has_statement_marker(group)
    {
        return BraceKind::ControlFlow;
    }
    let followed_by_chain = after_tokens.first().is_some_and(|next| {
        is_ident(next, "else")
            || is_ident(next, "on")
            || is_ident(next, "catch")
            || is_ident(next, "finally")
            || is_ident(next, "while")
    });
    if group.stream().is_empty() {
        return if followed_by_chain {
            BraceKind::ControlFlow
        } else {
            BraceKind::Literal
        };
    }
    BraceKind::ControlFlow
}

/// Return whether a normalized Dart control-flow header introduces a `switch`
/// statement (`switch (x)` or `label: switch (x)`) rather than a Dart 3
/// `switch` expression (`final y = switch (x)`).
pub(super) fn is_dart_switch_statement_header(tokens: &[TokenTree]) -> bool {
    let rest = if tokens.len() >= 3
        && matches!(&tokens[0], TokenTree::Ident(_))
        && matches!(
            &tokens[1],
            TokenTree::Punct(p) if p.as_char() == ':' && p.spacing() == Spacing::Alone
        ) {
        &tokens[2..]
    } else {
        tokens
    };
    rest.first().is_some_and(|t| is_ident(t, "switch"))
}

impl DartGroupRole {
    const fn has_comma_items(self) -> bool {
        matches!(
            self,
            Self::CallArguments
                | Self::FunctionParameters
                | Self::NamedParameters
                | Self::OptionalParameters
                | Self::AnnotationArguments
                | Self::TypeParameters
                | Self::TypeArguments
                | Self::ListLiteral
                | Self::MapOrSetLiteral
                | Self::Record
        )
    }
}

fn classify_group_role(
    tokens: &[TokenTree],
    pos: usize,
    group: &Group,
    annotation: TokenAnnotation,
    inner: &[TokenTree],
) -> DartGroupRole {
    match group.delimiter() {
        Delimiter::None => DartGroupRole::Parenthesized,
        Delimiter::Brace => {
            if is_dart_collection_brace(&tokens[..pos], group) || pos == 0 {
                DartGroupRole::MapOrSetLiteral
            } else {
                DartGroupRole::UnstructuredBrace
            }
        }
        Delimiter::Bracket => {
            if annotation == TokenAnnotation::CallOpen
                && !(pos > 0
                    && matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == '>')
                    && skip_balanced_angles_backwards(tokens, pos - 1)
                        .is_some_and(|open| is_dart_collection_type_args_open(tokens, open)))
            {
                DartGroupRole::Subscript
            } else {
                DartGroupRole::ListLiteral
            }
        }
        Delimiter::Parenthesis => {
            if pos > 0 && is_ident(&tokens[pos - 1], "for") {
                DartGroupRole::ForHeader
            } else if is_control_header_before(tokens, pos) {
                DartGroupRole::ControlHeader
            } else if is_annotation_before(tokens, pos) {
                DartGroupRole::AnnotationArguments
            } else if is_dart_function_parameter_group(tokens, pos) {
                DartGroupRole::FunctionParameters
            } else if annotation == TokenAnnotation::CallOpen {
                DartGroupRole::CallArguments
            } else if is_dart_record_paren(inner) {
                DartGroupRole::Record
            } else {
                DartGroupRole::Parenthesized
            }
        }
    }
}

fn is_dart_record_paren(inner: &[TokenTree]) -> bool {
    if inner.iter().any(is_comma) || is_single_comma_for_loop(inner) {
        return true;
    }
    // Single-field named record `(host: "localhost")`, `(name: user?.name)`,
    // `(host: maybe ?? "x")`. Because `:` immediately follows the leading
    // identifier at index 1, no `?` can precede `:` to form a top-level ternary.
    inner.len() >= 3
        && matches!(&inner[0], TokenTree::Ident(_))
        && matches!(
            &inner[1],
            TokenTree::Punct(p) if p.as_char() == ':' && p.spacing() == Spacing::Alone
        )
}

fn is_control_header_before(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Ident(id)
                if DART_CONTROL_HEADER_KEYWORDS.contains(&id.to_string().as_str())
        )
}

fn is_annotation_before(tokens: &[TokenTree], pos: usize) -> bool {
    let mut cursor = pos;
    let Some(start) = consume_ident_or_type_interp_backwards(tokens, cursor) else {
        return false;
    };
    cursor = start;
    while cursor >= 2 && matches!(&tokens[cursor - 1], TokenTree::Punct(p) if p.as_char() == '.') {
        let Some(prev_start) = consume_ident_or_type_interp_backwards(tokens, cursor - 1) else {
            return false;
        };
        cursor = prev_start;
    }
    cursor > 0 && matches!(&tokens[cursor - 1], TokenTree::Punct(p) if p.as_char() == '@')
}

fn is_operator_index_assign_eq(tokens: &[TokenTree], pos: usize) -> bool {
    pos >= 2
        && matches!(tokens.get(pos), Some(TokenTree::Punct(p)) if p.as_char() == '=')
        && is_spans_adjacent(&tokens[pos - 1], &tokens[pos])
        && matches!(
            &tokens[pos - 1],
            TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket && g.stream().is_empty()
        )
        && is_ident(&tokens[pos - 2], "operator")
}

fn is_after_dart_operator_keyword(tokens: &[TokenTree], pos: usize) -> bool {
    if pos < 2 {
        return false;
    }
    // `operator [](...)` or `operator []=(...)`
    if matches!(
        &tokens[pos - 1],
        TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket && g.stream().is_empty()
    ) && is_ident(&tokens[pos - 2], "operator")
    {
        return true;
    }
    if is_operator_index_assign_eq(tokens, pos - 1) {
        return true;
    }
    // 1- to 3-punct operator symbols (`+`, `-`, `*`, `/`, `%`, `~`, `&`, `|`,
    // `^`, `<`, `>`, `==`, `<=`, `>=`, `<<`, `>>`, `~/`, `>>>`).
    let mut cursor = pos;
    let mut puncts = 0usize;
    while cursor > 0 && puncts < 3 {
        if let TokenTree::Punct(p) = &tokens[cursor - 1]
            && matches!(
                p.as_char(),
                '+' | '-' | '*' | '/' | '%' | '~' | '&' | '|' | '^' | '<' | '>' | '='
            )
        {
            cursor -= 1;
            puncts += 1;
        } else {
            break;
        }
    }
    puncts > 0 && cursor > 0 && is_ident(&tokens[cursor - 1], "operator")
}

fn is_dart_function_parameter_group(tokens: &[TokenTree], pos: usize) -> bool {
    if is_after_dart_operator_keyword(tokens, pos) {
        return true;
    }
    // Anonymous function / arrow lambda: `(int a, int b) => ...` or `(int a, int b) { ... }`
    // or `(int a, int b) async { ... }` / `async*` / `sync*`.
    if is_followed_by_function_body_or_arrow(tokens, pos + 1) {
        return true;
    }
    // `Function(...)` type syntax.
    if pos > 0 && is_ident(&tokens[pos - 1], "Function") {
        return true;
    }
    let before = &tokens[..pos];
    let has_expr_prefix = before.iter().enumerate().any(|(i, t)| {
        is_dart_single_equals(before, i)
            || is_null_coalescing_assign_at(before, i)
            || is_ident(t, "return")
            || is_ident(t, "throw")
            || is_ident(t, "yield")
            || is_ident(t, "await")
            || is_ident(t, "new")
            || is_ident(t, "case")
    });
    if has_expr_prefix {
        return false;
    }
    // Constructor initializer / redirection header: `Foo(int a) : super(a)`,
    // `const Foo._() : super._()`, `Foo(int a) : _a = a`.
    if matches!(tokens.get(pos + 1), Some(TokenTree::Punct(p)) if p.as_char() == ':')
        && has_dart_declaration_head_before_params(tokens, pos)
    {
        return true;
    }
    // End of control-flow header (`void demo(int a)` before `{`) or
    // semicolon-stripped abstract method / constructor declaration
    // (`void run(int a, {required String b});`, `const Foo(this.a);`,
    // `ApiClient.withOptions(String a);`). Reject ordinary bare/method calls
    // (`foo(a, [1, 2])`, `client.post(url, {"k": 1})`, `super(a)`).
    pos + 1 == tokens.len() && has_dart_declaration_head_before_params(tokens, pos)
}

fn has_dart_declaration_head_before_params(tokens: &[TokenTree], pos: usize) -> bool {
    if pos == 0 {
        return false;
    }
    let mut name_end = pos;
    if matches!(&tokens[name_end - 1], TokenTree::Punct(p) if p.as_char() == '>') {
        let Some(open) = skip_balanced_angles_backwards(tokens, name_end - 1) else {
            return false;
        };
        name_end = open;
    }
    let Some(name_start) = consume_ident_or_name_interp_backwards(tokens, name_end) else {
        return false;
    };
    if is_ident(&tokens[name_start], "super") || is_ident(&tokens[name_start], "this") {
        return false;
    }
    // Named constructor `ClassName.named(...)` or `const ClassName.named(...)`:
    // distinguish from method call `client.post(...)` by requiring an
    // UpperCamelCase type name or explicit constructor modifier (`const`/`factory`/`external`).
    if name_start >= 2
        && matches!(&tokens[name_start - 1], TokenTree::Punct(p) if p.as_char() == '.')
    {
        let Some(recv_start) = consume_ident_or_type_interp_backwards(tokens, name_start - 1)
        else {
            return false;
        };
        let has_ctor_modifier = recv_start > 0
            && tokens[..recv_start]
                .iter()
                .any(|t| is_ident(t, "const") || is_ident(t, "factory") || is_ident(t, "external"));
        let recv_is_type_name = match &tokens[recv_start] {
            TokenTree::Ident(id) => id.to_string().starts_with(|c: char| c.is_ascii_uppercase()),
            _ => true,
        };
        return recv_is_type_name
            && (recv_start == 0
                || has_ctor_modifier
                || matches!(&tokens[recv_start - 1], TokenTree::Punct(p) if p.as_char() == '@'));
    }
    if name_start == 0 {
        // Bare `Foo(...)` (UpperCamelCase constructor declaration) vs bare `foo(...)` call.
        return matches!(
            &tokens[0],
            TokenTree::Ident(id) if id.to_string().starts_with(|c: char| c.is_ascii_uppercase())
        );
    }
    // Any return type (`void`, `String`, `Future<void>`, `int?`, `$T(ret)`,
    // `(int, int)`) or declaration modifier (`const`, `factory`, `external`,
    // `static`, etc.) precedes `name_start`.
    !matches!(
        &tokens[name_start - 1],
        TokenTree::Punct(p) if matches!(p.as_char(), '.' | ',' | '(' | '[' | '{' | ':' | '+' | '-' | '*' | '/' | '%' | '&' | '|' | '^' | '=' | '!')
    )
}

fn is_valid_dart_optional_param_group(delimiter: Delimiter, opt_inner: &[TokenTree]) -> bool {
    if delimiter == Delimiter::Brace {
        // Named parameters (`{required String host, int port = 8080}`) never
        // contain top-level `:` (which denotes a map literal `{"host": "x"}`).
        !opt_inner
            .iter()
            .any(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == ':'))
    } else {
        // Optional positional parameters (`[int? a, String b = "x"]`) never
        // start an element with a literal (`[1, 2, 3]`).
        !matches!(opt_inner.first(), Some(TokenTree::Literal(_)))
    }
}

fn is_dart_huggable_call_args(inner: &[TokenTree]) -> bool {
    // Do not hug calls containing `$for` / `$if` splices at top level.
    if inner.iter().enumerate().any(|(i, t)| {
        matches!(t, TokenTree::Punct(p) if p.as_char() == '$')
            && inner
                .get(i + 1)
                .is_some_and(|n| is_ident(n, "for") || is_ident(n, "if"))
    }) {
        return false;
    }
    let mut parts: Vec<&[TokenTree]> = Vec::new();
    let mut start = 0;
    for (i, token) in inner.iter().enumerate() {
        if is_comma(token) {
            parts.push(&inner[start..i]);
            start = i + 1;
        }
    }
    parts.push(&inner[start..]);
    let Some((last, earlier)) = parts.split_last() else {
        return false;
    };
    let is_untyped_collection = |slice: &[TokenTree]| -> bool {
        let group = match slice {
            [TokenTree::Group(g)] => g,
            [first, TokenTree::Group(g)] if is_ident(first, "const") => g,
            _ => return false,
        };
        if !matches!(group.delimiter(), Delimiter::Brace | Delimiter::Bracket)
            || group.stream().is_empty()
        {
            return false;
        }
        let group_inner: Vec<TokenTree> = group.stream().into_iter().collect();
        !group_has_explicit_newline(group, &group_inner) && !contains_semicolon(&group_inner)
    };
    is_untyped_collection(last) && !earlier.iter().any(|arg| is_untyped_collection(arg))
}

fn is_followed_by_function_body_or_arrow(tokens: &[TokenTree], mut next: usize) -> bool {
    if next >= tokens.len() {
        return false;
    }
    if is_fat_arrow_at(tokens, next) {
        return true;
    }
    // Optional `async`, `async*`, or `sync*` before `{` or `=>`.
    if let Some(TokenTree::Ident(id)) = tokens.get(next)
        && matches!(id.to_string().as_str(), "async" | "sync")
    {
        next += 1;
        if matches!(tokens.get(next), Some(TokenTree::Punct(p)) if p.as_char() == '*') {
            next += 1;
        }
    }
    if next == tokens.len() {
        return true;
    }
    is_fat_arrow_at(tokens, next)
        || matches!(
            tokens.get(next),
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace
        )
}

fn consume_ident_or_type_interp_backwards(tokens: &[TokenTree], end: usize) -> Option<usize> {
    if end > 0 && matches!(&tokens[end - 1], TokenTree::Ident(_)) {
        return Some(end - 1);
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

fn is_dart_declaration_type_params(tokens: &[TokenTree], open_pos: usize) -> bool {
    let Some(name_start) = consume_ident_or_type_interp_backwards(tokens, open_pos) else {
        return false;
    };
    if name_start > 0
        && matches!(
            &tokens[name_start - 1],
            TokenTree::Ident(id)
                if matches!(
                    id.to_string().as_str(),
                    "class" | "enum" | "mixin" | "extension" | "typedef"
                )
        )
    {
        return true;
    }
    // Generic function declaration `Ret name<T>(...)` (after `<...>`, `(` follows
    // and there is a return type or `void` before `name`).
    if let Some(after_gt) = skip_balanced_angles(tokens, open_pos)
        && matches!(
            tokens.get(after_gt),
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
        )
        && name_start > 0
        && matches!(
            &tokens[name_start - 1],
            TokenTree::Ident(_) | TokenTree::Punct(_) | TokenTree::Group(_)
        )
        && !matches!(&tokens[name_start - 1], TokenTree::Punct(p) if matches!(p.as_char(), '.' | '=' | ',' | '(' | '[' | '{' | ':'))
    {
        return true;
    }
    false
}

fn is_valid_dart_generic_open(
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
    let inner = &tokens[open_pos + 1..close_pos];
    if inner.is_empty() || !is_valid_dart_type_list(inner) {
        return false;
    }
    if is_dart_collection_type_args_open(tokens, open_pos) {
        return true;
    }
    if open_pos == 0 {
        return false;
    }
    // Reject relational comparisons like `MAX < LIMIT && FOO > BAR` where `<`
    // has whitespace before it and is NOT preceded by a declaration keyword.
    if !is_spans_adjacent(&tokens[open_pos - 1], &tokens[open_pos]) {
        return false;
    }
    true
}

fn is_valid_dart_type_list(tokens: &[TokenTree]) -> bool {
    let mut index = 0;
    while index < tokens.len() {
        match &tokens[index] {
            TokenTree::Punct(p) => {
                let ch = p.as_char();
                // Skip `$T(...)` / `$N(...)` / `$T_join(...)` / `$for(...)` interpolations.
                if ch == '$' {
                    index += 1;
                    if index < tokens.len() && matches!(&tokens[index], TokenTree::Ident(_)) {
                        index += 1;
                        if index < tokens.len() && matches!(&tokens[index], TokenTree::Group(_)) {
                            index += 1;
                        }
                    }
                    continue;
                }
                if matches!(
                    ch,
                    ';' | '+' | '-' | '*' | '/' | '%' | '!' | '&' | '|' | '^' | '~' | '='
                ) {
                    return false;
                }
                if ch == '<' {
                    let Some(after) = skip_balanced_angles(tokens, index) else {
                        return false;
                    };
                    index = after;
                    continue;
                }
                if ch == '>' {
                    return false;
                }
                index += 1;
            }
            TokenTree::Literal(_) => return false,
            TokenTree::Ident(_) | TokenTree::Group(_) => index += 1,
        }
    }
    true
}

fn is_constructor_initializer_colon(
    tokens: &[TokenTree],
    annotations: &[TokenAnnotation],
    pos: usize,
) -> bool {
    if pos == 0
        || !matches!(
            &tokens[pos - 1],
            TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis
        )
    {
        return false;
    }
    // Exclude `case (1, 2):` record pattern labels.
    if tokens.first().is_some_and(|t| is_ident(t, "case")) {
        return false;
    }
    // Exclude ternary expressions like `cond ? foo() : bar()`.
    for (i, token) in tokens[..pos].iter().enumerate() {
        if let TokenTree::Punct(p) = token
            && p.as_char() == '?'
            && annotations.get(i) == Some(&TokenAnnotation::Normal)
            && !(p.spacing() == Spacing::Joint
                && matches!(
                    tokens.get(i + 1),
                    Some(TokenTree::Punct(next)) if matches!(next.as_char(), '.' | '?' | ':')
                ))
            && !(i > 0
                && matches!(
                    &tokens[i - 1],
                    TokenTree::Punct(prev)
                        if prev.as_char() == '?' && prev.spacing() == Spacing::Joint
                ))
        {
            return false;
        }
    }
    true
}

fn is_labeled_prefix(tokens: &[TokenTree]) -> bool {
    tokens.len() == 2
        && matches!(&tokens[0], TokenTree::Ident(_))
        && matches!(
            &tokens[1],
            TokenTree::Punct(p) if p.as_char() == ':' && p.spacing() == Spacing::Alone
        )
}

fn match_cascade_statement(tokens: &[TokenTree]) -> Option<CascadeMatch> {
    let trimmed = strip_trailing_inline_comments(tokens);
    if trimmed.len() < 4 || contains_explicit_soft_break(trimmed) {
        return None;
    }
    let mut section_starts = Vec::new();
    let mut i = 0;
    while i < trimmed.len() {
        // Null-aware cascade `?..` (not followed by a third dot).
        if matches!(
            (trimmed.get(i), trimmed.get(i + 1), trimmed.get(i + 2)),
            (
                Some(TokenTree::Punct(q)),
                Some(TokenTree::Punct(d1)),
                Some(TokenTree::Punct(d2)),
            ) if q.as_char() == '?'
                && q.spacing() == Spacing::Joint
                && d1.as_char() == '.'
                && d1.spacing() == Spacing::Joint
                && d2.as_char() == '.'
                && !(d2.spacing() == Spacing::Joint
                    && matches!(trimmed.get(i + 3), Some(TokenTree::Punct(d3)) if d3.as_char() == '.'))
        ) {
            if i > 0 {
                section_starts.push(i);
            }
            i += 3;
            continue;
        }
        // Ordinary cascade `..` (excluding `...` spread).
        if matches!(
            (trimmed.get(i), trimmed.get(i + 1)),
            (Some(TokenTree::Punct(d1)), Some(TokenTree::Punct(d2)))
                if d1.as_char() == '.'
                    && d1.spacing() == Spacing::Joint
                    && d2.as_char() == '.'
        ) && !is_ellipsis_start(trimmed, i)
            && !(i > 0
                && matches!(
                    &trimmed[i - 1],
                    TokenTree::Punct(prev) if prev.as_char() == '.' && prev.spacing() == Spacing::Joint
                ))
        {
            if i > 0 {
                section_starts.push(i);
            }
            i += 2;
            continue;
        }
        i += 1;
    }
    if section_starts.is_empty() || section_starts[0] == 0 {
        return None;
    }
    Some(CascadeMatch {
        section_starts,
        content_end: trimmed.len(),
    })
}

fn match_attached_arrow(tokens: &[TokenTree]) -> Option<AttachedRhsMatch> {
    let trimmed = strip_trailing_inline_comments(tokens);
    let arrow_pos = (0..trimmed.len()).find(|&i| is_fat_arrow_at(trimmed, i))?;
    if arrow_pos == 0 || arrow_pos + 2 >= trimmed.len() {
        return None;
    }
    let rhs = &trimmed[arrow_pos + 2..];
    // Exclude switch expression arms (`1 => 'one',`) whose RHS ends with `,`.
    if rhs.is_empty() || rhs.last().is_some_and(is_comma) || contains_explicit_soft_break(rhs) {
        return None;
    }
    // Preserve explicit multiline RHS.
    let arrow_line = trimmed[arrow_pos + 1].span().end().line;
    let first_line = rhs.first()?.span().start().line;
    let last_line = rhs.last()?.span().end().line;
    if first_line != arrow_line || last_line != first_line {
        return None;
    }
    if contains_top_level_code_or_literal_splice(rhs) {
        return None;
    }
    let is_multi_cascade =
        match_cascade_statement(rhs).is_some_and(|c| c.section_starts.len() >= 2);
    let block_like = is_dart_collection_literal_rhs(rhs) || is_multi_cascade;
    Some(AttachedRhsMatch {
        lhs_end: arrow_pos,
        rhs_start: arrow_pos + 2,
        rhs_end: trimmed.len(),
        plan: if block_like {
            LayoutPlan::DartAttachedBlockArrowRhs
        } else {
            LayoutPlan::DartAttachedArrowRhs
        },
    })
}

fn match_attached_equals(tokens: &[TokenTree]) -> Option<AttachedRhsMatch> {
    let trimmed = strip_trailing_inline_comments(tokens);
    if trimmed.len() < 3 {
        return None;
    }
    let mut start = 0;
    while let Some(token) = trimmed.get(start) {
        if matches!(
            token,
            TokenTree::Ident(id)
                if DART_DECLARATION_MODIFIERS.contains(&id.to_string().as_str())
        ) {
            start += 1;
        } else {
            break;
        }
    }
    if start < trimmed.len()
        && matches!(
            &trimmed[start],
            TokenTree::Ident(id)
                if matches!(
                    id.to_string().as_str(),
                    "if" | "for"
                        | "while"
                        | "switch"
                        | "try"
                        | "catch"
                        | "finally"
                        | "do"
                        | "class"
                        | "enum"
                        | "return"
                        | "throw"
                        | "yield"
                        | "assert"
                )
        )
    {
        return None;
    }
    let is_typedef = trimmed.get(start).is_some_and(|t| is_ident(t, "typedef"));
    // Match the last top-level `=` (handles `final x = y = fn(...)`, excluding
    // compound operators such as `??=` and `operator []=`).
    let eq_pos = (start..trimmed.len())
        .rev()
        .find(|&i| is_dart_single_equals(trimmed, i))?;
    if eq_pos == 0 || eq_pos + 1 >= trimmed.len() {
        return None;
    }
    // Exclude constructor initializer lists such as `Foo(int a, int b) : _a = a, _b = b`.
    if has_constructor_initializer_colon_before(&trimmed[..eq_pos]) {
        return None;
    }
    let rhs = &trimmed[eq_pos + 1..];
    if rhs.is_empty() || contains_explicit_soft_break(rhs) {
        return None;
    }
    let eq_line = trimmed[eq_pos].span().end().line;
    let first_line = rhs.first()?.span().start().line;
    let last_line = rhs.last()?.span().end().line;
    if first_line != eq_line || last_line != first_line {
        return None;
    }
    if matches!(
        rhs.first(),
        Some(TokenTree::Ident(id)) if matches!(id.to_string().as_str(), "switch" | "if")
    ) {
        return None;
    }
    if contains_top_level_code_or_literal_splice(rhs) {
        return None;
    }
    let block_like =
        !is_typedef && (is_dart_block_equals_rhs(rhs) || match_cascade_statement(rhs).is_some());
    Some(AttachedRhsMatch {
        lhs_end: eq_pos,
        rhs_start: eq_pos + 1,
        rhs_end: trimmed.len(),
        plan: if block_like {
            LayoutPlan::DartAttachedBlockEqualsRhs
        } else {
            LayoutPlan::DartAttachedEqualsRhs
        },
    })
}

fn has_constructor_initializer_colon_before(lhs: &[TokenTree]) -> bool {
    lhs.iter().enumerate().any(|(i, token)| {
        i > 0
            && matches!(token, TokenTree::Punct(p) if p.as_char() == ':' && p.spacing() == Spacing::Alone)
            && matches!(
                &lhs[i - 1],
                TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis
            )
            && !lhs[..i].iter().any(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == '?'))
    })
}

fn is_null_coalescing_assign_at(tokens: &[TokenTree], pos: usize) -> bool {
    matches!(
        (tokens.get(pos), tokens.get(pos + 1), tokens.get(pos + 2)),
        (
            Some(TokenTree::Punct(q1)),
            Some(TokenTree::Punct(q2)),
            Some(TokenTree::Punct(eq)),
        ) if q1.as_char() == '?'
            && q1.spacing() == Spacing::Joint
            && q2.as_char() == '?'
            && q2.spacing() == Spacing::Joint
            && eq.as_char() == '='
    )
}

fn is_dart_single_equals(tokens: &[TokenTree], pos: usize) -> bool {
    if !is_single_equals(tokens, pos) {
        return false;
    }
    // Exclude null-aware compound assignment `??=`.
    if pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Punct(prev) if prev.spacing() == Spacing::Joint && prev.as_char() == '?'
        )
    {
        return false;
    }
    !is_operator_index_assign_eq(tokens, pos)
}

fn contains_top_level_code_or_literal_splice(rhs: &[TokenTree]) -> bool {
    rhs.iter().enumerate().any(|(i, token)| {
        matches!(token, TokenTree::Punct(p) if p.as_char() == '$')
            && rhs
                .get(i + 1)
                .is_some_and(|next| is_ident(next, "C") || is_ident(next, "L"))
    })
}

/// Collection literals (`[...]`, `{...}`, `<T>[...]`, `<K, V>{...}`,
/// `const [...]`, `const {...}`, `const <...>[...]`, `const <...>{...}`)
/// with non-empty elements.
fn is_dart_collection_literal_rhs(rhs: &[TokenTree]) -> bool {
    let mut idx = 0;
    if rhs.get(idx).is_some_and(|t| is_ident(t, "const")) {
        idx += 1;
    }
    if matches!(rhs.get(idx), Some(TokenTree::Punct(p)) if p.as_char() == '<') {
        let Some(after) = skip_balanced_angles(rhs, idx) else {
            return false;
        };
        idx = after;
    }
    idx + 1 == rhs.len()
        && matches!(
            &rhs[idx],
            TokenTree::Group(g)
                if matches!(g.delimiter(), Delimiter::Bracket | Delimiter::Brace)
                    && !g.stream().is_empty()
        )
}

/// Block-like RHS expressions on `=` (`fn(args)` with non-empty parens,
/// collections `[...]` / `{...}` / `<K, V>{...}`, and non-empty records `(...)`).
fn is_dart_block_equals_rhs(rhs: &[TokenTree]) -> bool {
    if is_dart_collection_literal_rhs(rhs) {
        return true;
    }
    // Non-empty record literal `(a, b)` or `(host: 'x')`.
    if let [TokenTree::Group(g)] = rhs
        && g.delimiter() == Delimiter::Parenthesis
    {
        let inner: Vec<TokenTree> = g.stream().into_iter().collect();
        return is_dart_record_paren(&inner);
    }
    // Call expression ending with a non-empty `(...)` argument list
    // (`call(a, b)`, `recv.call(a, b)`, `const Foo(a, b)`), excluding empty
    // `Map<K, V>()` constructors where `dart format` breaks after `=`.
    if rhs.len() >= 2
        && let Some(TokenTree::Group(g)) = rhs.last()
        && g.delimiter() == Delimiter::Parenthesis
        && !g.stream().is_empty()
    {
        // Reject top-level binary operators before the call (`a + foo(b, c)`).
        let before_call = &rhs[..rhs.len() - 1];
        let has_binary_op = before_call.iter().any(|t| {
            matches!(
                t,
                TokenTree::Punct(p)
                    if matches!(
                        p.as_char(),
                        '+' | '-' | '*' | '/' | '%' | '&' | '|' | '^' | '=' | '?' | ':'
                    )
            )
        });
        return !has_binary_op;
    }
    false
}

/// Return whether a Dart collection body contains a non-empty nested collection
/// literal (`[...]` or `{...}`, excluding subscripts `a[0]` and empty `[]`/`{}`).
/// `dart format` (tall style) forces any enclosing collection containing such a
/// nested collection to split across lines even when it fits within the page width.
fn contains_non_empty_nested_collection(tokens: &[TokenTree]) -> bool {
    if !tokens.iter().any(|t| matches!(t, TokenTree::Group(_))) {
        return false;
    }
    let annotations = super::annotate::annotate_tokens(tokens, super::MacroLang::Dart);
    for (pos, token) in tokens.iter().enumerate() {
        if let TokenTree::Group(group) = token {
            let inner: Vec<TokenTree> = group.stream().into_iter().collect();
            if inner.is_empty() {
                continue;
            }
            let role = classify_group_role(tokens, pos, group, annotations[pos], &inner);
            if matches!(
                role,
                DartGroupRole::ListLiteral | DartGroupRole::MapOrSetLiteral
            ) {
                return true;
            }
            if matches!(
                group.delimiter(),
                Delimiter::Parenthesis | Delimiter::Bracket | Delimiter::Brace
            ) && contains_non_empty_nested_collection(&inner)
            {
                return true;
            }
        }
    }
    false
}
