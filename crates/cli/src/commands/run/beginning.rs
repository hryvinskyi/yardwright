//! What is written down of a run that begins elsewhere than from its base: the place its person asked
//! for, and what became of the claim they had on the item.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_domain::run::start_point::{Began, BeganFrom, FromPull, PullWay, StartsFrom};
use yw_run::{RunKey, StartCommit};
use yw_run_local::{PullSaid, StartBranch};

use super::Record;

/// Where a run was asked to begin, written down before anything is done for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Beginning {
    /// From an open pull request, which the run goes on in or leaves as it is.
    Pull(PullThen),
    /// From the work that another run left, on a branch of its own.
    Run(RunThen),
}

/// A pull request as it was when a run was asked to begin from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullThen {
    /// What was asked, with the commit that the run begins from.
    pub asked: FromPull,
    /// Its branch, which is in the fork when it is from one.
    pub branch: BranchName,
    /// Whether it is from a fork, where its branch is then.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_fork: bool,
    /// The run of this machine whose work is in it or in the branch it goes into, and which worked with the
    /// code of a fork; none where no journal tells of one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork_run: Option<RunKey>,
    /// Whether that work is known to be in the branch it goes into alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_its_base: bool,
    /// Its title.
    pub title: String,
    /// Its text.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

impl PullThen {
    /// The branch of a run that goes on in it, at the commit where the run begins.
    pub const fn start(&self) -> StartBranch<'_> {
        StartBranch::OfPull {
            name: &self.branch,
            shown: &self.asked.head,
        }
    }

    /// What the forge calls the commit that the pull request shows.
    pub fn reference(&self) -> String {
        format!("refs/pull/{}/head", self.asked.pr.number())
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
    pub from: Option<StartCommit>,
    /// Whether that run worked with the code of a fork.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fork_code: bool,
}

/// The code of a fork in the base of a run that its person agreed to beside what the place it begins from tells
/// of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgreedCode {
    /// The branch that was the base of the run then.
    pub base: String,
    /// The run of this machine that worked with such code and whose work was there; none where no journal tells
    /// of one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<RunKey>,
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

impl Beginning {
    /// The pull request that the run begins from; none for one that begins elsewhere.
    pub const fn pull(&self) -> Option<&PullThen> {
        match self {
            Self::Pull(then) => Some(then),
            Self::Run(_) => None,
        }
    }

    /// The pull request that the run goes on in; none for a run with a branch of its own.
    pub const fn goes_on_in(&self) -> Option<&PullThen> {
        match self {
            Self::Pull(then) => match then.asked.way {
                PullWay::GoOn => Some(then),
                PullWay::Beside => None,
            },
            Self::Run(_) => None,
        }
    }

    /// The run of this machine that worked with the code of a fork and whose work is there.
    pub const fn fork_run(&self) -> Option<&RunKey> {
        match self {
            Self::Pull(then) => then.fork_run.as_ref(),
            Self::Run(then) => {
                if then.fork_code {
                    Some(&then.run)
                } else {
                    None
                }
            }
        }
    }

    /// The commit that the run begins from; none where it begins from its base.
    pub fn commit(&self) -> Option<&CommitSha> {
        match self {
            Self::Pull(then) => Some(&then.asked.head),
            Self::Run(then) => then.from.as_ref().map(StartCommit::commit),
        }
    }

    /// Whether the code of a fork is known to be in that commit.
    const fn commit_has_fork_code(&self) -> bool {
        match self {
            Self::Pull(then) => then.from_fork || then.fork_run.is_some() && !then.in_its_base,
            Self::Run(then) => then.fork_code,
        }
    }

    /// Whether the code of a fork is there.
    pub const fn has_fork_code(&self) -> bool {
        match self {
            Self::Pull(then) => then.from_fork || then.fork_run.is_some(),
            Self::Run(then) => then.fork_code,
        }
    }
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
        let base = self.destination.as_ref().map(|to| &to.base);
        let base = base.or(self.base_here.as_ref());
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
        self.beginning.as_ref()?.goes_on_in()
    }

    /// What the pull request said that the run began from; none for any other run.
    pub fn pull_there(&self) -> Option<PullSaid<'_>> {
        let then = self.beginning.as_ref()?.pull()?;
        Some(PullSaid {
            title: &then.title,
            text: &then.text,
        })
    }

    /// Whether the run works with the code of a fork, as far as anybody knows or its person agreed to.
    pub fn works_with_fork_code(&self) -> bool {
        let beginning = self.beginning.as_ref();
        beginning.is_some_and(Beginning::has_fork_code) || self.agreed_fork_code.is_some()
    }

    /// The commits below the work of the run with which it got the code of a fork, or can have got it: the one of
    /// its base, and the one it began from unless that code is known to be in the base alone. None for a run
    /// without such code.
    pub fn got_fork_code_with(&self) -> impl Iterator<Item = &CommitSha> {
        let agreed = self.agreed_fork_code.as_ref();
        let nobody_knows_where = agreed.is_some_and(|agreed| agreed.run.is_none());
        let has_it = |from: &&Beginning| nobody_knows_where || from.commit_has_fork_code();
        let beginning = self.beginning.as_ref().filter(has_it);
        let began = beginning.and_then(Beginning::commit);
        let base = self.place().map(|place| &place.base);
        let base = base.filter(|_| self.works_with_fork_code());
        [began, base].into_iter().flatten()
    }

    /// The run of this machine that worked with the code of a fork and from whose work this one got it.
    pub fn fork_run(&self) -> Option<&RunKey> {
        let beginning = self.beginning.as_ref();
        let there = beginning.and_then(Beginning::fork_run);
        let agreed = self.agreed_fork_code.as_ref();
        there.or_else(|| agreed?.run.as_ref())
    }

    /// Whether the claim that the run took on is its member's again.
    pub fn gave_its_claim_back(&self) -> bool {
        let taken = self.taken_on.as_ref();
        taken.is_some_and(|taken| taken.stands == ClaimStands::Back)
    }
}
