//! PHP-owned delimiter, operator, type-position, declaration-header, brace,
//! control-flow, and attached `=`/`=>` classification for `sigil_quote!(Php { ... })`.
//!
//! Operates strictly on proc-macro token trees so PHP's PER-CS 2.0 /
//! `mago 1.74.1` layout policies (Allman `\n{` for classes/interfaces/traits/
//! enums and single-line functions/methods, K&R ` {` for multiline-parameter
//! functions/methods and control flow/closures/anonymous classes, collapsed `{}`
//! on empty declarations/closures/anonymous classes, forced multiline promoted
//! constructor parameter lists, coupled `(...)` / `[...]` lists with `IfBroken`
//! trailing commas, single-compound-argument hugging calls, multiline array
//! preservation, independent `extends` / `implements` header clauses,
//! spaced `.` / `.=` concat, tight `?->` nullsafe arrows, `...` variadic/
//! unpack/callable ellipses, compact type-position `|` / `&` / DNF `(A&B)|null`
//! vs spaced bitwise `|` / `&`, tight `declare(strict_types=1)`, spaced
//! `(int) $x` casts, reference `&$x`, `try`/`catch`/`finally` and
//! `do`/`while` chaining, `+1x` `switch` `case:` / `+2x` body indentation,
//! semicolon-preserving `match`/closure/anonymous-class expressions, and
//! width-aware `= rhs` / `match` `=> rhs` attachment) stay target-owned without
//! leaking PHP rules into the shared renderer or generic macro walker.

use proc_macro2::{Delimiter, Group, Spacing, TokenTree};

use super::annotate::TokenAnnotation;
use super::brace_classifier::BraceKind;
use super::recovery::combine;
use super::spacing::MacroSpacingPolicy;
use super::util::{
    consume_ident_or_name_interp, contains_explicit_soft_break, group_has_explicit_newline,
    has_blank_line_or_multiline_inline_meta, is_comma, is_double_colon_at, is_ellipsis_start,
    is_fat_arrow_at, is_ident, is_semicolon, is_single_comma_for_loop, is_single_equals,
    is_spans_adjacent, is_thin_arrow_at, push_trailing_inline_comments,
    strip_trailing_inline_comments,
};
use crate::ir::{
    DelimitedLayout, DelimitedLoopLayout, FormattedCode, LayoutEdgesPlan, LayoutForceBreak,
    LayoutPlan, LoopTrailingCommaCap, PhpEqualsWrapStylePlan, PhpFunctionBodyShapePlan, QuoteArg,
    SingleItemTrailingComma, SingletonCommaPolicy, TrailingCommaPolicy,
};

/// Active PHP syntactic context threaded through `MacroSpacingPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PhpContext {
    role: PhpGroupRole,
    layout: bool,
    in_control_header: bool,
    special: StatementSpecialMode,
}

/// Which PHP statement-level special rewrites are active in the current fragment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StatementSpecialMode {
    /// Top-level statement or control header: apply PHP special matchers.
    Full,
    /// Nested sub-fragment already split by a matcher: skip re-matching.
    None,
}

/// Syntactic role of a PHP delimited token region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PhpGroupRole {
    Statement,
    CallArguments,
    FunctionParameters,
    ClosureParameters,
    ClosureUse,
    ArrowParameters,
    Attribute,
    AttributeArguments,
    ArrayLiteral,
    HeaderClause,
    Subscript,
    DeclareDirective,
    ForHeader,
    CatchHeader,
    ControlHeader,
    TypeGroup,
    Parenthesized,
}

/// Whether a PHP declaration header closes an empty collapsed `{}` body or
/// opens a non-empty Allman/K&R body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PhpDeclBodyShape {
    Empty,
    NonEmpty,
}

/// Whether `is_simple_call_expr` permits a leading `new` constructor call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AllowNew {
    Yes,
    No,
}

/// Matched top-level PHP statement or header eligible for structured layout.
enum SpecialMatch {
    /// Empty collapsed declaration (`class Foo {}`, `function f(int $a): void {}`,
    /// `public function __construct(private string $x) {}`).
    EmptyDeclaration { header_end: usize, end_pos: usize },
    /// Signature-only interface or abstract method terminated by `;`
    /// (`public function findById(string $id): ?User`).
    FunctionSignature { paren_pos: usize, end_pos: usize },
    /// Anonymous class header with `extends` / `implements`, either inside a
    /// non-empty control-flow opener (`new class(...) extends ... { ... }`) or
    /// collapsed empty (`new class(...) extends ... {}`).
    AnonClassHeader {
        extends_pos: Option<usize>,
        implements_pos: Option<usize>,
        header_end: usize,
        end_pos: usize,
        empty_suffix: &'static str,
    },
    /// `match` arm with breakable `=> rhs` (`1 => $veryLongVar,`).
    AttachedMatchArrow { arrow_pos: usize, rhs_end: usize },
    /// Assignment or property initializer with attached `= rhs` layout.
    AttachedEquals {
        eq_pos: usize,
        rhs_end: usize,
        style: PhpEqualsWrapStylePlan,
    },
}

const PHP_SPACE_BEFORE_PAREN_KEYWORDS: &[&str] = &[
    "if", "elseif", "for", "foreach", "while", "switch", "catch", "match", "function", "use",
];

const PHP_TIGHT_PAREN_KEYWORDS: &[&str] = &[
    "declare", "fn", "array", "list", "isset", "unset", "empty", "eval", "echo", "print", "exit",
    "die",
];

const PHP_CONTROL_HEADER_KEYWORDS: &[&str] =
    &["if", "elseif", "while", "foreach", "switch", "match"];

const PHP_TYPE_DECL_MODIFIERS: &[&str] = &["abstract", "final", "readonly"];

const PHP_TYPE_DECL_KEYWORDS: &[&str] = &["class", "interface", "trait", "enum"];

const PHP_FUNC_DECL_MODIFIERS: &[&str] = &[
    "public",
    "private",
    "protected",
    "abstract",
    "final",
    "static",
];

const PHP_PROPERTY_MODIFIERS: &[&str] = &[
    "public",
    "private",
    "protected",
    "static",
    "readonly",
    "var",
    "const",
    "final",
    "abstract",
];

const PHP_PROMOTED_MODIFIERS: &[&str] = &["public", "private", "protected", "readonly"];

const PHP_CAST_TYPES: &[&str] = &[
    "int", "integer", "bool", "boolean", "float", "double", "real", "string", "array", "object",
    "unset", "binary",
];

const PHP_NON_ASSIGN_START_KEYWORDS: &[&str] = &[
    "if",
    "elseif",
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
    "class",
    "abstract",
    "final",
    "interface",
    "trait",
    "enum",
    "function",
    "namespace",
    "use",
    "declare",
    "echo",
    "print",
    "break",
    "continue",
    "goto",
    "yield",
    "global",
    "unset",
];

impl PhpContext {
    pub(super) const fn statement() -> Self {
        Self {
            role: PhpGroupRole::Statement,
            layout: false,
            in_control_header: false,
            special: StatementSpecialMode::Full,
        }
    }

    pub(super) const fn control_header() -> Self {
        Self {
            role: PhpGroupRole::Statement,
            layout: false,
            in_control_header: true,
            special: StatementSpecialMode::Full,
        }
    }

    pub(super) const fn catch_header() -> Self {
        Self {
            role: PhpGroupRole::CatchHeader,
            layout: false,
            in_control_header: true,
            special: StatementSpecialMode::None,
        }
    }

