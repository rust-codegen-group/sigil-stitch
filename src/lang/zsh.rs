//! Zsh shell language implementation.

#![deny(deprecated)]

use crate::code_node::BlockIntent;
use crate::import::ImportGroup;
use crate::lang::capability::LanguageCapabilities;
use crate::lang::{CodeLang, RendererLang, shell_layout};
use crate::spec::modifiers::{DeclarationContext, Visibility};

/// Zsh shell language implementation.
///
/// Zsh-specific behaviors:
/// - 4-space indentation (configurable)
/// - No semicolons (newline-separated statements)
/// - `source "path"` imports
/// - `#` comments
/// - Double-quoted string literals with `$`, `` ` ``, `\`, `"`, `!`, `%` escaping
///   (`%` is escaped because Zsh uses it for prompt expansion)
/// - `function` keyword for function declarations
/// - `{ }` brace blocks for functions
///
/// # Differences from Bash
///
/// - File extension: default `.zsh` instead of `.bash`
/// - Additional reserved words for Zsh builtins (`autoload`, `compdef`, `zstyle`, etc.)
/// - String literal escaping includes `%` -> `%%` (Zsh prompt expansion character)
///
/// # Control Flow
///
/// Same as Bash: [`RendererLang::render_block_open`] and
/// [`RendererLang::render_block_close`] map [`BlockIntent`] locally to
/// `then`/`fi`, `do`/`done`, and `in`/`esac` for both `begin_control_flow` and
/// `sigil_quote!(Zsh { ... })`. See [`super::bash::Bash`] for detailed examples.
#[derive(Debug, Clone)]
pub struct Zsh {
    /// Indent with this string (default: "    " -- 4 spaces).
    pub indent: String,
    /// File extension (default: "zsh").
    pub extension: String,
}

impl Default for Zsh {
    fn default() -> Self {
        Self {
            indent: "    ".to_string(),
            extension: "zsh".to_string(),
        }
    }
}

impl Zsh {
    /// Create a new Zsh language instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the indent string (e.g., `"    "` for 4-space default, `"  "` for 2 spaces, `"\t"` for tabs).
    pub fn with_indent(mut self, s: &str) -> Self {
        self.indent = s.to_string();
        self
    }

    /// Set the file extension (default: `"zsh"`).
    pub fn with_extension(mut self, s: &str) -> Self {
        self.extension = s.to_string();
        self
    }
}

const ZSH_RESERVED: &[&str] = &[
    "autoload", "bindkey", "break", "case", "chpwd", "compdef", "continue", "coproc", "declare",
    "do", "done", "elif", "else", "emulate", "esac", "eval", "exec", "exit", "export", "fi", "for",
    "function", "if", "in", "local", "precmd", "preexec", "readonly", "return", "select", "setopt",
    "shift", "source", "then", "time", "trap", "typeset", "unset", "unsetopt", "until", "while",
    "zle", "zmodload", "zshexit", "zstyle",
];

#[deny(deprecated)]
impl RendererLang for Zsh {
    fn lower_type_name(
        &self,
        type_name: &crate::type_name::TypeName,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::type_name_lowering::zsh(type_name)
    }

    fn file_extension(&self) -> &str {
        &self.extension
    }

    fn reserved_words(&self) -> &[&str] {
        ZSH_RESERVED
    }

    fn render_string_literal(&self, s: &str) -> String {
        // Double-quoted string with Zsh-specific escaping.
        // Must escape: \, ", $, `, !, %
        // The % is escaped because Zsh uses it for prompt expansion.
        let escaped = s
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('$', "\\$")
            .replace('`', "\\`")
            .replace('!', "\\!")
            .replace('%', "%%");
        format!("\"{escaped}\"")
    }

    fn render_verbatim_string(&self, s: &str) -> String {
        // Shell interpolates by default — no wrapping quotes needed.
        // Users control quoting in the $V content itself.
        s.to_string()
    }

    fn line_comment_prefix(&self) -> &str {
        "#"
    }

    // --- Language-owned renderer events ---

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
        Ok(shell_layout::block_open(intent, condition))
    }

    fn render_block_close(
        &self,
        intent: BlockIntent,
        condition: &str,
    ) -> Result<&str, crate::error::SigilStitchError> {
        Ok(shell_layout::block_close(intent, condition))
    }

    fn render_branch_transition(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<String, crate::error::SigilStitchError> {
        Ok(String::new())
    }
}

#[deny(deprecated)]
impl CodeLang for Zsh {
    fn validate_resolved_imports(
        &self,
        imports: &crate::import::ImportGroup,
    ) -> Result<(), crate::error::SigilStitchError> {
        crate::lang::import_validation::reject_aliases(self, imports)
    }

