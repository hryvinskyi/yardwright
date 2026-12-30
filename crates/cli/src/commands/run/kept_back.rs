//! What keeps a run, whose pull request waits for its person, from the return that it is still to make.

use yw_domain::commit::CommitSha;
use yw_run_local::{NoWayBack, Trees};

use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::gone_back::{apart, refused};
use super::its_base::{shown_without_consent, shows_more_of_its_base};
use super::open_pull::left_here;
use super::told_apart::to_go_back_without_files;
use crate::failure::Failure;

/// What the pull request of a run shows that keeps it from the return it is still to make.
pub(super) enum KeptBack {
    /// What the run left here is not on that.
    Apart,
    /// It may hold the code of a fork that nobody agreed to, as this refusal says.
    ForkCode(Failure),
    /// It has commits of the base that the files of the earlier turn lack.
    Files,
}

impl KeptBack {
    /// What keeps the run in `record` from the return that it is still to make, at the commit that its open pull
    /// request has `shown`; none where nothing does, and where the run is to make none.
    ///
    /// # Errors
    /// A [`Failure`] when git does not say what of the base is in there.
    pub(super) fn of(
        record: &Record,
        shown: &CommitSha,
        journal: &Journal,
        trees: &Trees,
    ) -> Result<Option<Self>, Failure> {
        let going = record.progress.run.going_back();
        let Some((going, (target, _))) = going.zip(record.in_a_pull()) else {
            return Ok(None);
        };
        if left_here(record, &target.branch).is_some_and(|kept| kept.on != *shown) {
            return Ok(Some(Self::Apart));
        }
        if let Some(refused) = shown_without_consent(record, shown, journal, trees)? {
            return Ok(Some(Self::ForkCode(refused)));
        }
        let lacks_some = going.put_back.is_some() && shows_more_of_its_base(record, shown, trees)?;
        Ok(lacks_some.then_some(Self::Files))
    }

    /// Whether the run can go back there without the files.
    pub(super) const fn is_of_files(&self) -> bool {
        matches!(self, Self::Files)
    }

    /// The refusal of that return.
    pub(super) fn refuses(self, record: &Record, journal: &Journal) -> Failure {
        match self {
            Self::Apart => apart(record, journal),
            Self::ForkCode(refused) => refused,
            Self::Files => {
                let without = to_go_back_without_files(record.progress.run.key());
                refused(&NoWayBack::OthersCameIn).followed_by(&format!(
                    "To have it go back without the files, use {without}."
                ))
            }
        }
    }
}
