//! Ruby-owned delimiter, hash/block brace disambiguation, operator/range/colon
//! spacing, and control-flow header classification for `sigil_quote!(Ruby { ... })`.
//!
//! Operates strictly on proc-macro token trees so Ruby syntax-aware grouping
//! (coupled `(...)`, `[...]`, `{...}` with zero trailing commas matching
//! `rubyfmt 0.14.1`, tight flat `{k: v}` hashes vs space-padded `{ |x| ... }` /
//! `{ }` inline blocks vs multiline `{ ... }` brace blocks/lambdas, predicate
//! `ident?` methods, setter `def name=`/`def []=` signatures, spaced `=~`/`!~`
//! vs unary `~`, tight `&.` safe navigation, top-level `::Foo`, beginless
//! `..10`/`...10` ranges, `key: val` / `key: $N(val)` colons, `&:sym`,
//! `-> (x)` stabby lambdas, `and`/`or`/`not` spacing, tight block parameter
//! pipes `|x|` / `|k, v|` / `|x;tmp|`, and `begin`/`def`/`class`/`module`/`do`
//! with `rescue`/`else`/`ensure` and `case`/`when`/`in`/`else` control flow)
//! stays target-owned without leaking Ruby rules into the shared renderer or
//! generic macro walker.

use proc_macro2::{Delimiter, Group, Spacing, TokenTree};

use super::annotate::{TokenAnnotation, has_ternary_colon};
use super::brace_classifier::{BraceKind, has_statement_marker};
use super::util::{
    consume_ident_or_name_interp, consume_ident_or_name_interp_backwards,
    contains_explicit_soft_break, contains_semicolon, ends_with_sigil_directive,
    ends_with_thin_arrow, group_has_explicit_newline, has_blank_line_or_multiline_inline_meta,
    is_comma, is_double_colon_at, is_ellipsis_start, is_fat_arrow_at, is_ident, is_semicolon,
    is_single_equals, is_spans_adjacent, is_thin_arrow_at, strip_trailing_inline_comments,
};
use crate::ir::{
    DelimitedLayout, DelimitedLoopLayout, LayoutEdgesPlan, LayoutForceBreak, LayoutPlan,
    LoopTrailingCommaCap, SingleItemTrailingComma, SingletonCommaPolicy, TrailingCommaPolicy,
};

/// Active Ruby syntactic context threaded through `MacroSpacingPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RubyContext {
    role: RubyGroupRole,
    layout: bool,
}

/// Syntactic role of a Ruby delimited token region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RubyGroupRole {
    Statement,
    CallArguments,
    MethodParameters,
    LambdaParameters,
    ArrayLiteral,
    HashLiteral,
    InlineBlock,
    Subscript,
    Other,
}

/// Control-flow expression keyword attached to an assignment or `return`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RubyAssignableBlockKind {
    Begin,
    Case,
    If,
    Unless,
}

/// Split of a multiline or multi-statement Ruby brace block (`items.map { |x|\n ...\n}`,
/// `inc = -> (x) {\n ...\n}`, `items.each { |x| a = x + 1; puts(a) }`) into its
/// optional opening-line block-parameter header (`|x|`) and body statements.
pub(super) struct RubyBraceBlockSplit<'a> {
    pub(super) header_tokens: &'a [TokenTree],
    pub(super) body_tokens: &'a [TokenTree],
}

const RUBY_BLOCK_HEADER_KEYWORDS: &[&str] = &[
    "begin", "case", "class", "def", "else", "elsif", "ensure", "for", "if", "module", "rescue",
    "unless", "until", "while",
];

const RUBY_BLOCK_START_KEYWORDS: &[&str] = &[
    "begin", "break", "case", "class", "def", "else", "elsif", "end", "ensure", "for", "if",
    "module", "next", "redo", "rescue", "retry", "return", "unless", "until", "when", "while",
];

const RUBY_STATEMENT_HASH_PREFIX_KEYWORDS: &[&str] = &[
    "and", "elsif", "if", "in", "not", "or", "return", "unless", "until", "when", "while", "yield",
];

const RUBY_EXPR_HASH_PREFIX_KEYWORDS: &[&str] = &[
    "and", "case", "elsif", "if", "in", "not", "or", "return", "unless", "until", "when", "while",
    "yield",
];

const RUBY_UNARY_MINUS_KEYWORDS: &[&str] = &[
    "and", "begin", "break", "case", "do", "else", "elsif", "ensure", "if", "in", "next", "not",
    "or", "rescue", "return", "then", "unless", "until", "when", "while", "yield",
];

const RUBY_NON_CALLABLE_KEYWORDS: &[&str] = &["and", "or"];

impl RubyContext {
    pub(super) const fn statement() -> Self {
        Self {
            role: RubyGroupRole::Statement,
            layout: false,
        }
    }

