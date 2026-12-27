//! Holds: typed reasons an item is not ready, and the facts that lift them.

use std::fmt;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::ItemStatus;
use super::error::ItemError;
use super::values::{ChangeReason, Environment, HoldText};
use crate::commit::CommitSha;
use crate::ids::{HoldId, ItemId, MemberId};
use crate::repo::RepoId;
use crate::review::PrRef;

/// A point another item's work reaches that a hold waits for.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum ItemMilestone {
    /// Its pull request is merged.
    Merged,
    /// Its work is deployed to the environment.
    Deployed(Environment),
}

impl ItemMilestone {
    /// Parses `merged` or `deployed:<environment>`.
    ///
    /// # Errors
    /// [`ItemError::Milestone`] for any other text.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        if text == "merged" {
            return Ok(Self::Merged);
        }
        text.strip_prefix("deployed:")
            .and_then(|environment| Environment::parse(environment).ok())
            .map(Self::Deployed)
            .ok_or(ItemError::Milestone)
    }
}

impl fmt::Display for ItemMilestone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Merged => f.write_str("merged"),
            Self::Deployed(environment) => write!(f, "deployed:{environment}"),
        }
    }
}

impl TryFrom<String> for ItemMilestone {
    type Error = ItemError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<ItemMilestone> for String {
    fn from(value: ItemMilestone) -> Self {
        value.to_string()
    }
}

/// How far a member asks another item's work to get before this one is ready: `done`, `merged`
/// or `deployed:<environment>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reaches {
    /// The item is done.
    Done,
    /// The item reaches a milestone a hold waits for.
    Milestone(ItemMilestone),
}

impl Reaches {
    /// Parses `done`, `merged` or `deployed:<environment>`.
    ///
    /// # Errors
    /// [`ItemError::Milestone`] for any other text.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        if text == "done" {
            Ok(Self::Done)
        } else {
            ItemMilestone::parse(text).map(Self::Milestone)
        }
    }
}

/// How an item waits for another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitFor {
    /// A dependency: the item is blocked by the other until that one is done.
    Dependency {
        /// The item waited for.
        blocked_by: ItemId,
    },
    /// A hold, lifted when the other item reaches its milestone.
    Hold(HoldKind),
}

/// How an item waits until `other` reaches a point. Waiting until it is done is what a dependency
/// means, so that becomes a dependency and never a hold; a merge or a deployment becomes a hold.
pub fn wait_for(other: ItemId, reaches: Reaches) -> WaitFor {
    match reaches {
        Reaches::Done => WaitFor::Dependency { blocked_by: other },
        Reaches::Milestone(reaches) => WaitFor::Hold(HoldKind::UntilItem(UntilItem {
            item: other,
            reaches,
        })),
    }
}

/// What a deployment carries, worked out before the item is changed: the code that knows a
/// repository's history answers it, and nothing here calls out to ask.
pub trait DeploymentContents {
    /// Whether the deployed commit contains `commit`.
    fn contains(&self, commit: &CommitSha) -> bool;

    /// Whether the deployment carries the merged work of `item`.
    fn reached(&self, item: ItemId) -> bool;
}

/// Something that happened which may lift holds.
#[derive(Clone)]
pub enum Fact<'a> {
    /// An item was completed.
    ItemCompleted {
        /// The item.
        item: ItemId,
    },
    /// A pull request of an item was merged.
    PrMerged {
        /// The item.
        item: ItemId,
        /// The pull request.
        pr: PrRef,
    },
    /// An item was dropped, so its work will reach no point any more.
    ItemDropped {
        /// The item.
        item: ItemId,
    },
    /// A repository was deployed to an environment.
    Deployed {
        /// The repository.
        repo: RepoId,
        /// The environment.
        environment: Environment,
        /// The commit deployed.
        commit: CommitSha,
        /// What the deployment carries.
        contents: &'a dyn DeploymentContents,
    },
}

impl Fact<'_> {
    /// The fact, as the reason a hold it lifted gives.
    pub fn reason(&self) -> LiftReason {
        match self {
            Self::ItemCompleted { item } => LiftReason::ItemCompleted { item: *item },
            Self::PrMerged { item, pr } => LiftReason::PrMerged {
                item: *item,
                pr: pr.clone(),
            },
            Self::ItemDropped { item } => LiftReason::ItemDropped { item: *item },
            Self::Deployed {
                repo,
                environment,
                commit,
                ..
            } => LiftReason::Deployed {
                repo: repo.clone(),
                environment: environment.clone(),
                commit: commit.clone(),
            },
        }
    }
}

/// Why a hold was lifted: a member lifted it, or a fact met it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cause", rename_all = "snake_case")]
pub enum LiftReason {
    /// A member lifted it.
    Member {
        /// Why.
        reason: ChangeReason,
    },
    /// The item it waited for was completed.
    ItemCompleted {
        /// That item.
        item: ItemId,
    },
    /// A pull request of the item it waited for was merged.
    PrMerged {
        /// That item.
        item: ItemId,
        /// The pull request.
        pr: PrRef,
    },
    /// The item it waited for was dropped, so it will never get there.
    ItemDropped {
        /// That item.
        item: ItemId,
    },
    /// A deployment carried what it waited for.
    Deployed {
        /// The repository.
        repo: RepoId,
        /// The environment.
        environment: Environment,
        /// The commit deployed.
        commit: CommitSha,
    },
}

