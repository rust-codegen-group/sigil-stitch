use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::import::{ImportAliasConflictResolver, ImportGroup};
use crate::lang::CodeLang;
use crate::spec::closed_sum_spec::{ClosedSumSpec, ValidatedClosedSum};
use crate::spec::emittable::Emittable;
use crate::spec::fun_spec::{FunSpec, ValidatedFunction};
use crate::spec::import_spec::ImportSpec;
use crate::spec::type_spec::{TypeSpec, ValidatedType};
use crate::type_name::TypeName;

mod file_render_plan;

#[cfg(test)]
mod storage_tests {
    use super::*;
    use crate::spec::closed_sum_case_spec::ClosedSumCaseSpec;
    use crate::spec::modifiers::TypeKind;

    fn sum() -> ClosedSumSpec {
        ClosedSumSpec::builder("Outcome")
            .add_case(ClosedSumCaseSpec::new("Ready").unwrap())
            .build()
            .unwrap()
    }

    #[test]
    fn first_class_and_extension_closed_sums_have_distinct_storage() {
        let file = FileSpec::builder("outcome.rs")
            .add_closed_sum(sum())
            .add_spec(sum())
            .build()
            .unwrap();
        assert!(
            matches!(&file.members[0], StoredFileMember::ClosedSum(s) if s.name() == "Outcome")
        );
        assert!(matches!(&file.members[1], StoredFileMember::Spec(_)));
    }

    #[test]
    fn public_members_preserve_their_storage_routes() {
        let block = || CodeBlock::of("code", ()).unwrap();
        let members = [
            FileMember::Code(block()),
            FileMember::RawContent("raw".into()),
            FileMember::RawContentWithImports {
                content: "Payload".into(),
                types: vec![TypeName::importable("model", "Payload")],
            },
            FileMember::Type(
                TypeSpec::builder("Record", TypeKind::Struct)
                    .build()
                    .unwrap(),
            ),
            FileMember::Fun(FunSpec::builder("run").build().unwrap()),
            FileMember::Spec(Box::new(sum())),
        ];
        let mut builder = FileSpec::builder("outcome.rs");
        for member in members {
            builder = builder.add_member(member);
        }
        let file = builder.build().unwrap();
        assert!(matches!(&file.members[0], StoredFileMember::Code(b) if !b.is_empty()));
        assert!(matches!(&file.members[1], StoredFileMember::RawContent(s) if s == "raw"));
        assert!(
            matches!(&file.members[2], StoredFileMember::RawContentWithImports { content, types } if content == "Payload" && types.len() == 1)
        );
        assert!(matches!(&file.members[3], StoredFileMember::Type(_)));
        assert!(matches!(&file.members[4], StoredFileMember::Fun(_)));
        assert!(matches!(&file.members[5], StoredFileMember::Spec(_)));
    }
}

/// A member of a file.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub enum FileMember {
    /// A CodeBlock (e.g., module-level statements, class declarations).
    Code(CodeBlock),
    /// Raw content string (escape hatch, no import tracking).
    RawContent(String),
    /// Raw content string with associated types for import tracking.
    ///
    /// Content is emitted verbatim; types are walked for import collection only.
    /// The caller is responsible for ensuring type names in the raw content match
    /// what the import resolver will emit.
    RawContentWithImports {
        /// The raw content to emit verbatim.
        content: String,
        /// Types to register for import collection.
        types: Vec<TypeName>,
    },
    /// A type declaration (struct, class, interface, trait, enum).
    Type(TypeSpec),
    /// A top-level function.
    Fun(FunSpec),
    /// A type-erased spec for custom or third-party spec types.
    ///
    /// Use [`FileSpecBuilder::add_spec`] to add these. Not serializable —
    /// this variant is skipped during serde round-trips.
    #[serde(skip)]
    Spec(Box<dyn Emittable>),
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
enum StoredFileMember {
    Code(CodeBlock),
    RawContent(String),
    RawContentWithImports {
        content: String,
        types: Vec<TypeName>,
    },
    Type(TypeSpec),
    Fun(FunSpec),
    ClosedSum(ClosedSumSpec),
    #[serde(skip)]
    Spec(Box<dyn Emittable>),
}

