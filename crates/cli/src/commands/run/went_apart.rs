//! How the open pull request of a run went apart from what is written down of it, and the base it is to get.

use serde::{Deserialize, Serialize};

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_domain::run::drift::{PullDrift, ToldDrift};
use yw_run::{PublicationPhase, State};
use yw_run_local::RunSettings;

use super::{BaseBranch, Destination, Record};

/// Another base that the pull request of a run gets once its work was accepted with that base in it. Until
/// then the pull request, and what is written down of it, keep the one they have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewBase {
    /// It in the form of the run settings.
    pub base: String,
    /// The branch it is on the forge.
    pub branch: BranchName,
    /// Whether the pull request had it already when the person of the run agreed to it: others changed it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_there: bool,
    /// Where the branch of the run stood before.
    pub began: CommitSha,
    /// The commit of the old base that the work was counted from before.
    pub counted_from: CommitSha,
}

/// What the pull request of a run showed that the run did not do, when its machine looked last.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenApart {
    /// The branch it goes into.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<BranchName>,
    /// The commit that its branch is at on top of the work of the run, when others put it there or the run
    /// cannot go back below it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<CommitSha>,
    /// Whether it is only the files of an earlier turn that keep the run from going back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub without_files: bool,
}

impl SeenApart {
    /// Whether nothing was seen.
    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }
}

impl Record {
    /// How the pull request went apart from the run while that waits for its person. A run at its work, and one
    /// that goes on with what it left by itself, has nothing to ask them.
    pub fn told_drift(&self) -> ToldDrift {
        let waits = matches!(self.progress.run.state(), State::WaitingForPerson(_));
        let Some((target, _)) = self.in_a_pull().filter(|_| waits) else {
            return ToldDrift::default();
        };
        let goes_back = self.progress.run.going_back().is_some();
        let base = self.apart.base.as_ref();
        ToldDrift {
            target: base.filter(|base| **base != target.base).cloned(),
            head: self.head_apart().cloned(),
            unpublished: self.kept.as_ref().is_some_and(|kept| kept.stays_off()),
            goes_back,
            without_files: self.apart.without_files && goes_back,
        }
    }

    /// The commit that the pull request was seen at, where that is not what the run goes on from, or keeps it from
    /// the return that it is still to make. What its person agreed to can do that all the same.
    pub fn head_apart(&self) -> Option<&CommitSha> {
        let (target, _) = self.in_a_pull()?;
        let goes_back = self.progress.run.going_back().is_some();
        let ends_the_return = goes_back && !self.apart.without_files;
        let head = self.apart.head.as_ref();
        head.filter(|head| ends_the_return || **head != target.head)
    }

    /// The same; none when the two did not go apart.
    pub fn drift(&self) -> Option<PullDrift> {
        self.told_drift().drift()
    }

    /// Has the run go on from `head`, a commit that others put on top of its work. It has published nothing of
    /// that commit, and keeps the text of what it published before to write over.
    pub fn goes_on_from(&mut self, head: CommitSha) {
        let Some(attempt) = &mut self.publication else {
            return;
        };
        let Some(pull) = attempt.shown_in().cloned() else {
            return;
        };
        if attempt.published_in().is_some() {
            self.text_of.push(attempt.target.clone());
        }
        self.opened_pull |= attempt.opened_it();
        attempt.phase = PublicationPhase::BeganIn { pull };
        attempt.target.head = head;
        (attempt.target.account, attempt.target.story) = (None, None);
        (self.shown, self.apart.head, self.ci) = (None, None, None);
    }

    /// The settings that its work is done by now: those it `keeps to`, against the base that its pull request
    /// is to get.
    pub fn at_work_by(&self, keeps_to: &RunSettings) -> RunSettings {
        let mut settings = keeps_to.clone();
        if let Some(new) = &self.new_base {
            settings.base.clone_from(&new.base);
        }
        settings
    }

    /// Where its work goes now, by the same rule.
    pub fn goes_to(&self) -> Option<Destination> {
        let kept = self.destination.as_ref()?;
        let base = self.new_base.as_ref().map(|new| new.branch.as_str());
        Some(Destination::new(
            &kept.repository,
            base.unwrap_or(&kept.base),
        ))
    }

    /// The branch that it is based on now; none in a journal that does not say.
    pub fn base_branch(&self) -> Option<BaseBranch> {
        let goes_to = self.goes_to().map(|to| BaseBranch {
            repository: Some(to.repository),
            name: to.base,
        });
        goes_to.or_else(|| {
            Some(BaseBranch {
                repository: None,
                name: self.base_here.clone()?,
            })
        })
    }

    /// Ends the change of its base: everything that is written down says the new one where the pull request
    /// `has_it`, and the one before where it does not.
    pub fn settles_its_base(&mut self, has_it: bool) {
        let Some(new) = self.new_base.take() else {
            return;
        };
        let base = if has_it {
            if let Some(policy) = &mut self.policy {
                policy.settings.base = new.base;
                policy.base_chosen = true;
            }
            if let Some(destination) = &mut self.destination {
                destination.base = new.branch.to_string();
            }
            self.apart.base = None;
            Some(new.branch)
        } else {
            self.standing
                .as_ref()
                .map(|standing| standing.target.base.clone())
        };
        if let (Some(attempt), Some(base)) = (&mut self.publication, base) {
            attempt.target.base = base;
        }
    }
}
