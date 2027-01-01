//! Java-owned delimiter, angle-generic, array-initializer, varargs, and
//! assignment-RHS classification for `sigil_quote!(Java { ... })`.
//!
//! Operates strictly on proc-macro token trees so Java 3-tier delimited lists
//! (`Flat` -> `AllLinesFlat` at `+2x` -> `Fallback` at `+2x`, zero trailing
//! commas), array initializers (`{1, 2}` flat / block-indented when broken),
//! angle generics with operator-aware downgrade, explicit `.` and `::` type
//! witnesses (`Collections.<String>emptyList()`,
//! `Collections::<String>singletonList`), varargs spacing (`String... args`),
//! and attached assignment-RHS wrapping (`=`, `+=`, `-=`, etc.) stay
//! target-owned without leaking Java rules into the shared renderer or generic
//! macro walker.

use proc_macro2::{Delimiter, Group, Spacing, TokenTree};

use super::annotate::TokenAnnotation;
use super::recovery::combine;
use super::spacing::MacroSpacingPolicy;
use super::util::{
    AngleGroupMatch, angle_group_has_explicit_newline, consume_ident_or_name_interp_backwards,
    contains_explicit_soft_break, contains_semicolon, find_matching_generic_close,
    find_matching_generic_open, group_has_explicit_newline, is_ident, is_single_equals,
    is_spans_adjacent, is_thin_arrow_at, push_trailing_inline_comments, skip_balanced_angles,
    strip_trailing_inline_comments,
};
use crate::ir::{FormattedCode, JavaListKindPlan, LayoutPlan};

/// Active Java syntactic context threaded through `MacroSpacingPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct JavaContext {
    role: JavaGroupRole,
    layout: bool,
    in_control_header: bool,
}

/// Syntactic role of a Java delimited token region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JavaGroupRole {
    Statement,
    CallArguments,
    MethodParameters,
    LambdaParameters,
    AnnotationArguments,
    TypeParameters,
    TypeArguments,
    ArrayInitializer,
    ControlHeader,
    ForHeader,
    Parenthesized,
    UnstructuredBrace,
}

/// Matched top-level Java `lhs <op> rhs` assignment statement eligible for
/// attached RHS layout (`=`, `+=`, `-=`, `*=`, `/=`, `%=`, `&=`, `|=`, `^=`,
/// `<<=`, `>>=`, `>>>=`).
struct AttachedAssignmentMatch {
    lhs_end: usize,
    rhs_start: usize,
    operator: &'static str,
    rhs_end: usize,
}

const JAVA_MODIFIER_KEYWORDS: &[&str] = &[
    "public",
    "private",
    "protected",
    "static",
    "final",
    "abstract",
    "synchronized",
    "default",
    "strictfp",
    "native",
    "sealed",
    "transient",
    "volatile",
];

const JAVA_CONTROL_HEADER_KEYWORDS: &[&str] =
    &["if", "while", "switch", "catch", "synchronized", "try"];

const JAVA_NON_ASSIGN_START_KEYWORDS: &[&str] = &[
    "if",
    "for",
    "while",
    "switch",
    "case",
    "default",
    "return",
    "throw",
    "assert",
    "try",
    "catch",
    "finally",
    "do",
    "class",
    "interface",
    "enum",
    "record",
    "import",
    "package",
    "synchronized",
    "yield",
];

impl JavaContext {
    pub(super) const fn statement() -> Self {
        Self {
            role: JavaGroupRole::Statement,
            layout: false,
            in_control_header: false,
        }
    }

