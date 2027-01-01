//! C++-owned structured layout construction.
//!
//! This module owns C++ delimiter, template-header, template-argument,
//! callable, type-alias, inheritance-list, parameter-list, and constructor
//! initializer-list wrapping policies while returning the shared [`CodeBlock`]
//! carrier. The renderer interprets the resulting grammar-neutral
//! [`LayoutBlock`] capsules without inferring C++ syntax from text.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::{
    CandidateEdgeWrap, CodeNode, FallbackTemplate, GroupBinding, LayoutBlock, LayoutBreakMode,
    LayoutForceBreak, LeadingCandidateFit, LeadingCandidateTemplate, TrailingCommaPolicy,
};
use crate::lang::layout::{LayoutDelimiters, comma_separated, delimited_coupled, ordered_choice};
use crate::type_name::TypeName;

/// Build a C++ `template <...>` declaration header.
///
/// Emits `SpaceAfterTemplateKeyword: true` (`template <...>`) and wraps with
/// `BreakBeforeTemplateCloser: true` and no trailing comma, matching
/// `clang-format`.
pub(crate) fn template_declaration(params: Vec<CodeBlock>) -> CodeBlock {
    if params.is_empty() {
        return CodeBlock { nodes: Vec::new() };
    }
    delimited_coupled(
        LayoutDelimiters::symmetric("template <", ">"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::Never,
        "",
        comma_separated(params),
    )
}

/// How a single C++ template type argument should be laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CppTypeArgumentStyle {
    /// Leaf, pointer-to-leaf, reference-to-leaf, or pack-expansion single
    /// argument (`std::vector<int>`, `std::optional<std::string>`,
    /// `Bundle<Ts...>`): keep `<arg>` attached so enclosing `=` breaks first.
    InlineSingle,
    /// Compound single argument (`std::vector<Pair<K, V>>`,
    /// `std::vector<std::tuple<A, B>>`, `std::optional<std::function<...>>`,
    /// `std::vector<const std::map<K, V>&>`): prefer flat, then break outer
    /// `<...>` with flat inner argument, then hug outer `<` while inner
    /// argument wraps, matching `clang-format`.
    CompoundSingle,
}

/// Classify how a single C++ template type argument behaves in `clang-format`.
pub(crate) fn single_template_argument_style(argument: &TypeName) -> CppTypeArgumentStyle {
    match argument {
        TypeName::Importable { .. }
        | TypeName::Primitive(_)
        | TypeName::Parameter(_)
        | TypeName::Raw(_)
        | TypeName::Wildcard { .. }
        | TypeName::StringLiteral(_)
        | TypeName::IntegerLiteral(_) => CppTypeArgumentStyle::InlineSingle,
        TypeName::Application { arguments, .. } if arguments.is_empty() => {
            CppTypeArgumentStyle::InlineSingle
        }
        TypeName::Tuple(elements) if elements.is_empty() => CppTypeArgumentStyle::InlineSingle,
        TypeName::Pointer(inner) | TypeName::Reference { inner, .. } | TypeName::Slice(inner) => {
            single_template_argument_style(inner)
        }
        TypeName::AssociatedType {
            base,
            qualifier: None,
            ..
        } => single_template_argument_style(base),
        TypeName::Application { .. }
        | TypeName::Tuple(_)
        | TypeName::Map { .. }
        | TypeName::Array(_)
        | TypeName::ReadonlyArray(_)
        | TypeName::Optional(_)
        | TypeName::Callable { .. }
        | TypeName::AssociatedType {
            qualifier: Some(_), ..
        }
        | TypeName::ImplTrait { .. }
        | TypeName::DynTrait { .. }
        | TypeName::Union(_)
        | TypeName::Intersection(_)
        | TypeName::StructuralObject(_) => CppTypeArgumentStyle::CompoundSingle,
    }
}

