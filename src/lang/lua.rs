//! Lua language implementation.
//!
//! Lua characteristics:
//! - Dynamically typed (no type annotations)
//! - `function` keyword, `end` for block close
//! - `--` line comments, `---` doc comments
//! - `then`/`do` after control flow conditions
//! - `local` variable declarations
//! - `require("module")` imports
//! - 2-space indent by convention

use crate::code_node::BlockIntent;
use crate::import::ImportGroup;
use crate::lang::capability::{
    FunctionBodyPolicy, FunctionCapabilityProfile, FunctionContext, FunctionForm,
    LanguageCapabilities,
};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{DeclarationContext, Visibility};

fn strip_trailing_line_suffix_placeholders(condition: &str) -> &str {
    let mut current = condition.trim();
    while let Some(prefix) = current.strip_suffix("%L") {
        current = prefix.trim_end();
    }
    current
}

fn lua_block_open_for_intent(intent: BlockIntent, condition: &str) -> Option<&'static str> {
    let t = strip_trailing_line_suffix_placeholders(condition);
    match intent {
        BlockIntent::If | BlockIntent::ElseIf => {
            if t.ends_with(" then") || t == "then" {
                Some("")
            } else {
                Some(" then")
            }
        }
        BlockIntent::For | BlockIntent::While => {
            if t.ends_with(" do") || t == "do" {
                Some("")
            } else {
                Some(" do")
            }
        }
        BlockIntent::Else => Some(""),
        _ => None,
    }
}

fn lua_block_open_from_condition_text(condition: &str) -> Option<&'static str> {
    let trimmed = condition.trim();
    let stripped = strip_trailing_line_suffix_placeholders(trimmed);
    if stripped.ends_with(" then")
        || stripped.ends_with(" do")
        || stripped == "else"
        || stripped == "repeat"
    {
        Some("")
    } else if trimmed.starts_with("if ") || trimmed.starts_with("elseif ") {
        Some(" then")
    } else if trimmed.starts_with("for ") || trimmed.starts_with("while ") {
        Some(" do")
    } else {
        None
    }
}

/// Build a single-table Lua call layout (`create_client({ ... })`) authored
/// inside `sigil_quote!(Lua { ... })`, omitting trailing commas on fallback.
#[doc(hidden)]
pub fn __sigil_hugging_call(
    children: crate::code_block::CodeBlock,
) -> crate::code_block::CodeBlock {
    crate::lang::lua_layout::hugging_call(children)
}

/// Lua language implementation.
#[derive(Debug, Clone)]
pub struct Lua {
    /// Indent with this string (default: `"  "` — 2 spaces by convention).
    pub indent: String,
    /// File extension (default: `"lua"`).
    pub extension: String,
}

impl Default for Lua {
    fn default() -> Self {
        Self {
            indent: "  ".to_string(),
            extension: "lua".to_string(),
        }
    }
}

fn lua_method_call_follows(chars: &[char], start: usize) -> bool {
    let mut index = start;
    while index < chars.len()
        && (chars[index].is_alphanumeric() || chars[index] == '_' || chars[index] == '.')
    {
        index += 1;
    }
    matches!(chars.get(index), Some('(') | Some('{'))
}

impl Lua {
    /// Create a new Lua language instance with default settings.
    pub fn new() -> Self {
        Self::default()
    }

