//! Java-owned structured layout construction.
//!
//! This module owns Java 3-tier delimited lists (`Flat` -> `AllLinesFlat` at
//! `+2x` -> `Fallback` at `+2x` with zero trailing commas and closing
//! delimiters attached to the last item), declaration header and clause
//! wrapping (`extends`, `implements`, `throws`), method generic/return/name
//! continuation scopes, field `Type name = init` cascades, and closed-sum
//! record/unit layouts while returning the shared [`CodeBlock`] carrier.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::{
    CandidateEdgeWrap, CodeNode, FallbackTemplate, GroupBinding, LayoutBlock, LayoutBreakMode,
    LayoutForceBreak, LayoutGroupMode, LeadingCandidateFit, LeadingCandidateTemplate,
};
use crate::lang::java::JavaListKind;
use crate::lang::layout::{ChoiceSuffixBreak, comma_separated, ordered_choice};
use crate::type_name::TypeName;

/// Whether a Java delimited choice includes an intermediate `AllLinesFlat` tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JavaTierMode {
    TwoTier,
    ThreeTier,
}

/// Whether a Java type declaration header belongs to a `class`/`interface` or an `enum`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum JavaTypeDeclKind {
    ClassOrInterface,
    Enum,
}

/// Whether a Java declaration body contains members or is empty (`{}`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BodyEmptiness {
    Empty,
    NonEmpty,
}

/// Structured inputs for [`function_signature_tail`].
pub(crate) struct FunctionSignatureParts<'a> {
    pub(crate) type_params: Vec<CodeBlock>,
    pub(crate) return_type: Option<TypeName>,
    pub(crate) name: &'a str,
    pub(crate) params: Vec<CodeBlock>,
    pub(crate) throws: Vec<CodeBlock>,
    pub(crate) suffixes: &'a [String],
    pub(crate) terminator: &'a str,
}

/// Build a Java delimited list for a macro-authored [`JavaListKind`].
pub(crate) fn delimited_nodes(kind: JavaListKind, nodes: Vec<CodeNode>) -> CodeBlock {
    let (open, close, extra_indent, suffix_break, tier_mode, force_break) = match kind {
        JavaListKind::Paren => (
            "(",
            ")",
            2,
            ChoiceSuffixBreak::SameLine,
            JavaTierMode::ThreeTier,
            LayoutForceBreak::Automatic,
        ),
        JavaListKind::Angle => (
            "<",
            ">",
            2,
            ChoiceSuffixBreak::SameLine,
            JavaTierMode::ThreeTier,
            LayoutForceBreak::Automatic,
        ),
        JavaListKind::Annotation => (
            "(",
            ")",
            2,
            ChoiceSuffixBreak::SameLine,
            JavaTierMode::TwoTier,
            LayoutForceBreak::Automatic,
        ),
        JavaListKind::AnnotationMultiline => (
            "(",
            ")",
            2,
            ChoiceSuffixBreak::SameLine,
            JavaTierMode::TwoTier,
            LayoutForceBreak::Forced,
        ),
        JavaListKind::Array => (
            "{",
            "}",
            1,
            ChoiceSuffixBreak::NewLine,
            JavaTierMode::ThreeTier,
            LayoutForceBreak::Automatic,
        ),
    };
    delimited_nodes_with_edges(
        open,
        close,
        extra_indent,
        suffix_break,
        tier_mode,
        force_break,
        nodes,
    )
}