    pub(super) const fn control_header() -> Self {
        Self {
            role: JavaGroupRole::Statement,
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
        matches!(self.role, JavaGroupRole::Statement) && !self.layout && !self.in_control_header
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
        match annotation {
            TokenAnnotation::GenericOpen
                if !is_valid_java_generic_open(tokens, annotations, pos) =>
            {
                return TokenAnnotation::Normal;
            }
            TokenAnnotation::GenericClose
                if !find_matching_generic_open(annotations, pos)
                    .is_some_and(|open| is_valid_java_generic_open(tokens, annotations, open)) =>
            {
                return TokenAnnotation::Normal;
            }
            _ => {}
        }

        // Java varargs ellipsis (`String... args`): mark the third `.` so
        // `format.rs` sets `PrevTokenKind::Literal` and inserts a space before
        // the following parameter identifier (`String... args`).
        if let Some(TokenTree::Punct(p)) = tokens.get(pos)
            && p.as_char() == '.'
            && p.spacing() == Spacing::Alone
            && pos >= 2
            && matches!(
                &tokens[pos - 1],
                TokenTree::Punct(prev) if prev.as_char() == '.' && prev.spacing() == Spacing::Joint
            )
            && matches!(
                &tokens[pos - 2],
                TokenTree::Punct(prev2) if prev2.as_char() == '.' && prev2.spacing() == Spacing::Joint
            )
        {
            return TokenAnnotation::DotArg;
        }

        annotation
    }

    pub(super) fn spaces_before_generic_open(self, tokens: &[TokenTree], open_pos: usize) -> bool {
        if open_pos == 0 {
            return false;
        }
        match &tokens[open_pos - 1] {
            TokenTree::Ident(id) => {
                is_java_modifier_keyword(&id.to_string())
                    || is_java_annotation_end(tokens, open_pos - 1)
            }
            TokenTree::Group(_) => is_java_annotation_end(tokens, open_pos - 1),
            _ => false,
        }
    }

    pub(super) fn type_witness_attaches_to_next(
        self,
        tokens: &[TokenTree],
        annotations: &[TokenAnnotation],
        open_pos: usize,
        close_pos: usize,
    ) -> bool {
        is_java_type_witness_prefix(tokens, annotations, open_pos)
            && type_witness_follower_is_adjacent(tokens, close_pos)
    }

    pub(super) fn layout_spec(self, group: &Group, inner: &[TokenTree]) -> Option<LayoutPlan> {
        if group.delimiter() == Delimiter::None
            || inner.is_empty()
            || !self.role.has_comma_items()
            || (self.role != JavaGroupRole::ArrayInitializer
                && group_has_explicit_newline(group, inner))
            || contains_explicit_soft_break(inner)
        {
            return None;
        }

        // Sole-array annotations (`@Roles({...})`) hug `({` and break at +1x
        // inside `{` rather than breaking after `(` at +2x.
        if self.role == JavaGroupRole::AnnotationArguments
            && is_sole_array_initializer_argument(inner)
        {
            return None;
        }

        let kind = match self.role {
            JavaGroupRole::ArrayInitializer => JavaListKindPlan::Array,
            JavaGroupRole::AnnotationArguments if is_multi_arg_annotation_with_array(inner) => {
                JavaListKindPlan::AnnotationMultiline
            }
            JavaGroupRole::AnnotationArguments => JavaListKindPlan::Annotation,
            _ => JavaListKindPlan::Paren,
        };

        Some(LayoutPlan::JavaDelimited(kind))
    }

    pub(super) fn match_angle_group(
        self,
        tokens: &[TokenTree],
        annotations: &[TokenAnnotation],
        open_pos: usize,
    ) -> Option<AngleGroupMatch<Self>> {
        if !is_valid_java_generic_open(tokens, annotations, open_pos) {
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

        let role = if is_java_declaration_type_params(tokens, open_pos, self.in_control_header) {
            JavaGroupRole::TypeParameters
        } else {
            JavaGroupRole::TypeArguments
        };

        Some(AngleGroupMatch {
            close_pos,
            child_policy: Self {
                role,
                layout: self.layout,
                in_control_header: false,
            },
            layout: LayoutPlan::JavaDelimited(JavaListKindPlan::Angle),
        })
    }

    fn match_attached_assignment(self, tokens: &[TokenTree]) -> Option<AttachedAssignmentMatch> {
        if !self.is_statement_root() || tokens.len() < 3 {
            return None;
        }

        if let Some(first) = tokens.first() {
            if matches!(first, TokenTree::Punct(p) if p.as_char() == '@') {
                return None;
            }
            if let TokenTree::Ident(id) = first
                && JAVA_NON_ASSIGN_START_KEYWORDS.contains(&id.to_string().as_str())
            {
                return None;
            }
        }

        let (lhs_end, rhs_start, operator) = find_top_level_assignment(tokens)?;
        if lhs_end == 0 {
            return None;
        }

        let raw_rhs = &tokens[rhs_start..];
        let rhs = strip_trailing_inline_comments(raw_rhs);
        if rhs.is_empty() || contains_explicit_soft_break(rhs) {
            return None;
        }

        // Preserve explicit multiline RHS expressions (e.g. multiline stream pipelines),
        // while allowing a trailing multiline `new T[] { ... }` array initializer
        // whose opening `{` begins on the assignment operator's line.
        let op_line = tokens[rhs_start - 1].span().end().line;
        let first_line = rhs.first()?.span().start().line;
        if first_line != op_line {
            return None;
        }
        let trailing_typed_array_brace = matches!(
            rhs.last(),
            Some(TokenTree::Group(g))
                if g.delimiter() == Delimiter::Brace
                    && rhs.len() >= 2
                    && matches!(
                        &rhs[rhs.len() - 2],
                        TokenTree::Group(prev) if prev.delimiter() == Delimiter::Bracket
                    )
        );
        let line_check_end = if trailing_typed_array_brace {
            if rhs.last()?.span().start().line != op_line {
                return None;
            }
            rhs.len() - 1
        } else {
            rhs.len()
        };
        if rhs[..line_check_end]
            .last()
            .is_some_and(|token| token.span().end().line != op_line)
        {
            return None;
        }

        // Bare `{ ... }` array initializers break inside `{` at +1x rather than
        // breaking after `=`, matching google-java-format 2.0.0.
        if matches!(rhs, [TokenTree::Group(g)] if g.delimiter() == Delimiter::Brace) {
            return None;
        }

        // Leave bare `$C(...)` / `$L(...)` RHS splices untouched so caller-owned
        // multiline blocks stay intact.
        if matches!(rhs.first(), Some(TokenTree::Punct(p)) if p.as_char() == '$')
            && rhs
                .get(1)
                .is_some_and(|t| is_ident(t, "C") || is_ident(t, "L"))
        {
            return None;
        }

        Some(AttachedAssignmentMatch {
            lhs_end,
            rhs_start,
            operator,
            rhs_end: rhs_start + rhs.len(),
        })
    }
}

/// Format a top-level Java assignment / local declaration statement so its
/// `<op> rhs` right-hand side uses `java_layout::attached_assignment_rhs`
/// (3-tier `Flat` -> `AllLinesFlat(+2x)` -> `Fallback(+2x)`).
pub(super) fn format_attached_assignment_statement(
    tokens: &[TokenTree],
    context: JavaContext,
    mut format_fragment: impl FnMut(&[TokenTree], MacroSpacingPolicy) -> syn::Result<FormattedCode>,
) -> Option<syn::Result<FormattedCode>> {
    let matched = context.match_attached_assignment(tokens)?;
    Some({
        let mut errors = None;
        let mut out = match format_fragment(
            &tokens[..matched.lhs_end],
            MacroSpacingPolicy::Java(context),
        ) {
            Ok(out) => out,
            Err(error) => {
                combine(&mut errors, error);
                FormattedCode::new()
            }
        };
        let rhs_policy = MacroSpacingPolicy::Java(JavaContext {
            role: JavaGroupRole::Parenthesized,
            layout: false,
            in_control_header: false,
        });
        match format_fragment(&tokens[matched.rhs_start..matched.rhs_end], rhs_policy) {
            Ok(rhs) => out.push_layout(
                rhs,
                LayoutPlan::JavaAttachedAssignmentRhs {
                    operator: matched.operator,
                },
            ),
            Err(error) => combine(&mut errors, error),
        }
        push_trailing_inline_comments(tokens, matched.rhs_end, &mut out, &mut errors);
        match errors {
            Some(error) => Err(error),
            None => Ok(out),
        }
    })
}

/// Return whether `name` is a Java declaration modifier keyword that may
/// precede a method/constructor `<T>` type-parameter list.
pub(super) fn is_java_modifier_keyword(name: &str) -> bool {
    JAVA_MODIFIER_KEYWORDS.contains(&name)
}

/// Return whether `tokens[..=end_pos]` ends with a Java annotation
/// (`@Override`, `@pkg.Ann`, `@Ann(1)`, or `@pkg.Ann(value = "x")`).
pub(super) fn is_java_annotation_end(tokens: &[TokenTree], end_pos: usize) -> bool {
    match tokens.get(end_pos) {
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis => {
            is_annotation_before(tokens, end_pos)
        }
        Some(TokenTree::Ident(_)) => is_annotation_before(tokens, end_pos + 1),
        _ => false,
    }
}

/// Return whether `prefix_tokens` before a `{ ... }` brace group in
/// `sigil_quote!(Java { ... })` denotes a Java array initializer (`int[] xs = { ... }`
/// or `new int[] { ... }`) rather than a control-flow block — including multiline
/// array initializers.
pub(super) fn is_java_array_initializer_brace(prefix_tokens: &[TokenTree], group: &Group) -> bool {
    let Some(last_pos) = prefix_tokens.len().checked_sub(1) else {
        return false;
    };
    if !precedes_array_initializer(prefix_tokens, last_pos) {
        return false;
    }
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    !contains_semicolon(&inner)
}

/// Return whether `tokens[open_pos]` is a Java explicit method-call or
/// method-reference type witness (`Collections.<String>emptyList()`,
/// `this.<T>helper()`, `Collections::<String>singletonList`) whose closing `>`
/// attaches tightly to an adjacent method name.
fn is_java_type_witness_prefix(
    tokens: &[TokenTree],
    annotations: &[TokenAnnotation],
    open_pos: usize,
) -> bool {
    if open_pos == 0 {
        return false;
    }
    match &tokens[open_pos - 1] {
        TokenTree::Punct(p) if p.as_char() == '.' => true,
        TokenTree::Punct(p) if p.as_char() == ':' => {
            annotations.get(open_pos - 1) == Some(&TokenAnnotation::PathSepComplete)
                || (open_pos >= 2
                    && matches!(
                        &tokens[open_pos - 2],
                        TokenTree::Punct(prev)
                            if prev.as_char() == ':' && prev.spacing() == Spacing::Joint
                    ))
        }
        _ => false,
    }
}

/// Return whether `tokens[close_pos]` (closing an explicit `.` or `::` type
/// witness) is immediately span-adjacent to the following method identifier or
/// `$N(...)` / `$L(...)`.
fn type_witness_follower_is_adjacent(tokens: &[TokenTree], close_pos: usize) -> bool {
    let Some(next) = tokens.get(close_pos + 1) else {
        return false;
    };
    if !is_spans_adjacent(&tokens[close_pos], next) {
        return false;
    }
    match next {
        TokenTree::Ident(_) => true,
        TokenTree::Punct(p) if p.as_char() == '$' => tokens
            .get(close_pos + 2)
            .is_some_and(|kind| is_ident(kind, "N") || is_ident(kind, "L")),
        _ => false,
    }
}

impl JavaGroupRole {
    const fn has_comma_items(self) -> bool {
        matches!(
            self,
            Self::CallArguments
                | Self::MethodParameters
                | Self::LambdaParameters
                | Self::AnnotationArguments
                | Self::TypeParameters
                | Self::TypeArguments
                | Self::ArrayInitializer
        )
    }
}

fn classify_group_role(
    parent: JavaContext,
    tokens: &[TokenTree],
    pos: usize,
    group: &Group,
    annotation: TokenAnnotation,
    inner: &[TokenTree],
) -> JavaGroupRole {
    match group.delimiter() {
        Delimiter::None | Delimiter::Bracket => JavaGroupRole::Parenthesized,
        Delimiter::Brace => {
            if is_array_initializer(parent.role, tokens, pos, inner) {
                JavaGroupRole::ArrayInitializer
            } else {
                JavaGroupRole::UnstructuredBrace
            }
        }
        Delimiter::Parenthesis => {
            if is_for_header_before(tokens, pos) {
                JavaGroupRole::ForHeader
            } else if is_control_header_before(tokens, pos) {
                JavaGroupRole::ControlHeader
            } else if is_annotation_before(tokens, pos) {
                JavaGroupRole::AnnotationArguments
            } else if is_lambda_parameters(tokens, pos) {
                JavaGroupRole::LambdaParameters
            } else if is_method_parameter_group(tokens, pos, parent.in_control_header) {
                JavaGroupRole::MethodParameters
            } else if annotation == TokenAnnotation::CallOpen {
                JavaGroupRole::CallArguments
            } else {
                JavaGroupRole::Parenthesized
            }
        }
    }
}

fn precedes_array_initializer(tokens: &[TokenTree], before_pos: usize) -> bool {
    is_single_equals(tokens, before_pos)
        || matches!(
            tokens.get(before_pos),
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Bracket
        )
}

fn is_sole_array_initializer_argument(inner: &[TokenTree]) -> bool {
    let effective = strip_trailing_inline_comments(inner);
    matches!(
        effective,
        [TokenTree::Group(group)]
            if group.delimiter() == Delimiter::Brace
                && !contains_semicolon(&group.stream().into_iter().collect::<Vec<_>>())
    )
}

fn is_multi_arg_annotation_with_array(inner: &[TokenTree]) -> bool {
    let mut has_comma = false;
    let mut has_brace = false;
    for token in inner {
        match token {
            TokenTree::Punct(p) if p.as_char() == ',' => has_comma = true,
            TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => has_brace = true,
            _ => {}
        }
    }
    has_comma && has_brace
}

fn is_array_initializer(
    parent_role: JavaGroupRole,
    tokens: &[TokenTree],
    pos: usize,
    inner: &[TokenTree],
) -> bool {
    if contains_semicolon(inner) {
        return false;
    }
    if matches!(
        parent_role,
        JavaGroupRole::ArrayInitializer | JavaGroupRole::AnnotationArguments
    ) {
        return true;
    }
    pos.checked_sub(1)
        .is_some_and(|before| precedes_array_initializer(tokens, before))
}

fn is_for_header_before(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0 && is_ident(&tokens[pos - 1], "for")
}

fn is_control_header_before(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Ident(id)
                if JAVA_CONTROL_HEADER_KEYWORDS.contains(&id.to_string().as_str())
        )
}

fn is_annotation_before(tokens: &[TokenTree], pos: usize) -> bool {
    let mut cursor = pos;
    let Some(start) = consume_ident_or_name_interp_backwards(tokens, cursor) else {
        return false;
    };
    cursor = start;
    while cursor >= 2 && matches!(&tokens[cursor - 1], TokenTree::Punct(p) if p.as_char() == '.') {
        let Some(prev_start) = consume_ident_or_name_interp_backwards(tokens, cursor - 1) else {
            return false;
        };
        cursor = prev_start;
    }
    cursor > 0 && matches!(&tokens[cursor - 1], TokenTree::Punct(p) if p.as_char() == '@')
}

fn is_lambda_parameters(tokens: &[TokenTree], pos: usize) -> bool {
    is_thin_arrow_at(tokens, pos + 1)
}

fn is_method_parameter_group(tokens: &[TokenTree], pos: usize, in_control_header: bool) -> bool {
    if !in_control_header {
        return false;
    }
    let Some(name_start) = consume_ident_or_name_interp_backwards(tokens, pos) else {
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
                "new" | "return" | "throw" | "assert" | "yield"
            )
    ) {
        return false;
    }
    true
}