impl From<FileMember> for StoredFileMember {
    fn from(member: FileMember) -> Self {
        match member {
            FileMember::Code(block) => Self::Code(block),
            FileMember::RawContent(content) => Self::RawContent(content),
            FileMember::RawContentWithImports { content, types } => {
                Self::RawContentWithImports { content, types }
            }
            FileMember::Type(spec) => Self::Type(spec),
            FileMember::Fun(spec) => Self::Fun(spec),
            FileMember::Spec(spec) => Self::Spec(spec),
        }
    }
}

/// A complete source file with automatic import management.
///
/// `FileSpec` is the top-level orchestrator that combines code blocks, type
/// declarations, and functions into a rendered source file. It drives the
/// complete rendering pipeline: declarations are materialized, source trees are
/// rewritten and validated, type references are lowered, imports are collected
/// and resolved, and the prepared source is rendered.
///
/// # Examples
///
/// ```
/// use sigil_stitch::prelude::*;
/// use sigil_stitch::lang::typescript::TypeScript;
///
/// let user = TypeName::importable_type("./models", "User");
///
/// let mut cb = CodeBlock::builder();
/// cb.add_statement("const u: %T = getUser()", (user,));
/// let body = cb.build().unwrap();
///
/// let file = FileSpec::builder("user.ts")
///     .add_code(body)
///     .build().unwrap();
///
/// let output = file.render(80).unwrap();
/// // output contains: import type { User } from './models'
/// // output contains: const u: User = getUser();
/// ```
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct FileSpec {
    filename: String,
    header: Option<CodeBlock>,
    members: Vec<StoredFileMember>,
    explicit_imports: Vec<ImportSpec>,
    #[serde(skip)]
    lang: Option<Box<dyn CodeLang>>,
}

fn file_extension(filename: &str) -> Option<&str> {
    if filename.ends_with(['/', '\\']) {
        return None;
    }
    let basename = filename
        .rsplit_once(['/', '\\'])
        .map_or(filename, |(_, base)| base);
    let basename = match basename.as_bytes() {
        [drive, b':', ..] if drive.is_ascii_alphabetic() => &basename[2..],
        _ => basename,
    };
    if basename.is_empty() || basename == "." || basename == ".." {
        return None;
    }
    let (stem, ext) = basename.rsplit_once('.')?;
    if stem.is_empty() || ext.is_empty() {
        return None;
    }
    Some(ext)
}

impl FileSpec {
    /// Create a builder that auto-detects the language from the filename extension.
    ///
    /// If the extension is not recognized, [`build()`](FileSpecBuilder::build) will
    /// return an error. Use [`builder_with`](FileSpec::builder_with) for explicit
    /// language control or unsupported extensions.
    pub fn builder(filename: &str) -> FileSpecBuilder {
        let lang = file_extension(filename).and_then(crate::lang::lang_from_extension);
        FileSpecBuilder {
            filename: filename.to_string(),
            header: None,
            members: Vec::new(),
            explicit_imports: Vec::new(),
            lang,
        }
    }

    /// Create a builder with a specific language configuration.
    pub fn builder_with(filename: &str, lang: impl CodeLang) -> FileSpecBuilder {
        FileSpecBuilder {
            filename: filename.to_string(),
            header: None,
            members: Vec::new(),
            explicit_imports: Vec::new(),
            lang: Some(Box::new(lang)),
        }
    }

    /// Get the filename.
    pub fn filename(&self) -> &str {
        &self.filename
    }

    /// Set the language for this FileSpec.
    ///
    /// Required after deserialization, since the `lang` field is not serialized.
    /// Returns `self` for chaining.
    pub fn with_lang(mut self, lang: impl CodeLang) -> Self {
        self.lang = Some(Box::new(lang));
        self
    }

    /// Validate every spec member against the active language capabilities.
    ///
    /// Unknown external adapters inherit the permissive legacy capability
    /// profile, so this is strict only when the adapter declares a matrix.
    ///
    /// Validation is collected rather than fail-fast: every invalid type
    /// member is checked and all resulting errors are returned in one
    /// [`SigilStitchError::FileSpecValidation`]. A missing language is
    /// returned immediately as [`SigilStitchError::MissingLang`].
    pub fn validate(&self) -> Result<(), SigilStitchError> {
        self.validate_file().map(|_| ())
    }

    pub(crate) fn validate_file(&self) -> Result<ValidatedFile<'_>, SigilStitchError> {
        let lang: &dyn CodeLang =
            self.lang
                .as_deref()
                .ok_or_else(|| SigilStitchError::MissingLang {
                    filename: self.filename.clone(),
                })?;

