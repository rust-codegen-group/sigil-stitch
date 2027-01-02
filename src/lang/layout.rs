//! Grammar-neutral crate-private builders for [`LayoutBlock`] capsules.
//!
//! Target-specific layout policies (delimiters, trailing comma rules, operator
//! placement, and syntax-aware wrapping) live in per-language modules such as
//! `python_layout`; this module only assembles declarative [`LayoutBlock`]
//! values without target grammar assumptions.

use crate::code_block::CodeBlock;
use crate::code_node::{
    CandidateEdgeWrap, ChoiceRecipe, CodeNode, CoupledEdgeShape, FallbackTemplate, GroupBinding,
    LayoutBlock, LayoutBreakMode, LayoutForceBreak, LayoutGroupMode, LeadingCandidateFit,
    LeadingCandidateTemplate, SuffixBreakPolicy, SuffixWidthMode, TabColumnKind, TabRowMode,
    TrailingCommaPolicy,
};

/// Flat and broken opening/closing delimiter pair for a layout capsule.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LayoutDelimiters<'a> {
    pub(crate) flat_prefix: &'a str,
    pub(crate) flat_suffix: &'a str,
    pub(crate) broken_prefix: &'a str,
    pub(crate) broken_suffix: &'a str,
}

impl<'a> LayoutDelimiters<'a> {
    pub(crate) const EMPTY: Self = Self::symmetric("", "");

    pub(crate) const fn symmetric(prefix: &'a str, suffix: &'a str) -> Self {
        Self {
            flat_prefix: prefix,
            flat_suffix: suffix,
            broken_prefix: prefix,
            broken_suffix: suffix,
        }
    }

    pub(crate) const fn asymmetric(
        flat_prefix: &'a str,
        flat_suffix: &'a str,
        broken_prefix: &'a str,
        broken_suffix: &'a str,
    ) -> Self {
        Self {
            flat_prefix,
            flat_suffix,
            broken_prefix,
            broken_suffix,
        }
    }
}

/// Whether the fallback candidate of [`prefer_inner_choice`] breaks before its closing suffix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChoiceSuffixBreak {
    SameLine,
    NewLine,
}

impl ChoiceSuffixBreak {
    pub(crate) const fn breaks_before_suffix(self) -> bool {
        matches!(self, Self::NewLine)
    }
}

