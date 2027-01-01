mod rewrite;

use crate::code_node::{BlockIntent, CodeNode, TrailingCommaPolicy, parts_args_to_nodes};
use crate::error::{FormatError, StructureViolation};
use crate::float_value::FloatValue;
use crate::import::ImportRef;
use crate::lang::CodeLang;
use crate::type_name::TypeName;

/// Argument-consuming format specifier kinds.
///
/// This is the single source of truth for what interpolation specifiers exist.
/// Both the library's `parse_format()` and the `sigil_quote!` macro's codegen
/// map to these same logical kinds. The macro crate cannot import this type
/// (proc-macro dependency cycle), but the format characters are shared: the
/// macro emits `%T`/`%N`/`%S`/`%L` strings that `parse_format` then parses
/// via [`Specifier::from_format_char`].
///
/// Adding a variant here without handling it in `parse_format` and
/// `parts_args_to_nodes` will cause exhaustiveness errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Specifier {
    /// `%T` / `$T` — type reference (consumes `Arg::TypeName`).
    Type,
    /// `%N` / `$N` — name identifier (consumes `Arg::Name`).
    Name,
    /// `%S` / `$S` — string literal (consumes `Arg::StringLit`).
    StringLit,
    /// `%V` / `$V` — verbatim string literal (consumes `Arg::VerbatimStr`).
    /// Escapes only structural delimiters, preserving interpolation sigils.
    VerbatimStr,
    /// `%L` / `$L` / `$C` — literal value or nested code block (consumes `Arg::Literal` or `Arg::Code`).
    Literal,
    /// `%R` / `$comment` — inline comment (consumes `Arg::Comment`).
    Comment,
}

impl Specifier {
    /// Map a format-string character to a specifier.
    ///
    /// Returns `None` for characters that are not argument-consuming specifiers
    /// (e.g. `W`, `>`, `<`, `[`, `]`, `%`).
    pub fn from_format_char(ch: char) -> Option<Self> {
        match ch {
            'T' => Some(Self::Type),
            'N' => Some(Self::Name),
            'S' => Some(Self::StringLit),
            'V' => Some(Self::VerbatimStr),
            'L' => Some(Self::Literal),
            'R' => Some(Self::Comment),
            _ => None,
        }
    }

    /// The format-string character for this specifier.
    pub fn format_char(self) -> char {
        match self {
            Self::Type => 'T',
            Self::Name => 'N',
            Self::StringLit => 'S',
            Self::VerbatimStr => 'V',
            Self::Literal => 'L',
            Self::Comment => 'R',
        }
    }

    /// All defined specifier variants.
    pub fn all() -> &'static [Self] {
        &[
            Self::Type,
            Self::Name,
            Self::StringLit,
            Self::VerbatimStr,
            Self::Literal,
            Self::Comment,
        ]
    }

    pub(crate) fn matches_arg(self, arg: &Arg) -> bool {
        matches!(
            (self, arg),
            (Self::Type, Arg::TypeName(_))
                | (Self::Name, Arg::Name(_))
                | (Self::StringLit, Arg::StringLit(_))
                | (Self::VerbatimStr, Arg::VerbatimStr(_))
                | (Self::Literal, Arg::Literal(_) | Arg::Code(_))
                | (Self::Comment, Arg::Comment(_))
        )
    }

    pub(crate) fn expected_arg_kind(self) -> &'static str {
        match self {
            Self::Type => "TypeName",
            Self::Name => "Name",
            Self::StringLit => "StringLit",
            Self::VerbatimStr => "VerbatimStr",
            Self::Literal => "Literal or Code",
            Self::Comment => "Comment",
        }
    }
}

/// A parsed format specifier from a format string.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum FormatPart {
    /// Literal text (no interpolation).
    Literal(String),
    /// An argument-consuming specifier (`%T`, `%N`, `%S`, `%L`).
    Arg(Specifier),
    /// `%W` - soft line break point (no argument consumed).
    Wrap,
    /// `%>` - increase indent (no argument consumed).
    Indent,
    /// `%<` - decrease indent (no argument consumed).
    Dedent,
    /// `%[` - statement begin (no argument consumed).
    StatementBegin,
    /// `%]` - statement end (no argument consumed).
    StatementEnd,
    /// Newline.
    Newline,
}

/// An argument to a CodeBlock format string.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum Arg {
    /// A type name reference (used by `%T`).
    TypeName(TypeName),
    /// A name string (used by `%N`).
    Name(String),
    /// A string literal value (used by `%S`).
    StringLit(String),
    /// A verbatim string literal value (used by `%V`).
    VerbatimStr(String),
    /// A literal string value or nested code block (used by `%L`).
    Literal(String),
    /// A nested code block (used by `%L`).
    Code(CodeBlock),
    /// An inline comment (used by `%R` / `$comment`).
    Comment(String),
}

impl Arg {
    pub(crate) fn kind_name(&self) -> &'static str {
        match self {
            Self::TypeName(_) => "TypeName",
            Self::Name(_) => "Name",
            Self::StringLit(_) => "StringLit",
            Self::VerbatimStr(_) => "VerbatimStr",
            Self::Literal(_) => "Literal",
            Self::Code(_) => "Code",
            Self::Comment(_) => "Comment",
        }
    }
}

/// A structured code fragment with embedded type references.
///
/// `CodeBlock` is the core composition primitive in sigil-stitch. It stores a tree
/// of [`CodeNode`] nodes — self-contained source nodes produced from format strings
/// (`%T`, `%N`, `%S`, `%L`, etc.). CodeBlocks are produced by [`CodeBlockBuilder`]
/// and consumed by [`FileSpec`](crate::spec::file_spec::FileSpec) during rendering.
/// Type references embedded via `%T` are automatically tracked for import resolution.
///
/// Use [`CodeBlock::builder()`] to construct a block incrementally, or
/// [`CodeBlock::of()`] for simple one-liners.
///
/// # Examples
///
/// ```
/// use sigil_stitch::code_block::CodeBlock;
/// use sigil_stitch::lang::typescript::TypeScript;
/// use sigil_stitch::type_name::TypeName;
///
/// // One-liner with a type reference:
/// let user = TypeName::importable("./models", "User");
/// let block = CodeBlock::of("const u: %T = getUser()", (user,)).unwrap();
///
/// // Multi-statement block via builder:
/// let mut cb = CodeBlock::builder();
/// cb.add_statement("const x = 1", ());
/// cb.add_statement("const y = 2", ());
/// let block = cb.build().unwrap();
/// ```
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CodeBlock {
    pub(crate) nodes: Vec<CodeNode>,
}

/// A parsed, composable code fragment.
///
/// `CodeFragment` is for snippets that should preserve sigil-stitch structure
/// such as `%>` / `%<` indentation markers. Raw `&str` / `String` values passed
/// through `%L` remain literal text; use `CodeFragment::of(...)` when a fragment
/// contains format markers that must compose structurally inside another block.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CodeFragment {
    block: CodeBlock,
}

impl CodeFragment {
    /// Parse a format string and arguments into a composable fragment.
    pub fn of(format: &str, args: impl IntoArgs) -> Result<Self, crate::error::SigilStitchError> {
        let nodes = format_to_nodes(format, args.into_args())?;
        validate_relative_indent_markers(&nodes)?;
        Ok(Self {
            block: CodeBlock { nodes },
        })
    }

    /// Convert this fragment into a `CodeBlock`.
    pub fn into_code_block(self) -> CodeBlock {
        self.block
    }
}

#[doc(hidden)]
pub struct LayoutOptions {
    pub group_mode: crate::code_node::LayoutGroupMode,
    pub break_mode: crate::code_node::LayoutBreakMode,
    pub edges: crate::code_node::LayoutEdgeMode,
    pub trailing_comma: TrailingCommaPolicy,
    pub force_break: crate::code_node::LayoutForceBreak,
    pub flat_prefix: &'static str,
    pub flat_suffix: &'static str,
    pub broken_prefix: &'static str,
    pub broken_suffix: &'static str,
}

impl CodeBlock {
    /// Create a new CodeBlockBuilder.
    pub fn builder() -> CodeBlockBuilder {
        CodeBlockBuilder::new()
    }

