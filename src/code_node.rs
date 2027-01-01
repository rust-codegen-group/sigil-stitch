//! Structured source-tree nodes used by [`CodeBlock`].
//!
//! `CodeNode` is the structured node model used by [`CodeBlock`].
//! Each node is self-contained — type references, names, and nested blocks are
//! stored inline rather than in a separate argument vector. This enables natural
//! tree traversal for import collection, structural transformation, and rendering.

use crate::code_block::{Arg, CodeBlock, FormatPart, Specifier};
use crate::error::{FormatError, SigilStitchError};
use crate::float_value::FloatValue;
use crate::type_name::TypeName;

/// Structural role of a control-flow block.
///
/// This is a language-neutral label only. It carries **what** a block is, not
/// how any language renders it. Language adapters map the label to their own
/// openers and closers locally.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum BlockIntent {
    /// A block without a recognized language-specific role.
    Generic,
    /// An `if` block.
    If,
    /// An `elif` / `elseif` / `elsif` / `else if` branch.
    ElseIf,
    /// A bare `else` branch.
    Else,
    /// A `for` loop.
    For,
    /// A `while` loop.
    While,
    /// An `until` loop.
    Until,
    /// A `case` block.
    Case,
    /// A `match` expression/statement block.
    Match,
    /// A `try` block.
    Try,
    /// A `class` declaration body.
    Class,
    /// An `instance` declaration body.
    Instance,
    /// A `module` declaration body.
    Module,
    /// A `module type` / signature declaration body.
    ModuleType,
    /// A `do` block.
    Do,
    /// A function or method body.
    Function,
    /// A lambda expression body.
    Lambda,
}

impl BlockIntent {
    /// Classify a builder control-flow condition from its raw format string.
    ///
    /// This is deliberately language-neutral and policy-free. It recognizes
    /// static leading tokens only; language adapters decide what to do with
    /// the resulting label.
    pub(crate) fn classify_condition(condition: &str) -> Self {
        let trimmed = condition.trim();
        if trimmed.is_empty() {
            return Self::Generic;
        }

        let words: Vec<&str> = trimmed.split_whitespace().collect();
        let first = words.first().copied().unwrap_or_default();
        match first {
            "if" => Self::If,
            "elif" | "elseif" | "elsif" => Self::ElseIf,
            "else" => {
                if words.get(1) == Some(&"if") {
                    Self::ElseIf
                } else {
                    Self::Else
                }
            }
            "for" => Self::For,
            "while" => Self::While,
            "until" => Self::Until,
            "case" => Self::Case,
            "match" => Self::Match,
            "try" => Self::Try,
            "class" => Self::Class,
            "instance" => Self::Instance,
            "do" => Self::Do,
            "module" => {
                if words.get(1) == Some(&"type") {
                    Self::ModuleType
                } else {
                    Self::Module
                }
            }
            "go" => {
                if words
                    .get(1)
                    .is_some_and(|word| *word == "func" || word.starts_with("func("))
                {
                    Self::Function
                } else {
                    Self::Generic
                }
            }
            "function" | "func" | "fn" | "def" | "fun" => Self::Function,
            _ => {
                if trimmed.ends_with(" do") {
                    Self::Do
                } else if let Some(intent) = embedded_control_intent(trimmed) {
                    intent
                } else if looks_like_lambda_condition(trimmed) {
                    Self::Lambda
                } else {
                    Self::Generic
                }
            }
        }
    }
}

/// Recognize control-flow roles embedded after a leading binding.
///
/// OCaml's idiomatic `let describe x = match v with` starts with `let`, so
/// the leading-token classifier above cannot see the `match`. Keep this probe
/// conservative: it only fires when the condition ends in the OCaml `with`
/// marker and contains a standalone `match` or `try` word.
fn embedded_control_intent(condition: &str) -> Option<BlockIntent> {
    if !condition.ends_with(" with") {
        return None;
    }
    if condition.contains(" match ") {
        Some(BlockIntent::Match)
    } else if condition.contains(" try ") {
        Some(BlockIntent::Try)
    } else {
        None
    }
}

/// Returns true when a raw builder condition has a conservative C++-style
/// lambda capture shape. Control keywords are classified before this probe.
fn looks_like_lambda_condition(condition: &str) -> bool {
    if condition.starts_with('[') {
        return true;
    }

    let Some(rest) = condition.strip_prefix("return ") else {
        let Some((_, after_eq)) = condition.split_once('=') else {
            return false;
        };
        let after_eq = after_eq.trim_start();
        if !after_eq.starts_with('[') {
            return false;
        }
        return capture_followed_by_parens(after_eq);
    };

    if !rest.starts_with('[') {
        return false;
    }
    capture_followed_by_parens(rest)
}

fn capture_followed_by_parens(after_capture_start: &str) -> bool {
    let Some(close) = after_capture_start.find(']') else {
        return false;
    };
    after_capture_start[close + 1..].contains('(')
}

/// A grammar-neutral layout capsule carried inside a [`CodeNode`].
///
/// The fields are intentionally private: language adapters and macro codegen
/// choose layout through crate-owned constructors, while the source tree keeps
/// the complete layout decision available to rewrite, validation, import
/// collection, and rendering. The derived representation is same-version data,
/// not a stable serialized wire protocol.
#[doc(hidden)]
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LayoutBlock {
    recipe: LayoutRecipe,
    nodes: Vec<CodeNode>,
}

/// Grammar-neutral policy for emitting a delimiter group's trailing comma.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum TrailingCommaPolicy {
    /// Never emit a trailing comma.
    Never,
    /// Emit the comma only when the layout group is broken.
    IfBroken,
    /// Emit the comma and force the group onto its broken path.
    Always,
}
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TabRowMode {
    /// Keep column breaks recorded on the row's first line, drop breaks owned by
    /// this row on subsequent lines, and flush alignment after the row ends.
    FlushAfterMultiline,
    /// When the row spans multiple lines, drop all breaks owned by this row and
    /// flush alignment both before and after the row.
    SingleLineOnly,
}

