//! How the forge's checks on a run's pull request stand, in words and as data.

use serde::Serialize;
use yw_run::State;

use super::super::journal::record::{CiOutcome, CiRecord, Record};
use super::ci::{published, settings_of};

/// What a program reads of the forge's checks on the run's pull request.
#[derive(Serialize)]
pub(super) struct Followed<'a> {
    /// The commit they judge.
    commit: &'a str,
    /// What the last wait for them came to, once one has ended.
    outcome: Option<CiOutcome>,
    /// Whether the comment for the accepted commit is on the pull request.
    commented: bool,
}

/// Where the forge's checks on the run's pull request stand, if the run follows them.
pub(super) fn state(record: &Record) -> Option<Followed<'_>> {
    let (target, _) = published(record)?;
    let ci = record.ci.as_ref().filter(|ci| ci.head == target.head)?;
    Some(Followed {
        commit: ci.with_base.as_ref().unwrap_or(&ci.head).as_str(),
        outcome: ci.outcome,
        commented: ci.commented,
    })
}

/// The checks of the forge on a pull request that waits for its person.
fn waited_for(record: &Record) -> Option<&CiRecord> {
    record.ci.as_ref().filter(|ci| {
        published(record).is_some_and(|(target, _)| target.head == ci.head)
            && matches!(record.progress.run.state(), State::WaitingForPerson(_))
    })
}

/// Whether the settings have something said on the pull request that `ci` does not know to be there.
fn owes_comment(record: &Record, ci: &CiRecord) -> bool {
    !ci.commented && settings_of(record).is_some_and(|settings| settings.comment.is_some())
}

/// What there is to do, once nobody is at the run, about how the wait for the forge's checks ended. It
/// names what it is about: other words may stand between the checks and it.
pub(super) fn advice(record: &Record) -> Option<&'static str> {
    let ci = waited_for(record)?;
    match ci.outcome? {
        CiOutcome::Accepted if owes_comment(record, ci) => Some(", resume to post the comment"),
        CiOutcome::Interrupted => Some(", resume once the check has run"),
        CiOutcome::TimedOut => Some(", resume to wait for its checks again"),
        CiOutcome::Accepted | CiOutcome::Refused | CiOutcome::OtherCommit => None,
    }
}

/// What the run's line adds about the forge's checks.
pub(super) fn describe(record: &Record) -> &'static str {
    let Some(ci) = waited_for(record) else {
        return "";
    };
    match ci.outcome {
        Some(CiOutcome::Accepted) if ci.commented => {
            ": its checks accepted the commit and the comment was posted"
        }
        Some(CiOutcome::Accepted) if owes_comment(record, ci) => {
            ": its checks accepted the commit, but the comment is not posted"
        }
        Some(CiOutcome::Accepted) => ": its checks accepted the commit",
        Some(CiOutcome::Refused) if ci.with_base.is_some() => {
            ": its checks refuse the commit with the base brought in"
        }
        Some(CiOutcome::Refused) => ": its checks refuse the commit",
        Some(CiOutcome::Interrupted) => ": a check on it was cancelled or needs a person",
        Some(CiOutcome::TimedOut) => ": its checks gave no answer in time",
        Some(CiOutcome::OtherCommit) => {
            ": somebody pushed another commit, which the run left alone"
        }
        None => "",
    }
}
