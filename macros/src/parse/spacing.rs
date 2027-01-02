use proc_macro2::{Delimiter, Group, Spacing, TokenTree};

use super::MacroLang;
use super::annotate::TokenAnnotation;
use super::c_groups::CContext;
use super::cpp_groups::CppContext;
use super::csharp_groups::CSharpContext;
use super::dart_groups::DartContext;
use super::ecmascript_groups::{EcmaScriptContext, EcmaScriptDialect};
use super::go_groups::GoContext;
use super::java_groups::JavaContext;
use super::kotlin_groups::KotlinContext;
use super::lua_groups::LuaContext;
use super::ocaml_groups::OcamlContext;
use super::php_groups::PhpContext;
use super::ruby_groups::RubyContext;
use super::rust_groups::RustContext;
use super::scala_groups::ScalaContext;
use super::shell_groups::{ShellContext, ShellDialect};
use super::swift_groups::SwiftContext;
use super::util::{
    AngleGroupMatch, group_has_explicit_newline, is_comma, is_ident, strip_trailing_inline_comments,
};
use crate::ir::{
    DelimitedLayout, DelimitedLoopLayout, LayoutEdgesPlan, LayoutForceBreak, LayoutPlan,
    LineSuffixBreakPolicy, LineSuffixWidthMode, LoopSeparator, LoopTrailingCommaCap,
    SeparatorIntent, SingleItemTrailingComma, SingletonCommaPolicy, TrailingCommaPolicy,
};

/// What kind of token was just emitted (for spacing decisions).
#[derive(Clone, Copy, PartialEq)]
pub(super) enum PrevTokenKind {
    None,
    Ident,
    TypeIdent,
    Keyword,
    Punct(char, Spacing),
    PrefixOp(char),
    PathSep,
    GenericOpen,
    Literal,
    GroupOpen,
    Specifier,
    /// `%W` soft-break — already provides a space, so suppress `maybe_space`.
    SoftBreak,
    /// Inline `$for`/`$if` parsed splice emitted as `%L`.
    ParsedSplice,
    /// `$$` literal dollar — suppress space after it so `$$1` renders as `$1`.
    DollarLiteral,
}

/// Context for how `:` should be spaced.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum ColonContext {
    /// `name: Type`, `param: Type` — no space before `:`.
    TypeAnnotation,
    /// `key: value` in map/object literals — no space before `:`.
    MapEntry,
    /// `for (item : collection)` — space before `:`.
    ForRange,
    /// Explicit space-before-colon for languages where `:` is not a type annotation
    /// (OCaml, Shell). Behaves like `ForRange` — allows space before `:`.
    SpaceBefore,
}

/// Single-token spacing override for `:` (such as `::`, `:=`, or `?:`)
/// applied locally without mutating `SpacingState::colon_ctx`.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum ColonSpacing {
    /// Suppress space before `:` (path separator `::` or Elvis `?:`).
    Suppress,
    /// Allow space before `:` (walrus assignment `:=`).
    SpaceBefore,
}

/// Spacing/layout policy selected by the macro language.
///
/// The shared parser carries this value by copy. Language-owned grammar context
/// stays private to each variant so the shared spacing state never grows
/// language-specific fields.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MacroSpacingPolicy {
    Generic,
    Python(PythonContext),
    EcmaScript(EcmaScriptContext),
    Rust(RustContext),
    Go(GoContext),
    C(CContext),
    Cpp(CppContext),
    CSharp(CSharpContext),
    Dart(DartContext),
    Java(JavaContext),
    Lua(LuaContext),
    OCaml(OcamlContext),
    Ruby(RubyContext),
    Php(PhpContext),
    Swift(SwiftContext),
    Kotlin(KotlinContext),
    Scala(ScalaContext),
    Shell(ShellContext),
}

