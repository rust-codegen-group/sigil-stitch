//! Reusable parameterized code templates.
//!
//! `CodeTemplate` provides named parameters on top of `CodeBlock`'s positional
//! format strings. Templates use `#{name:K}` syntax where `K` is one of:
//!
//! | Kind | Specifier | Argument Type |
//! |------|-----------|---------------|
//! | `T`  | `%T`      | `TypeName` |
//! | `N`  | `%N`      | `NameArg`     |
//! | `S`  | `%S`      | `StringLitArg`|
//! | `L`  | `%L`      | `&str`, `String`, `CodeBlock`, `CodeFragment`, or `FloatValue` |
//!
//! # Example
//!
//! ```rust
//! use sigil_stitch::code_template::CodeTemplate;
//! use sigil_stitch::code_block::NameArg;
//! use sigil_stitch::lang::typescript::TypeScript;
//! use sigil_stitch::type_name::TypeName;
//!
//! let tmpl = CodeTemplate::new("const #{var:N}: #{type:T} = #{init:L}").unwrap();
//! let user_type = TypeName::primitive("string");
//!
//! let block = tmpl.apply()
//!     .set("var", NameArg("user".into()))
//!     .set("type", user_type)
//!     .set("init", "null")
//!     .build()
//!     .unwrap();
//! ```

use std::collections::HashMap;

use crate::code_block::{Arg, CodeBlock, Specifier};
use crate::error::{FormatError, SigilStitchError};

/// The kind of a template parameter, matching the format specifier system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamKind {
    /// Type reference (`%T`). Expects `Arg::TypeName`.
    Type,
    /// Name identifier (`%N`). Expects `Arg::Name`.
    Name,
    /// String literal (`%S`). Expects `Arg::StringLit`.
    StringLit,
    /// Literal or nested code block (`%L`). Expects `Arg::Literal` or `Arg::Code`.
    Literal,
}

impl ParamKind {
    fn specifier(self) -> &'static str {
        match self {
            ParamKind::Type => "%T",
            ParamKind::Name => "%N",
            ParamKind::StringLit => "%S",
            ParamKind::Literal => "%L",
        }
    }

    pub(crate) fn from_char(c: char) -> Option<Self> {
        match c {
            'T' => Some(ParamKind::Type),
            'N' => Some(ParamKind::Name),
            'S' => Some(ParamKind::StringLit),
            'L' => Some(ParamKind::Literal),
            _ => None,
        }
    }

    fn matches_arg(&self, arg: &Arg) -> bool {
        self.as_specifier().matches_arg(arg)
    }

    fn as_specifier(self) -> Specifier {
        match self {
            ParamKind::Type => Specifier::Type,
            ParamKind::Name => Specifier::Name,
            ParamKind::StringLit => Specifier::StringLit,
            ParamKind::Literal => Specifier::Literal,
        }
    }
}

/// A parsed named parameter from the template format string.
#[derive(Debug, Clone)]
struct TemplateParam {
    name: String,
    kind: ParamKind,
}

/// A reusable, parameterized code template.
///
/// Templates use `#{name:K}` syntax for named parameters. Applying arguments
/// builds structured source; the file or renderer selects the language later.
/// Literal pattern text remains target syntax, while structured type references
/// and floating values retain their intent until preparation.
///
/// Duplicate parameter names are allowed -- the same value is used at each
/// occurrence.
///
/// # Examples
///
/// ```
/// use sigil_stitch::code_template::CodeTemplate;
/// use sigil_stitch::code_block::NameArg;
/// use sigil_stitch::lang::typescript::TypeScript;
/// use sigil_stitch::type_name::TypeName;
///
/// let tmpl = CodeTemplate::new("const #{var:N}: #{type:T} = #{init:L}").unwrap();
///
/// let block = tmpl.apply()
///     .set("var", NameArg("user".into()))
///     .set("type", TypeName::primitive("string"))
///     .set("init", "null")
///     .build()
///     .unwrap();
/// ```
#[derive(Debug, Clone)]
pub struct CodeTemplate {
    /// Original template format string (for error messages).
    source: String,
    /// The positional format string with `#{...}` replaced by `%T`/`%N`/`%S`/`%L`.
    positional_format: String,
    /// Ordered list of parameters as they appear in the format string.
    params: Vec<TemplateParam>,
}

