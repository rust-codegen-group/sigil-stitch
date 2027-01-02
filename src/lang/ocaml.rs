//! OCaml language implementation.

use crate::code_block::CodeBlock;
use crate::code_node::BlockIntent;
use crate::error::{ImportError, SigilStitchError};
use crate::import::ImportGroup;
use crate::lang::capability::{
    ClosedSumCapabilityProfile, ClosedSumCaseForm, FunctionBodyPolicy, FunctionCapability,
    FunctionCapabilityProfile, FunctionContext, FunctionForm, LanguageCapabilities, TypeCapability,
    TypeDeclarationCapability, TypeKindCapabilityProfile, VariantCapability,
    VariantCapabilityProfile,
};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};

fn ocaml_block_open_for_intent(intent: BlockIntent) -> Option<&'static str> {
    match intent {
        BlockIntent::ModuleType => Some(" = sig"),
        BlockIntent::Module => Some(" = struct"),
        BlockIntent::Match | BlockIntent::Try => Some(""),
        BlockIntent::If | BlockIntent::ElseIf => Some(" then"),
        BlockIntent::Else => Some(""),
        BlockIntent::For | BlockIntent::While => Some(" do"),
        _ => None,
    }
}

fn ocaml_block_close_for_intent(intent: BlockIntent) -> Option<&'static str> {
    match intent {
        BlockIntent::ModuleType | BlockIntent::Module => Some("end"),
        BlockIntent::For | BlockIntent::While => Some("done"),
        _ => None,
    }
}

fn rhs_after_top_level_equals(trimmed: &str) -> Option<&str> {
    let bytes = trimmed.as_bytes();
    let mut depth = 0usize;
    for (index, &byte) in bytes.iter().enumerate() {
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b'=' if depth == 0 => {
                let prev = index.checked_sub(1).map(|i| bytes[i]);
                let next = bytes.get(index + 1).copied();
                let compound_prev = matches!(prev, Some(b'=' | b'!' | b'<' | b'>' | b':'));
                let compound_next = matches!(next, Some(b'=' | b'>'));
                if !compound_prev && !compound_next {
                    return Some(&trimmed[index + 1..]);
                }
            }
            _ => {}
        }
    }
    None
}

fn ocaml_block_open_from_condition_text(condition: &str) -> Option<&'static str> {
    let trimmed = condition.trim();
    if trimmed.starts_with("module type ") {
        Some(" = sig")
    } else if trimmed.starts_with("module ") {
        Some(" = struct")
    } else if trimmed.starts_with("match ")
        || trimmed.starts_with("try ")
        || trimmed.ends_with(" with")
    {
        Some("")
    } else if trimmed.starts_with("if ") || trimmed.starts_with("else if ") {
        Some(" then")
    } else if trimmed == "else" {
        Some("")
    } else if trimmed.starts_with("for ") || trimmed.starts_with("while ") {
        Some(" do")
    } else if let Some(rhs) = rhs_after_top_level_equals(trimmed) {
        let rhs_trimmed = rhs.trim_start();
        if rhs_trimmed.starts_with("if ") {
            Some(" then")
        } else if rhs_trimmed.starts_with("match ") || rhs_trimmed.starts_with("try ") {
            Some("")
        } else {
            None
        }
    } else {
        None
    }
}

fn ocaml_block_close_from_condition_text(condition: &str) -> Option<&'static str> {
    let trimmed = condition.trim();
    if trimmed.starts_with("module type ") || trimmed.starts_with("module ") {
        Some("end")
    } else if trimmed.starts_with("for ") || trimmed.starts_with("while ") {
        Some("done")
    } else {
        None
    }
}