    /// Access the mutable node tree directly.
    ///
    /// Prefer the builder for ordinary source construction. Mutations here are
    /// unchecked; source preparation rewrites a copy and validates the complete
    /// resulting tree before type-name lowering. The internal preparation path
    /// does not use this escape hatch.
    pub fn nodes_mut(&mut self) -> &mut Vec<CodeNode> {
        &mut self.nodes
    }

    /// Create a CodeBlock from a single format string and arguments.
    pub fn of(format: &str, args: impl IntoArgs) -> Result<Self, crate::error::SigilStitchError> {
        let mut builder = CodeBlockBuilder::new();
        builder.add(format, args);
        builder.build()
    }

    /// Check if this code block is empty.
    pub fn is_empty(&self) -> bool {
        fn node_is_empty(node: &CodeNode) -> bool {
            match node {
                CodeNode::Literal(value)
                | CodeNode::NameRef(value)
                | CodeNode::InlineLiteral(value) => value.is_empty(),
                CodeNode::TypeRef(type_name) => type_name.is_empty(),
                CodeNode::Nested(block) => block.is_empty(),
                CodeNode::Layout(layout) => layout.is_empty_with(node_is_empty),
                CodeNode::Sequence(nodes) => nodes.iter().all(node_is_empty),
                CodeNode::StringLit(_)
                | CodeNode::VerbatimStr(_)
                | CodeNode::Comment(_)
                | CodeNode::Attribute(_)
                | CodeNode::SoftBreak
                | CodeNode::Indent
                | CodeNode::Dedent
                | CodeNode::StatementBegin
                | CodeNode::StatementEnd
                | CodeNode::Newline
                | CodeNode::BlockOpenIntent { .. }
                | CodeNode::BlockCloseIntent { .. }
                | CodeNode::BranchCloseIntent { .. }
                | CodeNode::FloatValue(_) => false,
            }
        }

        self.nodes.iter().all(node_is_empty)
    }

    pub(crate) fn contains_opaque_multiline(&self) -> bool {
        fn walk(nodes: &[CodeNode]) -> bool {
            nodes.iter().any(|node| match node {
                CodeNode::InlineLiteral(text)
                | CodeNode::StringLit(text)
                | CodeNode::VerbatimStr(text) => text.contains('\n'),
                CodeNode::Nested(block) => walk(&block.nodes),
                CodeNode::Layout(layout) => walk(layout.nodes()),
                CodeNode::Sequence(children) => walk(children),
                _ => false,
            })
        }

        walk(&self.nodes)
    }

    /// Create a parsed fragment from a single format string and arguments.
    pub fn fragment(
        format: &str,
        args: impl IntoArgs,
    ) -> Result<CodeFragment, crate::error::SigilStitchError> {
        CodeFragment::of(format, args)
    }

    /// Check if this code block ends with a newline or block close.
    pub fn ends_with_newline_or_block_close(&self) -> bool {
        fn check_last(nodes: &[CodeNode]) -> bool {
            match nodes.last() {
                Some(CodeNode::Newline | CodeNode::BlockCloseIntent { .. }) => true,
                Some(CodeNode::Sequence(children)) => check_last(children),
                Some(CodeNode::Nested(inner)) => check_last(&inner.nodes),
                Some(CodeNode::Layout(layout)) if layout.is_tail_transparent() => {
                    check_last(layout.nodes())
                }
                _ => false,
            }
        }
        check_last(&self.nodes)
    }

    #[doc(hidden)]
    pub fn __sigil_ends_with_newline(&self) -> bool {
        fn check_last(nodes: &[CodeNode]) -> bool {
            match nodes.last() {
                Some(CodeNode::Newline) => true,
                Some(CodeNode::Sequence(children)) => check_last(children),
                Some(CodeNode::Nested(inner)) => check_last(&inner.nodes),
                Some(CodeNode::Layout(layout)) if layout.is_tail_transparent() => {
                    check_last(layout.nodes())
                }
                _ => false,
            }
        }

        check_last(&self.nodes)
    }

    pub(crate) fn for_inline_composition(mut self) -> Self {
        fn trim(nodes: &mut Vec<CodeNode>) -> bool {
            match nodes.last_mut() {
                Some(CodeNode::Newline) => {
                    nodes.pop();
                    true
                }
                Some(CodeNode::Sequence(children)) => trim(children),
                Some(CodeNode::Nested(inner)) => trim(&mut inner.nodes),
                Some(CodeNode::Layout(layout)) if layout.is_tail_transparent() => {
                    trim(layout.nodes_mut())
                }
                _ => false,
            }
        }

        trim(&mut self.nodes);
        self
    }

    /// Wrap a nested block in the grammar-neutral layout carrier used by
    /// language-aware macro codegen. This is a hidden macro/runtime ABI, not a
    /// caller-facing formatting configuration surface.
    #[doc(hidden)]
    pub fn __sigil_layout(
        children: Self,
        consistent: bool,
        empty_flat_break: bool,
        flat_prefix: &str,
        flat_suffix: &str,
        broken_prefix: &str,
        broken_suffix: &str,
    ) -> Self {
        Self::__sigil_layout_with_edges(
            children,
            consistent,
            empty_flat_break,
            false,
            false,
            flat_prefix,
            flat_suffix,
            broken_prefix,
            broken_suffix,
        )
    }

