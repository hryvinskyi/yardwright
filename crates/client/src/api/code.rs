//! The published code graphs of a project: what is published of each repository, how a publication
//! goes on, and what the published code answers.

use serde::{Deserialize, Serialize};

use yw_code_model::answer::{Answer, Continuation, Impact};
use yw_code_model::digest::Digest;
use yw_code_model::gaps::Gap;
use yw_code_model::publication::{
    Faults, Generation, Moment, Pointer, PublicationState, Refusal, Target,
};
use yw_code_model::snapshot::{Revision, Version};
use yw_domain::handle::Handle;
use yw_domain::ids::ItemId;
use yw_domain::paths::RepoPath;
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;

/// The repositories that the caller reads or publishes something of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeCatalogue {
    /// The repositories.
    pub repositories: Vec<CodeRepository>,
}

/// What is published of a repository. Whoever publishes and does not read it is told of the targets
/// that they may publish, and of these only where they stand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeRepository {
    /// The repository.
    pub repository: RepoId,
    /// Whether the caller reads its graph.
    pub readable: bool,
    /// Whether the settings let the server keep texts of its source.
    pub texts: bool,
    /// Its default branch.
    pub branch: DefaultBranch,
    /// What is published, target by target.
    pub targets: Vec<CodeTarget>,
    /// The publications that have not ended.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub publications: Vec<CodePublication>,
}

impl CodeRepository {
    /// What is published as this target.
    pub fn target(&self, target: &Target) -> Option<&CodeTarget> {
        self.targets.iter().find(|one| one.target == *target)
    }
}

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

/// A target with what is kept of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeTarget {
    /// The target.
    pub target: Target,
    /// Where it stands.
    pub pointer: Pointer,
    /// Its generations, the newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub generations: Vec<Generation>,
    /// The moves to these generations, the last first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<CodeMove>,
}

impl CodeTarget {
    /// The generation that the target stands at; none when the caller is told only where it stands.
    pub fn now(&self) -> Option<&Generation> {
        let number = self.pointer.generation;
        self.generations.iter().find(|one| one.number == number)
    }
}

/// One move of a target to a generation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeMove {
    /// Which move it was, counted from one.
    pub moved: u64,
    /// The generation it led to.
    pub generation: u64,
    /// Who moved it; none when nothing is known of them any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<Handle>,
    /// When.
    pub at: Moment,
    /// The revision that the target was at before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced: Option<Revision>,
    /// Whether the revision was put there although it does not come after that one.
    pub out_of_order: bool,
    /// Whether it went to a generation that was there already.
    pub back: bool,
}

/// A publication as its publisher and the readers of the repository see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodePublication {
    /// What its further steps name it by.
    pub id: Digest,
    /// Who publishes; none when nothing is known of them any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<Handle>,
    /// What is published.
    pub target: Target,
    /// The revision it is of.
    pub revision: Revision,
    /// How far it is.
    pub state: PublicationState,
    /// What was found when it was turned down.
    pub faults: Faults,
    /// When it was begun.
    pub begun: Moment,
    /// When its publisher last did something for it.
    pub touched: Moment,
}

/// Where a publication stands after the server worked on its check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PublishState {
    /// It is being checked. Asking again goes on with the check, or tells what it came to.
    Checking,
    /// It is published.
    Published {
        /// The number it got among the generations of its target.
        generation: u64,
        /// Where the target stands now.
        pointer: Pointer,
        /// Whether the same snapshot was published as this target before.
        was_there: bool,
    },
    /// It was turned down for good.
    Refused {
        /// Why.
        reason: Refusal,
        /// What is missing or does not hold.
        faults: Faults,
    },
}

/// A target that is to stand at an earlier generation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GoBackRequest {
    /// The target.
    pub target: Target,
    /// Where it stood when the caller looked.
    pub expected: Pointer,
    /// The generation it is to stand at.
    pub to: u64,
}