/// OCaml language implementation.
///
/// Record labels use the OCaml lexer's Latin alphabet. Canonically equivalent
/// spellings collide, but valid labels keep their original spelling. The
/// `effect` keyword introduced in OCaml 5.3 is emitted as `effect_`.
///
/// OCaml-specific behaviors:
/// - Postfix generic application: `int list`, `(int, string) result`
/// - `let` function keyword
/// - `open Module` for imports
/// - No semicolons (expression-based)
/// - `type` keyword for all type declarations
/// - Record fields terminated with `;`
/// - `(** ... *)` OCamldoc comments
/// - Block comments `(* ... *)` only (no line comments)
/// - Curried function types: `int -> string -> bool`
/// - Tuple types with `*`: `int * string`
/// - Visibility is controlled via `.mli` files, not keywords
///
/// # Import conventions
///
/// Use [`crate::type_name::TypeName::importable`] with the module name:
/// ```text
/// TypeName::importable("List", "t")        // open List
/// TypeName::importable("Hashtbl", "t")     // open Hashtbl
/// ```
///
/// # Postfix generics
///
/// OCaml uses postfix generic application:
/// - Single param: `int option`, `string list`
/// - Multi param: `(int, string) result`
///
/// Pass the constructor as the base of [`crate::type_name::TypeName::application`];
/// the OCaml adapter places it after the arguments.
///
/// # Known limitations
///
/// - OCaml has no line comments; `line_comment_prefix` returns `"(*"` as the
///   closest approximation. Multi-line block comments `(* ... *)` should be
///   built with raw `CodeBlock` when needed.
/// - Module signatures (`.mli` files) are not directly modeled; use separate
///   `FileSpec` instances.
#[derive(Debug, Clone)]
pub struct OCaml {
    /// Indent with this string (default: "  " — 2 spaces).
    pub indent: String,
    /// File extension (default: "ml").
    pub extension: String,
}

impl Default for OCaml {
    fn default() -> Self {
        Self {
            indent: "  ".to_string(),
            extension: "ml".to_string(),
        }
    }
}

impl OCaml {
    /// Create a new OCaml language instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the indent string (e.g., `"  "` for 2-space default, `"\t"` for tabs).
    pub fn with_indent(mut self, s: &str) -> Self {
        self.indent = s.to_string();
        self
    }

    /// Set the file extension (default: `"ml"`). Set to `"mli"` for interface files.
    pub fn with_extension(mut self, s: &str) -> Self {
        self.extension = s.to_string();
        self
    }

    /// Build a `module Name = struct ... end` block.
    ///
    /// OCaml modules are structurally different from `TypeSpec` (they contain
    /// multiple types and values), so they are built as raw `CodeBlock`s.
    pub fn module_block(
        name: &str,
        body: crate::code_block::CodeBlock,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        let mut cb = crate::code_block::CodeBlock::builder();
        cb.begin_control_flow(&format!("module {name}"), ());
        cb.add_code(body);
        cb.end_control_flow();
        cb.build()
    }

    /// Build a `module type Name = sig ... end` block.
    pub fn module_sig_block(
        name: &str,
        body: crate::code_block::CodeBlock,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        let mut cb = crate::code_block::CodeBlock::builder();
        cb.begin_control_flow(&format!("module type {name}"), ());
        cb.add_code(body);
        cb.end_control_flow();
        cb.build()
    }
}

/// Collection delimiter role for macro-lowered OCaml collections.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OcamlCollectionKind {
    /// Semicolon-separated list (`[ 1; 2 ]` / `[]`).
    List,
    /// Semicolon-separated array (`[| 1; 2 |]` / `[||]`).
    Array,
    /// Semicolon-separated record literal or update (`{ a = 1; b = 2 }`).
    Record,
}

/// Attached right-hand-side layout role for macro-lowered OCaml bindings,
/// `val` signatures, and constructor record applications.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OcamlAttachedRhsKind {
    /// Top-level or statement `let ... = rhs` / `type ... = rhs` binding.
    Equals,
    /// Local `let ... = rhs in` binding whose `in` moves onto its own line when broken.
    EqualsWithIn,
    /// Interface signature `val name : type` whose type wraps at `+1x` after `:`.
    Colon,
    /// Constructor applied to a record literal/update (`Some { ... }` -> `Some\n  { ... }`).
    ConstructorArg,
}

/// Lower a macro-quoted OCaml list, array, or record literal/update into a
/// structured semicolon-delimited layout block.
#[doc(hidden)]
pub fn __sigil_collection(body: CodeBlock, kind: OcamlCollectionKind) -> CodeBlock {
    crate::lang::ocaml_layout::collection(body, kind)
}

