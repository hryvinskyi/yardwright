//! Why a project keeps its look, is not deleted, or is not kept.

use thiserror::Error;

use yw_domain::project::{LookChangedMeanwhile, ProjectSlug};

/// Why what was asked of a project itself is not done.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProjectRefused {
    /// It looks otherwise than whoever changes it saw.
    #[error(transparent)]
    Look(#[from] LookChangedMeanwhile),
    /// The slug typed to delete it is not its own.
    #[error("this project is '{slug}'; type exactly that to delete it")]
    SlugDiffers {
        /// Its slug.
        slug: ProjectSlug,
    },
    /// Its time ran out and its erasing began, so there is no whole project left to keep.
    #[error("the project '{slug}' is being erased already, so it cannot be kept any more")]
    BeingErased {
        /// Its slug.
        slug: ProjectSlug,
    },
    /// It takes changes, and only a project that takes none is erased without waiting.
    #[error(
        "the project '{slug}' is in use: it neither moved to another server nor is to be deleted, so it is not erased at once"
    )]
    InUse {
        /// Its slug.
        slug: ProjectSlug,
    },
    /// An admin asked for another one on a server that leaves this to its operator.
    #[error("only the operator of this server makes projects on it")]
    LeftToOperator,
}

impl ProjectRefused {
    /// The cause in a stable `snake_case` form.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Look(_) => "project_changed_meanwhile",
            Self::SlugDiffers { .. } => "slug_differs",
            Self::BeingErased { .. } => "project_being_erased",
            Self::InUse { .. } => "project_in_use",
            Self::LeftToOperator => "forbidden",
        }
    }
}
