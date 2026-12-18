//! Multi-file project specification.
//!
//! `ProjectSpec` orchestrates rendering multiple `FileSpec`s as a unit,
//! returning an in-memory collection of rendered files or writing them
//! to the filesystem. It validates cross-file invariants (e.g. no duplicate
//! filenames) at build time and aggregates every file's model-validation
//! failure before rendering begins.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::error::SigilStitchError;
use crate::import::ImportAliasConflictResolver;
use crate::spec::file_spec::{FileSpec, ValidatedFile};

/// A rendered file produced by [`ProjectSpec::render()`]: path and content pair.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RenderedFile {
    /// The file path (as provided to `FileSpec::builder`).
    pub path: String,
    /// The rendered file content.
    pub content: String,
}

/// A multi-file project that renders all files as a unit.
///
/// `ProjectSpec` orchestrates rendering multiple [`FileSpec`]s, returning an
/// in-memory collection of [`RenderedFile`]s or writing them to the filesystem.
/// Each file resolves imports independently. Cross-file invariants — such as
/// unique filenames — are validated at build time. Model validation covers the
/// complete file sequence before any file is rendered.
///
/// # Examples
///
/// ```
/// use sigil_stitch::prelude::*;
/// use sigil_stitch::lang::typescript::TypeScript;
///
/// let models = FileSpec::builder("src/models.ts")
///     .add_type(TypeSpec::builder("User", TypeKind::Interface).build().unwrap())
///     .build().unwrap();
///
/// let index = FileSpec::builder("src/index.ts")
///     .add_code(CodeBlock::of("export {}", ()).unwrap())
///     .build().unwrap();
///
/// let project = ProjectSpec::builder()
///     .add_file(models)
///     .add_file(index)
///     .build().unwrap();
///
/// let rendered = project.render(80).unwrap();
/// assert_eq!(rendered.len(), 2);
/// ```
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct ProjectSpec {
    pub(crate) files: Vec<FileSpec>,
}

impl ProjectSpec {
    /// Create a new builder for a project specification.
    pub fn builder() -> ProjectSpecBuilder {
        ProjectSpecBuilder { files: Vec::new() }
    }

    /// Validate every file in the project.
    ///
    /// Validation is collected rather than fail-fast: every file is checked
    /// in project order, and each invalid file contributes its complete
    /// [`FileSpec::validate()`] failure to one
    /// [`SigilStitchError::ProjectSpecValidation`].
    pub fn validate(&self) -> Result<(), SigilStitchError> {
        self.validate_files().map(|_| ())
    }

    fn validate_files(&self) -> Result<Vec<ValidatedFile<'_>>, SigilStitchError> {
        let mut validated = Vec::with_capacity(self.files.len());
        let mut errors = Vec::new();
        for file in &self.files {
            match file.validate_file() {
                Ok(file) => validated.push(file),
                Err(error) => errors.push(error),
            }
        }

        if errors.is_empty() {
            Ok(validated)
        } else {
            let invalid_file_count = errors.len();
            Err(SigilStitchError::ProjectSpecValidation {
                invalid_file_count,
                errors,
            })
        }
    }

    /// Render all files and return their paths and contents.
    ///
    /// The complete project is validated before any file is rendered. Each
    /// file then resolves imports independently, and file ordering is
    /// preserved. Post-validation render failures remain fail-fast.
    pub fn render(&self, width: usize) -> Result<Vec<RenderedFile>, SigilStitchError> {
        self.render_with_resolver(width, None)
    }

    /// Render every file with one borrowed per-execution alias policy.
    pub fn render_with_import_alias_resolver(
        &self,
        width: usize,
        resolver: &dyn ImportAliasConflictResolver,
    ) -> Result<Vec<RenderedFile>, SigilStitchError> {
        self.render_with_resolver(width, Some(resolver))
    }

    fn render_with_resolver(
        &self,
        width: usize,
        resolver: Option<&dyn ImportAliasConflictResolver>,
    ) -> Result<Vec<RenderedFile>, SigilStitchError> {
        let validated_files = self.validate_files()?;

        let mut rendered = Vec::with_capacity(validated_files.len());
        for file in validated_files {
            let path = file.filename().to_string();
            let content = file.render_with_resolver(width, resolver)?;
            rendered.push(RenderedFile { path, content });
        }
        Ok(rendered)
    }

    /// Render all files and write them to `base_dir`.
    ///
    /// Creates parent directories as needed. Returns the list of written paths.
    pub fn write_to(
        &self,
        base_dir: &std::path::Path,
        width: usize,
    ) -> Result<Vec<std::path::PathBuf>, SigilStitchError> {
        let rendered = self.render(width)?;
        write_rendered_files(base_dir, &rendered)
    }

    /// Render with a borrowed alias policy, then write only after every file succeeds.
    pub fn write_to_with_import_alias_resolver(
        &self,
        base_dir: &std::path::Path,
        width: usize,
        resolver: &dyn ImportAliasConflictResolver,
    ) -> Result<Vec<std::path::PathBuf>, SigilStitchError> {
        let rendered = self.render_with_import_alias_resolver(width, resolver)?;
        write_rendered_files(base_dir, &rendered)
    }
}

