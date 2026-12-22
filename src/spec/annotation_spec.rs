//! Structured annotation builder.
//!
//! Language adapters render `AnnotationSpec` with their own delimiters:
//! - Java/Kotlin/TS/etc.: `@Name(args)`
//! - Rust: `#[name(args)]`
//! - C++: `[[name(args)]]`
//! - C: `__attribute__((name(args)))`
//!
//! The existing `.annotation(CodeBlock)` API remains as an escape hatch
//! for annotations that don't fit this model.

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::type_name::TypeName;

/// A structured annotation that renders with language-appropriate syntax.
///
/// Language adapters select the prefix and suffix: `@Name(args)` in
/// Java/Kotlin/TS, `#[name(args)]` in Rust, `[[name(args)]]` in C++,
/// `__attribute__((name(args)))` in C.
///
/// Use [`AnnotationSpec::new()`] for simple names or
/// [`AnnotationSpec::importable()`] for import-tracked annotation types.
/// The existing `.annotation(CodeBlock)` API on builders remains as an
/// escape hatch for annotations that don't fit this model.
///
/// # Examples
///
/// ```
/// use sigil_stitch::spec::annotation_spec::AnnotationSpec;
///
/// // Simple: #[allow(dead_code)]
/// let ann = AnnotationSpec::new("allow").arg("dead_code");
///
/// // Multiple args: #[cfg(test, feature = "nightly")]
/// let ann = AnnotationSpec::new("cfg")
///     .arg("test")
///     .arg("feature = \"nightly\"");
/// ```
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AnnotationSpec {
    pub(crate) name: AnnotationName,
    pub(crate) arguments: Vec<String>,
}

/// The name of an annotation — either a simple string or an import-tracked type.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) enum AnnotationName {
    /// A simple name string (e.g., "Override", "deprecated").
    Simple(String),
    /// An importable type name that triggers import tracking via `%T`.
    Importable(TypeName),
}