fn is_java_declaration_type_params(
    tokens: &[TokenTree],
    open_pos: usize,
    in_control_header: bool,
) -> bool {
    if open_pos == 0 {
        return true;
    }
    if is_java_annotation_end(tokens, open_pos - 1) {
        return true;
    }
    if let TokenTree::Ident(id) = &tokens[open_pos - 1]
        && is_java_modifier_keyword(&id.to_string())
    {
        return true;
    }
    if let Some(name_start) = consume_ident_or_name_interp_backwards(tokens, open_pos)
        && name_start > 0
        && matches!(
            &tokens[name_start - 1],
            TokenTree::Ident(id)
                if matches!(id.to_string().as_str(), "class" | "interface" | "record")
        )
    {
        return true;
    }
    in_control_header && is_java_method_decl_prefix(tokens, open_pos)
}

fn is_java_method_decl_prefix(tokens: &[TokenTree], open_pos: usize) -> bool {
    open_pos > 0
        && tokens[..open_pos]
            .iter()
            .enumerate()
            .all(|(i, token)| match token {
                TokenTree::Ident(id) => {
                    is_java_modifier_keyword(&id.to_string())
                        || (i > 0
                            && matches!(
                                &tokens[i - 1],
                                TokenTree::Punct(p) if p.as_char() == '@' || p.as_char() == '.'
                            ))
                }
                TokenTree::Punct(p) => p.as_char() == '@' || p.as_char() == '.',
                TokenTree::Group(g) => g.delimiter() == Delimiter::Parenthesis,
                TokenTree::Literal(_) => false,
            })
}