struct NormalizedProjectPath {
    segments: Vec<String>,
    canonical: String,
}

impl NormalizedProjectPath {
    fn relative_path(&self) -> PathBuf {
        self.segments.iter().collect()
    }
}

fn has_windows_drive_prefix(segment: &str) -> bool {
    let bytes = segment.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn normalize_project_path(raw: &str) -> Result<NormalizedProjectPath, String> {
    if raw.is_empty() {
        return Err("project file path must not be empty".to_string());
    }
    if raw.chars().any(char::is_control) {
        return Err(format!(
            "project file path {raw:?} must not contain control characters"
        ));
    }
    if raw.starts_with(['/', '\\']) {
        return Err(format!("project file path {raw:?} must be relative"));
    }
    if raw.ends_with(['/', '\\']) {
        return Err(format!(
            "project file path {raw:?} must not end with a directory separator"
        ));
    }

    let mut segments = Vec::new();
    let mut last_was_dot = false;
    for segment in raw.split(['/', '\\']) {
        match segment {
            "" => {
                last_was_dot = false;
            }
            "." => {
                last_was_dot = true;
            }
            ".." => {
                return Err(format!(
                    "project file path {raw:?} must not contain '..' segments"
                ));
            }
            _ => {
                if has_windows_drive_prefix(segment) {
                    return Err(format!("project file path {raw:?} must be relative"));
                }
                last_was_dot = false;
                segments.push(segment.to_string());
            }
        }
    }

    if segments.is_empty() || last_was_dot {
        return Err(format!("project file path {raw:?} must name a file"));
    }

    let canonical = segments.join("/");
    Ok(NormalizedProjectPath {
        segments,
        canonical,
    })
}

fn validate_project_paths<'a>(
    paths: impl IntoIterator<Item = &'a str>,
    make_path_error: impl Fn(String) -> SigilStitchError,
) -> Result<Vec<NormalizedProjectPath>, SigilStitchError> {
    let mut normalized = Vec::new();
    let mut counts: Vec<(String, usize)> = Vec::new();
    let mut index_by_canonical: HashMap<String, usize> = HashMap::new();

    for raw in paths {
        let path = normalize_project_path(raw).map_err(&make_path_error)?;
        if let Some(&slot) = index_by_canonical.get(&path.canonical) {
            counts[slot].1 += 1;
        } else {
            let slot = counts.len();
            index_by_canonical.insert(path.canonical.clone(), slot);
            counts.push((path.canonical.clone(), 1));
        }
        normalized.push(path);
    }

    if let Some((canonical, count)) = counts.into_iter().find(|(_, count)| *count > 1) {
        return Err(SigilStitchError::DuplicateFileName {
            filename: canonical,
            count,
        });
    }

    let file_set: HashSet<&str> = normalized.iter().map(|p| p.canonical.as_str()).collect();
    for path in &normalized {
        if path.segments.len() > 1 {
            let mut prefix = String::new();
            for segment in &path.segments[..path.segments.len() - 1] {
                if !prefix.is_empty() {
                    prefix.push('/');
                }
                prefix.push_str(segment);
                if file_set.contains(prefix.as_str()) {
                    return Err(make_path_error(format!(
                        "project file path {:?} conflicts with directory prefix of {:?}",
                        prefix, path.canonical
                    )));
                }
            }
        }
    }

    Ok(normalized)
}

fn check_target_path_ready(
    base_dir: &Path,
    normalized: &NormalizedProjectPath,
) -> Result<(), SigilStitchError> {
    let mut current = base_dir.to_path_buf();
    let last_index = normalized.segments.len() - 1;
    for (index, segment) in normalized.segments.iter().enumerate() {
        current.push(segment);
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) => {
                let file_type = metadata.file_type();
                if file_type.is_symlink() {
                    return Err(SigilStitchError::Io {
                        source: std::io::Error::new(
                            std::io::ErrorKind::InvalidInput,
                            format!(
                                "refusing to write through symbolic link at {}",
                                current.display()
                            ),
                        ),
                        context: format!("validating target path {}", normalized.canonical),
                    });
                }
                if index < last_index && !file_type.is_dir() {
                    return Err(SigilStitchError::Io {
                        source: std::io::Error::new(
                            std::io::ErrorKind::AlreadyExists,
                            format!(
                                "cannot create directory under non-directory {}",
                                current.display()
                            ),
                        ),
                        context: format!("validating target path {}", normalized.canonical),
                    });
                }
                if index == last_index && file_type.is_dir() {
                    return Err(SigilStitchError::Io {
                        source: std::io::Error::new(
                            std::io::ErrorKind::IsADirectory,
                            format!(
                                "cannot overwrite directory {} with generated file",
                                current.display()
                            ),
                        ),
                        context: format!("validating target path {}", normalized.canonical),
                    });
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(source) => {
                return Err(SigilStitchError::Io {
                    source,
                    context: format!("inspecting target path {}", normalized.canonical),
                });
            }
        }
    }
    Ok(())
}

