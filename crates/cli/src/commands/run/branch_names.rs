//! Whose the branch is that has the name a run gave its own. A run gets a name only where no branch has it,
//! so once a later run has that name, the branch of the earlier one was gone, whoever deleted it.

use std::path::PathBuf;

use time::OffsetDateTime;

use yw_client::git_dirs::GitDirs;
use yw_domain::radar::BranchName;
use yw_run::RunKey;

use super::super::journal::Journal;
use super::super::journal::record::Record;

/// The branches that runs of this machine have, each by its name.
#[derive(Debug, Default)]
pub(super) struct BranchNames(Vec<Named>);

#[derive(Debug)]
struct Named {
    run: RunKey,
    branch: BranchName,
    checkout: PathBuf,
    /// When the run began; none where its journal does not tell.
    began_at: Option<OffsetDateTime>,
    /// Whether it is the run's own, and not that of a pull request which it went on in.
    is_its_own: bool,
}

impl BranchNames {
    /// Those of the runs in `journals`, as far as they can be read.
    pub fn of(journals: &[Journal]) -> Self {
        let named = journals.iter().filter_map(|journal| {
            let record = journal.read().ok()?;
            Some(Named {
                run: journal.key().clone(),
                branch: record.place()?.branch.clone(),
                is_its_own: record.begins_in().is_none(),
                checkout: record.checkout,
                began_at: journal.started_at(),
            })
        });
        Self(named.collect())
    }

    /// Whether a run that began after the one in `record` got the name of its branch, in the same clone of
    /// the repository. Where nobody can say which of the two began first, it counts as the later one: a
    /// branch is rather left where it is than taken for that of another run.
    pub fn went_on_from(&self, record: &Record) -> bool {
        let (run, place) = (record.progress.run.key(), record.place());
        let Some(place) = place else {
            return false;
        };
        let known = self.0.iter().find(|named| named.run == *run);
        let began_at = known.and_then(|named| named.began_at);
        let is_later = |named: &Named| {
            let both = named.began_at.zip(began_at);
            both.is_none_or(|(its_own, began_at)| its_own > began_at)
        };
        let mut others = self.0.iter().filter(|named| {
            named.run != *run && named.is_its_own && named.branch == place.branch && is_later(named)
        });
        let here = GitDirs::at(&record.checkout);
        others.any(|named| {
            let there = GitDirs::at(&named.checkout);
            let both = here.as_ref().zip(there);
            both.is_some_and(|(here, there)| here.same_repository(&there))
        })
    }
}

#[cfg(test)]
#[path = "branch_names_tests.rs"]
mod tests;
