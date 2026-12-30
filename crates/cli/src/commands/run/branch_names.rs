//! Whose the branch is that has the name a run gave its own. A run gets a name only where no branch has it,
//! so once a later run has that name, the branch of the earlier one was gone, whoever deleted it.

use std::path::PathBuf;

use time::OffsetDateTime;

use yw_client::git_dirs::GitDirs;
use yw_domain::radar::BranchName;
use yw_run::RunKey;
use yw_run_local::branch_at;

use super::super::journal::Journal;
use super::super::journal::record::Record;

/// The name that the branch of a run has.
#[derive(Debug)]
pub(super) struct Named {
    run: RunKey,
    branch: BranchName,
    checkout: PathBuf,
    /// When the run got it; none where its journal does not tell.
    pub at: Option<OffsetDateTime>,
    /// Whether the branch is the run's own, and not that of a pull request which it went on in.
    pub is_its_own: bool,
}

impl Named {
    /// That of the run in `record`; none for one without a branch. A run that did not write down when it got
    /// the name got it soon after it `began`.
    pub fn of(record: &Record, began: impl FnOnce() -> Option<OffsetDateTime>) -> Option<Self> {
        Some(Self {
            run: record.progress.run.key().clone(),
            branch: record.place()?.branch.clone(),
            checkout: record.checkout.clone(),
            at: record.named_at.or_else(began),
            is_its_own: record.begins_in().is_none(),
        })
    }

    /// Whether the run gave its own branch the name that the `other` one has.
    pub fn is_that_of(&self, other: &Self) -> bool {
        self.is_its_own && self.branch == other.branch && self.run != other.run
    }

    /// Whether the two worked in the same clone of the repository.
    pub fn shares_a_clone_with(&self, other: &Self) -> bool {
        let here = GitDirs::at(&self.checkout);
        let both = here.zip(GitDirs::at(&other.checkout));
        both.is_some_and(|(here, there)| here.same_repository(&there))
    }

    /// Whether nothing of the branch is left in the clone, or nothing of the clone itself.
    pub fn is_gone(&self) -> bool {
        match self.checkout.try_exists() {
            Ok(false) => true,
            Ok(true) => matches!(branch_at(&self.checkout, &self.branch), Ok(None)),
            Err(_) => false,
        }
    }

    /// Whether the run got its name after the `other` one; none where nobody can say it.
    pub fn is_later_than(&self, other: &Self) -> Option<bool> {
        let both = self.at.zip(other.at);
        both.map(|(at, before)| at > before)
    }
}

/// The branches that runs of this machine have, each by its name.
#[derive(Debug, Default)]
pub(super) struct BranchNames(Vec<Named>);

impl BranchNames {
    /// Those of the runs in `journals`, as far as they can be read.
    pub fn of(journals: &[Journal]) -> Self {
        let named = journals.iter().filter_map(|journal| {
            let record = journal.read().ok()?;
            Named::of(&record, || journal.started_at())
        });
        Self(named.collect())
    }

    /// Whether a later run than the one in `record` got the name of its branch, in the same clone of the
    /// repository. Where nobody can say which of the two was first, the other one counts as the later: a
    /// branch is rather left where it is than taken for that of another run.
    pub fn went_on_from(&self, record: &Record) -> bool {
        let run = record.progress.run.key();
        let known = self.0.iter().find(|named| named.run == *run);
        let Some(its_own) = Named::of(record, || known?.at) else {
            return false;
        };
        self.0.iter().any(|named| {
            named.is_later_than(&its_own).unwrap_or(true)
                && named.is_that_of(&its_own)
                && named.shares_a_clone_with(&its_own)
        })
    }
}

#[cfg(test)]
#[path = "branch_names_tests.rs"]
mod tests;