fn write_rendered_files(
    base_dir: &Path,
    rendered: &[RenderedFile],
) -> Result<Vec<PathBuf>, SigilStitchError> {
    let normalized_paths =
        validate_project_paths(rendered.iter().map(|file| file.path.as_str()), |message| {
            SigilStitchError::Io {
                source: std::io::Error::new(std::io::ErrorKind::InvalidInput, message),
                context: "validating project file paths".to_string(),
            }
        })?;

    for normalized in &normalized_paths {
        check_target_path_ready(base_dir, normalized)?;
    }

    let mut written = Vec::with_capacity(rendered.len());
    for (file, normalized) in rendered.iter().zip(normalized_paths.iter()) {
        let full_path = base_dir.join(normalized.relative_path());
        if let Some(parent) = full_path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| SigilStitchError::Io {
                source,
                context: format!("creating directory for {}", file.path),
            })?;
        }
        std::fs::write(&full_path, &file.content).map_err(|source| SigilStitchError::Io {
            source,
            context: format!("writing file {}", file.path),
        })?;
        written.push(full_path);
    }
    Ok(written)
}

/// Builder for [`ProjectSpec`].
#[derive(Debug)]
pub struct ProjectSpecBuilder {
    files: Vec<FileSpec>,
}

impl ProjectSpecBuilder {
    /// Add a file to the project.
    pub fn add_file(mut self, file: FileSpec) -> Self {
        self.files.push(file);
        self
    }

    /// Build the [`ProjectSpec`].
    ///
    /// # Errors
    ///
    /// Returns [`SigilStitchError::DuplicateFileName`] if any two files
    /// share the same normalized relative path, or [`SigilStitchError::Render`]
    /// if a file path is absolute, contains a drive prefix, `..`, or control
    /// characters, is empty/directory-only, or collides with another file's
    /// parent directory.
    pub fn build(self) -> Result<ProjectSpec, SigilStitchError> {
        validate_project_paths(self.files.iter().map(FileSpec::filename), |message| {
            SigilStitchError::Render {
                context: "ProjectSpecBuilder::build()".to_string(),
                message,
            }
        })?;
        Ok(ProjectSpec { files: self.files })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempPathGuard(PathBuf);

    impl Drop for TempPathGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn write_rendered_files_rejects_unsafe_paths_before_creating_base_dir() {
        let guard = TempPathGuard(
            std::env::temp_dir().join(format!("sigil_stitch_write_guard_{}", std::process::id())),
        );
        let _ = std::fs::remove_dir_all(&guard.0);

        let rendered = vec![
            RenderedFile {
                path: "ok.ts".to_string(),
                content: "export const ok = 1;\n".to_string(),
            },
            RenderedFile {
                path: "../escape.ts".to_string(),
                content: "export const bad = 2;\n".to_string(),
            },
        ];

        let error = write_rendered_files(&guard.0, &rendered).unwrap_err();
        assert!(
            matches!(
                error,
                SigilStitchError::Io { ref source, .. }
                    if source.kind() == std::io::ErrorKind::InvalidInput
                        && source.to_string().contains("..")
            ),
            "{error:?}"
        );
        assert!(!guard.0.exists());

        let empty_path = vec![RenderedFile {
            path: String::new(),
            content: String::new(),
        }];
        let empty_error = write_rendered_files(&guard.0, &empty_path).unwrap_err();
        assert!(
            matches!(
                empty_error,
                SigilStitchError::Io { ref source, .. }
                    if source.kind() == std::io::ErrorKind::InvalidInput
                        && source.to_string().contains("must not be empty")
            ),
            "{empty_error:?}"
        );
        assert!(!guard.0.exists());
    }

    #[test]
    fn write_rendered_files_handles_existing_dirs_file_overwrites_and_non_dir_base() {
        let dir_guard = TempPathGuard(std::env::temp_dir().join(format!(
            "sigil_stitch_write_existing_{}",
            std::process::id()
        )));
        let _ = std::fs::remove_dir_all(&dir_guard.0);
        std::fs::create_dir_all(dir_guard.0.join("src")).unwrap();
        std::fs::write(dir_guard.0.join("src/index.ts"), "old").unwrap();

        let written = write_rendered_files(
            &dir_guard.0,
            &[RenderedFile {
                path: "src/index.ts".to_string(),
                content: "new\n".to_string(),
            }],
        )
        .unwrap();
        assert_eq!(written, vec![dir_guard.0.join("src/index.ts")]);
        assert_eq!(
            std::fs::read_to_string(dir_guard.0.join("src/index.ts")).unwrap(),
            "new\n"
        );

        let file_base = TempPathGuard(
            std::env::temp_dir().join(format!("sigil_stitch_file_base_{}", std::process::id())),
        );
        let _ = std::fs::remove_file(&file_base.0);
        std::fs::write(&file_base.0, "not a directory").unwrap();

        let error = write_rendered_files(
            &file_base.0,
            &[RenderedFile {
                path: "index.ts".to_string(),
                content: "x\n".to_string(),
            }],
        )
        .unwrap_err();
        assert!(
            matches!(
                error,
                SigilStitchError::Io { ref context, .. }
                    if context.contains("inspecting target path")
            ),
            "{error:?}"
        );
    }
}