/// Deferred line-suffix policy selected for an inline `$comment(...)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct LineSuffixPlan {
    pub(super) leading_ws: &'static str,
    pub(super) width_mode: LineSuffixWidthMode,
    pub(super) break_policy: LineSuffixBreakPolicy,
    pub(super) alignable: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct PythonContext {
    role: PythonGroupRole,
    layout: bool,
    comprehension_target: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PythonGroupRole {
    Statement,
    CallArguments,
    FunctionParameters,
    LambdaParameters,
    TypeArguments,
    List,
    Tuple,
    Dict,
    Set,
    Subscript,
    Comprehension,
    Decorator,
    ControlHeader,
    Parenthesized,
}

impl MacroSpacingPolicy {
    pub(super) fn for_language(lang: MacroLang) -> Self {
        if lang.is_python() {
            Self::Python(PythonContext {
                role: PythonGroupRole::Statement,
                layout: false,
                comprehension_target: false,
            })
        } else if lang.is_typescript() {
            Self::EcmaScript(EcmaScriptContext::statement(EcmaScriptDialect::TypeScript))
        } else if lang.is_javascript() {
            Self::EcmaScript(EcmaScriptContext::statement(EcmaScriptDialect::JavaScript))
        } else if lang.is_rust() {
            Self::Rust(RustContext::statement())
        } else if lang.is_go() {
            Self::Go(GoContext::statement())
        } else if lang.is_c() {
            Self::C(CContext::statement())
        } else if lang.is_cpp() {
            Self::Cpp(CppContext::statement())
        } else if lang.is_csharp() {
            Self::CSharp(CSharpContext::statement())
        } else if lang.is_dart() {
            Self::Dart(DartContext::statement())
        } else if lang.is_java() {
            Self::Java(JavaContext::statement())
        } else if lang.is_lua() {
            Self::Lua(LuaContext::statement())
        } else if lang.is_ocaml() {
            Self::OCaml(OcamlContext::statement())
        } else if lang.is_ruby() {
            Self::Ruby(RubyContext::statement())
        } else if lang.is_php() {
            Self::Php(PhpContext::statement())
        } else if lang.is_swift() {
            Self::Swift(SwiftContext::statement())
        } else if lang.is_kotlin() {
            Self::Kotlin(KotlinContext::statement())
        } else if lang.is_scala() {
            Self::Scala(ScalaContext::statement())
        } else if lang == MacroLang::Bash {
            Self::Shell(ShellContext::statement(ShellDialect::Bash))
        } else if lang == MacroLang::Zsh {
            Self::Shell(ShellContext::statement(ShellDialect::Zsh))
        } else {
            Self::Generic
        }
    }

    pub(super) fn for_control_header(self, lang: MacroLang) -> Self {
        if let Self::Go(context) = self {
            return Self::Go(context.for_control_header());
        }
        if lang.is_typescript() {
            Self::EcmaScript(EcmaScriptContext::control_header(
                EcmaScriptDialect::TypeScript,
            ))
        } else if lang.is_javascript() {
            Self::EcmaScript(EcmaScriptContext::control_header(
                EcmaScriptDialect::JavaScript,
            ))
        } else if lang.is_rust() {
            Self::Rust(RustContext::control_header())
        } else if lang.is_c() {
            Self::C(CContext::control_header())
        } else if lang.is_cpp() {
            Self::Cpp(CppContext::control_header())
        } else if lang.is_csharp() {
            Self::CSharp(CSharpContext::control_header())
        } else if lang.is_dart() {
            Self::Dart(DartContext::control_header())
        } else if lang.is_java() {
            Self::Java(JavaContext::control_header())
        } else if lang.is_lua() {
            Self::Lua(LuaContext::control_header())
        } else if lang.is_ocaml() {
            Self::OCaml(OcamlContext::control_header())
        } else if lang.is_php() {
            Self::Php(PhpContext::control_header())
        } else if lang.is_swift() {
            Self::Swift(SwiftContext::control_header())
        } else if lang.is_kotlin() {
            Self::Kotlin(KotlinContext::control_header())
        } else if lang.is_scala() {
            Self::Scala(ScalaContext::control_header())
        } else if lang == MacroLang::Bash {
            Self::Shell(ShellContext::control_header(ShellDialect::Bash))
        } else if lang == MacroLang::Zsh {
            Self::Shell(ShellContext::control_header(ShellDialect::Zsh))
        } else {
            Self::for_language(lang)
        }
    }

    pub(super) fn for_php_catch_header() -> Self {
        Self::Php(PhpContext::catch_header())
    }

    pub(super) fn with_layout(self) -> Self {
        match self {
            Self::Generic => Self::Generic,
            Self::Python(mut context) => {
                context.layout = true;
                Self::Python(context)
            }
            Self::EcmaScript(context) => Self::EcmaScript(context.with_layout()),
            Self::Rust(context) => Self::Rust(context.with_layout()),
            Self::Go(context) => Self::Go(context.with_layout()),
            Self::C(context) => Self::C(context.with_layout()),
            Self::Cpp(context) => Self::Cpp(context.with_layout()),
            Self::CSharp(context) => Self::CSharp(context.with_layout()),
            Self::Dart(context) => Self::Dart(context.with_layout()),
            Self::Java(context) => Self::Java(context.with_layout()),
            Self::Lua(context) => Self::Lua(context.with_layout()),
            Self::OCaml(context) => Self::OCaml(context.with_layout()),
            Self::Ruby(context) => Self::Ruby(context.with_layout()),
            Self::Php(context) => Self::Php(context.with_layout()),
            Self::Swift(context) => Self::Swift(context.with_layout()),
            Self::Kotlin(context) => Self::Kotlin(context.with_layout()),
            Self::Scala(context) => Self::Scala(context.with_layout()),
            Self::Shell(context) => Self::Shell(context.with_layout()),
        }
    }

    pub(super) fn classify_loop_separator(
        self,
        mut separator: LoopSeparator,
        body_tokens: &[TokenTree],
    ) -> LoopSeparator {
        if let Self::Shell(context) = self
            && context.is_array_layout()
            && is_string_literal(&separator.expr, " ")
        {
            separator.intent = SeparatorIntent::Space;
            return separator;
        }
        if matches!(self, Self::OCaml(_))
            && self.break_after_semicolon()
            && is_string_literal(&separator.expr, "; ")
        {
            separator.intent = SeparatorIntent::SemicolonSpace;
            return separator;
        }
        if self.break_after_comma() && is_string_literal(&separator.expr, ", ") {
            separator.intent = SeparatorIntent::CommaSpace {
                inline_soft_break: matches!(
                    self,
                    Self::Rust(_)
                        | Self::Go(_)
                        | Self::C(_)
                        | Self::Cpp(_)
                        | Self::CSharp(_)
                        | Self::Dart(_)
                        | Self::Java(_)
                        | Self::Lua(_)
                        | Self::OCaml(_)
                        | Self::Ruby(_)
                        | Self::Php(_)
                        | Self::Swift(_)
                        | Self::Kotlin(_)
                        | Self::Scala(_)
                ),
                trailing_comma_cap: self.loop_trailing_comma_cap(body_tokens),
            };
        }
        separator
    }

    fn loop_trailing_comma_cap(self, body_tokens: &[TokenTree]) -> LoopTrailingCommaCap {
        match self {
            Self::EcmaScript(context) => context.loop_trailing_comma_cap(body_tokens),
            Self::Rust(context) => context.loop_trailing_comma_cap(body_tokens),
            Self::C(context) => context.loop_trailing_comma_cap(),
            Self::Cpp(_)
            | Self::Java(_)
            | Self::OCaml(_)
            | Self::Ruby(_)
            | Self::Scala(_)
            | Self::Shell(_) => LoopTrailingCommaCap::Forbidden,
            Self::CSharp(context) => context.loop_trailing_comma_cap(),
            Self::Dart(context) => context.loop_trailing_comma_cap(),
            Self::Lua(context) => context.loop_trailing_comma_cap(),
            Self::Php(context) => context.loop_trailing_comma_cap(),
            Self::Swift(context) => context.loop_trailing_comma_cap(),
            Self::Kotlin(context) => context.loop_trailing_comma_cap(),
            Self::Generic | Self::Python(_) | Self::Go(_) => LoopTrailingCommaCap::Allowed,
        }
    }

    pub(super) fn inline_comment_suffix(self) -> Option<LineSuffixPlan> {
        match self {
            Self::Generic => None,
            Self::Python(context) => Some(LineSuffixPlan {
                leading_ws: "  ",
                width_mode: LineSuffixWidthMode::FromCommentLayout,
                break_policy: if context.layout {
                    LineSuffixBreakPolicy::BreakParent
                } else {
                    LineSuffixBreakPolicy::KeepParent
                },
                alignable: false,
            }),
            Self::EcmaScript(context) => Some(trailing_space_comment_suffix(context.in_layout())),
            Self::Rust(context) => Some(trailing_space_comment_suffix(context.in_layout())),
            Self::Go(context) => Some(context.inline_comment_suffix()),
            Self::C(context) => Some(context.inline_comment_suffix()),
            Self::Cpp(context) => Some(context.inline_comment_suffix()),
            Self::CSharp(context) => Some(trailing_space_comment_suffix(context.in_layout())),
            Self::Dart(context) => Some(trailing_space_comment_suffix(context.in_layout())),
            Self::Java(context) => Some(trailing_space_comment_suffix(context.in_layout())),
            Self::Lua(context) => Some(trailing_space_comment_suffix(context.in_layout())),
            Self::OCaml(context) => Some(trailing_space_comment_suffix(context.in_layout())),
            Self::Ruby(context) => Some(trailing_space_comment_suffix(context.in_layout())),
            Self::Php(context) => Some(trailing_space_comment_suffix(context.in_layout())),
            Self::Swift(context) => Some(context.inline_comment_suffix()),
            Self::Kotlin(context) => Some(trailing_space_comment_suffix(context.in_layout())),
            Self::Scala(context) => Some(trailing_space_comment_suffix(context.in_layout())),
            Self::Shell(context) => Some(context.inline_comment_suffix()),
        }
    }

    pub(super) fn angle_open_space_annotation(
        self,
        tokens: &[TokenTree],
        pos: usize,
        annotation: TokenAnnotation,
    ) -> TokenAnnotation {
        match self {
            Self::Cpp(_)
                if annotation == TokenAnnotation::GenericOpen
                    && super::cpp_groups::is_cpp_spaced_angle_open(tokens, pos) =>
            {
                TokenAnnotation::Normal
            }
            Self::Dart(context)
                if annotation == TokenAnnotation::GenericOpen
                    && context.spaces_before_generic_open(tokens, pos) =>
            {
                TokenAnnotation::Normal
            }
            Self::Java(context)
                if annotation == TokenAnnotation::GenericOpen
                    && context.spaces_before_generic_open(tokens, pos) =>
            {
                TokenAnnotation::Normal
            }
            Self::Kotlin(context)
                if annotation == TokenAnnotation::GenericOpen
                    && context.spaces_before_generic_open(tokens, pos) =>
            {
                TokenAnnotation::Normal
            }
            _ => annotation,
        }
    }

    pub(super) fn match_angle_group(
        self,
        tokens: &[TokenTree],
        annotations: &[TokenAnnotation],
        open_pos: usize,
    ) -> Option<(usize, Self, LayoutPlan)> {
        match self {
            Self::EcmaScript(context) => {
                let AngleGroupMatch {
                    close_pos,
                    child_policy,
                    layout,
                } = context.match_angle_group(tokens, annotations, open_pos)?;
                Some((close_pos, Self::EcmaScript(child_policy), layout))
            }
            Self::Rust(context) => {
                let AngleGroupMatch {
                    close_pos,
                    child_policy,
                    layout,
                } = context.match_angle_group(tokens, annotations, open_pos)?;
                Some((close_pos, Self::Rust(child_policy), layout))
            }
            Self::Cpp(context) => {
                let AngleGroupMatch {
                    close_pos,
                    child_policy,
                    layout,
                } = context.match_angle_group(tokens, annotations, open_pos)?;
                Some((close_pos, Self::Cpp(child_policy), layout))
            }
            Self::CSharp(context) => {
                let AngleGroupMatch {
                    close_pos,
                    child_policy,
                    layout,
                } = context.match_angle_group(tokens, annotations, open_pos)?;
                Some((close_pos, Self::CSharp(child_policy), layout))
            }
            Self::Dart(context) => {
                let AngleGroupMatch {
                    close_pos,
                    child_policy,
                    layout,
                } = context.match_angle_group(tokens, annotations, open_pos)?;
                Some((close_pos, Self::Dart(child_policy), layout))
            }
            Self::Java(context) => {
                let AngleGroupMatch {
                    close_pos,
                    child_policy,
                    layout,
                } = context.match_angle_group(tokens, annotations, open_pos)?;
                Some((close_pos, Self::Java(child_policy), layout))
            }
            Self::Swift(context) => {
                let AngleGroupMatch {
                    close_pos,
                    child_policy,
                    layout,
                } = context.match_angle_group(tokens, annotations, open_pos)?;
                Some((close_pos, Self::Swift(child_policy), layout))
            }
            Self::Kotlin(context) => {
                let AngleGroupMatch {
                    close_pos,
                    child_policy,
                    layout,
                } = context.match_angle_group(tokens, annotations, open_pos)?;
                Some((close_pos, Self::Kotlin(child_policy), layout))
            }
            _ => None,
        }
    }

    pub(super) fn python_expression_context(self) -> Option<super::python_expressions::Context> {
        use super::python_expressions::Context;
        let Self::Python(context) = self else {
            return None;
        };
        Some(match context.role {
            PythonGroupRole::Statement => Context::Statement,
            PythonGroupRole::CallArguments | PythonGroupRole::Decorator if context.layout => {
                Context::CallArguments
            }
            PythonGroupRole::Comprehension if context.layout => Context::Comprehension,
            PythonGroupRole::Parenthesized | PythonGroupRole::ControlHeader if context.layout => {
                Context::Parenthesized
            }
            _ => Context::Other,
        })
    }

    pub(super) fn annotate_group(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
    ) -> TokenAnnotation {
        match self {
            Self::Go(context)
                if group.delimiter() == Delimiter::Brace
                    && super::go_groups::is_tight_go_brace(context, tokens, pos, group) =>
            {
                TokenAnnotation::CallOpen
            }
            Self::C(context) => context.annotate_group(tokens, pos, group, annotation),
            Self::Cpp(_)
                if group.delimiter() == Delimiter::Brace
                    && super::cpp_groups::is_tight_cpp_brace(tokens, pos, group) =>
            {
                TokenAnnotation::CallOpen
            }
            Self::CSharp(context) => context.annotate_group(tokens, pos, group, annotation),
            Self::Dart(context) => context.annotate_group(tokens, pos, group, annotation),
            Self::Lua(context) => context.annotate_group(tokens, pos, group, annotation),
            Self::OCaml(context) => context.annotate_group(tokens, pos, group, annotation),
            Self::Ruby(context) => context.annotate_group(tokens, pos, group, annotation),
            Self::Php(context) => context.annotate_group(tokens, pos, group, annotation),
            Self::Swift(context) => context.annotate_group(tokens, pos, group, annotation),
            Self::Scala(context) => context.annotate_group(tokens, pos, group, annotation),
            Self::Shell(_)
                if group.delimiter() == Delimiter::Brace
                    && pos > 0
                    && super::util::is_spans_adjacent(&tokens[pos - 1], &tokens[pos]) =>
            {
                TokenAnnotation::CallOpen
            }
            _ => annotation,
        }
    }

    pub(super) fn enter_group(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
        inner: &[TokenTree],
    ) -> Self {
        let parent = match self {
            Self::EcmaScript(parent) => {
                return Self::EcmaScript(parent.enter_group(tokens, pos, group, annotation, inner));
            }
            Self::Rust(parent) => {
                return Self::Rust(parent.enter_group(tokens, pos, group, annotation, inner));
            }
            Self::Go(parent) => {
                return Self::Go(parent.enter_group(tokens, pos, group, annotation, inner));
            }
            Self::C(parent) => {
                return Self::C(parent.enter_group(tokens, pos, group, annotation, inner));
            }
            Self::Cpp(parent) => {
                return Self::Cpp(parent.enter_group(tokens, pos, group, annotation, inner));
            }
            Self::CSharp(parent) => {
                return Self::CSharp(parent.enter_group(tokens, pos, group, annotation, inner));
            }
            Self::Dart(parent) => {
                return Self::Dart(parent.enter_group(tokens, pos, group, annotation, inner));
            }
            Self::Java(parent) => {
                return Self::Java(parent.enter_group(tokens, pos, group, annotation, inner));
            }
            Self::Lua(parent) => {
                return Self::Lua(parent.enter_group(tokens, pos, group, annotation, inner));
            }
            Self::OCaml(parent) => {
                return Self::OCaml(parent.enter_group(tokens, pos, group, annotation, inner));
            }
            Self::Ruby(parent) => {
                return Self::Ruby(parent.enter_group(tokens, pos, group, annotation, inner));
            }
            Self::Php(parent) => {
                return Self::Php(parent.enter_group(tokens, pos, group, annotation, inner));
            }
            Self::Swift(parent) => {
                return Self::Swift(parent.enter_group(tokens, pos, group, annotation, inner));
            }
            Self::Kotlin(parent) => {
                return Self::Kotlin(parent.enter_group(tokens, pos, group, annotation, inner));
            }
            Self::Scala(parent) => {
                return Self::Scala(parent.enter_group(tokens, pos, group, annotation, inner));
            }
            Self::Shell(parent) => {
                return Self::Shell(parent.enter_group(tokens, pos, group, annotation, inner));
            }
            Self::Python(parent) => parent,
            Self::Generic => return Self::Generic,
        };
        let role = if group.delimiter() == Delimiter::None {
            PythonGroupRole::Parenthesized
        } else if python_contains_comprehension_for(inner)
            && !python_control_header_before(tokens, pos)
        {
            PythonGroupRole::Comprehension
        } else {
            match group.delimiter() {
                Delimiter::Brace => {
                    if python_contains_punct(inner, ':') {
                        PythonGroupRole::Dict
                    } else {
                        PythonGroupRole::Set
                    }
                }
                Delimiter::Bracket => {
                    if annotation == TokenAnnotation::CallOpen {
                        if python_type_like_before(tokens, pos) {
                            PythonGroupRole::TypeArguments
                        } else {
                            PythonGroupRole::Subscript
                        }
                    } else {
                        PythonGroupRole::List
                    }
                }
                Delimiter::Parenthesis => {
                    if python_decorator_before(tokens, pos) {
                        PythonGroupRole::Decorator
                    } else if python_control_header_before(tokens, pos) {
                        PythonGroupRole::ControlHeader
                    } else if python_function_parameter_group(tokens, pos) {
                        PythonGroupRole::FunctionParameters
                    } else if annotation == TokenAnnotation::CallOpen {
                        PythonGroupRole::CallArguments
                    } else if python_contains_punct(inner, ',') {
                        PythonGroupRole::Tuple
                    } else {
                        PythonGroupRole::Parenthesized
                    }
                }
                Delimiter::None => PythonGroupRole::Parenthesized,
            }
        };
        Self::Python(PythonContext {
            role,
            layout: parent.layout,
            comprehension_target: false,
        })
    }

    pub(super) fn annotate_punctuation(
        self,
        tokens: &[TokenTree],
        annotations: &[TokenAnnotation],
        pos: usize,
        annotation: TokenAnnotation,
    ) -> TokenAnnotation {
        let context = match self {
            Self::EcmaScript(context) => {
                return context.annotate_punctuation(tokens, annotations, pos, annotation);
            }
            Self::Rust(context) => {
                return context.annotate_punctuation(tokens, annotations, pos, annotation);
            }
            Self::Go(context) => {
                return context.annotate_punctuation(tokens, annotations, pos, annotation);
            }
            Self::C(context) => {
                return context.annotate_punctuation(tokens, annotations, pos, annotation);
            }
            Self::Cpp(context) => {
                return context.annotate_punctuation(tokens, annotations, pos, annotation);
            }
            Self::CSharp(context) => {
                return context.annotate_punctuation(tokens, annotations, pos, annotation);
            }
            Self::Dart(context) => {
                return context.annotate_punctuation(tokens, annotations, pos, annotation);
            }
            Self::Java(context) => {
                return context.annotate_punctuation(tokens, annotations, pos, annotation);
            }
            Self::Lua(context) => {
                return context.annotate_punctuation(tokens, annotations, pos, annotation);
            }
            Self::OCaml(context) => {
                return context.annotate_punctuation(tokens, annotations, pos, annotation);
            }
            Self::Ruby(context) => {
                return context.annotate_punctuation(tokens, annotations, pos, annotation);
            }
            Self::Php(context) => {
                return context.annotate_punctuation(tokens, annotations, pos, annotation);
            }
            Self::Swift(context) => {
                return context.annotate_punctuation(tokens, annotations, pos, annotation);
            }
            Self::Kotlin(context) => {
                return context.annotate_punctuation(tokens, annotations, pos, annotation);
            }
            Self::Scala(context) => {
                return context.annotate_punctuation(tokens, annotations, pos, annotation);
            }
            Self::Shell(context) => {
                return context.annotate_punctuation(tokens, annotations, pos, annotation);
            }
            Self::Python(context) => context,
            Self::Generic => return annotation,
        };
        let Some(TokenTree::Punct(punctuation)) = tokens.get(pos) else {
            return annotation;
        };
        let mut annotation = annotation;
        let is_walrus = punctuation.spacing() == Spacing::Joint
            && matches!(
                tokens.get(pos + 1),
                Some(TokenTree::Punct(next)) if next.as_char() == '='
            );
        if punctuation.as_char() == ':' && context.role == PythonGroupRole::Subscript && !is_walrus
        {
            annotation = TokenAnnotation::SliceColon;
        }
        if punctuation.as_char() == '.'
            && pos > 0
            && matches!(&tokens[pos - 1], TokenTree::Ident(id) if id == "from")
        {
            annotation = TokenAnnotation::DotArg;
        }
        if punctuation.as_char() == '=' && context.is_assign_adjacent(tokens, pos) {
            annotation = TokenAnnotation::AssignAdjacent;
        }
        annotation
    }

    pub(super) fn after_ident(self, ident: &str) -> Self {
        match self {
            Self::Python(context)
                if ident == "lambda" && context.role == PythonGroupRole::Statement =>
            {
                Self::Python(PythonContext {
                    role: PythonGroupRole::LambdaParameters,
                    layout: context.layout,
                    comprehension_target: context.comprehension_target,
                })
            }
            Self::Python(context) if context.role == PythonGroupRole::Comprehension => {
                let mut context = context;
                if ident == "for" {
                    context.comprehension_target = true;
                } else if ident == "in" {
                    context.comprehension_target = false;
                }
                Self::Python(context)
            }
            _ => self,
        }
    }

    pub(super) fn after_punctuation(self, punctuation: char) -> Self {
        match self {
            Self::Python(context)
                if punctuation == ':' && context.role == PythonGroupRole::LambdaParameters =>
            {
                Self::Python(PythonContext {
                    role: PythonGroupRole::Statement,
                    layout: context.layout,
                    comprehension_target: context.comprehension_target,
                })
            }
            Self::Cpp(context) => Self::Cpp(context.after_punctuation(punctuation)),
            _ => self,
        }
    }

    pub(super) fn break_after_comma(self) -> bool {
        match self {
            Self::Generic => false,
            Self::Python(PythonContext {
                layout: true,
                comprehension_target: false,
                ..
            }) => true,
            Self::Python(_) => false,
            Self::EcmaScript(context) => context.break_after_comma(),
            Self::Rust(context) => context.break_after_comma(),
            Self::Go(context) => context.break_after_comma(),
            Self::C(context) => context.break_after_comma(),
            Self::Cpp(context) => context.break_after_comma(),
            Self::CSharp(context) => context.break_after_comma(),
            Self::Dart(context) => context.break_after_comma(),
            Self::Java(context) => context.break_after_comma(),
            Self::Lua(context) => context.break_after_comma(),
            Self::OCaml(context) => context.break_after_comma(),
            Self::Ruby(context) => context.break_after_comma(),
            Self::Php(context) => context.break_after_comma(),
            Self::Swift(context) => context.break_after_comma(),
            Self::Kotlin(context) => context.break_after_comma(),
            Self::Scala(context) => context.break_after_comma(),
            Self::Shell(_) => false,
        }
    }

    pub(super) fn pads_shell_test_bracket(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        annotation: TokenAnnotation,
    ) -> bool {
        match self {
            Self::Shell(context) => context.pads_test_bracket(tokens, pos, group, annotation),
            _ => false,
        }
    }

    pub(super) fn break_after_semicolon(self) -> bool {
        match self {
            Self::CSharp(context) => context.break_after_semicolon(),
            Self::OCaml(context) => context.break_after_semicolon(),
            Self::Php(context) => context.break_after_semicolon(),
            _ => false,
        }
    }

    pub(super) fn colon_spacing(
        self,
        tokens: &[TokenTree],
        annotations: &[TokenAnnotation],
        pos: usize,
    ) -> Option<ColonSpacing> {
        match self {
            Self::CSharp(context) => context.colon_spacing(tokens, annotations, pos),
            Self::Dart(context) => context.colon_spacing(tokens, annotations, pos),
            Self::Kotlin(context) => context.colon_spacing(tokens, annotations, pos),
            Self::OCaml(context) => context.colon_spacing(tokens, annotations, pos),
            Self::Scala(context) => context.colon_spacing(tokens, annotations, pos),
            _ => None,
        }
    }

    pub(super) fn uses_map_entry_colons(self) -> bool {
        match self {
            Self::Python(PythonContext {
                role: PythonGroupRole::Dict,
                ..
            }) => true,
            Self::EcmaScript(context) => context.is_object_like(),
            Self::Rust(context) => context.is_struct_like(),
            Self::Go(context) => context.is_keyed_literal(),
            Self::Ruby(context) => context.uses_map_entry_colons(),
            _ => false,
        }
    }

    pub(super) fn pads_inline_braces(
        self,
        tokens: &[TokenTree],
        pos: usize,
        group: &Group,
        inner: &[TokenTree],
    ) -> bool {
        match self {
            Self::Rust(context) => context.pads_inline_braces(tokens, pos, group, inner),
            Self::Cpp(context) => context.pads_inline_braces(group, inner),
            Self::CSharp(context) => context.pads_inline_braces(group, inner),
            Self::Ruby(context) => context.pads_inline_braces(group, inner),
            Self::Swift(context) => context.pads_inline_braces(group, inner),
            Self::Kotlin(context) => context.pads_inline_braces(group, inner),
            Self::Scala(context) => context.pads_inline_braces(tokens, pos, group, inner),
            _ => false,
        }
    }

    pub(super) fn break_before_comprehension_clause(
        self,
        tokens: &[TokenTree],
        pos: usize,
    ) -> bool {
        if !matches!(
            self,
            Self::Python(PythonContext {
                role: PythonGroupRole::Comprehension,
                layout: true,
                ..
            })
        ) {
            return false;
        }
        let ident = &tokens[pos];
        if is_ident(ident, "for") {
            comprehension_for_start(tokens, pos) == pos
        } else {
            (is_ident(ident, "if") && python_contains_comprehension_for(&tokens[..pos]))
                || (is_ident(ident, "async")
                    && tokens
                        .get(pos + 1)
                        .is_some_and(|next| is_ident(next, "for")))
        }
    }

    pub(super) fn type_witness_attaches_to_next(
        self,
        tokens: &[TokenTree],
        annotations: &[TokenAnnotation],
        open_pos: usize,
        close_pos: usize,
    ) -> bool {
        match self {
            Self::Java(context) => {
                context.type_witness_attaches_to_next(tokens, annotations, open_pos, close_pos)
            }
            _ => false,
        }
    }

    pub(super) fn layout_spec(
        self,
        group: &Group,
        inner: &[TokenTree],
        open: &str,
        close: &str,
    ) -> Option<LayoutPlan> {
        let context = match self {
            Self::EcmaScript(context) => return context.layout_spec(group, inner, open, close),
            Self::Rust(context) => return context.layout_spec(group, inner, open, close),
            Self::Go(context) => return context.layout_spec(group, inner, open, close),
            Self::C(context) => return context.layout_spec(group, inner, open, close),
            Self::Cpp(context) => return context.layout_spec(group, inner, open, close),
            Self::CSharp(context) => return context.layout_spec(group, inner, open, close),
            Self::Dart(context) => return context.layout_spec(group, inner, open, close),
            Self::Java(context) => return context.layout_spec(group, inner),
            Self::Lua(context) => return context.layout_spec(group, inner, open, close),
            Self::Ruby(context) => return context.layout_spec(group, inner, open, close),
            Self::Php(context) => return context.layout_spec(group, inner, open, close),
            Self::Swift(context) => return context.layout_spec(group, inner, open, close),
            Self::Kotlin(context) => return context.layout_spec(group, inner, open, close),
            Self::Scala(context) => return context.layout_spec(group, inner, open, close),
            Self::OCaml(_) | Self::Shell(_) => return None,
            Self::Python(context) => context,
            Self::Generic => return None,
        };
        if group.delimiter() == Delimiter::None || group_has_explicit_newline(group, inner) {
            return None;
        }
        let effective = strip_trailing_inline_comments(inner);
        let comma_count = effective.iter().filter(|token| is_comma(token)).count();
        let explicit_comma = effective.last().is_some_and(is_comma);
        let edges = if !inner.is_empty()
            && matches!(
                context.role,
                PythonGroupRole::Tuple
                    | PythonGroupRole::List
                    | PythonGroupRole::Dict
                    | PythonGroupRole::Set
            ) {
            LayoutEdgesPlan::Coupled
        } else {
            LayoutEdgesPlan::WithBreaks
        };
        Some(LayoutPlan::Delimited(DelimitedLayout {
            edges,
            trailing_comma: if context.role.has_comma_items() && comma_count > 0 && !explicit_comma
            {
                TrailingCommaPolicy::IfBroken
            } else {
                TrailingCommaPolicy::Never
            },
            force_break: if context.role.has_comma_items()
                && explicit_comma
                && !(comma_count == 1 && context.role.keeps_singleton_comma_inline())
            {
                LayoutForceBreak::Forced
            } else {
                LayoutForceBreak::Automatic
            },
            delimited_loop: if context.role.has_comma_items()
                || context.role == PythonGroupRole::Parenthesized
            {
                Some(DelimitedLoopLayout {
                    edges: if context.role == PythonGroupRole::Parenthesized {
                        LayoutEdgesPlan::Coupled
                    } else {
                        edges
                    },
                    singleton_comma: if context.role.keeps_singleton_comma_inline() {
                        SingletonCommaPolicy::KeepInline
                    } else {
                        SingletonCommaPolicy::ForceBroken
                    },
                    trailing_comma_cap: LoopTrailingCommaCap::Allowed,
                    single_item_trailing: SingleItemTrailingComma::Never,
                })
            } else {
                None
            },
            flat_prefix: String::new(),
            flat_suffix: close.to_string(),
            broken_prefix: String::new(),
            broken_suffix: close.to_string(),
        }))
    }
}

pub(super) const fn trailing_space_comment_suffix(in_layout: bool) -> LineSuffixPlan {
    LineSuffixPlan {
        leading_ws: " ",
        width_mode: LineSuffixWidthMode::IgnoreWidth,
        break_policy: if in_layout {
            LineSuffixBreakPolicy::BreakParent
        } else {
            LineSuffixBreakPolicy::KeepParent
        },
        alignable: false,
    }
}

pub(super) fn comprehension_for_start(tokens: &[TokenTree], for_pos: usize) -> usize {
    if tokens[..for_pos]
        .last()
        .is_some_and(|previous| is_ident(previous, "async"))
    {
        for_pos - 1
    } else {
        for_pos
    }
}

impl PythonGroupRole {
    fn has_comma_items(self) -> bool {
        !matches!(
            self,
            Self::Statement | Self::Comprehension | Self::ControlHeader | Self::Parenthesized
        )
    }

    fn keeps_singleton_comma_inline(self) -> bool {
        matches!(
            self,
            Self::Tuple | Self::Parenthesized | Self::Subscript | Self::TypeArguments
        )
    }
}

impl PythonContext {
    fn is_assign_adjacent(self, tokens: &[TokenTree], pos: usize) -> bool {
        match self.role {
            PythonGroupRole::CallArguments | PythonGroupRole::Decorator => {
                python_keyword_equals(tokens, pos)
            }
            PythonGroupRole::FunctionParameters | PythonGroupRole::LambdaParameters => {
                python_default_equals(tokens, pos)
            }
            _ => false,
        }
    }
}

fn python_function_parameter_group(tokens: &[TokenTree], pos: usize) -> bool {
    if pos < 2 {
        return false;
    }
    let is_def = |index: usize| matches!(&tokens[index], TokenTree::Ident(id) if id == "def");
    matches!(&tokens[pos - 1], TokenTree::Ident(_)) && is_def(pos - 2)
}

fn is_string_literal(expr: &syn::Expr, expected: &str) -> bool {
    matches!(
        expr,
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(value),
            ..
        }) if value.value() == expected
    )
}
fn python_contains_comprehension_for(tokens: &[TokenTree]) -> bool {
    tokens.iter().enumerate().any(|(index, token)| {
        matches!(token, TokenTree::Ident(value) if value == "for")
            && !matches!(
                index.checked_sub(1).and_then(|previous| tokens.get(previous)),
                Some(TokenTree::Punct(dollar)) if dollar.as_char() == '$'
            )
    })
}