/// Validate that `<` at `open_pos` is a genuine Java generic parameter or type
/// argument list rather than a relational comparison (`MAX < LIMIT && FOO > BAR`).
fn is_valid_java_generic_open(
    tokens: &[TokenTree],
    annotations: &[TokenAnnotation],
    open_pos: usize,
) -> bool {
    let Some(close_pos) = find_matching_generic_close(annotations, open_pos) else {
        return false;
    };

    let valid_prefix = if open_pos == 0
        || is_java_type_witness_prefix(tokens, annotations, open_pos)
        || is_java_annotation_end(tokens, open_pos - 1)
    {
        true
    } else {
        match &tokens[open_pos - 1] {
            TokenTree::Ident(id) => {
                is_java_modifier_keyword(&id.to_string())
                    || is_spans_adjacent(&tokens[open_pos - 1], &tokens[open_pos])
            }
            TokenTree::Group(g) => {
                g.delimiter() == Delimiter::Parenthesis
                    && open_pos >= 3
                    && matches!(&tokens[open_pos - 3], TokenTree::Punct(p) if p.as_char() == '$')
                    && (is_ident(&tokens[open_pos - 2], "T")
                        || (is_ident(&tokens[open_pos - 2], "N")
                            && is_spans_adjacent(&tokens[open_pos - 1], &tokens[open_pos])))
            }
            _ => false,
        }
    };
    if !valid_prefix {
        return false;
    }

    let inner = &tokens[open_pos + 1..close_pos];
    if inner.is_empty() {
        // Diamond operator `new HashMap<>()` is valid only when `<` is attached
        // to a type identifier or interpolation (never `public <>`, `@Ann <>`,
        // `Collections.<>`, or `Collections::<>`).
        return open_pos > 0
            && !is_java_type_witness_prefix(tokens, annotations, open_pos)
            && !is_java_annotation_end(tokens, open_pos - 1)
            && is_spans_adjacent(&tokens[open_pos - 1], &tokens[open_pos])
            && !matches!(
                &tokens[open_pos - 1],
                TokenTree::Ident(id) if is_java_modifier_keyword(&id.to_string())
            );
    }

    is_valid_java_generic_inner(inner)
}