    /// Rewrite `: ` to `:` for method calls (Lua `obj:method()` syntax)
    /// outside string literals and comments, threading lexical state through
    /// nested layout groups.
    fn rewrite_method_colon(nodes: &mut [crate::code_node::CodeNode]) {
        use crate::code_node::CodeNode;

        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum ShortEscape {
            None,
            Backslash,
            AfterCr,
            AfterLf,
            SkipWhitespace,
        }

        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum LexState {
            Code,
            ShortString { quote: char, escape: ShortEscape },
            LongBracket { eq_count: usize },
            LineComment,
        }

        fn long_bracket_open(chars: &[char], start: usize) -> Option<(usize, usize)> {
            if chars.get(start) != Some(&'[') {
                return None;
            }
            let mut j = start + 1;
            while j < chars.len() && chars[j] == '=' {
                j += 1;
            }
            if chars.get(j) == Some(&'[') {
                Some((j - (start + 1), j + 1))
            } else {
                None
            }
        }

        fn long_bracket_close(chars: &[char], start: usize, eq_count: usize) -> Option<usize> {
            if chars.get(start) != Some(&']') {
                return None;
            }
            let end = start + 1 + eq_count;
            if end < chars.len()
                && chars[(start + 1)..end].iter().all(|&ch| ch == '=')
                && chars[end] == ']'
            {
                Some(end + 1)
            } else {
                None
            }
        }

        fn rewrite_slice(nodes: &mut [CodeNode], state: &mut LexState) {
            for node in nodes.iter_mut() {
                match node {
                    CodeNode::Nested(block) => {
                        rewrite_slice(&mut block.nodes, state);
                        continue;
                    }
                    CodeNode::Layout(layout) => {
                        rewrite_slice(layout.nodes_mut(), state);
                        continue;
                    }
                    CodeNode::Sequence(children) => {
                        rewrite_slice(children, state);
                        continue;
                    }
                    CodeNode::Newline => {
                        *state = match *state {
                            LexState::ShortString {
                                quote,
                                escape: ShortEscape::Backslash,
                            } => LexState::ShortString {
                                quote,
                                escape: ShortEscape::AfterLf,
                            },
                            LexState::ShortString {
                                quote,
                                escape: ShortEscape::AfterCr,
                            } => LexState::ShortString {
                                quote,
                                escape: ShortEscape::None,
                            },
                            LexState::ShortString {
                                quote,
                                escape: ShortEscape::SkipWhitespace,
                            } => LexState::ShortString {
                                quote,
                                escape: ShortEscape::SkipWhitespace,
                            },
                            LexState::LongBracket { eq_count } => {
                                LexState::LongBracket { eq_count }
                            }
                            LexState::Code
                            | LexState::LineComment
                            | LexState::ShortString {
                                escape: ShortEscape::None | ShortEscape::AfterLf,
                                ..
                            } => LexState::Code,
                        };
                        continue;
                    }
                    other if crate::lang::rewrite::is_statement_or_block_boundary(other) => {
                        *state = LexState::Code;
                        continue;
                    }
                    CodeNode::Literal(s) | CodeNode::InlineLiteral(s) => {
                        let chars: Vec<char> = s.chars().collect();
                        let mut result = String::with_capacity(s.len());
                        let mut changed = false;
                        let mut i = 0;
                        while i < chars.len() {
                            let ch = chars[i];
                            match *state {
                                LexState::ShortString {
                                    quote,
                                    escape: ShortEscape::Backslash,
                                } => {
                                    result.push(ch);
                                    let next_escape = match ch {
                                        '\r' => ShortEscape::AfterCr,
                                        '\n' => ShortEscape::AfterLf,
                                        'z' => ShortEscape::SkipWhitespace,
                                        _ => ShortEscape::None,
                                    };
                                    *state = LexState::ShortString {
                                        quote,
                                        escape: next_escape,
                                    };
                                    i += 1;
                                }
                                LexState::ShortString {
                                    quote,
                                    escape: ShortEscape::AfterCr,
                                } => {
                                    *state = LexState::ShortString {
                                        quote,
                                        escape: ShortEscape::None,
                                    };
                                    if ch == '\n' {
                                        result.push(ch);
                                        i += 1;
                                    }
                                }
                                LexState::ShortString {
                                    quote,
                                    escape: ShortEscape::AfterLf,
                                } => {
                                    *state = LexState::ShortString {
                                        quote,
                                        escape: ShortEscape::None,
                                    };
                                    if ch == '\r' {
                                        result.push(ch);
                                        i += 1;
                                    }
                                }
                                LexState::ShortString {
                                    quote,
                                    escape: ShortEscape::SkipWhitespace,
                                } => {
                                    if matches!(ch, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r') {
                                        result.push(ch);
                                        i += 1;
                                    } else {
                                        *state = LexState::ShortString {
                                            quote,
                                            escape: ShortEscape::None,
                                        };
                                    }
                                }
                                LexState::ShortString {
                                    quote,
                                    escape: ShortEscape::None,
                                } => {
                                    result.push(ch);
                                    if ch == '\\' {
                                        *state = LexState::ShortString {
                                            quote,
                                            escape: ShortEscape::Backslash,
                                        };
                                    } else if ch == quote || matches!(ch, '\n' | '\r') {
                                        *state = LexState::Code;
                                    }
                                    i += 1;
                                }
                                LexState::LongBracket { eq_count } => {
                                    if let Some(end) = long_bracket_close(&chars, i, eq_count) {
                                        for &literal_ch in &chars[i..end] {
                                            result.push(literal_ch);
                                        }
                                        *state = LexState::Code;
                                        i = end;
                                    } else {
                                        result.push(ch);
                                        i += 1;
                                    }
                                }
                                LexState::LineComment => {
                                    result.push(ch);
                                    if matches!(ch, '\n' | '\r') {
                                        *state = LexState::Code;
                                    }
                                    i += 1;
                                }
                                LexState::Code => {
                                    if ch == '"' || ch == '\'' {
                                        result.push(ch);
                                        *state = LexState::ShortString {
                                            quote: ch,
                                            escape: ShortEscape::None,
                                        };
                                        i += 1;
                                    } else if ch == '-' && chars.get(i + 1) == Some(&'-') {
                                        result.push('-');
                                        result.push('-');
                                        i += 2;
                                        if let Some((eq_count, end)) = long_bracket_open(&chars, i)
                                        {
                                            for &literal_ch in &chars[i..end] {
                                                result.push(literal_ch);
                                            }
                                            *state = LexState::LongBracket { eq_count };
                                            i = end;
                                        } else {
                                            *state = LexState::LineComment;
                                        }
                                    } else if let Some((eq_count, end)) =
                                        long_bracket_open(&chars, i)
                                    {
                                        for &literal_ch in &chars[i..end] {
                                            result.push(literal_ch);
                                        }
                                        *state = LexState::LongBracket { eq_count };
                                        i = end;
                                    } else if ch == ':'
                                        && i > 0
                                        && i + 1 < chars.len()
                                        && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_')
                                        && chars[i + 1] == ' '
                                        && i + 2 < chars.len()
                                        && (chars[i + 2].is_alphanumeric() || chars[i + 2] == '_')
                                        && lua_method_call_follows(&chars, i + 2)
                                    {
                                        // Skip the space after ':'
                                        result.push(':');
                                        changed = true;
                                        i += 2; // skip ':' and ' '
                                    } else {
                                        result.push(ch);
                                        i += 1;
                                    }
                                }
                            }
                        }
                        if changed {
                            *s = result;
                        }
                    }
                    _ => {}
                }
            }
        }

        let mut state = LexState::Code;
        rewrite_slice(nodes, &mut state);
    }
}