fn python_contains_punct(tokens: &[TokenTree], punctuation: char) -> bool {
    tokens
        .iter()
        .any(|token| matches!(token, TokenTree::Punct(value) if value.as_char() == punctuation))
}

fn python_control_header_before(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0
        && matches!(
            &tokens[pos - 1],
            TokenTree::Ident(keyword)
                if matches!(keyword.to_string().as_str(), "if" | "for" | "while" | "with" | "match")
        )
}

fn python_decorator_before(tokens: &[TokenTree], pos: usize) -> bool {
    pos >= 2 && matches!(&tokens[pos - 2], TokenTree::Punct(at) if at.as_char() == '@')
}

fn python_type_like_before(tokens: &[TokenTree], pos: usize) -> bool {
    pos > 0
        && match &tokens[pos - 1] {
            TokenTree::Ident(identifier) => identifier
                .to_string()
                .chars()
                .next()
                .is_some_and(char::is_uppercase),
            TokenTree::Group(_) => true,
            TokenTree::Punct(punctuation) => punctuation.as_char() == '>',
            _ => false,
        }
}

pub(super) fn python_keyword_equals(tokens: &[TokenTree], pos: usize) -> bool {
    let Some(TokenTree::Punct(current)) = tokens.get(pos) else {
        return false;
    };
    if current.as_char() != '=' {
        return false;
    }
    if pos + 1 < tokens.len()
        && matches!(&tokens[pos + 1], TokenTree::Punct(next) if next.as_char() == '=' || next.as_char() == '>')
        && current.spacing() == Spacing::Joint
    {
        return false;
    }
    if pos > 0 {
        match &tokens[pos - 1] {
            TokenTree::Punct(previous)
                if matches!(
                    previous.as_char(),
                    '!' | '<' | '>' | ':' | '+' | '-' | '*' | '/' | '%' | '&' | '|' | '^' | '@'
                ) =>
            {
                return false;
            }
            _ => {}
        }
    }
    match tokens.get(pos.wrapping_sub(1)) {
        Some(TokenTree::Ident(_)) => true,
        Some(TokenTree::Group(_)) if pos >= 3 => {
            matches!(&tokens[pos - 2], TokenTree::Ident(kind) if kind == "N")
                && matches!(&tokens[pos - 3], TokenTree::Punct(dollar) if dollar.as_char() == '$')
        }
        _ => false,
    }
}