/// A question to the published code: what stands around a definition. Without a branch and a revision
/// the default branch answers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ExploreCode {
    /// The question.
    pub query: String,
    /// A published branch, at what it names now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<BranchName>,
    /// A commit that is published on a branch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<Revision>,
    /// How the answer goes on into other repositories: `all` reads each of them at its default branch,
    /// and `web@<commit>,docs@<commit>` does the same but reads these two at these commits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub across: Option<String>,
    /// How many steps are followed.
    pub depth: u32,
    /// The most definitions of one part of the answer.
    pub limit: usize,
    /// The most bytes of one part of the answer; without it as many as the server gives.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<usize>,
    /// What the part before said to go on with. Every other field is what it was then.
    #[serde(rename = "continue", skip_serializing_if = "Option::is_none")]
    pub more: Option<Continuation>,
}

/// A question to the published code: what a branch changes, and whom that reaches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImpactOfBranch {
    /// The branch.
    pub branch: BranchName,
    /// Which of the commits published on the branch; without it the one that it names now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<Revision>,
    /// The commit to compare with; without it the one at which the branch left the default branch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<Revision>,
    /// The other repositories, as in [`ExploreCode::across`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub across: Option<String>,
    /// How many steps are followed.
    pub depth: u32,
    /// The most definitions of one part of the answer.
    pub limit: usize,
    /// The most bytes of one part of the answer; without it as many as the server gives.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<usize>,
    /// What the part before said to go on with. Every other field is what it was then.
    #[serde(rename = "continue", skip_serializing_if = "Option::is_none")]
    pub more: Option<Continuation>,
}

/// A question to the published code: which type stands at a place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TypeInCode {
    /// The place, as `path:line:column`.
    pub at: String,
    /// A published branch, at what it names now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<BranchName>,
    /// A commit that is published on a branch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<Revision>,
}

/// An answer from published code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(bound(deserialize = "T: Deserialize<'de>"))]
pub struct TeamAnswer<T> {
    /// The default branch, with what says that it is this one, when the question named no state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<DefaultBranch>,
    /// The answer.
    pub answer: Answer<T>,
}

/// What a published branch changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchImpact {
    /// The branch.
    pub branch: BranchName,
    /// The state of the branch.
    pub actual: Version,
    /// What it is compared with.
    pub before: BeforeBranch,
    /// What changed and who depends on it; none when there is nothing to compare with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub impact: Option<Answer<Impact>>,
    /// The work of others on the same places; none when there is nothing to compare with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related: Option<RelatedWork>,
}

/// The state that a branch is compared with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum BeforeBranch {
    /// It is published.
    Compared {
        /// The state.
        version: Version,
    },
    /// It is not published.
    Missing(MissingBase),
    /// The branch is the default one, which left no other, and the question named no base.
    DefaultBranch,
}

/// The state that has to be published before a branch can be compared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissingBase {
    /// The revision; none when the branch was published without saying where it left its base.
    #[serde(default)]
    pub revision: Option<Revision>,
    /// What is not known.
    pub gap: Gap,
    /// The command that publishes the branch with its base; none when the caller chose the base, or a
    /// state that the branch does not name any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

/// The live claims that work on the places which an answer names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelatedWork {
    /// The items, by their numbers.
    pub items: Vec<RelatedBranch>,
    /// How many more there are.
    pub left_out: u64,
    /// How many live claims have a branch of which it is not known, or not whole, what it changes.
    pub not_compared: u64,
}

/// A live claim whose branch meets the one that was asked about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelatedBranch {
    /// The item.
    pub item: ItemId,
    /// The branch of its claim.
    pub branch: BranchName,
    /// The repository of the branch; none when the caller does not read its graph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<RepoId>,
    /// Where the two meet.
    pub shared: Vec<SharedPlace>,
    /// In how many more places they do.
    pub more_shared: u64,
}

/// A place where two branches meet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedPlace {
    /// Why it counts.
    pub ground: SharedGround,
    /// The file of the branch that was asked about, or of a user of what it changes.
    pub path: RepoPath,
}

/// Why two branches have to do with each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SharedGround {
    /// The other branch changes a file that this one changes.
    Declaration,
    /// The other branch changes a file that uses what this one changes.
    Consumer,
    /// This branch changes a path of a declared contract, and the other one changes the contract too
    /// or work that relies on it.
    Contract,
    /// A ground this version does not know.
    #[serde(other)]
    Other,
}

impl SharedGround {
    /// The ground as a person reads it, before the path.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Declaration => "changes the same file",
            Self::Consumer => "changes a file that uses this",
            Self::Contract => "changes the same contract, or relies on it",
            Self::Other => "for a reason this version has no words for",
        }
    }
}