/// Lower a macro-quoted OCaml tuple expression (`(a, b)` flat vs `( a,\n  b )`
/// broken) with zero trailing commas.
#[doc(hidden)]
pub fn __sigil_tuple(body: CodeBlock) -> CodeBlock {
    crate::lang::ocaml_layout::tuple_expr(body)
}

/// Lower a macro-quoted OCaml consistent space-breaking chain (such as a `|>`
/// pipe chain or `a -> b -> c` arrow type) into one consistent layout group.
#[doc(hidden)]
pub fn __sigil_consistent_group(body: CodeBlock) -> CodeBlock {
    crate::lang::ocaml_layout::consistent_space_group(body)
}

/// Lower a macro-quoted OCaml attached right-hand side (`= rhs`, `= rhs in`,
/// `: type`, or `Constructor { ... }`) into an ordered layout choice.
#[doc(hidden)]
pub fn __sigil_attached_rhs(rhs: CodeBlock, kind: OcamlAttachedRhsKind) -> CodeBlock {
    crate::lang::ocaml_layout::attached_rhs(rhs, kind)
}

pub(crate) fn is_reserved_word(name: &str) -> bool {
    OCAML_RESERVED.contains(&name)
}

#[rustfmt::skip]
const OCAML_RESERVED: &[&str] = &[
    "and", "as", "assert", "asr", "begin", "class", "constraint", "do",
    "done", "downto", "effect", "else", "end", "exception", "external", "false",
    "for", "fun", "function", "functor", "if", "in", "include",
    "inherit", "initializer", "land", "lazy", "let", "lor", "lsl",
    "lsr", "lxor", "match", "method", "mod", "module", "mutable",
    "new", "nonrec", "object", "of", "open", "or", "private", "rec",
    "sig", "struct", "then", "to", "true", "try", "type", "val",
    "virtual", "when", "while", "with",
];

#[deny(deprecated)]
impl RendererLang for OCaml {
    fn lower_type_name(
        &self,
        type_name: &crate::type_name::TypeName,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::type_name_lowering::ocaml(type_name)
    }
    fn file_extension(&self) -> &str {
        &self.extension
    }

    fn reserved_words(&self) -> &[&str] {
        OCAML_RESERVED
    }

    fn render_string_literal(&self, s: &str) -> String {
        crate::lang::escape_double_quoted_string(s, "\\000")
    }

    fn line_comment_prefix(&self) -> &str {
        "(*"
    }

    fn line_comment_suffix(&self) -> &str {
        " *)"
    }

    fn render_attribute(&self, text: &str) -> String {
        format!("[@@@{text}]")
    }

    fn indent_unit(&self) -> &str {
        &self.indent
    }

    fn render_statement_end(&self) -> Result<&str, SigilStitchError> {
        Ok("")
    }

    fn render_block_open(
        &self,
        intent: BlockIntent,
        condition: &str,
    ) -> Result<&str, SigilStitchError> {
        let open = if intent == BlockIntent::Generic {
            ocaml_block_open_from_condition_text(condition)
        } else {
            ocaml_block_open_for_intent(intent)
        };
        Ok(open.unwrap_or(" ="))
    }

    fn render_block_close(
        &self,
        intent: BlockIntent,
        condition: &str,
    ) -> Result<&str, SigilStitchError> {
        let close = if intent == BlockIntent::Generic {
            ocaml_block_close_from_condition_text(condition)
        } else {
            ocaml_block_close_for_intent(intent)
        };
        Ok(close.unwrap_or(""))
    }

    fn render_branch_transition(
        &self,
        intent: BlockIntent,
        condition: &str,
    ) -> Result<String, SigilStitchError> {
        let close = self.render_block_close(intent, condition)?;
        if close.is_empty() {
            Ok(String::new())
        } else {
            Ok(format!("{close} "))
        }
    }

    fn try_rewrite_nodes(
        &self,
        nodes: &mut Vec<crate::code_node::CodeNode>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::ocaml_layout::strip_empty_block_close_newlines(self, nodes)
    }
}

const OCAML_RECORD_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] =
    &[TypeDeclarationCapability::ParametricPolymorphism];
