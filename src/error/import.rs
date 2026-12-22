use std::fmt;

use snafu::Snafu;

use crate::import::{ImportAliasAssignment, ImportAliasClaimId, ImportAliasRejection, ImportEntry};

/// Why a module path cannot be used by an import or type reference.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ModulePathViolation {
    /// No path was supplied.
    Empty,
    /// The path contains a character that can disrupt import syntax.
    InvalidCharacter {
        /// First disallowed character.
        character: char,
        /// Byte offset of the character in the original UTF-8 path.
        offset: usize,
    },
}

impl fmt::Display for ModulePathViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("module path cannot be empty"),
            Self::InvalidCharacter { character, offset } => {
                write!(f, "invalid character {character:?} at byte {offset}")
            }
        }
    }
}

/// Which input to import resolution supplied invalid text.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ImportTextRole {
    /// Symbol named by an explicit import.
    ExplicitName,
    /// Exact alias required by an explicit import.
    ExplicitBinding {
        /// Original imported symbol.
        name: String,
    },
    /// Symbol collected from a prepared type reference.
    ImportedName,
    /// Alias requested by a collected type reference.
    PreferredAlias {
        /// Original imported symbol.
        name: String,
    },
}

impl fmt::Display for ImportTextRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ExplicitName => f.write_str("explicit import name"),
            Self::ExplicitBinding { name } => write!(f, "explicit local binding for {name:?}"),
            Self::ImportedName => f.write_str("imported name"),
            Self::PreferredAlias { name } => write!(f, "preferred import alias for {name:?}"),
        }
    }
}

/// Failures during import validation and alias resolution.
#[derive(Debug, Clone, PartialEq, Eq, Snafu)]
#[snafu(visibility(pub(crate)))]
#[non_exhaustive]
pub enum ImportError {
    /// Module path validation failure.
    #[snafu(display("invalid module path: {violation} ({path:?})"))]
    InvalidModulePath {
        /// The complete path supplied by the caller.
        path: String,
        /// First violation detected in the path.
        violation: ModulePathViolation,
    },

    /// An explicit entry requests two mutually exclusive forms.
    #[snafu(display("import from {:?} cannot be both side-effect and wildcard", entry.module))]
    ConflictingImportForms {
        /// The entry with both forms set.
        entry: ImportEntry,
    },

    /// A side-effect or wildcard import carries named-import metadata.
    #[snafu(display("side-effect and wildcard imports from {:?} cannot carry a name, alias, or type-only marker", entry.module))]
    UnexpectedImportBinding {
        /// The entry with incompatible binding information.
        entry: ImportEntry,
    },

    /// A name or alias was invalid before conflict resolution.
    #[snafu(display("{role} from {module:?} must be non-blank and control-free, got {value:?}"))]
    InvalidImportText {
        /// Module of the requested symbol.
        module: String,
        /// Position of the invalid text in the request.
        role: ImportTextRole,
        /// Original name or alias.
        value: String,
    },

    /// Import claims contain an alias conflict with no valid assignment.
    #[snafu(display("import alias conflict for {requested_name:?}: {reason}"))]
    ImportAliasConflict {
        /// Requested local binding shared by the conflicting claims.
        requested_name: String,
        /// Why the conflict cannot be resolved.
        reason: String,
    },

    /// A caller-provided import alias resolver rejected the complete conflict set.
    #[snafu(display("import alias resolver rejected the conflict set: {}", rejection.message()))]
    ImportAliasResolverRejected {
        /// Rejection supplied by the resolver, not a malformed assignment.
        rejection: ImportAliasRejection,
    },

    /// The assigned claim does not belong to this conflict set.
    #[snafu(display("assignment of {:?} refers to unknown claim {:?}", assignment.local_name(), assignment.claim_id()))]
    UnknownAliasClaim {
        /// The unsolicited assignment.
        assignment: ImportAliasAssignment,
    },

    /// Multiple assignments were supplied for one claim.
    #[snafu(display(
        "claim {claim_id:?} was assigned more than once: {first_name:?}, {second_name:?}"
    ))]
    DuplicateAliasAssignment {
        /// Claim assigned twice.
        claim_id: ImportAliasClaimId,
        /// First local binding supplied.
        first_name: String,
        /// Repeated assignment, even if identical to the first.
        second_name: String,
    },

    /// The resolver omitted one or more required assignments.
    #[snafu(display("resolver did not assign every conflicting claim; missing {claim_ids:?}"))]
    MissingAliasAssignments {
        /// Unassigned claims in encounter order.
        claim_ids: Vec<ImportAliasClaimId>,
    },

    /// An assigned local name was blank or contained a control or line separator.
    #[snafu(display("resolved import binding {:?} for {:?} must be non-blank and control-free", assignment.local_name(), assignment.claim_id()))]
    InvalidAliasBinding {
        /// The assignment with the invalid local name.
        assignment: ImportAliasAssignment,
    },

    /// A resolver attempted to rename an exact binding.
    #[snafu(display("exact claim {:?} changed its requested binding from {requested_name:?} to {:?}", assignment.claim_id(), assignment.local_name()))]
    ExactAliasChanged {
        /// Name required by the explicit import.
        requested_name: String,
        /// Assignment that changed the binding.
        assignment: ImportAliasAssignment,
    },

    /// Two distinct imports ended up with the same local name.
    #[snafu(display(
        "claims {first_claim:?} and {second_claim:?} resolve to the same local binding {local_name:?}"
    ))]
    DuplicateLocalBinding {
        /// Earlier import in encounter order, possibly a reserved binding.
        first_claim: ImportAliasClaimId,
        /// Later import in encounter order.
        second_claim: ImportAliasClaimId,
        /// Name shared by both imports.
        local_name: String,
    },

    /// A target language rejected an otherwise complete resolved import group.
    #[snafu(display("language {language:?} rejected resolved imports: {reason}"))]
    InvalidResolvedImports {
        /// Language file extension.
        language: String,
        /// Target-local rejection reason.
        reason: String,
    },
}