/// Lua keywords (Lua 5.x).
/// Contextual keyword `self` intentionally not included — treat as regular ident.
const LUA_RESERVED: &[&str] = &[
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in",
    "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

fn is_valid_import_alias(alias: &str) -> bool {
    let mut characters = alias.chars();
    characters
        .next()
        .is_some_and(|character| character == '_' || character.is_ascii_alphabetic())
        && characters.all(|character| character == '_' || character.is_ascii_alphanumeric())
        && !LUA_RESERVED.contains(&alias)
}

#[deny(deprecated)]
impl RendererLang for Lua {
    fn lower_type_name(
        &self,
        type_name: &crate::type_name::TypeName,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::type_name_lowering::lua(type_name)
    }
    fn file_extension(&self) -> &str {
        &self.extension
    }

    fn line_comment_prefix(&self) -> &str {
        "--"
    }

    fn render_string_literal(&self, s: &str) -> String {
        crate::lang::escape_double_quoted_string(s, "\\000")
    }

    fn reserved_words(&self) -> &[&str] {
        LUA_RESERVED
    }

    // ── Language-owned renderer events ──

    fn indent_unit(&self) -> &str {
        &self.indent
    }

    fn render_statement_end(&self) -> Result<&str, crate::error::SigilStitchError> {
        Ok("")
    }

    fn render_block_open(
        &self,
        intent: BlockIntent,
        condition: &str,
    ) -> Result<&str, crate::error::SigilStitchError> {
        let open = if intent == BlockIntent::Generic {
            lua_block_open_from_condition_text(condition)
        } else {
            lua_block_open_for_intent(intent, condition)
        };
        Ok(open.unwrap_or(""))
    }

    fn render_block_close(
        &self,
        _intent: BlockIntent,
        condition: &str,
    ) -> Result<&str, crate::error::SigilStitchError> {
        if strip_trailing_line_suffix_placeholders(condition) == "repeat" {
            Ok("")
        } else {
            Ok("end")
        }
    }

    fn render_branch_transition(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<String, crate::error::SigilStitchError> {
        Ok(String::new())
    }

    fn try_rewrite_nodes(
        &self,
        nodes: &mut Vec<crate::code_node::CodeNode>,
    ) -> Result<(), crate::error::SigilStitchError> {
        Self::rewrite_method_colon(nodes);
        Ok(())
    }
}

const LUA_FUNCTIONS: &[FunctionCapabilityProfile] =
    &[
        FunctionCapabilityProfile::new(FunctionContext::TopLevel, FunctionForm::Function, &[])
            .with_body_policy(FunctionBodyPolicy::Required),
    ];

#[deny(deprecated)]
impl CodeLang for Lua {
    fn validate_resolved_imports(
        &self,
        imports: &crate::import::ImportGroup,
    ) -> Result<(), crate::error::SigilStitchError> {
        crate::lang::import_validation::validate_identifier_aliases(
            self,
            imports,
            is_valid_import_alias,
        )?;
        if imports.entries().iter().any(|entry| entry.is_wildcard) {
            return Err(crate::error::ImportError::InvalidResolvedImports {
                language: self.file_extension().to_string(),
                reason: "Lua has no wildcard import form".to_string(),
            }
            .into());
        }
        Ok(())
    }
    fn capabilities(&self) -> LanguageCapabilities<'_> {
        // Lua has no named type declaration system; tables and metatables
        // are constructed through CodeBlock instead.
        LanguageCapabilities::strict().with_functions(LUA_FUNCTIONS)
    }

    fn lower_function(
        &self,
        function: crate::spec::fun_spec::ValidatedFunction<'_>,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::lua_function_lowering::lower(self, function)
    }

    fn render_visibility(&self, _vis: Visibility, _ctx: DeclarationContext) -> &str {
        ""
    }

    fn render_imports(&self, imports: &ImportGroup) -> String {
        self.render_imports_with_width(imports, usize::MAX)
    }

    fn render_imports_with_width(&self, imports: &ImportGroup, width: usize) -> String {
        let mut lines = Vec::new();
        for entry in imports.entries() {
            let module = entry.module.replace('.', "/");
            let alias = if entry.name.is_empty() || entry.is_side_effect {
                None
            } else {
                Some(entry.resolved_name())
            };
            let flat = || {
                let quoted = self.render_string_literal(&module);
                match alias {
                    Some(name) => format!("local {name} = require({quoted})"),
                    None => format!("require({quoted})"),
                }
            };
            if width == usize::MAX {
                lines.push(flat());
            } else {
                let rendered = crate::lang::lua_layout::import_statement(alias, &module)
                    .render_standalone(self, width)
                    .unwrap_or_else(|_| flat());
                lines.push(rendered);
            }
        }
        lines.join("\n")
    }

    fn import_only_file_suffix(&self) -> &str {
        ""
    }

    fn trim_trailing_blank_lines(&self) -> bool {
        true
    }

    fn render_doc_comment(&self, lines: &[&str]) -> String {
        let mut out = String::new();
        for line in lines {
            if line.is_empty() {
                out.push_str("---\n");
            } else {
                out.push_str(&format!("--- {}\n", line));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use crate::import::ImportEntry;

    use super::*;

    #[test]
    fn test_line_comment() {
        let lua = Lua::new();
        assert_eq!(lua.line_comment_prefix(), "--");
    }

    #[test]
    fn test_render_string_literal() {
        let lua = Lua::new();
        assert_eq!(
            lua.render_string_literal("hello 'world'"),
            r#""hello 'world'""#
        );
        assert_eq!(lua.render_string_literal("say \"hi\""), r#""say \"hi\"""#);
        assert_eq!(
            lua.render_string_literal("line1\nline2"),
            r#""line1\nline2""#
        );
        assert_eq!(lua.render_string_literal("a\x000\r\t"), r#""a\0000\r\t""#);
    }

    #[test]
    fn test_escape_reserved() {
        let lua = Lua::new();
        assert_eq!(lua.escape_reserved("foo"), "foo");
        assert_eq!(lua.escape_reserved("function"), "function_");
        assert_eq!(lua.escape_reserved("end"), "end_");
    }

    #[test]
    fn test_render_imports() {
        let lua = Lua::new();
        let entries = vec![
            ImportEntry {
                module: "path.to.mod".to_string(),
                name: "Mod".to_string(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "some.lib".to_string(),
                name: String::new(),
                alias: None,
                is_type_only: false,
                is_side_effect: true,
                is_wildcard: false,
            },
        ];
        let group = ImportGroup::from(entries);
        let out = lua.render_imports(&group);
        assert_eq!(
            out,
            "local Mod = require(\"path/to/mod\")\nrequire(\"some/lib\")"
        );
        assert!(!out.ends_with('\n'), "no trailing newline");
        assert!(!out.contains(';'), "Lua imports omit trailing semicolons");

        let wrapped = lua.render_imports_with_width(
            &ImportGroup::from(vec![ImportEntry {
                module: "very.long.config.path".to_string(),
                name: "config".to_string(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            }]),
            40,
        );
        assert_eq!(
            wrapped,
            "local config =\n  require(\"very/long/config/path\")"
        );
        let invalid_indent_lua = Lua {
            indent: "\n".to_string(),
            ..Lua::default()
        };
        assert_eq!(
            invalid_indent_lua.render_imports_with_width(&group, 40),
            "local Mod = require(\"path/to/mod\")\nrequire(\"some/lib\")"
        );
        assert_eq!(lua.import_only_file_suffix(), "");
        assert!(lua.trim_trailing_blank_lines());
    }

    #[test]
    fn test_render_doc_comment() {
        let lua = Lua::new();
        let lines = &["Says hello.", "", "Returns a greeting."];
        let rendered = lua.render_doc_comment(lines);
        assert_eq!(rendered, "--- Says hello.\n---\n--- Returns a greeting.\n");
    }

    #[test]
    fn test_block_rendering() {
        let lua = Lua::new();
        assert_eq!(
            lua.render_block_open(crate::code_node::BlockIntent::Generic, "")
                .unwrap(),
            ""
        );
        assert_eq!(
            lua.render_block_close(crate::code_node::BlockIntent::Generic, "")
                .unwrap(),
            "end"
        );
        assert_eq!(
            lua.render_block_close(crate::code_node::BlockIntent::Generic, "repeat")
                .unwrap(),
            ""
        );
        assert_eq!(
            lua.render_block_close(crate::code_node::BlockIntent::Generic, "repeat%L")
                .unwrap(),
            ""
        );
        assert_eq!(lua.render_statement_end().unwrap(), "");
        assert_eq!(
            lua.render_branch_transition(crate::code_node::BlockIntent::If, "if x")
                .unwrap(),
            ""
        );
    }

    #[test]
    fn test_no_visibility() {
        let lua = Lua::new();
        assert_eq!(
            lua.render_visibility(Visibility::Public, DeclarationContext::TopLevel),
            ""
        );
    }

    #[test]
    fn test_block_intent_openers() {
        let lua = Lua::new();
        assert_eq!(
            lua.render_block_open(BlockIntent::If, "if x > 0").unwrap(),
            " then"
        );
        assert_eq!(
            lua.render_block_open(BlockIntent::If, "if x > 0 then")
                .unwrap(),
            ""
        );
        assert_eq!(
            lua.render_block_open(BlockIntent::ElseIf, "elseif x < 0 then")
                .unwrap(),
            ""
        );
        assert_eq!(
            lua.render_block_open(BlockIntent::Else, "else").unwrap(),
            ""
        );
        assert_eq!(
            lua.render_block_open(BlockIntent::For, "for i = 1, 10")
                .unwrap(),
            " do"
        );
        assert_eq!(
            lua.render_block_open(BlockIntent::While, "while x > 0 do")
                .unwrap(),
            ""
        );
        assert_eq!(
            lua.render_block_open(BlockIntent::Generic, "if_x > 0")
                .unwrap(),
            ""
        );
        assert_eq!(
            lua.render_block_open(BlockIntent::If, "if x > 0 then%L")
                .unwrap(),
            ""
        );
        assert_eq!(
            lua.render_block_open(BlockIntent::If, "if x > 0%L")
                .unwrap(),
            " then"
        );
        assert_eq!(
            lua.render_block_open(BlockIntent::ElseIf, "elseif x < 0 then%L")
                .unwrap(),
            ""
        );
        assert_eq!(
            lua.render_block_open(BlockIntent::Else, "else%L").unwrap(),
            ""
        );
        assert_eq!(
            lua.render_block_open(BlockIntent::For, "for i = 1, 10 do%L")
                .unwrap(),
            ""
        );
        assert_eq!(
            lua.render_block_open(BlockIntent::For, "for i = 1, 10%L")
                .unwrap(),
            " do"
        );
        assert_eq!(
            lua.render_block_open(BlockIntent::While, "while x > 0 do%L")
                .unwrap(),
            ""
        );
        assert_eq!(
            lua.render_block_open(BlockIntent::Generic, "if x > 0 then%L")
                .unwrap(),
            ""
        );
        assert_eq!(
            lua.render_block_open(BlockIntent::Generic, "if %L")
                .unwrap(),
            " then"
        );
        assert_eq!(
            lua.render_block_open(BlockIntent::Generic, "for i = 1, 10")
                .unwrap(),
            " do"
        );
        assert_eq!(
            lua.render_block_open(BlockIntent::Generic, "while x > 0")
                .unwrap(),
            " do"
        );
        assert_eq!(
            lua.render_block_open(BlockIntent::Generic, "repeat%L")
                .unwrap(),
            ""
        );
    }

    #[test]
    fn method_colon_rewrite_requires_a_call_shape() {
        use crate::code_node::CodeNode;

        let mut nodes = vec![
            CodeNode::Literal("object: method()".to_string()),
            CodeNode::Literal("local s = \"label: value\"".to_string()),
            CodeNode::InlineLiteral("table.key: value".to_string()),
        ];
        Lua::rewrite_method_colon(&mut nodes);
        assert!(matches!(&nodes[0], CodeNode::Literal(s) if s == "object:method()"));
        assert!(
            matches!(&nodes[1], CodeNode::Literal(s) if s == "local s = \"label: value\""),
            "string literal content must not be rewritten"
        );
        assert!(
            matches!(&nodes[2], CodeNode::InlineLiteral(s) if s == "table.key: value"),
            "table-like key text must not be rewritten"
        );
    }

    #[test]
    fn method_colon_rewrite_preserves_strings_long_brackets_comments_and_split_nodes() {
        use crate::code_block::CodeBlock;

        let lua = Lua::new();
        let render = |block: CodeBlock| block.render_standalone(&lua, 120).unwrap();

        // Double-quoted and single-quoted strings containing call-shaped `: ` stay untouched.
        assert_eq!(
            render(CodeBlock::of("print(\"a: b()\")", ()).unwrap()),
            "print(\"a: b()\")"
        );
        assert_eq!(
            render(CodeBlock::of("print('a: b()')", ()).unwrap()),
            "print('a: b()')"
        );
        assert_eq!(
            render(CodeBlock::of("print(\"say \\\"a: b()\\\"\") obj: call()", ()).unwrap()),
            "print(\"say \\\"a: b()\\\"\") obj:call()"
        );
        assert_eq!(
            render(CodeBlock::of("local s = \"path\\\\\" .. obj_: call{}", ()).unwrap()),
            "local s = \"path\\\\\" .. obj_:call{}"
        );

        // Long bracket strings (with and without `=` levels).
        assert_eq!(
            render(CodeBlock::of("local s = [[a: b()]]", ()).unwrap()),
            "local s = [[a: b()]]"
        );
        assert_eq!(
            render(CodeBlock::of("local s = [==[a: b()]=] c: d()]==] obj: call()", ()).unwrap()),
            "local s = [==[a: b()]=] c: d()]==] obj:call()"
        );
        // Normal indexing `[1]` is not mistaken for a long bracket string.
        assert_eq!(
            render(CodeBlock::of("local x = t[1]; obj: call()", ()).unwrap()),
            "local x = t[1]; obj:call()"
        );

        // Line comments and long comments.
        assert_eq!(
            render(CodeBlock::of("-- obj: call()\nobj: call()", ()).unwrap()),
            "-- obj: call()\nobj:call()"
        );
        assert_eq!(
            render(CodeBlock::of("--[[ obj: call() ]] obj: call()", ()).unwrap()),
            "--[[ obj: call() ]] obj:call()"
        );
        assert_eq!(
            render(CodeBlock::of("--[=[ ]] obj: call() ]=] obj: call()", ()).unwrap()),
            "--[=[ ]] obj: call() ]=] obj:call()"
        );

        // Cross-node split string via %L and multiline long bracket across CodeNode::Newline.
        assert_eq!(
            render(CodeBlock::of("print(\"%L\")", ("a: b()",)).unwrap()),
            "print(\"a: b()\")"
        );
        let mut block = CodeBlock::builder();
        block.add("local s = [[line1", ());
        block.add_line();
        block.add("a: b()]]", ());
        assert_eq!(
            render(block.build().unwrap()),
            "local s = [[line1\na: b()]]"
        );

        // Escaped newline continuation inside short string across CodeNode::Newline.
        let mut escaped_nl = CodeBlock::builder();
        escaped_nl.add("local s = \"line1\\", ());
        escaped_nl.add_line();
        escaped_nl.add("a: b()\" .. obj: call()", ());
        assert_eq!(
            render(escaped_nl.build().unwrap()),
            "local s = \"line1\\\na: b()\" .. obj:call()"
        );

        // Lua 5.4 `\z` whitespace/newline skipping and CRLF escaped linebreaks.
        assert_eq!(
            render(CodeBlock::of("local s = \"hello \\z\n  a: b()\" .. obj: call()", ()).unwrap()),
            "local s = \"hello \\z\n  a: b()\" .. obj:call()"
        );
        let mut z_block = CodeBlock::builder();
        z_block.add("local s = \"hello \\z", ());
        z_block.add_line();
        z_block.add("  a: b()\" .. obj: call()", ());
        assert_eq!(
            render(z_block.build().unwrap()),
            "local s = \"hello \\z\n  a: b()\" .. obj:call()"
        );
        assert_eq!(
            render(CodeBlock::of("local s = \"line1\\\r\na: b()\" .. obj: call()", ()).unwrap()),
            "local s = \"line1\\\r\na: b()\" .. obj:call()"
        );
        assert_eq!(
            render(CodeBlock::of("local s = \"line1\\\n\ra: b()\" .. obj: call()", ()).unwrap()),
            "local s = \"line1\\\n\ra: b()\" .. obj:call()"
        );

        // Nested CodeBlock spliced inside a string stays protected.
        assert_eq!(
            render(
                CodeBlock::of("print(\"%L\")", (CodeBlock::of("a: b()", ()).unwrap(),)).unwrap()
            ),
            "print(\"a: b()\")"
        );

        // Lua 5.4 `\z` skips C `isspace()` including vertical tab `\x0B`, and CR ends line comments.
        assert_eq!(
            render(
                CodeBlock::of("local s = \"hello \\z\x0B\na: b()\" .. obj: call()", ()).unwrap()
            ),
            "local s = \"hello \\z\x0B\na: b()\" .. obj:call()"
        );
        assert_eq!(
            render(CodeBlock::of("-- obj: call()\robj: call()", ()).unwrap()),
            "-- obj: call()\robj:call()"
        );

        // Escaped CR followed by non-LF or CodeNode::Newline, plus unclosed string/comment resets.
        assert_eq!(
            render(CodeBlock::of("local s = \"line1\\\ra: b()\" .. obj: call()", ()).unwrap()),
            "local s = \"line1\\\ra: b()\" .. obj:call()"
        );
        let mut cr_nl = CodeBlock::builder();
        cr_nl.add("local s = \"line1\\\r", ());
        cr_nl.add_line();
        cr_nl.add("a: b()\" .. obj: call()", ());
        assert_eq!(
            render(cr_nl.build().unwrap()),
            "local s = \"line1\\\r\na: b()\" .. obj:call()"
        );
        let mut comment_nl = CodeBlock::builder();
        comment_nl.add("-- obj: call()", ());
        comment_nl.add_line();
        comment_nl.add("obj: call()", ());
        assert_eq!(
            render(comment_nl.build().unwrap()),
            "-- obj: call()\nobj:call()"
        );
        assert_eq!(
            render(CodeBlock::of("local s = \"unclosed\nobj: call()", ()).unwrap()),
            "local s = \"unclosed\nobj:call()"
        );

        // Lexical state threads cleanly through Layout and Sequence nodes.
        use crate::code_node::{CodeNode, LayoutBlock, LayoutBreakMode};
        let mut nodes = vec![
            CodeNode::Literal("print(\"".to_string()),
            CodeNode::Sequence(vec![CodeNode::Literal("a: b() ".to_string())]),
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "",
                "",
                "",
                "",
                vec![CodeNode::Literal("c: d()".to_string())],
            )),
            CodeNode::Literal("\") obj: call()".to_string()),
        ];
        Lua::rewrite_method_colon(&mut nodes);
        let rendered = CodeBlock { nodes }.render_standalone(&lua, 120).unwrap();
        assert_eq!(rendered, "print(\"a: b() c: d()\") obj:call()");
    }
}
