//! Go language implementation.

use crate::code_block::{Arg, CodeBlock};
use crate::code_node::{BlockIntent, CodeNode};
use crate::error::{FunctionLoweringError, ImportError, SigilStitchError};
use crate::import::{ImportEntry, ImportGroup};
use crate::lang::capability::{
    FunctionBodyPolicy, FunctionCapability, FunctionCapabilityProfile, FunctionContext,
    FunctionForm, LanguageCapabilities, TypeCapability, TypeDeclarationCapability,
    TypeKindCapabilityProfile,
};
#[expect(deprecated, reason = "0.6.8 compatibility implementation")]
use crate::lang::config::{
    BlockSyntaxConfig, EnumAndAnnotationConfig, FunctionSyntaxConfig, GenericSyntaxConfig,
    TypeDeclSyntaxConfig, TypePresentationConfig,
};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};
#[expect(
    deprecated,
    reason = "re-export or import released compatibility inputs"
)]
use crate::spec::where_spec::{TypeParamSpec, render_type_params_for};
#[expect(deprecated, reason = "0.6.8 compatibility implementation")]
use crate::type_name::{FunctionPresentation, TypeName, TypePresentation, WildcardPresentation};

/// Go language implementation.
///
/// Go-specific behaviors:
/// - Tab indentation (default)
/// - No semicolons
/// - Package-level imports with qualified references (`http.Server`)
/// - Visibility by name capitalization (no keywords)
/// - `type Name struct` / `type Name interface` declaration syntax
/// - `[T constraint]` generic syntax (Go 1.18+)
/// - Receiver methods: `func (r *Type) Method()`
///
/// # Multiple return values
///
/// Go functions commonly return `(T, error)`. Represent each result as an
/// ordered return slot:
/// ```text
/// fb.returns(vec![
///     TypeName::primitive("int"),
///     TypeName::primitive("error"),
/// ]);
/// ```
#[derive(Debug, Clone)]
pub struct Go {
    /// Indent with this string (default: "\t").
    pub indent: String,
    /// File extension (default: "go").
    pub extension: String,
}

impl Default for Go {
    fn default() -> Self {
        Self {
            indent: "\t".to_string(),
            extension: "go".to_string(),
        }
    }
}

impl Go {
    /// Create a new Go language instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the indent string (e.g., `"\t"` for gofmt-style tabs, `"    "` for 4 spaces).
    pub fn with_indent(mut self, s: &str) -> Self {
        self.indent = s.to_string();
        self
    }

    /// Set the file extension (default: `"go"`).
    pub fn with_extension(mut self, s: &str) -> Self {
        self.extension = s.to_string();
        self
    }
}

const GO_RESERVED: &[&str] = &[
    "break",
    "case",
    "chan",
    "const",
    "continue",
    "default",
    "defer",
    "else",
    "fallthrough",
    "for",
    "func",
    "go",
    "goto",
    "if",
    "import",
    "interface",
    "map",
    "package",
    "range",
    "return",
    "select",
    "struct",
    "switch",
    "type",
    "var",
];

fn is_valid_import_alias(alias: &str) -> bool {
    use unicode_general_category::{GeneralCategory, get_general_category};

    fn is_letter(character: char) -> bool {
        use GeneralCategory::*;
        matches!(
            get_general_category(character),
            UppercaseLetter | LowercaseLetter | TitlecaseLetter | ModifierLetter | OtherLetter
        )
    }

    let mut characters = alias.chars();
    alias != "_"
        && characters
            .next()
            .is_some_and(|character| character == '_' || is_letter(character))
        && characters.all(|character| {
            character == '_'
                || is_letter(character)
                || get_general_category(character) == GeneralCategory::DecimalNumber
        })
        && !GO_RESERVED.contains(&alias)
}

/// Extract the package name from a Go import path.
///
/// `"net/http"` → `"http"`, `"encoding/json"` → `"json"`, `"fmt"` → `"fmt"`.
fn package_name(module: &str) -> &str {
    module.rsplit('/').next().unwrap_or(module)
}

/// Returns true if the module path looks like a standard library package.
///
/// Go stdlib packages don't contain a dot in the first path segment
/// (e.g., `"fmt"`, `"net/http"` vs `"github.com/foo/bar"`).
fn is_stdlib(module: &str) -> bool {
    let first_segment = module.split('/').next().unwrap_or(module);
    !first_segment.contains('.')
}

impl Go {
    /// Returns true for function-body closes that may continue as an IIFE.
    #[expect(deprecated, reason = "0.6.8 block-node compatibility bridge")]
    fn is_func_block_close(node: &CodeNode) -> bool {
        match node {
            CodeNode::BlockCloseIntent {
                intent: BlockIntent::Function,
                ..
            } => true,
            CodeNode::BlockClose(s) => s.contains("func"),
            _ => false,
        }
    }