impl CodeTemplate {
    /// Parse a template format string with `#{name:K}` named parameters.
    ///
    /// # Errors
    ///
    /// Invalid syntax or conflicting parameter kinds produce a [`FormatError`]
    /// accessible through [`SigilStitchError::format`]. Offsets are byte positions
    /// in the original template, before named parameters are replaced.
    pub fn new(format: &str) -> Result<Self, SigilStitchError> {
        let (positional_format, params) = parse_template(format)?;
        Ok(CodeTemplate {
            source: format.to_string(),
            positional_format,
            params,
        })
    }

    /// Begin applying this template with concrete arguments.
    pub fn apply(&self) -> TemplateApply<'_> {
        TemplateApply {
            template: self,
            args: HashMap::new(),
        }
    }

    /// Get the parameter names and their kinds (for introspection).
    pub fn param_names(&self) -> Vec<(&str, ParamKind)> {
        let mut seen = std::collections::HashSet::new();
        self.params
            .iter()
            .filter(|p| seen.insert(&p.name))
            .map(|p| (p.name.as_str(), p.kind))
            .collect()
    }
}

/// Builder for applying a [`CodeTemplate`] with concrete arguments.
///
/// Created by [`CodeTemplate::apply()`]. Set named parameters with `set()`,
/// then call `build()` to produce a `CodeBlock`.
pub struct TemplateApply<'t> {
    template: &'t CodeTemplate,
    args: HashMap<String, Arg>,
}

impl TemplateApply<'_> {
    /// Set a named parameter value.
    ///
    /// The argument kind is validated against the declared parameter kind
    /// in [`build`](TemplateApply::build).
    pub fn set(&mut self, name: &str, arg: impl Into<Arg>) -> &mut Self {
        self.args.insert(name.to_string(), arg.into());
        self
    }

    /// Build the `CodeBlock`, validating all parameters are provided and
    /// kind-correct.
    ///
    /// # Errors
    ///
    /// Returns [`FormatError::MissingTemplateParameter`] or
    /// [`FormatError::TemplateArgumentKind`] through [`SigilStitchError::format`]
    /// for the first missing or mismatched argument, or propagates a failure
    /// from [`CodeBlock::of`].
    pub fn build(&mut self) -> Result<CodeBlock, SigilStitchError> {
        let mut positional_args: Vec<Arg> = Vec::with_capacity(self.template.params.len());

        for param in &self.template.params {
            let arg = self.args.get(&param.name).ok_or_else(|| {
                FormatError::MissingTemplateParameter {
                    template: self.template.source.clone(),
                    name: param.name.clone(),
                    expected: param.kind,
                }
            })?;

            if !param.kind.matches_arg(arg) {
                return Err(FormatError::TemplateArgumentKind {
                    template: self.template.source.clone(),
                    name: param.name.clone(),
                    expected: param.kind,
                    actual: arg.kind_name(),
                }
                .into());
            }

            positional_args.push(arg.clone());
        }

        CodeBlock::of(&self.template.positional_format, positional_args)
    }
}

// ── Template parser ─────────────────────────────────────