/// Borrowed semantic name of a structured annotation.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum AnnotationNameRef<'a> {
    /// A simple unqualified annotation name.
    Simple(&'a str),
    /// An import-tracked annotation type.
    Importable(&'a TypeName),
}

impl AnnotationSpec {
    /// Create an annotation with a simple (non-imported) name.
    ///
    /// ```text
    /// AnnotationSpec::new("deprecated")
    /// // TS: @deprecated
    /// // Rust: #[deprecated]
    /// ```
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: AnnotationName::Simple(name.into()),
            arguments: Vec::new(),
        }
    }

    /// Create an annotation with an import-tracked name.
    ///
    /// The `TypeName` is rendered via `%T` so the import collector picks it up.
    ///
    /// ```text
    /// AnnotationSpec::importable(
    ///     TypeName::importable("javax.annotation", "Nullable")
    /// )
    /// // Java: @Nullable (with import javax.annotation.Nullable)
    /// ```
    pub fn importable(type_name: TypeName) -> Self {
        Self {
            name: AnnotationName::Importable(type_name),
            arguments: Vec::new(),
        }
    }

    /// Return the annotation name without exposing mutable representation.
    pub fn name(&self) -> AnnotationNameRef<'_> {
        match &self.name {
            AnnotationName::Simple(name) => AnnotationNameRef::Simple(name),
            AnnotationName::Importable(type_name) => AnnotationNameRef::Importable(type_name),
        }
    }

    /// Return the annotation's opaque argument strings.
    pub fn arguments(&self) -> &[String] {
        &self.arguments
    }

    /// Add a pre-formatted argument string.
    ///
    /// Arguments are joined with `", "` inside parentheses.
    ///
    /// ```text
    /// AnnotationSpec::new("allow")
    ///     .arg("dead_code")
    /// // Rust: #[allow(dead_code)]
    ///
    /// AnnotationSpec::new("SuppressWarnings")
    ///     .arg("\"unchecked\"")
    /// // Java: @SuppressWarnings("unchecked")
    /// ```
    pub fn arg(mut self, argument: impl Into<String>) -> Self {
        self.arguments.push(argument.into());
        self
    }

    /// Add multiple arguments at once.
    ///
    /// Arguments are joined with `", "` inside parentheses.
    ///
    /// ```text
    /// AnnotationSpec::new("derive")
    ///     .args(["Debug", "Clone", "Serialize"])
    /// // Rust: #[derive(Debug, Clone, Serialize)]
    /// ```
    pub fn args(mut self, arguments: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.arguments
            .extend(arguments.into_iter().map(|a| a.into()));
        self
    }

    /// Emit with delimiters selected by one complete language-local lowerer.
    ///
    /// This helper preserves an importable annotation name as a `%T` node. It
    /// does not choose target syntax or placement; the calling adapter owns
    /// those decisions.
    pub fn emit_with_syntax(
        &self,
        prefix: &str,
        suffix: &str,
    ) -> Result<CodeBlock, crate::error::SigilStitchError> {
        // Build the argument list portion: "(arg1, arg2)" or empty.
        let args_str = if self.arguments.is_empty() {
            String::new()
        } else {
            format!("({})", self.arguments.join(", "))
        };

        match &self.name {
            AnnotationName::Simple(name) => {
                // Simple name: render directly as a literal string.
                let rendered = format!("{prefix}{name}{args_str}{suffix}");
                CodeBlock::of("%L", rendered)
            }
            AnnotationName::Importable(type_name) => {
                // Importable name: use %T so the import collector tracks it.
                // We need to build the CodeBlock manually to wrap prefix/suffix around %T.
                let mut cb = CodeBlockBuilder::new();
                if !prefix.is_empty() {
                    cb.add("%L", prefix.to_string());
                }
                cb.add("%T", type_name.clone());
                let tail = format!("{args_str}{suffix}");
                if !tail.is_empty() {
                    cb.add("%L", tail);
                }
                cb.build()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::file_spec::FileSpec;

    fn render(filename: &str, block: CodeBlock) -> String {
        FileSpec::builder(filename)
            .add_code(block)
            .build()
            .unwrap()
            .render(80)
            .unwrap()
    }

    #[test]
    fn test_simple_annotation_ts() {
        let ann = AnnotationSpec::new("deprecated");
        let cb = ann.emit_with_syntax("@", "").unwrap();
        assert_eq!(render("test.ts", cb).trim(), "@deprecated");
    }

    #[test]
    fn test_simple_annotation_with_args() {
        let ann = AnnotationSpec::new("deprecated").arg("reason: 'use v2'");
        let cb = ann.emit_with_syntax("@", "").unwrap();
        assert_eq!(
            render("test.ts", cb).trim(),
            "@deprecated(reason: 'use v2')"
        );
    }

    #[test]
    fn test_rust_prefix() {
        let ann = AnnotationSpec::new("allow").arg("dead_code");
        let cb = ann.emit_with_syntax("#[", "]").unwrap();
        assert_eq!(render("test.rs", cb).trim(), "#[allow(dead_code)]");
    }

    #[test]
    fn test_importable_annotation() {
        let type_name = TypeName::importable("./decorators", "Component");
        let ann = AnnotationSpec::importable(type_name);
        let cb = ann.emit_with_syntax("@", "").unwrap();
        let output = render("test.ts", cb);
        assert!(
            output.contains("import { Component } from './decorators';"),
            "{output}"
        );
        assert!(output.trim_end().ends_with("@Component"), "{output}");
    }

    #[test]
    fn test_arg_chaining() {
        let ann = AnnotationSpec::new("cfg")
            .arg("test")
            .arg("feature = \"nightly\"");
        let cb = ann.emit_with_syntax("#[", "]").unwrap();
        assert_eq!(
            render("test.rs", cb).trim(),
            "#[cfg(test, feature = \"nightly\")]"
        );
    }
}
