//! What keeps a run, whose pull request waits for its person, from the return that it is still to make.

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_run::PublicationTarget;
use yw_run_local::{NoWayBack, Trees};

use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::gone_back::{apart, goes_back_only_to, refused};
use super::its_base::shown_without_consent;
use super::open_pull::{left_here, not_brought_back};
use super::told_apart::to_go_back_without_files;
use crate::failure::Failure;

/// What the pull request of a run shows that keeps it from the return it is still to make.
pub(super) enum KeptBack {
    /// What the run left here is not on that.
    Apart,
    /// It may hold the code of a fork that nobody agreed to, as this refusal says.
    ForkCode(Failure),
    /// It goes into this branch now, and not into the base that the run works against.
    Elsewhere(BranchName),
    /// It has commits of the base that the files of the earlier turn lack.
    Files,
}

impl KeptBack {
    /// What keeps the run in `record` from the return that it is still to make, while its open pull request goes
    /// into `base` and has the commit `shown`; none where nothing does, and where the run is to make none. What
    /// ends the return for good comes before what its person can mend.
    ///
    /// # Errors
    /// A [`Failure`] when git does not say what came in there.
    pub(super) fn of(
        record: &Record,
        base: &BranchName,
        shown: &CommitSha,
        journal: &Journal,
        trees: &Trees,
    ) -> Result<Option<Self>, Failure> {
        let going = record.progress.run.going_back();
        let Some((going, (target, _))) = going.zip(record.in_a_pull()) else {
            return Ok(None);
        };
        let left = left_here(record, &target.branch);
        if left.as_ref().is_some_and(|kept| kept.on != *shown) {
            return Ok(Some(Self::Apart));
        }
        if let Some(refused) = shown_without_consent(record, shown, None, journal, trees)? {
            return Ok(Some(Self::ForkCode(refused)));
        }
        if *base != target.base {
            return Ok(Some(Self::Elsewhere(base.clone())));
        }
        let start = left.as_ref().map_or(shown, |kept| &kept.head);
        let lacks_some = going.put_back.is_some() && !is_on_its_base(record, target, start, trees)?;
        Ok(lacks_some.then_some(Self::Files))
    }

    /// Whether the run can go back there without the files.
    pub(super) const fn is_of_files(&self) -> bool {
        matches!(self, Self::Files)
    }

    /// Whether nothing that its person does at the pull request has the run make that return.
    pub(super) const fn ends_it(&self) -> bool {
        matches!(self, Self::Apart | Self::ForkCode(_))
    }

    /// Whether it is the commit there that keeps the run, and not the base it goes into.
    pub(super) const fn is_of_the_commit(&self) -> bool {
        !matches!(self, Self::Elsewhere(_))
    }

    /// The refusal of that return.
    pub(super) fn refuses(self, record: &Record, journal: &Journal) -> Failure {
        match self {
            Self::Apart => apart(record, journal),
            Self::ForkCode(refused) => refused,
            Self::Elsewhere(base) => goes_back_only_to(record, &base),
            Self::Files => {
                let without = to_go_back_without_files(record.progress.run.key());
                refused(&NoWayBack::OthersCameIn).followed_by(&format!(
                    "To have it go back without the files, use {without}."
                ))
            }
        }
    }
}

/// Whether the branch of `target`, brought back at the commit `start`, is on the commit of the base that the run
/// in `record` works from.
fn is_on_its_base(
    record: &Record,
    target: &PublicationTarget,
    start: &CommitSha,
    trees: &Trees,
) -> Result<bool, Failure> {
    let (Some(place), Some(policy)) = (record.progress.run.workplace(), &record.policy) else {
        return Ok(false);
    };
    let base = trees.base_from(&policy.settings.base, target, start);
    Ok(base.map_err(not_brought_back)? == place.base)
}