fn delimited_nodes_with_edges(
    open: &str,
    close: &str,
    extra_indent: usize,
    suffix_break: ChoiceSuffixBreak,
    tier_mode: JavaTierMode,
    force_break: LayoutForceBreak,
    nodes: Vec<CodeNode>,
) -> CodeBlock {
    if nodes.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal(format!("{open}{close}"))],
        };
    }
    let broken_wrap = CandidateEdgeWrap::HardLineIndented {
        extra_indent,
        break_before_suffix: suffix_break.breaks_before_suffix(),
    };
    let mut leading = vec![LeadingCandidateTemplate {
        fit: LeadingCandidateFit::Flat,
        prefix: open.to_owned(),
        suffix: close.to_owned(),
        edge_wrap: CandidateEdgeWrap::None,
        trailing_separator: None,
    }];
    if tier_mode == JavaTierMode::ThreeTier {
        leading.push(LeadingCandidateTemplate {
            fit: LeadingCandidateFit::AllLinesFlat,
            prefix: open.to_owned(),
            suffix: close.to_owned(),
            edge_wrap: broken_wrap,
            trailing_separator: None,
        });
    }
    ordered_choice(
        LayoutBreakMode::Space,
        force_break,
        leading,
        FallbackTemplate {
            prefix: open.to_owned(),
            suffix: close.to_owned(),
            edge_wrap: broken_wrap,
            trailing_separator: None,
        },
        nodes,
    )
}

fn three_tier_prefixed(
    flat_prefix: &str,
    broken_prefix: &str,
    extra_indent: usize,
    nodes: Vec<CodeNode>,
) -> CodeBlock {
    let broken_wrap = CandidateEdgeWrap::HardLineIndented {
        extra_indent,
        break_before_suffix: false,
    };
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Flat,
                prefix: flat_prefix.to_owned(),
                suffix: String::new(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: broken_prefix.to_owned(),
                suffix: String::new(),
                edge_wrap: broken_wrap,
                trailing_separator: None,
            },
        ],
        FallbackTemplate {
            prefix: broken_prefix.to_owned(),
            suffix: String::new(),
            edge_wrap: broken_wrap,
            trailing_separator: None,
        },
        nodes,
    )
}

fn delimited_list_with_indent(
    open: &str,
    close: &str,
    extra_indent: usize,
    items: Vec<CodeBlock>,
) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal(format!("{open}{close}"))],
        };
    }
    delimited_nodes_with_edges(
        open,
        close,
        extra_indent,
        ChoiceSuffixBreak::SameLine,
        JavaTierMode::ThreeTier,
        LayoutForceBreak::Automatic,
        comma_separated(items),
    )
}

/// Build a Java 3-tier `<...>` generic type argument list (`Map<K, V>`).
pub(crate) fn type_arguments(items: Vec<CodeBlock>) -> CodeBlock {
    delimited_list_with_indent("<", ">", 2, items)
}

fn type_parameters(items: Vec<CodeBlock>, extra_indent: usize) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock { nodes: Vec::new() };
    }
    delimited_list_with_indent("<", ">", extra_indent, items)
}

/// Build one Java declaration type parameter (`T`, `T extends A`, or
/// `T extends A & B`) with `+2x` continuation after `extends` and `+4x`
/// continuation for subsequent `& Bound` lines.
pub(crate) fn type_parameter(name: &str, bounds: &[&TypeName]) -> CodeBlock {
    let mut nodes = vec![CodeNode::Literal(name.to_owned())];
    if bounds.is_empty() {
        return CodeBlock { nodes };
    }

    let mut bound_nodes = Vec::new();
    let mut iter = bounds.iter().copied();
    let first = iter.next().expect("non-empty bounds has first bound");
    bound_nodes.push(CodeNode::Indent);
    bound_nodes.push(CodeNode::Indent);
    bound_nodes.push(CodeNode::TypeRef(first.clone()));
    for bound in iter {
        bound_nodes.push(CodeNode::SoftBreak);
        bound_nodes.push(CodeNode::Literal("& ".to_owned()));
        bound_nodes.push(CodeNode::TypeRef(bound.clone()));
    }
    bound_nodes.push(CodeNode::Dedent);
    bound_nodes.push(CodeNode::Dedent);

    nodes.extend(three_tier_prefixed(" extends ", " extends", 2, bound_nodes).nodes);
    CodeBlock { nodes }
}

fn parameters(items: Vec<CodeBlock>) -> CodeBlock {
    delimited_list_with_indent("(", ")", 2, items)
}

/// Build a Java 3-tier argument list (`(arg1, arg2)`), used by enum variant
/// constructor arguments.
pub(crate) fn arguments(items: Vec<CodeBlock>) -> CodeBlock {
    delimited_list_with_indent("(", ")", 2, items)
}

