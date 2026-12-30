//! What is written down of a run that begins elsewhere than from its base: the place its person asked
//! for, and what became of the claim they had on the item.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_domain::run::start_point::{Began, BeganFrom, FromPull, StartsFrom};
use yw_run::RunKey;
use yw_run_local::{PullSaid, StartBranch};

use super::Record;

/// Where a run was asked to begin, written down before anything is done for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Beginning {
    /// In an open pull request, which the run goes on in.
    Pull(PullThen),
    /// From the work that another run left, on a branch of its own.
    Run(RunThen),
}

/// A pull request as it was when a run was asked to go on in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullThen {
    /// What was asked, with the commit that the run begins from.
    pub asked: FromPull,
    /// It.
    pub pull: PrRef,
    /// Its branch.
    pub branch: BranchName,
    /// Its title.
    pub title: String,
    /// Its text.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

impl PullThen {
    /// The branch of the run, at the commit it begins from.
    pub const fn start(&self) -> StartBranch<'_> {
        StartBranch::OfPull {
            name: &self.branch,
            shown: &self.asked.head,
        }
    }

    /// What the forge calls the commit that the pull request shows.
    pub fn reference(&self) -> String {
        format!("refs/pull/{}/head", self.asked.number)
    }
}

/// The work of another run as it was when a run was asked to begin from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunThen {
    /// The other run.
    pub run: RunKey,
    /// The last commit of its branch; none where its open pull request shows its work, on whose branch the
    /// run is based then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<CommitSha>,
}

/// The claim that a run asked its member for, as they had it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakenOn {
    /// When it began.
    #[serde(with = "time::serde::rfc3339")]
    pub claimed_at: OffsetDateTime,
    /// When it was last claimed again before the run asked.
    #[serde(with = "time::serde::rfc3339")]
    pub renewed_at: OffsetDateTime,
    /// The pull request it recorded.
    pub pull: PrRef,
    /// Whose it is.
    pub stands: ClaimStands,
}

/// Whose a claim is that a run asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimStands {
    /// Nobody here knows: the run asked for it and wrote down no answer.
    Asked,
    /// The run's.
    Taken,
    /// To be the member's again, which the server has not confirmed.
    GoesBack,
    /// The member's.
    Back,
}

impl Record {
    /// What the run was started with. A yw that did not write down a profile or a place told nobody of
    /// them either.
    pub fn began(&self) -> Began {
        let from = self.beginning.as_ref().map(|beginning| match beginning {
            Beginning::Pull(then) => BeganFrom::from(&StartsFrom::Pull(then.asked.clone())),
            Beginning::Run(then) => BeganFrom::Run(then.run.clone()),
        });
        let is_chosen = self
            .policy
            .as_ref()
            .is_some_and(|policy| policy.base_chosen);
        let base = self.destination.as_ref().map(|to| to.base.as_str());
        Began {
            // The base of a run that begins elsewhere comes with that place.
            base: base
                .filter(|_| is_chosen && from.is_none())
                .and_then(|base| BranchName::parse(base).ok()),
            profile: self.profile.clone(),
            from,
        }
    }

    /// The pull request that the run was asked to go on in; none for any other run.
    pub fn begins_in(&self) -> Option<&PullThen> {
        match self.beginning.as_ref()? {
            Beginning::Pull(then) => Some(then),
            Beginning::Run(_) => None,
        }
    }

    /// What the pull request said that the run goes on in; none for any other run.
    pub fn goes_on_in(&self) -> Option<PullSaid<'_>> {
        self.begins_in().map(|then| PullSaid {
            title: &then.title,
            text: &then.text,
        })
    }

    /// Whether the claim that the run took on is its member's again.
    pub fn gave_its_claim_back(&self) -> bool {
        let taken = self.taken_on.as_ref();
        taken.is_some_and(|taken| taken.stands == ClaimStands::Back)
    }
}