fn is_valid_java_generic_inner(tokens: &[TokenTree]) -> bool {
    let mut index = 0;
    while index < tokens.len() {
        match &tokens[index] {
            TokenTree::Ident(_) => {
                index += 1;
            }
            TokenTree::Literal(_) => return false,
            TokenTree::Group(g) => match g.delimiter() {
                Delimiter::Bracket => {
                    index += 1;
                }
                Delimiter::Parenthesis => {
                    // Valid inside `<...>` only as annotation arguments (`@Ann(...)`).
                    if index == 0 || !is_annotation_before(tokens, index) {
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
                            // `$for(...) { ... }` / `$if(...) { ... }`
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
                        ) && index < tokens.len()
                            && matches!(&tokens[index], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
                        {
                            index += 1;
                            continue;
                        }
                    }
                    return false;
                }
                match ch {
                    ',' | '.' | '?' | '@' | '<' | '>' => {
                        index += 1;
                    }
                    '&' => {
                        // Single `&` is a bound intersection (`T extends A & B`);
                        // `&&` is logical AND inside a comparison expression.
                        if p.spacing() == Spacing::Joint
                            && matches!(
                                tokens.get(index + 1),
                                Some(TokenTree::Punct(next)) if next.as_char() == '&'
                            )
                        {
                            return false;
                        }
                        index += 1;
                    }
                    _ => return false,
                }
            }
        }
    }
    true
}

