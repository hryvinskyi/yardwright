//! What a member asks of a published graph.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use yw_code_model::answer::{Answer, Continuation};
use yw_code_model::names::RelativePath;
use yw_code_model::place::Place;
use yw_code_model::snapshot::Revision;
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;

use crate::branches::DefaultBranch;

/// The longest part of an answer. An answer as it is sent is at most 256 KiB, and the texts and the
/// work of others come on top.
pub const MOST_BYTES: usize = 128 * 1024;

/// The state of a repository that a question is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum At {
    /// The default branch.
    Default,
    /// What a branch names now.
    Branch(BranchName),
    /// A revision that was published on a branch.
    Revision(Revision),
}

/// The other repositories that an answer goes on into: all that the caller reads, each at its default
/// branch but for those that stand here, which are read at the revision beside them.
pub type Across = BTreeMap<RepoId, Revision>;

/// A question in plain words about the definitions of a repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExploreAsk {
    /// The repository.
    pub repository: RepoId,
    /// Which state of it.
    pub at: At,
    /// The question.
    pub question: String,
    /// The other repositories; none to stay in this one.
    pub across: Option<Across>,
    /// How many steps links are followed.
    pub depth: u32,
    /// The most definitions of one part of the answer.
    pub limit: usize,
    /// How long one part of the answer is, in bytes, at most [`MOST_BYTES`]. What stands beside it and
    /// the texts come on top.
    pub bytes: usize,
    /// What the part before said to go on with.
    pub more: Option<Continuation>,
}

/// The question which type stands at a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeAsk {
    /// The repository.
    pub repository: RepoId,
    /// Which state of it.
    pub at: At,
    /// The file.
    pub path: RelativePath,
    /// The line and the column.
    pub place: Place,
}

/// The question what a branch changes and whom that reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImpactAsk {
    /// The repository.
    pub repository: RepoId,
    /// The branch.
    pub branch: BranchName,
    /// Which of the revisions published on this branch; none for the one that it names now.
    pub revision: Option<Revision>,
    /// The revision to compare with; none for the one that the branch was published with as its base.
    pub base: Option<Revision>,
    /// The other repositories; none to stay in this one.
    pub across: Option<Across>,
    /// How many steps links are followed.
    pub depth: u32,
    /// The most definitions of one part of the answer.
    pub limit: usize,
    /// How long one part of the answer is, in bytes, at most [`MOST_BYTES`]. What stands beside it and
    /// the texts come on top.
    pub bytes: usize,
    /// What the part before said to go on with.
    pub more: Option<Continuation>,
}

/// An answer from a published graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(bound(deserialize = "T: Deserialize<'de>"))]
pub struct TeamAnswer<T> {
    /// The default branch, with what says that it is this one, when the question named no state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<DefaultBranch>,
    /// The answer.
    pub answer: Answer<T>,
}