    /// Continue an inline expression at the containing delimiter's indent.
    #[doc(hidden)]
    pub fn __sigil_inline_layout(self) -> Self {
        use crate::code_node::{LayoutBlock, LayoutBreakMode};
        Self {
            nodes: vec![CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "",
                "",
                "",
                "",
                self.nodes,
            ))],
        }
    }

    /// Delimiter edges and item separators make a single layout decision.
    #[doc(hidden)]
    pub fn __sigil_coupled_layout(
        self,
        close: &str,
        trailing_comma: TrailingCommaPolicy,
        force_break: bool,
    ) -> Self {
        if self.is_empty() {
            return Self {
                nodes: vec![CodeNode::Literal(close.to_string())],
            };
        }
        use crate::code_node::{LayoutBlock, LayoutBreakMode};
        Self {
            nodes: vec![CodeNode::Layout(
                LayoutBlock::consistent(LayoutBreakMode::Space, "", close, "", close, self.nodes)
                    .with_trailing_comma(trailing_comma)
                    .with_force_break(force_break)
                    .with_coupled_edges(),
            )],
        }
    }

    /// Wrap a nested block in a layout carrier with optional delimiter edge
    /// breaks. Edge breaks stay empty in flat output but become indented lines
    /// when the group breaks; the nested child layout keeps comma breaks in its
    /// own group so fitting inner types remain flat.
    #[doc(hidden)]
    #[expect(
        clippy::too_many_arguments,
        reason = "hidden macro ABI keeps layout recipe fields explicit"
    )]
    pub fn __sigil_layout_with_edges(
        children: Self,
        consistent: bool,
        empty_flat_break: bool,
        edge_breaks: bool,
        trailing_comma: bool,
        flat_prefix: &str,
        flat_suffix: &str,
        broken_prefix: &str,
        broken_suffix: &str,
    ) -> Self {
        Self::__sigil_layout_with_policy(
            children,
            consistent,
            empty_flat_break,
            edge_breaks,
            if trailing_comma {
                TrailingCommaPolicy::IfBroken
            } else {
                TrailingCommaPolicy::Never
            },
            false,
            flat_prefix,
            flat_suffix,
            broken_prefix,
            broken_suffix,
        )
    }

    #[doc(hidden)]
    pub fn __sigil_layout_with_options(children: Self, options: LayoutOptions) -> Self {
        match options.edges {
            crate::code_node::LayoutEdgeMode::Coupled => {
                if children.is_empty() {
                    let mut nodes = Vec::new();
                    if !options.broken_prefix.is_empty() {
                        nodes.push(CodeNode::Literal(options.broken_prefix.to_owned()));
                    }
                    if !options.broken_suffix.is_empty() {
                        nodes.push(CodeNode::Literal(options.broken_suffix.to_owned()));
                    }
                    return Self { nodes };
                }
                Self {
                    nodes: vec![CodeNode::Layout(
                        crate::code_node::LayoutBlock::consistent(
                            options.break_mode,
                            options.flat_prefix,
                            options.flat_suffix,
                            options.broken_prefix,
                            options.broken_suffix,
                            children.nodes,
                        )
                        .with_trailing_comma(options.trailing_comma)
                        .with_force_break(matches!(
                            options.force_break,
                            crate::code_node::LayoutForceBreak::Forced
                        ))
                        .with_coupled_edges(),
                    )],
                }
            }
            edge_mode => Self::__sigil_layout_with_policy(
                children,
                matches!(
                    options.group_mode,
                    crate::code_node::LayoutGroupMode::Consistent
                ),
                matches!(options.break_mode, crate::code_node::LayoutBreakMode::Empty),
                matches!(edge_mode, crate::code_node::LayoutEdgeMode::WithBreaks),
                options.trailing_comma,
                matches!(
                    options.force_break,
                    crate::code_node::LayoutForceBreak::Forced
                ),
                options.flat_prefix,
                options.flat_suffix,
                options.broken_prefix,
                options.broken_suffix,
            ),
        }
    }

    /// Wrap a single compound argument (such as a TypeScript object or array
    /// literal) so the outer delimiters hug the body whenever the first line
    /// fits within width, falling back to an indented wrapped form with a
    /// trailing comma otherwise.
    #[doc(hidden)]
    pub fn __sigil_hugging_layout(children: Self, open: &str, close: &str) -> Self {
        if children.is_empty() {
            return Self {
                nodes: vec![CodeNode::Literal(format!("{open}{close}"))],
            };
        }
        crate::lang::layout::prefer_inner_choice_first_line(
            crate::lang::layout::LayoutDelimiters::symmetric(open, close),
            crate::lang::layout::ChoiceSuffixBreak::NewLine,
            Some(","),
            crate::code_node::LayoutBreakMode::Space,
            children.nodes,
        )
    }

    /// Build the 4-tier attached `= rhs` layout used by Rust bindings/aliases
    /// and C multi-item braced initializers authored inside `sigil_quote!`.
    #[doc(hidden)]
    pub fn __sigil_attached_equals_rhs(rhs: Self) -> Self {
        crate::lang::layout::attached_rhs(crate::lang::layout::AttachedRhsPrefix::Equals, rhs)
    }

    /// Wrap an inline comment emitted by `sigil_quote!` in a deferred line
    /// suffix so trailing separators (`;`, `,`, `)`) land before the comment.
    #[doc(hidden)]
    pub fn __sigil_line_suffix(
        leading_ws: &str,
        comment: String,
        width_mode: crate::code_node::SuffixWidthMode,
        break_policy: crate::code_node::SuffixBreakPolicy,
    ) -> Self {
        let mut nodes = Vec::with_capacity(2);
        if !leading_ws.is_empty() {
            nodes.push(CodeNode::Literal(leading_ws.to_owned()));
        }
        nodes.push(CodeNode::Comment(comment));
        crate::lang::layout::line_suffix(width_mode, break_policy, nodes)
    }

    /// Wrap an inline comment emitted by `sigil_quote!` in a deferred line
    /// suffix whose leading single space participates in tabular column alignment.
    #[doc(hidden)]
    pub fn __sigil_aligned_line_suffix(
        comment: String,
        width_mode: crate::code_node::SuffixWidthMode,
        break_policy: crate::code_node::SuffixBreakPolicy,
    ) -> Self {
        crate::lang::layout::aligned_line_suffix(
            width_mode,
            break_policy,
            vec![CodeNode::Comment(comment)],
        )
    }

    /// Emit a tabular column break for language-aware macro codegen.
    #[doc(hidden)]
    pub fn __sigil_tab_column(kind: crate::code_node::TabColumnKind) -> Self {
        crate::lang::layout::tab_column(kind)
    }

    /// Wrap a structured entry emitted by `sigil_quote!` in a tabular alignment row.
    #[doc(hidden)]
    pub fn __sigil_tab_row(mode: crate::code_node::TabRowMode, children: Self) -> Self {
        crate::lang::layout::tab_row(mode, children.nodes)
    }

    #[doc(hidden)]
    #[expect(
        clippy::too_many_arguments,
        reason = "hidden macro ABI keeps layout recipe fields explicit"
    )]
    pub fn __sigil_layout_with_policy(
        children: Self,
        consistent: bool,
        empty_flat_break: bool,
        edge_breaks: bool,
        trailing_comma: TrailingCommaPolicy,
        force_break: bool,
        flat_prefix: &str,
        flat_suffix: &str,
        broken_prefix: &str,
        broken_suffix: &str,
    ) -> Self {
        if edge_breaks
            && children.is_empty()
            && flat_prefix == broken_prefix
            && flat_suffix == broken_suffix
        {
            let mut nodes = Vec::new();
            if !flat_prefix.is_empty() {
                nodes.push(CodeNode::Literal(flat_prefix.to_string()));
            }
            if !flat_suffix.is_empty() {
                nodes.push(CodeNode::Literal(flat_suffix.to_string()));
            }
            return Self { nodes };
        }
        let group_mode = if consistent {
            crate::code_node::LayoutGroupMode::Consistent
        } else {
            crate::code_node::LayoutGroupMode::Independent
        };
        let break_mode = if empty_flat_break {
            crate::code_node::LayoutBreakMode::Empty
        } else {
            crate::code_node::LayoutBreakMode::Space
        };
        let mut child_nodes = children.nodes;
        if !edge_breaks {
            let mut scoped_nodes = Vec::with_capacity(child_nodes.len() + 2);
            scoped_nodes.push(CodeNode::Indent);
            scoped_nodes.append(&mut child_nodes);
            scoped_nodes.push(CodeNode::Dedent);
            child_nodes = scoped_nodes;
        }

        if !edge_breaks {
            return Self {
                nodes: vec![CodeNode::Layout(
                    crate::code_node::LayoutBlock::new(
                        group_mode,
                        break_mode,
                        flat_prefix,
                        flat_suffix,
                        broken_prefix,
                        broken_suffix,
                        child_nodes,
                    )
                    .with_trailing_comma(trailing_comma)
                    .with_force_break(force_break),
                )],
            };
        }

        let inner_force_break = force_break || trailing_comma == TrailingCommaPolicy::Always;
        Self {
            nodes: vec![CodeNode::Layout(
                crate::code_node::LayoutBlock::new(
                    group_mode,
                    break_mode,
                    flat_prefix,
                    flat_suffix,
                    broken_prefix,
                    broken_suffix,
                    child_nodes,
                )
                .with_trailing_comma(trailing_comma)
                .with_force_break(inner_force_break)
                .with_separate_inner_edges(),
            )],
        }
    }

    /// Remove one trailing newline for inline macro composition.
    ///
    /// This hidden wrapper is called by generated `sigil_quote!` code. Other
    /// callers should use `for_inline_composition` only through crate-owned
    /// composition paths.
    #[doc(hidden)]
    pub fn __sigil_trim_trailing_newline(self) -> Self {
        self.for_inline_composition()
    }

    /// Collect all import references from this code block.
    ///
    /// This inspects existing references without language-owned value or type
    /// lowering. Use `FileSpec::render` for complete target-derived imports.
    pub fn collect_imports(&self, out: &mut Vec<ImportRef>) {
        crate::import_collector::walk_nodes(&self.nodes, out);
    }

    /// Render this code block to a string without import resolution.
    ///
    /// Creates a temporary empty import group and renders using the given
    /// language and target line width. Useful for quick one-off rendering
    /// in tests or when import management is not needed.
    pub fn render_standalone(
        &self,
        lang: &dyn CodeLang,
        width: usize,
    ) -> Result<String, crate::error::SigilStitchError> {
        let imports = crate::import::ImportGroup::new();
        let renderer = crate::code_renderer::CodeRenderer::new(lang, &imports, width);
        renderer.render(self)
    }
}

#[derive(Debug, Clone)]
struct BlockFrame {
    condition: String,
    intent: BlockIntent,
}

impl BlockFrame {
    fn fallback() -> Self {
        Self {
            condition: String::new(),
            intent: BlockIntent::Generic,
        }
    }
}

/// Builder for constructing [`CodeBlock`] instances.
///
/// Provides methods for adding formatted code fragments, statements, control
/// flow blocks, and nested code blocks. Format strings use `%T`, `%N`, `%S`,
/// `%L` for type/name/string/literal substitution, and `%W`, `%>`, `%<` for
/// soft line breaks and indentation.
///
/// # Examples
///
/// ```
/// use sigil_stitch::code_block::CodeBlock;
/// use sigil_stitch::lang::typescript::TypeScript;
///
/// let mut cb = CodeBlock::builder();
/// cb.begin_control_flow("if (x > 0)", ());
/// cb.add_statement("return x", ());
/// cb.next_control_flow("else", ());
/// cb.add_statement("return -x", ());
/// cb.end_control_flow();
/// let block = cb.build().unwrap();
/// ```
#[derive(Debug)]
pub struct CodeBlockBuilder {
    nodes: Vec<CodeNode>,
    indent_depth: i32,
    block_stack: Vec<BlockFrame>,
    errors: Vec<crate::error::SigilStitchError>,
}

