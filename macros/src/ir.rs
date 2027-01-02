use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{Expr, Local, Pat};

/// A parsed `sigil_quote!` invocation.
pub(crate) struct ParsedInput {
    pub(crate) statements: Vec<Statement>,
}

/// A target-language format string coupled to its Rust-side arguments.
///
/// The fields stay private so a format specifier cannot drift away from the
/// argument variant that supplies it.
pub(crate) struct FormattedCode {
    format: String,
    args: Vec<QuoteArg>,
}

impl FormattedCode {
    pub(crate) fn new() -> Self {
        Self {
            format: String::new(),
            args: Vec::new(),
        }
    }

    pub(crate) fn push_argument(&mut self, arg: QuoteArg) {
        self.format.push_str(arg.specifier());
        self.args.push(arg);
    }

    pub(crate) fn push_layout(&mut self, code: FormattedCode, spec: LayoutPlan) {
        self.push_argument(QuoteArg::Layout {
            code: Box::new(code),
            spec,
        });
    }

    pub(crate) fn append(&mut self, mut fragment: Self) {
        self.format.push_str(&fragment.format);
        self.args.append(&mut fragment.args);
    }

    pub(crate) fn push_marker(&mut self, marker: NoArgMarker) {
        self.format.push_str(marker.specifier());
    }

    pub(crate) fn format(&self) -> &str {
        &self.format
    }

    pub(crate) fn format_mut(&mut self) -> &mut String {
        &mut self.format
    }

    pub(crate) fn args(&self) -> &[QuoteArg] {
        &self.args
    }

    pub(crate) fn is_single_code_argument(&self) -> bool {
        self.format == "%L" && matches!(self.args.as_slice(), [QuoteArg::Code(_)])
    }

    #[cfg(test)]
    pub(crate) fn into_parts(self) -> (String, Vec<QuoteArg>) {
        (self.format, self.args)
    }
}

pub(crate) enum NoArgMarker {
    Indent,
    Dedent,
    SoftBreak,
}

impl NoArgMarker {
    fn specifier(&self) -> &'static str {
        match self {
            Self::Indent => "%>",
            Self::Dedent => "%<",
            Self::SoftBreak => "%W",
        }
    }
}

/// A dynamic string expression or the decoded contents of a direct literal.
pub(crate) enum StringValue {
    Dynamic(Expr),
    Literal(String),
    Interpolated {
        format_string: String,
        expressions: Vec<Expr>,
        // Source-literal location with call-site name resolution.
        span: Span,
    },
}

/// Runtime layout metadata for one macro-owned delimiter group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrailingCommaPolicy {
    Never,
    IfBroken,
    Always,
}

impl TrailingCommaPolicy {
    pub(crate) fn runtime_value(self) -> proc_macro2::TokenStream {
        let value = match self {
            Self::Never => "Never",
            Self::IfBroken => "IfBroken",
            Self::Always => "Always",
        };
        let ident = proc_macro2::Ident::new(value, proc_macro2::Span::call_site());
        quote!(::sigil_stitch::code_node::TrailingCommaPolicy::#ident)
    }
}

/// PHP `= rhs` wrapping style lowered to
/// `sigil_stitch::lang::php::PhpEqualsWrapStyle`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PhpEqualsWrapStylePlan {
    Standard,
    BreakAfterEquals,
}

impl PhpEqualsWrapStylePlan {
    pub(crate) fn runtime_value(self) -> proc_macro2::TokenStream {
        let variant = match self {
            Self::Standard => "Standard",
            Self::BreakAfterEquals => "BreakAfterEquals",
        };
        let ident = proc_macro2::Ident::new(variant, proc_macro2::Span::call_site());
        quote!(::sigil_stitch::lang::php::PhpEqualsWrapStyle::#ident)
    }
}

/// PHP function/method body shape lowered to
/// `sigil_stitch::lang::php::PhpFunctionBodyShape`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PhpFunctionBodyShapePlan {
    SignatureOnly,
    EmptyBody,
    NonEmptyBody,
}