    pub(super) const fn inline_block() -> Self {
        Self {
            role: RubyGroupRole::InlineBlock,
            layout: false,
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
        self.layout && self.role.has_comma_items()
    }

    pub(super) const fn uses_map_entry_colons(self) -> bool {
        matches!(
            self.role,
            RubyGroupRole::HashLiteral
                | RubyGroupRole::CallArguments
                | RubyGroupRole::MethodParameters
                | RubyGroupRole::LambdaParameters
        )
    }

    pub(super) fn annotate_group(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
    ) -> TokenAnnotation {
        if group.delimiter() == Delimiter::Parenthesis && pos > 0 {
            // `rubyfmt 0.14.1` formats stabby lambdas as `-> (x) { ... }`.
            if pos >= 2 && is_thin_arrow_at(tokens, pos - 2) {
                return TokenAnnotation::Normal;
            }
            // Ruby setter definitions `def name=(value)` and `def []=(k, v)`.
            if is_ruby_setter_equals(tokens, pos - 1)
                && is_spans_adjacent(&tokens[pos - 1], &tokens[pos])
            {
                return TokenAnnotation::CallOpen;
            }
            if matches!(
                &tokens[pos - 1],
                TokenTree::Ident(id)
                    if RUBY_NON_CALLABLE_KEYWORDS.contains(&id.to_string().as_str())
            ) {
                return TokenAnnotation::Normal;
            }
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
        }
    }

    pub(super) fn pads_inline_braces(self, group: &Group, inner: &[TokenTree]) -> bool {
        group.delimiter() == Delimiter::Brace
            && self.role == RubyGroupRole::InlineBlock
            && !group_has_explicit_newline(group, inner)
            && !contains_explicit_soft_break(inner)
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

        match ch {
            ':' => {
                // Every `::` in Ruby is tight constant/namespace resolution,
                // including top-level `::Foo` and `::Net::HTTP`.
                if pos > 0 && is_double_colon_at(tokens, pos - 1) {
                    return TokenAnnotation::PathSepComplete;
                }
                // Symbol-to-proc shorthand `&:to_s` / `&:$N(sym)`.
                if is_symbol_to_proc_colon(tokens, pos) {
                    return TokenAnnotation::SymbolColon;
                }
                // Ruby has no `obj:method()` syntax; compact `key:val` is a
                // hash/keyword pair `key: val` (or ternary `a?b:c`).
                if annotation == TokenAnnotation::MethodCallColon {
                    return TokenAnnotation::Normal;
                }
            }
            '=' => {
                // Keep setter `=` tight to its method name (`def name=(value)`,
                // `def self.name=(value)`, `def []=(k, v)`).
                if is_ruby_setter_equals(tokens, pos) {
                    return TokenAnnotation::TightBefore;
                }
            }
            '&' => {
                // Safe navigation `user&.name`, `foo()&.bar`, `foo(x)&.bar`.
                if p.spacing() == Spacing::Joint
                    && matches!(
                        tokens.get(pos + 1),
                        Some(TokenTree::Punct(next)) if next.as_char() == '.'
                    )
                {
                    return TokenAnnotation::TightBefore;
                }
            }
            '~' => {
                // Regex match operators `=~` and `!~` space after `~`, while
                // standalone unary bitwise NOT `~x` stays tight.
                let is_regex_op = pos > 0
                    && matches!(
                        &tokens[pos - 1],
                        TokenTree::Punct(prev)
                            if prev.spacing() == Spacing::Joint
                                && matches!(prev.as_char(), '=' | '!')
                    );
                if is_regex_op {
                    return TokenAnnotation::SpacedBinaryPunct;
                }
                return TokenAnnotation::PrefixOp;
            }
            '.' => {
                // Beginless ranges `..10` / `...10` (`when ..10`, `x = ..10`)
                // keep a separating space before `.`, while `0..5`, `0...5`,
                // `1..-1`, and `(1..)` stay tight.
                if is_beginless_range_start(tokens, pos) {
                    return TokenAnnotation::DotArg;
                }
            }
            '|' => {
                if let Some(pipe_annotation) = classify_ruby_block_pipe(tokens, pos, self.role) {
                    return pipe_annotation;
                }
            }
            ';' => {
                // `rubyfmt 0.14.1` formats block-local variable separators with
                // no surrounding spaces (`|x;tmp|`, `do |x;tmp|`).
                if is_semicolon_inside_block_params(tokens, pos, self.role) {
                    return TokenAnnotation::AssignAdjacent;
                }
            }
            '-' => {
                let is_compound = p.spacing() == Spacing::Joint
                    && matches!(
                        tokens.get(pos + 1),
                        Some(TokenTree::Punct(next)) if matches!(next.as_char(), '-' | '>' | '=')
                    );
                if !is_compound
                    && pos > 0
                    && matches!(
                        &tokens[pos - 1],
                        TokenTree::Ident(id)
                            if RUBY_UNARY_MINUS_KEYWORDS.contains(&id.to_string().as_str())
                    )
                {
                    return TokenAnnotation::PrefixOp;
                }
            }
            _ => {}
        }

        // Binary `-`/`*`/`&` after a brace literal or inline block is never
        // a prefix operator (`items.map { |x| x } - other`).
        if matches!(ch, '-' | '*' | '&')
            && matches!(
                annotation,
                TokenAnnotation::PrefixOp | TokenAnnotation::DashFlag
            )
            && pos > 0
            && matches!(
                &tokens[pos - 1],
                TokenTree::Group(g) if g.delimiter() == Delimiter::Brace
            )
        {
            return TokenAnnotation::Normal;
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
            || contains_explicit_soft_break(inner)
        {
            return None;
        }

        let has_newline = group_has_explicit_newline(group, inner);
        if has_newline
            && (!matches!(
                self.role,
                RubyGroupRole::HashLiteral | RubyGroupRole::ArrayLiteral
            ) || contains_semicolon(inner)
                || has_blank_line_or_multiline_inline_meta(inner))
        {
            return None;
        }

        let force_break = if has_newline {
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

impl RubyGroupRole {
    const fn has_comma_items(self) -> bool {
        matches!(
            self,
            Self::CallArguments
                | Self::MethodParameters
                | Self::LambdaParameters
                | Self::ArrayLiteral
                | Self::HashLiteral
                | Self::Subscript
        )
    }
}

/// Return whether `?` at `pos` is a Ruby predicate method suffix (`x.empty?`,
/// `items.include?(x)`, `defined?(x)`) rather than a ternary `?`.
pub(super) fn is_ruby_predicate_question(tokens: &[TokenTree], pos: usize) -> bool {
    let Some(TokenTree::Punct(p)) = tokens.get(pos) else {
        return false;
    };
    if p.as_char() != '?' || pos == 0 {
        return false;
    }
    if !matches!(&tokens[pos - 1], TokenTree::Ident(_))
        || !is_spans_adjacent(&tokens[pos - 1], &tokens[pos])
    {
        return false;
    }
    let compact_ternary = tokens.get(pos + 1).is_some_and(|next| {
        matches!(next, TokenTree::Ident(_) | TokenTree::Literal(_))
            && is_spans_adjacent(&tokens[pos], next)
            && has_ternary_colon(tokens, pos, false)
    });
    !compact_ternary
}

/// Split a Ruby multiline or multi-statement brace block (`items.map { |x|\n ... }`,
/// `inc = -> (x) {\n ... }`, `items.each { |x| a = x + 1; puts(a) }`) so it
/// renders with real `{ ... }` braces instead of `end`.
pub(super) fn split_ruby_brace_block<'a>(
    prefix_tokens: &[TokenTree],
    group: &Group,
    inner: &'a [TokenTree],
) -> Option<RubyBraceBlockSplit<'a>> {
    if ends_with_sigil_directive(prefix_tokens) {
        return None;
    }
    let effective = strip_trailing_inline_comments(prefix_tokens);
    if effective.is_empty()
        || ends_with_ruby_statement_hash_prefix(effective)
        || is_ruby_block_header(effective)
    {
        return None;
    }

    let (header_tokens, body_tokens) = if is_single_pipe(inner, 0)
        && let Some(close_pipe) = find_closing_block_pipe(inner, 0)
    {
        (&inner[..=close_pipe], &inner[close_pipe + 1..])
    } else {
        (&[][..], inner)
    };

    if group_has_explicit_newline(group, inner)
        || contains_semicolon(body_tokens)
        || has_statement_marker(group)
    {
        Some(RubyBraceBlockSplit {
            header_tokens,
            body_tokens,
        })
    } else {
        None
    }
}

/// Return whether `;` at `pos` is a block-local separator inside a Ruby
/// `do |x; tmp|` parameter list rather than a statement terminator.
pub(super) fn is_ruby_do_param_semicolon(tokens: &[TokenTree], start: usize, pos: usize) -> bool {
    if !tokens.get(pos).is_some_and(is_semicolon) {
        return false;
    }
    for index in (start + 1..pos).rev() {
        if is_single_pipe(tokens, index) && is_ident(&tokens[index - 1], "do") {
            return find_closing_block_pipe(tokens, index).is_some_and(|close| pos < close);
        }
    }
    false
}

/// Return whether a Ruby brace group at statement level is a real `{ ... }`
/// multiline or multi-statement brace block.
pub(super) fn is_ruby_brace_block(prefix_tokens: &[TokenTree], group: &Group) -> bool {
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    split_ruby_brace_block(prefix_tokens, group, &inner).is_some()
}

/// Classify a statement-level `{ ... }` brace group in `sigil_quote!(Ruby { ... })`.
pub(super) fn classify_ruby_brace(
    prefix_tokens: &[TokenTree],
    group: &Group,
    after_tokens: &[TokenTree],
) -> BraceKind {
    if ends_with_sigil_directive(prefix_tokens) {
        return BraceKind::Literal;
    }
    if has_statement_marker(group) {
        return BraceKind::ControlFlow;
    }

    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    let effective = strip_trailing_inline_comments(prefix_tokens);

    // Bare `{ ... }` at statement position (e.g., implicit hash return value).
    if effective.is_empty() {
        return if !contains_semicolon(&inner) && !starts_with_ruby_block_keyword(&inner) {
            BraceKind::Literal
        } else {
            BraceKind::ControlFlow
        };
    }

    // `do [|...|] { ... }` is always an `end`-delimited control-flow block.
    if ends_with_ruby_do_header(effective) {
        return BraceKind::ControlFlow;
    }

    // Hash literals stay literal even across multiple lines (including
    // keyword-keyed hashes like `{class: "btn", for: "email"}`).
    if ends_with_ruby_statement_hash_prefix(effective)
        && !contains_semicolon(&inner)
        && !starts_with_ruby_block_keyword(&inner)
    {
        return BraceKind::Literal;
    }

    // Ruby block-opening headers (`class`, `module`, `def`, `if`, `unless`,
    // `while`, `until`, `for`, `case`, `begin`, or assigned `if`/`unless`/
    // `case`/`begin`).
    if is_ruby_block_header(effective) {
        // Inline brace block or hash literal inside a condition header when
        // another `{` block opener follows on the same line (e.g.
        // `if items.any? { |x| x > 0 } { ... }`, `if {a: 1}.key?(k) { ... }`).
        if !group_has_explicit_newline(group, &inner)
            && !contains_semicolon_outside_block_params(&inner)
            && (inner_starts_with_block_params(&inner)
                || same_line_has_following_brace(group, after_tokens))
        {
            return BraceKind::Literal;
        }
        return BraceKind::ControlFlow;
    }

    // Single-line inline brace blocks (`items.map { |x| x * 2 }`, `items.map {}`,
    // `items.map { |x; tmp| tmp = x }`, `inc = -> (x) { x + 1 }`, `answer = -> { 42 }`).
    if !group_has_explicit_newline(group, &inner)
        && !contains_semicolon_outside_block_params(&inner)
    {
        BraceKind::Literal
    } else {
        BraceKind::ControlFlow
    }
}

/// Return whether a `{ ... }` brace encountered while collecting a Ruby branch
/// condition (`elsif`, `rescue`, etc.) belongs inside the condition expression
/// (`elsif items.any? { |x| x > 0 } { ... }`,
/// `elsif cfg == {host: "localhost"} { ... }`, `elsif {a: 1}.key?(k) { ... }`)
/// rather than opening the branch body.
pub(super) fn is_ruby_branch_condition_brace(
    is_bare_keyword: bool,
    condition_tokens: &[TokenTree],
    group: &Group,
    after_tokens: &[TokenTree],
) -> bool {
    let inner: Vec<TokenTree> = group.stream().into_iter().collect();
    let effective = strip_trailing_inline_comments(condition_tokens);

    if effective.is_empty() {
        return !is_bare_keyword
            && !group_has_explicit_newline(group, &inner)
            && !contains_semicolon(&inner)
            && !starts_with_ruby_block_keyword(&inner)
            && same_line_has_following_brace(group, after_tokens);
    }

    if ends_with_ruby_statement_hash_prefix(effective)
        && !contains_semicolon(&inner)
        && !starts_with_ruby_block_keyword(&inner)
    {
        return true;
    }

    !group_has_explicit_newline(group, &inner)
        && !contains_semicolon_outside_block_params(&inner)
        && (inner_starts_with_block_params(&inner)
            || same_line_has_following_brace(group, after_tokens))
}

/// Return whether a Ruby control-flow header supports chained `rescue`/`else`/`ensure`
/// clauses (`begin`, `def`, `class`, `module`, `do [|...|]`, or `<lhs> = begin`).
pub(super) fn can_have_ruby_rescue_clause(header_tokens: &[TokenTree]) -> bool {
    let effective = strip_trailing_inline_comments(header_tokens);
    let Some(first) = effective.first() else {
        return false;
    };
    if matches!(
        first,
        TokenTree::Ident(id)
            if matches!(id.to_string().as_str(), "begin" | "def" | "class" | "module")
    ) {
        return true;
    }
    if ends_with_ruby_do_header(effective) {
        return true;
    }
    assigned_or_returned_keyword(effective) == Some(RubyAssignableBlockKind::Begin)
}

/// Return whether a Ruby control-flow header opens a `case` block (`case ...`,
/// `case`, `<lhs> = case ...`, or `return case ...`) whose `when`/`in`/`else`
/// clauses should be dedented to the `case` column.
pub(super) fn is_ruby_case_header(header_tokens: &[TokenTree]) -> bool {
    let effective = strip_trailing_inline_comments(header_tokens);
    effective.first().is_some_and(|t| is_ident(t, "case"))
        || assigned_or_returned_keyword(effective) == Some(RubyAssignableBlockKind::Case)
}

fn classify_group_role(
    tokens: &[TokenTree],
    pos: usize,
    group: &Group,
    annotation: TokenAnnotation,
    inner: &[TokenTree],
) -> RubyGroupRole {
    match group.delimiter() {
        Delimiter::None => RubyGroupRole::Other,
        Delimiter::Bracket => {
            if annotation == TokenAnnotation::CallOpen {
                RubyGroupRole::Subscript
            } else {
                RubyGroupRole::ArrayLiteral
            }
        }
        Delimiter::Brace => {
            let prefix = strip_trailing_inline_comments(&tokens[..pos]);
            if prefix.is_empty()
                || ends_with_ruby_expr_hash_prefix(prefix)
                || looks_like_ruby_hash_inner(inner)
            {
                RubyGroupRole::HashLiteral
            } else {
                RubyGroupRole::InlineBlock
            }
        }
        Delimiter::Parenthesis => {
            if is_ruby_method_parameter_group(tokens, pos) {
                RubyGroupRole::MethodParameters
            } else if pos >= 2 && is_thin_arrow_at(tokens, pos - 2) {
                RubyGroupRole::LambdaParameters
            } else if annotation == TokenAnnotation::CallOpen {
                RubyGroupRole::CallArguments
            } else {
                RubyGroupRole::Other
            }
        }
    }
}

/// Recognize Ruby `def` parameter lists:
/// - `def foo(a, b)` / `def self.create(a, b)` / `def $N(name)(a, b)`
/// - `def foo?(a, b)` / `def foo!(a, b)` / `def foo=(a)` / `def self.foo=(a)`
/// - `def [](k)` / `def []=(k, v)` / `def self.[](k)` / `def self.[]=(k, v)`
fn is_ruby_method_parameter_group(tokens: &[TokenTree], pos: usize) -> bool {
    if pos == 0 {
        return false;
    }
    let mut cursor = pos;
    if matches!(
        &tokens[cursor - 1],
        TokenTree::Punct(p) if matches!(p.as_char(), '?' | '!' | '=')
    ) {
        cursor -= 1;
    }
    if cursor == 0 {
        return false;
    }
    if matches!(
        &tokens[cursor - 1],
        TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket && g.stream().is_empty()
    ) {
        cursor -= 1;
    } else {
        let Some(name_start) = consume_ident_or_name_interp_backwards(tokens, cursor) else {
            return false;
        };
        cursor = name_start;
    }
    if cursor >= 2 && matches!(&tokens[cursor - 1], TokenTree::Punct(p) if p.as_char() == '.') {
        let Some(recv_start) = consume_ident_or_name_interp_backwards(tokens, cursor - 1) else {
            return false;
        };
        cursor = recv_start;
    }
    cursor > 0 && is_ident(&tokens[cursor - 1], "def")
}

/// Return whether `=` at `pos` is the setter suffix of a Ruby method definition
/// (`def name=(value)`, `def self.name=(value)`, `def []=(k, v)`).
fn is_ruby_setter_equals(tokens: &[TokenTree], pos: usize) -> bool {
    if pos < 2
        || !is_single_equals(tokens, pos)
        || !is_spans_adjacent(&tokens[pos - 1], &tokens[pos])
    {
        return false;
    }
    let mut cursor = pos;
    if matches!(
        &tokens[cursor - 1],
        TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket && g.stream().is_empty()
    ) {
        cursor -= 1;
    } else {
        let Some(name_start) = consume_ident_or_name_interp_backwards(tokens, cursor) else {
            return false;
        };
        cursor = name_start;
    }
    if cursor >= 2 && matches!(&tokens[cursor - 1], TokenTree::Punct(p) if p.as_char() == '.') {
        let Some(recv_start) = consume_ident_or_name_interp_backwards(tokens, cursor - 1) else {
            return false;
        };
        cursor = recv_start;
    }
    cursor > 0 && is_ident(&tokens[cursor - 1], "def")
}

/// Statement-level hash prefix check (excludes single `|` so `do |x| { ... }`
/// stays `ControlFlow`, and excludes `case` so subjectless `case { ... }` stays
/// `ControlFlow`).
fn ends_with_ruby_statement_hash_prefix(tokens: &[TokenTree]) -> bool {
    let Some(last) = tokens.last() else {
        return false;
    };
    let last_idx = tokens.len() - 1;
    match last {
        TokenTree::Ident(id) => {
            RUBY_STATEMENT_HASH_PREFIX_KEYWORDS.contains(&id.to_string().as_str())
        }
        TokenTree::Punct(p) => match p.as_char() {
            '=' | ',' | ':' | '+' | '-' | '*' | '/' | '%' | '<' | '~' | '^' => true,
            '?' => !is_ruby_predicate_question(tokens, last_idx),
            '!' => !is_ruby_bang_method(tokens, last_idx),
            '>' => !ends_with_thin_arrow(tokens),
            '|' => {
                last_idx > 0
                    && matches!(
                        &tokens[last_idx - 1],
                        TokenTree::Punct(prev)
                            if prev.as_char() == '|' && prev.spacing() == Spacing::Joint
                    )
            }
            '&' => {
                last_idx > 0
                    && matches!(
                        &tokens[last_idx - 1],
                        TokenTree::Punct(prev)
                            if prev.as_char() == '&' && prev.spacing() == Spacing::Joint
                    )
            }
            _ => false,
        },
        _ => false,
    }
}

/// Expression-level hash prefix check used once a `{ ... }` group is already
/// known not to be an `end`-delimited control-flow block (includes single `|`
/// for `{ |x| {val: x} }`, single `&`, and `case {a: 1}`).
fn ends_with_ruby_expr_hash_prefix(tokens: &[TokenTree]) -> bool {
    let Some(last) = tokens.last() else {
        return false;
    };
    let last_idx = tokens.len() - 1;
    match last {
        TokenTree::Ident(id) => RUBY_EXPR_HASH_PREFIX_KEYWORDS.contains(&id.to_string().as_str()),
        TokenTree::Punct(p) => match p.as_char() {
            '=' | ',' | ':' | '+' | '-' | '*' | '/' | '%' | '<' | '~' | '^' | '|' | '&' => true,
            '?' => !is_ruby_predicate_question(tokens, last_idx),
            '!' => !is_ruby_bang_method(tokens, last_idx),
            '>' => !ends_with_thin_arrow(tokens),
            _ => false,
        },
        _ => false,
    }
}

fn is_ruby_bang_method(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0
        && matches!(&tokens[pos - 1], TokenTree::Ident(_))
        && is_spans_adjacent(&tokens[pos - 1], &tokens[pos])
}

/// Return whether `tokens[pos]` starts a Ruby hash keyword key (`key: val`),
/// distinguishing `{class: "btn"}` from a block starting with `class Foo`.
fn is_hash_keyword_key_at(tokens: &[TokenTree], pos: usize) -> bool {
    matches!(tokens.get(pos), Some(TokenTree::Ident(_)))
        && matches!(
            tokens.get(pos + 1),
            Some(TokenTree::Punct(colon))
                if colon.as_char() == ':' && !is_double_colon_at(tokens, pos + 1)
        )
}

/// Return whether the interior of a non-control-flow `{ ... }` brace clearly
/// uses hash-literal syntax (`key: val` or `k => v` without leading `|...|`).
fn looks_like_ruby_hash_inner(inner: &[TokenTree]) -> bool {
    if inner.is_empty() || inner_starts_with_block_params(inner) || contains_semicolon(inner) {
        return false;
    }
    if is_hash_keyword_key_at(inner, 0) {
        return true;
    }
    (0..inner.len()).any(|index| is_fat_arrow_at(inner, index))
}

fn starts_with_ruby_block_keyword(inner: &[TokenTree]) -> bool {
    if is_hash_keyword_key_at(inner, 0) {
        return false;
    }
    matches!(
        inner.first(),
        Some(TokenTree::Ident(id))
            if RUBY_BLOCK_START_KEYWORDS.contains(&id.to_string().as_str())
    )
}

fn is_ruby_block_header(effective: &[TokenTree]) -> bool {
    if matches!(
        effective.first(),
        Some(TokenTree::Ident(id))
            if RUBY_BLOCK_HEADER_KEYWORDS.contains(&id.to_string().as_str())
    ) {
        return true;
    }
    if ends_with_ruby_do_header(effective) {
        return true;
    }
    assigned_or_returned_keyword(effective).is_some()
}

fn assigned_or_returned_keyword(tokens: &[TokenTree]) -> Option<RubyAssignableBlockKind> {
    if tokens.len() >= 2 && is_ident(&tokens[0], "return") {
        return match &tokens[1] {
            TokenTree::Ident(id) => match id.to_string().as_str() {
                "case" => Some(RubyAssignableBlockKind::Case),
                "begin" => Some(RubyAssignableBlockKind::Begin),
                _ => None,
            },
            _ => None,
        };
    }
    for index in 0..tokens.len() {
        let is_assign_eq = is_single_equals(tokens, index)
            || (matches!(&tokens[index], TokenTree::Punct(p) if p.as_char() == '=')
                && index >= 2
                && matches!(
                    (&tokens[index - 2], &tokens[index - 1]),
                    (TokenTree::Punct(a), TokenTree::Punct(b))
                        if a.spacing() == Spacing::Joint
                            && b.spacing() == Spacing::Joint
                            && ((a.as_char() == '|' && b.as_char() == '|')
                                || (a.as_char() == '&' && b.as_char() == '&'))
                ));
        if is_assign_eq {
            if let Some(TokenTree::Ident(id)) = tokens.get(index + 1) {
                return match id.to_string().as_str() {
                    "begin" => Some(RubyAssignableBlockKind::Begin),
                    "case" => Some(RubyAssignableBlockKind::Case),
                    "if" => Some(RubyAssignableBlockKind::If),
                    "unless" => Some(RubyAssignableBlockKind::Unless),
                    _ => None,
                };
            }
            break;
        }
    }
    None
}

fn ends_with_ruby_do_header(tokens: &[TokenTree]) -> bool {
    if tokens.last().is_some_and(|t| is_ident(t, "do")) {
        return true;
    }
    if tokens.len() >= 4 && is_single_pipe(tokens, tokens.len() - 1) {
        for index in (0..tokens.len() - 2).rev() {
            if is_single_pipe(tokens, index) {
                return index > 0 && is_ident(&tokens[index - 1], "do");
            }
        }
    }
    false
}

fn inner_starts_with_block_params(inner: &[TokenTree]) -> bool {
    is_single_pipe(inner, 0) && find_closing_block_pipe(inner, 0).is_some()
}

fn contains_semicolon_outside_block_params(inner: &[TokenTree]) -> bool {
    let body_start = if is_single_pipe(inner, 0)
        && let Some(close) = find_closing_block_pipe(inner, 0)
    {
        close + 1
    } else {
        0
    };
    contains_semicolon(&inner[body_start..])
}

fn same_line_has_following_brace(group: &Group, after_tokens: &[TokenTree]) -> bool {
    let end_line = group.span().end().line;
    for token in after_tokens {
        if token.span().start().line > end_line || is_semicolon(token) {
            return false;
        }
        if matches!(
            token,
            TokenTree::Ident(id)
                if matches!(id.to_string().as_str(), "elsif" | "else" | "rescue" | "ensure")
        ) {
            return false;
        }
        if matches!(token, TokenTree::Group(g) if g.delimiter() == Delimiter::Brace) {
            return true;
        }
    }
    false
}

fn is_single_pipe(tokens: &[TokenTree], pos: usize) -> bool {
    let Some(TokenTree::Punct(p)) = tokens.get(pos) else {
        return false;
    };
    if p.as_char() != '|' {
        return false;
    }
    if p.spacing() == Spacing::Joint
        && matches!(
            tokens.get(pos + 1),
            Some(TokenTree::Punct(next)) if matches!(next.as_char(), '|' | '=')
        )
    {
        return false;
    }
    if pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Punct(prev) if prev.as_char() == '|' && prev.spacing() == Spacing::Joint
        )
    {
        return false;
    }
    true
}

/// Find the closing `|` of a Ruby block parameter list (`|x|`, `|k, v|`,
/// `|x; tmp|`, `|x; tmp1, tmp2|`). Any `;` inside must only introduce
/// comma-separated block-local identifiers before the closing `|`.
fn find_closing_block_pipe(tokens: &[TokenTree], open_pos: usize) -> Option<usize> {
    let mut index = open_pos + 1;
    let mut in_block_locals = false;
    while index < tokens.len() {
        if is_single_pipe(tokens, index) {
            return (index > open_pos + 1).then_some(index);
        }
        if is_semicolon(&tokens[index]) {
            if in_block_locals {
                return None;
            }
            in_block_locals = true;
            index += 1;
            continue;
        }
        if in_block_locals {
            if is_comma(&tokens[index]) {
                index += 1;
            } else {
                index = consume_ident_or_name_interp(tokens, index)?;
            }
            continue;
        }
        index += 1;
    }
    None
}

fn find_block_pipe_span_containing(
    tokens: &[TokenTree],
    pos: usize,
    role: RubyGroupRole,
) -> Option<(usize, usize)> {
    if role == RubyGroupRole::InlineBlock
        && is_single_pipe(tokens, 0)
        && let Some(close) = find_closing_block_pipe(tokens, 0)
        && pos <= close
    {
        return Some((0, close));
    }

    for (index, token) in tokens.iter().enumerate() {
        if is_ident(token, "do")
            && is_single_pipe(tokens, index + 1)
            && let Some(close) = find_closing_block_pipe(tokens, index + 1)
            && pos > index
            && pos <= close
        {
            return Some((index + 1, close));
        }
    }

    None
}

fn classify_ruby_block_pipe(
    tokens: &[TokenTree],
    pos: usize,
    role: RubyGroupRole,
) -> Option<TokenAnnotation> {
    let (open, close) = find_block_pipe_span_containing(tokens, pos, role)?;
    if pos == open {
        Some(TokenAnnotation::ClosurePipeOpen)
    } else if pos == close {
        Some(TokenAnnotation::ClosurePipeClose)
    } else {
        None
    }
}

fn is_semicolon_inside_block_params(tokens: &[TokenTree], pos: usize, role: RubyGroupRole) -> bool {
    find_block_pipe_span_containing(tokens, pos, role)
        .is_some_and(|(open, close)| pos > open && pos < close)
}

fn is_symbol_to_proc_colon(tokens: &[TokenTree], pos: usize) -> bool {
    let Some(TokenTree::Punct(colon)) = tokens.get(pos) else {
        return false;
    };
    if colon.as_char() != ':' || pos == 0 || pos + 1 >= tokens.len() {
        return false;
    }
    let prev_is_joint_amp = matches!(
        &tokens[pos - 1],
        TokenTree::Punct(amp) if amp.as_char() == '&' && amp.spacing() == Spacing::Joint
    );
    if !prev_is_joint_amp || !is_spans_adjacent(&tokens[pos], &tokens[pos + 1]) {
        return false;
    }
    matches!(&tokens[pos + 1], TokenTree::Ident(_))
        || (colon.spacing() == Spacing::Joint
            && matches!(&tokens[pos + 1], TokenTree::Punct(p) if p.as_char() == '$')
            && tokens.get(pos + 2).is_some_and(|t| is_ident(t, "N")))
}

fn is_beginless_range_start(tokens: &[TokenTree], pos: usize) -> bool {
    let Some(TokenTree::Punct(p)) = tokens.get(pos) else {
        return false;
    };
    if p.as_char() != '.' || p.spacing() != Spacing::Joint {
        return false;
    }
    let prev_is_joint_dot = pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Punct(prev) if prev.as_char() == '.' && prev.spacing() == Spacing::Joint
        );
    if prev_is_joint_dot {
        return false;
    }
    let next_is_dot = matches!(
        tokens.get(pos + 1),
        Some(TokenTree::Punct(next)) if next.as_char() == '.'
    );
    if !next_is_dot {
        return false;
    }
    let range_len = if is_ellipsis_start(tokens, pos) { 3 } else { 2 };
    let has_rhs_bound = tokens
        .get(pos + range_len)
        .is_some_and(|after| is_spans_adjacent(&tokens[pos + range_len - 1], after));
    if !has_rhs_bound {
        return false;
    }
    if pos == 0 || !is_spans_adjacent(&tokens[pos - 1], &tokens[pos]) {
        return true;
    }
    !matches!(
        &tokens[pos - 1],
        TokenTree::Ident(_) | TokenTree::Literal(_) | TokenTree::Group(_)
    )
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use proc_macro2::{Delimiter, Group, TokenStream, TokenTree};

    use super::*;
    use crate::parse::{MacroLang, parse_input};

    fn tokens(source: &str) -> Vec<TokenTree> {
        TokenStream::from_str(source)
            .expect("test token stream parses")
            .into_iter()
            .collect()
    }

    fn role_at(source: &str, pos: usize, ann: TokenAnnotation) -> RubyGroupRole {
        let toks = tokens(source);
        let TokenTree::Group(group) = &toks[pos] else {
            panic!("expected group at {pos}");
        };
        let inner: Vec<TokenTree> = group.stream().into_iter().collect();
        RubyContext::statement()
            .enter_group(&toks, pos, group, ann, &inner)
            .role
    }

    #[test]
    fn ruby_group_roles_distinguish_hashes_blocks_calls_params_and_arrays() {
        assert_eq!(
            role_at("x = { host: 1 }", 2, TokenAnnotation::Normal),
            RubyGroupRole::HashLiteral
        );
        assert_eq!(
            role_at("items.map { |x| x * 2 }", 3, TokenAnnotation::Normal),
            RubyGroupRole::InlineBlock
        );
        assert_eq!(
            role_at("items.any? { |x| x > 0 }", 4, TokenAnnotation::Normal),
            RubyGroupRole::InlineBlock
        );
        assert_eq!(
            role_at("items.sort! { |a, b| a <=> b }", 4, TokenAnnotation::Normal),
            RubyGroupRole::InlineBlock
        );
        assert_eq!(
            role_at("inc = -> (x) { x + 1 }", 4, TokenAnnotation::Normal),
            RubyGroupRole::LambdaParameters
        );
        assert_eq!(
            role_at("def self.include?(x)", 5, TokenAnnotation::CallOpen),
            RubyGroupRole::MethodParameters
        );
        assert_eq!(
            role_at("def name=(value)", 3, TokenAnnotation::CallOpen),
            RubyGroupRole::MethodParameters
        );
        assert_eq!(
            role_at("def []=(k, v)", 3, TokenAnnotation::CallOpen),
            RubyGroupRole::MethodParameters
        );
        assert_eq!(
            role_at("def [](k)", 2, TokenAnnotation::CallOpen),
            RubyGroupRole::MethodParameters
        );
        assert_eq!(
            role_at("foo(**{ a: 1 })", 1, TokenAnnotation::CallOpen),
            RubyGroupRole::CallArguments
        );
        assert_eq!(
            role_at("**{ a: 1 }", 2, TokenAnnotation::Normal),
            RubyGroupRole::HashLiteral
        );
        assert_eq!(
            role_at("!{ a: 1 }", 1, TokenAnnotation::Normal),
            RubyGroupRole::HashLiteral
        );
        assert_eq!(
            role_at("if { a: 1 }", 1, TokenAnnotation::Normal),
            RubyGroupRole::HashLiteral
        );
        assert_eq!(
            role_at("(x + 1)", 0, TokenAnnotation::Normal),
            RubyGroupRole::Other
        );
        let none_group = Group::new(Delimiter::None, TokenStream::new());
        assert_eq!(
            RubyContext::statement()
                .enter_group(&[], 0, &none_group, TokenAnnotation::Normal, &[])
                .role,
            RubyGroupRole::Other
        );
    }

    #[test]
    fn ruby_helpers_cover_boundary_and_edge_cases() {
        let ctx = RubyContext::statement();
        let ident = tokens("ident");
        assert_eq!(
            ctx.annotate_punctuation(&ident, &[], 0, TokenAnnotation::Normal),
            TokenAnnotation::Normal
        );
        assert!(!is_ruby_predicate_question(&ident, 0));
        assert!(!is_ruby_predicate_question(&tokens("?"), 0));
        assert!(!is_symbol_to_proc_colon(&ident, 0));
        assert!(!is_beginless_range_start(&ident, 0));
        assert!(!is_beginless_range_start(&tokens("a.b"), 1));
        assert!(!is_beginless_range_start(&tokens("1.."), 1));
        assert!(!can_have_ruby_rescue_clause(&[]));
        assert!(!ends_with_ruby_statement_hash_prefix(&[]));
        assert!(!ends_with_ruby_expr_hash_prefix(&[]));
        assert!(!ends_with_ruby_statement_hash_prefix(&tokens("items.map")));
        assert!(!ends_with_ruby_expr_hash_prefix(&tokens("items.map")));
        assert!(!is_ruby_method_parameter_group(&tokens("(x)"), 0));
        assert!(!is_ruby_method_parameter_group(&tokens("=(x)"), 1));
        assert!(!is_ruby_method_parameter_group(&tokens("1.foo(x)"), 3));
        assert!(!is_ruby_setter_equals(&tokens("1.foo="), 3));
        assert!(!is_ruby_setter_equals(&tokens("= 1"), 0));
        assert!(find_closing_block_pipe(&tokens("|x; tmp|"), 0).is_some());
        assert!(find_closing_block_pipe(&tokens("|x; tmp1, tmp2|"), 0).is_some());
        assert!(find_closing_block_pipe(&tokens("|a; x = 1|"), 0).is_none());
        assert!(find_closing_block_pipe(&tokens("|a; b; c|"), 0).is_none());
        assert!(find_closing_block_pipe(&tokens("|a"), 0).is_none());
        assert!(
            classify_ruby_block_pipe(&tokens("items.each do |a"), 3, RubyGroupRole::Statement)
                .is_none()
        );
        assert!(
            classify_ruby_block_pipe(&tokens("|x; tmp|"), 1, RubyGroupRole::InlineBlock).is_none()
        );

        let sigil_prefix = tokens("$if(cond)");
        let brace = Group::new(Delimiter::Brace, TokenStream::from_str("a").unwrap());
        assert!(matches!(
            classify_ruby_brace(&sigil_prefix, &brace, &[]),
            BraceKind::Literal
        ));
        assert!(split_ruby_brace_block(&sigil_prefix, &brace, &tokens("a")).is_none());
        let stmt_marker_brace = Group::new(
            Delimiter::Brace,
            TokenStream::from_str("$C_each(items)").unwrap(),
        );
        assert!(matches!(
            classify_ruby_brace(&[], &stmt_marker_brace, &[]),
            BraceKind::ControlFlow
        ));
        let block_kw_brace = Group::new(
            Delimiter::Brace,
            TokenStream::from_str("if ok { 1 }").unwrap(),
        );
        assert!(matches!(
            classify_ruby_brace(&[], &block_kw_brace, &[]),
            BraceKind::ControlFlow
        ));
        let semi_brace = Group::new(Delimiter::Brace, TokenStream::from_str("a; b").unwrap());
        assert!(matches!(
            classify_ruby_brace(&tokens("items.map"), &semi_brace, &[]),
            BraceKind::ControlFlow
        ));
        assert!(same_line_has_following_brace(&brace, &tokens("{ body }")));
        assert!(!same_line_has_following_brace(
            &brace,
            &tokens("; { body }")
        ));

        assert_eq!(
            assigned_or_returned_keyword(&tokens("return case x")),
            Some(RubyAssignableBlockKind::Case)
        );
        assert_eq!(
            assigned_or_returned_keyword(&tokens("return begin")),
            Some(RubyAssignableBlockKind::Begin)
        );
        assert_eq!(assigned_or_returned_keyword(&tokens("return value")), None);
        assert_eq!(assigned_or_returned_keyword(&tokens("return 1")), None);
        assert_eq!(
            assigned_or_returned_keyword(&tokens("x ||= begin")),
            Some(RubyAssignableBlockKind::Begin)
        );
        assert_eq!(
            assigned_or_returned_keyword(&tokens("x &&= if ok")),
            Some(RubyAssignableBlockKind::If)
        );
        assert_eq!(
            assigned_or_returned_keyword(&tokens("x = unless ok")),
            Some(RubyAssignableBlockKind::Unless)
        );
    }

    #[test]
    fn ruby_control_flow_and_group_errors_accumulate_all_diagnostics() {
        let rescue_missing_brace: TokenStream = "Ruby {
            begin {
                a = $L(let)
            } rescue StandardError => $N(struct)
        }"
        .parse()
        .unwrap();
        let error = parse_input(rescue_missing_brace).err().unwrap();
        let messages: Vec<String> = error.into_iter().map(|err| err.to_string()).collect();
        assert_eq!(messages.len(), 2, "{messages:?}");
        assert!(
            messages[0].contains("invalid $L expression"),
            "{messages:?}"
        );
        assert!(
            messages[1].contains("expected `{` after `rescue`/`ensure`"),
            "{messages:?}"
        );

        let chained_errors: TokenStream = "Ruby {
            def run {
                x = { host: $S(let), port: $N(struct) }
            } rescue $N(enum) => e {
                handle($L(fn))
            } ensure {
                cleanup($S(type))
            }
        }"
        .parse()
        .unwrap();
        let error = parse_input(chained_errors).err().unwrap();
        assert_eq!(error.into_iter().count(), 5);

        let brace_block_errors: TokenStream = "Ruby {
            $N(let).map { |$N(struct)|
                $L(enum)
            }
        }"
        .parse()
        .unwrap();
        let error = parse_input(brace_block_errors).err().unwrap();
        assert_eq!(error.into_iter().count(), 3);
    }

    #[test]
    fn ruby_macro_lang_helper_identifies_ruby() {
        assert!(MacroLang::Ruby.is_ruby());
        assert!(!MacroLang::Lua.is_ruby());
    }
}