    fn capabilities(&self) -> LanguageCapabilities<'_> {
        // Zsh has no type declaration system; use CodeBlock for shell
        // functions and control flow instead.
        LanguageCapabilities::strict().with_functions(shell_layout::SHELL_FUNCTIONS)
    }

    fn lower_function(
        &self,
        function: crate::spec::fun_spec::ValidatedFunction<'_>,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::zsh_function_lowering::lower(self, function)
    }

    fn render_imports(&self, imports: &ImportGroup) -> String {
        shell_layout::render_imports(imports)
    }

    fn import_only_file_suffix(&self) -> &str {
        ""
    }

    fn trim_trailing_blank_lines(&self) -> bool {
        true
    }

    fn render_doc_comment(&self, lines: &[&str]) -> String {
        shell_layout::render_doc_comment(lines)
    }

    fn render_visibility(&self, _vis: Visibility, _ctx: DeclarationContext) -> &str {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_file_extension() {
        let zsh = Zsh::new();
        assert_eq!(zsh.file_extension(), "zsh");
    }

    #[test]
    fn test_reserved_words() {
        let zsh = Zsh::new();
        let reserved = zsh.reserved_words();
        // Bash-shared words
        assert!(reserved.contains(&"if"));
        assert!(reserved.contains(&"fi"));
        assert!(reserved.contains(&"function"));
        // Zsh-specific words
        assert!(reserved.contains(&"autoload"));
        assert!(reserved.contains(&"compdef"));
        assert!(reserved.contains(&"zstyle"));
        assert!(reserved.contains(&"setopt"));
        assert!(reserved.contains(&"emulate"));
        assert!(!reserved.contains(&"echo"));
    }

    #[test]
    fn test_escape_reserved() {
        let zsh = Zsh::new();
        assert_eq!(zsh.escape_reserved("autoload"), "autoload_");
        assert_eq!(zsh.escape_reserved("name"), "name");
        assert_eq!(zsh.escape_reserved("setopt"), "setopt_");
    }

    #[test]
    fn test_string_literal_basic() {
        let zsh = Zsh::new();
        assert_eq!(zsh.render_string_literal("hello"), "\"hello\"");
    }

    #[test]
    fn test_string_literal_escaping() {
        let zsh = Zsh::new();
        assert_eq!(zsh.render_string_literal("$HOME"), "\"\\$HOME\"");
        assert_eq!(
            zsh.render_string_literal("say \"hi\""),
            "\"say \\\"hi\\\"\""
        );
        assert_eq!(zsh.render_string_literal("`cmd`"), "\"\\`cmd\\`\"");
        assert_eq!(zsh.render_string_literal("a\\b"), "\"a\\\\b\"");
        assert_eq!(zsh.render_string_literal("wow!"), "\"wow\\!\"");
    }

    #[test]
    fn test_string_literal_percent_escaping() {
        let zsh = Zsh::new();
        // Zsh-specific: % is escaped to %% for prompt expansion safety
        assert_eq!(zsh.render_string_literal("100%"), "\"100%%\"");
        assert_eq!(zsh.render_string_literal("%F{red}"), "\"%%F{red}\"");
    }

    #[test]
    fn test_render_imports_empty() {
        let zsh = Zsh::new();
        let imports = ImportGroup::from(vec![]);
        assert_eq!(zsh.render_imports(&imports), "");
    }

    #[test]
    fn test_render_imports_dedup() {
        let zsh = Zsh::new();
        let imports = ImportGroup::from(vec![
            crate::import::ImportEntry {
                module: "./lib/utils.zsh".into(),
                name: "log_info".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            crate::import::ImportEntry {
                module: "./lib/utils.zsh".into(),
                name: "log_error".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        assert_eq!(zsh.render_imports(&imports), "source \"./lib/utils.zsh\"");
        assert_eq!(zsh.import_only_file_suffix(), "");
        assert!(zsh.trim_trailing_blank_lines());
    }

    #[test]
    fn test_doc_comment() {
        let zsh = Zsh::new();
        let doc = zsh.render_doc_comment(&["A function.", "", "Details."]);
        let lines: Vec<&str> = doc.lines().collect();
        assert_eq!(lines[0], "# A function.");
        assert_eq!(lines[1], "#");
        assert_eq!(lines[2], "# Details.");
    }

    #[test]
    fn test_no_semicolons() {
        let zsh = Zsh::new();
        assert_eq!(zsh.render_statement_end().unwrap(), "");
    }

    #[test]
    fn test_zsh_builder_fluent() {
        let zsh = Zsh::new().with_indent("\t").with_extension("sh");
        assert_eq!(zsh.file_extension(), "sh");
        assert_eq!(zsh.indent_unit(), "\t");
    }

    #[test]
    fn test_block_intent_delimiters() {
        let zsh = Zsh::new();
        assert_eq!(
            zsh.render_block_open(BlockIntent::If, "if [[ -f $1 ]]")
                .unwrap(),
            "; then"
        );
        assert_eq!(
            zsh.render_block_open(BlockIntent::If, "if [[ -f $1 ]];")
                .unwrap(),
            " then"
        );
        assert_eq!(
            zsh.render_block_close(BlockIntent::If, "if [[ -f $1 ]]")
                .unwrap(),
            "fi"
        );
        assert_eq!(
            zsh.render_block_open(BlockIntent::For, "for f in *.txt")
                .unwrap(),
            "; do"
        );
        assert_eq!(
            zsh.render_block_close(BlockIntent::For, "for f in *.txt")
                .unwrap(),
            "done"
        );
        assert_eq!(
            zsh.render_block_open(BlockIntent::Until, "until ready")
                .unwrap(),
            "; do"
        );
        assert_eq!(
            zsh.render_block_open(BlockIntent::Generic, "select opt in a b")
                .unwrap(),
            "; do"
        );
        assert_eq!(
            zsh.render_block_close(BlockIntent::Generic, "select opt in a b")
                .unwrap(),
            "done"
        );
        assert_eq!(
            zsh.render_block_close(BlockIntent::Case, "case $x in")
                .unwrap(),
            "esac"
        );
    }

    #[test]
    fn block_intent_negative_near_matches_keep_the_if_closer() {
        let zsh = Zsh::new();
        for condition in ["if [[ $x = in ]]", "if [[ $x = do ]]"] {
            assert_eq!(
                zsh.render_block_close(BlockIntent::If, condition).unwrap(),
                "fi",
                "condition {condition:?} must keep If intent"
            );
        }
    }
}