pub(super) fn python_default_equals(tokens: &[TokenTree], pos: usize) -> bool {
    if !python_keyword_equals(tokens, pos) {
        return false;
    }
    let mut index = pos;
    while index > 0 {
        index -= 1;
        match &tokens[index] {
            TokenTree::Punct(p) if p.as_char() == ',' || p.as_char() == '(' => break,
            TokenTree::Punct(p) if p.as_char() == ':' => return false,
            _ => {}
        }
    }
    true
}

/// Accumulated token-local state threaded through the format-string builder.
pub(super) struct SpacingState {
    pub prev: PrevTokenKind,
    pub colon_ctx: ColonContext,
    /// Number of open ternary `?` expressions at the current group nesting level.
    pub ternary_depth: usize,
    /// End position (line, column) of the last specifier's closing group,
    /// used to detect adjacent specifiers like `$L("a")$L("b")`.
    pub prev_specifier_end: Option<(usize, usize)>,
}

impl SpacingState {
    pub fn new(lang: MacroLang) -> Self {
        Self {
            prev: PrevTokenKind::None,
            colon_ctx: if lang.default_colon_is_space_before() {
                ColonContext::SpaceBefore
            } else {
                ColonContext::TypeAnnotation
            },
            ternary_depth: 0,
            prev_specifier_end: None,
        }
    }
}

