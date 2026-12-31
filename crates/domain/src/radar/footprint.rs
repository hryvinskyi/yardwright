//! Branches and footprints: which branch a claim's work is on in each repository, and the paths
//! that branch changes against its base.

use std::collections::BTreeSet;

use time::OffsetDateTime;

use crate::area::QualifiedArea;
use crate::claim::Claim;
use crate::commit::CommitSha;
use crate::ids::{ItemId, MemberId};
use crate::paths::{RelPath, RepoPath};
use crate::radar::{BranchName, Contract};
use crate::repo::RepoId;
use crate::settings::ProjectSettings;

/// What the radar knows of a footprint's paths under the project's settings: the areas they lie in,
/// whether one lies in no area, and those a contract of their repository declares. It is what the
/// contract overlaps are derived from, so they never need the paths themselves.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FootprintDigest {
    /// The declared areas the paths lie in.
    pub areas: BTreeSet<QualifiedArea>,
    /// Whether a path lies in no declared area.
    pub unzoned: bool,
    /// The paths a contract of their repository covers.
    pub contracts: BTreeSet<RelPath>,
}

impl FootprintDigest {
    /// The digest of `paths` of `repo` under `settings`. A path's area is the first, in declaration
    /// order, that contains it. A repository the settings do not list has no areas and no
    /// contracts.
    pub fn of(repo: &RepoId, paths: &BTreeSet<RelPath>, settings: &ProjectSettings) -> Self {
        let Some(spec) = settings.repo(repo) else {
            return Self {
                unzoned: !paths.is_empty(),
                ..Self::default()
            };
        };
        let mut digest = Self::default();
        for path in paths {
            match spec.area_for(path) {
                Some(area) => {
                    digest.areas.insert(spec.qualify(&area.name));
                }
                None => digest.unzoned = true,
            }
            if spec.contracts_for(path).next().is_some() {
                digest.contracts.insert(path.clone());
            }
        }
        digest
    }
}

/// The base a branch's paths are measured from: the base branch, and the commit where the branch
/// left it (the merge base of the two), with that commit's time. A merge into the base branch at a
/// later time is one the branch does not have yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FootprintBase {
    /// The base branch (`main`).
    pub branch: BranchName,
    /// The merge base of the branch and its base branch.
    pub sha: CommitSha,
    /// The merge base's committer time.
    pub at: OffsetDateTime,
}

impl FootprintBase {
    /// Whether a merge into `branch` at `merged_at` came after this base: the branch measured
    /// from it does not have that merge.
    pub fn behind(&self, branch: &BranchName, merged_at: OffsetDateTime) -> bool {
        self.branch == *branch && self.at < merged_at
    }
}

/// How far a branch and its base went apart, in commits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BaseDistance {
    /// How many commits the branch has and the base does not.
    pub ahead: u64,
    /// How many commits the base has and the branch does not.
    pub behind: u64,
}

/// The paths a claim's branch changes against its base in one repository, as an integration last
/// reported them, without the paths themselves: the store keeps those apart, one row each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Footprint {
    /// The item of the claim.
    pub item: ItemId,
    /// The repository.
    pub repo: RepoId,
    /// The branch.
    pub branch: BranchName,
    /// What the paths are measured from.
    pub base: FootprintBase,
    /// How far the branch and its base went apart; `None` when whoever measured it did not say.
    pub distance: Option<BaseDistance>,
    /// Whether the integration was given fewer paths than the branch changes, its forge capping
    /// the list.
    pub truncated: bool,
    /// How many paths it holds.
    pub path_count: usize,
    /// What the radar reads of its paths.
    pub digest: FootprintDigest,
}

impl Footprint {
    /// Whether the branch changes work that relies on these contracts, where what they cover lies in
    /// `area`: a path of another area that is declared as depending on that one, or a path of a
    /// consumer that a contract names. A consumer that is a whole repository counts with its paths in
    /// no area too.
    pub fn relies_on(
        &self,
        contracts: &[&Contract],
        area: Option<&QualifiedArea>,
        settings: &ProjectSettings,
    ) -> bool {
        let consumers = || contracts.iter().flat_map(|contract| &contract.consumers);
        let mut others = self.digest.areas.iter().filter(|own| area != Some(*own));
        others.any(|own| {
            area.is_some_and(|area| settings.depends(own, area))
                || consumers().any(|consumer| consumer.covers_area(own))
        }) || (self.digest.unzoned
            && consumers().any(|consumer| consumer.covers_unzoned(&self.repo)))
    }
}

