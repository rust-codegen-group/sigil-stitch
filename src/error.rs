//! Value-typed failures. Public operations return [`crate::error::SigilStitchError`];
//! domain errors convert to it with `From` and can be inspected without cloning.
//!
//! ```
//! use sigil_stitch::error::FormatError;
//! use sigil_stitch::prelude::CodeBlock;
//!
//! let error = CodeBlock::of("%", ()).unwrap_err();
//! assert!(matches!(error.format(), Some(FormatError::TrailingFormatMarker { offset: 0, .. })));
//! assert_eq!(error, error.clone());
//! ```

use std::path::PathBuf;

use snafu::Snafu;

mod closed_sum;
mod field_lowering;
mod format;
mod function_lowering;
mod import;
mod io;
mod property_lowering;
mod render;
mod source_preparation;
mod type_declaration;
mod variant_lowering;

pub use closed_sum::ClosedSumError;
pub use field_lowering::FieldLoweringError;
pub use format::FormatError;
pub use function_lowering::FunctionLoweringError;
pub use import::{ImportError, ImportTextRole, ModulePathViolation};
pub use io::{IoError, IoOperation, ProjectPathViolation, WriteTargetViolation};
pub use property_lowering::PropertyLoweringError;
pub use render::{LegacyMarkerViolation, RenderError, RenderEvent, RenderPath, RenderTarget};
pub use source_preparation::{SourcePreparationError, StructureViolation};
pub use type_declaration::TypeDeclarationError;
pub use variant_lowering::VariantLoweringError;

fn format_validation_errors(errors: &[SigilStitchError]) -> String {
    errors
        .iter()
        .enumerate()
        .map(|(index, error)| format!("\n  {}. {error}", index + 1))
        .collect()
}

/// Semantic source of a target-emitted type member name.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TypeMemberNameOrigin {
    /// A stored field declaration.
    StoredField {
        /// Semantic field name supplied by the caller.
        field_name: String,
    },
    /// Read behavior lowered from a computed property.
    PropertyReadAccessor {
        /// The semantic property name.
        property_name: String,
    },
    /// Write behavior lowered from a computed property.
    PropertyWriteAccessor {
        /// The semantic property name.
        property_name: String,
    },
    /// A method declared explicitly on the owning type.
    ExplicitMethod {
        /// The semantic method name.
        method_name: String,
    },
}

impl std::fmt::Display for TypeMemberNameOrigin {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StoredField { field_name } => {
                write!(formatter, "stored field {field_name:?}")
            }
            Self::PropertyReadAccessor { property_name } => {
                write!(formatter, "read accessor of property {property_name:?}")
            }
            Self::PropertyWriteAccessor { property_name } => {
                write!(formatter, "write accessor of property {property_name:?}")
            }
            Self::ExplicitMethod { method_name } => {
                write!(formatter, "explicit method {method_name:?}")
            }
        }
    }
}

/// Operation rejected by a custom [`Emittable`](crate::spec::emittable::Emittable).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CustomSpecOperation {
    /// Checking the spec before materialization.
    Validate,
    /// Emitting the validated spec's members.
    Emit,
}

fn language_inference_message(filename: &str, extension: Option<&str>) -> String {
    let problem = match extension {
        Some(ext) => format!("unrecognized file extension '.{ext}'"),
        None => "no file extension".to_owned(),
    };
    format!(
        "{problem} in filename '{filename}'; use FileSpec::builder_with() to specify the language explicitly"
    )
}

/// Errors returned by sigil-stitch operations.
///
/// Domain accessors inspect only the current error. For aggregate validation
/// failures, inspect the entries of `errors` in order. Equality compares all
/// stored values, including diagnostic text, not just the error category.
#[derive(Debug, Clone, PartialEq, Eq, Snafu)]
#[snafu(visibility(pub(crate)))]
#[non_exhaustive]
pub enum SigilStitchError {
    /// A required name or filename field was empty.
    #[snafu(display("{builder}::build() failed: 'name' must not be empty"))]
    EmptyName {
        /// The builder type that detected the error.
        builder: &'static str,
    },

