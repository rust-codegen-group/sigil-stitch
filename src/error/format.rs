use snafu::Snafu;

use crate::code_block::Specifier;
use crate::code_template::ParamKind;

fn template_parameter_hint(letter: char) -> String {
    if ParamKind::from_char(letter).is_some() {
        format!("; use #{{name:{letter}}} syntax instead")
    } else {
        String::new()
    }
}

/// Failures during format parsing, templates, and block construction.
#[derive(Debug, Clone, PartialEq, Eq, Snafu)]
#[snafu(visibility(pub(crate)))]
#[non_exhaustive]
pub enum FormatError {
    /// Format string argument count mismatch.
    #[snafu(display(
        "format string {format:?} expects {expected} args but got {actual}\n  \
         specifiers: {expected_specifiers:?}\n  \
         arg kinds:  {actual_arg_kinds:?}"
    ))]
    FormatArgCount {
        /// The format string that was passed.
        format: String,
        /// Number of argument slots in the format string.
        expected: usize,
        /// Number of arguments actually provided.
        actual: usize,
        /// The sequence of specifier names from the format string (e.g., `["%T", "%S", "%L"]`).
        expected_specifiers: Vec<String>,
        /// The variant names of the provided args (e.g., `["TypeName", "Literal", "Literal"]`).
        actual_arg_kinds: Vec<String>,
    },

    /// Unbalanced structural indentation markers.
    #[snafu(display(
        "unbalanced structural indentation: depth is {depth} (expected 0). \
         Check %> / %< markers and begin_control_flow / end_control_flow calls."
    ))]
    UnbalancedIndent {
        /// The structural indent depth at validation time.
        depth: i32,
    },

    /// A structural indentation marker reached output as raw literal text.
    #[snafu(display(
        "unresolved indentation marker '{marker}' in {context}. \
         Pass structured fragments as CodeBlock/CodeFragment instead of raw %L text."
    ))]
    UnresolvedIndentMarker {
        /// The unresolved marker, e.g. `%>` or `%<`.
        marker: String,
        /// Where the marker was found.
        context: String,
    },

    /// A template uses a positional argument instead of a named parameter.
    #[snafu(display(
        "template {template:?} contains bare positional specifier '%{letter}' at byte {offset}{hint}",
        letter = specifier.format_char(),
        hint = template_parameter_hint(specifier.format_char())
    ))]
    BareTemplateSpecifier {
        /// Original template text.
        template: String,
        /// Byte offset of the `%` marker.
        offset: usize,
        /// The argument-consuming specifier.
        specifier: Specifier,
    },

    /// A template parameter has no closing brace.
    #[snafu(display("Unclosed '#{{' at byte {offset} in template {template:?}"))]
    UnclosedTemplateParameter {
        /// Original template text.
        template: String,
        /// Byte offset of the opening `#{`.
        offset: usize,
    },

    /// A template parameter lacks a separator between its name and kind.
    #[snafu(display(
        "Expected '#{{name:K}}' at byte {offset} in template {template:?} (missing ':' separator)"
    ))]
    MissingTemplateSeparator {
        /// Original template text.
        template: String,
        /// Byte offset of the opening `#{`.
        offset: usize,
    },

    /// A template parameter has an empty name.
    #[snafu(display("Empty parameter name at byte {offset} in template {template:?}"))]
    EmptyTemplateParameterName {
        /// Original template text.
        template: String,
        /// Byte offset of the opening `#{`.
        offset: usize,
    },

    /// A template parameter name contains an opening brace.
    #[snafu(display("Invalid parameter name {name:?} at byte {offset} in template {template:?}"))]
    InvalidTemplateParameterName {
        /// Original template text.
        template: String,
        /// Byte offset of the opening `#{`.
        offset: usize,
        /// Rejected parameter name.
        name: String,
    },

    /// A template parameter kind is empty or contains more than one character.
    #[snafu(display(
        "Expected single kind letter (T/N/S/L) for parameter '{name}' but found {kind:?} \
         at byte {offset} in template {template:?}"
    ))]
    InvalidTemplateKindLength {
        /// Original template text.
        template: String,
        /// Byte offset of the opening `#{`.
        offset: usize,
        /// Parameter whose kind was malformed.
        name: String,
        /// The complete text after the colon, excluding the closing brace.
        kind: String,
    },

    /// A template parameter has a single but unrecognized kind letter.
    #[snafu(display(
        "Unknown parameter kind {kind:?} for '{name}' at byte {offset} in template {template:?} \
         (expected T, N, S, or L)"
    ))]
    UnknownTemplateKind {
        /// Original template text.
        template: String,
        /// Byte offset of the opening `#{`.
        offset: usize,
        /// Parameter whose kind was not recognized.
        name: String,
        /// The unrecognized kind letter.
        kind: char,
    },

    /// Two declarations of the same template parameter disagree about its kind.
    #[snafu(display(
        "Parameter '{name}' declared as {actual:?} at byte {offset} in template {template:?} \
         but previously declared as {expected:?}"
    ))]
    ConflictingTemplateParameterKind {
        /// Original template text.
        template: String,
        /// Byte offset of the conflicting declaration's opening `#{`.
        offset: usize,
        /// Repeated parameter name.
        name: String,
        /// Kind from the first declaration.
        expected: ParamKind,
        /// Kind from the conflicting declaration.
        actual: ParamKind,
    },

    /// No argument was supplied for a required template parameter.
    #[snafu(display("Template {template:?}: missing parameter '{name}' (expected {expected:?})"))]
    MissingTemplateParameter {
        /// Original template text.
        template: String,
        /// Missing parameter name.
        name: String,
        /// Declared parameter kind.
        expected: ParamKind,
    },

    /// An argument does not match the declared template parameter kind.
    #[snafu(display(
        "Template {template:?}: parameter '{name}' declared as {expected:?} but received {actual}"
    ))]
    TemplateArgumentKind {
        /// Original template text.
        template: String,
        /// Parameter whose argument was rejected.
        name: String,
        /// Declared parameter kind.
        expected: ParamKind,
        /// Variant name of the supplied argument.
        actual: &'static str,
    },

    /// Invalid format specifier in a format string.
    #[snafu(display("invalid format specifier '%{specifier}' in format string {format:?}"))]
    InvalidFormatSpecifier {
        /// The format string that contained the invalid specifier.
        format: String,
        /// The unrecognized character after `%`.
        specifier: char,
    },

    /// A format argument does not match the corresponding specifier.
    #[snafu(display(
        "format string {format:?} argument {index} expects {expected} but got {actual}"
    ))]
    FormatArgKind {
        /// The format string that was passed.
        format: String,
        /// Zero-based argument index.
        index: usize,
        /// The expected specifier and argument kind.
        expected: String,
        /// The provided argument variant.
        actual: String,
    },

    /// A format string ends with a bare `%` marker.
    #[snafu(display("trailing format marker '%' at byte {offset} in format string {format:?}"))]
    TrailingFormatMarker {
        /// The format string that contained the marker.
        format: String,
        /// Byte offset of the trailing `%`.
        offset: usize,
    },

    /// A control-flow builder operation did not have a matching active block.
    #[snafu(display("invalid control-flow operation {operation:?}: {reason}"))]
    InvalidControlFlow {
        /// The builder operation that detected the invalid state.
        operation: &'static str,
        /// Why the operation cannot be represented in the current block.
        reason: String,
    },
}
