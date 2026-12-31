//! Which files of a checkout are asked about.

use serde::Serialize;
use yw_code_model::snapshot::{Layer, Revision};
use yw_code_store::ViewName;

/// Which files of a checkout are asked about.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    /// Those on the disk, new ones that Git does not ignore among them.
    #[default]
    Working,
    /// Those of the staging area.
    Staged,
    /// Those of a commit, by any name that Git has for it.
    Revision(String),
}

impl View {
    /// The view as a person reads it.
    pub fn words(&self) -> &str {
        match self {
            Self::Working => "the working tree",
            Self::Staged => "the staging area",
            Self::Revision(name) => name,
        }
    }
}

/// A view whose commit is settled, so that a branch that moves on during the work changes nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Fixed {
    Working,
    Staged,
    Revision(Revision),
}

impl Fixed {
    pub(crate) const fn layer(&self) -> Layer {
        match self {
            Self::Working => Layer::Working,
            Self::Staged => Layer::Staged,
            Self::Revision(_) => Layer::Revision,
        }
    }

    pub(crate) fn name(&self) -> ViewName {
        match self {
            Self::Working => ViewName::Working,
            Self::Staged => ViewName::Staged,
            Self::Revision(revision) => ViewName::Revision(revision.clone()),
        }
    }
}