const OCAML_RECORD_CAPABILITIES: &[TypeCapability] = &[TypeCapability::RecordFields];
const OCAML_VARIANT_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] =
    &[TypeDeclarationCapability::ParametricPolymorphism];
const OCAML_VARIANT_CAPABILITIES: &[TypeCapability] = &[TypeCapability::Variants];
const OCAML_TYPES: &[TypeKindCapabilityProfile] = &[
    TypeKindCapabilityProfile::new(
        TypeKind::Struct,
        OCAML_RECORD_DECLARATION_CAPABILITIES,
        OCAML_RECORD_CAPABILITIES,
    ),
    // Class is represented as an OCaml record type.
    TypeKindCapabilityProfile::new(
        TypeKind::Class,
        OCAML_RECORD_DECLARATION_CAPABILITIES,
        OCAML_RECORD_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Enum,
        OCAML_VARIANT_DECLARATION_CAPABILITIES,
        OCAML_VARIANT_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::TypeAlias,
        &[TypeDeclarationCapability::ParametricPolymorphism],
        &[],
    ),
];

const OCAML_VARIANTS: &[VariantCapabilityProfile] = &[VariantCapabilityProfile::new(
    TypeKind::Enum,
    &[
        VariantCapability::PositionalPayload,
        VariantCapability::RecordPayload,
    ],
)];
const OCAML_CLOSED_SUM_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] =
    &[TypeDeclarationCapability::ParametricPolymorphism];
const OCAML_CLOSED_SUM_FORMS: &[ClosedSumCaseForm] = &[
    ClosedSumCaseForm::Unit,
    ClosedSumCaseForm::PositionalPayload,
    ClosedSumCaseForm::RecordPayload,
];
const OCAML_CLOSED_SUM: ClosedSumCapabilityProfile<'static> = ClosedSumCapabilityProfile::new(
    OCAML_CLOSED_SUM_DECLARATION_CAPABILITIES,
    OCAML_CLOSED_SUM_FORMS,
    true,
)
.with_record_fields(
    crate::lang::capability::FieldCapabilityProfile::new(
        crate::lang::capability::FieldContext::ClosedSumRecordPayload,
        crate::lang::field_lowering::ocaml::CAPABILITIES,
    )
    .with_required_capabilities(crate::lang::field_lowering::ocaml::REQUIRED),
);

const OCAML_FUNCTIONS: &[FunctionCapabilityProfile] = &[FunctionCapabilityProfile::new(
    FunctionContext::TopLevel,
    FunctionForm::Function,
    &[
        FunctionCapability::ExplicitReturns,
        FunctionCapability::TypedParameters,
    ],
)
.with_body_policy(FunctionBodyPolicy::Required)];

#[deny(deprecated)]
impl CodeLang for OCaml {
    fn validate_function(
        &self,
        function: crate::lang::FunctionIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::ocaml_function_lowering::validate_returns(self, function)
    }