    /// Rewrite IIFE continuation: fuse `}` + `()` onto the same line.
    ///
    /// The pattern `go func() { ... }();` produces nodes:
    ///   BlockCloseIntent("go func()", Function), StatementBegin,
    ///   Literal("(...)"), StatementEnd, Newline
    ///
    /// We fuse these into:
    ///   Literal("}"), Literal("(...)"), Newline
    fn rewrite_iife(nodes: &mut Vec<CodeNode>) {
        let mut i = 0;
        while i < nodes.len() {
            if !Self::is_func_block_close(&nodes[i]) {
                i += 1;
                continue;
            }

            // end_control_flow() now pushes [Dedent, BlockClose, Newline].
            // Skip past BlockClose and the trailing Newline to find the
            // call statement (StatementBegin).
            let call_start = if i + 1 < nodes.len() && matches!(&nodes[i + 1], CodeNode::Newline) {
                i + 2
            } else {
                i + 1
            };

            let remaining = nodes.len() - call_start;
            if remaining >= 3 && matches!(&nodes[call_start], CodeNode::StatementBegin) {
                // Find StatementEnd
                let end_idx = nodes[(call_start + 1)..]
                    .iter()
                    .position(|n| matches!(n, CodeNode::StatementEnd))
                    .map(|pos| pos + call_start + 1);

                if let Some(stmt_end) = end_idx {
                    // Collect the call literal nodes between StatementBegin and StatementEnd
                    let call_nodes: Vec<CodeNode> = nodes[(call_start + 1)..stmt_end].to_vec();

                    // Check that this looks like a call (starts with "(")
                    let looks_like_call = call_nodes
                        .iter()
                        .any(|n| matches!(n, CodeNode::Literal(s) if s.starts_with('(')));

                    if looks_like_call {
                        // Remove: BlockClose, Newline(from end_control_flow),
                        // StatementBegin, ...call_nodes..., StatementEnd,
                        // and optionally the trailing Newline from add_statement
                        let mut remove_end = stmt_end + 1; // exclusive
                        if remove_end < nodes.len()
                            && matches!(&nodes[remove_end], CodeNode::Newline)
                        {
                            remove_end += 1;
                        }

                        // Replace with Literal("}") + call_nodes + Newline
                        let mut replacement = Vec::with_capacity(2 + call_nodes.len());
                        replacement.push(CodeNode::Literal("}".to_string()));
                        replacement.extend(call_nodes);
                        replacement.push(CodeNode::Newline);

                        nodes.splice(i..remove_end, replacement);
                        continue;
                    }
                }
            }

            i += 1;
        }
    }

    /// Rewrite `<- ` to `<-` when used as prefix receive operator outside
    /// string literals, rune literals, raw strings, and comments, threading
    /// lexical state through nested layout groups.
    /// In Go, `<-ch` receives from channel. The tokenizer produces `<- ch` because
    /// `<` and `-` are separate puncts.
    fn rewrite_receive_op(nodes: &mut [CodeNode]) {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum LexState {
            Code,
            Quoted { quote: char, escaped: bool },
            RawString,
            LineComment,
            BlockComment,
        }

        #[derive(Debug, Clone, Copy)]
        struct ScanContext {
            state: LexState,
            at_line_start: bool,
            after_receive_prefix: bool,
            prev_was_ident_char: bool,
        }

        fn is_ident_char(ch: char) -> bool {
            ch.is_alphanumeric() || ch == '_'
        }

        fn starts_with_chars(chars: &[char], offset: usize, pat: &[char]) -> bool {
            chars.get(offset..offset + pat.len()) == Some(pat)
        }

        const RECEIVE: &[char] = &['<', '-', ' '];
        const RETURN_KW: &[char] = &['r', 'e', 't', 'u', 'r', 'n'];

        fn rewrite_slice(nodes: &mut [CodeNode], ctx: &mut ScanContext) {
            for node in nodes.iter_mut() {
                let s = match node {
                    CodeNode::Nested(block) => {
                        rewrite_slice(&mut block.nodes, ctx);
                        continue;
                    }
                    CodeNode::Layout(layout) => {
                        rewrite_slice(layout.nodes_mut(), ctx);
                        continue;
                    }
                    CodeNode::Sequence(children) => {
                        rewrite_slice(children, ctx);
                        continue;
                    }
                    CodeNode::Newline => {
                        ctx.state = match ctx.state {
                            LexState::RawString => LexState::RawString,
                            LexState::BlockComment => LexState::BlockComment,
                            LexState::Code | LexState::LineComment | LexState::Quoted { .. } => {
                                LexState::Code
                            }
                        };
                        ctx.at_line_start = true;
                        ctx.after_receive_prefix = false;
                        ctx.prev_was_ident_char = false;
                        continue;
                    }
                    other if crate::lang::rewrite::is_statement_or_block_boundary(other) => {
                        ctx.state = LexState::Code;
                        ctx.at_line_start = true;
                        ctx.after_receive_prefix = false;
                        ctx.prev_was_ident_char = false;
                        continue;
                    }
                    CodeNode::Literal(s) | CodeNode::InlineLiteral(s) => s,
                    CodeNode::Indent | CodeNode::Dedent => continue,
                    CodeNode::SoftBreak => {
                        ctx.prev_was_ident_char = false;
                        continue;
                    }
                    CodeNode::NameRef(_) | CodeNode::TypeRef(_) => {
                        ctx.at_line_start = false;
                        ctx.after_receive_prefix = false;
                        ctx.prev_was_ident_char = true;
                        continue;
                    }
                    _ => {
                        ctx.at_line_start = false;
                        ctx.after_receive_prefix = false;
                        ctx.prev_was_ident_char = false;
                        continue;
                    }
                };

                let chars: Vec<char> = s.chars().collect();
                let mut result = String::with_capacity(s.len());
                let mut changed = false;
                let mut i = 0;
                while i < chars.len() {
                    let ch = chars[i];
                    match ctx.state {
                        LexState::Quoted {
                            quote,
                            escaped: true,
                        } => {
                            result.push(ch);
                            ctx.state = if ch == '\n' {
                                LexState::Code
                            } else {
                                LexState::Quoted {
                                    quote,
                                    escaped: false,
                                }
                            };
                            ctx.at_line_start = ch == '\n';
                            ctx.after_receive_prefix = false;
                            ctx.prev_was_ident_char = false;
                            i += 1;
                        }
                        LexState::Quoted {
                            quote,
                            escaped: false,
                        } => {
                            result.push(ch);
                            if ch == '\\' {
                                ctx.state = LexState::Quoted {
                                    quote,
                                    escaped: true,
                                };
                            } else if ch == quote || ch == '\n' {
                                ctx.state = LexState::Code;
                            }
                            ctx.at_line_start = ch == '\n';
                            ctx.after_receive_prefix = false;
                            ctx.prev_was_ident_char = false;
                            i += 1;
                        }
                        LexState::RawString => {
                            result.push(ch);
                            if ch == '`' {
                                ctx.state = LexState::Code;
                            }
                            ctx.at_line_start = ch == '\n';
                            ctx.after_receive_prefix = false;
                            ctx.prev_was_ident_char = false;
                            i += 1;
                        }
                        LexState::LineComment => {
                            result.push(ch);
                            if ch == '\n' {
                                ctx.state = LexState::Code;
                                ctx.at_line_start = true;
                                ctx.after_receive_prefix = false;
                                ctx.prev_was_ident_char = false;
                            }
                            i += 1;
                        }
                        LexState::BlockComment => {
                            if ch == '*' && chars.get(i + 1) == Some(&'/') {
                                result.push('*');
                                result.push('/');
                                ctx.state = LexState::Code;
                                ctx.at_line_start = false;
                                ctx.prev_was_ident_char = false;
                                i += 2;
                            } else {
                                result.push(ch);
                                if ch == '\n' {
                                    ctx.at_line_start = true;
                                    ctx.after_receive_prefix = false;
                                }
                                i += 1;
                            }
                        }
                        LexState::Code => {
                            if ch == '"' || ch == '\'' {
                                result.push(ch);
                                ctx.state = LexState::Quoted {
                                    quote: ch,
                                    escaped: false,
                                };
                                ctx.at_line_start = false;
                                ctx.after_receive_prefix = false;
                                ctx.prev_was_ident_char = false;
                                i += 1;
                            } else if ch == '`' {
                                result.push(ch);
                                ctx.state = LexState::RawString;
                                ctx.at_line_start = false;
                                ctx.after_receive_prefix = false;
                                ctx.prev_was_ident_char = false;
                                i += 1;
                            } else if ch == '/' && chars.get(i + 1) == Some(&'/') {
                                result.push('/');
                                result.push('/');
                                ctx.state = LexState::LineComment;
                                ctx.at_line_start = false;
                                ctx.prev_was_ident_char = false;
                                i += 2;
                            } else if ch == '/' && chars.get(i + 1) == Some(&'*') {
                                result.push('/');
                                result.push('*');
                                ctx.state = LexState::BlockComment;
                                ctx.at_line_start = false;
                                ctx.prev_was_ident_char = false;
                                i += 2;
                            } else if (ctx.at_line_start || ctx.after_receive_prefix)
                                && starts_with_chars(&chars, i, RECEIVE)
                            {
                                result.push_str("<-");
                                changed = true;
                                ctx.at_line_start = false;
                                ctx.after_receive_prefix = false;
                                ctx.prev_was_ident_char = false;
                                i += RECEIVE.len();
                            } else if ch == ':' && chars.get(i + 1) == Some(&'=') {
                                result.push_str(":=");
                                ctx.at_line_start = false;
                                ctx.after_receive_prefix = true;
                                ctx.prev_was_ident_char = false;
                                i += 2;
                            } else if ch == '=' {
                                result.push('=');
                                ctx.at_line_start = false;
                                ctx.after_receive_prefix = true;
                                ctx.prev_was_ident_char = false;
                                i += 1;
                            } else if !ctx.prev_was_ident_char
                                && starts_with_chars(&chars, i, RETURN_KW)
                                && chars
                                    .get(i + RETURN_KW.len())
                                    .is_none_or(|&next| !is_ident_char(next))
                            {
                                result.push_str("return");
                                ctx.at_line_start = false;
                                ctx.after_receive_prefix = true;
                                ctx.prev_was_ident_char = true;
                                i += RETURN_KW.len();
                            } else {
                                result.push(ch);
                                if ch == '\n' {
                                    ctx.at_line_start = true;
                                    ctx.after_receive_prefix = false;
                                } else if !matches!(ch, ' ' | '\t') {
                                    ctx.at_line_start = false;
                                    ctx.after_receive_prefix = false;
                                }
                                ctx.prev_was_ident_char = is_ident_char(ch);
                                i += 1;
                            }
                        }
                    }
                }
                if changed {
                    *s = result;
                }
            }
        }

        let mut ctx = ScanContext {
            state: LexState::Code,
            at_line_start: true,
            after_receive_prefix: false,
            prev_was_ident_char: false,
        };
        rewrite_slice(nodes, &mut ctx);
    }