/// Build a single-argument C++ template argument list (`<T>`).
///
/// Leaf single arguments (`std::vector<int>`, `Bundle<Ts...>`) stay attached
/// to `<` and `>`. Compound single arguments (`std::vector<Pair<K, V>>`) use a
/// 3-candidate ordered choice (`Flat` -> outer `<...>` broken with
/// `AllLinesFlat` inner -> hugged outer `<` letting the inner argument wrap),
/// matching `clang-format`.
pub(crate) fn single_template_argument(
    single: CodeBlock,
    style: CppTypeArgumentStyle,
) -> CodeBlock {
    match style {
        CppTypeArgumentStyle::InlineSingle => {
            let mut nodes = Vec::with_capacity(single.nodes.len() + 2);
            nodes.push(CodeNode::Literal("<".to_owned()));
            nodes.extend(single.nodes);
            nodes.push(CodeNode::Literal(">".to_owned()));
            CodeBlock { nodes }
        }
        CppTypeArgumentStyle::CompoundSingle => ordered_choice(
            LayoutBreakMode::Space,
            LayoutForceBreak::Automatic,
            vec![
                LeadingCandidateTemplate {
                    fit: LeadingCandidateFit::Flat,
                    prefix: "<".to_owned(),
                    suffix: ">".to_owned(),
                    edge_wrap: CandidateEdgeWrap::None,
                    trailing_separator: None,
                },
                LeadingCandidateTemplate {
                    fit: LeadingCandidateFit::AllLinesFlat,
                    prefix: "<".to_owned(),
                    suffix: ">".to_owned(),
                    edge_wrap: CandidateEdgeWrap::HardLineIndented {
                        extra_indent: 1,
                        break_before_suffix: true,
                    },
                    trailing_separator: None,
                },
            ],
            FallbackTemplate {
                prefix: "<".to_owned(),
                suffix: ">".to_owned(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            single.nodes,
        ),
    }
}

/// Build an empty (`<>`) or multi-argument (`<K, V>`) C++ template argument
/// list.
///
/// Empty lists (`Bundle<>`, `std::tuple<>`) stay attached as `<>`, and
/// multi-argument lists break coupled with no trailing comma, matching
/// `clang-format`.
pub(crate) fn template_arguments(items: Vec<CodeBlock>) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal("<>".to_owned())],
        };
    }
    if items.len() == 1 {
        let single = items.into_iter().next().expect("single item exists");
        return single_template_argument(single, CppTypeArgumentStyle::InlineSingle);
    }
    delimited_coupled(
        LayoutDelimiters::symmetric("<", ">"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::Never,
        "",
        comma_separated(items),
    )
}

/// Build the `<Ret(Params...)>` template argument for `std::function`.
///
/// Treats a non-empty function signature as a compound single template argument
/// so it breaks at `<` when the full signature fits flat on one indented line,
/// hugs `<Ret(` while wrapping parameters when `(...)` overflows, and stays
/// flat when the entire expression fits.
pub(crate) fn callable_arguments(return_block: CodeBlock, params: Vec<CodeBlock>) -> CodeBlock {
    let mut sig_nodes = return_block.nodes;
    if params.is_empty() {
        sig_nodes.push(CodeNode::Literal("()".to_owned()));
        return single_template_argument(
            CodeBlock { nodes: sig_nodes },
            CppTypeArgumentStyle::InlineSingle,
        );
    }
    sig_nodes.extend(
        delimited_coupled(
            LayoutDelimiters::symmetric("(", ")"),
            LayoutBreakMode::Space,
            TrailingCommaPolicy::Never,
            "",
            comma_separated(params),
        )
        .nodes,
    );
    single_template_argument(
        CodeBlock { nodes: sig_nodes },
        CppTypeArgumentStyle::CompoundSingle,
    )
}

/// Build the 4-tier `clang-format` right-hand side for `using Alias = Target;`:
///
/// 1. Single-line `Flat` (`using Alias = Target;`).
/// 2. Break after `=` with flat RHS (`using Alias =\n    Target;`) via `AllLinesFlat`.
/// 3. Keep line 1 attached and let compound RHS break (`using Alias = Target<\n    ...\n>;`)
///    via `AdaptiveFirstLine`.
/// 4. Break after `=` and break compound RHS (`using Alias =\n    Target<\n        ...\n    >;`).
pub(crate) fn using_alias_rhs(target: TypeName) -> CodeBlock {
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Flat,
                prefix: " = ".to_owned(),
                suffix: ";".to_owned(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: " =".to_owned(),
                suffix: ";".to_owned(),
                edge_wrap: CandidateEdgeWrap::HardLineIndented {
                    extra_indent: 1,
                    break_before_suffix: false,
                },
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AdaptiveFirstLine {
                    flat_body_soft_breaks: true,
                },
                prefix: " = ".to_owned(),
                suffix: ";".to_owned(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
        ],
        FallbackTemplate {
            prefix: " =".to_owned(),
            suffix: ";".to_owned(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: false,
            },
            trailing_separator: None,
        },
        vec![CodeNode::TypeRef(target)],
    )
}

