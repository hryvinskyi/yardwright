//! The branch that a question is about when it names none.

use serde::{Deserialize, Serialize};

use yw_domain::radar::BranchName;

/// The default branch of a repository, with what says that it is this one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefaultBranch {
    /// Its name.
    pub name: BranchName,
    /// What says so.
    pub ground: BranchGround,
}

/// What says which branch is the default one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BranchGround {
    /// The settings of the project.
    Settings,
    /// The forge that the repository is tracked on.
    Forge,
    /// Nothing: neither of the two names one, so the usual name is taken. A ground this version does
    /// not know is read as this one.
    #[serde(other)]
    Assumed,
}