        let mut errors = Vec::new();
        let mut members = Vec::with_capacity(self.members.len());
        for member in &self.members {
            match member {
                StoredFileMember::Code(block) => members.push(ValidatedMember::Code(block)),
                StoredFileMember::RawContent(content) => {
                    members.push(ValidatedMember::RawContent(content));
                }
                StoredFileMember::RawContentWithImports { content, types } => {
                    members.push(ValidatedMember::RawContentWithImports { content, types });
                }
                StoredFileMember::Type(spec) => {
                    if let Some(validated) = spec.validate_and_collect(lang, &mut errors) {
                        members.push(ValidatedMember::Type { spec, validated });
                    }
                }
                StoredFileMember::ClosedSum(spec) => {
                    if let Some(validated) = spec.validate_and_collect(lang, &mut errors) {
                        members.push(ValidatedMember::ClosedSum { spec, validated });
                    }
                }
                StoredFileMember::Fun(spec) => match spec.validate_top_level(lang) {
                    Ok(validated) => members.push(ValidatedMember::Fun(validated)),
                    Err(error) => errors.push(error),
                },
                StoredFileMember::Spec(spec) => {
                    crate::lang::validation::append_isolated(&mut errors, |hook_errors| {
                        spec.collect_validation_errors(lang, hook_errors);
                    });
                    members.push(ValidatedMember::Spec(spec.as_ref()));
                }
            }
        }

        if errors.is_empty() {
            debug_assert_eq!(members.len(), self.members.len());
            Ok(ValidatedFile {
                file: self,
                lang,
                members,
            })
        } else {
            let error_count = errors.len();
            Err(SigilStitchError::FileSpecValidation {
                filename: self.filename.clone(),
                error_count,
                errors,
            })
        }
    }

    /// Render the file with the selected language's default fallible alias policy.
    pub fn render(&self, width: usize) -> Result<String, SigilStitchError> {
        self.render_with_resolver(width, None)
    }

    /// Render the file with a borrowed import-alias conflict resolver.
    ///
    /// The resolver is an execution dependency and is never stored or
    /// serialized with this `FileSpec`.
    pub fn render_with_import_alias_resolver(
        &self,
        width: usize,
        resolver: &dyn ImportAliasConflictResolver,
    ) -> Result<String, SigilStitchError> {
        self.render_with_resolver(width, Some(resolver))
    }

    fn render_with_resolver(
        &self,
        width: usize,
        resolver: Option<&dyn ImportAliasConflictResolver>,
    ) -> Result<String, SigilStitchError> {
        self.validate_file()?.render_with_resolver(width, resolver)
    }
}

pub(crate) struct ValidatedFile<'a> {
    file: &'a FileSpec,
    lang: &'a dyn CodeLang,
    members: Vec<ValidatedMember<'a>>,
}