impl CodeBlockBuilder {
    /// Create a new empty code block builder.
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            indent_depth: 0,
            block_stack: Vec::new(),
            errors: Vec::new(),
        }
    }

    /// Add a formatted code fragment.
    pub fn add(&mut self, format: &str, args: impl IntoArgs) -> &mut Self {
        let new_nodes = match format_to_nodes(format, args.into_args()) {
            Ok(nodes) => nodes,
            Err(err) => {
                self.errors.push(err);
                return self;
            }
        };
        self.nodes.extend(new_nodes);
        self
    }

    pub(crate) fn push_nodes(&mut self, nodes: Vec<CodeNode>) {
        if let Err(err) = validate_no_unresolved_indent_markers(&nodes) {
            self.errors.push(err);
            return;
        }
        self.nodes.extend(nodes);
    }

    /// Add a statement (wraps in `%[`...`%]`, appends the complete
    /// language-owned statement-end suffix, and adds a newline).
    pub fn add_statement(&mut self, format: &str, args: impl IntoArgs) -> &mut Self {
        self.nodes.push(CodeNode::StatementBegin);
        self.add(format, args);
        self.nodes.push(CodeNode::StatementEnd);
        self.nodes.push(CodeNode::Newline);
        self
    }

    /// Begin a control flow block (e.g., "if foo" -> "if foo {\n" + indent).
    ///
    /// The raw format string is stored as the condition text, and its static
    /// leading tokens are classified into a [`BlockIntent`] at build time.
    /// Prefer [`CodeBlockBuilder::begin_control_flow_with_intent`] when the
    /// caller already knows the structural block role.
    ///
    /// The classifier recognizes static keyword prefixes such as
    /// `"if "`, `"for "`, and `"go func"`. Avoid interpolating into the
    /// keyword prefix — `begin_control_flow("if %L", expr)` works, but
    /// `begin_control_flow("%L x", some_keyword)` cannot be recognized.
    pub fn begin_control_flow(&mut self, format: &str, args: impl IntoArgs) -> &mut Self {
        let intent = BlockIntent::classify_condition(format);
        self.begin_control_flow_with_intent(intent, format, args)
    }

    /// Begin a control flow block with an explicit structural intent.
    pub fn begin_control_flow_with_intent(
        &mut self,
        intent: BlockIntent,
        format: &str,
        args: impl IntoArgs,
    ) -> &mut Self {
        let condition = format.to_string();
        self.block_stack.push(BlockFrame {
            condition: condition.clone(),
            intent,
        });
        self.add(format, args);
        self.nodes
            .push(CodeNode::BlockOpenIntent { condition, intent });
        self.nodes.push(CodeNode::Newline);
        self.nodes.push(CodeNode::Indent);
        self.indent_depth += 1;
        self
    }

    /// Add an else/else-if clause (e.g., "} else {" or "elif ...:" for Python).
    pub fn next_control_flow(&mut self, format: &str, args: impl IntoArgs) -> &mut Self {
        let intent = BlockIntent::classify_condition(format);
        self.next_control_flow_with_intent(intent, format, args)
    }

    /// Add an else/else-if clause with an explicit structural intent.
    pub fn next_control_flow_with_intent(
        &mut self,
        intent: BlockIntent,
        format: &str,
        args: impl IntoArgs,
    ) -> &mut Self {
        let Some(frame) = self.block_stack.last().cloned() else {
            self.errors.push(
                FormatError::InvalidControlFlow {
                    operation: "next_control_flow",
                    reason: "cannot add a branch transition without an active control-flow block"
                        .to_string(),
                }
                .into(),
            );
            return self;
        };
        self.nodes.push(CodeNode::Dedent);
        self.indent_depth -= 1;
        self.nodes.push(CodeNode::BranchCloseIntent {
            condition: frame.condition,
            intent: frame.intent,
        });
        self.add(format, args);
        let new_condition = format.to_string();
        self.nodes.push(CodeNode::BlockOpenIntent {
            condition: new_condition,
            intent,
        });
        self.nodes.push(CodeNode::Newline);
        self.nodes.push(CodeNode::Indent);
        self.indent_depth += 1;
        self
    }

    /// End a control flow block (emits language-specific closer + newline,
    /// decreases indent).
    pub fn end_control_flow(&mut self) -> &mut Self {
        let frame = self.block_stack.pop().unwrap_or_else(BlockFrame::fallback);
        self.nodes.push(CodeNode::Dedent);
        self.indent_depth -= 1;
        self.nodes.push(CodeNode::BlockCloseIntent {
            condition: frame.condition,
            intent: frame.intent,
        });
        self.nodes.push(CodeNode::Newline);
        self
    }

    /// End a control flow block without a trailing newline.
    ///
    /// Used when the block is nested inside a `Statement::Statement` via
    /// `%L` (e.g., expression braces in format strings). The outer
    /// `add_statement` provides both the language-owned suffix via
    /// `StatementEnd` and `\n` via `Newline`.
    pub fn end_control_flow_no_newline(&mut self) -> &mut Self {
        let frame = self.block_stack.pop().unwrap_or_else(BlockFrame::fallback);
        self.nodes.push(CodeNode::Dedent);
        self.indent_depth -= 1;
        self.nodes.push(CodeNode::BlockCloseIntent {
            condition: frame.condition,
            intent: frame.intent,
        });
        self
    }

    /// End a control flow block with a trailing semicolon (for expression-level
    /// control flow like `match` in PHP/Rust).
    pub fn end_control_flow_with_semicolon(&mut self) -> &mut Self {
        let frame = self.block_stack.pop().unwrap_or_else(BlockFrame::fallback);
        self.nodes.push(CodeNode::Dedent);
        self.indent_depth -= 1;
        self.nodes.push(CodeNode::BlockCloseIntent {
            condition: frame.condition,
            intent: frame.intent,
        });
        self.nodes.push(CodeNode::StatementEnd);
        self.nodes.push(CodeNode::Newline);
        self
    }

    /// Add a blank line.
    pub fn add_line(&mut self) -> &mut Self {
        self.nodes.push(CodeNode::Newline);
        self
    }

    /// Add an inline comment.
    pub fn add_comment(&mut self, text: &str) -> &mut Self {
        self.nodes.push(CodeNode::Comment(text.to_string()));
        self.nodes.push(CodeNode::Newline);
        self
    }

    /// Add a language-aware attribute / annotation.
    ///
    /// Rendered with the language's annotation prefix and suffix
    /// (Rust: `#[text]`, Java/Python: `@text`, C++: `[[text]]`).
    pub fn add_attribute(&mut self, text: &str) -> &mut Self {
        self.nodes.push(CodeNode::Attribute(text.to_string()));
        self.nodes.push(CodeNode::Newline);
        self
    }

    /// Add a nested CodeBlock inline.
    pub fn add_code(&mut self, block: CodeBlock) -> &mut Self {
        self.nodes.push(CodeNode::Nested(block));
        self
    }

    /// Add a parsed fragment inline.
    pub fn add_fragment(&mut self, fragment: CodeFragment) -> &mut Self {
        self.add_code(fragment.into_code_block())
    }

    /// Build the CodeBlock.
    ///
    /// Returns an error if any format string had an argument count mismatch,
    /// or if indent depth is not balanced (unmatched
    /// begin_control_flow / end_control_flow).
    pub fn build(self) -> Result<CodeBlock, crate::error::SigilStitchError> {
        if let Some(err) = self.errors.into_iter().next() {
            return Err(err);
        }
        if self.indent_depth != 0 {
            return Err(FormatError::UnbalancedIndent {
                depth: self.indent_depth,
            }
            .into());
        }
        if !self.block_stack.is_empty() {
            return Err(FormatError::InvalidControlFlow {
                operation: "build",
                reason: "control-flow stack is not empty".to_string(),
            }
            .into());
        }
        validate_relative_indent_markers(&self.nodes)?;
        validate_no_unresolved_indent_markers(&self.nodes)?;
        Ok(CodeBlock { nodes: self.nodes })
    }

    /// Build the CodeBlock, panicking on error.
    pub fn build_unwrap(self) -> CodeBlock {
        self.build().unwrap()
    }
}