impl PhpFunctionBodyShapePlan {
    pub(crate) fn runtime_value(self) -> proc_macro2::TokenStream {
        let variant = match self {
            Self::SignatureOnly => "SignatureOnly",
            Self::EmptyBody => "EmptyBody",
            Self::NonEmptyBody => "NonEmptyBody",
        };
        let ident = proc_macro2::Ident::new(variant, proc_macro2::Span::call_site());
        quote!(::sigil_stitch::lang::php::PhpFunctionBodyShape::#ident)
    }
}

/// OCaml collection delimiter role lowered to
/// `sigil_stitch::lang::ocaml::OcamlCollectionKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OcamlCollectionKindPlan {
    List,
    Array,
    Record,
}

impl OcamlCollectionKindPlan {
    pub(crate) fn runtime_value(self) -> proc_macro2::TokenStream {
        let variant = match self {
            Self::List => "List",
            Self::Array => "Array",
            Self::Record => "Record",
        };
        let ident = proc_macro2::Ident::new(variant, proc_macro2::Span::call_site());
        quote!(::sigil_stitch::lang::ocaml::OcamlCollectionKind::#ident)
    }
}

/// OCaml attached RHS layout kind lowered to
/// `sigil_stitch::lang::ocaml::OcamlAttachedRhsKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OcamlAttachedRhsKindPlan {
    Equals,
    EqualsWithIn,
    Colon,
    ConstructorArg,
}

impl OcamlAttachedRhsKindPlan {
    pub(crate) fn runtime_value(self) -> proc_macro2::TokenStream {
        let variant = match self {
            Self::Equals => "Equals",
            Self::EqualsWithIn => "EqualsWithIn",
            Self::Colon => "Colon",
            Self::ConstructorArg => "ConstructorArg",
        };
        let ident = proc_macro2::Ident::new(variant, proc_macro2::Span::call_site());
        quote!(::sigil_stitch::lang::ocaml::OcamlAttachedRhsKind::#ident)
    }
}

/// Java delimited list style lowered to `sigil_stitch::lang::java::JavaListKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum JavaListKindPlan {
    Paren,
    Angle,
    Annotation,
    AnnotationMultiline,
    Array,
}