/// Build a Java 3-tier record component list (`(String first, int second)`).
pub(crate) fn record_components(items: Vec<CodeBlock>) -> CodeBlock {
    delimited_list_with_indent("(", ")", 2, items)
}

/// Build a Java `Type name` pair whose continuation indent is `+2x`, causing
/// an overflowing compound `Type` to indent its inner `<...>` arguments at
/// `+4x` while placing `name` at `+2x`.
pub(crate) fn type_and_name(type_block: CodeBlock, name: &str) -> CodeBlock {
    let mut nodes = Vec::with_capacity(type_block.nodes.len() + 6);
    nodes.push(CodeNode::Indent);
    nodes.push(CodeNode::Indent);
    nodes.extend(type_block.nodes);
    nodes.push(CodeNode::SoftBreak);
    nodes.push(CodeNode::Literal(name.to_owned()));
    nodes.push(CodeNode::Dedent);
    nodes.push(CodeNode::Dedent);
    CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::consistent(
            LayoutBreakMode::Space,
            "",
            "",
            "",
            "",
            nodes,
        ))],
    }
}

/// Build the 3-tier Java `<op> rhs` layout (` <op> rhs` -> ` <op>\n        rhs`
/// -> ` <op>\n        wrapped_rhs`) for `=` and compound assignments.
pub(crate) fn attached_assignment_rhs(operator: &str, rhs: CodeBlock) -> CodeBlock {
    let rhs = rhs.for_inline_composition();
    if rhs.contains_opaque_multiline() {
        return CodeBlock {
            nodes: vec![
                CodeNode::Literal(format!(" {operator} ")),
                CodeNode::Nested(rhs),
            ],
        };
    }
    three_tier_prefixed(
        &format!(" {operator} "),
        &format!(" {operator}"),
        2,
        rhs.nodes,
    )
}

/// Build a Java field `Type name[ = initializer]` body.
///
/// When an initializer is present and `Type name` overflows onto a `+2x`
/// continuation line, the break cascades into the initializer so any further
/// break after `=` indents at `+4x` relative to the declaration line.
pub(crate) fn field_declaration(
    field_type: TypeName,
    escaped_name: &str,
    initializer: Option<CodeBlock>,
) -> CodeBlock {
    let type_name_block = type_and_name(
        CodeBlock {
            nodes: vec![CodeNode::TypeRef(field_type)],
        },
        escaped_name,
    );
    let Some(initializer) = initializer else {
        return type_name_block;
    };
    let initializer = initializer.for_inline_composition();
    if initializer.contains_opaque_multiline() {
        let mut nodes = type_name_block.nodes;
        nodes.push(CodeNode::Literal(" = ".to_owned()));
        nodes.push(CodeNode::Nested(initializer));
        return CodeBlock { nodes };
    }
    let rhs = attached_assignment_rhs("=", initializer);
    cascade_indent_to_tail(type_name_block, rhs, 2)
}

fn clause_list(keyword: &str, items: Vec<CodeBlock>) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock { nodes: Vec::new() };
    }
    let count = items.len();
    let mut iter = items.into_iter();
    let first = iter.next().expect("non-empty clause list has first item");
    let mut body = Vec::new();
    body.push(CodeNode::Literal(format!("{keyword} ")));
    body.extend(first.nodes);
    if count > 1 {
        body.push(CodeNode::Literal(",".to_owned()));
        body.push(CodeNode::Indent);
        body.push(CodeNode::Indent);
        for (index, item) in iter.enumerate() {
            body.push(CodeNode::SoftBreak);
            body.extend(item.nodes);
            if index + 2 < count {
                body.push(CodeNode::Literal(",".to_owned()));
            }
        }
        body.push(CodeNode::Dedent);
        body.push(CodeNode::Dedent);
    }

    three_tier_prefixed(" ", "", 2, body)
}