/// Whether a fact lifts a hold of one kind; each kind answers for itself.
pub trait Lifts {
    /// Whether `fact` lifts the hold.
    fn lifted_by(&self, fact: &Fact<'_>) -> bool;

    /// The item the hold waits for, when it waits for one.
    fn waits_for(&self) -> Option<ItemId> {
        None
    }
}

/// A hold until another item reaches a milestone.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct UntilItem {
    /// The item waited for.
    pub item: ItemId,
    /// How far its work gets.
    pub reaches: ItemMilestone,
}

impl UntilItem {
    /// Whether the item waited for already got as far as the hold asks, given its status and the
    /// pull requests of it reported merged: a fact that lifts the hold has happened already, so
    /// none still to come would. It is the rule of [`Lifts::lifted_by`] applied to what the item's
    /// state shows: a drop meets every milestone, and a completion or a merge meets a merge.
    pub fn already_met(&self, status: ItemStatus, merged: &[PrRef]) -> bool {
        let item = self.item;
        let by_status = match status {
            ItemStatus::Done => Some(Fact::ItemCompleted { item }),
            ItemStatus::Dropped => Some(Fact::ItemDropped { item }),
            ItemStatus::Open | ItemStatus::Claimed => None,
        };
        by_status
            .into_iter()
            .chain(merged.iter().map(|pr| Fact::PrMerged {
                item,
                pr: pr.clone(),
            }))
            .any(|fact| self.lifted_by(&fact))
    }
}

impl Lifts for UntilItem {
    fn waits_for(&self) -> Option<ItemId> {
        Some(self.item)
    }

    /// A merge waited for is met by a merge of the item's pull request, or by the item's
    /// completion, after which no merge of its work is still to come; a deployment waited for is
    /// met by a deployment to that environment that carries the item's work. The item's drop
    /// meets either, since its work will get no further.
    fn lifted_by(&self, fact: &Fact<'_>) -> bool {
        match (&self.reaches, fact) {
            (ItemMilestone::Merged, Fact::PrMerged { item, .. } | Fact::ItemCompleted { item })
            | (_, Fact::ItemDropped { item }) => *item == self.item,
            (
                ItemMilestone::Deployed(waited),
                Fact::Deployed {
                    environment,
                    contents,
                    ..
                },
            ) => environment == waited && contents.reached(self.item),
            (ItemMilestone::Merged, Fact::Deployed { .. })
            | (ItemMilestone::Deployed(_), Fact::PrMerged { .. } | Fact::ItemCompleted { .. }) => {
                false
            }
        }
    }
}

/// A hold until a commit of a repository is deployed to an environment.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct UntilCommit {
    /// The repository.
    pub repo: RepoId,
    /// The commit.
    pub commit: CommitSha,
    /// The environment.
    pub environment: Environment,
}

impl Lifts for UntilCommit {
    /// Met by a deployment of the repository to the environment whose commit contains it.
    fn lifted_by(&self, fact: &Fact<'_>) -> bool {
        match fact {
            Fact::Deployed {
                repo,
                environment,
                contents,
                ..
            } => {
                *repo == self.repo
                    && *environment == self.environment
                    && contents.contains(&self.commit)
            }
            Fact::ItemCompleted { .. } | Fact::PrMerged { .. } | Fact::ItemDropped { .. } => false,
        }
    }
}

/// A hold until a person decides, or an outside party answers.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NeedsPerson {}

impl Lifts for NeedsPerson {
    /// Met by no fact: only a member lifts it.
    fn lifted_by(&self, _fact: &Fact<'_>) -> bool {
        false
    }
}

/// What a hold waits for.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HoldKind {
    /// Another item reaching a milestone.
    UntilItem(UntilItem),
    /// A commit reaching an environment.
    UntilCommit(UntilCommit),
    /// A person.
    NeedsPerson(NeedsPerson),
}

impl HoldKind {
    /// The kind's own answer to which facts lift it.
    fn rule(&self) -> &dyn Lifts {
        match self {
            Self::UntilItem(kind) => kind,
            Self::UntilCommit(kind) => kind,
            Self::NeedsPerson(kind) => kind,
        }
    }

    /// The item a hold of this kind waits for, when it waits for one.
    pub fn waits_for(&self) -> Option<ItemId> {
        self.rule().waits_for()
    }

    /// Whether `fact` lifts a hold of this kind.
    pub fn lifted_by(&self, fact: &Fact<'_>) -> bool {
        self.rule().lifted_by(fact)
    }
}

/// A typed reason an item is not ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hold {
    /// Its id.
    pub id: HoldId,
    /// What it waits for.
    pub kind: HoldKind,
    /// What it says to the person reading why the item waits.
    pub text: HoldText,
    /// The member who set it.
    pub set_by: MemberId,
    /// When.
    pub set_at: OffsetDateTime,
}