/// Build a single-group layout whose opening and closing continuation edges
/// share the break decision of its items.
pub(crate) fn delimited_coupled(
    delimiters: LayoutDelimiters<'_>,
    break_mode: LayoutBreakMode,
    trailing_comma: TrailingCommaPolicy,
    trailing_separator: &str,
    nodes: Vec<CodeNode>,
) -> CodeBlock {
    let layout = LayoutBlock::consistent(
        break_mode,
        delimiters.flat_prefix,
        delimiters.flat_suffix,
        delimiters.broken_prefix,
        delimiters.broken_suffix,
        nodes,
    )
    .with_coupled_edges()
    .with_trailing_separator(trailing_comma, trailing_separator);
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

/// Build a single `LayoutBlock` whose outer edge group breaks independently
/// before its inner item group.
pub(crate) fn delimited_separate_edges(
    delimiters: LayoutDelimiters<'_>,
    inner_group_mode: LayoutGroupMode,
    inner_break_mode: LayoutBreakMode,
    trailing_comma: TrailingCommaPolicy,
    trailing_separator: &str,
    force_break: LayoutForceBreak,
    nodes: Vec<CodeNode>,
) -> CodeBlock {
    let inner_force =
        force_break == LayoutForceBreak::Forced || trailing_comma == TrailingCommaPolicy::Always;
    let layout = LayoutBlock::new(
        inner_group_mode,
        inner_break_mode,
        delimiters.flat_prefix,
        delimiters.flat_suffix,
        delimiters.broken_prefix,
        delimiters.broken_suffix,
        nodes,
    )
    .with_trailing_separator(trailing_comma, trailing_separator)
    .with_force_break(inner_force)
    .with_separate_inner_edges();
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

/// Build a two-candidate choice that prefers keeping outer delimiters flat
/// while allowing inner groups to break, falling back to an indented wrapped
/// form when any line of the preferred form overflows.
pub(crate) fn prefer_inner_choice(
    delimiters: LayoutDelimiters<'_>,
    suffix_break: ChoiceSuffixBreak,
    trailing_separator: Option<&str>,
    body_break_mode: LayoutBreakMode,
    nodes: Vec<CodeNode>,
) -> CodeBlock {
    prefer_inner_choice_with_fit(
        LeadingCandidateFit::Adaptive {
            flat_body_soft_breaks: true,
        },
        delimiters,
        suffix_break,
        trailing_separator,
        body_break_mode,
        nodes,
    )
}

/// Build a two-candidate choice that keeps outer delimiters flat whenever its
/// first line fits within width, committing on the first inner line break so
/// over-width interior lines do not trigger an outer rollback.
pub(crate) fn prefer_inner_choice_first_line(
    delimiters: LayoutDelimiters<'_>,
    suffix_break: ChoiceSuffixBreak,
    trailing_separator: Option<&str>,
    body_break_mode: LayoutBreakMode,
    nodes: Vec<CodeNode>,
) -> CodeBlock {
    prefer_inner_choice_with_fit(
        LeadingCandidateFit::AdaptiveFirstLine {
            flat_body_soft_breaks: true,
        },
        delimiters,
        suffix_break,
        trailing_separator,
        body_break_mode,
        nodes,
    )
}

fn prefer_inner_choice_with_fit(
    fit: LeadingCandidateFit,
    delimiters: LayoutDelimiters<'_>,
    suffix_break: ChoiceSuffixBreak,
    trailing_separator: Option<&str>,
    body_break_mode: LayoutBreakMode,
    nodes: Vec<CodeNode>,
) -> CodeBlock {
    let recipe = ChoiceRecipe::new(
        body_break_mode,
        false,
        vec![LeadingCandidateTemplate {
            fit,
            prefix: delimiters.flat_prefix.to_owned(),
            suffix: delimiters.flat_suffix.to_owned(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }],
        FallbackTemplate {
            prefix: delimiters.broken_prefix.to_owned(),
            suffix: delimiters.broken_suffix.to_owned(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: suffix_break.breaks_before_suffix(),
            },
            trailing_separator: trailing_separator.map(str::to_owned),
        },
    );
    CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::choice(recipe, nodes))],
    }
}

/// Punctuation attaching a right-hand side to an assignment or annotation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AttachedRhsPrefix {
    Equals,
    Colon,
    Space,
}

impl AttachedRhsPrefix {
    const fn flat(self) -> &'static str {
        match self {
            Self::Equals => " = ",
            Self::Colon => ": ",
            Self::Space => " ",
        }
    }

    const fn broken(self) -> &'static str {
        match self {
            Self::Equals => " =",
            Self::Colon => ":",
            Self::Space => "",
        }
    }
}

/// Build the 4-tier attached RHS layout shared by Rust assignments/aliases/fields
/// and C multi-item braced-initializer assignments:
///
/// 1. Single-line `Flat` (`lhs = rhs`).
/// 2. Break after `=`/`:` with flat RHS (`lhs =\n    rhs`) via `AllLinesFlat`.
/// 3. Keep line 1 attached and let compound RHS break (`lhs = rhs<\n    ...,\n>`)
///    via `AdaptiveFirstLine`.
/// 4. Break after `=`/`:` and break compound RHS (`lhs =\n    rhs<\n        ...,\n    >`).
pub(crate) fn attached_rhs(prefix: AttachedRhsPrefix, rhs: CodeBlock) -> CodeBlock {
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Flat,
                prefix: prefix.flat().to_owned(),
                suffix: String::new(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: prefix.broken().to_owned(),
                suffix: String::new(),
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
                prefix: prefix.flat().to_owned(),
                suffix: String::new(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
        ],
        FallbackTemplate {
            prefix: prefix.broken().to_owned(),
            suffix: String::new(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: false,
            },
            trailing_separator: None,
        },
        rhs.nodes,
    )
}