fn enum_implements_clause(items: Vec<CodeBlock>) -> CodeBlock {
    if items.len() <= 1 {
        return clause_list("implements", items);
    }
    let fill_group = LayoutBlock::new(
        LayoutGroupMode::Independent,
        LayoutBreakMode::Space,
        "",
        "",
        "",
        "",
        comma_separated(items),
    );
    let body = vec![
        CodeNode::Literal("implements".to_owned()),
        CodeNode::Indent,
        CodeNode::Indent,
        CodeNode::SoftBreak,
        CodeNode::Layout(fill_group),
        CodeNode::Dedent,
        CodeNode::Dedent,
    ];
    three_tier_prefixed(" ", "", 2, body)
}

/// Wrap a choice layout in a plain `Consistent` group so [`cascade_break_to_sibling`]
/// fires whenever the choice leaves its flat Tier-1 candidate (both Tier 2 and Tier 3).
fn group_for_cascade(block: CodeBlock) -> CodeBlock {
    CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::consistent(
            LayoutBreakMode::Space,
            "",
            "",
            "",
            "",
            block.nodes,
        ))],
    }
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

fn cascade_indent_to_tail(first: CodeBlock, tail: CodeBlock, extra_indent: usize) -> CodeBlock {
    let mut combined = first.nodes;
    combined.extend(tail.nodes);
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
        .with_group_binding(GroupBinding::CascadeIndentToTail { extra_indent });
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

/// Build the opening header of a Java `class`, `interface`, or `enum`
/// declaration, including generic type parameters, `extends`, `implements`,
/// and `{` (or `{}` for an empty body).
pub(crate) fn type_declaration_header(
    prefix: String,
    type_params: Vec<CodeBlock>,
    extends: Vec<CodeBlock>,
    implements: Vec<CodeBlock>,
    kind: JavaTypeDeclKind,
    emptiness: BodyEmptiness,
) -> CodeBlock {
    let has_heritage = !extends.is_empty() || !implements.is_empty();
    let generics_indent = if has_heritage { 4 } else { 2 };
    let generics = type_parameters(type_params, generics_indent);

    let extends_block = (!extends.is_empty()).then(|| clause_list("extends", extends));
    let implements_block = (!implements.is_empty()).then(|| match kind {
        JavaTypeDeclKind::Enum => enum_implements_clause(implements),
        JavaTypeDeclKind::ClassOrInterface => clause_list("implements", implements),
    });

    let mut nodes = vec![CodeNode::Literal(prefix)];
    match (generics.is_empty(), extends_block, implements_block) {
        (true, None, None) => {}
        (false, None, None) => nodes.extend(generics.nodes),
        (true, Some(ext), None) => nodes.extend(ext.nodes),
        (true, None, Some(imp)) => nodes.extend(imp.nodes),
        (true, Some(ext), Some(imp)) => {
            // Direct Choice cascade: keep `implements` inline when `extends`
            // stays flat or on a single Tier-2 line, and force `implements`
            // onto its own `+2x` line when `extends` wraps across lines.
            nodes.extend(cascade_break_to_sibling(ext, imp).nodes);
        }
        (false, Some(ext), None) => {
            nodes.extend(cascade_break_to_sibling(group_for_cascade(generics), ext).nodes);
        }
        (false, None, Some(imp)) => {
            nodes.extend(cascade_break_to_sibling(group_for_cascade(generics), imp).nodes);
        }
        (false, Some(ext), Some(imp)) => {
            let generics_and_ext = cascade_break_to_sibling(group_for_cascade(generics), ext);
            nodes.extend(cascade_break_to_sibling(generics_and_ext, imp).nodes);
        }
    }
    nodes.push(CodeNode::Literal(match emptiness {
        BodyEmptiness::Empty => " {}".to_owned(),
        BodyEmptiness::NonEmpty => " {".to_owned(),
    }));
    CodeBlock { nodes }
}

/// Build the structured Java method or constructor signature following the
/// modifier prefix (`[<T>] [Ret] name(params)[ throws E1, E2][ suffixes]{ | {} | ;}`).
pub(crate) fn function_signature_tail(parts: FunctionSignatureParts<'_>) -> CodeBlock {
    let FunctionSignatureParts {
        type_params,
        return_type,
        name,
        params,
        throws,
        suffixes,
        terminator,
    } = parts;

    let mut tail_nodes = if throws.is_empty() {
        parameters(params).nodes
    } else if params.is_empty() {
        let mut nodes = parameters(params).nodes;
        nodes.extend(clause_list("throws", throws).nodes);
        nodes
    } else {
        // Direct Choice cascade: keep `throws` inline when parameters fit flat
        // or on a single Tier-2 `AllLinesFlat` line, and force `throws` onto
        // its own `+2x` line when parameters wrap across multiple lines.
        cascade_break_to_sibling(parameters(params), clause_list("throws", throws)).nodes
    };
    for suffix in suffixes {
        tail_nodes.push(CodeNode::Literal(format!(" {suffix}")));
    }
    tail_nodes.push(CodeNode::Literal(terminator.to_owned()));
    let params_and_tail = CodeBlock { nodes: tail_nodes };

    if type_params.is_empty() {
        return match return_type {
            None => {
                let mut nodes = vec![CodeNode::Literal(name.to_owned())];
                nodes.extend(params_and_tail.nodes);
                CodeBlock { nodes }
            }
            Some(ret) => {
                let ret_and_name = type_and_name(
                    CodeBlock {
                        nodes: vec![CodeNode::TypeRef(ret)],
                    },
                    name,
                );
                cascade_indent_to_tail(ret_and_name, params_and_tail, 2)
            }
        };
    }

    let generics = type_parameters(type_params, 4);
    let after_generics = match return_type {
        Some(ret) => {
            type_and_name(
                CodeBlock {
                    nodes: vec![CodeNode::TypeRef(ret)],
                },
                name,
            )
            .nodes
        }
        None => vec![CodeNode::Literal(name.to_owned())],
    };
    let mut head_nodes = Vec::with_capacity(generics.nodes.len() + after_generics.len() + 5);
    head_nodes.extend(generics.nodes);
    head_nodes.push(CodeNode::Indent);
    head_nodes.push(CodeNode::Indent);
    head_nodes.push(CodeNode::SoftBreak);
    head_nodes.extend(after_generics);
    head_nodes.push(CodeNode::Dedent);
    head_nodes.push(CodeNode::Dedent);
    let head = CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::consistent(
            LayoutBreakMode::Space,
            "",
            "",
            "",
            "",
            head_nodes,
        ))],
    };
    cascade_indent_to_tail(head, params_and_tail, 2)
}