/// Insert a space between the previous and current tokens if needed.
pub(super) fn maybe_space(
    format: &mut String,
    state: &SpacingState,
    current: PrevTokenKind,
    annotation: TokenAnnotation,
) {
    maybe_space_with_colon(format, state, current, annotation, None);
}

/// Insert a space between the previous and current tokens if needed,
/// applying an optional single-token colon spacing override.
pub(super) fn maybe_space_with_colon(
    format: &mut String,
    state: &SpacingState,
    current: PrevTokenKind,
    annotation: TokenAnnotation,
    local_colon: Option<ColonSpacing>,
) {
    let prev = state.prev;

    if prev == PrevTokenKind::None || prev == PrevTokenKind::GroupOpen {
        return;
    }

    // %W already provides a space (or newline), so don't add another.
    if prev == PrevTokenKind::SoftBreak {
        return;
    }

    // Annotation-based suppression (replaces old suppress_space flag).
    match annotation {
        TokenAnnotation::MacroBang
        | TokenAnnotation::GenericClose
        | TokenAnnotation::ClosurePipeClose
        | TokenAnnotation::TightBefore
        | TokenAnnotation::SafeCallQ
        | TokenAnnotation::PostfixIncDec
        | TokenAnnotation::PostfixStar
        | TokenAnnotation::PostfixAmpersand
        | TokenAnnotation::PostfixQuestion
        | TokenAnnotation::ArrowOp
        | TokenAnnotation::AssignAdjacent
        | TokenAnnotation::SliceColon
        | TokenAnnotation::MethodCallColon
        | TokenAnnotation::DashSep
        | TokenAnnotation::SlashSep => return,
        TokenAnnotation::GenericOpen if prev != PrevTokenKind::Keyword => return,
        _ => {}
    }

    // No space after prefix operators, path separators, or generic openers.
    if matches!(
        prev,
        PrevTokenKind::PrefixOp(_)
            | PrevTokenKind::PathSep
            | PrevTokenKind::GenericOpen
            | PrevTokenKind::DollarLiteral
    ) {
        return;
    }

    // No space before certain punctuation.
    if let PrevTokenKind::Punct(ch, _) = current {
        match ch {
            ',' | ')' | ']' => return,
            ';' if !matches!(
                annotation,
                TokenAnnotation::SpacedBinaryPunct | TokenAnnotation::PrefixOp
            ) =>
            {
                return;
            }
            '.' if !matches!(
                annotation,
                TokenAnnotation::DotArg
                    | TokenAnnotation::PrefixOp
                    | TokenAnnotation::SpacedBinaryPunct
            ) =>
            {
                return;
            }
            ':' if annotation != TokenAnnotation::DoubleColonOp
                && annotation != TokenAnnotation::SymbolColon =>
            {
                match local_colon {
                    Some(ColonSpacing::Suppress) => return,
                    Some(ColonSpacing::SpaceBefore) => {}
                    None if state.ternary_depth > 0 => {}
                    None => match state.colon_ctx {
                        ColonContext::ForRange | ColonContext::SpaceBefore => {}
                        ColonContext::TypeAnnotation | ColonContext::MapEntry => return,
                    },
                }
            }
            _ => {}
        }
    }

    // No space between joint punctuation (===, !==, ->, ::, etc.).
    if let PrevTokenKind::Punct(_, Spacing::Joint) = prev {
        return;
    }

    // No space after opening punctuation.
    if let PrevTokenKind::Punct('(' | '[' | '.' | '!' | '~' | '@' | '#', _) = prev {
        return;
    }

    // No space before `(`, `[`, or `{` when span-adjacent to preceding callable token
    // (function call, array index, macro invocation). Non-adjacent groups get default spacing.
    if annotation == TokenAnnotation::CallOpen {
        return;
    }

    // Default: add a space between tokens.
    format.push(' ');
}