fn assignment_operator_at(tokens: &[TokenTree], index: usize) -> Option<(usize, &'static str)> {
    if is_single_equals(tokens, index) {
        return Some((1, "="));
    }
    if index > 0
        && matches!(
            &tokens[index - 1],
            TokenTree::Punct(prev) if prev.spacing() == Spacing::Joint
        )
    {
        return None;
    }
    let TokenTree::Punct(first) = &tokens[index] else {
        return None;
    };
    if first.spacing() != Spacing::Joint {
        return None;
    }
    if let Some(TokenTree::Punct(second)) = tokens.get(index + 1) {
        if second.as_char() == '=' && second.spacing() == Spacing::Alone {
            let op = match first.as_char() {
                '+' => "+=",
                '-' => "-=",
                '*' => "*=",
                '/' => "/=",
                '%' => "%=",
                '&' => "&=",
                '|' => "|=",
                '^' => "^=",
                _ => return None,
            };
            return Some((2, op));
        }
        if first.as_char() == '<'
            && second.as_char() == '<'
            && second.spacing() == Spacing::Joint
            && matches!(
                tokens.get(index + 2),
                Some(TokenTree::Punct(eq)) if eq.as_char() == '=' && eq.spacing() == Spacing::Alone
            )
        {
            return Some((3, "<<="));
        }
        if first.as_char() == '>' && second.as_char() == '>' && second.spacing() == Spacing::Joint {
            if matches!(
                tokens.get(index + 2),
                Some(TokenTree::Punct(eq)) if eq.as_char() == '=' && eq.spacing() == Spacing::Alone
            ) {
                return Some((3, ">>="));
            }
            if matches!(
                tokens.get(index + 2),
                Some(TokenTree::Punct(third)) if third.as_char() == '>' && third.spacing() == Spacing::Joint
            ) && matches!(
                tokens.get(index + 3),
                Some(TokenTree::Punct(eq)) if eq.as_char() == '=' && eq.spacing() == Spacing::Alone
            ) {
                return Some((4, ">>>="));
            }
        }
    }
    None
}