    /// The filename does not identify a registered language.
    #[snafu(display("{}", language_inference_message(filename, extension.as_deref())))]
    LanguageInferenceFailed {
        /// File supplied to the builder.
        filename: String,
        /// The unrecognized extension, or `None` when absent.
        extension: Option<String>,
    },

    /// A custom spec rejected validation or emission.
    #[snafu(display("custom spec {spec:?} rejected {operation:?}: {reason}"))]
    CustomSpecRejected {
        /// Identity of the custom spec.
        spec: String,
        /// The failed operation.
        operation: CustomSpecOperation,
        /// Explanation supplied by the custom spec.
        reason: String,
    },

    /// A legacy hook did not preserve structured type references.
    #[snafu(display("0.6.8 compatibility hook {hook} {violation}"))]
    LegacyTypeMarker {
        /// Hook that produced the invalid output.
        hook: &'static str,
        /// Why the type references could not be recovered.
        violation: LegacyMarkerViolation,
    },

    /// A project file must have a safe relative path.
    #[snafu(display("project file path {path:?} {violation}"))]
    InvalidProjectPath {
        /// The original, unnormalized path.
        path: String,
        /// The violated path rule.
        violation: ProjectPathViolation,
    },

    /// A project file would also have to be a directory.
    #[snafu(display(
        "project file path {file:?} conflicts with directory prefix of {descendant:?}"
    ))]
    ProjectPathConflict {
        /// The normalized filename used as a directory.
        file: String,
        /// The normalized file beneath it.
        descendant: String,
    },

    /// A pre-existing filesystem entry makes the target unsafe to write.
    #[snafu(display("validating target path {target}: {violation} at {component:?}"))]
    InvalidWriteTarget {
        /// The normalized project-relative path.
        target: String,
        /// The filesystem entry that failed inspection.
        component: PathBuf,
        /// The violated precondition.
        violation: WriteTargetViolation,
    },

    /// A filesystem operation failed.
    #[snafu(display("{operation} {path:?}: {source}"))]
    Io {
        /// The operation attempted.
        operation: IoOperation,
        /// Actual path passed to the filesystem, without lossy conversion.
        path: PathBuf,
        /// Owned diagnostic and system error details.
        source: IoError,
    },

    /// Duplicate filename in a project specification.
    #[snafu(display("duplicate filename {filename:?} in ProjectSpec (appears {count} times)"))]
    DuplicateFileName {
        /// The duplicated filename.
        filename: String,
        /// How many times it appeared.
        count: usize,
    },

    /// FileSpec has no language set (e.g. after deserialization).
    #[snafu(display(
        "FileSpec {filename:?} has no language — call .with_lang() after deserialization \
         or use FileSpec::builder_with() to set one"
    ))]
    MissingLang {
        /// The filename of the FileSpec.
        filename: String,
    },

    /// A FileSpec contains one or more invalid spec members.
    ///
    /// Validation is collected rather than fail-fast: every invalid
    /// [`TypeSpec`](crate::spec::type_spec::TypeSpec) is checked and all
    /// resulting errors are returned together.
    #[snafu(display(
        "FileSpec {filename:?} has {error_count} validation error(s):{details}",
        error_count = errors.len(),
        details = format_validation_errors(errors)
    ))]
    FileSpecValidation {
        /// The filename of the invalid FileSpec.
        filename: String,
        /// The collected member validation errors.
        errors: Vec<SigilStitchError>,
    },

    /// A ProjectSpec contains one or more invalid files.
    ///
    /// Each entry is the complete validation failure returned by one
    /// [`FileSpec`](crate::spec::file_spec::FileSpec), in project file order.
    #[snafu(display(
        "ProjectSpec has {invalid_file_count} invalid file(s):{details}",
        invalid_file_count = errors.len(),
        details = format_validation_errors(errors)
    ))]
    ProjectSpecValidation {
        /// One complete validation failure per invalid file.
        errors: Vec<SigilStitchError>,
    },

    /// Failure during function validation and lowering.
    #[snafu(transparent)]
    FunctionLowering {
        /// The domain-specific failure.
        source: FunctionLoweringError,
    },

    /// Failure during type declaration validation and lowering.
    #[snafu(transparent)]
    TypeDeclaration {
        /// The domain-specific failure.
        source: TypeDeclarationError,
    },

    /// Failure during enum variant validation and lowering.
    #[snafu(transparent)]
    VariantLowering {
        /// The domain-specific failure.
        source: VariantLoweringError,
    },

    /// Failure during closed sum validation and lowering.
    #[snafu(transparent)]
    ClosedSum {
        /// The domain-specific failure.
        source: ClosedSumError,
    },

    /// Failure during property validation and lowering.
    #[snafu(transparent)]
    PropertyLowering {
        /// The domain-specific failure.
        source: PropertyLoweringError,
    },

    /// Failure during format parsing, templates, and block construction.
    #[snafu(transparent)]
    Format {
        /// The domain-specific failure.
        source: FormatError,
    },

    /// Failure during field validation and lowering.
    #[snafu(transparent)]
    FieldLowering {
        /// The domain-specific failure.
        source: FieldLoweringError,
    },

    /// Failure during source rewriting, type names, and floating values.
    #[snafu(transparent)]
    SourcePreparation {
        /// The domain-specific failure.
        source: SourcePreparationError,
    },

    /// Failure during import validation and alias resolution.
    #[snafu(transparent)]
    Import {
        /// The domain-specific failure.
        source: ImportError,
    },

    /// Failure during final source rendering.
    #[snafu(transparent)]
    Render {
        /// The domain-specific failure.
        source: RenderError,
    },
}