#[cfg(test)]
mod tests {
    use proc_macro2::{Delimiter, Group, TokenStream, TokenTree};
    use std::str::FromStr;

    use super::*;

    fn tokens(source: &str) -> Vec<TokenTree> {
        TokenStream::from_str(source)
            .expect("test token stream parses")
            .into_iter()
            .collect()
    }

    fn group_role(source: &str, position: usize, annotation: TokenAnnotation) -> PythonGroupRole {
        let tokens = tokens(source);
        let TokenTree::Group(group) = &tokens[position] else {
            panic!("expected group at token position {position}");
        };
        let inner = group.stream().into_iter().collect::<Vec<_>>();
        let policy = MacroSpacingPolicy::for_language(MacroLang::Python)
            .enter_group(&tokens, position, group, annotation, &inner);
        let MacroSpacingPolicy::Python(context) = policy else {
            panic!("expected Python policy");
        };
        context.role
    }

    #[test]
    fn generic_policy_has_no_language_layout_state() {
        let generic = MacroSpacingPolicy::Generic;
        let group = Group::new(Delimiter::Parenthesis, TokenStream::new());
        assert!(!generic.break_after_comma());
        assert!(
            generic
                .with_layout()
                .layout_spec(&group, &[], "(", ")")
                .is_none()
        );
    }