    fn apply_source_rewrites(nodes: &mut Vec<CodeNode>) {
        crate::lang::rewrite::walk_nodes_mut(nodes, &Self::rewrite_iife);
        Self::rewrite_receive_op(nodes);
    }
}

#[deny(deprecated)]
impl RendererLang for Go {
    fn lower_type_name(
        &self,
        type_name: &crate::type_name::TypeName,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::type_name_lowering::go(type_name)
    }
    fn file_extension(&self) -> &str {
        &self.extension
    }

    fn reserved_words(&self) -> &[&str] {
        GO_RESERVED
    }

    fn render_string_literal(&self, s: &str) -> String {
        crate::lang::escape_double_quoted_string(s, "\\x00")
    }

    fn line_comment_prefix(&self) -> &str {
        "//"
    }

    fn qualify_import_name(&self, module: &str, resolved_name: &str) -> String {
        let pkg = package_name(module);
        format!("{pkg}.{resolved_name}")
    }

    fn qualify_import_reference(&self, module: &str, name: &str, resolved_name: &str) -> String {
        let package = if resolved_name == name {
            package_name(module)
        } else {
            resolved_name
        };
        format!("{package}.{name}")
    }

    fn module_separator(&self) -> Option<&str> {
        Some(".")
    }

    // --- Config struct accessors ---

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn type_presentation(&self) -> TypePresentationConfig<'_> {
        TypePresentationConfig {
            array: TypePresentation::Prefix { prefix: "[]" },
            readonly_array: Some(TypePresentation::Prefix { prefix: "[]" }),
            optional: TypePresentation::Prefix { prefix: "*" },
            map: TypePresentation::Delimited {
                open: "map[",
                sep: "]",
                close: "",
            },
            pointer: TypePresentation::Prefix { prefix: "*" },
            slice: TypePresentation::Prefix { prefix: "[]" },
            reference_mut: TypePresentation::Prefix { prefix: "*" },
            function: FunctionPresentation {
                keyword: "func",
                params_open: "(",
                params_sep: ", ",
                params_close: ")",
                arrow: " ",
                return_first: false,
                curried: false,
                wrapper_open: "",
                wrapper_close: "",
            },
            wildcard: WildcardPresentation {
                unbounded: "any",
                upper_keyword: "any ",
                lower_keyword: "any ",
            },
            ..Default::default()
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn generic_syntax(&self) -> GenericSyntaxConfig<'_> {
        GenericSyntaxConfig {
            open: "[",
            close: "]",
            constraint_keyword: " ",
            constraint_separator: " ",
            context_bound_keyword: " ",
            ..Default::default()
        }
    }