fn find_top_level_assignment(tokens: &[TokenTree]) -> Option<(usize, usize, &'static str)> {
    let mut index = 0;
    while index < tokens.len() {
        if let Some((len, operator)) = assignment_operator_at(tokens, index) {
            return Some((index, index + len, operator));
        }
        if matches!(&tokens[index], TokenTree::Punct(p) if p.as_char() == '<')
            && let Some(after_angles) = skip_balanced_angles(tokens, index)
        {
            index = after_angles;
            continue;
        }
        index += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use proc_macro2::{Delimiter, TokenStream, TokenTree};

    use super::*;
    use crate::parse::MacroLang;
    use crate::parse::annotate::annotate_tokens;

    fn tokens(source: &str) -> Vec<TokenTree> {
        TokenStream::from_str(source)
            .expect("test token stream parses")
            .into_iter()
            .collect()
    }

    fn group_at(tokens: &[TokenTree], index: usize) -> &Group {
        match &tokens[index] {
            TokenTree::Group(group) => group,
            _ => unreachable!("expected group at index {index}"),
        }
    }

    #[test]
    fn java_group_roles_classify_calls_params_annotations_lambdas_and_arrays() {
        let stmt = JavaContext::statement();
        let header = JavaContext::control_header();

        let call_tokens = tokens("compute(a, b)");
        assert_eq!(
            stmt.enter_group(
                &call_tokens,
                1,
                group_at(&call_tokens, 1),
                TokenAnnotation::CallOpen,
                &tokens("a, b")
            )
            .role,
            JavaGroupRole::CallArguments
        );

        let method_tokens = tokens("public void run(String a, int b)");
        assert_eq!(
            header
                .enter_group(
                    &method_tokens,
                    3,
                    group_at(&method_tokens, 3),
                    TokenAnnotation::CallOpen,
                    &tokens("String a, int b")
                )
                .role,
            JavaGroupRole::MethodParameters
        );

        let ann_tokens = tokens("@com.example.RequestMapping(path = \"/users\", method = GET)");
        assert_eq!(
            stmt.enter_group(
                &ann_tokens,
                6,
                group_at(&ann_tokens, 6),
                TokenAnnotation::CallOpen,
                &tokens("path = \"/users\", method = GET")
            )
            .role,
            JavaGroupRole::AnnotationArguments
        );

        let lambda_tokens = tokens("(a, b) -> a + b");
        assert_eq!(
            stmt.enter_group(
                &lambda_tokens,
                0,
                group_at(&lambda_tokens, 0),
                TokenAnnotation::Normal,
                &tokens("a, b")
            )
            .role,
            JavaGroupRole::LambdaParameters
        );

        let arr_tokens = tokens("int[] xs = {1, 2, 3}");
        assert_eq!(
            stmt.enter_group(
                &arr_tokens,
                4,
                group_at(&arr_tokens, 4),
                TokenAnnotation::Normal,
                &tokens("1, 2, 3")
            )
            .role,
            JavaGroupRole::ArrayInitializer
        );

        let lone_brace = tokens("{ 1, 2 }");
        assert_eq!(
            stmt.enter_group(
                &lone_brace,
                0,
                group_at(&lone_brace, 0),
                TokenAnnotation::Normal,
                &tokens("1, 2")
            )
            .role,
            JavaGroupRole::UnstructuredBrace
        );

        let for_tokens = tokens("for (int i = 0; i < n; i++)");
        assert_eq!(
            header
                .enter_group(
                    &for_tokens,
                    1,
                    group_at(&for_tokens, 1),
                    TokenAnnotation::Normal,
                    &tokens("int i = 0; i < n; i++")
                )
                .role,
            JavaGroupRole::ForHeader
        );

        // Non-method parenthesized groups inside control headers stay non-method.
        for (src, pos) in [
            ("(x)", 0),
            ("run(x)", 1),
            ("obj.run(x)", 3),
            ("new Foo(x)", 2),
        ] {
            let toks = tokens(src);
            assert_ne!(
                header
                    .enter_group(
                        &toks,
                        pos,
                        group_at(&toks, pos),
                        TokenAnnotation::CallOpen,
                        &tokens("x")
                    )
                    .role,
                JavaGroupRole::MethodParameters,
                "unexpected MethodParameters for {src}"
            );
        }
    }

    #[test]
    fn java_generics_downgrade_comparisons_and_recognize_dot_witnesses() {
        let ctx = JavaContext::statement();
        let header = JavaContext::control_header();

        let cmp = tokens("MAX < LIMIT && FOO > BAR");
        let cmp_ann = annotate_tokens(&cmp, MacroLang::Java);
        assert_eq!(
            ctx.annotate_punctuation(&cmp, &cmp_ann, 1, cmp_ann[1]),
            TokenAnnotation::Normal
        );
        assert!(ctx.match_angle_group(&cmp, &cmp_ann, 1).is_none());

        let witness = tokens("Collections.<String, Integer>emptyMap()");
        let witness_ann = annotate_tokens(&witness, MacroLang::Java);
        assert_eq!(witness_ann[2], TokenAnnotation::GenericOpen);
        let matched = ctx
            .match_angle_group(&witness, &witness_ann, 2)
            .expect("dot type witness should match");
        assert_eq!(matched.close_pos, 6);
        assert!(ctx.type_witness_attaches_to_next(&witness, &witness_ann, 2, 6));

        let ref_witness = tokens("Collections::<String>singletonList");
        let ref_ann = annotate_tokens(&ref_witness, MacroLang::Java);
        assert_eq!(ref_ann[3], TokenAnnotation::GenericOpen);
        let ref_matched = ctx
            .match_angle_group(&ref_witness, &ref_ann, 3)
            .expect("method-reference type witness should match");
        assert_eq!(ref_matched.close_pos, 5);
        assert!(ctx.type_witness_attaches_to_next(&ref_witness, &ref_ann, 3, 5));
        // Fallback double-colon witness check when annotations slice is empty.
        assert!(is_java_type_witness_prefix(&ref_witness, &[], 3));
        assert!(!is_java_type_witness_prefix(&tokens("<T>"), &[], 0));

        // Dot / method-reference type witness attachment boundary cases.
        let end_witness = tokens("Collections.<String>");
        assert!(!type_witness_follower_is_adjacent(&end_witness, 4));
        let spaced_witness = tokens("Collections.<String> emptyMap()");
        assert!(!type_witness_follower_is_adjacent(&spaced_witness, 4));
        let interp_witness = tokens("Collections.<String>$N(name)()");
        assert!(type_witness_follower_is_adjacent(&interp_witness, 4));
        let call_witness = tokens("Collections.<String>()");
        assert!(!type_witness_follower_is_adjacent(&call_witness, 4));

        // Declaration type parameter detection across root, annotated header, and literal failure.
        let leading_tp = tokens("<T> T work()");
        assert!(is_java_declaration_type_params(&leading_tp, 0, true));
        let annotated_tp = tokens("public @Ann(1) <T> T work()");
        assert!(is_java_declaration_type_params(&annotated_tp, 4, true));
        assert!(ctx.spaces_before_generic_open(&annotated_tp, 4));
        let override_tp = tokens("@Override <T> T work()");
        assert!(is_java_declaration_type_params(&override_tp, 2, true));
        assert!(ctx.spaces_before_generic_open(&override_tp, 2));
        let qualified_ann_tp = tokens("@pkg.ann <T> T work()");
        assert!(is_java_annotation_end(&qualified_ann_tp, 3));
        assert!(!is_java_annotation_end(&tokens("1"), 0));
        let default_tp = tokens("default <T> T map()");
        assert!(ctx.spaces_before_generic_open(&default_tp, 1));
        assert!(!ctx.spaces_before_generic_open(&leading_tp, 0));
        let bad_prefix = tokens("1 <T>");
        assert!(!is_java_declaration_type_params(&bad_prefix, 1, true));
        assert!(is_java_method_decl_prefix(
            &tokens("public @pkg.Ann(1) <T>"),
            6
        ));
        assert!(!is_java_method_decl_prefix(&tokens("1 <T>"), 1));

        // Valid and invalid generic opener prefixes (unmatched, $T/$N interpolation, literal).
        let unmatched = tokens("List<String");
        let unmatched_ann = annotate_tokens(&unmatched, MacroLang::Java);
        assert!(!is_valid_java_generic_open(&unmatched, &unmatched_ann, 1));
        let t_interp = tokens("$T(base)<String>");
        let t_interp_ann = annotate_tokens(&t_interp, MacroLang::Java);
        assert!(is_valid_java_generic_open(&t_interp, &t_interp_ann, 3));
        let n_interp = tokens("$N(base)<String>");
        let n_interp_ann = annotate_tokens(&n_interp, MacroLang::Java);
        assert!(is_valid_java_generic_open(&n_interp, &n_interp_ann, 3));
        let lit_prefix = tokens("1<T>");
        let mut lit_ann = vec![TokenAnnotation::Normal; lit_prefix.len()];
        lit_ann[1] = TokenAnnotation::GenericOpen;
        lit_ann[3] = TokenAnnotation::GenericClose;
        assert!(!is_valid_java_generic_open(&lit_prefix, &lit_ann, 1));

        // Generic inner token validation covers arrays, annotations, splices, and rejections.
        for valid in [
            "String[]",
            "@NonNull(\"x\") String",
            "$W String",
            "$for(t in ts) { $T(t) }",
            "$T(a), $N(b)",
            "T extends A & B",
        ] {
            assert!(
                is_valid_java_generic_inner(&tokens(valid)),
                "expected valid generic inner: {valid}"
            );
        }
        for invalid in [
            "123",
            "(a)",
            "{a}",
            "$",
            "$for(x)",
            "$unknown(a)",
            "A && B",
            "A + B",
        ] {
            assert!(
                !is_valid_java_generic_inner(&tokens(invalid)),
                "expected invalid generic inner: {invalid}"
            );
        }

        // Compound assignment matching covers arithmetic, bitwise, and shift operators.
        for (src, op) in [
            ("total += compute(a, b)", "+="),
            ("count -= 1", "-="),
            ("scale *= 2", "*="),
            ("ratio /= 2", "/="),
            ("rem %= 5", "%="),
            ("bits &= mask", "&="),
            ("flags |= mask", "|="),
            ("xor ^= mask", "^="),
            ("bits <<= 2", "<<="),
            ("bits >>= 2", ">>="),
            ("bits >>>= 2", ">>>="),
        ] {
            let matched = ctx
                .match_attached_assignment(&tokens(src))
                .unwrap_or_else(|| panic!("expected compound assignment match for {src}"));
            assert_eq!(matched.operator, op, "operator mismatch for {src}");
        }

        // Non-assignment operators and rejected attached-assignment shapes.
        for non_assign in [
            "= 1",
            "int x =",
            "int x = a $W b",
            "@Ann int x = 1",
            "return x = 1",
            "int x =\n 1",
            "String[] xs = new String[]\n { \"a\" }",
            "String[] xs = new\n String[] { \"a\" }",
            "a == b",
            "a != b",
            "a <= b",
            "a >= b",
            "a << b",
            "a >> b",
            "a >>> b",
        ] {
            assert!(
                ctx.match_attached_assignment(&tokens(non_assign)).is_none(),
                "expected no attached assignment for {non_assign:?}"
            );
        }
        assert!(
            ctx.match_attached_assignment(&tokens("Map<String, Integer> m = build()"))
                .is_some()
        );
        assert!(!is_annotation_before(&tokens("@1.Ann(x)"), 4));
        assert!(
            header
                .match_attached_assignment(&tokens("int x = 1"))
                .is_none()
        );
    }

    #[test]
    fn java_array_initializer_brace_handles_equals_brackets_and_semicolons() {
        let eq_prefix = tokens("int[] xs =");
        let arr = Group::new(Delimiter::Brace, TokenStream::from_str("1, 2, 3").unwrap());
        assert!(is_java_array_initializer_brace(&eq_prefix, &arr));

        let new_prefix = tokens("new int[]");
        assert!(is_java_array_initializer_brace(&new_prefix, &arr));

        let stmt_block = Group::new(
            Delimiter::Brace,
            TokenStream::from_str("return 1;").unwrap(),
        );
        assert!(!is_java_array_initializer_brace(&eq_prefix, &stmt_block));
        assert!(!is_java_array_initializer_brace(&[], &arr));
    }
}