    #[test]
    fn python_layout_is_policy_owned_and_role_preserving() {
        let python = MacroSpacingPolicy::for_language(MacroLang::Python);
        assert!(!python.break_after_comma());
        assert!(python.with_layout().break_after_comma());

        let ocaml = MacroSpacingPolicy::for_language(MacroLang::OCaml);
        assert_eq!(
            ocaml
                .with_layout()
                .inline_comment_suffix()
                .map(|s| s.break_policy),
            Some(LineSuffixBreakPolicy::BreakParent)
        );
    }

    #[test]
    fn python_group_roles_cover_declarations_and_collections() {
        assert_eq!(
            group_role("def build(value)", 2, TokenAnnotation::Normal),
            PythonGroupRole::FunctionParameters
        );
        assert_eq!(
            group_role("Foo[Value]", 1, TokenAnnotation::CallOpen),
            PythonGroupRole::TypeArguments
        );
        assert_eq!(
            group_role("items[0]", 1, TokenAnnotation::CallOpen),
            PythonGroupRole::Subscript
        );
        assert_eq!(
            group_role("[value]", 0, TokenAnnotation::Normal),
            PythonGroupRole::List
        );
        assert_eq!(
            group_role("(first, second)", 0, TokenAnnotation::Normal),
            PythonGroupRole::Tuple
        );
        assert_eq!(
            group_role("{key: value}", 0, TokenAnnotation::Normal),
            PythonGroupRole::Dict
        );
        assert_eq!(
            group_role("{value}", 0, TokenAnnotation::Normal),
            PythonGroupRole::Set
        );
        assert_eq!(
            group_role("[value for value in values]", 0, TokenAnnotation::Normal),
            PythonGroupRole::Comprehension
        );
        assert_eq!(
            group_role("@decorator(value)", 2, TokenAnnotation::CallOpen),
            PythonGroupRole::Decorator
        );
        assert_eq!(
            group_role("if (value)", 1, TokenAnnotation::Normal),
            PythonGroupRole::ControlHeader
        );
        assert_eq!(
            group_role("(value)", 0, TokenAnnotation::Normal),
            PythonGroupRole::Parenthesized
        );
    }