    fn validate_resolved_imports(
        &self,
        imports: &crate::import::ImportGroup,
    ) -> Result<(), crate::error::SigilStitchError> {
        crate::lang::import_validation::reject_aliases(self, imports)?;
        if imports.entries().iter().any(|entry| entry.is_side_effect) {
            return Err(ImportError::InvalidResolvedImports {
                language: self.file_extension().to_string(),
                reason: "OCaml has no side-effect import form".to_string(),
            }
            .into());
        }
        Ok(())
    }
    fn capabilities(&self) -> LanguageCapabilities<'_> {
        LanguageCapabilities::strict()
            .with_types(OCAML_TYPES)
            .with_functions(OCAML_FUNCTIONS)
            .with_variants(OCAML_VARIANTS)
            .with_closed_sum(OCAML_CLOSED_SUM)
            .with_fields(crate::lang::field_lowering::ocaml::PROFILES)
    }

    fn validate_type(&self, type_: crate::lang::TypeIntent<'_>) -> Result<(), SigilStitchError> {
        crate::lang::type_lowering::ocaml::validate(self, type_)
    }

    fn validate_closed_sum(
        &self,
        closed_sum: crate::lang::ClosedSumIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::closed_sum_lowering::ocaml::validate(self, closed_sum)
    }

    fn lower_type(
        &self,
        type_: crate::lang::ValidatedType<'_>,
    ) -> Result<Vec<CodeBlock>, SigilStitchError> {
        crate::lang::type_lowering::ocaml::lower(self, type_)
    }

    fn lower_closed_sum(
        &self,
        closed_sum: crate::lang::ValidatedClosedSum<'_>,
    ) -> Result<Vec<CodeBlock>, SigilStitchError> {
        crate::lang::closed_sum_lowering::ocaml::lower(self, closed_sum)
    }

    fn lower_function(
        &self,
        function: crate::spec::fun_spec::ValidatedFunction<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::ocaml_function_lowering::lower(self, function)
    }

    fn validate_fields(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::field_lowering::ocaml::validate(self, fields)
    }

    fn collect_field_validation_errors(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        crate::lang::field_lowering::ocaml::collect_validation_errors(self, fields, errors);
    }

    fn lower_fields(
        &self,
        fields: crate::lang::ValidatedFields<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::field_lowering::ocaml::lower(self, fields)
    }

    fn lower_variants(
        &self,
        variants: crate::lang::ValidatedVariants<'_>,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::variant_lowering::ocaml::lower(self, variants)
    }

    fn render_imports(&self, imports: &ImportGroup) -> String {
        if imports.entries().is_empty() {
            return String::new();
        }

        let mut seen = std::collections::BTreeSet::new();
        let mut lines: Vec<String> = Vec::new();

        for entry in imports.entries() {
            if entry.is_side_effect {
                continue;
            }
            let module = &entry.module;
            if !seen.insert(module.clone()) {
                continue;
            }
            lines.push(format!("open {module}"));
        }

        lines.sort();
        lines.join("\n")
    }

    fn import_only_file_suffix(&self) -> &str {
        ""
    }

    fn trim_trailing_blank_lines(&self) -> bool {
        true
    }

    fn render_doc_comment(&self, lines: &[&str]) -> String {
        let expanded: Vec<&str> = lines.iter().flat_map(|line| line.split('\n')).collect();
        if expanded.is_empty() {
            return "(** *)".to_string();
        }
        if expanded.len() == 1 {
            return format!("(** {} *)", expanded[0]);
        }
        let mut result = String::from("(**");
        for (index, line) in expanded.iter().enumerate() {
            if index == 0 {
                if !line.is_empty() {
                    result.push(' ');
                    result.push_str(line);
                }
            } else {
                result.push('\n');
                if !line.is_empty() {
                    result.push_str("    ");
                    result.push_str(line);
                }
            }
        }
        result.push_str(" *)");
        result
    }

    fn render_visibility(&self, _vis: Visibility, _ctx: DeclarationContext) -> &str {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::ImportEntry;

    #[test]
    fn test_file_extension() {
        let ml = OCaml::new();
        assert_eq!(ml.file_extension(), "ml");
    }

    #[test]
    fn test_escape_reserved() {
        let ml = OCaml::new();
        assert_eq!(ml.escape_reserved("match"), "match_");
        assert_eq!(ml.escape_reserved("type"), "type_");
        assert_eq!(ml.escape_reserved("name"), "name");
    }

    #[test]
    fn test_render_imports() {
        let ml = OCaml::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "List".into(),
                name: "t".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "Hashtbl".into(),
                name: "t".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        let output = ml.render_imports(&imports);
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines[0], "open Hashtbl");
        assert_eq!(lines[1], "open List");
    }

    #[test]
    fn test_render_imports_dedup() {
        let ml = OCaml::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "List".into(),
                name: "t".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "List".into(),
                name: "map".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        assert_eq!(ml.render_imports(&imports), "open List");
    }

    #[test]
    fn test_doc_comment_single() {
        let ml = OCaml::new();
        assert_eq!(
            ml.render_doc_comment(&["A brief description."]),
            "(** A brief description. *)"
        );
    }

    #[test]
    fn test_doc_comment_multi() {
        let ml = OCaml::new();
        let doc = ml.render_doc_comment(&["Container module.", "", "@param t the element type"]);
        assert_eq!(
            doc,
            "(** Container module.\n\n    @param t the element type *)"
        );
        assert_eq!(ml.render_doc_comment(&[]), "(** *)");
        assert_eq!(
            ml.render_doc_comment(&["", "Body line."]),
            "(**\n    Body line. *)"
        );
    }

    #[test]
    fn test_render_attribute_uses_floating_syntax() {
        let ml = OCaml::new();
        assert_eq!(
            ml.render_attribute("warning \"-32\""),
            "[@@@warning \"-32\"]"
        );
    }

    #[test]
    fn test_string_literal() {
        let ml = OCaml::new();
        assert_eq!(ml.render_string_literal("hello"), "\"hello\"");
        assert_eq!(ml.render_string_literal("it\"s"), "\"it\\\"s\"");
        assert_eq!(ml.render_string_literal("new\nline"), "\"new\\nline\"");
        assert_eq!(ml.render_string_literal("a\x000\r\t"), "\"a\\0000\\r\\t\"");
    }

    #[test]
    fn test_visibility_always_empty() {
        let ml = OCaml::new();
        assert_eq!(
            ml.render_visibility(Visibility::Public, DeclarationContext::TopLevel),
            ""
        );
        assert_eq!(
            ml.render_visibility(Visibility::Private, DeclarationContext::TopLevel),
            ""
        );
    }

    #[test]
    fn test_no_semicolons() {
        let ml = OCaml::new();
        assert_eq!(ml.render_statement_end().unwrap(), "");
    }

    #[test]
    fn test_ocaml_builder_fluent() {
        let ml = OCaml::new().with_indent("\t").with_extension("mli");
        assert_eq!(ml.file_extension(), "mli");
        assert_eq!(ml.indent_unit(), "\t");
    }

    #[test]
    fn test_block_intent_delimiters() {
        let ml = OCaml::new();
        assert_eq!(
            ml.render_block_open(BlockIntent::ModuleType, "module type S")
                .unwrap(),
            " = sig"
        );
        assert_eq!(
            ml.render_block_close(BlockIntent::ModuleType, "module type S")
                .unwrap(),
            "end"
        );
        assert_eq!(
            ml.render_block_open(BlockIntent::Module, "module Foo")
                .unwrap(),
            " = struct"
        );
        assert_eq!(
            ml.render_block_open(BlockIntent::Match, "let x = match v with")
                .unwrap(),
            ""
        );
        assert_eq!(
            ml.render_block_open(BlockIntent::Try, "try f x").unwrap(),
            ""
        );
        assert_eq!(
            ml.render_block_open(BlockIntent::If, "if x > 0").unwrap(),
            " then"
        );
        assert_eq!(
            ml.render_block_close(BlockIntent::For, "for i = 0 to 9")
                .unwrap(),
            "done"
        );
    }

    #[test]
    fn block_intent_near_matches_do_not_select_module_policy() {
        let ml = OCaml::new();
        assert_eq!(
            ml.render_block_open(BlockIntent::Generic, "modular x y")
                .unwrap(),
            " ="
        );
        assert_eq!(
            ml.render_block_open(BlockIntent::Generic, "matching x")
                .unwrap(),
            " ="
        );
        assert_eq!(
            ml.render_block_open(BlockIntent::Generic, "let f x = try run x")
                .unwrap(),
            ""
        );
        assert_eq!(
            ml.render_block_open(BlockIntent::Generic, "let f x = match x")
                .unwrap(),
            ""
        );
        assert_eq!(
            ml.render_block_open(BlockIntent::Generic, "let f x = body")
                .unwrap(),
            " ="
        );
        assert_eq!(
            ml.render_block_open(BlockIntent::Generic, "let f x == 1")
                .unwrap(),
            " ="
        );
    }

    #[test]
    fn builder_match_after_let_suppresses_default_opener() {
        use crate::code_block::CodeBlock;

        let ml = OCaml::new();
        let mut block = CodeBlock::builder();
        block.begin_control_flow("let describe x = match v with", ());
        block.add_statement("Some(v) -> v", ());
        block.end_control_flow();
        let output = block.build().unwrap().render_standalone(&ml, 80).unwrap();

        assert!(
            output.starts_with("let describe x = match v with\n"),
            "{output}"
        );
        assert!(!output.contains("match v with ="), "{output}");
    }
}