/// Build a C++ base-class inheritance list and opening brace (` : public Base1, public Base2 {`).
///
/// When the header overflows width, breaks after `:` with one indented base per
/// line and keeps ` {` attached to the last base, matching `clang-format`
/// (`BreakInheritanceList: AfterColon`).
pub(crate) fn inheritance_list(super_types: &[TypeName]) -> CodeBlock {
    if super_types.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal(" {".to_owned())],
        };
    }
    let items: Vec<CodeBlock> = super_types
        .iter()
        .map(|super_type| CodeBlock {
            nodes: vec![
                CodeNode::Literal("public ".to_owned()),
                CodeNode::TypeRef(super_type.clone()),
            ],
        })
        .collect();
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::Flat,
            prefix: " : ".to_owned(),
            suffix: " {".to_owned(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }],
        FallbackTemplate {
            prefix: " :".to_owned(),
            suffix: " {".to_owned(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: false,
            },
            trailing_separator: None,
        },
        comma_separated(items),
    )
}

/// Trailing terminator attached to a C++ function, constructor, or destructor
/// parameter list.
pub(crate) enum CppSignatureTail {
    /// Forward declaration or defaulted/deleted/pure-virtual signature (`;`).
    Semicolon,
    /// Definition body opening brace (` {`).
    OpenBrace,
    /// Constructor member-initializer list followed by an opening brace
    /// (` : Base(x), field_(y) {`).
    ConstructorInitializers(CodeBlock),
}

/// Build a C++ function/constructor/destructor parameter list coupled with its
/// suffixes and [`CppSignatureTail`].
///
/// When a constructor carries both parameters and an initializer list, a break
/// in the parameter list cascades into the initializer list so the initializers
/// break one per line after `:` (`BreakConstructorInitializers: AfterColon`,
/// `PackConstructorInitializers: CurrentLine`).
pub(crate) fn parameters_with_tail(
    params: Vec<CodeBlock>,
    suffixes: &[String],
    tail: CppSignatureTail,
) -> CodeBlock {
    let mut suffix_text = String::new();
    for suffix in suffixes {
        suffix_text.push(' ');
        suffix_text.push_str(suffix);
    }

    match tail {
        CppSignatureTail::ConstructorInitializers(delegation) => {
            let init_choice = constructor_initializers(delegation);
            if params.is_empty() {
                let mut nodes = vec![CodeNode::Literal(format!("(){suffix_text} :"))];
                nodes.extend(init_choice.nodes);
                return CodeBlock { nodes };
            }
            let close_suffix = format!("){suffix_text} :");
            let params_group = delimited_coupled(
                LayoutDelimiters::symmetric("(", &close_suffix),
                LayoutBreakMode::Space,
                TrailingCommaPolicy::Never,
                "",
                comma_separated(params),
            );
            cascade_break_to_sibling(params_group, init_choice)
        }
        CppSignatureTail::OpenBrace | CppSignatureTail::Semicolon => {
            let terminator = match tail {
                CppSignatureTail::OpenBrace => " {",
                CppSignatureTail::Semicolon => ";",
                CppSignatureTail::ConstructorInitializers(_) => unreachable!(),
            };
            if params.is_empty() {
                return CodeBlock {
                    nodes: vec![CodeNode::Literal(format!("(){suffix_text}{terminator}"))],
                };
            }
            let close_suffix = format!("){suffix_text}{terminator}");
            delimited_coupled(
                LayoutDelimiters::symmetric("(", &close_suffix),
                LayoutBreakMode::Space,
                TrailingCommaPolicy::Never,
                "",
                comma_separated(params),
            )
        }
    }
}

fn constructor_initializers(delegation: CodeBlock) -> CodeBlock {
    let nodes = split_constructor_initializers(delegation);
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::Flat,
            prefix: " ".to_owned(),
            suffix: " {".to_owned(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }],
        FallbackTemplate {
            prefix: String::new(),
            suffix: " {".to_owned(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: false,
            },
            trailing_separator: None,
        },
        nodes,
    )
}

