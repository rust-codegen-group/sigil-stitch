//! Owned I/O diagnostics and project path validation failures.

use std::fmt;
use std::io;

use snafu::Snafu;

/// A snapshot of an I/O failure, independent of the original error object.
///
/// Equality includes the diagnostic message. Use `kind` and `os_code` for
/// recovery decisions that must not depend on localized operating system text.
#[derive(Debug, Clone, PartialEq, Eq, Snafu)]
#[non_exhaustive]
#[snafu(visibility(pub(crate)), display("{message}"))]
pub struct IoError {
    /// Portable classification supplied by the standard library.
    pub kind: io::ErrorKind,
    /// Operating system error number, when available.
    pub os_code: Option<i32>,
    /// Diagnostic text captured at the failure site.
    pub message: String,
}

impl From<io::Error> for IoError {
    fn from(error: io::Error) -> Self {
        Self {
            kind: error.kind(),
            os_code: error.raw_os_error(),
            message: error.to_string(),
        }
    }
}

/// The failed filesystem operation when writing a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum IoOperation {
    /// Inspect a target path component without following symbolic links.
    InspectTarget,
    /// Create the destination directory and its missing parents.
    CreateDirectory,
    /// Write a generated file.
    WriteFile,
}

impl fmt::Display for IoOperation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InspectTarget => "inspecting target path",
            Self::CreateDirectory => "creating directory",
            Self::WriteFile => "writing file",
        })
    }
}

/// Why a project file path cannot be normalized to a safe relative file name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ProjectPathViolation {
    /// The path is empty or names only a directory.
    MissingFileName,
    /// The path is rooted or contains a Windows drive prefix.
    NotRelative,
    /// A `..` segment refers to a parent directory.
    ParentTraversal,
    /// The path contains a control character.
    ControlCharacter,
}

impl fmt::Display for ProjectPathViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MissingFileName => "must name a file",
            Self::NotRelative => "must be relative",
            Self::ParentTraversal => "must not contain '..' segments",
            Self::ControlCharacter => "must not contain control characters",
        })
    }
}

/// Why an existing filesystem component prevents a project write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum WriteTargetViolation {
    /// An existing component is a symbolic link, including a dangling link.
    SymbolicLink,
    /// A parent component exists but is not a directory.
    ParentNotDirectory,
    /// The generated file would overwrite a directory.
    TargetIsDirectory,
}

impl fmt::Display for WriteTargetViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SymbolicLink => "refusing to write through a symbolic link",
            Self::ParentNotDirectory => "parent is not a directory",
            Self::TargetIsDirectory => "target is a directory",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn io_error_snapshots_kind_os_code_and_message() {
        let original = io::Error::from_raw_os_error(2);
        let kind = original.kind();
        let message = original.to_string();
        let captured = IoError::from(original);
        assert_eq!(captured, captured.clone());
        assert_eq!(captured.kind, kind);
        assert_eq!(captured.os_code, Some(2));
        assert_eq!(captured.message, message);
        assert_eq!(captured.to_string(), message);

        let without_code = IoError::from(io::Error::new(kind, message));
        assert_eq!(without_code.os_code, None);
        assert_ne!(captured, without_code);
        assert_ne!(
            without_code,
            IoError::from(io::Error::new(kind, "different cause"))
        );
    }

    #[test]
    fn operations_and_path_violations_have_distinct_values_and_diagnostics() {
        fn check<T: Clone + Eq + fmt::Debug + fmt::Display>(values: &[T]) {
            for (index, value) in values.iter().enumerate() {
                assert_eq!(&value.clone(), value);
                for other in &values[..index] {
                    assert_ne!(value, other);
                    assert_ne!(value.to_string(), other.to_string());
                }
            }
        }
        check(&[
            IoOperation::InspectTarget,
            IoOperation::CreateDirectory,
            IoOperation::WriteFile,
        ]);
        check(&[
            ProjectPathViolation::MissingFileName,
            ProjectPathViolation::NotRelative,
            ProjectPathViolation::ParentTraversal,
            ProjectPathViolation::ControlCharacter,
        ]);
        check(&[
            WriteTargetViolation::SymbolicLink,
            WriteTargetViolation::ParentNotDirectory,
            WriteTargetViolation::TargetIsDirectory,
        ]);
    }
}