#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TabColumnKind {
    /// Emit one space and always record a tabular column break.
    Space,
    /// Emit one space and record a tabular column break only when the enclosing
    /// layout container is expanded.
    SpaceWhenExpanded,
    /// Emit zero bytes by default and expand to column padding (at least one
    /// space) only when another row in the same contiguous column sub-run has
    /// active content in this column.
    OptionalSpacer,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) enum LayoutRecipe {
    /// Ordinary, coupled-edge, or separate-edge layout group.
    Group(GroupRecipe),
    /// Ordered multi-candidate layout sharing `nodes` via `Op::Call`.
    Choice(ChoiceRecipe),
    /// Deferred line-end suffix emitted before the next real line break,
    /// `LineSuffixBoundary`, or end of document.
    LineSuffix(LineSuffixRecipe),
    /// Flush boundary for pending line suffixes (`nodes` must be empty).
    LineSuffixBoundary,
    /// Alignable tabular column break (`nodes` must be empty).
    TabColumn { kind: TabColumnKind },
    /// Scoped tabular alignment row with balanced direct `Indent`/`Dedent`.
    TabRow { mode: TabRowMode },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct GroupRecipe {
    pub(crate) group_mode: LayoutGroupMode,
    pub(crate) break_mode: LayoutBreakMode,
    #[serde(default)]
    pub(crate) custom_flat_break: Option<String>,
    #[serde(default)]
    pub(crate) edge_mode: GroupEdgeMode,
    #[serde(default)]
    pub(crate) group_binding: GroupBinding,
    pub(crate) trailing_comma: TrailingCommaPolicy,
    #[serde(default)]
    pub(crate) trailing_separator: Option<String>,
    #[serde(default)]
    pub(crate) force_break: bool,
    pub(crate) flat_prefix: String,
    pub(crate) flat_suffix: String,
    pub(crate) broken_prefix: String,
    pub(crate) broken_suffix: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum GroupBinding {
    #[default]
    Own,
    /// Adopt a direct child `Layout(Group)` (or single-layer `Nested([Layout(Group)])`)
    /// so it shares this group's `GroupId` without affecting grandchildren.
    AdoptDirectChild,
    /// When the first direct child `Layout(Group)` or `Layout(Choice)` breaks
    /// (for a `Choice`, when it selects its terminal `Fallback`), cascade its
    /// break decision into the immediately following sibling `Layout` without
    /// forcing the first container to break when only the tail overflows.
    CascadeBreakToTail,
    /// Observe every broken `Op::Group` along the direct trailing spine of the
    /// leading child `Layout`, adding `extra_indent` base-indent levels onto
    /// the remaining sibling nodes for each group on that spine that broke.
    CascadeIndentToTail { extra_indent: usize },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum GroupEdgeMode {
    #[default]
    None,
    /// Opening and closing continuation edges share this group's break decision.
    Coupled(CoupledEdgeShape),
    /// Outer `Consistent(Empty)` group owns prefix/suffix and opening/closing edges,
    /// while an inner group owns item breaks and trailing separator.
    SeparateInner,
}

/// Constrained coupled-edge shapes guaranteeing matched continuation scopes.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum CoupledEdgeShape {
    /// Symmetric open/close continuation (`Indent(+1)` + `SoftLine(Empty)` ... `Dedent(-1)` + `SoftLine(Empty)`).
    Enclosed {
        #[serde(default)]
        broken_leading_prefix: String,
    },
    /// Open continuation without a closing break (`Indent(+1)` + `SoftLine(Empty)` ... `Dedent(-1)`).
    IndentedOpen {
        #[serde(default)]
        broken_leading_prefix: String,
    },
    /// Already inside an indented slot: emit `broken_leading_prefix` on broken path only.
    InlineLeading {
        #[serde(default)]
        broken_leading_prefix: String,
    },
    /// First child stays on the current line while subsequent children indent
    /// by one conditional level when broken standalone; when adopted by an
    /// `IndentedOpen` parent that prefixes the first child, the first child's
    /// internal continuations indent by one conditional level instead.
    HangingContinuation,
}

impl CoupledEdgeShape {
    pub(crate) fn broken_leading_prefix(&self) -> &str {
        match self {
            Self::Enclosed {
                broken_leading_prefix,
            }
            | Self::IndentedOpen {
                broken_leading_prefix,
            }
            | Self::InlineLeading {
                broken_leading_prefix,
            } => broken_leading_prefix,
            Self::HangingContinuation => "",
        }
    }

    pub(crate) fn indents_body(&self) -> bool {
        matches!(self, Self::Enclosed { .. } | Self::IndentedOpen { .. })
    }

    pub(crate) fn breaks_before_close(&self) -> bool {
        matches!(self, Self::Enclosed { .. })
    }
}

/// Ordered multi-candidate layout guaranteeing at least one leading candidate
/// and a single terminal fallback candidate.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct ChoiceRecipe {
    pub(crate) force_fallback: bool,
    pub(crate) body_break_mode: LayoutBreakMode,
    pub(crate) leading: Vec<LeadingCandidateTemplate>,
    pub(crate) fallback: FallbackTemplate,
    /// Optional suffix override for candidate 0 when an enclosing
    /// [`GroupBinding::CascadeBreakToTail`] source group broke.
    ///
    /// When `None`, a broken cascade source rejects candidate 0 via
    /// `BreakParent`. When `Some(suffix)`, candidate 0 stays eligible and
    /// switches its suffix from `leading[0].suffix` to `suffix` via `IfBreak`.
    #[serde(default)]
    pub(crate) cascade_broken_suffix: Option<String>,
}

impl ChoiceRecipe {
    pub(crate) fn new(
        body_break_mode: LayoutBreakMode,
        force_fallback: bool,
        leading: Vec<LeadingCandidateTemplate>,
        fallback: FallbackTemplate,
    ) -> Self {
        debug_assert!(
            !leading.is_empty(),
            "ChoiceRecipe requires at least one leading candidate"
        );
        Self {
            force_fallback,
            body_break_mode,
            leading,
            fallback,
            cascade_broken_suffix: None,
        }
    }

    pub(crate) fn with_cascade_broken_suffix(mut self, suffix: impl Into<String>) -> Self {
        self.cascade_broken_suffix = Some(suffix.into());
        self
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct LeadingCandidateTemplate {
    pub(crate) fit: LeadingCandidateFit,
    pub(crate) prefix: String,
    pub(crate) suffix: String,
    pub(crate) edge_wrap: CandidateEdgeWrap,
    #[serde(default)]
    pub(crate) trailing_separator: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum LeadingCandidateFit {
    Flat,
    AllLines,
    /// Deterministic multi-line candidate probed and executed in `(Mode::Flat, single_line: true)`:
    /// inner dynamic groups stay flat while explicit hard breaks advance to subsequent lines that
    /// are each validated against the target width.
    AllLinesFlat,
    Adaptive {
        flat_body_soft_breaks: bool,
    },
    /// Adaptive candidate that validates only its first line and commits once
    /// that line breaks within width (preventing over-width lines inside a
    /// compound body from rolling back an outer assignment or constraint edge).
    AdaptiveFirstLine {
        flat_body_soft_breaks: bool,
    },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct FallbackTemplate {
    pub(crate) prefix: String,
    pub(crate) suffix: String,
    pub(crate) edge_wrap: CandidateEdgeWrap,
    #[serde(default)]
    pub(crate) trailing_separator: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum CandidateEdgeWrap {
    None,
    HardLineIndented {
        extra_indent: usize,
        break_before_suffix: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct LineSuffixRecipe {
    #[serde(default)]
    pub(crate) width_mode: SuffixWidthMode,
    #[serde(default)]
    pub(crate) break_policy: SuffixBreakPolicy,
    #[serde(default)]
    pub(crate) leading_tab_column: bool,
}

/// Whether a deferred line suffix forces its enclosing group to break.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SuffixBreakPolicy {
    #[default]
    KeepParent,
    BreakParent,
}

impl SuffixBreakPolicy {
    pub(crate) fn breaks_parent(self) -> bool {
        matches!(self, Self::BreakParent)
    }
}

#[doc(hidden)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SuffixWidthMode {
    #[default]
    IgnoreWidth,
    MeasureWidth,
    /// Delegate to `RendererLang::comment_layout()` on the first comment in the suffix.
    FromCommentLayout,
}

#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LayoutGroupMode {
    Independent,
    Consistent,
}

#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LayoutBreakMode {
    Space,
    Empty,
}

#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LayoutEdgeMode {
    Plain,
    WithBreaks,
    Coupled,
}

#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LayoutForceBreak {
    Automatic,
    Forced,
}

impl GroupRecipe {
    pub(crate) fn new(
        group_mode: LayoutGroupMode,
        break_mode: LayoutBreakMode,
        flat_prefix: impl Into<String>,
        flat_suffix: impl Into<String>,
        broken_prefix: impl Into<String>,
        broken_suffix: impl Into<String>,
    ) -> Self {
        Self {
            group_mode,
            break_mode,
            custom_flat_break: None,
            edge_mode: GroupEdgeMode::None,
            group_binding: GroupBinding::Own,
            trailing_comma: TrailingCommaPolicy::Never,
            trailing_separator: None,
            force_break: false,
            flat_prefix: flat_prefix.into(),
            flat_suffix: flat_suffix.into(),
            broken_prefix: broken_prefix.into(),
            broken_suffix: broken_suffix.into(),
        }
    }

    pub(crate) fn trailing_separator(&self) -> &str {
        self.trailing_separator.as_deref().unwrap_or(",")
    }

    pub(crate) fn force_break(&self) -> bool {
        self.force_break || self.trailing_comma == TrailingCommaPolicy::Always
    }
}

impl LayoutBlock {
    pub(crate) fn new(
        group_mode: LayoutGroupMode,
        break_mode: LayoutBreakMode,
        flat_prefix: impl Into<String>,
        flat_suffix: impl Into<String>,
        broken_prefix: impl Into<String>,
        broken_suffix: impl Into<String>,
        nodes: Vec<CodeNode>,
    ) -> Self {
        Self {
            recipe: LayoutRecipe::Group(GroupRecipe::new(
                group_mode,
                break_mode,
                flat_prefix,
                flat_suffix,
                broken_prefix,
                broken_suffix,
            )),
            nodes,
        }
    }

    pub(crate) fn consistent(
        break_mode: LayoutBreakMode,
        flat_prefix: impl Into<String>,
        flat_suffix: impl Into<String>,
        broken_prefix: impl Into<String>,
        broken_suffix: impl Into<String>,
        nodes: Vec<CodeNode>,
    ) -> Self {
        Self::new(
            LayoutGroupMode::Consistent,
            break_mode,
            flat_prefix,
            flat_suffix,
            broken_prefix,
            broken_suffix,
            nodes,
        )
    }

    pub(crate) fn choice(recipe: ChoiceRecipe, nodes: Vec<CodeNode>) -> Self {
        Self {
            recipe: LayoutRecipe::Choice(recipe),
            nodes,
        }
    }

    pub(crate) fn line_suffix(
        width_mode: SuffixWidthMode,
        break_policy: SuffixBreakPolicy,
        nodes: Vec<CodeNode>,
    ) -> Self {
        Self {
            recipe: LayoutRecipe::LineSuffix(LineSuffixRecipe {
                width_mode,
                break_policy,
                leading_tab_column: false,
            }),
            nodes,
        }
    }

    pub(crate) fn aligned_line_suffix(
        width_mode: SuffixWidthMode,
        break_policy: SuffixBreakPolicy,
        nodes: Vec<CodeNode>,
    ) -> Self {
        Self {
            recipe: LayoutRecipe::LineSuffix(LineSuffixRecipe {
                width_mode,
                break_policy,
                leading_tab_column: true,
            }),
            nodes,
        }
    }

    pub(crate) fn line_suffix_boundary() -> Self {
        Self {
            recipe: LayoutRecipe::LineSuffixBoundary,
            nodes: Vec::new(),
        }
    }

    pub(crate) fn tab_column(kind: TabColumnKind) -> Self {
        Self {
            recipe: LayoutRecipe::TabColumn { kind },
            nodes: Vec::new(),
        }
    }

    pub(crate) fn tab_row(mode: TabRowMode, nodes: Vec<CodeNode>) -> Self {
        Self {
            recipe: LayoutRecipe::TabRow { mode },
            nodes,
        }
    }

    pub(crate) fn recipe(&self) -> &LayoutRecipe {
        &self.recipe
    }

    pub(crate) fn with_custom_flat_break(mut self, flat_break: impl Into<String>) -> Self {
        if let LayoutRecipe::Group(group) = &mut self.recipe {
            group.custom_flat_break = Some(flat_break.into());
        }
        self
    }

    pub(crate) fn with_group_binding(mut self, binding: GroupBinding) -> Self {
        if let LayoutRecipe::Group(group) = &mut self.recipe {
            group.group_binding = binding;
        }
        self
    }

    pub(crate) fn with_trailing_comma(mut self, trailing_comma: TrailingCommaPolicy) -> Self {
        match &mut self.recipe {
            LayoutRecipe::Group(group) => {
                group.trailing_comma = trailing_comma;
                if trailing_comma == TrailingCommaPolicy::Never {
                    group.trailing_separator = None;
                }
            }
            LayoutRecipe::Choice(choice) => {
                choice.fallback.trailing_separator = (trailing_comma != TrailingCommaPolicy::Never)
                    .then(|| {
                        choice
                            .fallback
                            .trailing_separator
                            .clone()
                            .unwrap_or_else(|| ",".to_owned())
                    });
                if trailing_comma == TrailingCommaPolicy::Always {
                    choice.force_fallback = true;
                }
            }
            LayoutRecipe::LineSuffix(_)
            | LayoutRecipe::LineSuffixBoundary
            | LayoutRecipe::TabColumn { .. }
            | LayoutRecipe::TabRow { .. } => {}
        }
        self
    }

    pub(crate) fn with_trailing_separator(
        mut self,
        policy: TrailingCommaPolicy,
        separator: &str,
    ) -> Self {
        match &mut self.recipe {
            LayoutRecipe::Group(group) => {
                group.trailing_comma = policy;
                group.trailing_separator =
                    (policy != TrailingCommaPolicy::Never).then(|| separator.to_owned());
            }
            LayoutRecipe::Choice(choice) => {
                choice.fallback.trailing_separator =
                    (policy != TrailingCommaPolicy::Never).then(|| separator.to_owned());
                if policy == TrailingCommaPolicy::Always {
                    choice.force_fallback = true;
                }
            }
            LayoutRecipe::LineSuffix(_)
            | LayoutRecipe::LineSuffixBoundary
            | LayoutRecipe::TabColumn { .. }
            | LayoutRecipe::TabRow { .. } => {}
        }
        self
    }

    pub(crate) fn with_force_break(mut self, force_break: bool) -> Self {
        match &mut self.recipe {
            LayoutRecipe::Group(group) => group.force_break |= force_break,
            LayoutRecipe::Choice(choice) => choice.force_fallback |= force_break,
            LayoutRecipe::LineSuffix(_)
            | LayoutRecipe::LineSuffixBoundary
            | LayoutRecipe::TabColumn { .. }
            | LayoutRecipe::TabRow { .. } => {}
        }
        self
    }

    pub(crate) fn with_coupled_edges(self) -> Self {
        self.with_coupled_shape(CoupledEdgeShape::Enclosed {
            broken_leading_prefix: String::new(),
        })
    }

    pub(crate) fn with_coupled_shape(mut self, shape: CoupledEdgeShape) -> Self {
        if let LayoutRecipe::Group(group) = &mut self.recipe {
            group.edge_mode = GroupEdgeMode::Coupled(shape);
        }
        self
    }

    pub(crate) fn with_separate_inner_edges(mut self) -> Self {
        if let LayoutRecipe::Group(group) = &mut self.recipe {
            group.edge_mode = GroupEdgeMode::SeparateInner;
        }
        self
    }

    /// Let the child layout fit on its own before trying a surrounding continuation.
    #[cfg(test)]
    pub(crate) fn with_preferred_inner_breaks(self) -> Self {
        let LayoutRecipe::Group(group) = self.recipe else {
            return self;
        };
        let trailing_separator = (group.trailing_comma != TrailingCommaPolicy::Never)
            .then(|| group.trailing_separator().to_owned());
        let force_fallback = group.force_break();
        let recipe = ChoiceRecipe::new(
            group.break_mode,
            force_fallback,
            vec![LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Adaptive {
                    flat_body_soft_breaks: true,
                },
                prefix: group.flat_prefix,
                suffix: group.flat_suffix,
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            }],
            FallbackTemplate {
                prefix: group.broken_prefix,
                suffix: group.broken_suffix,
                edge_wrap: CandidateEdgeWrap::HardLineIndented {
                    extra_indent: 1,
                    break_before_suffix: true,
                },
                trailing_separator,
            },
        );
        Self {
            recipe: LayoutRecipe::Choice(recipe),
            nodes: self.nodes,
        }
    }

    pub(crate) fn requires_balanced_body_indent(&self) -> bool {
        match &self.recipe {
            LayoutRecipe::Group(group) => matches!(
                group.edge_mode,
                GroupEdgeMode::Coupled(_) | GroupEdgeMode::SeparateInner
            ),
            LayoutRecipe::Choice(_) | LayoutRecipe::TabRow { .. } => true,
            LayoutRecipe::LineSuffix(_)
            | LayoutRecipe::LineSuffixBoundary
            | LayoutRecipe::TabColumn { .. } => false,
        }
    }

    pub(crate) fn is_plain_cascade_container(group: &GroupRecipe) -> bool {
        group.edge_mode == GroupEdgeMode::None
            && group.flat_prefix.is_empty()
            && group.flat_suffix.is_empty()
            && group.broken_prefix.is_empty()
            && group.broken_suffix.is_empty()
            && group.trailing_comma == TrailingCommaPolicy::Never
            && !group.force_break
    }

    pub(crate) fn has_valid_edge_structure(&self) -> bool {
        match &self.recipe {
            LayoutRecipe::Group(group) => {
                if matches!(
                    group.group_binding,
                    GroupBinding::CascadeBreakToTail | GroupBinding::CascadeIndentToTail { .. }
                ) && !Self::is_plain_cascade_container(group)
                {
                    return false;
                }
                if group
                    .custom_flat_break
                    .as_deref()
                    .is_some_and(|text| text.contains(['\r', '\n', '\0']))
                {
                    return false;
                }
                if !self.requires_balanced_body_indent() {
                    return true;
                }
                has_balanced_direct_indent(&self.nodes)
            }
            LayoutRecipe::Choice(choice) => {
                !choice.leading.is_empty() && has_balanced_direct_indent(&self.nodes)
            }
            LayoutRecipe::LineSuffix(_) => is_valid_line_suffix_body(&self.nodes),
            LayoutRecipe::LineSuffixBoundary | LayoutRecipe::TabColumn { .. } => {
                self.nodes.is_empty()
            }
            LayoutRecipe::TabRow { .. } => has_balanced_direct_indent(&self.nodes),
        }
    }

    pub(crate) fn is_tail_transparent(&self) -> bool {
        matches!(
            &self.recipe,
            LayoutRecipe::Group(group)
                if group.edge_mode == GroupEdgeMode::None
                    && group.flat_suffix.is_empty()
                    && group.broken_suffix.is_empty()
                    && group.trailing_comma == TrailingCommaPolicy::Never
        ) || matches!(&self.recipe, LayoutRecipe::TabRow { .. })
    }

    pub(crate) fn is_empty_with(&self, node_is_empty: impl Fn(&CodeNode) -> bool) -> bool {
        match &self.recipe {
            LayoutRecipe::Group(group) => {
                group.flat_prefix.is_empty()
                    && group.flat_suffix.is_empty()
                    && group.broken_prefix.is_empty()
                    && group.broken_suffix.is_empty()
                    && !(group.force_break()
                        && group.trailing_comma != TrailingCommaPolicy::Never
                        && !group.trailing_separator().is_empty())
                    && match &group.edge_mode {
                        GroupEdgeMode::Coupled(shape) => shape.broken_leading_prefix().is_empty(),
                        GroupEdgeMode::None | GroupEdgeMode::SeparateInner => true,
                    }
                    && self.nodes.iter().all(node_is_empty)
            }
            LayoutRecipe::Choice(choice) => {
                choice.leading.iter().all(|candidate| {
                    candidate.prefix.is_empty()
                        && candidate.suffix.is_empty()
                        && candidate
                            .trailing_separator
                            .as_deref()
                            .is_none_or(str::is_empty)
                }) && choice.fallback.prefix.is_empty()
                    && choice.fallback.suffix.is_empty()
                    && choice
                        .fallback
                        .trailing_separator
                        .as_deref()
                        .is_none_or(str::is_empty)
                    && choice
                        .cascade_broken_suffix
                        .as_deref()
                        .is_none_or(str::is_empty)
                    && self.nodes.iter().all(node_is_empty)
            }
            LayoutRecipe::LineSuffix(_) | LayoutRecipe::TabRow { .. } => {
                self.nodes.iter().all(node_is_empty)
            }
            // Boundaries and column breaks carry layout semantics and must not be dropped as empty.
            LayoutRecipe::LineSuffixBoundary | LayoutRecipe::TabColumn { .. } => false,
        }
    }

    pub(crate) fn for_each_text_field(&self, mut f: impl FnMut(&str, &'static str)) {
        match &self.recipe {
            LayoutRecipe::Group(group) => {
                f(&group.flat_prefix, "layout flat prefix");
                f(&group.flat_suffix, "layout flat suffix");
                f(&group.broken_prefix, "layout broken prefix");
                f(&group.broken_suffix, "layout broken suffix");
                if group.trailing_comma != TrailingCommaPolicy::Never {
                    f(group.trailing_separator(), "layout trailing separator");
                }
                if let Some(flat_break) = &group.custom_flat_break {
                    f(flat_break, "layout flat break");
                }
                if let GroupEdgeMode::Coupled(shape) = &group.edge_mode {
                    f(
                        shape.broken_leading_prefix(),
                        "layout broken leading prefix",
                    );
                }
            }
            LayoutRecipe::Choice(choice) => {
                for candidate in &choice.leading {
                    f(&candidate.prefix, "layout candidate prefix");
                    f(&candidate.suffix, "layout candidate suffix");
                    if let Some(sep) = &candidate.trailing_separator {
                        f(sep, "layout candidate trailing separator");
                    }
                }
                f(&choice.fallback.prefix, "layout fallback prefix");
                f(&choice.fallback.suffix, "layout fallback suffix");
                if let Some(sep) = &choice.fallback.trailing_separator {
                    f(sep, "layout fallback trailing separator");
                }
                if let Some(suffix) = &choice.cascade_broken_suffix {
                    f(suffix, "layout cascade broken suffix");
                }
            }
            LayoutRecipe::LineSuffix(_)
            | LayoutRecipe::LineSuffixBoundary
            | LayoutRecipe::TabColumn { .. }
            | LayoutRecipe::TabRow { .. } => {}
        }
    }

    pub(crate) fn nodes(&self) -> &[CodeNode] {
        &self.nodes
    }

    pub(crate) fn nodes_mut(&mut self) -> &mut Vec<CodeNode> {
        &mut self.nodes
    }
}

fn has_balanced_direct_indent(nodes: &[CodeNode]) -> bool {
    let mut depth: usize = 0;
    for node in nodes {
        match node {
            CodeNode::Indent => {
                let Some(next) = depth.checked_add(1) else {
                    return false;
                };
                depth = next;
            }
            CodeNode::Dedent => {
                let Some(next) = depth.checked_sub(1) else {
                    return false;
                };
                depth = next;
            }
            _ => {}
        }
    }
    depth == 0
}

fn is_valid_line_suffix_body(nodes: &[CodeNode]) -> bool {
    nodes.iter().all(|node| match node {
        CodeNode::Literal(_)
        | CodeNode::InlineLiteral(_)
        | CodeNode::Comment(_)
        | CodeNode::NameRef(_)
        | CodeNode::StringLit(_)
        | CodeNode::VerbatimStr(_)
        | CodeNode::Attribute(_)
        | CodeNode::Newline
        | CodeNode::StatementBegin => true,
        CodeNode::TypeRef(_)
        | CodeNode::FloatValue(_)
        | CodeNode::Nested(_)
        | CodeNode::Layout(_)
        | CodeNode::Sequence(_)
        | CodeNode::SoftBreak
        | CodeNode::Indent
        | CodeNode::Dedent
        | CodeNode::StatementEnd
        | CodeNode::BlockOpenIntent { .. }
        | CodeNode::BlockCloseIntent { .. }
        | CodeNode::BranchCloseIntent { .. } => false,
    })
}

/// A single node in the code generation tree.
///
/// Each variant is self-contained: a type reference is `CodeNode::TypeRef(TypeName)`,
/// not a separate format tag plus a positional argument.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum CodeNode {
    /// Literal text (no interpolation).
    Literal(String),
    /// A type reference with import tracking (was `%T` + `Arg::TypeName`).
    TypeRef(TypeName),
    /// A name identifier (was `%N` + `Arg::Name`).
    NameRef(String),
    /// A string literal value, rendered with language-specific quoting
    /// (was `%S` + `Arg::StringLit`).
    StringLit(String),
    /// A verbatim string literal, rendered with minimal escaping that preserves
    /// interpolation sigils (was `%V` + `Arg::VerbatimStr`).
    VerbatimStr(String),
    /// An inline literal string (was `%L` + `Arg::Literal`).
    InlineLiteral(String),
    /// A nested code block (was `%L` + `Arg::Code`).
    Nested(CodeBlock),
    /// A nested code block with an explicit fit/break policy.
    ///
    /// The capsule keeps delimiter alternatives and semantic child nodes in
    /// the source tree without exposing a Python-specific AST.
    Layout(LayoutBlock),
    /// A comment line. Rendered as `{prefix} {text}{suffix}` using the
    /// language's comment syntax.
    Comment(String),
    /// An attribute / annotation line. Rendered with the language's annotation
    /// prefix and suffix (Rust: `#[text]`, Java/Python: `@text`, C++: `[[text]]`).
    Attribute(String),
    /// Soft line break point (`%W`). Emits a space when the enclosing layout
    /// group fits, otherwise a newline followed by the configured indentation.
    SoftBreak,
    /// Increase indent level (`%>`).
    Indent,
    /// Decrease indent level (`%<`).
    Dedent,
    /// Statement begin marker (`%[`). Triggers `ensure_indent()`.
    StatementBegin,
    /// Statement end marker (`%]`). Requests the complete language-owned
    /// statement-end suffix, which may be `;`, another suffix, or empty.
    StatementEnd,
    /// Hard newline.
    Newline,
    /// Block open delimiter carrying the condition text and its structural
    /// intent. At render time the renderer calls
    /// [`crate::lang::RendererLang::render_block_open`] for the complete
    /// target-language suffix.
    BlockOpenIntent {
        /// Raw condition format text from the matching builder call.
        condition: String,
        /// Structural role of the block.
        intent: BlockIntent,
    },
    /// Terminal block close delimiter carrying the condition text and its
    /// structural intent.
    ///
    /// Emits: the closer only (no statement-end suffix or newline — those come
    /// from `StatementEnd` and `Newline` nodes that follow).
    BlockCloseIntent {
        /// Raw condition format text from the matching builder call.
        condition: String,
        /// Structural role of the block.
        intent: BlockIntent,
    },
    /// Non-terminal block close before a branch keyword (`else`, `elif`,
    /// `catch`), carrying structural intent.
    ///
    /// Like [`CodeNode::BlockCloseIntent`] but asks
    /// [`crate::lang::RendererLang::render_branch_transition`] for the complete
    /// outgoing closer and connector whitespace before the branch keyword.
    BranchCloseIntent {
        /// Raw condition format text from the matching builder call.
        condition: String,
        /// Structural role of the block being transitioned.
        intent: BlockIntent,
    },
    /// A sequence of nodes (for grouping, e.g. a statement or control flow block).
    Sequence(Vec<CodeNode>),
    /// An exact floating value, retained until the selected language constructs
    /// its expression during source preparation. Introduced type references
    /// follow ordinary lowering before import collection.
    FloatValue(FloatValue),
}

/// Validate format arguments and combine them with parsed parts into source nodes.
pub(crate) fn parts_args_to_nodes(
    format: &str,
    parts: &[FormatPart],
    args: &[Arg],
) -> Result<Vec<CodeNode>, SigilStitchError> {
    let expected_specifiers: Vec<String> = parts
        .iter()
        .filter_map(|part| match part {
            FormatPart::Arg(spec) => Some(format!("%{}", spec.format_char())),
            _ => None,
        })
        .collect();
    if expected_specifiers.len() != args.len() {
        return Err(FormatError::FormatArgCount {
            format: format.to_string(),
            expected: expected_specifiers.len(),
            actual: args.len(),
            expected_specifiers,
            actual_arg_kinds: args.iter().map(|arg| arg.kind_name().to_string()).collect(),
        }
        .into());
    }

    let mut nodes = Vec::with_capacity(parts.len());
    let mut arg_index = 0;

    for part in parts {
        let node = match part {
            FormatPart::Literal(text) => CodeNode::Literal(text.clone()),
            FormatPart::Arg(spec) => {
                let arg = &args[arg_index];
                if !spec.matches_arg(arg) {
                    return Err(FormatError::FormatArgKind {
                        format: format.to_string(),
                        index: arg_index,
                        expected: format!("%{} ({})", spec.format_char(), spec.expected_arg_kind()),
                        actual: arg.kind_name().to_string(),
                    }
                    .into());
                }
                arg_index += 1;
                match (spec, arg) {
                    (Specifier::Type, Arg::TypeName(tn)) => CodeNode::TypeRef(tn.clone()),
                    (Specifier::Name, Arg::Name(n)) => CodeNode::NameRef(n.clone()),
                    (Specifier::StringLit, Arg::StringLit(s)) => CodeNode::StringLit(s.clone()),
                    (Specifier::VerbatimStr, Arg::VerbatimStr(s)) => {
                        CodeNode::VerbatimStr(s.clone())
                    }
                    (Specifier::Literal, Arg::Literal(s)) => CodeNode::InlineLiteral(s.clone()),
                    (Specifier::Literal, Arg::Code(block)) => CodeNode::Nested(block.clone()),
                    (Specifier::Comment, Arg::Comment(s)) => CodeNode::Comment(s.clone()),
                    _ => unreachable!("format argument compatibility checked above"),
                }
            }
            FormatPart::Wrap => CodeNode::SoftBreak,
            FormatPart::Indent => CodeNode::Indent,
            FormatPart::Dedent => CodeNode::Dedent,
            FormatPart::StatementBegin => CodeNode::StatementBegin,
            FormatPart::StatementEnd => CodeNode::StatementEnd,
            FormatPart::Newline => CodeNode::Newline,
        };
        nodes.push(node);
    }

    Ok(nodes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code_block::CodeBlock;
    use crate::type_name::TypeName;

    #[test]
    fn test_literal_conversion() {
        let parts = vec![FormatPart::Literal("hello".to_string())];
        let args = vec![];
        let nodes = parts_args_to_nodes("hello", &parts, &args).unwrap();
        assert_eq!(nodes.len(), 1);
        assert!(matches!(&nodes[0], CodeNode::Literal(s) if s == "hello"));
    }

    #[test]
    fn test_type_ref_conversion() {
        let tn = TypeName::primitive("string");
        let parts = vec![
            FormatPart::Literal("x: ".to_string()),
            FormatPart::Arg(Specifier::Type),
        ];
        let args = vec![Arg::TypeName(tn)];
        let nodes = parts_args_to_nodes("x: %T", &parts, &args).unwrap();
        assert_eq!(nodes.len(), 2);
        assert!(matches!(&nodes[0], CodeNode::Literal(s) if s == "x: "));
        assert!(matches!(&nodes[1], CodeNode::TypeRef(_)));
    }

    #[test]
    fn test_nested_block_conversion() {
        let inner = CodeBlock::of("inner()", ()).unwrap();
        let parts = vec![FormatPart::Arg(Specifier::Literal)];
        let args = vec![Arg::Code(inner)];
        let nodes = parts_args_to_nodes("%L", &parts, &args).unwrap();
        assert_eq!(nodes.len(), 1);
        assert!(matches!(&nodes[0], CodeNode::Nested(_)));
    }

    #[test]
    fn test_structural_nodes() {
        let parts = vec![
            FormatPart::Indent,
            FormatPart::StatementBegin,
            FormatPart::Literal("x".to_string()),
            FormatPart::StatementEnd,
            FormatPart::Newline,
            FormatPart::Dedent,
        ];
        let nodes = parts_args_to_nodes("%>%[x%]\n%<", &parts, &[]).unwrap();
        assert_eq!(nodes.len(), 6);
        assert!(matches!(nodes[0], CodeNode::Indent));
        assert!(matches!(nodes[1], CodeNode::StatementBegin));
        assert!(matches!(nodes[3], CodeNode::StatementEnd));
        assert!(matches!(nodes[4], CodeNode::Newline));
        assert!(matches!(nodes[5], CodeNode::Dedent));
    }

    #[test]
    fn test_soft_break_conversion() {
        let parts = vec![
            FormatPart::Literal("a".to_string()),
            FormatPart::Wrap,
            FormatPart::Literal("b".to_string()),
        ];
        let nodes = parts_args_to_nodes("a%Wb", &parts, &[]).unwrap();
        assert_eq!(nodes.len(), 3);
        assert!(matches!(nodes[1], CodeNode::SoftBreak));
    }

    #[test]
    fn classify_condition_uses_static_leading_tokens() {
        let cases = [
            ("if (x > 0)", BlockIntent::If),
            ("if (matrix[0] > 0)", BlockIntent::If),
            ("elif x", BlockIntent::ElseIf),
            ("elseif x", BlockIntent::ElseIf),
            ("elsif x", BlockIntent::ElseIf),
            ("else if x", BlockIntent::ElseIf),
            ("else", BlockIntent::Else),
            ("for i in x", BlockIntent::For),
            ("while x", BlockIntent::While),
            ("until x", BlockIntent::Until),
            ("case $x in", BlockIntent::Case),
            ("match x with", BlockIntent::Match),
            ("try", BlockIntent::Try),
            ("let describe x = match v with", BlockIntent::Match),
            ("let x = try f x with", BlockIntent::Try),
            ("let x = matching v with", BlockIntent::Generic),
            ("class Eq a", BlockIntent::Class),
            ("instance Show T", BlockIntent::Instance),
            ("module Foo", BlockIntent::Module),
            ("module type S", BlockIntent::ModuleType),
            ("do", BlockIntent::Do),
            ("main = do", BlockIntent::Do),
            ("go func()", BlockIntent::Function),
            ("func f()", BlockIntent::Function),
            ("function f()", BlockIntent::Function),
            ("auto fn = [&](int x)", BlockIntent::Lambda),
            ("return [&]()", BlockIntent::Lambda),
            ("auto fn = arr[i](x)", BlockIntent::Generic),
            ("interface User", BlockIntent::Generic),
            ("", BlockIntent::Generic),
        ];

        for (condition, expected) in cases {
            assert_eq!(
                BlockIntent::classify_condition(condition),
                expected,
                "condition: {condition:?}"
            );
        }
    }

    #[test]
    fn block_intent_nodes_round_trip_through_serde() {
        let nodes = vec![
            CodeNode::BlockOpenIntent {
                condition: "if x".to_string(),
                intent: BlockIntent::If,
            },
            CodeNode::BranchCloseIntent {
                condition: "if x".to_string(),
                intent: BlockIntent::If,
            },
            CodeNode::BlockCloseIntent {
                condition: "if x".to_string(),
                intent: BlockIntent::If,
            },
        ];
        let json = serde_json::to_string(&nodes).unwrap();
        let decoded: Vec<CodeNode> = serde_json::from_str(&json).unwrap();
        assert!(matches!(
            &decoded[0],
            CodeNode::BlockOpenIntent {
                condition,
                intent: BlockIntent::If,
            } if condition == "if x"
        ));
        assert!(matches!(
            &decoded[1],
            CodeNode::BranchCloseIntent {
                condition,
                intent: BlockIntent::If,
            } if condition == "if x"
        ));
        assert!(matches!(
            &decoded[2],
            CodeNode::BlockCloseIntent {
                condition,
                intent: BlockIntent::If,
            } if condition == "if x"
        ));
    }

    #[test]
    fn test_mixed_args_conversion() {
        let tn = TypeName::primitive("number");
        let parts = vec![
            FormatPart::Literal("let ".to_string()),
            FormatPart::Arg(Specifier::Name),
            FormatPart::Literal(": ".to_string()),
            FormatPart::Arg(Specifier::Type),
            FormatPart::Literal(" = ".to_string()),
            FormatPart::Arg(Specifier::StringLit),
        ];
        let args = vec![
            Arg::Name("x".to_string()),
            Arg::TypeName(tn),
            Arg::StringLit("hello".to_string()),
        ];
        let nodes = parts_args_to_nodes("let %N: %T = %S", &parts, &args).unwrap();
        assert_eq!(nodes.len(), 6);
        assert!(matches!(&nodes[1], CodeNode::NameRef(s) if s == "x"));
        assert!(matches!(&nodes[3], CodeNode::TypeRef(_)));
        assert!(matches!(&nodes[5], CodeNode::StringLit(s) if s == "hello"));
    }

    #[test]
    fn test_wrong_arg_kind_returns_error_instead_of_empty_literal() {
        let parts = vec![FormatPart::Arg(Specifier::Name)];
        let args = vec![Arg::Literal("wrong".to_string())];

        let error = parts_args_to_nodes("%N", &parts, &args).unwrap_err();
        assert!(matches!(
            error.format(),
            Some(FormatError::FormatArgKind {
                index: 0,
                expected,
                actual,
                ..
            }) if expected == "%N (Name)" && actual == "Literal"
        ));
    }

    #[test]
    fn every_specifier_accepts_only_its_documented_argument_kinds() {
        let args = vec![
            Arg::TypeName(TypeName::primitive("Value")),
            Arg::Name("value".to_string()),
            Arg::StringLit("value".to_string()),
            Arg::VerbatimStr("value".to_string()),
            Arg::Literal("value".to_string()),
            Arg::Code(CodeBlock::of("", ()).unwrap()),
            Arg::Comment("value".to_string()),
        ];

        for &specifier in Specifier::all() {
            let expected_kinds: &[&str] = match specifier {
                Specifier::Type => &["TypeName"],
                Specifier::Name => &["Name"],
                Specifier::StringLit => &["StringLit"],
                Specifier::VerbatimStr => &["VerbatimStr"],
                Specifier::Literal => &["Literal", "Code"],
                Specifier::Comment => &["Comment"],
            };
            let parts = [FormatPart::Arg(specifier)];
            for arg in &args {
                let result = parts_args_to_nodes(
                    &format!("%{}", specifier.format_char()),
                    &parts,
                    std::slice::from_ref(arg),
                );
                assert_eq!(result.is_ok(), expected_kinds.contains(&arg.kind_name()));
            }
        }
    }
}