fn cascade_break_to_sibling(first: CodeBlock, second: CodeBlock) -> CodeBlock {
    let mut combined = first.nodes;
    combined.extend(second.nodes);
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
        .with_group_binding(GroupBinding::CascadeBreakToTail);
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

/// Insert [`CodeNode::SoftBreak`] after top-level `,` separators in a plain
/// constructor initializer list (`Animal(first_name), age_(current_age)`) while
/// preserving existing layout/newlines/nested blocks, nested delimiters,
/// regular and raw string literals, C++14 digit separators, comments, and
/// structured [`CodeNode::TypeRef`] nodes.
fn split_constructor_initializers(delegation: CodeBlock) -> Vec<CodeNode> {
    if delegation.nodes.iter().any(|node| {
        matches!(
            node,
            CodeNode::SoftBreak
                | CodeNode::Newline
                | CodeNode::Layout(_)
                | CodeNode::Nested(_)
                | CodeNode::Sequence(_)
        )
    }) {
        return delegation.nodes;
    }

    let mut out = Vec::with_capacity(delegation.nodes.len());
    let mut paren_depth = 0usize;
    let mut brace_depth = 0usize;
    let mut bracket_depth = 0usize;
    let mut angle_depth = 0usize;
    let mut in_string = false;
    let mut in_char = false;
    let mut escaped = false;
    let mut raw_string_end: Option<String> = None;
    let mut raw_tail = String::new();
    let mut in_block_comment = false;
    let mut in_line_comment = false;
    let mut skip_leading_ws = false;

    for node in delegation.nodes {
        let CodeNode::Literal(text) = node else {
            skip_leading_ws = false;
            out.push(node);
            continue;
        };

        let mut chunk = String::new();
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let ch = chars[i];
            if skip_leading_ws && matches!(ch, ' ' | '\t') {
                i += 1;
                continue;
            }
            skip_leading_ws = false;

            if in_line_comment {
                chunk.push(ch);
                if ch == '\n' {
                    in_line_comment = false;
                }
                i += 1;
                continue;
            }

            if in_block_comment {
                if ch == '*' && chars.get(i + 1) == Some(&'/') {
                    chunk.push('*');
                    chunk.push('/');
                    in_block_comment = false;
                    i += 2;
                    continue;
                }
                chunk.push(ch);
                i += 1;
                continue;
            }

            if let Some(end_marker) = &raw_string_end {
                chunk.push(ch);
                raw_tail.push(ch);
                if raw_tail.len() > end_marker.len() {
                    let drop_bytes = raw_tail
                        .char_indices()
                        .nth(1)
                        .map_or(raw_tail.len(), |(idx, _)| idx);
                    raw_tail.drain(..drop_bytes);
                }
                if raw_tail == *end_marker {
                    raw_string_end = None;
                    raw_tail.clear();
                }
                i += 1;
                continue;
            }

            if in_string || in_char {
                chunk.push(ch);
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if (in_string && ch == '"') || (in_char && ch == '\'') {
                    in_string = false;
                    in_char = false;
                }
                i += 1;
                continue;
            }

            if ch == '/' && chars.get(i + 1) == Some(&'/') {
                chunk.push('/');
                chunk.push('/');
                in_line_comment = true;
                i += 2;
                continue;
            }

            if ch == '/' && chars.get(i + 1) == Some(&'*') {
                chunk.push('/');
                chunk.push('*');
                in_block_comment = true;
                i += 2;
                continue;
            }

            if let Some((next_idx, end_marker)) = try_start_raw_string(&chars, i) {
                for &raw_ch in &chars[i..next_idx] {
                    chunk.push(raw_ch);
                }
                raw_string_end = Some(end_marker);
                raw_tail.clear();
                i = next_idx;
                continue;
            }

            match ch {
                '"' => {
                    in_string = true;
                    chunk.push(ch);
                }
                '\'' => {
                    if !is_cpp_digit_separator(&chars, i) {
                        in_char = true;
                    }
                    chunk.push(ch);
                }
                '(' => {
                    paren_depth += 1;
                    chunk.push(ch);
                }
                ')' => {
                    paren_depth = paren_depth.saturating_sub(1);
                    chunk.push(ch);
                }
                '{' => {
                    brace_depth += 1;
                    chunk.push(ch);
                }
                '}' => {
                    brace_depth = brace_depth.saturating_sub(1);
                    chunk.push(ch);
                }
                '[' => {
                    bracket_depth += 1;
                    chunk.push(ch);
                }
                ']' => {
                    bracket_depth = bracket_depth.saturating_sub(1);
                    chunk.push(ch);
                }
                '<' if paren_depth == 0 && brace_depth == 0 && bracket_depth == 0 => {
                    let prev_is_lt = i > 0 && chars[i - 1] == '<';
                    let next_is_lt_or_eq = matches!(chars.get(i + 1), Some('<' | '='));
                    if !prev_is_lt && !next_is_lt_or_eq {
                        angle_depth += 1;
                    }
                    chunk.push(ch);
                }
                '>' if paren_depth == 0
                    && brace_depth == 0
                    && bracket_depth == 0
                    && angle_depth > 0 =>
                {
                    let prev_is_dash = i > 0 && chars[i - 1] == '-';
                    let next_is_eq = chars.get(i + 1) == Some(&'=');
                    let prev_is_spaceship = i >= 2 && chars[i - 2] == '<' && chars[i - 1] == '=';
                    if !prev_is_dash && !next_is_eq && !prev_is_spaceship {
                        angle_depth -= 1;
                    }
                    chunk.push(ch);
                }
                ',' if paren_depth == 0
                    && brace_depth == 0
                    && bracket_depth == 0
                    && angle_depth == 0 =>
                {
                    chunk.push(',');
                    out.push(CodeNode::Literal(std::mem::take(&mut chunk)));
                    out.push(CodeNode::SoftBreak);
                    skip_leading_ws = true;
                }
                _ => chunk.push(ch),
            }
            i += 1;
        }
        if !chunk.is_empty() {
            out.push(CodeNode::Literal(chunk));
        }
    }
    out
}

