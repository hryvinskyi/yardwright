//! The open pull request that new work of a run updates: what it shows, and whether it still takes that work.

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_run::{ForgeError, PublicationTarget, PullRequests as _, RetargetError, Spent};
use yw_run_local::{CheckedPrStatus, GhForge};

use super::super::super::journal::Journal;
use super::super::super::journal::record::{NewBase, PendingCode, PendingNotice, Record};
use super::super::stepping::broken;
use super::super::told_apart::not_to_be_merged;
use super::{PublicationClock, found, pending_forge, stop_publication};
use crate::failure::Failure;

/// The commit the run's open pull request shows, which new work replaces: what the run pushed there
/// last, or what the forge made of it and the base.
pub(in super::super) fn replaced(record: &Record) -> Option<CommitSha> {
    let standing = record.standing.as_ref()?;
    let shown = record.shown.as_ref().unwrap_or(&standing.target.head);
    Some(shown.clone())
}

/// The open pull request that new work updates.
pub(in super::super) fn updated(record: &Record) -> Option<(PublicationTarget, PrRef)> {
    let standing = record.standing.as_ref()?;
    let pull = standing.shown_in()?;
    let target = PublicationTarget {
        head: replaced(record)?,
        ..standing.target.clone()
    };
    Some((target, pull.clone()))
}

/// What `look` finds of the pull request of `target`, and that with the base the pull request has on the
/// forge now.
pub(in super::super) fn by_its_base_now<T>(
    target: &PublicationTarget,
    look: impl Fn(&PublicationTarget) -> Result<T, ForgeError>,
) -> Result<(T, PublicationTarget), ForgeError> {
    let seen = look(target);
    let target = match &seen {
        Err(ForgeError::Retargeted {
            base: Some(base), ..
        }) => PublicationTarget {
            base: base.clone(),
            ..target.clone()
        },
        Ok(_) | Err(_) => return seen.map(|seen| (seen, target.clone())),
    };
    look(&target).map(|seen| (seen, target))
}

/// Whether the pull request that new work updates still shows what the run published there. The
/// work ends when it does not: a finished pull request takes no fix, somebody else's commit is never
/// replaced, and what was accepted for one base does not go into another.
pub(super) fn takes_update(
    journal: &Journal,
    record: &mut Record,
    forge: &GhForge,
    clock: &PublicationClock,
) -> Result<bool, Failure> {
    let Some((before, pull)) = updated(record) else {
        return Ok(true);
    };
    let seen = by_its_base_now(&before, |target| forge.observe(target, &pull));
    let why = match clock.account(seen, record) {
        Ok((now, _)) if now.status != CheckedPrStatus::Open => {
            "the pull request was merged or closed before the fix reached it".to_owned()
        }
        Ok((now, goes)) => {
            let why = if may_go_into(record, &before.base, &goes.base) {
                if now.head == before.head {
                    return Ok(true);
                }
                OTHERS_COMMIT.to_owned()
            } else {
                goes_elsewhere(&goes.base)
            };
            note_apart(record, forge, &now.head, &goes);
            clock.account((), record);
            why
        }
        Err(ForgeError::Retargeted { .. }) => OTHER_BRANCHES.to_owned(),
        Err(error) => {
            pending_forge(journal, record, error)?;
            return Ok(false);
        }
    };
    stop_publication(journal, record, broken(why), Spent::default())?;
    Ok(false)
}

pub(super) const OTHERS_COMMIT: &str = "somebody else changed the pull request's branch";
const OTHER_BRANCHES: &str = "the pull request no longer joins the branches it was opened with";

fn goes_elsewhere(base: &BranchName) -> String {
    format!("{OTHER_BRANCHES}: it goes into {base} now")
}

/// Whether work of the run may still go to its pull request, which went into `before` and goes into `now`.
fn may_go_into(record: &Record, before: &BranchName, now: &BranchName) -> bool {
    match &record.new_base {
        None => now == before,
        // It was judged for the base that others gave the pull request, and for no other.
        Some(new) if new.is_there => *now == new.branch,
        Some(new) => *now == new.branch || now == before,
    }
}

/// Has `record` say how the pull request went apart from the run: it is at `head` now, and `goes` where the
/// base of that is. A commit that is not on top of the run's own is nothing to go on from.
fn note_apart(record: &mut Record, forge: &GhForge, head: &CommitSha, goes: &PublicationTarget) {
    record.apart.base = Some(goes.base.clone());
    record.apart.head = None;
    if *head != goes.head && forge.holds_below(goes, head).unwrap_or(false) {
        record.apart.head = Some(head.clone());
    }
}

/// Looks how the open pull request went apart from the run, and has `record` say it.
pub(super) fn looks_apart(record: &mut Record, forge: &GhForge, clock: &PublicationClock) {
    let Some((before, pull)) = updated(record) else {
        return;
    };
    let seen = by_its_base_now(&before, |target| forge.observe(target, &pull));
    match clock.account(seen, record) {
        Ok((now, goes)) => note_apart(record, forge, &now.head, &goes),
        Err(error) => {
            tracing::debug!(%error, "what others did to the pull request could not be read")
        }
    }
}