impl Default for CodeBlockBuilder {
    fn default() -> Self {
        Self::new()
    }
}

fn format_to_nodes(
    format: &str,
    args: Vec<Arg>,
) -> Result<Vec<CodeNode>, crate::error::SigilStitchError> {
    let parsed = parse_format(format)?;
    let nodes = parts_args_to_nodes(format, &parsed, &args)?;
    validate_no_unresolved_indent_markers(&nodes)?;
    Ok(nodes)
}

pub(crate) fn structure_violation(nodes: &[CodeNode]) -> Option<StructureViolation> {
    let depth = indent_depth(nodes, 0, IndentScope::Root);
    if depth != 0 {
        return Some(StructureViolation::UnbalancedIndent { depth });
    }
    unresolved_indent_marker(nodes).map(|(marker, context)| {
        StructureViolation::UnresolvedIndentMarker {
            marker: marker.to_owned(),
            context: context.to_owned(),
        }
    })
}

fn validate_relative_indent_markers(
    nodes: &[CodeNode],
) -> Result<(), crate::error::SigilStitchError> {
    // A balanced CodeBlock may temporarily dedent into its containing block.
    // Rendering validates the composed tree from its actual root and rejects a
    // dedent that is still below zero in that context.
    let depth = indent_depth(nodes, 0, IndentScope::Relative);
    if depth != 0 {
        return Err(FormatError::UnbalancedIndent { depth }.into());
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum IndentScope {
    Root,
    Relative,
}

fn indent_depth(nodes: &[CodeNode], mut depth: i32, scope: IndentScope) -> i32 {
    for node in nodes {
        match node {
            CodeNode::Indent => depth += 1,
            CodeNode::Dedent => depth -= 1,
            CodeNode::Nested(block) => depth = indent_depth(&block.nodes, depth, scope),
            CodeNode::Layout(layout) => {
                if matches!(scope, IndentScope::Root)
                    && layout.requires_balanced_body_indent()
                    && !layout.has_valid_edge_structure()
                {
                    // Preserve `MalformedLayoutEdges` precedence for net-balanced
                    // negative-indent bodies (e.g. `CodeBlock::of("%<x%>", ())`)
                    // inside edge-scoped or choice layouts, while still rejecting
                    // genuinely unbalanced net indentation here.
                    let net_delta = indent_depth(layout.nodes(), 0, IndentScope::Relative);
                    depth += net_delta;
                } else {
                    depth = indent_depth(layout.nodes(), depth, scope);
                }
            }
            CodeNode::Sequence(children) => depth = indent_depth(children, depth, scope),
            _ => continue,
        }
        if matches!(scope, IndentScope::Root) && depth < 0 {
            break;
        }
    }
    depth
}

fn validate_no_unresolved_indent_markers(
    nodes: &[CodeNode],
) -> Result<(), crate::error::SigilStitchError> {
    if let Some((marker, context)) = unresolved_indent_marker(nodes) {
        return Err(FormatError::UnresolvedIndentMarker {
            marker: marker.to_owned(),
            context: context.to_owned(),
        }
        .into());
    }
    Ok(())
}

fn unresolved_indent_marker(nodes: &[CodeNode]) -> Option<(&'static str, &'static str)> {
    fn check_text(text: &str, context: &'static str) -> Option<(&'static str, &'static str)> {
        ["%>", "%<"]
            .into_iter()
            .find(|&marker| text.contains(marker))
            .map(|marker| (marker, context))
    }

    nodes.iter().find_map(|node| match node {
        CodeNode::Literal(text) => check_text(text, "format literal"),
        CodeNode::InlineLiteral(text) => check_text(text, "%L literal"),
        CodeNode::Nested(block) => unresolved_indent_marker(&block.nodes),
        CodeNode::Layout(layout) => {
            let mut found = None;
            layout.for_each_text_field(|text, context| {
                if found.is_none() {
                    found = check_text(text, context);
                }
            });
            found.or_else(|| unresolved_indent_marker(layout.nodes()))
        }
        CodeNode::Sequence(children) => unresolved_indent_marker(children),
        _ => None,
    })
}

/// Parse a format string into FormatParts.
fn parse_format(format: &str) -> Result<Vec<FormatPart>, crate::error::SigilStitchError> {
    let mut parts = Vec::new();
    let mut current_literal = String::new();
    let mut chars = format.char_indices().peekable();

    while let Some(&(_, ch)) = chars.peek() {
        if ch == '%' {
            let marker_offset = chars.peek().map(|(offset, _)| *offset).unwrap_or_default();
            chars.next();
            if let Some(&(_, spec)) = chars.peek() {
                chars.next();
                let part = match spec {
                    'W' => Some(FormatPart::Wrap),
                    '>' => Some(FormatPart::Indent),
                    '<' => Some(FormatPart::Dedent),
                    '[' => Some(FormatPart::StatementBegin),
                    ']' => Some(FormatPart::StatementEnd),
                    '%' => {
                        current_literal.push('%');
                        continue;
                    }
                    _ => match Specifier::from_format_char(spec) {
                        Some(s) => Some(FormatPart::Arg(s)),
                        None => {
                            return Err(FormatError::InvalidFormatSpecifier {
                                format: format.to_string(),
                                specifier: spec,
                            }
                            .into());
                        }
                    },
                };
                if let Some(part) = part {
                    if !current_literal.is_empty() {
                        parts.push(FormatPart::Literal(std::mem::take(&mut current_literal)));
                    }
                    parts.push(part);
                }
            } else {
                return Err(FormatError::TrailingFormatMarker {
                    format: format.to_string(),
                    offset: marker_offset,
                }
                .into());
            }
        } else if ch == '\n' {
            chars.next();
            if !current_literal.is_empty() {
                parts.push(FormatPart::Literal(std::mem::take(&mut current_literal)));
            }
            parts.push(FormatPart::Newline);
        } else {
            chars.next();
            current_literal.push(ch);
        }
    }

    if !current_literal.is_empty() {
        parts.push(FormatPart::Literal(current_literal));
    }

    Ok(parts)
}

// === IntoArgs trait and implementations ===

/// Trait for converting various types into a `Vec<Arg>` for format strings.
///
/// Implemented for `()` (no args), `TypeName`, `FloatValue`, `&str`, `String`,
/// `CodeBlock`, `CodeFragment`, marker wrappers, `Vec<Arg>`, and tuples up to 8 elements.
/// Bare strings convert to `Arg::Literal`; use [`NameArg`] or [`StringLitArg`]
/// wrappers to target `%N` or `%S` specifiers instead.
pub trait IntoArgs {
    /// Convert into a vector of format arguments.
    fn into_args(self) -> Vec<Arg>;
}

/// Empty args (for format strings with no specifiers).
impl IntoArgs for () {
    fn into_args(self) -> Vec<Arg> {
        Vec::new()
    }
}

/// Single TypeName arg.
impl IntoArgs for TypeName {
    fn into_args(self) -> Vec<Arg> {
        vec![Arg::TypeName(self)]
    }
}

/// Single string arg (as literal).
impl IntoArgs for &str {
    fn into_args(self) -> Vec<Arg> {
        vec![Arg::Literal(self.to_string())]
    }
}

impl IntoArgs for String {
    fn into_args(self) -> Vec<Arg> {
        vec![Arg::Literal(self)]
    }
}

/// Single CodeBlock arg.
impl IntoArgs for CodeBlock {
    fn into_args(self) -> Vec<Arg> {
        vec![Arg::Code(self)]
    }
}

/// Single parsed fragment arg.
impl IntoArgs for CodeFragment {
    fn into_args(self) -> Vec<Arg> {
        vec![Arg::Code(self.into_code_block())]
    }
}

/// Single floating value, retained as structured source until target selection.
impl IntoArgs for FloatValue {
    fn into_args(self) -> Vec<Arg> {
        vec![self.into()]
    }
}

/// Pre-built args vector (used by specs that dynamically build format strings).
impl IntoArgs for Vec<Arg> {
    fn into_args(self) -> Vec<Arg> {
        self
    }
}

/// A wrapper to explicitly mark a string as a Name arg (for `%N`).
///
/// By default, bare strings convert to `Arg::Literal` (for `%L`). Wrap with
/// `NameArg` when your format string uses `%N`.
///
/// # Examples
///
/// ```
/// use sigil_stitch::code_block::{CodeBlock, NameArg};
/// use sigil_stitch::lang::typescript::TypeScript;
///
/// let mut cb = CodeBlock::builder();
/// cb.add("this.%N()", (NameArg("getData".to_string()),));
/// let block = cb.build().unwrap();
/// ```
pub struct NameArg(pub String);

impl IntoArgs for NameArg {
    fn into_args(self) -> Vec<Arg> {
        vec![Arg::Name(self.0)]
    }
}

/// A wrapper to explicitly mark a string as a StringLit arg (for `%S`).
///
/// By default, bare strings convert to `Arg::Literal` (for `%L`). Wrap with
/// `StringLitArg` when your format string uses `%S` to emit a quoted string.
///
/// # Examples
///
/// ```
/// use sigil_stitch::code_block::{CodeBlock, StringLitArg};
/// use sigil_stitch::lang::typescript::TypeScript;
///
/// let mut cb = CodeBlock::builder();
/// cb.add_statement("const msg = %S", (StringLitArg("hello".to_string()),));
/// let block = cb.build().unwrap();
/// ```
pub struct StringLitArg(pub String);

impl IntoArgs for StringLitArg {
    fn into_args(self) -> Vec<Arg> {
        vec![Arg::StringLit(self.0)]
    }
}

/// Wrapper for verbatim string literal arguments — preserves interpolation sigils.
///
/// Use `VerbatimStrArg` when your format string uses `%V` to emit a string with
/// minimal escaping (only structural delimiters escaped, interpolation preserved).
///
/// ```ignore
/// use sigil_stitch::code_block::{CodeBlock, VerbatimStrArg};
///
/// let mut cb = CodeBlock::builder();
/// cb.add_statement("echo %V", (VerbatimStrArg("$HOME/.config".to_string()),));
/// let block = cb.build().unwrap();
/// ```
pub struct VerbatimStrArg(pub String);

impl IntoArgs for VerbatimStrArg {
    fn into_args(self) -> Vec<Arg> {
        vec![Arg::VerbatimStr(self.0)]
    }
}

/// A wrapper to mark a string as an inline comment arg (for `%R` / `$comment`).
///
/// Use `CommentArg` when your format string uses `%R` to emit a language-specific
/// comment at the current position.
///
/// # Examples
///
/// ```
/// use sigil_stitch::code_block::{CodeBlock, CommentArg};
///
/// let mut cb = CodeBlock::builder();
/// cb.add_statement("const x = 42; %R", (CommentArg("TODO: validate".to_string()),));
/// let block = cb.build().unwrap();
/// ```
pub struct CommentArg(pub String);

impl IntoArgs for CommentArg {
    fn into_args(self) -> Vec<Arg> {
        vec![Arg::Comment(self.0)]
    }
}

// Individual Arg conversions.
impl From<TypeName> for Arg {
    fn from(tn: TypeName) -> Self {
        Arg::TypeName(tn)
    }
}

impl From<&str> for Arg {
    fn from(s: &str) -> Self {
        Arg::Literal(s.to_string())
    }
}

impl From<String> for Arg {
    fn from(s: String) -> Self {
        Arg::Literal(s)
    }
}

impl From<CodeBlock> for Arg {
    fn from(cb: CodeBlock) -> Self {
        Arg::Code(cb)
    }
}

impl From<CodeFragment> for Arg {
    fn from(fragment: CodeFragment) -> Self {
        Arg::Code(fragment.into_code_block())
    }
}

impl From<FloatValue> for Arg {
    fn from(value: FloatValue) -> Self {
        Arg::Code(CodeBlock {
            nodes: vec![CodeNode::FloatValue(value)],
        })
    }
}

impl From<NameArg> for Arg {
    fn from(n: NameArg) -> Self {
        Arg::Name(n.0)
    }
}

impl From<StringLitArg> for Arg {
    fn from(s: StringLitArg) -> Self {
        Arg::StringLit(s.0)
    }
}

impl From<VerbatimStrArg> for Arg {
    fn from(s: VerbatimStrArg) -> Self {
        Arg::VerbatimStr(s.0)
    }
}

impl From<CommentArg> for Arg {
    fn from(s: CommentArg) -> Self {
        Arg::Comment(s.0)
    }
}

// Tuple implementations for IntoArgs.
// Each element must implement Into<Arg>.

macro_rules! impl_into_args_tuple {
    ($($idx:tt $T:ident),+) => {
        impl<$($T: Into<Arg>),+> IntoArgs for ($($T,)+) {
            fn into_args(self) -> Vec<Arg> {
                vec![$(self.$idx.into()),+]
            }
        }
    };
}

impl_into_args_tuple!(0 A);
impl_into_args_tuple!(0 A, 1 B);
impl_into_args_tuple!(0 A, 1 B, 2 C);
impl_into_args_tuple!(0 A, 1 B, 2 C, 3 D);
impl_into_args_tuple!(0 A, 1 B, 2 C, 3 D, 4 E);
impl_into_args_tuple!(0 A, 1 B, 2 C, 3 D, 4 E, 5 F);
impl_into_args_tuple!(0 A, 1 B, 2 C, 3 D, 4 E, 5 F, 6 G);
impl_into_args_tuple!(0 A, 1 B, 2 C, 3 D, 4 E, 5 F, 6 G, 7 H);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code_node::{CodeNode, LayoutBlock, LayoutBreakMode};
    use crate::lang::typescript::TypeScript;

    #[test]
    fn layout_nodes_participate_in_block_shape_operations() {
        let empty_layout =
            LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", Vec::new());
        let empty = CodeBlock {
            nodes: vec![CodeNode::Layout(empty_layout)],
        };
        assert!(empty.is_empty());

        let trailing_layout = LayoutBlock::consistent(
            LayoutBreakMode::Space,
            "",
            "",
            "",
            "",
            vec![CodeNode::Newline],
        );
        let mut trailing = CodeBlock {
            nodes: vec![CodeNode::Layout(trailing_layout)],
        };
        assert!(trailing.ends_with_newline_or_block_close());
        assert!(trailing.__sigil_ends_with_newline());
        trailing = trailing.__sigil_trim_trailing_newline();
        assert!(trailing.is_empty());
    }

    #[test]
    fn hidden_layout_abi_preserves_group_and_break_policies() {
        let children = CodeBlock::of("x%W y", ()).unwrap();
        let consistent =
            CodeBlock::__sigil_layout(children.clone(), true, false, "(", ")", "(", ")");
        let independent_empty =
            CodeBlock::__sigil_layout(children, false, true, "[", "]", "[", "]");
        assert!(matches!(consistent.nodes.as_slice(), [CodeNode::Layout(_)]));
        let CodeNode::Layout(layout) = &consistent.nodes[0] else {
            unreachable!();
        };
        assert!(matches!(layout.nodes().first(), Some(CodeNode::Indent)));
        assert!(matches!(layout.nodes().last(), Some(CodeNode::Dedent)));
        assert!(matches!(
            independent_empty.nodes.as_slice(),
            [CodeNode::Layout(_)]
        ));
    }

    #[test]
    fn structure_violation_rejects_unresolved_indent_marker_in_layout_trailing_separator() {
        let layout = LayoutBlock::consistent(
            LayoutBreakMode::Space,
            "{ ",
            " }",
            "{",
            "}",
            vec![CodeNode::Literal("status: 201".to_string())],
        )
        .with_trailing_separator(TrailingCommaPolicy::IfBroken, "%>");
        assert_eq!(
            structure_violation(&[CodeNode::Layout(layout)]),
            Some(crate::error::StructureViolation::UnresolvedIndentMarker {
                marker: "%>".to_owned(),
                context: "layout trailing separator".to_owned(),
            })
        );
    }

    #[test]
    fn test_parse_all_specifiers() {
        let parts = parse_format("hello %T world %N %S %L %W %> %< %[ %]").unwrap();
        assert!(parts.contains(&FormatPart::Arg(Specifier::Type)));
        assert!(parts.contains(&FormatPart::Arg(Specifier::Name)));
        assert!(parts.contains(&FormatPart::Arg(Specifier::StringLit)));
        assert!(parts.contains(&FormatPart::Arg(Specifier::Literal)));
        assert!(parts.contains(&FormatPart::Wrap));
        assert!(parts.contains(&FormatPart::Indent));
        assert!(parts.contains(&FormatPart::Dedent));
        assert!(parts.contains(&FormatPart::StatementBegin));
        assert!(parts.contains(&FormatPart::StatementEnd));
    }

    #[test]
    fn test_parse_literal_percent() {
        let parts = parse_format("100%%").unwrap();
        assert_eq!(parts, vec![FormatPart::Literal("100%".to_string())]);
    }

    #[test]
    fn test_parse_empty() {
        let parts = parse_format("").unwrap();
        assert!(parts.is_empty());
    }

    #[test]
    fn empty_literal_and_nested_blocks_are_empty() {
        let empty_literal = CodeBlock::of("%L", "").unwrap();
        assert!(empty_literal.is_empty());

        let nested_empty = CodeBlock::of("%L", CodeBlock::of("", ()).unwrap()).unwrap();
        assert!(nested_empty.is_empty());

        let empty_type = CodeBlock::of("%T", TypeName::raw("")).unwrap();
        assert!(empty_type.is_empty());

        assert!(
            !CodeBlock::of("%S", StringLitArg(String::new()))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn test_parse_newlines() {
        let parts = parse_format("line1\nline2").unwrap();
        assert_eq!(
            parts,
            vec![
                FormatPart::Literal("line1".to_string()),
                FormatPart::Newline,
                FormatPart::Literal("line2".to_string()),
            ]
        );
    }

    #[test]
    fn test_builder_add_statement() {
        let mut b = CodeBlock::builder();
        b.add_statement("const x = %L", "42");
        let block = b.build().unwrap();

        assert!(!block.is_empty());
        let has_stmt_begin = block
            .nodes
            .iter()
            .any(|n| matches!(n, CodeNode::StatementBegin));
        let has_stmt_end = block
            .nodes
            .iter()
            .any(|n| matches!(n, CodeNode::StatementEnd));
        assert!(has_stmt_begin);
        assert!(has_stmt_end);
    }

    #[test]
    fn test_builder_control_flow() {
        let mut b = CodeBlock::builder();
        b.begin_control_flow("if (x > 0)", ());
        b.add_statement("return x", ());
        b.end_control_flow();
        let block = b.build().unwrap();

        assert!(!block.is_empty());
    }

    #[test]
    fn test_builder_unbalanced_control_flow() {
        let mut b = CodeBlock::builder();
        b.begin_control_flow("if (x)", ());
        b.add_statement("y()", ());
        // missing end_control_flow
        let result = b.build();
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("unbalanced"));
    }

    #[test]
    fn test_builder_rejects_branch_without_control_flow() {
        let mut b = CodeBlock::builder();
        b.next_control_flow("else", ());

        let error = b.build().unwrap_err();
        assert!(error.to_string().contains("next_control_flow"));
        assert!(error.to_string().contains("active control-flow block"));
    }

    #[test]
    fn test_builder_preserves_opening_frame_after_branch_transition() {
        let mut b = CodeBlock::builder();
        b.begin_control_flow_with_intent(BlockIntent::If, "if (x)", ());
        b.next_control_flow_with_intent(BlockIntent::Else, "else", ());
        b.end_control_flow();

        let block = b.build().unwrap();
        assert!(matches!(block.nodes.last(), Some(CodeNode::Newline)));
        assert!(matches!(
            block.nodes.get(block.nodes.len() - 2),
            Some(CodeNode::BlockCloseIntent { condition, intent })
                if condition == "if (x)" && *intent == BlockIntent::If
        ));
    }

    #[test]
    fn test_builder_closes_after_multiple_branch_transitions() {
        let mut b = CodeBlock::builder();
        b.begin_control_flow_with_intent(BlockIntent::If, "if (x)", ());
        b.next_control_flow_with_intent(BlockIntent::ElseIf, "else if (y)", ());
        b.next_control_flow_with_intent(BlockIntent::Else, "else", ());
        b.end_control_flow();

        assert!(b.build().is_ok());
    }

    #[test]
    fn test_mismatched_arg_count() {
        let mut b = CodeBlock::builder();
        b.add("%T", ());
        let result = b.build();
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("expects 1 args but got 0")
        );
    }

    #[test]
    fn test_mismatched_arg_kind_fails_closed() {
        let result = CodeBlock::of("value: %T", "not a type");

        let error = result.unwrap_err();
        assert!(matches!(
            error.format(),
            Some(FormatError::FormatArgKind {
                index: 0,
                expected,
                actual,
                ..
            }) if expected == "%T (TypeName)" && actual == "Literal"
        ));
    }

    #[test]
    fn test_trailing_format_marker_reports_byte_offset() {
        for (format, offset) in [("%", 0), ("plain%", 5), ("é%", 2)] {
            let error = CodeBlock::of(format, ()).unwrap_err();
            assert!(matches!(
                error.format(),
                Some(FormatError::TrailingFormatMarker { offset: actual, .. }) if *actual == offset
            ));
        }
    }

    #[test]
    fn test_double_percent_remains_literal_percent() {
        let block = CodeBlock::of("100%%", ()).unwrap();
        let output = block
            .render_standalone(&crate::lang::typescript::TypeScript::new(), 80)
            .unwrap();
        assert_eq!(output, "100%");
    }

    #[test]
    fn test_into_args_tuple() {
        let user = TypeName::importable("./models", "User");
        let args: Vec<Arg> = (user, "hello").into_args();
        assert_eq!(args.len(), 2);
        assert!(matches!(&args[0], Arg::TypeName(_)));
        assert!(matches!(&args[1], Arg::Literal(s) if s == "hello"));
    }

    #[test]
    fn test_into_args_single_typename() {
        let user = TypeName::importable("./models", "User");
        let args: Vec<Arg> = user.into_args();
        assert_eq!(args.len(), 1);
    }

    #[test]
    fn test_into_args_single_str() {
        let args: Vec<Arg> = "hello".into_args();
        assert_eq!(args.len(), 1);
        assert!(matches!(&args[0], Arg::Literal(s) if s == "hello"));
    }

    #[test]
    fn test_raw_literal_rejects_unresolved_indent_marker() {
        let result = CodeBlock::of("%L", "%>");

        assert!(result.is_err());
        let err_msg = result.unwrap_err().to_string();
        assert!(err_msg.contains("unresolved indentation marker '%>'"));
        assert!(err_msg.contains("CodeBlock/CodeFragment"));
    }

    #[test]
    fn test_raw_literal_rejects_unresolved_dedent_marker() {
        let result = CodeBlock::of("%L", "%<");

        assert!(result.is_err());
        let err_msg = result.unwrap_err().to_string();
        assert!(err_msg.contains("unresolved indentation marker '%<'"));
    }

    #[test]
    fn test_fragment_composes_indent_markers_structurally() {
        let fragment = CodeFragment::of("%>nested%<", ()).unwrap();
        let mut b = CodeBlock::builder();
        b.add("outer\n", ());
        b.add_fragment(fragment);
        let block = b.build().unwrap();

        let output = block.render_standalone(&TypeScript::new(), 80).unwrap();
        assert_eq!(output, "outer\n  nested");
    }

    #[test]
    fn test_fragment_can_borrow_parent_indent() {
        let fragment = CodeFragment::of("%<private:\n%>", ()).unwrap();
        let mut b = CodeBlock::builder();
        b.add("class Example {\n%>", ());
        b.add_fragment(fragment);
        b.add_statement("int value", ());
        b.add("%<}", ());
        let block = b.build().unwrap();

        let output = block.render_standalone(&TypeScript::new(), 80).unwrap();
        assert_eq!(output, "class Example {\nprivate:\n  int value;\n}");
    }

    #[test]
    fn test_fragment_rejects_unbalanced_indent_marker() {
        let result = CodeFragment::of("%>nested", ());

        assert!(result.is_err());
        let err_msg = result.unwrap_err().to_string();
        assert!(err_msg.contains("unbalanced structural indentation"));
        assert!(err_msg.contains("depth is 1"));
    }

    #[test]
    fn test_fragment_rejects_unmatched_dedent_marker() {
        let result = CodeFragment::of("%<nested", ());

        assert!(result.is_err());
        let err_msg = result.unwrap_err().to_string();
        assert!(err_msg.contains("unbalanced structural indentation"));
        assert!(err_msg.contains("depth is -1"));
    }

    #[test]
    fn test_builder_allows_incremental_balanced_indent_markers() {
        let mut b = CodeBlock::builder();
        b.add("outer\n", ());
        b.add("%>", ());
        b.add("nested", ());
        b.add("%<", ());
        let block = b.build().unwrap();

        let output = block.render_standalone(&TypeScript::new(), 80).unwrap();
        assert_eq!(output, "outer\n  nested");
    }

    #[test]
    fn test_balanced_relative_block_can_borrow_parent_indent() {
        let mut section = CodeBlock::builder();
        section.add("%<private:\n%>", ());
        let section = section.build().unwrap();

        assert!(matches!(
            section.render_standalone(&TypeScript::new(), 80),
            Err(crate::error::SigilStitchError::SourcePreparation {
                source: crate::error::SourcePreparationError::InvalidRewrittenSource {
                    context,
                    violation: StructureViolation::UnbalancedIndent { depth: -1 },
                },
            }) if context == "standalone"
        ));

        let mut outer = CodeBlock::builder();
        outer.add("class Example {\n%>", ());
        outer.add_code(section);
        outer.add("member\n%<}", ());
        let output = outer
            .build()
            .unwrap()
            .render_standalone(&TypeScript::new(), 80)
            .unwrap();
        assert_eq!(output, "class Example {\nprivate:\n  member\n}");
    }

    #[test]
    fn test_builder_rejects_unbalanced_parsed_indent_marker_at_build() {
        let mut b = CodeBlock::builder();
        b.add("%>", ());
        let result = b.build();

        assert!(result.is_err());
        let err_msg = result.unwrap_err().to_string();
        assert!(err_msg.contains("unbalanced structural indentation"));
        assert!(err_msg.contains("depth is 1"));
    }

    #[test]
    fn test_fragment_can_be_passed_to_percent_l() {
        let fragment = CodeFragment::of("%>nested%<", ()).unwrap();
        let block = CodeBlock::of("outer\n%L", fragment).unwrap();

        let output = block.render_standalone(&TypeScript::new(), 80).unwrap();
        assert_eq!(output, "outer\n  nested");
    }

    #[test]
    fn test_fragment_preserves_imports_when_passed_to_percent_l() {
        let user = TypeName::importable_type("./models", "User");
        let fragment = CodeFragment::of("const user: %T = loadUser()", (user,)).unwrap();
        let block = CodeBlock::of("%L", fragment).unwrap();

        let imports = crate::import_collector::collect_imports(&block);
        assert_eq!(imports.len(), 1);
        assert_eq!(imports[0].module, "./models");
        assert_eq!(imports[0].name, "User");
        assert!(imports[0].is_type_only);
    }

    #[test]
    fn test_fragment_accepts_nested_codeblock_arguments() {
        let inner = CodeBlock::of("compute()", ()).unwrap();
        let fragment = CodeFragment::of("return %L", inner).unwrap();
        let block = CodeBlock::of("%L", fragment).unwrap();

        let output = block.render_standalone(&TypeScript::new(), 80).unwrap();
        assert_eq!(output, "return compute()");
    }

    #[test]
    fn test_ordinary_percent_text_stays_raw() {
        let block = CodeBlock::of("progress = %L", "100%").unwrap();

        let output = block.render_standalone(&TypeScript::new(), 80).unwrap();
        assert_eq!(output, "progress = 100%");
    }

    #[test]
    fn test_collect_imports_from_codeblock() {
        let user = TypeName::importable("./models", "User");
        let tag = TypeName::importable("./models", "Tag");
        let mut b = CodeBlock::builder();
        b.add_statement("const u: %T = getUser()", (user,));
        b.add_statement("const t: %T = getTag()", (tag,));
        let block = b.build().unwrap();

        let mut imports = Vec::new();
        block.collect_imports(&mut imports);
        assert_eq!(imports.len(), 2);
        assert_eq!(imports[0].name, "User");
        assert_eq!(imports[1].name, "Tag");
    }

    #[test]
    fn test_nested_codeblock_imports() {
        let user = TypeName::importable("./models", "User");
        let mut ib = CodeBlock::builder();
        ib.add_statement("return new %T()", (user,));
        let inner = ib.build().unwrap();

        let mut ob = CodeBlock::builder();
        ob.add_code(inner);
        let outer = ob.build().unwrap();

        let mut imports = Vec::new();
        outer.collect_imports(&mut imports);
        assert_eq!(imports.len(), 1);
        assert_eq!(imports[0].name, "User");
    }

    #[test]
    fn test_name_arg() {
        let mut b = CodeBlock::builder();
        b.add("this.%N()", (NameArg("getUser".to_string()),));
        let block = b.build().unwrap();
        let has_name = block
            .nodes
            .iter()
            .any(|n| matches!(n, CodeNode::NameRef(s) if s == "getUser"));
        assert!(has_name);
    }

    #[test]
    fn test_string_lit_arg() {
        let mut b = CodeBlock::builder();
        b.add("const x = %S", (StringLitArg("hello".to_string()),));
        let block = b.build().unwrap();
        let has_str_lit = block
            .nodes
            .iter()
            .any(|n| matches!(n, CodeNode::StringLit(s) if s == "hello"));
        assert!(has_str_lit);
    }

    #[test]
    fn test_invalid_format_specifier() {
        let mut b = CodeBlock::builder();
        b.add("hello %X world", ());
        let result = b.build();
        assert!(result.is_err());
        let err_msg = result.unwrap_err().to_string();
        assert!(err_msg.contains("invalid format specifier"));
        assert!(err_msg.contains("%X"));
    }

    #[test]
    fn test_parse_format_invalid_specifier_returns_error() {
        let result = parse_format("foo %Z bar");
        assert!(result.is_err());
        let err_msg = result.unwrap_err().to_string();
        assert!(err_msg.contains("invalid format specifier"));
        assert!(err_msg.contains("%Z"));
    }

    #[test]
    fn test_mismatched_arg_count_includes_specifiers_and_kinds() {
        let user = TypeName::importable("./models", "User");
        let mut b = CodeBlock::builder();
        b.add("%T %S %L", (user,));
        let result = b.build();
        assert!(result.is_err());
        let err_msg = result.unwrap_err().to_string();
        assert!(err_msg.contains("expects 3 args but got 1"));
        assert!(err_msg.contains("%T"));
        assert!(err_msg.contains("%S"));
        assert!(err_msg.contains("%L"));
        assert!(err_msg.contains("TypeName"));
    }

    #[test]
    fn test_begin_control_flow_stores_condition_and_intent() {
        let mut b = CodeBlock::builder();
        b.begin_control_flow("class Functor f", ());
        b.add_statement("fmap :: (a -> b) -> f a -> f b", ());
        b.end_control_flow();
        let block = b.build().unwrap();
        let has_open = block.nodes.iter().any(|n| {
            matches!(n, CodeNode::BlockOpenIntent {
                condition,
                intent: BlockIntent::Class,
            } if condition == "class Functor f")
        });
        assert!(
            has_open,
            "should contain BlockOpenIntent with condition text and Class intent"
        );
        let has_close = block.nodes.iter().any(|n| {
            matches!(n, CodeNode::BlockCloseIntent {
                condition,
                intent: BlockIntent::Class,
            } if condition == "class Functor f")
        });
        assert!(
            has_close,
            "should contain BlockCloseIntent with condition text and Class intent"
        );
    }

    #[test]
    fn test_begin_control_flow_match_empty_open() {
        let mut b = CodeBlock::builder();
        b.begin_control_flow("match x with", ());
        b.add("| Red -> red", ());
        b.add_line();
        b.end_control_flow();
        let block = b.build().unwrap();
        let has_open = block.nodes.iter().any(|n| {
            matches!(n, CodeNode::BlockOpenIntent {
                condition,
                intent: BlockIntent::Match,
            } if condition == "match x with")
        });
        assert!(has_open, "should contain BlockOpenIntent with Match intent");
    }

    #[test]
    fn ends_with_newline_or_block_close_recognizes_intent_nodes() {
        let mut b = CodeBlock::builder();
        b.begin_control_flow("if x", ());
        b.end_control_flow_no_newline();
        assert!(b.build().unwrap().ends_with_newline_or_block_close());
    }
}