impl SigilStitchError {
    /// Borrow the function validation and lowering failure at this level, if any.
    pub fn function_lowering(&self) -> Option<&FunctionLoweringError> {
        if let Self::FunctionLowering { source } = self {
            Some(source)
        } else {
            None
        }
    }

    /// Borrow the type declaration validation and lowering failure at this level, if any.
    pub fn type_declaration(&self) -> Option<&TypeDeclarationError> {
        if let Self::TypeDeclaration { source } = self {
            Some(source)
        } else {
            None
        }
    }

    /// Borrow the enum variant validation and lowering failure at this level, if any.
    pub fn variant_lowering(&self) -> Option<&VariantLoweringError> {
        if let Self::VariantLowering { source } = self {
            Some(source)
        } else {
            None
        }
    }

    /// Borrow the closed sum validation and lowering failure at this level, if any.
    pub fn closed_sum(&self) -> Option<&ClosedSumError> {
        if let Self::ClosedSum { source } = self {
            Some(source)
        } else {
            None
        }
    }

    /// Borrow the property validation and lowering failure at this level, if any.
    pub fn property_lowering(&self) -> Option<&PropertyLoweringError> {
        if let Self::PropertyLowering { source } = self {
            Some(source)
        } else {
            None
        }
    }

    /// Borrow the format parsing, templates, and block construction failure at this level, if any.
    pub fn format(&self) -> Option<&FormatError> {
        if let Self::Format { source } = self {
            Some(source)
        } else {
            None
        }
    }

    /// Borrow the field validation and lowering failure at this level, if any.
    pub fn field_lowering(&self) -> Option<&FieldLoweringError> {
        if let Self::FieldLowering { source } = self {
            Some(source)
        } else {
            None
        }
    }

    /// Borrow the source rewriting, type names, and floating values failure at this level, if any.
    pub fn source_preparation(&self) -> Option<&SourcePreparationError> {
        if let Self::SourcePreparation { source } = self {
            Some(source)
        } else {
            None
        }
    }

    /// Borrow the import validation and alias resolution failure at this level, if any.
    pub fn import(&self) -> Option<&ImportError> {
        if let Self::Import { source } = self {
            Some(source)
        } else {
            None
        }
    }

    /// Borrow the final source rendering failure at this level, if any.
    pub fn render(&self) -> Option<&RenderError> {
        if let Self::Render { source } = self {
            Some(source)
        } else {
            None
        }
    }
}