/// The branch of the updated pull request is at neither the replaced commit nor the new one. The
/// push can still have landed before that; without it the work ends and the pull request is left
/// as it is.
pub(super) fn taken_over(
    journal: &Journal,
    record: &mut Record,
    forge: &GhForge,
    target: &PublicationTarget,
    pull: PrRef,
    clock: &PublicationClock,
) -> Result<(), Failure> {
    let held = by_its_base_now(target, |target| forge.observe(target, &pull))
        .and_then(|(now, goes)| Ok((forge.holds(target, &now)?, now, goes)));
    let why = match clock.account(held, record) {
        Ok((true, now, goes)) => {
            // Its base stays what it is: what others added to the work was not judged for another one.
            let has_it = |new: &NewBase| new.branch == goes.base;
            let has_its_base = record.new_base.as_ref().is_some_and(has_it);
            record.settles_its_base(has_its_base);
            note_apart(record, forge, &now.head, &goes);
            return found(journal, record, pull, false);
        }
        Ok((false, now, goes)) => {
            let before = updated(record).map(|(before, _)| before);
            let why = match &before {
                Some(before) if !may_go_into(record, &before.base, &goes.base) => {
                    goes_elsewhere(&goes.base)
                }
                Some(_) | None => OTHERS_COMMIT.to_owned(),
            };
            if let Some(before) = before {
                let goes = PublicationTarget {
                    base: goes.base,
                    ..before
                };
                note_apart(record, forge, &now.head, &goes);
            }
            why
        }
        Err(ForgeError::Retargeted { .. }) => OTHER_BRANCHES.to_owned(),
        Err(error) => return pending_forge(journal, record, error),
    };
    stop_publication(journal, record, broken(why), Spent::default())
}

/// Gives `pull`, which shows the accepted work, the base that it is to get, and finishes the publication by
/// what the forge says of it then. Only the base that it had for the run is changed: any other one is what
/// others gave it. Until the forge says something, the change is still ahead of the run.
pub(super) fn gets_its_base(
    journal: &Journal,
    record: &mut Record,
    forge: &GhForge,
    pull: PrRef,
    clock: &PublicationClock,
) -> Result<(), Failure> {
    let (Some(new), Some(attempt)) = (record.new_base.clone(), record.publication.clone()) else {
        return found(journal, record, pull, false);
    };
    let look = || by_its_base_now(&attempt.target, |target| forge.observe(target, &pull));
    let (mut now, mut goes) = match clock.account(look(), record) {
        Ok(seen) => seen,
        Err(error) => return pending_forge(journal, record, error),
    };
    let had = updated(record).map(|(before, _)| before.base);
    if !new.is_there && had.as_ref() == Some(&goes.base) {
        match clock.account(forge.retarget(&pull, &new.branch), record) {
            Ok(()) => {
                record.settles_its_base(true);
                return found(journal, record, pull, false);
            }
            Err(RetargetError::Merged(_) | RetargetError::Closed(_)) => {
                record.settles_its_base(false);
                return found(journal, record, pull, false);
            }
            Err(RetargetError::Forge(refused)) => {
                (now, goes) = match clock.account(look(), record) {
                    Ok(seen) => seen,
                    Err(error) => return pending_forge(journal, record, error),
                };
                if goes.base != new.branch {
                    if !is_final(&refused) {
                        return pending_forge(journal, record, refused);
                    }
                    println!("The change of the base of {pull} was refused ({refused}).");
                    journal.note("base_change_refused");
                }
            }
        }
    }
    let has_it = goes.base == new.branch;
    if !has_it && now.status == CheckedPrStatus::Open {
        // Of a base that others chose, the run only told which commits of the old one come along. For a
        // base that it is to ask for itself, it is refused with them.
        let can_ask = !new.is_there && had.as_ref() == Some(&goes.base);
        let told = not_to_be_merged(journal.key(), &pull, &goes.base, &new.branch, can_ask);
        println!("{told}");
        journal.note(&format!("its branch has {} in it", new.branch));
    }
    record.settles_its_base(has_it);
    record.apart.base = Some(goes.base);
    found(journal, record, pull, false)
}

/// Whether the forge answered that it does not do what it was asked. After any other failure it may still
/// come to do it.
fn is_final(error: &ForgeError) -> bool {
    let notice = PendingNotice::forge(error, PendingCode::PublicationIncomplete);
    let status = notice.http_status;
    notice.retry_after_seconds.is_none()
        && status.is_some_and(|status| (400..500).contains(&status) && !matches!(status, 408 | 429))
}

#[cfg(test)]
#[path = "standing_tests.rs"]
mod tests;