fn is_cpp_ident_continue(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

/// Match a C++11 raw string literal opener `R"delim(` (including `u8R"`, `uR"`,
/// `UR"`, `LR"`), returning the index right after `(` and the exact closing
/// sequence `)delim"`.
fn try_start_raw_string(chars: &[char], pos: usize) -> Option<(usize, String)> {
    if chars[pos] != 'R' || chars.get(pos + 1) != Some(&'"') {
        return None;
    }
    let valid_prefix = if pos == 0 || !is_cpp_ident_continue(chars[pos - 1]) {
        true
    } else if matches!(chars[pos - 1], 'u' | 'U' | 'L') {
        pos == 1 || !is_cpp_ident_continue(chars[pos - 2])
    } else if pos >= 2 && chars[pos - 2] == 'u' && chars[pos - 1] == '8' {
        pos == 2 || !is_cpp_ident_continue(chars[pos - 3])
    } else {
        false
    };
    if !valid_prefix {
        return None;
    }
    let mut j = pos + 2;
    let mut delim = String::new();
    while j < chars.len() && delim.len() <= 16 {
        let ch = chars[j];
        if ch == '(' {
            return Some((j + 1, format!("){delim}\"")));
        }
        if ch == ')' || ch == '\\' || ch.is_ascii_whitespace() {
            return None;
        }
        delim.push(ch);
        j += 1;
    }
    None
}

/// Return whether `'` at `pos` is a C++14 numeric digit separator (`1'000`,
/// `0xFF'EE`) rather than a character literal opener (`'a'`, `u8'a'`, `L'x'`).
fn is_cpp_digit_separator(chars: &[char], pos: usize) -> bool {
    if pos == 0
        || !chars[pos - 1].is_ascii_hexdigit()
        || !chars.get(pos + 1).is_some_and(char::is_ascii_hexdigit)
    {
        return false;
    }
    let mut start = pos - 1;
    while start > 0 && (chars[start - 1].is_ascii_alphanumeric() || chars[start - 1] == '\'') {
        start -= 1;
    }
    chars[start].is_ascii_digit()
        || (start > 0 && chars[start - 1] == '.' && chars[start].is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_template_declaration_is_empty() {
        assert!(template_declaration(Vec::new()).nodes.is_empty());
    }

    #[test]
    fn template_arguments_handles_empty_and_single_items() {
        let empty = template_arguments(Vec::new());
        assert!(matches!(
            empty.nodes.as_slice(),
            [CodeNode::Literal(text)] if text == "<>"
        ));
        let single = template_arguments(vec![CodeBlock::of("int", ()).unwrap()]);
        let rendered = single
            .render_standalone(&crate::lang::cpp::Cpp::new(), 80)
            .unwrap();
        assert_eq!(rendered, "<int>");
    }

    #[test]
    fn split_constructor_initializers_handles_shifts_comparisons_separators_raw_strings_and_comments()
     {
        let base_ty = TypeName::primitive("Base");
        let block = CodeBlock::of(
            concat!(
                "%T<1 << 2>(a, \"x\\\", y\", 'z'), ",
                "Base<N >= 0, int>(b), ",
                "Cmp<A <=> B, int>(c), ",
                "limit_(1'000), ",
                "hex_(0xFF'EE), ",
                "ch_(u8','), ",
                "raw_(R\"x(a, \"b\", c)x\"), ",
                "u8raw_(u8R\"(p, q)\"), ",
                "uraw_(uR\"(r, s)\"), ",
                "values_{1, 2}, ",
                "arr_[0](p->x) /* foo, bar */, ",
                "last_(2) // tail, comment"
            ),
            (base_ty,),
        )
        .unwrap();
        let nodes = split_constructor_initializers(block);
        let soft_breaks = nodes
            .iter()
            .filter(|node| matches!(node, CodeNode::SoftBreak))
            .count();
        assert_eq!(soft_breaks, 11, "{nodes:?}");

        // Direct Literal containing a `// ... \n` line comment resumes scanning after `\n`.
        let literal_line_comment = CodeBlock {
            nodes: vec![CodeNode::Literal(
                "first_(1) // foo, bar\n, second_(2)".to_owned(),
            )],
        };
        let literal_nodes = split_constructor_initializers(literal_line_comment);
        assert_eq!(
            literal_nodes
                .iter()
                .filter(|node| matches!(node, CodeNode::SoftBreak))
                .count(),
            1,
            "{literal_nodes:?}"
        );
    }

    #[test]
    fn split_constructor_initializers_handles_non_raw_r_prefix_and_invalid_raw_delimiter() {
        let block = CodeBlock::of("varR\"a, b\", bad_(R\"a b(x)\"), next_(1)", ()).unwrap();
        let nodes = split_constructor_initializers(block);
        let soft_breaks = nodes
            .iter()
            .filter(|node| matches!(node, CodeNode::SoftBreak))
            .count();
        assert_eq!(soft_breaks, 2, "{nodes:?}");
    }

    #[test]
    fn split_constructor_initializers_preserves_existing_soft_breaks_and_nested_blocks() {
        let block = CodeBlock::of("Base(a),%Wmember_(b)", ()).unwrap();
        let original_len = block.nodes.len();
        assert_eq!(split_constructor_initializers(block).len(), original_len);

        let nested = CodeBlock {
            nodes: vec![
                CodeNode::Nested(CodeBlock::of("Base(a)", ()).unwrap()),
                CodeNode::Literal(", member_(b)".to_owned()),
            ],
        };
        assert_eq!(split_constructor_initializers(nested).len(), 2);
    }

    #[test]
    fn single_template_argument_style_and_zero_param_callable_lower_cleanly() {
        let app = TypeName::application(
            TypeName::primitive("Pair"),
            vec![crate::spec::where_spec::TypeArgument::Single(
                TypeName::primitive("int"),
            )],
        );
        let empty_app = TypeName::application(TypeName::primitive("Bundle"), vec![]);
        let empty_tuple = TypeName::tuple(vec![]);
        let map = TypeName::map(TypeName::primitive("K"), TypeName::primitive("V"));

        assert_eq!(
            single_template_argument_style(&app),
            CppTypeArgumentStyle::CompoundSingle
        );
        assert_eq!(
            single_template_argument_style(&TypeName::reference(map.clone())),
            CppTypeArgumentStyle::CompoundSingle
        );
        assert_eq!(
            single_template_argument_style(&TypeName::pointer(map)),
            CppTypeArgumentStyle::CompoundSingle
        );
        assert_eq!(
            single_template_argument_style(&TypeName::pointer(TypeName::primitive("int"))),
            CppTypeArgumentStyle::InlineSingle
        );
        assert_eq!(
            single_template_argument_style(&TypeName::associated_type(
                TypeName::primitive("T"),
                None,
                "value_type"
            )),
            CppTypeArgumentStyle::InlineSingle
        );
        assert_eq!(
            single_template_argument_style(&empty_app),
            CppTypeArgumentStyle::InlineSingle
        );
        assert_eq!(
            single_template_argument_style(&empty_tuple),
            CppTypeArgumentStyle::InlineSingle
        );
        assert_eq!(
            single_template_argument_style(&TypeName::primitive("int")),
            CppTypeArgumentStyle::InlineSingle
        );

        let cb = callable_arguments(CodeBlock::of("void", ()).unwrap(), Vec::new());
        let rendered = cb
            .render_standalone(&crate::lang::cpp::Cpp::new(), 80)
            .unwrap();
        assert_eq!(rendered, "<void()>");
    }
}