fn parse_template(format: &str) -> Result<(String, Vec<TemplateParam>), FormatError> {
    let mut output = String::with_capacity(format.len());
    let mut params = Vec::new();
    let mut chars = format.char_indices().peekable();

    while let Some((i, ch)) = chars.next() {
        if ch == '%' {
            let Some((_, spec)) = chars.next() else {
                return Err(FormatError::TrailingFormatMarker {
                    format: format.to_string(),
                    offset: i,
                });
            };
            match spec {
                'W' | '>' | '<' | '[' | ']' | '%' => {
                    output.push('%');
                    output.push(spec);
                }
                _ => {
                    let specifier = Specifier::from_format_char(spec).ok_or_else(|| {
                        FormatError::InvalidFormatSpecifier {
                            format: format.to_string(),
                            specifier: spec,
                        }
                    })?;
                    return Err(FormatError::BareTemplateSpecifier {
                        template: format.to_string(),
                        offset: i,
                        specifier,
                    });
                }
            }
            continue;
        }

        if ch == '#' {
            match chars.peek().copied() {
                Some((_, '#')) => {
                    chars.next();
                    output.push('#');
                    continue;
                }
                Some((_, '{')) => {
                    chars.next();
                    let content_start = i + 2;
                    let close = format[content_start..].find('}').ok_or_else(|| {
                        FormatError::UnclosedTemplateParameter {
                            template: format.to_string(),
                            offset: i,
                        }
                    })?;
                    let inner = &format[content_start..content_start + close];

                    let (name, kind_str) = inner.split_once(':').ok_or_else(|| {
                        FormatError::MissingTemplateSeparator {
                            template: format.to_string(),
                            offset: i,
                        }
                    })?;

                    if name.is_empty() {
                        return Err(FormatError::EmptyTemplateParameterName {
                            template: format.to_string(),
                            offset: i,
                        });
                    }
                    if name.contains('{') {
                        return Err(FormatError::InvalidTemplateParameterName {
                            template: format.to_string(),
                            offset: i,
                            name: name.to_string(),
                        });
                    }

                    let mut kind_chars = kind_str.chars();
                    let kind_char = match (kind_chars.next(), kind_chars.next()) {
                        (Some(ch), None) => ch,
                        _ => {
                            return Err(FormatError::InvalidTemplateKindLength {
                                template: format.to_string(),
                                offset: i,
                                name: name.to_string(),
                                kind: kind_str.to_string(),
                            });
                        }
                    };

                    let kind = ParamKind::from_char(kind_char).ok_or_else(|| {
                        FormatError::UnknownTemplateKind {
                            template: format.to_string(),
                            offset: i,
                            name: name.to_string(),
                            kind: kind_char,
                        }
                    })?;

                    if let Some(existing) = params.iter().find(|p: &&TemplateParam| p.name == name)
                        && existing.kind != kind
                    {
                        return Err(FormatError::ConflictingTemplateParameterKind {
                            template: format.to_string(),
                            offset: i,
                            name: name.to_string(),
                            expected: existing.kind,
                            actual: kind,
                        });
                    }

                    output.push_str(kind.specifier());
                    params.push(TemplateParam {
                        name: name.to_string(),
                        kind,
                    });

                    let resume_at = content_start + close + 1;
                    while chars.peek().is_some_and(|&(idx, _)| idx < resume_at) {
                        chars.next();
                    }
                    continue;
                }
                _ => {
                    output.push('#');
                    continue;
                }
            }
        }

        output.push(ch);
    }

    Ok((output, params))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code_block::{NameArg, StringLitArg};
    use crate::import_collector;
    use crate::type_name::TypeName;

    fn assert_parse_error(template: &str, expected: FormatError, detail: &str) {
        let error = CodeTemplate::new(template).unwrap_err();
        assert_eq!(error.format(), Some(&expected));
        assert_eq!(error, SigilStitchError::from(expected.clone()));
        assert!(error.to_string().contains(detail), "got: {error}");
    }

    #[test]
    fn test_parse_simple_template() {
        let tmpl = CodeTemplate::new("const #{var:N}: #{type:T} = #{init:L}").unwrap();
        assert_eq!(tmpl.positional_format, "const %N: %T = %L");
        let names = tmpl.param_names();
        assert_eq!(names.len(), 3);
        assert_eq!(names[0], ("var", ParamKind::Name));
        assert_eq!(names[1], ("type", ParamKind::Type));
        assert_eq!(names[2], ("init", ParamKind::Literal));
    }

    #[test]
    fn test_apply_simple() {
        let tmpl = CodeTemplate::new("const #{var:N}: #{type:T} = #{init:L}").unwrap();
        let ty = TypeName::primitive("string");
        let block = tmpl
            .apply()
            .set("var", NameArg("user".into()))
            .set("type", ty)
            .set("init", "null")
            .build()
            .unwrap();
        assert!(!block.is_empty());
    }

    #[test]
    fn test_missing_param_error() {
        let tmpl = CodeTemplate::new("#{a:N} #{b:T}").unwrap();
        let err = tmpl
            .apply()
            .set("a", NameArg("x".into()))
            .build()
            .unwrap_err();
        assert_eq!(
            err.format(),
            Some(&FormatError::MissingTemplateParameter {
                template: "#{a:N} #{b:T}".to_string(),
                name: "b".to_string(),
                expected: ParamKind::Type,
            })
        );
        assert!(
            err.to_string().contains("missing parameter 'b'"),
            "got: {err}"
        );
    }

    #[test]
    fn test_kind_mismatch_error() {
        let tmpl = CodeTemplate::new("#{name:N}").unwrap();
        let err = tmpl
            .apply()
            .set("name", TypeName::primitive("string"))
            .build()
            .unwrap_err();
        assert_eq!(
            err.format(),
            Some(&FormatError::TemplateArgumentKind {
                template: "#{name:N}".to_string(),
                name: "name".to_string(),
                expected: ParamKind::Name,
                actual: "TypeName",
            })
        );
        let literal = tmpl.apply().set("name", "string").build().unwrap_err();
        assert_ne!(err.format(), literal.format());
        assert_eq!(err.clone(), err);
        assert!(err.to_string().contains("declared as Name"), "got: {err}");
        assert!(err.to_string().contains("TypeName"), "got: {err}");
    }

    #[test]
    fn test_duplicate_param_name() {
        let tmpl = CodeTemplate::new("#{t:T} and #{t:T}").unwrap();
        let ty = TypeName::primitive("number");
        let block = tmpl.apply().set("t", ty).build().unwrap();
        assert!(!block.is_empty());
        // Should have 2 type refs (one for each occurrence).
        let type_ref_count = block
            .nodes
            .iter()
            .filter(|n| matches!(n, crate::code_node::CodeNode::TypeRef(_)))
            .count();
        assert_eq!(type_ref_count, 2);
    }

    #[test]
    fn test_escaped_hash() {
        let tmpl = CodeTemplate::new("##[derive(Debug)]").unwrap();
        assert_eq!(tmpl.positional_format, "#[derive(Debug)]");
        assert!(tmpl.params.is_empty());
    }

    #[test]
    fn test_bare_hash_passthrough() {
        let tmpl = CodeTemplate::new("# comment").unwrap();
        assert_eq!(tmpl.positional_format, "# comment");
        assert!(tmpl.params.is_empty());
    }

    #[test]
    fn test_reject_bare_positional_specifiers() {
        for &specifier in Specifier::all() {
            let letter = specifier.format_char();
            let prefix = "π #{name:N} ";
            let template = format!("{prefix}%{letter}");
            let err = CodeTemplate::new(&template).unwrap_err();
            assert_eq!(
                err.format(),
                Some(&FormatError::BareTemplateSpecifier {
                    template,
                    offset: prefix.len(),
                    specifier,
                })
            );
            let message = err.to_string();
            assert!(message.contains(&format!("bare positional specifier '%{letter}'")));
            match specifier {
                Specifier::VerbatimStr | Specifier::Comment => assert!(!message.contains("use #{")),
                Specifier::Type | Specifier::Name | Specifier::StringLit | Specifier::Literal => {
                    assert!(message.contains(&format!("use #{{name:{letter}}}")));
                }
            }
        }
    }

    #[test]
    fn test_allow_non_arg_specifiers() {
        let tmpl = CodeTemplate::new("#{a:N}%W#{b:L}").unwrap();
        assert_eq!(tmpl.positional_format, "%N%W%L");
        assert_eq!(tmpl.params.len(), 2);
    }

    #[test]
    fn test_allow_percent_escape() {
        let tmpl = CodeTemplate::new("100%%").unwrap();
        assert_eq!(tmpl.positional_format, "100%%");
    }

    #[test]
    fn test_allow_indent_dedent_specifiers() {
        let tmpl = CodeTemplate::new("%>#{body:L}%<").unwrap();
        assert_eq!(tmpl.positional_format, "%>%L%<");
    }

    #[test]
    fn test_template_with_imports() {
        let tmpl = CodeTemplate::new("const x: #{type:T} = init()").unwrap();
        let ty = TypeName::importable_type("./models", "User");
        let block = tmpl.apply().set("type", ty).build().unwrap();
        let refs = import_collector::collect_imports(&block);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].name, "User");
    }

    #[test]
    fn test_language_agnostic() {
        let tmpl = CodeTemplate::new("#{name:N}: #{type:T}").unwrap();

        // Apply to TypeScript.
        let ts_block = tmpl
            .apply()
            .set("name", NameArg("x".into()))
            .set("type", TypeName::primitive("string"))
            .build()
            .unwrap();
        assert!(!ts_block.is_empty());

        // Same template applied to Rust.
        let rs_block = tmpl
            .apply()
            .set("name", NameArg("x".into()))
            .set("type", TypeName::primitive("String"))
            .build()
            .unwrap();
        assert!(!rs_block.is_empty());
    }

    #[test]
    fn test_unclosed_brace_error() {
        let template = "π#{name:T";
        assert_parse_error(
            template,
            FormatError::UnclosedTemplateParameter {
                template: template.to_string(),
                offset: 2,
            },
            "Unclosed '#{' at byte 2",
        );
    }

    #[test]
    fn test_missing_colon_error() {
        let template = "#{name}";
        assert_parse_error(
            template,
            FormatError::MissingTemplateSeparator {
                template: template.to_string(),
                offset: 0,
            },
            "missing ':'",
        );
    }

    #[test]
    fn test_unknown_kind_error() {
        for kind in ['X', 'é'] {
            let template = format!("#{{name:{kind}}}");
            assert_parse_error(
                &template,
                FormatError::UnknownTemplateKind {
                    template: template.clone(),
                    offset: 0,
                    name: "name".to_string(),
                    kind,
                },
                &format!("Unknown parameter kind '{kind}'"),
            );
        }
    }

    #[test]
    fn invalid_kind_length_preserves_the_rejected_text() {
        for kind in ["", "TT"] {
            let template = format!("#{{x:{kind}}}");
            assert_parse_error(
                &template,
                FormatError::InvalidTemplateKindLength {
                    template: template.clone(),
                    offset: 0,
                    name: "x".to_string(),
                    kind: kind.to_string(),
                },
                "Expected single kind letter",
            );
        }
    }

    #[test]
    fn nested_markers_report_the_outer_parameter_name() {
        for (template, name) in [("#{#{b:T}}", "#{b"), ("#{a#{b:T}}", "a#{b")] {
            assert_parse_error(
                template,
                FormatError::InvalidTemplateParameterName {
                    template: template.to_string(),
                    offset: 0,
                    name: name.to_string(),
                },
                "Invalid parameter name",
            );
        }
    }

    #[test]
    fn test_empty_name_error() {
        let template = "#{:T}";
        assert_parse_error(
            template,
            FormatError::EmptyTemplateParameterName {
                template: template.to_string(),
                offset: 0,
            },
            "Empty parameter name",
        );
    }

    #[test]
    fn test_inconsistent_duplicate_kind_error() {
        let template = "#{x:T} #{x:N}";
        assert_parse_error(
            template,
            FormatError::ConflictingTemplateParameterKind {
                template: template.to_string(),
                offset: 7,
                name: "x".to_string(),
                expected: ParamKind::Type,
                actual: ParamKind::Name,
            },
            "previously declared as Type",
        );
    }

    #[test]
    fn test_string_lit_param() {
        let tmpl = CodeTemplate::new("console.log(#{msg:S})").unwrap();
        let block = tmpl
            .apply()
            .set("msg", StringLitArg("hello".into()))
            .build()
            .unwrap();
        assert!(!block.is_empty());
    }

    #[test]
    fn test_code_block_param() {
        let tmpl = CodeTemplate::new("fn main() { #{body:L} }").unwrap();
        let body = CodeBlock::of("println!(\"hi\")", ()).unwrap();
        let block = tmpl.apply().set("body", body).build().unwrap();
        assert!(!block.is_empty());
    }

    #[test]
    fn test_preserves_utf8_text_and_param_names() {
        let tmpl = CodeTemplate::new("// 注释 café #{名称:N}: #{类型:T} = \"π\"").unwrap();
        assert_eq!(tmpl.positional_format, "// 注释 café %N: %T = \"π\"");
        let block = tmpl
            .apply()
            .set("名称", NameArg("值".into()))
            .set("类型", TypeName::primitive("string"))
            .build()
            .unwrap();
        let rendered = block
            .render_standalone(&crate::lang::typescript::TypeScript::new(), 80)
            .unwrap();
        assert_eq!(rendered, "// 注释 café 值: string = \"π\"");
    }

    #[test]
    fn test_rejects_invalid_and_trailing_percent_specifiers_at_parse_time() {
        assert_parse_error(
            "100%",
            FormatError::TrailingFormatMarker {
                format: "100%".to_string(),
                offset: 3,
            },
            "trailing format marker",
        );
        for specifier in ['X', 'é'] {
            let format = format!("value %{specifier}");
            assert_parse_error(
                &format,
                FormatError::InvalidFormatSpecifier {
                    format: format.clone(),
                    specifier,
                },
                "invalid format specifier",
            );
        }
    }
}