    #[test]
    fn python_group_roles_ignore_macro_for_markers() {
        assert_eq!(
            group_role("call($for(value))", 1, TokenAnnotation::CallOpen),
            PythonGroupRole::CallArguments
        );
    }

    #[test]
    fn python_policy_punctuation_helpers_cover_context_boundaries() {
        let python = MacroSpacingPolicy::for_language(MacroLang::Python);
        let ident = tokens("identifier");
        assert_eq!(
            python.annotate_punctuation(&ident, &[], 0, TokenAnnotation::Normal),
            TokenAnnotation::Normal
        );
        let from = tokens("from .");
        assert_eq!(
            python.annotate_punctuation(&from, &[], 1, TokenAnnotation::Normal),
            TokenAnnotation::DotArg
        );

        let call_tokens = tokens("call(value)");
        let TokenTree::Group(call_group) = &call_tokens[1] else {
            panic!("expected call group");
        };
        let call_inner = tokens("value");
        let call_policy = python.enter_group(
            &call_tokens,
            1,
            call_group,
            TokenAnnotation::CallOpen,
            &call_inner,
        );
        let equals = tokens("value=1");
        assert_eq!(
            call_policy.annotate_punctuation(&equals, &[], 1, TokenAnnotation::Normal),
            TokenAnnotation::AssignAdjacent
        );

        assert!(!python_keyword_equals(&tokens("x += 1"), 2));
        assert!(!python_keyword_equals(&tokens("x == 1"), 1));
        assert!(!python_keyword_equals(&tokens("= 1"), 0));
        assert!(!python_default_equals(&tokens("x: int = 1"), 3));

        let group_before = tokens("(x)(y)");
        assert!(python_type_like_before(&group_before, 1));
        let punctuation_before = tokens(">(x)");
        assert!(python_type_like_before(&punctuation_before, 1));

        // Python subscript marks slice `:` as SliceColon but leaves walrus `:=` Normal.
        let subscript_tokens = tokens("items[i := 0 : j := 1]");
        let subscript_group = Group::new(Delimiter::Bracket, TokenStream::new());
        let subscript_inner = tokens("i := 0 : j := 1");
        let subscript_policy = python.enter_group(
            &subscript_tokens,
            1,
            &subscript_group,
            TokenAnnotation::CallOpen,
            &subscript_inner,
        );
        assert_eq!(
            subscript_policy.annotate_punctuation(
                &subscript_inner,
                &[],
                1,
                TokenAnnotation::Normal
            ),
            TokenAnnotation::Normal
        );
        assert_eq!(
            subscript_policy.annotate_punctuation(
                &subscript_inner,
                &[],
                4,
                TokenAnnotation::Normal
            ),
            TokenAnnotation::SliceColon
        );
        assert_eq!(
            subscript_policy.annotate_punctuation(
                &subscript_inner,
                &[],
                6,
                TokenAnnotation::Normal
            ),
            TokenAnnotation::Normal
        );
    }
}