    fn indent_unit(&self) -> &str {
        &self.indent
    }

    fn render_statement_end(&self) -> Result<&str, crate::error::SigilStitchError> {
        Ok("")
    }

    fn render_block_open(
        &self,
        _intent: crate::code_node::BlockIntent,
        _condition: &str,
    ) -> Result<&str, crate::error::SigilStitchError> {
        Ok(" {")
    }

    fn render_block_close(
        &self,
        _intent: crate::code_node::BlockIntent,
        _condition: &str,
    ) -> Result<&str, crate::error::SigilStitchError> {
        Ok("}")
    }

    fn render_branch_transition(
        &self,
        _intent: crate::code_node::BlockIntent,
        _condition: &str,
    ) -> Result<String, crate::error::SigilStitchError> {
        Ok("} ".to_string())
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn block_syntax(&self) -> BlockSyntaxConfig<'_> {
        BlockSyntaxConfig {
            indent_unit: &self.indent,
            uses_semicolons: false,
            field_terminator: "",
            ..Default::default()
        }
    }

    fn rewrite_nodes(&self, nodes: &mut Vec<CodeNode>) {
        Self::apply_source_rewrites(nodes);
    }

    fn try_rewrite_nodes(
        &self,
        nodes: &mut Vec<CodeNode>,
    ) -> Result<(), crate::error::SigilStitchError> {
        Self::apply_source_rewrites(nodes);
        Ok(())
    }
}

// Go has no native Enum; TypeKind::Enum is intentionally unsupported.
const GO_STRUCT_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] = &[
    TypeDeclarationCapability::ParametricPolymorphism,
    TypeDeclarationCapability::BoundedPolymorphism,
];
const GO_STRUCT_CAPABILITIES: &[TypeCapability] = &[
    TypeCapability::RecordFields,
    TypeCapability::StructuralEmbedding,
];
const GO_CONTRACT_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] = &[];
const GO_CONTRACT_CAPABILITIES: &[TypeCapability] =
    &[TypeCapability::Methods, TypeCapability::StructuralEmbedding];
const GO_TYPES: &[TypeKindCapabilityProfile] = &[
    TypeKindCapabilityProfile::new(
        TypeKind::Struct,
        GO_STRUCT_DECLARATION_CAPABILITIES,
        GO_STRUCT_CAPABILITIES,
    ),
    // Class is represented as a Go struct.
    TypeKindCapabilityProfile::new(
        TypeKind::Class,
        GO_STRUCT_DECLARATION_CAPABILITIES,
        GO_STRUCT_CAPABILITIES,
    ),
    // Trait is represented as a Go interface.
    TypeKindCapabilityProfile::new(
        TypeKind::Interface,
        GO_CONTRACT_DECLARATION_CAPABILITIES,
        GO_CONTRACT_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Trait,
        GO_CONTRACT_DECLARATION_CAPABILITIES,
        GO_CONTRACT_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(TypeKind::TypeAlias, &[], &[]),
    TypeKindCapabilityProfile::new(
        TypeKind::Newtype,
        &[
            TypeDeclarationCapability::ParametricPolymorphism,
            TypeDeclarationCapability::BoundedPolymorphism,
        ],
        &[],
    ),
];

const GO_TOP_LEVEL_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    // BoundedPolymorphism = type constraints
    FunctionCapability::BoundedPolymorphism,
    // ExplicitReturns = result type or tuple
    FunctionCapability::ExplicitReturns,
    FunctionCapability::TypedParameters,
    // ParametricPolymorphism = type parameters
    FunctionCapability::ParametricPolymorphism,
];
const GO_FUNCTIONS: &[FunctionCapabilityProfile] = &[
    FunctionCapabilityProfile::new(
        FunctionContext::TopLevel,
        FunctionForm::Function,
        GO_TOP_LEVEL_FUNCTION_CAPABILITIES,
    )
    .with_required_capabilities(&[FunctionCapability::TypedParameters])
    .with_body_policy(FunctionBodyPolicy::Required),
    FunctionCapabilityProfile::new(
        FunctionContext::ReceiverMethod,
        FunctionForm::Function,
        &[
            FunctionCapability::ExplicitReturns,
            FunctionCapability::TypedParameters,
        ],
    )
    .with_required_capabilities(&[FunctionCapability::TypedParameters])
    .with_body_policy(FunctionBodyPolicy::Required),
    FunctionCapabilityProfile::new(
        FunctionContext::InterfaceMember,
        FunctionForm::Function,
        &[
            FunctionCapability::ExplicitReturns,
            FunctionCapability::TypedParameters,
        ],
    )
    .with_required_capabilities(&[FunctionCapability::TypedParameters])
    .with_body_policy(FunctionBodyPolicy::Forbidden),
];