/// Build an ordered multi-candidate choice sharing `nodes` across all candidates.
pub(crate) fn ordered_choice(
    body_break_mode: LayoutBreakMode,
    fallback_policy: LayoutForceBreak,
    leading: Vec<LeadingCandidateTemplate>,
    fallback: FallbackTemplate,
    nodes: Vec<CodeNode>,
) -> CodeBlock {
    let recipe = ChoiceRecipe::new(
        body_break_mode,
        fallback_policy == LayoutForceBreak::Forced,
        leading,
        fallback,
    );
    CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::choice(recipe, nodes))],
    }
}

/// Build a coupled group with an explicit [`CoupledEdgeShape`].
pub(crate) fn coupled_with_shape(
    delimiters: LayoutDelimiters<'_>,
    break_mode: LayoutBreakMode,
    shape: CoupledEdgeShape,
    nodes: Vec<CodeNode>,
) -> CodeBlock {
    let layout = LayoutBlock::consistent(
        break_mode,
        delimiters.flat_prefix,
        delimiters.flat_suffix,
        delimiters.broken_prefix,
        delimiters.broken_suffix,
        nodes,
    )
    .with_coupled_shape(shape);
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

/// Couple an already-grouped leading fragment with a trailing layout choice so
/// breaking the leading group cascades into breaking the tail.
pub(crate) fn cascade_break_to_tail(block: CodeBlock) -> CodeBlock {
    let mut nodes = Vec::new();
    for node in block.nodes {
        match node {
            CodeNode::Nested(inner) if !inner.contains_opaque_multiline() => {
                nodes.extend(inner.nodes);
            }
            other => nodes.push(other),
        }
    }
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", nodes)
        .with_group_binding(GroupBinding::CascadeBreakToTail);
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

/// Build a deferred line-end suffix block.
pub(crate) fn line_suffix(
    width_mode: SuffixWidthMode,
    break_policy: SuffixBreakPolicy,
    nodes: Vec<CodeNode>,
) -> CodeBlock {
    CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::line_suffix(
            width_mode,
            break_policy,
            nodes,
        ))],
    }
}

/// Build an alignable deferred line-end suffix block whose leading single space
/// participates in tabular column alignment.
pub(crate) fn aligned_line_suffix(
    width_mode: SuffixWidthMode,
    break_policy: SuffixBreakPolicy,
    nodes: Vec<CodeNode>,
) -> CodeBlock {
    CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::aligned_line_suffix(
            width_mode,
            break_policy,
            nodes,
        ))],
    }
}

/// Build an alignable tabular column break with the given spacing/activation policy.
pub(crate) fn tab_column(kind: TabColumnKind) -> CodeBlock {
    CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::tab_column(kind))],
    }
}

/// Wrap `nodes` in a scoped tabular alignment row.
pub(crate) fn tab_row(mode: TabRowMode, nodes: Vec<CodeNode>) -> CodeBlock {
    CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::tab_row(mode, nodes))],
    }
}

/// Join items with `,` followed by a [`CodeNode::SoftBreak`].
pub(crate) fn comma_separated(items: Vec<CodeBlock>) -> Vec<CodeNode> {
    let item_count = items.len();
    let mut nodes = Vec::new();
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            nodes.push(CodeNode::SoftBreak);
        }
        nodes.extend(item.nodes);
        if index + 1 < item_count {
            nodes.push(CodeNode::Literal(",".to_owned()));
        }
    }
    nodes
}

/// Build a flush boundary for pending line suffixes.
#[cfg_attr(not(test), expect(dead_code))]
pub(crate) fn line_suffix_boundary() -> CodeBlock {
    CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::line_suffix_boundary())],
    }
}
