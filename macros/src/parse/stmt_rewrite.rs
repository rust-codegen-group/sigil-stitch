use crate::ir::{
    ConditionalBranch, FormattedCode, LayoutPlan, MetaIf, OcamlAttachedRhsKindPlan, QuoteArg,
    Statement, StringValue,
};

use super::MacroLang;

/// Post-parse rewrite pass that injects Indent/Dedent around language-specific
/// structural patterns (Haskell guards, OCaml let-body continuations).
pub(super) fn rewrite_statements(stmts: Vec<Statement>, lang: MacroLang) -> Vec<Statement> {
    match lang {
        MacroLang::Haskell => rewrite_haskell(stmts),
        MacroLang::OCaml => rewrite_ocaml(stmts),
        _ => stmts,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SwitchLabelIndentMode {
    /// C (`clang-format` `IndentCaseLabels: false`) and Swift (`indentSwitchCaseLabels: false`):
    /// dedent `case`/`default` labels to the `switch` column.
    DedentLabels,
    /// C# (`CSharpier 1.4.3`): keep `case`/`default` labels at `+1x` and indent
    /// case body statements to `+2x`.
    IndentCaseBodies,
}

fn rewrite_meta_if_bodies(
    meta_if: MetaIf,
    mut rewrite: impl FnMut(Vec<Statement>) -> Vec<Statement>,
) -> MetaIf {
    MetaIf {
        first: ConditionalBranch {
            condition: meta_if.first.condition,
            body: rewrite(meta_if.first.body),
        },
        else_if: meta_if
            .else_if
            .into_iter()
            .map(|branch| ConditionalBranch {
                condition: branch.condition,
                body: rewrite(branch.body),
            })
            .collect(),
        otherwise: meta_if.otherwise.map(rewrite),
    }
}

fn is_c_case_label_format(format: &str) -> bool {
    ((format.starts_with("case ") || format.starts_with("case(")) && format.contains(':'))
        || format.starts_with("default:")
}

fn is_swift_case_label_format(format: &str) -> bool {
    is_c_case_label_format(format) || format.starts_with("@unknown default:")
}

fn is_ruby_case_label_format(format: &str) -> bool {
    format == "else"
        || format.starts_with("else ")
        || format.starts_with("else%L")
        || format.starts_with("when ")
        || format.starts_with("in ")
}

fn is_switch_case_or_default(stmt: &Statement, is_label: fn(&str) -> bool) -> bool {
    match stmt {
        Statement::Line(formatted) | Statement::Terminated(formatted) => {
            is_label(formatted.format())
        }
        Statement::ControlFlow { branches, .. } => branches
            .first()
            .is_some_and(|branch| is_label(branch.condition.format())),
        _ => false,
    }
}

fn body_starts_with_switch_case(stmts: &[Statement], is_label: fn(&str) -> bool) -> bool {
    let mut k = 0;
    while k < stmts.len() && matches!(stmts[k], Statement::Comment(_)) {
        k += 1;
    }
    k < stmts.len() && is_switch_case_or_meta_case(&stmts[k], is_label)
}

fn is_switch_case_or_meta_case(stmt: &Statement, is_label: fn(&str) -> bool) -> bool {
    if is_switch_case_or_default(stmt, is_label) {
        return true;
    }
    match stmt {
        Statement::MetaFor { body, .. } => body_starts_with_switch_case(body, is_label),
        Statement::MetaIf(meta_if) => {
            body_starts_with_switch_case(&meta_if.first.body, is_label)
                || meta_if
                    .else_if
                    .iter()
                    .any(|branch| body_starts_with_switch_case(&branch.body, is_label))
                || meta_if
                    .otherwise
                    .as_deref()
                    .is_some_and(|body| body_starts_with_switch_case(body, is_label))
        }
        _ => false,
    }
}

fn starts_switch_case_run(stmts: &[Statement], start: usize, is_label: fn(&str) -> bool) -> bool {
    if is_switch_case_or_default(&stmts[start], is_label) {
        return true;
    }
    if !matches!(stmts[start], Statement::Comment(_)) {
        return false;
    }
    let mut k = start + 1;
    while k < stmts.len() && matches!(stmts[k], Statement::Comment(_)) {
        k += 1;
    }
    k < stmts.len() && is_switch_case_or_meta_case(&stmts[k], is_label)
}

fn rewrite_switch_body(
    stmts: Vec<Statement>,
    is_label: fn(&str) -> bool,
    mode: SwitchLabelIndentMode,
) -> Vec<Statement> {
    let is_label_slot: Vec<bool> = (0..stmts.len())
        .map(|i| {
            starts_switch_case_run(&stmts, i, is_label)
                || (mode == SwitchLabelIndentMode::IndentCaseBodies
                    && is_switch_case_or_meta_case(&stmts[i], is_label))
        })
        .collect();
    let rewritten: Vec<Statement> = stmts
        .into_iter()
        .map(|stmt| match stmt {
            Statement::MetaIf(meta_if) => {
                Statement::MetaIf(rewrite_meta_if_bodies(meta_if, |body| {
                    rewrite_switch_body(body, is_label, mode)
                }))
            }
            Statement::MetaFor {
                pat,
                iter_expr,
                separator,
                body,
            } => Statement::MetaFor {
                pat,
                iter_expr,
                separator,
                body: rewrite_switch_body(body, is_label, mode),
            },
            other => other,
        })
        .collect();

    let mut out = Vec::with_capacity(rewritten.len() + 8);
    match mode {
        SwitchLabelIndentMode::DedentLabels => {
            let mut dedented = false;
            for (stmt, want_dedent) in rewritten.into_iter().zip(is_label_slot) {
                if want_dedent && !dedented {
                    out.push(Statement::Dedent);
                    dedented = true;
                } else if !want_dedent && dedented {
                    out.push(Statement::Indent);
                    dedented = false;
                }
                out.push(stmt);
            }
            if dedented {
                out.push(Statement::Indent);
            }
        }
        SwitchLabelIndentMode::IndentCaseBodies => {
            let mut seen_label = false;
            let mut indented = false;
            for (stmt, unindented) in rewritten.into_iter().zip(is_label_slot) {
                if unindented {
                    if indented {
                        out.push(Statement::Dedent);
                        indented = false;
                    }
                    seen_label = true;
                    out.push(stmt);
                    continue;
                }
                if seen_label && !indented {
                    out.push(Statement::Indent);
                    indented = true;
                }
                out.push(stmt);
            }
            if indented {
                out.push(Statement::Dedent);
            }
        }
    }

    out
}

/// C (`clang-format` `IndentCaseLabels: false`): dedent `case ...:` / `default:`
/// labels (including single-line terminated `case 1: return 1;`, immediately
/// attached leading comments before `case`/`default` or case-emitting
/// `$for`/`$if` blocks, stacked fallthrough labels, and braced `case N: { ... }`
/// blocks) to the `switch` indent level while keeping case body statements
/// indented one level deeper.
pub(super) fn rewrite_c_switch_body(stmts: Vec<Statement>) -> Vec<Statement> {
    rewrite_switch_body(
        stmts,
        is_c_case_label_format,
        SwitchLabelIndentMode::DedentLabels,
    )
}

/// Swift (`swift format` `indentSwitchCaseLabels: false`): dedent `case ...:`,
/// `default:`, and `@unknown default:` labels (and immediately attached leading
/// comments or case-emitting `$for`/`$if` blocks) to the `switch` indent level.
pub(super) fn rewrite_swift_switch_body(stmts: Vec<Statement>) -> Vec<Statement> {
    rewrite_switch_body(
        stmts,
        is_swift_case_label_format,
        SwitchLabelIndentMode::DedentLabels,
    )
}

/// Ruby (`rubyfmt 0.14.1`): dedent `when ...`, `in ...`, and `else` clauses
/// (and immediately attached leading comments or clause-emitting `$for`/`$if`
/// blocks) to the `case` indent level while keeping clause bodies indented one
/// level deeper.
pub(super) fn rewrite_ruby_case_body(stmts: Vec<Statement>) -> Vec<Statement> {
    rewrite_switch_body(
        stmts,
        is_ruby_case_label_format,
        SwitchLabelIndentMode::DedentLabels,
    )
}

/// C# (`CSharpier 1.4.3`): keep `case ...:` / `default:` labels (and leading
/// comments or braced `case N: { ... }` blocks) at `+1x` inside `switch`, while
/// indenting non-label case body statements one level deeper (`+2x`).
pub(super) fn rewrite_csharp_switch_body(stmts: Vec<Statement>) -> Vec<Statement> {
    rewrite_switch_body(
        stmts,
        is_c_case_label_format,
        SwitchLabelIndentMode::IndentCaseBodies,
    )
}

/// PHP (`mago 1.74.1`): keep `case ...:` / `default:` labels (and leading
/// comments) at `+1x` inside `switch`, while indenting case body statements one
/// level deeper (`+2x`). PHP 8 `match` expressions have no `case:`/`default:`
/// labels and are handled separately.
pub(super) fn rewrite_php_switch_body(stmts: Vec<Statement>) -> Vec<Statement> {
    rewrite_switch_body(
        stmts,
        is_c_case_label_format,
        SwitchLabelIndentMode::IndentCaseBodies,
    )
}

/// Dart (`dart format`): keep `case ...:` and `default:` labels at the `switch`
/// body's `+1x` indent level and indent each case's body statements one level
/// deeper (`+2x`). Dart 3 `switch` expressions (`pattern => expr,`) have no
/// `case:`/`default:` labels and remain untouched.
pub(super) fn rewrite_dart_switch_body(stmts: Vec<Statement>) -> Vec<Statement> {
    let is_label: Vec<bool> = (0..stmts.len())
        .map(|i| starts_switch_case_run(&stmts, i, is_c_case_label_format))
        .collect();
    let is_meta_case: Vec<bool> = (0..stmts.len())
        .map(|i| !is_label[i] && is_switch_case_or_meta_case(&stmts[i], is_c_case_label_format))
        .collect();
    let rewritten: Vec<Statement> = stmts
        .into_iter()
        .map(|stmt| match stmt {
            Statement::MetaIf(meta_if) => {
                Statement::MetaIf(rewrite_meta_if_bodies(meta_if, rewrite_dart_switch_body))
            }
            Statement::MetaFor {
                pat,
                iter_expr,
                separator,
                body,
            } => Statement::MetaFor {
                pat,
                iter_expr,
                separator,
                body: rewrite_dart_switch_body(body),
            },
            other => other,
        })
        .collect();

    let mut out = Vec::with_capacity(rewritten.len() + 8);
    let mut seen_label = false;
    let mut in_case_body = false;
    for ((stmt, is_case_label), meta_case) in rewritten.into_iter().zip(is_label).zip(is_meta_case)
    {
        if is_case_label {
            if in_case_body {
                out.push(Statement::Dedent);
                in_case_body = false;
            }
            seen_label = true;
            out.push(stmt);
        } else if meta_case {
            if in_case_body {
                out.push(Statement::Dedent);
                in_case_body = false;
            }
            seen_label = false;
            out.push(stmt);
        } else if matches!(stmt, Statement::BlankLine) {
            out.push(stmt);
        } else {
            if seen_label && !in_case_body {
                out.push(Statement::Indent);
                in_case_body = true;
            }
            out.push(stmt);
        }
    }
    if in_case_body {
        out.push(Statement::Dedent);
    }

    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShellCaseLineKind {
    PatternOnly,
    SingleLineArm,
    TerminatesArm,
    Body,
}

fn shell_case_line_text(formatted: &FormattedCode) -> &str {
    let trailing_comments = formatted
        .args()
        .iter()
        .rev()
        .take_while(|arg| matches!(arg, QuoteArg::LineSuffixComment { .. }))
        .count();
    let mut format = formatted.format();
    for _ in 0..trailing_comments {
        if let Some(stripped) = format.strip_suffix("%L") {
            format = stripped;
        }
    }
    let trimmed = format.trim();
    let non_comment_args = &formatted.args()[..formatted.args().len() - trailing_comments];
    if trimmed == "%L"
        && let [QuoteArg::Literal(StringValue::Literal(text))] = non_comment_args
    {
        return text.trim();
    }
    trimmed
}

fn ends_with_shell_case_terminator(text: &str) -> bool {
    text.ends_with(";;") || text.ends_with(";&") || text.ends_with(";;&") || text.ends_with(";|")
}

fn classify_shell_case_line(
    formatted: &FormattedCode,
    expecting_pattern: bool,
) -> ShellCaseLineKind {
    let text = shell_case_line_text(formatted);
    if matches!(text, ";;" | ";&" | ";;&" | ";|") {
        return ShellCaseLineKind::TerminatesArm;
    }
    if ends_with_shell_case_terminator(text) {
        if !expecting_pattern {
            return ShellCaseLineKind::TerminatesArm;
        }
        let before_term = text
            .trim_end_matches(";;&")
            .trim_end_matches(";;")
            .trim_end_matches(";&")
            .trim_end_matches(";|")
            .trim();
        if before_term.contains(')') {
            return ShellCaseLineKind::SingleLineArm;
        }
        return ShellCaseLineKind::TerminatesArm;
    }
    if (text.starts_with('(') && text.ends_with(')'))
        || (text.ends_with(')') && !text.contains('('))
    {
        return ShellCaseLineKind::PatternOnly;
    }
    ShellCaseLineKind::Body
}

fn shell_case_comment_precedes_pattern(stmts: &[Statement], start: usize) -> bool {
    let mut k = start + 1;
    while k < stmts.len() && matches!(stmts[k], Statement::Comment(_)) {
        k += 1;
    }
    match stmts.get(k) {
        Some(Statement::Line(formatted) | Statement::Terminated(formatted)) => matches!(
            classify_shell_case_line(formatted, true),
            ShellCaseLineKind::PatternOnly | ShellCaseLineKind::SingleLineArm
        ),
        _ => false,
    }
}

fn reindent_if_dedented(out: &mut Vec<Statement>, dedented: &mut bool) {
    if *dedented {
        out.push(Statement::Indent);
        *dedented = false;
    }
}

/// Bash/Zsh (`shfmt` default without `-ci`): dedent `case ... in` pattern
/// labels (`(start | restart)`, `$L("start)")`, `(*)`) and their immediately
/// attached leading comments to the `case` indent column while keeping arm
/// bodies and `;;`/`;&`/`;;&` terminators indented one level deeper.
pub(super) fn rewrite_shell_case_body(stmts: Vec<Statement>) -> Vec<Statement> {
    let comment_before_pattern: Vec<bool> = (0..stmts.len())
        .map(|i| {
            matches!(stmts[i], Statement::Comment(_))
                && shell_case_comment_precedes_pattern(&stmts, i)
        })
        .collect();

    let mut out = Vec::with_capacity(stmts.len() + 8);
    let mut expecting_pattern = true;
    let mut dedented = false;

    for (stmt, leading_comment) in stmts.into_iter().zip(comment_before_pattern) {
        match stmt {
            Statement::BlankLine => {
                reindent_if_dedented(&mut out, &mut dedented);
                out.push(Statement::BlankLine);
            }
            Statement::Comment(comment) if expecting_pattern && leading_comment => {
                if !dedented {
                    out.push(Statement::Dedent);
                    dedented = true;
                }
                out.push(Statement::Comment(comment));
            }
            Statement::MetaIf(meta_if) if expecting_pattern => {
                reindent_if_dedented(&mut out, &mut dedented);
                out.push(Statement::MetaIf(rewrite_meta_if_bodies(
                    meta_if,
                    rewrite_shell_case_body,
                )));
            }
            Statement::MetaFor {
                pat,
                iter_expr,
                separator,
                body,
            } if expecting_pattern => {
                reindent_if_dedented(&mut out, &mut dedented);
                out.push(Statement::MetaFor {
                    pat,
                    iter_expr,
                    separator,
                    body: rewrite_shell_case_body(body),
                });
            }
            Statement::Line(formatted) | Statement::Terminated(formatted) => {
                let kind = classify_shell_case_line(&formatted, expecting_pattern);
                if expecting_pattern
                    && matches!(
                        kind,
                        ShellCaseLineKind::PatternOnly | ShellCaseLineKind::SingleLineArm
                    )
                {
                    if !dedented {
                        out.push(Statement::Dedent);
                        dedented = true;
                    }
                    out.push(Statement::Line(formatted));
                    expecting_pattern = kind == ShellCaseLineKind::SingleLineArm;
                } else {
                    reindent_if_dedented(&mut out, &mut dedented);
                    out.push(Statement::Line(formatted));
                    if kind == ShellCaseLineKind::TerminatesArm {
                        expecting_pattern = true;
                    }
                }
            }
            other => {
                reindent_if_dedented(&mut out, &mut dedented);
                out.push(other);
            }
        }
    }

    reindent_if_dedented(&mut out, &mut dedented);

    out
}

fn is_guard_format(format: &str) -> bool {
    format.starts_with("| ") || format == "|"
}

fn is_guard(stmt: &Statement) -> bool {
    match stmt {
        Statement::Line(formatted) | Statement::Terminated(formatted) => {
            is_guard_format(formatted.format())
        }
        _ => false,
    }
}

/// Haskell: indent guard lines (`| cond = expr`) under the preceding function header.
fn rewrite_haskell(stmts: Vec<Statement>) -> Vec<Statement> {
    let mut out = Vec::with_capacity(stmts.len() + 4);
    let mut iter = stmts.into_iter().peekable();

    while let Some(stmt) = iter.next() {
        if !is_guard(&stmt) {
            out.push(stmt);
            if iter.peek().is_some_and(is_guard) {
                out.push(Statement::Indent);
                while iter.peek().is_some_and(is_guard) {
                    out.push(iter.next().unwrap());
                }
                out.push(Statement::Dedent);
            }
        } else {
            // Guard at start of sequence (no header) — still indent
            out.push(Statement::Indent);
            out.push(stmt);
            while iter.peek().is_some_and(is_guard) {
                out.push(iter.next().unwrap());
            }
            out.push(Statement::Dedent);
        }
    }

    out
}

fn is_let_opener(stmt: &Statement) -> bool {
    let Statement::Line(formatted) = stmt else {
        return false;
    };
    let format = formatted.format();
    if !(format.starts_with("let ") || format.starts_with("and ")) {
        return false;
    }
    if format.ends_with(" =") {
        return true;
    }
    let mut rest = format;
    let mut trailing_comments = 0usize;
    for arg in formatted.args().iter().rev() {
        if matches!(arg, QuoteArg::LineSuffixComment { .. })
            && let Some(stripped) = rest.strip_suffix("%L")
        {
            rest = stripped;
            trailing_comments += 1;
        } else {
            break;
        }
    }
    trailing_comments > 0 && rest.ends_with(" =")
}

fn is_ocaml_standalone_in(stmt: &Statement) -> bool {
    let Statement::Line(formatted) = stmt else {
        return false;
    };
    let mut rest = formatted.format();
    for arg in formatted.args().iter().rev() {
        if matches!(arg, QuoteArg::LineSuffixComment { .. })
            && let Some(stripped) = rest.strip_suffix("%L")
        {
            rest = stripped;
        } else {
            break;
        }
    }
    rest == "in"
}

fn is_ocaml_top_level_decl_start(stmt: &Statement) -> bool {
    let format = match stmt {
        Statement::Line(formatted) | Statement::Terminated(formatted) => formatted.format(),
        Statement::ControlFlow { branches, .. } => branches
            .first()
            .map_or("", |branch| branch.condition.format()),
        _ => return false,
    };
    const TOP_LEVEL_PREFIXES: &[&str] = &[
        "let ",
        "and ",
        "type ",
        "module ",
        "open ",
        "val ",
        "exception ",
        "external ",
        "include ",
    ];
    TOP_LEVEL_PREFIXES
        .iter()
        .any(|prefix| format.starts_with(prefix))
}

fn is_ocaml_local_let_in(stmt: &Statement) -> bool {
    let (Statement::Line(formatted) | Statement::Terminated(formatted)) = stmt else {
        return false;
    };
    let format = formatted.format();
    if format == "in" || format.ends_with(" in") {
        return true;
    }
    formatted.args().iter().rev().any(|arg| match arg {
        QuoteArg::LineSuffixComment { .. } => false,
        QuoteArg::Layout {
            spec: LayoutPlan::OcamlAttachedRhs(OcamlAttachedRhsKindPlan::EqualsWithIn),
            ..
        } => true,
        _ => false,
    })
}

fn is_ocaml_let_body_stmt(stmt: &Statement) -> bool {
    matches!(
        stmt,
        Statement::Line(_) | Statement::Terminated(_) | Statement::ControlFlow { .. }
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LetBodyPosition {
    /// First non-comment statement immediately following `let ... =`.
    First,
    /// Statement immediately following a local `... in` binding.
    AfterLocalIn,
    /// Any subsequent statement in the body (not preceded by `in`).
    Body,
}

/// If `stmts[opener_pos]` is a nested `let ... =` inside an enclosing `let`
/// body, return the index of its matching standalone `in` statement.
fn find_matching_ocaml_in(stmts: &[Statement], opener_pos: usize) -> Option<usize> {
    let mut nesting = 1usize;
    let mut k = opener_pos + 1;
    while k < stmts.len() {
        let stmt = &stmts[k];
        if is_ocaml_standalone_in(stmt) {
            nesting -= 1;
            if nesting == 0 {
                return Some(k);
            }
        } else if is_let_opener(stmt) {
            let is_mutual_and = matches!(
                stmt,
                Statement::Line(formatted) if formatted.format().starts_with("and ")
            );
            if !is_mutual_and {
                nesting += 1;
            }
        } else if is_ocaml_top_level_decl_start(stmt) && !is_ocaml_local_let_in(stmt) {
            return None;
        }
        k += 1;
    }
    None
}

fn can_continue_ocaml_let_body(
    stmts: &[Statement],
    index: usize,
    position: LetBodyPosition,
) -> bool {
    let candidate = &stmts[index];
    if !is_ocaml_let_body_stmt(candidate) || is_ocaml_standalone_in(candidate) {
        return false;
    }
    if !is_ocaml_top_level_decl_start(candidate) {
        return true;
    }
    match position {
        LetBodyPosition::First | LetBodyPosition::AfterLocalIn => {
            is_ocaml_local_let_in(candidate)
                || (is_let_opener(candidate) && find_matching_ocaml_in(stmts, index).is_some())
        }
        LetBodyPosition::Body => false,
    }
}

fn comment_precedes_ocaml_let_body(
    stmts: &[Statement],
    start: usize,
    position: LetBodyPosition,
) -> bool {
    let mut k = start + 1;
    while k < stmts.len() && matches!(stmts[k], Statement::Comment(_)) {
        k += 1;
    }
    k < stmts.len() && can_continue_ocaml_let_body(stmts, k, position)
}

/// OCaml: indent continuation lines under a `let ... =` / `and ... =` opener,
/// supporting nested multiline local `let ... =\n  ...\nin` bindings while
/// stopping before subsequent top-level declarations (`let `, `and `, `type `,
/// `module `, `open `, `val `, `exception `, `external `, `include `) or an
/// enclosing standalone `in`.
fn rewrite_ocaml(mut stmts: Vec<Statement>) -> Vec<Statement> {
    let mut out = Vec::with_capacity(stmts.len() + 4);
    let mut cursor = 0usize;
    let len = stmts.len();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    while cursor < len {
        if is_let_opener(&stmts[cursor]) {
            let body_start = cursor + 1;
            let mut body_end = body_start;
            let mut position = LetBodyPosition::First;
            while body_end < len {
                let candidate = &stmts[body_end];
                if matches!(candidate, Statement::Comment(_)) {
                    if comment_precedes_ocaml_let_body(&stmts, body_end, position) {
                        body_end += 1;
                        continue;
                    }
                    break;
                }
                if !can_continue_ocaml_let_body(&stmts, body_end, position) {
                    break;
                }
                if is_let_opener(candidate)
                    && let Some(in_pos) = find_matching_ocaml_in(&stmts, body_end)
                {
                    body_end = in_pos + 1;
                    position = LetBodyPosition::AfterLocalIn;
                    continue;
                }
                position = if is_ocaml_local_let_in(candidate) {
                    LetBodyPosition::AfterLocalIn
                } else {
                    LetBodyPosition::Body
                };
                body_end += 1;
            }
            if body_end > body_start {
                spans.push((body_start, body_end));
                cursor = body_end;
                continue;
            }
        }
        cursor += 1;
    }

    let mut pos = 0usize;
    let mut span_index = 0usize;
    let mut drained = stmts.drain(..);
    while pos < len {
        if span_index < spans.len() && spans[span_index].0 == pos {
            let (start, end) = spans[span_index];
            span_index += 1;
            let body: Vec<Statement> = drained.by_ref().take(end - start).collect();
            out.push(Statement::Indent);
            out.extend(rewrite_ocaml(body));
            out.push(Statement::Dedent);
            pos = end;
            continue;
        }
        if let Some(stmt) = drained.next() {
            out.push(stmt);
        }
        pos += 1;
    }

    out
}

fn ocaml_match_comment_precedes_arm(stmts: &[Statement], start: usize) -> bool {
    let mut k = start + 1;
    while k < stmts.len() && matches!(stmts[k], Statement::Comment(_)) {
        k += 1;
    }
    stmts
        .get(k)
        .is_some_and(|stmt| is_switch_case_or_meta_case(stmt, is_guard_format))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OcamlMatchSlot {
    /// Direct `| ...` arm or leading comment immediately attached to an arm.
    Arm,
    /// Arm-emitting `$for` / `$if` whose own body rewrites arms relative to
    /// baseline depth `0`.
    MetaArm,
    /// Preserved blank line.
    Blank,
    /// Arm body continuation statement (indented to `+2x` after an arm).
    Body,
}

/// OCaml (`ocamlformat` `match-indent = 0`, `cases-exp-indent = 4`): dedent
/// `| pat -> ...` arms (and immediately attached leading comments) to the
/// `match` / `try` column (`+0x`), while indenting multi-line arm body
/// continuations to `+2x` relative to `match` / `try`. Arm-emitting `$for` /
/// `$if` blocks enter at baseline depth `0` so their generated `| ` arms land
/// at `+0x` and their arm bodies at `+2x`.
pub(super) fn rewrite_ocaml_match_body(stmts: Vec<Statement>) -> Vec<Statement> {
    let slots: Vec<OcamlMatchSlot> = (0..stmts.len())
        .map(|i| {
            let stmt = &stmts[i];
            if is_guard(stmt)
                || (matches!(stmt, Statement::Comment(_))
                    && ocaml_match_comment_precedes_arm(&stmts, i))
            {
                OcamlMatchSlot::Arm
            } else if is_switch_case_or_meta_case(stmt, is_guard_format) {
                OcamlMatchSlot::MetaArm
            } else if matches!(stmt, Statement::BlankLine) {
                OcamlMatchSlot::Blank
            } else {
                OcamlMatchSlot::Body
            }
        })
        .collect();

    let rewritten: Vec<(Statement, OcamlMatchSlot)> = stmts
        .into_iter()
        .zip(slots)
        .map(|(stmt, slot)| {
            if slot != OcamlMatchSlot::MetaArm {
                return (stmt, slot);
            }
            let updated = match stmt {
                Statement::MetaIf(meta_if) => {
                    Statement::MetaIf(rewrite_meta_if_bodies(meta_if, rewrite_ocaml_match_body))
                }
                Statement::MetaFor {
                    pat,
                    iter_expr,
                    separator,
                    body,
                } => Statement::MetaFor {
                    pat,
                    iter_expr,
                    separator,
                    body: rewrite_ocaml_match_body(body),
                },
                other => other,
            };
            (updated, slot)
        })
        .collect();

    let mut out = Vec::with_capacity(rewritten.len() + 8);
    // Relative to the `begin_control_flow` +1x baseline:
    //  -1 = arm column (+0x from `match`/`try`)
    //   0 = baseline (+1x)
    //  +1 = arm body continuation (+2x = `cases-exp-indent = 4`)
    let mut depth: i8 = 0;
    let adjust_depth = |out: &mut Vec<Statement>, current: &mut i8, target: i8| {
        while *current < target {
            out.push(Statement::Indent);
            *current += 1;
        }
        while *current > target {
            out.push(Statement::Dedent);
            *current -= 1;
        }
    };

    let mut seen_arm = false;
    for (stmt, slot) in rewritten {
        match slot {
            OcamlMatchSlot::Arm => {
                adjust_depth(&mut out, &mut depth, -1);
                seen_arm = true;
                out.push(stmt);
            }
            OcamlMatchSlot::MetaArm => {
                adjust_depth(&mut out, &mut depth, 0);
                seen_arm = true;
                out.push(stmt);
            }
            OcamlMatchSlot::Blank => {
                out.push(stmt);
            }
            OcamlMatchSlot::Body => {
                let target = if seen_arm { 1 } else { 0 };
                adjust_depth(&mut out, &mut depth, target);
                out.push(stmt);
            }
        }
    }
    adjust_depth(&mut out, &mut depth, 0);
    out
}