    const fn plain() -> Self {
        Self {
            role: PhpGroupRole::Statement,
            layout: false,
            in_control_header: false,
            special: StatementSpecialMode::None,
        }
    }

    const fn expression() -> Self {
        Self {
            role: PhpGroupRole::Parenthesized,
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

    pub(super) const fn break_after_comma(self) -> bool {
        self.layout
            && (self.role.has_comma_items() || matches!(self.role, PhpGroupRole::HeaderClause))
    }

    pub(super) const fn break_after_semicolon(self) -> bool {
        self.layout && matches!(self.role, PhpGroupRole::ForHeader)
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
        if group.delimiter() != Delimiter::Parenthesis || pos == 0 {
            return annotation;
        }
        // Space before `(` for PHP control keywords, closures `function (`,
        // and `use (`, unless accessed as a member (`$obj->match(...)`, `Foo::use(...)`).
        if is_space_before_paren_keyword(tokens, pos) {
            return TokenAnnotation::Normal;
        }
        // Tight `(` after `declare(`, `fn(`, `new class(`, `array(`, `isset(`, etc.
        if is_tight_paren_keyword(tokens, pos) {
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
        let role = classify_group_role(self, tokens, pos, group, annotation, inner);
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
        _annotations: &[TokenAnnotation],
        pos: usize,
        annotation: TokenAnnotation,
    ) -> TokenAnnotation {
        let Some(TokenTree::Punct(p)) = tokens.get(pos) else {
            return annotation;
        };
        let ch = p.as_char();

        // PHP has no tight single-colon syntax like Lua `obj:method()`; downgrade
        // `MethodCallColon` so compact `foo(host:"x")` or `case 1:break;` keeps `: `.
        if ch == ':' && annotation == TokenAnnotation::MethodCallColon {
            return TokenAnnotation::Normal;
        }

        // Nullsafe operator `?->`: keep `?`, `-`, `>` tightly attached to both
        // receiver and member name (`$a?->b()`, never `$a ?->b()`).
        if ch == '?' && is_php_nullsafe_start(tokens, pos, p) {
            return TokenAnnotation::SafeCallQ;
        }
        if ch == '-'
            && pos > 0
            && matches!(
                &tokens[pos - 1],
                TokenTree::Punct(prev) if prev.as_char() == '?' && is_php_nullsafe_start(tokens, pos - 1, prev)
            )
        {
            return TokenAnnotation::ArrowOp;
        }
        if ch == '>'
            && pos >= 2
            && matches!(
                &tokens[pos - 2],
                TokenTree::Punct(prev2) if prev2.as_char() == '?' && is_php_nullsafe_start(tokens, pos - 2, prev2)
            )
        {
            return TokenAnnotation::ArrowOp;
        }

        // Inside `declare(strict_types=1)`, keep `=` tight on both sides.
        if ch == '='
            && self.role == PhpGroupRole::DeclareDirective
            && is_php_single_equals(tokens, pos)
        {
            return TokenAnnotation::AssignAdjacent;
        }

        // PHP `.` is never member access: it is `...` (variadic / unpack /
        // first-class callable), `.=` (concat-assign), or `.` (string concat).
        if ch == '.' {
            if is_ellipsis_start(tokens, pos) {
                return TokenAnnotation::DotArg;
            }
            if pos >= 1 && is_ellipsis_start(tokens, pos - 1) {
                return TokenAnnotation::Normal;
            }
            if pos >= 2 && is_ellipsis_start(tokens, pos - 2) {
                return TokenAnnotation::PrefixOp;
            }
            if p.spacing() == Spacing::Joint
                && matches!(
                    tokens.get(pos + 1),
                    Some(TokenTree::Punct(next)) if next.as_char() == '='
                )
            {
                return TokenAnnotation::DotArg;
            }
            return TokenAnnotation::SpacedBinaryPunct;
        }

        // Reference `&` (`&$x`, `function &foo()`, `fn&($x)`, `array &$items`,
        // `int &...$args`) vs compact type-position intersection `&`
        // (`Countable&Iterator`) vs spaced bitwise `&` (`$a & $b`, `FLAG_A & $mask`).
        if ch == '&' && !is_compound_bitwise_op(tokens, pos, p, '&') {
            // `fn&($x)` keeps `&` tight on both sides in `mago 1.74.1`,
            // while `function &($x)` / `function &foo()` keep a space after `function`.
            if pos > 0
                && is_ident(&tokens[pos - 1], "fn")
                && !is_member_access_before(tokens, pos - 1)
            {
                return TokenAnnotation::DashSep;
            }
            if is_php_reference_amp(self.role, tokens, pos) {
                return TokenAnnotation::PrefixOp;
            }
            if is_in_php_type_position(self.role, tokens, pos) {
                return TokenAnnotation::DashSep;
            }
        }

        // Compact type-position union `|` (`int|string`, `(A&B)|null`,
        // `catch (Foo|Bar $e)`) vs spaced bitwise `|` (`$a | $b`) and `||` / `|=`.
        if ch == '|'
            && !is_compound_bitwise_op(tokens, pos, p, '|')
            && is_in_php_type_position(self.role, tokens, pos)
        {
            return TokenAnnotation::DashSep;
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
            || contains_explicit_soft_break(inner)
        {
            return None;
        }

        if self.role == PhpGroupRole::ArrayLiteral {
            if has_blank_line_or_multiline_inline_meta(inner) {
                return None;
            }
            let explicit_newline = group_has_explicit_newline(group, inner);
            let effective = strip_trailing_inline_comments(inner);
            let explicit_comma = effective.last().is_some_and(is_comma);
            let force_break = if explicit_newline || explicit_comma {
                LayoutForceBreak::Forced
            } else {
                LayoutForceBreak::Automatic
            };
            let trailing_comma = if explicit_comma {
                TrailingCommaPolicy::Never
            } else {
                TrailingCommaPolicy::IfBroken
            };
            return Some(coupled_if_broken_layout(
                inner,
                open,
                close,
                force_break,
                trailing_comma,
            ));
        }

        if self.role == PhpGroupRole::ForHeader {
            if group_has_explicit_newline(group, inner) || is_empty_for_header(inner) {
                return None;
            }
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

        if group_has_explicit_newline(group, inner) {
            return None;
        }

        if self.role == PhpGroupRole::CallArguments && is_sole_compound_call_argument(inner) {
            return Some(LayoutPlan::PhpHuggingCall);
        }

        if !self.role.has_comma_items() {
            return None;
        }

        let effective = strip_trailing_inline_comments(inner);
        let trailing_comma = if effective.last().is_some_and(is_comma) {
            TrailingCommaPolicy::Never
        } else {
            TrailingCommaPolicy::IfBroken
        };
        Some(coupled_if_broken_layout(
            inner,
            open,
            close,
            LayoutForceBreak::Automatic,
            trailing_comma,
        ))
    }

    fn match_special(self, tokens: &[TokenTree]) -> Option<SpecialMatch> {
        if self.layout || matches!(self.special, StatementSpecialMode::None) || tokens.is_empty() {
            return None;
        }
        if self.in_control_header {
            return match_anon_class_header(tokens, PhpDeclBodyShape::NonEmpty);
        }
        if let Some(empty_decl) = match_empty_declaration(tokens) {
            return Some(empty_decl);
        }
        if let Some(empty_anon) = match_anon_class_header(tokens, PhpDeclBodyShape::Empty) {
            return Some(empty_anon);
        }
        if let Some(sig) = match_function_signature(tokens) {
            return Some(sig);
        }
        if let Some(arrow) = match_attached_match_arrow(tokens) {
            return Some(arrow);
        }
        match_attached_equals(tokens)
    }
}

impl PhpGroupRole {
    const fn has_comma_items(self) -> bool {
        matches!(
            self,
            Self::CallArguments
                | Self::FunctionParameters
                | Self::ClosureParameters
                | Self::ClosureUse
                | Self::ArrowParameters
                | Self::AttributeArguments
                | Self::ArrayLiteral
        )
    }

    const fn allows_trailing_comma(self) -> bool {
        self.has_comma_items()
    }
}

fn finalize_with_trailing_comments(
    tokens: &[TokenTree],
    end_pos: usize,
    result: syn::Result<FormattedCode>,
) -> syn::Result<FormattedCode> {
    let mut errors = None;
    let mut out = match result {
        Ok(out) => out,
        Err(error) => {
            combine(&mut errors, error);
            FormattedCode::new()
        }
    };
    push_trailing_inline_comments(tokens, end_pos, &mut out, &mut errors);
    match errors {
        Some(error) => Err(error),
        None => Ok(out),
    }
}

/// Format special top-level PHP statements, signatures, and headers:
/// - collapsed empty declarations (`class Foo extends A implements B {}`,
///   `function f(int $a): void {}`, promoted `public function __construct(...) {}`),
/// - collapsed or non-empty anonymous class headers with `extends` / `implements`,
/// - signature-only interface/abstract methods (`public function findById(...): ?User;`),
/// - `match` arms with breakable `=> rhs`, and
/// - assignments / property initializers with 4-tier `= rhs`.
///
/// Accumulates every `syn::Error` across all sub-fragments and trailing inline
/// `$comment(...)` arguments without dropping diagnostics.
pub(super) fn format_special(
    tokens: &[TokenTree],
    context: PhpContext,
    mut format_fragment: impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> Option<syn::Result<FormattedCode>> {
    let matched = context.match_special(tokens)?;
    Some(match matched {
        SpecialMatch::EmptyDeclaration {
            header_end,
            end_pos,
        } => finalize_with_trailing_comments(
            tokens,
            end_pos,
            format_declaration_header_inner(
                &tokens[..header_end],
                PhpDeclBodyShape::Empty,
                &mut format_fragment,
            ),
        ),
        SpecialMatch::FunctionSignature { paren_pos, end_pos } => finalize_with_trailing_comments(
            tokens,
            end_pos,
            format_function_signature_parts(
                &tokens[..end_pos],
                paren_pos,
                PhpFunctionBodyShapePlan::SignatureOnly,
                &mut format_fragment,
            ),
        ),
        SpecialMatch::AnonClassHeader {
            extends_pos,
            implements_pos,
            header_end,
            end_pos,
            empty_suffix,
        } => finalize_with_trailing_comments(
            tokens,
            end_pos,
            format_type_clauses(
                &tokens[..header_end],
                extends_pos,
                implements_pos,
                empty_suffix,
                &mut format_fragment,
            ),
        ),
        SpecialMatch::AttachedMatchArrow { arrow_pos, rhs_end } => {
            let mut errors = None;
            let lhs_policy = MacroSpacingPolicy::Php(PhpContext::plain());
            let mut out = match format_fragment(&tokens[..arrow_pos], lhs_policy) {
                Ok(out) => out,
                Err(error) => {
                    combine(&mut errors, error);
                    FormattedCode::new()
                }
            };
            let rhs_policy = MacroSpacingPolicy::Php(PhpContext::expression());
            match format_fragment(&tokens[arrow_pos + 2..rhs_end], rhs_policy) {
                Ok(rhs) => out.push_layout(rhs, LayoutPlan::PhpAttachedMatchArrowRhs),
                Err(error) => combine(&mut errors, error),
            }
            push_trailing_inline_comments(tokens, rhs_end, &mut out, &mut errors);
            match errors {
                Some(error) => Err(error),
                None => Ok(out),
            }
        }
        SpecialMatch::AttachedEquals {
            eq_pos,
            rhs_end,
            style,
        } => {
            let mut errors = None;
            let lhs_policy = MacroSpacingPolicy::Php(PhpContext::plain());
            let mut out = match format_fragment(&tokens[..eq_pos], lhs_policy) {
                Ok(out) => out,
                Err(error) => {
                    combine(&mut errors, error);
                    FormattedCode::new()
                }
            };
            let rhs_policy = MacroSpacingPolicy::Php(PhpContext::expression());
            match format_fragment(&tokens[eq_pos + 1..rhs_end], rhs_policy) {
                Ok(rhs) => out.push_layout(rhs, LayoutPlan::PhpAttachedEqualsRhs(style)),
                Err(error) => combine(&mut errors, error),
            }
            push_trailing_inline_comments(tokens, rhs_end, &mut out, &mut errors);
            match errors {
                Some(error) => Err(error),
                None => Ok(out),
            }
        }
    })
}

/// Format a non-empty PHP Allman declaration header (`class`, `interface`,
/// `trait`, `enum`, or named `function` / method) for `Statement::BraceBlock`,
/// emitting `\n{` (Allman) or K&R ` {` (when a function's parameter list
/// breaks across lines) and accumulating all `syn::Error`s.
pub(super) fn format_declaration_header(
    tokens: &[TokenTree],
    mut format_fragment: impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> syn::Result<FormattedCode> {
    let effective = strip_trailing_inline_comments(tokens);
    let end_pos = effective.len();
    finalize_with_trailing_comments(
        tokens,
        end_pos,
        format_declaration_header_inner(
            effective,
            PhpDeclBodyShape::NonEmpty,
            &mut format_fragment,
        ),
    )
}

fn format_declaration_header_inner(
    tokens: &[TokenTree],
    body_shape: PhpDeclBodyShape,
    format_fragment: &mut impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> syn::Result<FormattedCode> {
    if let Some(paren_pos) = find_named_function_paren_pos(tokens) {
        let fn_body = match body_shape {
            PhpDeclBodyShape::Empty => PhpFunctionBodyShapePlan::EmptyBody,
            PhpDeclBodyShape::NonEmpty => PhpFunctionBodyShapePlan::NonEmptyBody,
        };
        return format_function_signature_parts(tokens, paren_pos, fn_body, format_fragment);
    }

    let (extends_pos, implements_pos) = find_type_extends_implements(tokens);
    let suffix = match body_shape {
        PhpDeclBodyShape::Empty => " {}",
        PhpDeclBodyShape::NonEmpty => "",
    };
    let mut out =
        format_type_clauses(tokens, extends_pos, implements_pos, suffix, format_fragment)?;
    if body_shape == PhpDeclBodyShape::NonEmpty {
        out.format_mut().push_str("\n{");
    }
    Ok(out)
}

fn format_type_clauses(
    tokens: &[TokenTree],
    extends_pos: Option<usize>,
    implements_pos: Option<usize>,
    empty_suffix: &str,
    format_fragment: &mut impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> syn::Result<FormattedCode> {
    let plain = MacroSpacingPolicy::Php(PhpContext::plain());
    let clause_policy = MacroSpacingPolicy::Php(PhpContext {
        role: PhpGroupRole::HeaderClause,
        layout: true,
        in_control_header: false,
        special: StatementSpecialMode::None,
    });
    let mut errors = None;
    let head_end = extends_pos.or(implements_pos).unwrap_or(tokens.len());
    let mut out = match format_fragment(&tokens[..head_end], plain) {
        Ok(out) => out,
        Err(error) => {
            combine(&mut errors, error);
            FormattedCode::new()
        }
    };

    match (extends_pos, implements_pos) {
        (None, None) => {
            out.format_mut().push_str(empty_suffix);
        }
        (Some(ext), None) => match format_fragment(&tokens[ext + 1..], clause_policy) {
            Ok(items) => out.push_layout(
                items,
                LayoutPlan::PhpHeaderClause {
                    leading_keyword: " extends",
                    trailing_text: if empty_suffix.is_empty() { "" } else { " {}" },
                },
            ),
            Err(error) => combine(&mut errors, error),
        },
        (None, Some(imp)) => match format_fragment(&tokens[imp + 1..], clause_policy) {
            Ok(items) => out.push_layout(
                items,
                LayoutPlan::PhpHeaderClause {
                    leading_keyword: " implements",
                    trailing_text: if empty_suffix.is_empty() { "" } else { " {}" },
                },
            ),
            Err(error) => combine(&mut errors, error),
        },
        (Some(ext), Some(imp)) => {
            match format_fragment(&tokens[ext + 1..imp], clause_policy) {
                Ok(items) => out.push_layout(
                    items,
                    LayoutPlan::PhpHeaderClause {
                        leading_keyword: " extends",
                        trailing_text: " implements",
                    },
                ),
                Err(error) => combine(&mut errors, error),
            }
            match format_fragment(&tokens[imp + 1..], clause_policy) {
                Ok(items) => out.push_layout(
                    items,
                    LayoutPlan::PhpHeaderClause {
                        leading_keyword: "",
                        trailing_text: if empty_suffix.is_empty() { "" } else { " {}" },
                    },
                ),
                Err(error) => combine(&mut errors, error),
            }
        }
    }

    match errors {
        Some(error) => Err(error),
        None => Ok(out),
    }
}

fn format_function_signature_parts(
    tokens: &[TokenTree],
    paren_pos: usize,
    body_shape: PhpFunctionBodyShapePlan,
    format_fragment: &mut impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> syn::Result<FormattedCode> {
    let mut errors = None;
    let plain = MacroSpacingPolicy::Php(PhpContext::plain());
    let mut out = match format_fragment(&tokens[..paren_pos], plain) {
        Ok(out) => out,
        Err(error) => {
            combine(&mut errors, error);
            FormattedCode::new()
        }
    };

    let param_tokens: Vec<TokenTree> = match &tokens[paren_pos] {
        TokenTree::Group(g) => g.stream().into_iter().collect(),
        _ => Vec::new(),
    };
    let effective_params = strip_trailing_inline_comments(&param_tokens);
    let has_trailing_comma = effective_params.last().is_some_and(is_comma);
    let has_trailing_comment = effective_params.len() < param_tokens.len();
    // When an explicit trailing comma precedes an inline `$comment(...)`
    // (`int $a, int $b, $comment("note")`), keep that comma before the deferred
    // comment and set `TrailingCommaPolicy::Never` so the layout capsule never
    // emits `,,`. Otherwise strip any trailing comma and let `IfBroken` emit it
    // only when the parameter list breaks.
    let (trimmed_params, trailing_comma) = if has_trailing_comma && has_trailing_comment {
        (&param_tokens[..], TrailingCommaPolicy::Never)
    } else if has_trailing_comma {
        (
            &param_tokens[..param_tokens.len() - 1],
            TrailingCommaPolicy::IfBroken,
        )
    } else {
        (&param_tokens[..], TrailingCommaPolicy::IfBroken)
    };
    let force_break = if has_promoted_property_modifier(&param_tokens) {
        LayoutForceBreak::Forced
    } else {
        LayoutForceBreak::Automatic
    };
    let param_policy = MacroSpacingPolicy::Php(PhpContext {
        role: PhpGroupRole::FunctionParameters,
        layout: true,
        in_control_header: false,
        special: StatementSpecialMode::None,
    });
    let params = if trimmed_params.is_empty() {
        FormattedCode::new()
    } else {
        match format_fragment(trimmed_params, param_policy) {
            Ok(params) => params,
            Err(error) => {
                combine(&mut errors, error);
                FormattedCode::new()
            }
        }
    };

    let tail_tokens = &tokens[paren_pos + 1..];
    let tail = if tail_tokens.is_empty() {
        FormattedCode::new()
    } else {
        // Return-type tail (`: Type` / `: (A&B)|null`) formats directly in
        // `TypeGroup` role so union/intersection/DNF tokens stay compact.
        let tail_policy = MacroSpacingPolicy::Php(PhpContext {
            role: PhpGroupRole::TypeGroup,
            layout: false,
            in_control_header: false,
            special: StatementSpecialMode::None,
        });
        match format_fragment(tail_tokens, tail_policy) {
            Ok(tail) => tail,
            Err(error) => {
                combine(&mut errors, error);
                FormattedCode::new()
            }
        }
    };

    out.push_argument(QuoteArg::PhpFunctionTail {
        params: Box::new(params),
        tail: Box::new(tail),
        force_break,
        trailing_comma,
        body_shape,
    });

    match errors {
        Some(error) => Err(error),
        None => Ok(out),
    }
}

/// Classify a statement-level PHP `{ ... }` group as `Literal` (only for
/// collapsed empty declarations/closures/anonymous classes) or `ControlFlow`.
pub(super) fn classify_php_brace(
    prefix_tokens: &[TokenTree],
    group: &Group,
    _after_tokens: &[TokenTree],
) -> BraceKind {
    if group.stream().is_empty() && is_php_collapsible_empty_block_header(prefix_tokens) {
        return BraceKind::Literal;
    }
    BraceKind::ControlFlow
}

/// Return whether a PHP `{ ... }` followed immediately by `;` must still be
/// parsed as a structured multiline block (non-empty `match`, closures, and
/// anonymous classes) rather than flattened as an inline literal.
pub(super) fn is_php_block_before_semicolon(prefix_tokens: &[TokenTree], group: &Group) -> bool {
    !group.stream().is_empty() && is_php_expression_control_flow(prefix_tokens)
}

/// Return whether a PHP control-flow block is an expression-level construct
/// that preserves a trailing `;` when present in source (`match`, closures,
/// and anonymous `new class`).
pub(super) fn is_php_expression_control_flow(prefix_tokens: &[TokenTree]) -> bool {
    has_match_expression_keyword(prefix_tokens)
        || has_anonymous_function_header(prefix_tokens)
        || has_new_class_header(prefix_tokens)
}

/// Return whether `prefix_tokens` opens a PHP Allman declaration block
/// (`class`, `interface`, `trait`, `enum`, or named `function` / method).
pub(super) fn is_php_allman_declaration_header(prefix_tokens: &[TokenTree]) -> bool {
    let effective = strip_trailing_inline_comments(prefix_tokens);
    is_php_type_declaration_header(effective) || find_named_function_paren_pos(effective).is_some()
}

/// Return whether `prefix_tokens` starts a PHP `switch (...)` statement.
pub(super) fn is_php_switch_statement_header(prefix_tokens: &[TokenTree]) -> bool {
    prefix_tokens.first().is_some_and(|t| is_ident(t, "switch"))
}

/// Return whether `group` at `pos` is a PHP type cast `(int)`, `(string)`, etc.
/// that must always be followed by a space (`(int) $x`), even when written
/// span-adjacent as `(int)$$x`.
pub(super) fn is_php_cast_group(tokens: &[TokenTree], pos: usize, group: &Group) -> bool {
    if group.delimiter() != Delimiter::Parenthesis {
        return false;
    }
    if pos > 0
        && match &tokens[pos - 1] {
            TokenTree::Ident(id) => {
                let s = id.to_string();
                !matches!(
                    s.as_str(),
                    "return" | "echo" | "print" | "throw" | "yield" | "case" | "and" | "or" | "xor"
                )
            }
            TokenTree::Group(g) => {
                matches!(g.delimiter(), Delimiter::Parenthesis | Delimiter::Bracket)
            }
            _ => false,
        }
    {
        return false;
    }
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    matches!(
        inner.as_slice(),
        [TokenTree::Ident(id)] if PHP_CAST_TYPES.contains(&id.to_string().as_str())
    )
}

fn is_php_collapsible_empty_block_header(prefix_tokens: &[TokenTree]) -> bool {
    let effective = strip_trailing_inline_comments(prefix_tokens);
    is_php_type_declaration_header(effective)
        || find_named_function_paren_pos(effective).is_some()
        || has_anonymous_function_header(effective)
        || has_new_class_header(effective)
}

fn is_php_type_declaration_header(tokens: &[TokenTree]) -> bool {
    let mut i = 0;
    while i < tokens.len()
        && matches!(&tokens[i], TokenTree::Ident(id) if PHP_TYPE_DECL_MODIFIERS.contains(&id.to_string().as_str()))
    {
        i += 1;
    }
    tokens.get(i).is_some_and(
        |t| matches!(t, TokenTree::Ident(id) if PHP_TYPE_DECL_KEYWORDS.contains(&id.to_string().as_str())),
    )
}

fn find_named_function_paren_pos(tokens: &[TokenTree]) -> Option<usize> {
    let mut i = 0;
    while i < tokens.len()
        && matches!(&tokens[i], TokenTree::Ident(id) if PHP_FUNC_DECL_MODIFIERS.contains(&id.to_string().as_str()))
    {
        i += 1;
    }
    if !tokens.get(i).is_some_and(|t| is_ident(t, "function")) {
        return None;
    }
    i += 1;
    // Optional reference return marker `function &getRef()`.
    if matches!(tokens.get(i), Some(TokenTree::Punct(p)) if p.as_char() == '&') {
        i += 1;
    }
    // Named function identifier or `$N(...)` interpolation.
    let i = consume_ident_or_name_interp(tokens, i)?;
    matches!(
        tokens.get(i),
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
    )
    .then_some(i)
}

fn has_match_expression_keyword(tokens: &[TokenTree]) -> bool {
    for (i, token) in tokens.iter().enumerate() {
        if is_ident(token, "match")
            && matches!(
                tokens.get(i + 1),
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
            )
            && !(i > 0 && is_ident(&tokens[i - 1], "function"))
            && !is_member_access_before(tokens, i)
        {
            return true;
        }
    }
    false
}

fn has_anonymous_function_header(tokens: &[TokenTree]) -> bool {
    for (i, token) in tokens.iter().enumerate() {
        if is_ident(token, "function") && !is_member_access_before(tokens, i) {
            let next = if matches!(tokens.get(i + 1), Some(TokenTree::Punct(p)) if p.as_char() == '&')
            {
                i + 2
            } else {
                i + 1
            };
            if matches!(
                tokens.get(next),
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
            ) {
                return true;
            }
        }
    }
    false
}

fn has_new_class_header(tokens: &[TokenTree]) -> bool {
    for (i, token) in tokens.iter().enumerate() {
        if is_ident(token, "new") && !is_member_access_before(tokens, i) {
            let mut j = i + 1;
            while j < tokens.len()
                && matches!(&tokens[j], TokenTree::Ident(id) if PHP_TYPE_DECL_MODIFIERS.contains(&id.to_string().as_str()))
            {
                j += 1;
            }
            if tokens.get(j).is_some_and(|t| is_ident(t, "class")) {
                return true;
            }
        }
    }
    false
}

fn find_type_extends_implements(tokens: &[TokenTree]) -> (Option<usize>, Option<usize>) {
    let mut extends_pos = None;
    let mut implements_pos = None;
    for (i, token) in tokens.iter().enumerate() {
        if is_ident(token, "extends") && extends_pos.is_none() {
            extends_pos = Some(i);
        } else if is_ident(token, "implements") && implements_pos.is_none() {
            implements_pos = Some(i);
        }
    }
    (extends_pos, implements_pos)
}

fn match_empty_declaration(tokens: &[TokenTree]) -> Option<SpecialMatch> {
    let effective = strip_trailing_inline_comments(tokens);
    let end_pos = effective.len();
    if end_pos < 2 {
        return None;
    }
    let TokenTree::Group(last_group) = &effective[end_pos - 1] else {
        return None;
    };
    if last_group.delimiter() != Delimiter::Brace || !last_group.stream().is_empty() {
        return None;
    }
    let header = &effective[..end_pos - 1];
    if !is_php_allman_declaration_header(header) {
        return None;
    }
    Some(SpecialMatch::EmptyDeclaration {
        header_end: end_pos - 1,
        end_pos,
    })
}

fn match_function_signature(tokens: &[TokenTree]) -> Option<SpecialMatch> {
    let effective = strip_trailing_inline_comments(tokens);
    let end_pos = effective.len();
    let paren_pos = find_named_function_paren_pos(effective)?;
    // Do not match if a brace group follows (handled by empty declaration or BraceBlock).
    if matches!(
        effective.last(),
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace
    ) {
        return None;
    }
    Some(SpecialMatch::FunctionSignature { paren_pos, end_pos })
}

fn match_anon_class_header(
    tokens: &[TokenTree],
    body_shape: PhpDeclBodyShape,
) -> Option<SpecialMatch> {
    let effective = strip_trailing_inline_comments(tokens);
    let end_pos = effective.len();
    let (header, empty_suffix) = match body_shape {
        PhpDeclBodyShape::NonEmpty => (effective, ""),
        PhpDeclBodyShape::Empty => {
            if end_pos < 2 {
                return None;
            }
            let TokenTree::Group(last_group) = &effective[end_pos - 1] else {
                return None;
            };
            if last_group.delimiter() != Delimiter::Brace || !last_group.stream().is_empty() {
                return None;
            }
            (&effective[..end_pos - 1], " {}")
        }
    };
    if !has_new_class_header(header) {
        return None;
    }
    let (extends_pos, implements_pos) = find_type_extends_implements(header);
    if extends_pos.is_none() && implements_pos.is_none() {
        return None;
    }
    Some(SpecialMatch::AnonClassHeader {
        extends_pos,
        implements_pos,
        header_end: header.len(),
        end_pos,
        empty_suffix,
    })
}

fn match_attached_match_arrow(tokens: &[TokenTree]) -> Option<SpecialMatch> {
    let effective = strip_trailing_inline_comments(tokens);
    let rhs_end = effective.len();
    if rhs_end < 4 || contains_explicit_soft_break(effective) {
        return None;
    }
    // Arrow function statements (`$fn = fn(...) => ...` or `return fn(...) => ...`)
    // are NOT match arms.
    if effective.iter().any(|t| is_ident(t, "fn")) {
        return None;
    }
    // `default => ...` stays inline in `mago 1.74.1` (never breaks before `=>`).
    if effective.first().is_some_and(|first| {
        matches!(first, TokenTree::Ident(id) if PHP_NON_ASSIGN_START_KEYWORDS.contains(&id.to_string().as_str()))
    }) {
        return None;
    }
    // Find first top-level `=>` that is not preceded by `=`.
    let mut arrow_pos = None;
    for i in 0..rhs_end.saturating_sub(1) {
        if is_php_single_equals(effective, i) {
            return None;
        }
        if is_fat_arrow_at(effective, i) {
            arrow_pos = Some(i);
            break;
        }
    }
    let arrow_pos = arrow_pos?;
    let rhs = &effective[arrow_pos + 2..rhs_end];
    // Strip optional trailing `,` on match arm when inspecting RHS kind.
    let rhs_core = if rhs.last().is_some_and(is_comma) {
        &rhs[..rhs.len() - 1]
    } else {
        rhs
    };
    // On non-`default` match arms, `mago 1.74.1` keeps bare `[...]` arrays
    // attached after `=>` (`key => [\n...\n]`) and wraps scalars, variables,
    // calls, and `new` expressions before `=>` when line 1 overflows.
    let is_bare_array = matches!(
        rhs_core,
        [TokenTree::Group(g)] if g.delimiter() == Delimiter::Bracket
    );
    if rhs_core.is_empty() || contains_bare_code_or_literal_interp(rhs_core) || is_bare_array {
        return None;
    }
    Some(SpecialMatch::AttachedMatchArrow { arrow_pos, rhs_end })
}

fn match_attached_equals(tokens: &[TokenTree]) -> Option<SpecialMatch> {
    let effective = strip_trailing_inline_comments(tokens);
    let rhs_end = effective.len();
    if rhs_end < 3 || contains_explicit_soft_break(effective) {
        return None;
    }
    if let Some(first) = effective.first() {
        if matches!(first, TokenTree::Ident(id) if PHP_NON_ASSIGN_START_KEYWORDS.contains(&id.to_string().as_str()))
        {
            return None;
        }
        if is_ident(first, "readonly")
            && effective.get(1).is_some_and(|next| {
                is_ident(next, "class") || is_ident(next, "final") || is_ident(next, "abstract")
            })
        {
            return None;
        }
    }
    let eq_pos = (1..rhs_end - 1).find(|&i| is_php_single_equals(effective, i))?;
    let rhs = &effective[eq_pos + 1..rhs_end];
    if rhs.is_empty()
        || contains_bare_code_or_literal_interp(rhs)
        || is_keep_attached_rhs(rhs)
        || has_anonymous_function_header(rhs)
        || has_match_expression_keyword(rhs)
        || has_new_class_header(rhs)
    {
        return None;
    }
    let style = if has_top_level_non_coalesce_binary_op(rhs) {
        PhpEqualsWrapStylePlan::BreakAfterEquals
    } else {
        PhpEqualsWrapStylePlan::Standard
    };
    Some(SpecialMatch::AttachedEquals {
        eq_pos,
        rhs_end,
        style,
    })
}

/// Return whether `rhs` has a top-level binary operator (other than `??`) that
/// causes `mago 1.74.1` to break after `=` before breaking an inner call.
fn has_top_level_non_coalesce_binary_op(rhs: &[TokenTree]) -> bool {
    for (i, token) in rhs.iter().enumerate() {
        let TokenTree::Punct(p) = token else {
            continue;
        };
        if i == 0 {
            continue;
        }
        match p.as_char() {
            '+' | '*' | '/' | '%' | '|' | '&' | '^' | '.' => return true,
            '-' if !is_thin_arrow_at(rhs, i) => return true,
            _ => {}
        }
    }
    false
}

fn is_php_single_equals(tokens: &[TokenTree], pos: usize) -> bool {
    if !is_single_equals(tokens, pos) {
        return false;
    }
    // Exclude PHP string concat-assign `.=`.
    if pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Punct(prev) if prev.as_char() == '.' && prev.spacing() == Spacing::Joint
        )
    {
        return false;
    }
    true
}

/// Return whether `rhs` contains a bare `$C(...)` or `$L(...)` interpolation
/// anywhere inside it (including nested groups) so caller-owned raw fragments
/// are never unexpectedly wrapped onto a continuation line.
fn contains_bare_code_or_literal_interp(tokens: &[TokenTree]) -> bool {
    for (i, token) in tokens.iter().enumerate() {
        match token {
            TokenTree::Punct(p) if p.as_char() == '$' => {
                if tokens
                    .get(i + 1)
                    .is_some_and(|next| is_ident(next, "C") || is_ident(next, "L"))
                    && matches!(
                        tokens.get(i + 2),
                        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
                    )
                {
                    return true;
                }
            }
            TokenTree::Group(g) => {
                let inner: Vec<TokenTree> = g.stream().into_iter().collect();
                if contains_bare_code_or_literal_interp(&inner) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// Return whether `rhs` stays attached directly after `=` in `mago 1.74.1`:
/// scalar literals (`"str"`, `123`, `true`, `false`, `null`, `$S(...)`, `$V(...)`),
/// bare array literals (`[...]`), or non-`new` calls with non-empty arguments
/// (`foo($a, $b)`, `Cls::make($a, $b)`, `$obj->make($a, $b)`, `$obj?->make($a, $b)`).
fn is_keep_attached_rhs(rhs: &[TokenTree]) -> bool {
    match rhs {
        [TokenTree::Literal(_)] => return true,
        [TokenTree::Ident(id)]
            if matches!(
                id.to_string().as_str(),
                "true" | "false" | "null" | "TRUE" | "FALSE" | "NULL"
            ) =>
        {
            return true;
        }
        [TokenTree::Punct(p), TokenTree::Literal(_)] if p.as_char() == '-' => return true,
        [
            TokenTree::Punct(dollar),
            TokenTree::Ident(kind),
            TokenTree::Group(g),
        ] if dollar.as_char() == '$'
            && matches!(kind.to_string().as_str(), "S" | "V")
            && g.delimiter() == Delimiter::Parenthesis =>
        {
            return true;
        }
        [TokenTree::Group(g)] if g.delimiter() == Delimiter::Bracket => return true,
        _ => {}
    }

    is_simple_call_expr(rhs, AllowNew::No)
}

/// Return whether `tokens` is a simple call expression (`foo($a, $b)`,
/// `SomeClass::make($a, $b)`, `$obj->make($a, $b)`, `$obj?->make($a, $b)`, or
/// `new Box($a, $b)` when `allow_new == AllowNew::Yes`) with no top-level
/// binary/infix operators.
fn is_simple_call_expr(tokens: &[TokenTree], allow_new: AllowNew) -> bool {
    if tokens.len() < 2 {
        return false;
    }
    if tokens.first().is_some_and(|t| {
        is_ident(t, "function")
            || is_ident(t, "fn")
            || (allow_new == AllowNew::No && is_ident(t, "new"))
    }) {
        return false;
    }
    let Some(TokenTree::Group(last_group)) = tokens.last() else {
        return false;
    };
    if last_group.delimiter() != Delimiter::Parenthesis
        || last_group.stream().is_empty()
        || !is_spans_adjacent(&tokens[tokens.len() - 2], &tokens[tokens.len() - 1])
    {
        return false;
    }
    let prefix = &tokens[..tokens.len() - 1];
    for (i, token) in prefix.iter().enumerate() {
        let TokenTree::Punct(p) = token else {
            continue;
        };
        match p.as_char() {
            '+' | '*' | '/' | '%' | '|' | '&' | '^' | '.' | '=' | '<' | '!' => return false,
            '>' if !(i > 0 && is_thin_arrow_at(prefix, i - 1)) => return false,
            '-' if !is_thin_arrow_at(prefix, i) => return false,
            '?' if !is_php_nullsafe_start(prefix, i, p) => return false,
            _ => {}
        }
    }
    true
}

fn classify_group_role(
    parent: PhpContext,
    tokens: &[TokenTree],
    pos: usize,
    group: &Group,
    annotation: TokenAnnotation,
    inner: &[TokenTree],
) -> PhpGroupRole {
    match group.delimiter() {
        Delimiter::Bracket => {
            if pos > 0 && matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == '#') {
                PhpGroupRole::Attribute
            } else if annotation == TokenAnnotation::CallOpen {
                PhpGroupRole::Subscript
            } else {
                PhpGroupRole::ArrayLiteral
            }
        }
        Delimiter::Parenthesis => {
            if parent.role == PhpGroupRole::Attribute {
                return PhpGroupRole::AttributeArguments;
            }
            if parent.role == PhpGroupRole::CatchHeader && pos == 0 {
                return PhpGroupRole::CatchHeader;
            }
            if pos > 0 && !is_member_access_before(tokens, pos - 1) {
                if is_ident(&tokens[pos - 1], "declare") {
                    return PhpGroupRole::DeclareDirective;
                }
                if is_ident(&tokens[pos - 1], "for") {
                    return PhpGroupRole::ForHeader;
                }
                if is_ident(&tokens[pos - 1], "catch") {
                    return PhpGroupRole::CatchHeader;
                }
                if is_ident(&tokens[pos - 1], "fn") {
                    return PhpGroupRole::ArrowParameters;
                }
                if is_ident(&tokens[pos - 1], "use") {
                    return PhpGroupRole::ClosureUse;
                }
                if is_ident(&tokens[pos - 1], "function") {
                    return PhpGroupRole::ClosureParameters;
                }
                if matches!(&tokens[pos - 1], TokenTree::Ident(id) if PHP_CONTROL_HEADER_KEYWORDS.contains(&id.to_string().as_str()))
                {
                    return PhpGroupRole::ControlHeader;
                }
            }
            // Reference closure `function &(...)` or reference arrow `fn&(...)`.
            if pos >= 2
                && matches!(&tokens[pos - 1], TokenTree::Punct(p) if p.as_char() == '&')
                && !is_member_access_before(tokens, pos - 2)
            {
                if is_ident(&tokens[pos - 2], "function") {
                    return PhpGroupRole::ClosureParameters;
                }
                if is_ident(&tokens[pos - 2], "fn") {
                    return PhpGroupRole::ArrowParameters;
                }
            }
            if annotation == TokenAnnotation::CallOpen {
                return PhpGroupRole::CallArguments;
            }
            if is_in_php_type_position(parent.role, tokens, pos) && inner_looks_like_dnf_type(inner)
            {
                return PhpGroupRole::TypeGroup;
            }
            PhpGroupRole::Parenthesized
        }
        Delimiter::Brace | Delimiter::None => PhpGroupRole::Parenthesized,
    }
}

fn is_space_before_paren_keyword(tokens: &[TokenTree], pos: usize) -> bool {
    if pos == 0 {
        return false;
    }
    if let TokenTree::Ident(id) = &tokens[pos - 1]
        && PHP_SPACE_BEFORE_PAREN_KEYWORDS.contains(&id.to_string().as_str())
        && !is_member_access_before(tokens, pos - 1)
    {
        return true;
    }
    false
}

fn is_tight_paren_keyword(tokens: &[TokenTree], pos: usize) -> bool {
    if pos == 0 {
        return false;
    }
    let TokenTree::Ident(id) = &tokens[pos - 1] else {
        return false;
    };
    let s = id.to_string();
    if s == "class" {
        // Anonymous class constructor args: `new class($arg1, $arg2)`.
        return has_new_before_class(tokens, pos - 1);
    }
    PHP_TIGHT_PAREN_KEYWORDS.contains(&s.as_str())
        && !is_member_access_before(tokens, pos - 1)
        && (matches!(s.as_str(), "declare" | "fn")
            || is_spans_adjacent(&tokens[pos - 1], &tokens[pos]))
}

fn has_new_before_class(tokens: &[TokenTree], class_pos: usize) -> bool {
    let mut i = class_pos;
    while i > 0 {
        i -= 1;
        if is_ident(&tokens[i], "new") {
            return true;
        }
        if !matches!(&tokens[i], TokenTree::Ident(id) if PHP_TYPE_DECL_MODIFIERS.contains(&id.to_string().as_str()))
        {
            return false;
        }
    }
    false
}

fn is_member_access_before(tokens: &[TokenTree], ident_pos: usize) -> bool {
    ident_pos >= 2
        && (is_thin_arrow_at(tokens, ident_pos - 2) || is_double_colon_at(tokens, ident_pos - 2))
}

fn is_php_nullsafe_start(tokens: &[TokenTree], pos: usize, p: &proc_macro2::Punct) -> bool {
    p.spacing() == Spacing::Joint
        && matches!(
            tokens.get(pos + 1),
            Some(TokenTree::Punct(dash)) if dash.as_char() == '-' && dash.spacing() == Spacing::Joint
        )
        && matches!(
            tokens.get(pos + 2),
            Some(TokenTree::Punct(gt)) if gt.as_char() == '>'
        )
}

fn starts_dollar_var(tokens: &[TokenTree], pos: usize) -> bool {
    matches!(
        (tokens.get(pos), tokens.get(pos + 1)),
        (Some(TokenTree::Punct(p1)), Some(TokenTree::Punct(p2)))
            if p1.as_char() == '$' && p2.as_char() == '$'
    )
}

fn is_compound_bitwise_op(
    tokens: &[TokenTree],
    pos: usize,
    p: &proc_macro2::Punct,
    ch: char,
) -> bool {
    (p.spacing() == Spacing::Joint
        && matches!(
            tokens.get(pos + 1),
            Some(TokenTree::Punct(next)) if next.as_char() == ch || next.as_char() == '='
        ))
        || (pos > 0
            && matches!(
                &tokens[pos - 1],
                TokenTree::Punct(prev) if prev.as_char() == ch && prev.spacing() == Spacing::Joint
            ))
}

fn is_php_reference_amp(role: PhpGroupRole, tokens: &[TokenTree], pos: usize) -> bool {
    // `function &getRef()` / `function &($x)`.
    if pos > 0
        && is_ident(&tokens[pos - 1], "function")
        && !is_member_access_before(tokens, pos - 1)
    {
        return true;
    }
    // Followed by `$$var`, `...$$args`, or `$N(...)`.
    let next_is_var_or_variadic = starts_dollar_var(tokens, pos + 1)
        || (is_ellipsis_start(tokens, pos + 1) && starts_dollar_var(tokens, pos + 4))
        || (matches!(tokens.get(pos + 1), Some(TokenTree::Punct(p)) if p.as_char() == '$')
            && tokens.get(pos + 2).is_some_and(|t| is_ident(t, "N")));
    if !next_is_var_or_variadic {
        return false;
    }
    if pos == 0 {
        return true;
    }
    match &tokens[pos - 1] {
        TokenTree::Literal(_) => false,
        TokenTree::Group(g) => match g.delimiter() {
            Delimiter::Parenthesis => {
                // `(A&B) &$var` only in parameter-list type/name slots.
                is_in_php_type_position(role, tokens, pos)
                    && inner_looks_like_dnf_type(&g.stream().into_iter().collect::<Vec<_>>())
            }
            Delimiter::Bracket => false,
            _ => true,
        },
        TokenTree::Ident(id) => {
            // Keywords after which a by-ref variable can directly appear
            // (`return &$x`, `yield &$x`, `foreach ($xs as &$v)`, `echo &$x`, etc.).
            if matches!(
                id.to_string().as_str(),
                "return" | "yield" | "as" | "echo" | "print" | "throw" | "case" | "use"
            ) && !is_member_access_before(tokens, pos - 1)
            {
                return true;
            }
            // Type-prefixed reference parameters (`array &$items`, `int &$n`)
            // ONLY inside parameter lists before `=`, never in expressions like
            // `FLAG_A & $mask`, `self::MASK & $flags`, or `$this->flags & $mask`.
            matches!(
                role,
                PhpGroupRole::FunctionParameters
                    | PhpGroupRole::ClosureParameters
                    | PhpGroupRole::ArrowParameters
            ) && is_in_php_type_position(role, tokens, pos)
        }
        TokenTree::Punct(prev) => !matches!(prev.as_char(), ')' | ']'),
    }
}

fn is_in_php_type_position(role: PhpGroupRole, tokens: &[TokenTree], pos: usize) -> bool {
    match role {
        PhpGroupRole::TypeGroup => true,
        PhpGroupRole::CatchHeader => !(0..pos).any(|i| starts_dollar_var(tokens, i)),
        PhpGroupRole::FunctionParameters
        | PhpGroupRole::ClosureParameters
        | PhpGroupRole::ArrowParameters => {
            let item_start = tokens[..pos]
                .iter()
                .rposition(is_comma)
                .map_or(0, |comma| comma + 1);
            !(item_start..pos).any(|i| {
                starts_dollar_var(tokens, i)
                    || matches!(&tokens[i], TokenTree::Punct(p) if p.as_char() == '=')
            })
        }
        PhpGroupRole::Statement => {
            // 1. Return type position after `): ...` on a closure / arrow / function
            // (before `=>`, `=`, `;`, `{`).
            if let Some(colon_pos) = find_return_type_colon_before(tokens, pos) {
                let between = &tokens[colon_pos + 1..pos];
                if !between.iter().enumerate().any(|(offset, t)| {
                    is_fat_arrow_at(between, offset)
                        || is_semicolon(t)
                        || matches!(t, TokenTree::Punct(p) if p.as_char() == '=')
                }) {
                    return true;
                }
            }
            // 2. Property or typed class-const declaration before `$$prop` or `=`.
            if tokens.first().is_some_and(
                |first| matches!(first, TokenTree::Ident(id) if PHP_PROPERTY_MODIFIERS.contains(&id.to_string().as_str())),
            ) && !tokens.iter().take(pos).any(|t| {
                is_ident(t, "function")
                    || is_ident(t, "class")
                    || is_ident(t, "interface")
                    || is_ident(t, "trait")
                    || is_ident(t, "enum")
            }) {
                return !(0..pos).any(|i| {
                    starts_dollar_var(tokens, i)
                        || matches!(&tokens[i], TokenTree::Punct(p) if p.as_char() == '=')
                });
            }
            false
        }
        _ => false,
    }
}

fn find_return_type_colon_before(tokens: &[TokenTree], pos: usize) -> Option<usize> {
    for i in (1..pos).rev() {
        if let TokenTree::Punct(p) = &tokens[i]
            && p.as_char() == ':'
            && !is_double_colon_at(tokens, i)
            && !(i > 0 && is_double_colon_at(tokens, i - 1))
            && is_callable_signature_paren_at(tokens, i - 1)
        {
            return Some(i);
        }
    }
    None
}

/// Return whether `tokens[paren_pos]` is the parameter or `use (...)` paren
/// group of a PHP function, closure, or arrow function — excluding ordinary
/// call/parenthesized expressions like `cond ? getA() : $b | $c`.
fn is_callable_signature_paren_at(tokens: &[TokenTree], paren_pos: usize) -> bool {
    if !matches!(
        tokens.get(paren_pos),
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis
    ) || paren_pos == 0
    {
        return false;
    }
    let prev = paren_pos - 1;
    // `function (...)`, `fn(...)`, or `use (...)`.
    if (is_ident(&tokens[prev], "function")
        || is_ident(&tokens[prev], "fn")
        || is_ident(&tokens[prev], "use"))
        && !is_member_access_before(tokens, prev)
    {
        return true;
    }
    // `function &(...)` or `fn&(...)`.
    if prev >= 1
        && matches!(&tokens[prev], TokenTree::Punct(p) if p.as_char() == '&')
        && (is_ident(&tokens[prev - 1], "function") || is_ident(&tokens[prev - 1], "fn"))
        && !is_member_access_before(tokens, prev - 1)
    {
        return true;
    }
    // Named function `function [&]name(...)`.
    find_named_function_paren_pos(&tokens[..=paren_pos]) == Some(paren_pos)
}

fn inner_looks_like_dnf_type(inner: &[TokenTree]) -> bool {
    let mut saw_amp = false;
    for (i, token) in inner.iter().enumerate() {
        if starts_dollar_var(inner, i) {
            return false;
        }
        if let TokenTree::Punct(p) = token
            && p.as_char() == '&'
            && !is_compound_bitwise_op(inner, i, p, '&')
        {
            saw_amp = true;
        }
    }
    saw_amp
}

fn has_promoted_property_modifier(tokens: &[TokenTree]) -> bool {
    tokens.iter().any(
        |t| matches!(t, TokenTree::Ident(id) if PHP_PROMOTED_MODIFIERS.contains(&id.to_string().as_str())),
    )
}

fn is_empty_for_header(inner: &[TokenTree]) -> bool {
    inner.iter().all(is_semicolon)
}

/// Return whether a call argument list consists of a single compound expression
/// (`[...]` array literal or non-empty call `foo(...)` / `$obj->bar(...)` /
/// `Cls::make(...)` / `new Box(...)`) that `mago 1.74.1` hugs inside `outer(...)`.
fn is_sole_compound_call_argument(inner: &[TokenTree]) -> bool {
    let effective = strip_trailing_inline_comments(inner);
    if effective.is_empty() || effective.iter().any(is_comma) || is_single_comma_for_loop(effective)
    {
        return false;
    }
    // Single non-empty array literal `[...]`.
    if let [TokenTree::Group(g)] = effective
        && g.delimiter() == Delimiter::Bracket
        && !g.stream().is_empty()
    {
        return true;
    }
    is_simple_call_expr(effective, AllowNew::Yes)
}

fn coupled_if_broken_layout(
    inner: &[TokenTree],
    open: &str,
    close: &str,
    force_break: LayoutForceBreak,
    trailing_comma: TrailingCommaPolicy,
) -> LayoutPlan {
    let delimited_loop = is_single_comma_for_loop(inner).then_some(DelimitedLoopLayout {
        edges: LayoutEdgesPlan::Coupled,
        singleton_comma: SingletonCommaPolicy::ForceBroken,
        trailing_comma_cap: LoopTrailingCommaCap::Allowed,
        single_item_trailing: SingleItemTrailingComma::IfBroken,
    });
    LayoutPlan::Delimited(DelimitedLayout {
        edges: LayoutEdgesPlan::Coupled,
        trailing_comma,
        force_break,
        delimited_loop,
        flat_prefix: open.to_owned(),
        flat_suffix: close.to_owned(),
        broken_prefix: open.to_owned(),
        broken_suffix: close.to_owned(),
    })
}