impl CodeLang for Go {
    fn validate_resolved_imports(
        &self,
        imports: &crate::import::ImportGroup,
    ) -> Result<(), crate::error::SigilStitchError> {
        crate::lang::import_validation::validate_identifier_aliases(
            self,
            imports,
            is_valid_import_alias,
        )?;

        #[derive(Clone, Copy, PartialEq, Eq)]
        enum ImportMode<'a> {
            SideEffect,
            Dot,
            Named(&'a str),
        }

        let mut by_module = std::collections::HashMap::new();
        for entry in imports.entries() {
            let mode = if entry.is_side_effect {
                ImportMode::SideEffect
            } else if entry.is_wildcard {
                ImportMode::Dot
            } else {
                let binding = entry
                    .alias
                    .as_deref()
                    .unwrap_or_else(|| package_name(&entry.module));
                if !is_valid_import_alias(binding) {
                    return Err(ImportError::InvalidResolvedImports {
                        language: self.file_extension().to_string(),
                        reason: format!(
                            "Go package binding {binding:?} is not a valid import identifier"
                        ),
                    }
                    .into());
                }
                ImportMode::Named(binding)
            };

            if by_module
                .insert(entry.module.as_str(), mode)
                .is_some_and(|existing| existing != mode)
            {
                return Err(ImportError::InvalidResolvedImports {
                    language: self.file_extension().to_string(),
                    reason: format!(
                        "Go module {:?} received incompatible package import bindings",
                        entry.module
                    ),
                }
                .into());
            }
        }
        Ok(())
    }
    fn capabilities(&self) -> LanguageCapabilities<'_> {
        LanguageCapabilities::strict()
            .with_types(GO_TYPES)
            .with_functions(GO_FUNCTIONS)
            .with_fields(crate::lang::field_lowering::go::PROFILES)
    }

    fn validate_type(&self, type_: crate::lang::TypeIntent<'_>) -> Result<(), SigilStitchError> {
        crate::lang::type_lowering::go::validate(self, type_)
    }

    fn lower_type(
        &self,
        type_: crate::lang::ValidatedType<'_>,
    ) -> Result<Vec<CodeBlock>, SigilStitchError> {
        crate::lang::type_lowering::go::lower(self, type_)
    }

    fn lower_function(
        &self,
        function: crate::spec::fun_spec::ValidatedFunction<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::go_function_lowering::lower(self, function)
    }

    fn validate_fields(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::field_lowering::go::validate(self, fields)
    }

    fn collect_field_validation_errors(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        crate::lang::field_lowering::go::collect_validation_errors(self, fields, errors);
    }

    fn lower_fields(
        &self,
        fields: crate::lang::ValidatedFields<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::field_lowering::go::lower(self, fields)
    }

    fn validate_function_type_constraints(
        &self,
        function_name: &str,
        type_params: &[crate::spec::where_spec::GenericParamView<'_>],
        constraints: &[crate::spec::where_spec::WhereConstraint],
    ) -> Result<(), SigilStitchError> {
        if let Some(parameter) = type_params.iter().find(|parameter| {
            parameter.is_lifetime()
                || !crate::lang::type_lowering::is_identifier(parameter.name())
                || self.reserved_words().contains(&parameter.name())
        }) {
            return Err(FunctionLoweringError::InvalidFunctionTypeParameter {
                language: self.file_extension().to_string(),
                function_name: function_name.to_string(),
                parameter_name: parameter.name().to_string(),
                reason: "Go type parameters require an ordinary non-keyword identifier".to_string(),
            }
            .into());
        }
        if let Some(parameter) = type_params
            .iter()
            .find(|parameter| !parameter.context_bounds().is_empty())
        {
            return Err(FunctionLoweringError::InvalidFunctionTypeParameter {
                language: self.file_extension().to_string(),
                function_name: function_name.to_string(),
                parameter_name: parameter.name().to_string(),
                reason: "Go function type parameters do not support context bounds".to_string(),
            }
            .into());
        }
        crate::lang::function_lowering::validate_constraints_target_declared_type_params(
            self.file_extension(),
            function_name,
            type_params,
            constraints,
        )
    }

    fn function_visibility_is_valid(
        &self,
        _context: FunctionContext,
        _form: FunctionForm,
        _is_static: bool,
        visibility: Visibility,
    ) -> bool {
        matches!(
            visibility,
            Visibility::Inherited | Visibility::Public | Visibility::Private
        )
    }

    fn validate_function(
        &self,
        function: crate::lang::FunctionIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::go_function_lowering::validate_generic_parameters(self, function)?;
        let exported = function
            .name()
            .chars()
            .next()
            .is_some_and(char::is_uppercase);
        let valid = match function.modifiers().visibility {
            Visibility::Inherited => true,
            Visibility::Public => exported,
            Visibility::Private => !exported,
            Visibility::Protected | Visibility::PublicCrate | Visibility::PublicSuper => false,
        };
        if valid {
            Ok(())
        } else {
            Err(SigilStitchError::FunctionLowering {
                source: FunctionLoweringError::InvalidFunctionVisibility {
                    language: self.file_extension().to_string(),
                    function_name: function.name().to_string(),
                    context: function.function_context(),
                    form: function.form(),
                    visibility: function.modifiers().visibility,
                },
            })
        }
    }

    fn function_parameters_are_typed(
        &self,
        parameters: &[crate::spec::parameter_spec::ParameterSpec],
        _context: FunctionContext,
        _form: FunctionForm,
    ) -> bool {
        parameters
            .last()
            .is_none_or(|parameter| !parameter.param_type().is_empty())
    }

    fn render_imports(&self, imports: &ImportGroup) -> String {
        if imports.entries().is_empty() {
            return String::new();
        }

        // Deduplicate to package-level: Go imports entire packages, not symbols.
        let mut seen = std::collections::BTreeSet::new();
        let mut std_packages: Vec<&ImportEntry> = Vec::new();
        let mut ext_packages: Vec<&ImportEntry> = Vec::new();

        for entry in imports.entries() {
            if seen.contains(&entry.module) {
                continue;
            }
            seen.insert(&entry.module);
            if is_stdlib(&entry.module) {
                std_packages.push(entry);
            } else {
                ext_packages.push(entry);
            }
        }

        // Sort within each group.
        std_packages.sort_by_key(|e| &e.module);
        ext_packages.sort_by_key(|e| &e.module);

        /// Render a single Go import line with prefix handling.
        fn render_go_import(entry: &ImportEntry) -> String {
            let prefix = if entry.is_side_effect {
                "_ "
            } else if entry.is_wildcard {
                ". "
            } else if let Some(alias) = &entry.alias {
                return format!("{alias} \"{}\"", entry.module);
            } else {
                ""
            };
            format!("{prefix}\"{}\"", entry.module)
        }

        let all_packages: Vec<&ImportEntry> = std_packages
            .iter()
            .copied()
            .chain(ext_packages.iter().copied())
            .collect();

        let total = all_packages.len();
        let has_both_groups = !std_packages.is_empty() && !ext_packages.is_empty();

        if total == 1 {
            format!("import {}", render_go_import(all_packages[0]))
        } else {
            let mut lines = Vec::new();
            lines.push("import (".to_string());
            for entry in &std_packages {
                lines.push(format!("\t{}", render_go_import(entry)));
            }
            if has_both_groups {
                lines.push(String::new());
            }
            for entry in &ext_packages {
                lines.push(format!("\t{}", render_go_import(entry)));
            }
            lines.push(")".to_string());
            lines.join("\n")
        }
    }

    fn render_doc_comment(&self, lines: &[&str]) -> String {
        lines
            .iter()
            .map(|line| {
                if line.is_empty() {
                    "//".to_string()
                } else {
                    format!("// {line}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn render_visibility(&self, _vis: Visibility, _ctx: DeclarationContext) -> &str {
        // Go uses name capitalization for visibility, not keywords.
        ""
    }

    fn function_keyword(&self, ctx: DeclarationContext) -> &str {
        match ctx {
            // Top-level functions and receiver methods use `func`.
            DeclarationContext::TopLevel => "func",
            // Interface method signatures omit `func`.
            DeclarationContext::Member | DeclarationContext::InterfaceMember => "",
        }
    }

    fn type_keyword(&self, _kind: TypeKind) -> &str {
        // Go uses `type Name struct/interface`, so the prefix keyword is always `type`.
        // The kind-specific keyword (struct/interface) is handled by `type_kind_suffix`.
        "type"
    }

    fn methods_inside_type_body(&self, kind: TypeKind) -> bool {
        match kind {
            TypeKind::Interface | TypeKind::Trait => true,
            TypeKind::Struct
            | TypeKind::Class
            | TypeKind::Enum
            | TypeKind::TypeAlias
            | TypeKind::Newtype => false,
        }
    }

    fn render_newtype_line(&self, _visibility: &str, name: &str, inner: &str) -> String {
        format!("type {name} {inner}")
    }

    #[expect(
        deprecated,
        reason = "retain released compatibility metadata and hooks"
    )]
    fn emit_newtype_decl(
        &self,
        _visibility: &str,
        name: &str,
        type_params: &[TypeParamSpec],
        inner: &TypeName,
    ) -> Result<CodeBlock, SigilStitchError> {
        let mut args = Vec::new();
        let type_params = render_type_params_for(type_params, self, &mut args);
        args.push(Arg::TypeName(inner.clone()));
        CodeBlock::of(&format!("type {name}{type_params} %T"), args)
    }

    fn type_kind_suffix(&self, kind: TypeKind) -> &str {
        match kind {
            TypeKind::Struct | TypeKind::Class => "struct",
            TypeKind::Interface | TypeKind::Trait => "interface",
            TypeKind::Enum | TypeKind::TypeAlias | TypeKind::Newtype => "",
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn optional_field_style(&self) -> crate::lang::config::OptionalFieldStyle {
        crate::lang::config::OptionalFieldStyle::TypePrefix("*")
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn function_syntax(&self) -> FunctionSyntaxConfig<'_> {
        FunctionSyntaxConfig {
            return_type_separator: " ",
            ..Default::default()
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn type_decl_syntax(&self) -> TypeDeclSyntaxConfig<'_> {
        TypeDeclSyntaxConfig {
            type_annotation_separator: " ",
            ..Default::default()
        }
    }

    #[expect(deprecated, reason = "0.6.8 compatibility implementation")]
    fn enum_and_annotation(&self) -> EnumAndAnnotationConfig<'_> {
        EnumAndAnnotationConfig {
            variant_separator: "",
            ..Default::default()
        }
    }
}

#[cfg(test)]
#[expect(deprecated, reason = "0.6.8 compatibility assertions")]
mod tests {
    use super::*;

    #[test]
    fn test_file_extension() {
        let go = Go::new();
        assert_eq!(go.file_extension(), "go");
    }

    #[test]
    fn test_escape_reserved() {
        let go = Go::new();
        assert_eq!(go.escape_reserved("type"), "type_");
        assert_eq!(go.escape_reserved("name"), "name");
        assert_eq!(go.escape_reserved("func"), "func_");
    }

    #[test]
    fn test_render_imports_single() {
        let go = Go::new();
        let imports = ImportGroup::from(vec![ImportEntry {
            module: "fmt".into(),
            name: "Println".into(),
            alias: None,
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        assert_eq!(go.render_imports(&imports), "import \"fmt\"");
    }

    #[test]
    fn test_render_imports_multiple_grouped() {
        let go = Go::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "fmt".into(),
                name: "Println".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "net/http".into(),
                name: "Server".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "github.com/gin-gonic/gin".into(),
                name: "Context".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        let output = go.render_imports(&imports);
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines[0], "import (");
        assert_eq!(lines[1], "\t\"fmt\"");
        assert_eq!(lines[2], "\t\"net/http\"");
        // blank line between stdlib and external
        assert_eq!(lines[3], "");
        assert_eq!(lines[4], "\t\"github.com/gin-gonic/gin\"");
        assert_eq!(lines[5], ")");
    }

    #[test]
    fn test_render_imports_dedup_same_package() {
        let go = Go::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "net/http".into(),
                name: "Server".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "net/http".into(),
                name: "Handler".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        let output = go.render_imports(&imports);
        // Should emit only one import for the package.
        assert_eq!(output, "import \"net/http\"");
    }

    #[test]
    fn test_qualify_import_name() {
        let go = Go::new();
        assert_eq!(go.qualify_import_name("net/http", "Server"), "http.Server");
        assert_eq!(go.qualify_import_name("fmt", "Println"), "fmt.Println");
        assert_eq!(
            go.qualify_import_name("encoding/json", "Marshal"),
            "json.Marshal"
        );
    }

    #[test]
    fn test_doc_comment() {
        let go = Go::new();
        let doc = go.render_doc_comment(&["Config holds configuration.", "", "It is thread-safe."]);
        assert!(doc.contains("// Config holds configuration."));
        assert!(doc.contains("//\n"));
        assert!(doc.contains("// It is thread-safe."));
    }

    #[test]
    fn test_string_literal() {
        let go = Go::new();
        assert_eq!(go.render_string_literal("hello"), "\"hello\"");
        assert_eq!(go.render_string_literal("it\"s"), "\"it\\\"s\"");
        assert_eq!(
            go.render_string_literal("a\nb\tc\rd\x000"),
            "\"a\\nb\\tc\\rd\\x000\""
        );
    }

    #[test]
    fn test_package_name_extraction() {
        assert_eq!(package_name("net/http"), "http");
        assert_eq!(package_name("fmt"), "fmt");
        assert_eq!(package_name("encoding/json"), "json");
        assert_eq!(package_name("github.com/foo/bar"), "bar");
    }

    #[test]
    fn test_is_stdlib() {
        assert!(is_stdlib("fmt"));
        assert!(is_stdlib("net/http"));
        assert!(is_stdlib("encoding/json"));
        assert!(!is_stdlib("github.com/foo/bar"));
        assert!(!is_stdlib("golang.org/x/text"));
    }

    #[test]
    fn test_generic_delimiters() {
        let go = Go::new();
        assert_eq!(go.generic_syntax().open, "[");
        assert_eq!(go.generic_syntax().close, "]");
    }

    #[test]
    fn test_type_kind_suffix() {
        let go = Go::new();
        assert_eq!(go.type_kind_suffix(TypeKind::Struct), "struct");
        assert_eq!(go.type_kind_suffix(TypeKind::Interface), "interface");
        assert_eq!(go.type_kind_suffix(TypeKind::Enum), "");
    }

    #[test]
    fn test_go_builder_fluent() {
        let go = Go::new().with_indent("    ").with_extension("go2");
        assert_eq!(go.file_extension(), "go2");
        assert_eq!(go.block_syntax().indent_unit, "    ");
    }

    #[test]
    fn test_module_separator() {
        let go = Go::new();
        assert_eq!(go.module_separator(), Some("."));
    }

    #[test]
    fn receive_op_rewrite_preserves_strings_runes_raw_strings_comments_and_sends() {
        let go = Go::new();
        let render = |block: CodeBlock| block.render_standalone(&go, 120).unwrap();

        // Standard code rewrites remain intact.
        assert_eq!(
            render(CodeBlock::of("x := <- ch", ()).unwrap()),
            "x := <-ch"
        );
        assert_eq!(render(CodeBlock::of("x = <- ch", ()).unwrap()), "x = <-ch");
        assert_eq!(
            render(CodeBlock::of("return <- ch", ()).unwrap()),
            "return <-ch"
        );
        assert_eq!(render(CodeBlock::of("<- ch", ()).unwrap()), "<-ch");
        assert_eq!(
            render(CodeBlock::of("a := \"hi\"\n\t<- ch", ()).unwrap()),
            "a := \"hi\"\n\t<-ch"
        );
        assert_eq!(
            render(CodeBlock::of("x := %L", ("<- ch",)).unwrap()),
            "x := <-ch"
        );

        // Channel sends and identifier suffixes ending in `return` are not corrupted.
        assert_eq!(render(CodeBlock::of("ch <- 42", ()).unwrap()), "ch <- 42");
        assert_eq!(
            render(CodeBlock::of("%L <- 42", ("ch",)).unwrap()),
            "ch <- 42"
        );
        assert_eq!(
            render(CodeBlock::of("myreturn <- ch", ()).unwrap()),
            "myreturn <- ch"
        );

        // Double-quoted strings with and without escapes.
        assert_eq!(
            render(CodeBlock::of("fmt.Println(\"x := <- ch\")", ()).unwrap()),
            "fmt.Println(\"x := <- ch\")"
        );
        assert_eq!(
            render(CodeBlock::of("fmt.Println(\"return <- ch\")", ()).unwrap()),
            "fmt.Println(\"return <- ch\")"
        );
        assert_eq!(
            render(CodeBlock::of("fmt.Println(\"say \\\"x = <- ch\\\"\")", ()).unwrap()),
            "fmt.Println(\"say \\\"x = <- ch\\\"\")"
        );
        assert_eq!(
            render(CodeBlock::of("s := \"path\\\\\"; x := <- ch", ()).unwrap()),
            "s := \"path\\\\\"; x := <-ch"
        );

        // Rune literals (including '"' and '\'') do not desynchronize string tracking.
        assert_eq!(
            render(CodeBlock::of("r := '\"'; s := \"x := <- ch\"", ()).unwrap()),
            "r := '\"'; s := \"x := <- ch\""
        );
        assert_eq!(
            render(CodeBlock::of("r := '\\''; x := <- ch", ()).unwrap()),
            "r := '\\''; x := <-ch"
        );

        // Raw backtick strings (no backslash escaping, multiline).
        assert_eq!(
            render(CodeBlock::of("msg := `x := <- ch`", ()).unwrap()),
            "msg := `x := <- ch`"
        );
        assert_eq!(
            render(CodeBlock::of("msg := `a\\`; x := <- ch", ()).unwrap()),
            "msg := `a\\`; x := <-ch"
        );
        let mut raw_multiline = CodeBlock::builder();
        raw_multiline.add("msg := `line1", ());
        raw_multiline.add_line();
        raw_multiline.add("return <- ch`", ());
        assert_eq!(
            render(raw_multiline.build().unwrap()),
            "msg := `line1\nreturn <- ch`"
        );

        // Line comments and block comments (including multiline across CodeNode::Newline).
        assert_eq!(
            render(CodeBlock::of("// x := <- ch\ny := <- ch", ()).unwrap()),
            "// x := <- ch\ny := <-ch"
        );
        assert_eq!(
            render(CodeBlock::of("/* return <- ch */ y := <- ch", ()).unwrap()),
            "/* return <- ch */ y := <-ch"
        );
        let mut block_comment = CodeBlock::builder();
        block_comment.add("/* start", ());
        block_comment.add_line();
        block_comment.add("x := <- ch */ y := <- ch", ());
        assert_eq!(
            render(block_comment.build().unwrap()),
            "/* start\nx := <- ch */ y := <-ch"
        );

        // Cross-node split string literals via %L are protected.
        assert_eq!(
            render(CodeBlock::of("fmt.Println(\"%L\")", ("<- ch",)).unwrap()),
            "fmt.Println(\"<- ch\")"
        );
        assert_eq!(
            render(CodeBlock::of("fmt.Println(\"%L\")", ("x := <- ch",)).unwrap()),
            "fmt.Println(\"x := <- ch\")"
        );

        // Split sends, channel types, and identifier suffixes are not misclassified as receives.
        assert_eq!(
            render(CodeBlock::of("%L<- 42", ("ch",)).unwrap()),
            "ch<- 42"
        );
        assert_eq!(
            render(CodeBlock::of("ch%L", ("<- 42",)).unwrap()),
            "ch<- 42"
        );
        assert_eq!(
            render(CodeBlock::of("%N<- 42", (crate::code_block::NameArg("ch".into()),)).unwrap()),
            "ch<- 42"
        );
        assert_eq!(
            render(CodeBlock::of("%L<- int", ("chan",)).unwrap()),
            "chan<- int"
        );
        assert_eq!(
            render(CodeBlock::of("my%L", ("return <- ch",)).unwrap()),
            "myreturn <- ch"
        );
        assert_eq!(
            render(CodeBlock::of("return %L", ("<- ch",)).unwrap()),
            "return <-ch"
        );

        // Inline `\n` after `\` in a malformed Go quoted string still exits string mode.
        assert_eq!(
            render(CodeBlock::of("\"foo\\\nreturn <- ch", ()).unwrap()),
            "\"foo\\\nreturn <-ch"
        );

        // Nested CodeBlock spliced inside a string stays protected.
        assert_eq!(
            render(
                CodeBlock::of(
                    "fmt.Println(\"%L\")",
                    (CodeBlock::of("x := <- ch", ()).unwrap(),)
                )
                .unwrap()
            ),
            "fmt.Println(\"x := <- ch\")"
        );

        // Space/tab after `:=`, `=`, or `return` works across node boundaries and SoftBreak.
        assert_eq!(
            render(CodeBlock::of("x :=%L", (" <- ch",)).unwrap()),
            "x := <-ch"
        );
        assert_eq!(
            render(CodeBlock::of("x =%L", (" <- ch",)).unwrap()),
            "x = <-ch"
        );
        assert_eq!(
            render(CodeBlock::of("return%L", (" <- ch",)).unwrap()),
            "return <-ch"
        );
        assert_eq!(
            render(CodeBlock::of("x :=\t<- ch", ()).unwrap()),
            "x :=\t<-ch"
        );
        assert_eq!(
            render(CodeBlock::of("foo%Wreturn <- ch", ()).unwrap()),
            "foo return <-ch"
        );

        // Embedded newline inside block comment, unclosed string/comment resets, and return-prefixed ident.
        assert_eq!(
            render(CodeBlock::of("/* start\n<- ch */ x := <- ch", ()).unwrap()),
            "/* start\n<- ch */ x := <-ch"
        );
        assert_eq!(
            render(CodeBlock::of("returnVal <- ch", ()).unwrap()),
            "returnVal <- ch"
        );
        assert_eq!(
            render(CodeBlock::of("s := \"unclosed\nreturn <- ch", ()).unwrap()),
            "s := \"unclosed\nreturn <-ch"
        );
        let mut comment_nl = CodeBlock::builder();
        comment_nl.add("// x := <- ch", ());
        comment_nl.add_line();
        comment_nl.add("y := <- ch", ());
        assert_eq!(
            render(comment_nl.build().unwrap()),
            "// x := <- ch\ny := <-ch"
        );

        // Lexical state threads cleanly through Layout and Sequence nodes.
        use crate::code_node::{LayoutBlock, LayoutBreakMode};
        let mut nodes = vec![
            CodeNode::Literal("fmt.Println(\"".to_string()),
            CodeNode::Sequence(vec![CodeNode::Literal("x := <- ch ".to_string())]),
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "",
                "",
                "",
                "",
                vec![CodeNode::Literal("return <- ch".to_string())],
            )),
            CodeNode::Literal("\"); y := <- ch".to_string()),
        ];
        Go::rewrite_receive_op(&mut nodes);
        let rendered = CodeBlock { nodes }.render_standalone(&go, 120).unwrap();
        assert_eq!(
            rendered,
            "fmt.Println(\"x := <- ch return <- ch\"); y := <-ch"
        );
    }
}