/// One path of one footprint.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FootprintEntry {
    /// The item of the claim whose footprint holds it.
    pub item: ItemId,
    /// The path.
    pub path: RepoPath,
}

/// What an integration reports of a claim's branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FootprintReport {
    /// The item of the claim.
    pub item: ItemId,
    /// The repository.
    pub repo: RepoId,
    /// The branch it compared.
    pub branch: BranchName,
    /// What it compared against.
    pub base: FootprintBase,
    /// How far the branch and that base went apart, when it says.
    pub distance: Option<BaseDistance>,
    /// The paths the branch changes against that base.
    pub paths: BTreeSet<RelPath>,
    /// Whether its forge gave it fewer paths than the branch changes.
    pub truncated: bool,
}

impl FootprintReport {
    /// The most paths one report carries.
    pub const MAX_PATHS: usize = 3000;
}

/// Why a footprint was not stored. Neither is an error: an integration reads the branches between
/// two of its passes, so a claim may end or move to another branch before its report arrives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotStored {
    /// No live claim holds the item.
    NoLiveClaim,
    /// The claim records another branch for the repository, or none.
    OtherBranch,
}

impl NotStored {
    /// The stable name: `no_live_claim` or `other_branch`.
    pub const fn code(self) -> &'static str {
        match self {
            Self::NoLiveClaim => "no_live_claim",
            Self::OtherBranch => "other_branch",
        }
    }
}

/// What a footprint report does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FootprintOutcome {
    /// It is not stored.
    NotStored(NotStored),
    /// It says what the stored footprint says; nothing changes.
    Unchanged,
    /// The branch changes what the stored footprint says, and stands at another distance from its
    /// base: the footprint is stored with that, and there is no news in it.
    Moved(Footprint),
    /// It replaces the stored footprint, or is the first.
    Replaced {
        /// The footprint to store, with the report's paths.
        footprint: Footprint,
        /// The holder of the claim.
        member: MemberId,
    },
}

/// Decides a footprint report against the item's claim and the footprint stored for its
/// repository, `current` with its paths. A report is stored only for a live claim that records the
/// reported branch for the repository; one that says what is stored changes nothing, and one that
/// says only another distance from the base is no change of what the branch does.
pub fn decide_footprint(
    claim: Option<&Claim>,
    current: Option<(&Footprint, &BTreeSet<RelPath>)>,
    report: &FootprintReport,
    settings: &ProjectSettings,
    now: OffsetDateTime,
) -> FootprintOutcome {
    let Some(claim) = claim.filter(|claim| claim.is_live(now, settings.stale_after())) else {
        return FootprintOutcome::NotStored(NotStored::NoLiveClaim);
    };
    if claim.branch(&report.repo) != Some(&report.branch) {
        return FootprintOutcome::NotStored(NotStored::OtherBranch);
    }
    let same = current.filter(|(footprint, paths)| {
        footprint.branch == report.branch
            && footprint.base == report.base
            && footprint.truncated == report.truncated
            && **paths == report.paths
    });
    if let Some((footprint, _)) = same {
        return if footprint.distance == report.distance {
            FootprintOutcome::Unchanged
        } else {
            FootprintOutcome::Moved(Footprint {
                distance: report.distance,
                ..footprint.clone()
            })
        };
    }
    FootprintOutcome::Replaced {
        member: claim.member,
        footprint: Footprint {
            item: report.item,
            repo: report.repo.clone(),
            branch: report.branch.clone(),
            base: report.base.clone(),
            distance: report.distance,
            truncated: report.truncated,
            path_count: report.paths.len(),
            digest: FootprintDigest::of(&report.repo, &report.paths, settings),
        },
    }
}