pub(crate) enum ValidatedMember<'a> {
    Code(&'a CodeBlock),
    RawContent(&'a str),
    RawContentWithImports {
        content: &'a str,
        types: &'a [TypeName],
    },
    Type {
        spec: &'a TypeSpec,
        validated: ValidatedType<'a>,
    },
    ClosedSum {
        spec: &'a ClosedSumSpec,
        validated: ValidatedClosedSum<'a>,
    },
    Fun(ValidatedFunction<'a>),
    Spec(&'a dyn Emittable),
}

impl<'a> ValidatedFile<'a> {
    pub(crate) fn filename(&self) -> &'a str {
        self.file.filename()
    }

    pub(super) fn into_parts(
        self,
    ) -> (
        Option<&'a CodeBlock>,
        &'a dyn CodeLang,
        Vec<ValidatedMember<'a>>,
    ) {
        (self.file.header.as_ref(), self.lang, self.members)
    }

    pub(crate) fn render_with_resolver(
        self,
        width: usize,
        resolver: Option<&dyn ImportAliasConflictResolver>,
    ) -> Result<String, SigilStitchError> {
        let file = self.file;
        let lang = self.lang;
        let plan = file_render_plan::FileRenderPlan::prepare(self)?;
        let import_refs = plan.collect_imports();

        let explicit_entries: Vec<_> = file
            .explicit_imports
            .iter()
            .cloned()
            .map(|spec| spec.into_entry())
            .collect();
        let imports = match resolver {
            Some(resolver) => {
                ImportGroup::try_resolve_with(&import_refs, explicit_entries, resolver)?
            }
            None => ImportGroup::try_resolve_with_default(
                &import_refs,
                explicit_entries,
                lang.default_import_alias_resolver(),
            )?,
        };
        lang.validate_resolved_imports(&imports)?;

        plan.render(lang, &imports, width)
    }
}

/// Builder for [`FileSpec`].
///
/// Use [`FileSpec::builder()`] to create. Add members with `add_code()`,
/// `add_type()`, `add_function()`, or `add_raw()`, then call `build()`.
#[derive(Debug)]
pub struct FileSpecBuilder {
    filename: String,
    header: Option<CodeBlock>,
    members: Vec<StoredFileMember>,
    explicit_imports: Vec<ImportSpec>,
    lang: Option<Box<dyn CodeLang>>,
}

impl FileSpecBuilder {
    /// Set a file header (e.g., license comment, package declaration).
    pub fn header(mut self, block: CodeBlock) -> Self {
        self.header = Some(block);
        self
    }

    /// Add a CodeBlock member.
    pub fn add_code(mut self, block: CodeBlock) -> Self {
        self.members.push(StoredFileMember::Code(block));
        self
    }

    /// Add raw content (no import tracking).
    pub fn add_raw(mut self, content: &str) -> Self {
        self.members
            .push(StoredFileMember::RawContent(content.to_string()));
        self
    }

    /// Add raw content with associated types for import tracking.
    ///
    /// The content is emitted verbatim (no substitution). The types are walked
    /// during import collection so the correct import statements are generated.
    pub fn add_raw_with_imports(mut self, content: &str, types: Vec<TypeName>) -> Self {
        self.members.push(StoredFileMember::RawContentWithImports {
            content: content.to_string(),
            types,
        });
        self
    }

    /// Add a generic member.
    pub fn add_member(mut self, member: FileMember) -> Self {
        self.members.push(member.into());
        self
    }

    /// Add a type declaration (struct, class, interface, trait, enum).
    pub fn add_type(mut self, spec: TypeSpec) -> Self {
        self.members.push(StoredFileMember::Type(spec));
        self
    }

    /// Add a first-class closed-sum declaration.
    pub fn add_closed_sum(mut self, spec: ClosedSumSpec) -> Self {
        self.members.push(StoredFileMember::ClosedSum(spec));
        self
    }

    /// Add a top-level function.
    pub fn add_function(mut self, spec: FunSpec) -> Self {
        self.members.push(StoredFileMember::Fun(spec));
        self
    }

    /// Add a custom spec that implements [`Emittable`].
    pub fn add_spec(mut self, spec: impl Emittable + 'static) -> Self {
        self.members.push(StoredFileMember::Spec(Box::new(spec)));
        self
    }

    /// Set the language configuration.
    pub fn lang(mut self, lang: impl CodeLang) -> Self {
        self.lang = Some(Box::new(lang));
        self
    }

    /// Add an explicit import (forced, aliased, side-effect, or wildcard).
    pub fn add_import(mut self, spec: ImportSpec) -> Self {
        self.explicit_imports.push(spec);
        self
    }

    /// Build the FileSpec.
    ///
    /// # Errors
    ///
    /// Returns [`SigilStitchError::EmptyName`] if `filename` is empty.
    /// Returns an error if no language was detected or configured.
    pub fn build(self) -> Result<FileSpec, SigilStitchError> {
        snafu::ensure!(
            !self.filename.is_empty(),
            crate::error::EmptyNameSnafu {
                builder: "FileSpecBuilder",
            }
        );
        let lang = self.lang.ok_or_else(|| {
            let message = match file_extension(&self.filename) {
                Some(ext) => format!(
                    "unrecognized file extension '.{ext}' in filename '{}'; \
                     use FileSpec::builder_with() to specify the language explicitly",
                    self.filename
                ),
                None => format!(
                    "no file extension in filename '{}'; \
                     use FileSpec::builder_with() to specify the language explicitly",
                    self.filename
                ),
            };
            SigilStitchError::Render {
                context: "FileSpecBuilder::build()".to_string(),
                message,
            }
        })?;
        Ok(FileSpec {
            filename: self.filename,
            header: self.header,
            members: self.members,
            explicit_imports: self.explicit_imports,
            lang: Some(lang),
        })
    }
}