impl JavaListKindPlan {
    pub(crate) fn runtime_value(self) -> proc_macro2::TokenStream {
        let value = match self {
            Self::Paren => "Paren",
            Self::Angle => "Angle",
            Self::Annotation => "Annotation",
            Self::AnnotationMultiline => "AnnotationMultiline",
            Self::Array => "Array",
        };
        let ident = proc_macro2::Ident::new(value, proc_macro2::Span::call_site());
        quote!(::sigil_stitch::lang::java::JavaListKind::#ident)
    }

    #[cfg(test)]
    pub(crate) const fn delimiters(self) -> (&'static str, &'static str) {
        match self {
            Self::Paren | Self::Annotation | Self::AnnotationMultiline => ("(", ")"),
            Self::Angle => ("<", ">"),
            Self::Array => ("{", "}"),
        }
    }
}

/// Mutually exclusive layout plans selected by the target-owned parser.
pub(crate) enum LayoutPlan {
    /// The fragment continues at the containing delimiter's indentation.
    Inline,
    /// A complete delimiter group with an explicit edge policy.
    Delimited(DelimitedLayout),
    /// A single compound argument hugged by outer delimiters (`createClient({ ... })`).
    HuggingChoice { open: String, close: String },
    /// A single-table Lua call (`create_client({ ... })`) lowered through
    /// `lang::lua::__sigil_hugging_call` with zero trailing comma on fallback.
    LuaHuggingCall,
    /// A 4-tier `= rhs` right-hand side (`Flat` -> `AllLinesFlat` -> `AdaptiveFirstLine`
    /// -> indented fallback) used by Rust `let`/`const`/`static`/`type`, C 3+-item
    /// braced initializers, Lua assignments, and Swift `let`/`var`/`typealias`.
    AttachedEqualsRhs,
    /// A Java delimited list (`Flat` -> optional `AllLinesFlat` -> `Fallback`,
    /// never emitting trailing commas).
    JavaDelimited(JavaListKindPlan),
    /// A Java `<op> rhs` assignment right-hand side lowered through
    /// `java_layout::attached_assignment_rhs`.
    JavaAttachedAssignmentRhs { operator: &'static str },
    /// A Kotlin `[...]` subscript list lowered through
    /// `kotlin_layout::subscript_nodes` (zero trailing commas, attached `]`).
    KotlinSubscript,
    /// A Kotlin 3-tier `= rhs` right-hand side (`Flat` -> `AllLinesFlat(+1x)`
    /// -> `Fallback(+1x)`) lowered through `kotlin_layout::attached_equals_rhs`.
    KotlinAttachedEqualsRhs,
    /// Couple a leading Kotlin declaration group with a trailing `= rhs` choice
    /// so breaking the leading group cascades into breaking after `=`.
    KotlinCascadeBreakToTail,
    /// A Scala `+2x` (`indent.defnSite`) delimited list lowered through
    /// `lang::scala::__sigil_defn_delimited` (zero trailing commas).
    ScalaDefnDelimited {
        open: &'static str,
        close: &'static str,
    },
    /// A Scala attached `<op> rhs` expression (4-tier `= rhs` / `<- rhs` and
    /// 2-tier `case ... => rhs`) lowered through
    /// `lang::scala::__sigil_attached_operator_rhs` (with opaque-multiline
    /// preservation).
    ScalaAttachedOperatorRhs { operator: &'static str },
    /// A C# 4-tier `= rhs` right-hand side (`Flat` -> `AdaptiveFirstLine` ->
    /// `AllLinesFlat(+1x)` -> `Fallback(+1x)`) lowered through
    /// `csharp_layout::attached_equals_rhs`.
    CSharpAttachedEqualsRhs,
    /// A C# 3-tier `= rhs` right-hand side for generic `new T<...>()` expressions
    /// (`Flat` -> `AllLinesFlat(+1x)` -> `Fallback(+1x)`).
    CSharpAttachedEqualsNoInline,
    /// A C# 3-tier `=> rhs` expression body (`Flat` -> `AllLinesFlat(+1x)` ->
    /// `Fallback(+1x)`) lowered through `csharp_layout::attached_arrow_rhs`.
    CSharpAttachedArrowRhs,
    /// A single-collection C# hugging call (`Process([...])`) lowered through
    /// `csharp_layout::hugging_call`.
    CSharpHuggingCall,
    /// A C# `catch (...) when (...)` filter clause lowered through
    /// `csharp_layout::catch_when_clause`.
    CSharpCatchWhen,
    /// An attached C# `{ ... }` initializer lowered through
    /// `csharp_layout::attached_initializer` (` { ... }` flat, `\n{\n ...,\n}` broken).
    CSharpAttachedInitializer {
        trailing_comma: TrailingCommaPolicy,
        force_break: CSharpInitializerBreakPolicy,
    },
    /// Couple a leading C# generic `new Type<...>` group with a trailing
    /// attached initializer so breaking `<...>` cascades into breaking `{ ... }`.
    CSharpCascadeBreakToTail,
    /// A Dart non-block-like attached `= rhs` expression (`+2x` continuation)
    /// lowered through `lang::dart::__sigil_attached_equals_rhs`.
    DartAttachedEqualsRhs,
    /// A Dart block-like attached `= rhs` expression (`fn(...)`, `[...]`,
    /// `{...}`, `(...)`) lowered through `lang::dart::__sigil_attached_block_equals_rhs`.
    DartAttachedBlockEqualsRhs,
    /// A Dart non-block-like attached `=> rhs` expression (`+2x` continuation)
    /// lowered through `lang::dart::__sigil_attached_arrow_rhs`.
    DartAttachedArrowRhs,
    /// A Dart block-like attached `=> rhs` collection expression (`[...]`,
    /// `{...}`) lowered through `lang::dart::__sigil_attached_block_arrow_rhs`.
    DartAttachedBlockArrowRhs,
    /// A Dart cascade section (`..foo()` / `?..foo()`) lowered through
    /// `lang::dart::__sigil_cascade`.
    DartCascade { force_break: LayoutForceBreak },
    /// A Bash/Zsh space-separated array literal (`(a b c)` flat or multiline
    /// with zero commas) lowered through `lang::bash::__sigil_array`.
    ShellArray { force_break: LayoutForceBreak },
    /// A Bash/Zsh width-aware pipeline (`|`, `|&`) or logical (`&&`, `||`)
    /// command chain lowered through `lang::bash::__sigil_command_chain`.
    ShellCommandChain,
    /// A PHP `= rhs` right-hand side lowered through
    /// `lang::php::__sigil_attached_equals_rhs`.
    PhpAttachedEqualsRhs(PhpEqualsWrapStylePlan),
    /// A PHP `match` arm `=> rhs` attachment lowered through
    /// `lang::php::__sigil_attached_match_arrow_rhs`.
    PhpAttachedMatchArrowRhs,
    /// A PHP single-compound-argument hugging call (`process([...])`,
    /// `outer(inner(...))`) lowered through `lang::php::__sigil_hugging_call`.
    PhpHuggingCall,
    /// A PHP `extends` / `implements` header clause lowered through
    /// `lang::php::__sigil_header_clause`.
    PhpHeaderClause {
        leading_keyword: &'static str,
        trailing_text: &'static str,
    },
    /// An OCaml semicolon-separated list (`[ ... ]`), array (`[| ... |]`), or
    /// record literal/update (`{ ... }`) lowered through
    /// `lang::ocaml::__sigil_collection`.
    OcamlCollection(OcamlCollectionKindPlan),
    /// An OCaml comma-separated tuple (`(a, b)` flat vs `( a,\n  b )` broken,
    /// zero trailing commas) lowered through `lang::ocaml::__sigil_tuple`.
    OcamlTuple,
    /// An OCaml consistent space-breaking chain (`|>` pipe chain or
    /// `a -> b -> c` arrow type) lowered through
    /// `lang::ocaml::__sigil_consistent_group`.
    OcamlConsistentGroup,
    /// An OCaml attached right-hand side (`= rhs`, `= rhs in`, `: type`, or
    /// `Constructor { ... }`) lowered through `lang::ocaml::__sigil_attached_rhs`.
    OcamlAttachedRhs(OcamlAttachedRhsKindPlan),
    /// A tabular alignment row (`TabRowMode::SingleLineOnly` or `FlushAfterMultiline`).
    TabRow { mode: TabRowModePlan },
}

/// Tabular row multiline handling policy emitted by language-aware macro parsing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TabRowModePlan {
    FlushAfterMultiline,
    SingleLineOnly,
}

impl TabRowModePlan {
    pub(crate) fn runtime_value(self) -> proc_macro2::TokenStream {
        let value = match self {
            Self::FlushAfterMultiline => "FlushAfterMultiline",
            Self::SingleLineOnly => "SingleLineOnly",
        };
        let ident = proc_macro2::Ident::new(value, proc_macro2::Span::call_site());
        quote!(::sigil_stitch::code_node::TabRowMode::#ident)
    }
}

/// Tabular column-break policy emitted by language-aware macro parsing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TabColumnKindPlan {
    Space,
    SpaceWhenExpanded,
    OptionalSpacer,
}

impl TabColumnKindPlan {
    pub(crate) fn runtime_value(self) -> proc_macro2::TokenStream {
        let value = match self {
            Self::Space => "Space",
            Self::SpaceWhenExpanded => "SpaceWhenExpanded",
            Self::OptionalSpacer => "OptionalSpacer",
        };
        let ident = proc_macro2::Ident::new(value, proc_macro2::Span::call_site());
        quote!(::sigil_stitch::code_node::TabColumnKind::#ident)
    }
}

impl LayoutPlan {
    pub(crate) fn owns_open_delimiter(&self) -> bool {
        match self {
            Self::Inline | Self::TabRow { .. } => false,
            Self::Delimited(layout) => {
                !layout.flat_prefix.is_empty() || !layout.broken_prefix.is_empty()
            }
            Self::HuggingChoice { .. }
            | Self::LuaHuggingCall
            | Self::AttachedEqualsRhs
            | Self::JavaDelimited(_)
            | Self::JavaAttachedAssignmentRhs { .. }
            | Self::KotlinSubscript
            | Self::KotlinAttachedEqualsRhs
            | Self::KotlinCascadeBreakToTail
            | Self::ScalaDefnDelimited { .. }
            | Self::ScalaAttachedOperatorRhs { .. }
            | Self::CSharpAttachedEqualsRhs
            | Self::CSharpAttachedEqualsNoInline
            | Self::CSharpAttachedArrowRhs
            | Self::CSharpHuggingCall
            | Self::CSharpCatchWhen
            | Self::CSharpAttachedInitializer { .. }
            | Self::CSharpCascadeBreakToTail
            | Self::DartAttachedEqualsRhs
            | Self::DartAttachedBlockEqualsRhs
            | Self::DartAttachedArrowRhs
            | Self::DartAttachedBlockArrowRhs
            | Self::DartCascade { .. }
            | Self::ShellArray { .. }
            | Self::ShellCommandChain
            | Self::PhpAttachedEqualsRhs(_)
            | Self::PhpAttachedMatchArrowRhs
            | Self::PhpHuggingCall
            | Self::PhpHeaderClause { .. }
            | Self::OcamlCollection(_)
            | Self::OcamlTuple
            | Self::OcamlConsistentGroup
            | Self::OcamlAttachedRhs(_) => true,
        }
    }
}

/// Width accounting policy for a macro-emitted deferred line suffix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LineSuffixWidthMode {
    IgnoreWidth,
    FromCommentLayout,
}

impl LineSuffixWidthMode {
    pub(crate) fn runtime_value(self) -> proc_macro2::TokenStream {
        let value = match self {
            Self::IgnoreWidth => "IgnoreWidth",
            Self::FromCommentLayout => "FromCommentLayout",
        };
        let ident = proc_macro2::Ident::new(value, proc_macro2::Span::call_site());
        quote!(::sigil_stitch::code_node::SuffixWidthMode::#ident)
    }
}

/// Whether a macro-emitted deferred line suffix forces its enclosing group to break.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LineSuffixBreakPolicy {
    KeepParent,
    BreakParent,
}

impl LineSuffixBreakPolicy {
    pub(crate) fn runtime_value(self) -> proc_macro2::TokenStream {
        let value = match self {
            Self::KeepParent => "KeepParent",
            Self::BreakParent => "BreakParent",
        };
        let ident = proc_macro2::Ident::new(value, proc_macro2::Span::call_site());
        quote!(::sigil_stitch::code_node::SuffixBreakPolicy::#ident)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LayoutEdgesPlan {
    /// Delimiter edges wrap a separately laid-out item group.
    WithBreaks,
    /// Delimiter edges and items break together.
    Coupled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LayoutForceBreak {
    Automatic,
    Forced,
}

impl LayoutForceBreak {
    pub(crate) fn runtime_value(self) -> proc_macro2::TokenStream {
        let value = match self {
            Self::Automatic => "Automatic",
            Self::Forced => "Forced",
        };
        let ident = proc_macro2::Ident::new(value, proc_macro2::Span::call_site());
        quote!(::sigil_stitch::code_node::LayoutForceBreak::#ident)
    }
}

/// Break policy for a C# attached `{ ... }` initializer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CSharpInitializerBreakPolicy {
    /// Width-adaptive (`u with { ... }`, plain value lists `new[] { 1, 2, 3 }`).
    Automatic,
    /// Always multiline (static 3+ assignment or nested-brace entries).
    Forced,
    /// Multiline when a `$for` loop produces 3+ assignment or nested-brace entries at runtime.
    ForceIfAtLeastThree,
}

/// Complete grammar-neutral recipe for one delimiter layout.
pub(crate) struct DelimitedLayout {
    pub(crate) edges: LayoutEdgesPlan,
    pub(crate) trailing_comma: TrailingCommaPolicy,
    pub(crate) force_break: LayoutForceBreak,
    pub(crate) delimited_loop: Option<DelimitedLoopLayout>,
    pub(crate) flat_prefix: String,
    pub(crate) flat_suffix: String,
    pub(crate) broken_prefix: String,
    pub(crate) broken_suffix: String,
}

/// A typed argument accepted by a target-language format string.
pub(crate) enum QuoteArg {
    Type(Expr),
    Name(Expr),
    StringLit(Expr),
    VerbatimStr(StringValue),
    Literal(StringValue),
    Code(Expr),
    Join {
        separator: Expr,
        iter: Expr,
    },
    TypeJoin {
        separator: Expr,
        iter: Expr,
    },
    Comment(StringValue),
    LineSuffixComment {
        value: StringValue,
        leading_ws: &'static str,
        width_mode: LineSuffixWidthMode,
        break_policy: LineSuffixBreakPolicy,
        alignable: bool,
    },
    TabColumn {
        kind: TabColumnKindPlan,
    },
    TypeScriptTypeAliasRhs(Expr),
    DartMixedParams {
        positional: Box<FormattedCode>,
        optional: Box<FormattedCode>,
        open: &'static str,
        close: &'static str,
    },
    PhpFunctionTail {
        params: Box<FormattedCode>,
        tail: Box<FormattedCode>,
        force_break: LayoutForceBreak,
        trailing_comma: TrailingCommaPolicy,
        body_shape: PhpFunctionBodyShapePlan,
    },
    ParsedBlock(Vec<Statement>),
    ParsedSplice(Vec<Statement>),
    Layout {
        code: Box<FormattedCode>,
        spec: LayoutPlan,
    },
}

impl QuoteArg {
    fn specifier(&self) -> &'static str {
        match self {
            Self::Type(_) => "%T",
            Self::Name(_) => "%N",
            Self::StringLit(_) => "%S",
            Self::VerbatimStr(_) => "%V",
            Self::Comment(_) => "%R",
            Self::Literal(_)
            | Self::Code(_)
            | Self::Join { .. }
            | Self::TypeJoin { .. }
            | Self::LineSuffixComment { .. }
            | Self::TabColumn { .. }
            | Self::TypeScriptTypeAliasRhs(_)
            | Self::DartMixedParams { .. }
            | Self::PhpFunctionTail { .. }
            | Self::ParsedBlock(_)
            | Self::ParsedSplice(_)
            | Self::Layout { .. } => "%L",
        }
    }
}

/// A single statement or directive in the macro body.
pub(crate) enum Statement {
    Terminated(FormattedCode),
    Line(FormattedCode),
    BlankLine,
    Comment(StringValue),
    Attr(StringValue),
    ControlFlow {
        branches: Vec<Branch>,
        ending: ControlFlowEnding,
    },
    Indent,
    Dedent,
    SpliceEach {
        expr: Expr,
    },
    MetaIf(MetaIf),
    MetaFor {
        pat: Pat,
        iter_expr: Expr,
        separator: Option<LoopSeparator>,
        body: Vec<Statement>,
    },
    InlineFor {
        pat: Pat,
        iter_expr: Expr,
        separator: Option<LoopSeparator>,
        body: FormattedCode,
    },
    MetaLet {
        local: Local,
        marker_span: proc_macro2::Span,
    },
    ParenBlock {
        header: FormattedCode,
        body: Vec<Statement>,
    },
    BraceBlock {
        header: FormattedCode,
        body: Vec<Statement>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SingletonCommaPolicy {
    KeepInline,
    ForceBroken,
}

/// Whether a single-item `$for` loop emits a trailing comma when broken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SingleItemTrailingComma {
    Never,
    IfBroken,
}

/// Whether a delimited `$for` loop may emit trailing commas at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LoopTrailingCommaCap {
    /// Trailing commas are grammatically forbidden (TypeScript type arguments
    /// and trailing `...rest` parameters/destructuring).
    Forbidden,
    /// Trailing commas follow `single_item_trailing` and explicit `trailing = true`.
    Allowed,
}

/// Delimiter mechanics for a complete loop of structured comma-separated items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DelimitedLoopLayout {
    pub(crate) edges: LayoutEdgesPlan,
    pub(crate) singleton_comma: SingletonCommaPolicy,
    pub(crate) trailing_comma_cap: LoopTrailingCommaCap,
    pub(crate) single_item_trailing: SingleItemTrailingComma,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SeparatorIntent {
    Verbatim,
    CommaSpace {
        inline_soft_break: bool,
        trailing_comma_cap: LoopTrailingCommaCap,
    },
    SemicolonSpace,
    Space,
}

pub(crate) struct LoopSeparator {
    pub(crate) expr: Expr,
    pub(crate) trailing: Option<Expr>,
    pub(crate) intent: SeparatorIntent,
}

/// Structural block role carried from parse time to builder lowering.
///
/// This intentionally mirrors `sigil_stitch::code_node::BlockIntent`. The
/// proc-macro crate cannot import the runtime crate, so equivalence tests keep
/// the two enums in sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BranchIntent {
    Generic,
    If,
    ElseIf,
    Else,
    For,
    While,
    Until,
    Case,
    Match,
    Try,
    Class,
    Instance,
    Module,
    ModuleType,
    Do,
    Function,
    Lambda,
}

impl BranchIntent {
    pub(crate) fn runtime_path(self) -> TokenStream {
        let variant = match self {
            Self::Generic => "Generic",
            Self::If => "If",
            Self::ElseIf => "ElseIf",
            Self::Else => "Else",
            Self::For => "For",
            Self::While => "While",
            Self::Until => "Until",
            Self::Case => "Case",
            Self::Match => "Match",
            Self::Try => "Try",
            Self::Class => "Class",
            Self::Instance => "Instance",
            Self::Module => "Module",
            Self::ModuleType => "ModuleType",
            Self::Do => "Do",
            Self::Function => "Function",
            Self::Lambda => "Lambda",
        };
        let ident = proc_macro2::Ident::new(variant, proc_macro2::Span::call_site());
        quote!(::sigil_stitch::code_node::BlockIntent::#ident)
    }
}

pub(crate) struct Branch {
    pub(crate) condition: FormattedCode,
    pub(crate) body: Vec<Statement>,
    pub(crate) intent: BranchIntent,
}

/// How a parsed control-flow statement closes after its final branch body.
pub(crate) enum ControlFlowEnding {
    /// Standard block closer (`end_control_flow`).
    Default,
    /// Expression or declaration block closer with a trailing semicolon
    /// (`end_control_flow_with_semicolon`).
    Semicolon,
    /// Post-block clause emitted on the closing-brace line (e.g. C/C++/Java
    /// `do { ... } while (cond);`, C `typedef struct ... { ... } Name;`, or a
    /// trailing inline comment before `;`).
    TrailingClause(TrailingControlClause),
}

/// Trailing post-block clause emitted on the closing-brace line (e.g. C/C++/Java
/// `do { ... } while (cond);` or C `typedef struct ... { ... } Name;`).
pub(crate) struct TrailingControlClause {
    pub(crate) code: FormattedCode,
    pub(crate) terminated: bool,
}

pub(crate) struct MetaIf {
    pub(crate) first: ConditionalBranch,
    pub(crate) else_if: Vec<ConditionalBranch>,
    pub(crate) otherwise: Option<Vec<Statement>>,
}

pub(crate) struct ConditionalBranch {
    pub(crate) condition: Expr,
    pub(crate) body: Vec<Statement>,
}