/// Build a Java sealed closed-sum record case (`record Name(...) implements Sum {}`),
/// cascading only a multi-line Tier-3 broken component list into `implements Sum`.
pub(crate) fn closed_sum_record_case(
    case_name: &str,
    components: CodeBlock,
    sum_name: &str,
) -> CodeBlock {
    let implements = clause_list(
        "implements",
        vec![CodeBlock {
            nodes: vec![CodeNode::Literal(sum_name.to_owned())],
        }],
    );
    let mut nodes = vec![CodeNode::Literal(format!("record {case_name}"))];
    nodes.extend(cascade_break_to_sibling(components, implements).nodes);
    nodes.push(CodeNode::Literal(" {}".to_owned()));
    CodeBlock { nodes }
}

/// Build the header line of a Java sealed closed-sum unit case
/// (`enum Name implements Sum {`).
pub(crate) fn closed_sum_unit_header(case_name: &str, sum_name: &str) -> CodeBlock {
    let implements = clause_list(
        "implements",
        vec![CodeBlock {
            nodes: vec![CodeNode::Literal(sum_name.to_owned())],
        }],
    );
    let mut nodes = vec![CodeNode::Literal(format!("enum {case_name}"))];
    nodes.extend(implements.nodes);
    nodes.push(CodeNode::Literal(" {".to_owned()));
    CodeBlock { nodes }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::java::Java;

    #[test]
    fn degenerate_containers_stay_valid_without_panicking() {
        let java = Java::new();
        assert_eq!(
            delimited_nodes(JavaListKind::Paren, vec![])
                .render_standalone(&java, 80)
                .unwrap(),
            "()"
        );
        assert_eq!(
            type_arguments(vec![]).render_standalone(&java, 80).unwrap(),
            "<>"
        );
        assert_eq!(
            type_parameters(vec![], 2)
                .render_standalone(&java, 80)
                .unwrap(),
            ""
        );
        assert_eq!(
            parameters(vec![]).render_standalone(&java, 80).unwrap(),
            "()"
        );
        assert_eq!(
            arguments(vec![]).render_standalone(&java, 80).unwrap(),
            "()"
        );
        assert_eq!(
            record_components(vec![])
                .render_standalone(&java, 80)
                .unwrap(),
            "()"
        );
        assert_eq!(
            clause_list("throws", vec![])
                .render_standalone(&java, 80)
                .unwrap(),
            ""
        );
        assert_eq!(
            enum_implements_clause(vec![])
                .render_standalone(&java, 80)
                .unwrap(),
            ""
        );
    }

    #[test]
    fn attached_assignment_and_field_declaration_preserve_opaque_multiline_strings() {
        let java = Java::new();
        let opaque = CodeBlock::of(
            "%V",
            (crate::code_block::VerbatimStrArg("line1\nline2".to_owned()),),
        )
        .unwrap();
        assert_eq!(
            attached_assignment_rhs("=", opaque.clone())
                .render_standalone(&java, 12)
                .unwrap(),
            " = \"line1\\nline2\""
        );
        assert_eq!(
            attached_assignment_rhs("+=", opaque)
                .render_standalone(&java, 12)
                .unwrap(),
            " += \"line1\\nline2\""
        );
        let raw_multiline = CodeBlock {
            nodes: vec![CodeNode::VerbatimStr("a\nb".to_owned())],
        };
        let rendered =
            field_declaration(TypeName::primitive("String"), "text", Some(raw_multiline))
                .render_standalone(&java, 80)
                .unwrap();
        assert_eq!(rendered, "String text = \"a\\nb\"");
    }

    #[test]
    fn type_declaration_header_handles_multi_extends_and_implements_cascade() {
        let java = Java::new();
        let header = type_declaration_header(
            "public class Demo".to_owned(),
            vec![],
            vec![
                CodeBlock::of("FirstBase", ()).unwrap(),
                CodeBlock::of("SecondBase", ()).unwrap(),
            ],
            vec![CodeBlock::of("ImplA", ()).unwrap()],
            JavaTypeDeclKind::ClassOrInterface,
            BodyEmptiness::Empty,
        );
        assert_eq!(
            header.render_standalone(&java, 80).unwrap(),
            "public class Demo extends FirstBase, SecondBase implements ImplA {}"
        );
        assert_eq!(
            header.render_standalone(&java, 40).unwrap(),
            "public class Demo\n        extends FirstBase, SecondBase\n        implements ImplA {}"
        );

        let generic_extends = type_declaration_header(
            "public class Box".to_owned(),
            vec![CodeBlock::of("T", ()).unwrap()],
            vec![CodeBlock::of("Base", ()).unwrap()],
            vec![],
            JavaTypeDeclKind::ClassOrInterface,
            BodyEmptiness::Empty,
        );
        assert_eq!(
            generic_extends.render_standalone(&java, 80).unwrap(),
            "public class Box<T> extends Base {}"
        );

        let generic_implements = type_declaration_header(
            "public class Box".to_owned(),
            vec![CodeBlock::of("T", ()).unwrap()],
            vec![],
            vec![CodeBlock::of("Runnable", ()).unwrap()],
            JavaTypeDeclKind::ClassOrInterface,
            BodyEmptiness::Empty,
        );
        assert_eq!(
            generic_implements.render_standalone(&java, 80).unwrap(),
            "public class Box<T> implements Runnable {}"
        );
    }

    #[test]
    fn empty_params_with_throws_and_suffixes_render_cleanly() {
        let java = Java::new();
        let block = function_signature_tail(FunctionSignatureParts {
            type_params: vec![],
            return_type: Some(TypeName::primitive("void")),
            name: "close",
            params: vec![],
            throws: vec![CodeBlock::of("IOException", ()).unwrap()],
            suffixes: &["/* marker */".to_owned()],
            terminator: ";",
        });
        assert_eq!(
            block.render_standalone(&java, 80).unwrap(),
            "void close() throws IOException /* marker */;"
        );
    }
}
