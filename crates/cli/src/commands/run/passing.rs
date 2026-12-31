//! The claims that a run which begins from a pull request finds, and the claim of one that goes on in it.
//! There, an item that nobody holds is claimed and its pull request recorded. A claim that its member has in
//! review with that pull request passes to the run, and is theirs again once the run ended before it
//! published anything there.

use std::iter;

use time::OffsetDateTime;

use yw_client::api::{Claim, ClaimOutcome, HeldItem, PassBackRequest, Status, TakeOnRequest};
use yw_domain::handle::Handle;
use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;
use yw_domain::run::start_point::PullWay;
use yw_run::{PublicationAttempt, PublicationPhase, PublicationTarget, State, Workplace};

use super::super::journal::Journal;
use super::super::journal::record::{ClaimStands, LinkedClaim, PullThen, Record, TakenOn};
use super::claims::{
    HELD, begin_claim, claim_on, claims_now, held_already, held_by, managed_owner, remember_claim,
    verify_claims,
};
use super::handoff::review_claim;
use super::lost_claim::{Claims, Lost, Needs};
use super::saved::checkpoint;
use super::tree::pooled;
use crate::commands::check::Governed;
use crate::context::Connection;
use crate::failure::{Failure, Kind, sentence};

/// Who has the item of a run that is to begin from a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ItsClaim {
    /// Nobody.
    Nobodys,
    /// The member who starts the run, in review with the pull request.
    Own(TakenOn),
}

/// Whose claim there is on `item` for a run of `me` that begins from the pull request `then` of the
/// repository `repo`. The branch of a fork is none that a claim names here.
///
/// # Errors
/// The refusal that names who has the item, or who else is at the pull request. No claim passes to a run
/// beside the pull request.
pub(super) fn whose(
    status: &Status,
    me: &Handle,
    item: ItemId,
    then: &PullThen,
    repo: &RepoId,
) -> Result<ItsClaim, Failure> {
    let records = |claim: &Claim| {
        let review = claim.review.as_ref();
        claim.in_review() && review.is_some_and(|review| review.prs.contains(&then.asked.pr))
    };
    let is_there = |claim: &Claim| {
        let is_on_it = claim.branches.get(repo) == Some(&then.branch);
        records(claim) || (is_on_it && !then.from_fork)
    };
    let mut others = status.live.iter().filter(|held| held.claim.holder != *me);
    if let Some(held) = others.find(|held| held.item.id != item && is_there(&held.claim)) {
        return Err(Failure::refused(
            "run_pull_held",
            format!(
                "{} is at {} for #{}, so no run was started from it.",
                held.claim.holder, then.asked.pr, held.item.id
            ),
        ));
    }
    let mut held = status.live.iter().chain(&status.stale);
    let Some(HeldItem { claim, .. }) = held.find(|held| held.item.id == item) else {
        return Ok(ItsClaim::Nobodys);
    };
    if claim.holder != *me {
        return Err(held_by(&claim.holder));
    }
    if let Some(run) = &claim.run {
        return Err(Failure::refused(
            HELD,
            format!("Run {run} has this item for you, so no other was started on it."),
        ));
    }
    if !records(claim) {
        return Err(held_already());
    }
    match then.asked.way {
        PullWay::GoOn => {}
        PullWay::Beside => return Err(held_with(then)),
    }
    Ok(ItsClaim::Own(TakenOn {
        claimed_at: claim.claimed_at,
        renewed_at: claim.renewed_at,
        pull: then.asked.pr.clone(),
        stands: ClaimStands::Asked,
    }))
}

/// That the member has the item in review with the pull request `then`, beside which the run would work.
fn held_with(then: &PullThen) -> Failure {
    let instead = if then.from_fork {
        "Release the item first."
    } else {
        "Have the run go on in the pull request itself, or release the item first."
    };
    Failure::refused(
        HELD,
        format!(
            "You hold this item yourself, in review with {}, so no run was started beside that. {instead}",
            then.asked.pr
        ),
    )
}

/// Has the server say [`whose`] claim there is.
pub(super) async fn who_has(
    connection: &Connection,
    item: ItemId,
    then: &PullThen,
) -> Result<ItsClaim, Failure> {
    let governed = Governed::of(connection, &connection.me)?;
    let status = claims_now(connection).await?;
    let me = &connection.me.member.handle;
    whose(&status, me, item, then, governed.repo())
}

/// Gives the run that is to work at `place` its item and has the claim on that know the pull request
/// `then`, in which it begins. The claims beside it get to know it once the run published something there. A
/// run whose process ended before it wrote down an answer asks the same again.
///
/// # Errors
/// The refusal, or the failure to ask; the run has nothing of it written down as its own then but what
/// it asked for.
pub(super) async fn have_in_pull(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    then: &PullThen,
    place: &Workplace,
) -> Result<(), Failure> {
    let attempt = began_in(record, then, place)?;
    if record.taken_on.is_none() && !record.claim_in_flight {
        match who_has(connection, record.item(), then).await? {
            ItsClaim::Nobodys => {}
            ItsClaim::Own(claim) => record.taken_on = Some(claim),
        }
    }
    if record.taken_on.is_some() {
        take_on(connection, journal, record).await?;
    } else {
        let is_again = record.claim_in_flight;
        let session = begin_claim(connection, journal, record).await?;
        let claimed = claim_on(connection, record, &then.branch, session).await?;
        let is_new = claimed.outcome == ClaimOutcome::New;
        remember_claim(connection, record, claimed).await?;
        if !is_new && !is_again {
            return Err(held_already());
        }
        if let Some(link) = &record.primary {
            let run = managed_owner(record, link.item);
            review_claim(connection, link, &then.asked.pr, &then.branch, run).await?;
        }
    }
    record.acknowledged.insert(record.item());
    record.standing = Some(attempt);
    Ok(())
}

/// The pull request `then` as the run finds it, in which it published nothing.
fn began_in(
    record: &Record,
    then: &PullThen,
    place: &Workplace,
) -> Result<PublicationAttempt, Failure> {
    let run = &record.progress.run;
    let destination = record.destination.as_ref().ok_or_else(|| {
        Failure::refused(
            "run_destination_missing",
            "The run has no recorded publication destination.",
        )
    })?;
    let base = BranchName::parse(&destination.base)
        .map_err(|error| Failure::config("forge_target", sentence(&error.to_string())))?;
    Ok(PublicationAttempt {
        target: PublicationTarget {
            run: run.key().clone(),
            repository: destination.repository.clone(),
            base,
            branch: place.branch.clone(),
            head: then.asked.head.clone(),
            items: iter::once(record.item())
                .chain(record.related.iter().map(|link| link.item))
                .collect(),
            issues: Vec::new(),
            checks: 0,
            unreviewed: true,
            account: None,
            story: None,
        },
        phase: PublicationPhase::BeganIn {
            pull: then.asked.pr.clone(),
        },
    })
}

/// Asks the member for the claim that the run wrote down. That it asks is written down first, as the
/// answer can be lost after the claim passed.
async fn take_on(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
) -> Result<(), Failure> {
    let key = record.progress.run.key().clone();
    let session = match record.claim_session {
        Some(session) => session,
        None => {
            let session = connection.register("cli", key.as_str(), false).await?;
            session.session_id
        }
    };
    record.claim_session = Some(session);
    let in_pool = pooled(record);
    let item = record.item();
    let Some(taken) = &mut record.taken_on else {
        return Ok(());
    };
    taken.stands = ClaimStands::Asked;
    let request = TakeOnRequest {
        session_id: session,
        run: key,
        in_pool,
        claimed_at: taken.claimed_at,
        renewed_at: taken.renewed_at,
        pr: taken.pull.clone(),
    };
    checkpoint(journal, record)?;
    let answer = connection.client.take_on_claim(item, &request).await;
    let (stands, answer) = match answer {
        Ok(passed) => (ClaimStands::Taken, Ok(passed)),
        Err(error) => {
            let failure = not_taken_on(connection.failed(error));
            // Refused, it did not pass, and there is nothing to give back.
            let is_refused = failure.kind == Kind::Refused;
            let stands = if is_refused {
                ClaimStands::Back
            } else {
                ClaimStands::Asked
            };
            (stands, Err(failure))
        }
    };
    if let Some(taken) = &mut record.taken_on {
        taken.stands = stands;
    }
    let passed = answer?;
    record.primary = Some(LinkedClaim {
        item,
        issue: passed.item.external_ref,
        claimed_at: passed.claim.claimed_at,
    });
    Ok(())
}

/// Why a claim did not pass to a run, as the person who started it can act on it.
fn not_taken_on(failure: Failure) -> Failure {
    if failure.code != "server_too_old" {
        return failure;
    }
    Failure::refused(
        "server_too_old",
        "This server is too old to pass your claim to a run. Have it updated, or release the item and start again.",
    )
}

/// Whether the run may have a claim that is to be its member's again: it took that on, ended or waits for
/// them, and published nothing.
pub(in crate::commands::run) fn owes_it_back(record: &Record) -> bool {
    let is_out = record
        .taken_on
        .as_ref()
        .is_some_and(|taken| match taken.stands {
            ClaimStands::Asked | ClaimStands::Taken | ClaimStands::GoesBack => true,
            ClaimStands::Back => false,
        });
    let is_at_rest = match record.progress.run.state() {
        State::Preparing
        | State::Implementing(_)
        | State::Checking
        | State::Reviewing
        | State::Publishing
        | State::Rechecking
        | State::LookingOver
        | State::WaitingForAnswer(_)
        | State::WaitingForCi(_) => false,
        State::WaitingForPerson(_)
        | State::Merged(_)
        | State::Rejected(_)
        | State::Answered
        | State::Failed(_)
        | State::Stopped => true,
    };
    is_out && is_at_rest && !record.is_published()
}

/// Whether the server says by this refusal that the claim is not the run's to give back: it is gone, or
/// another's.
fn settles_it(code: &str) -> bool {
    matches!(code, "no_claim" | "not_holder")
}

/// Gives the member their claim back where the run [owes](owes_it_back) it.
///
/// # Errors
/// The server did not answer; the run owes it still.
pub(super) async fn give_back(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
) -> Result<(), Failure> {
    if !owes_it_back(record) {
        return Ok(());
    }
    let Some(claimed_at) = stand(record, ClaimStands::GoesBack) else {
        return Ok(());
    };
    checkpoint(journal, record)?;
    hand_back(connection, record, claimed_at).await?;
    stand(record, ClaimStands::Back);
    checkpoint(journal, record)
}

/// Writes down whose the claim is; when that began.
fn stand(record: &mut Record, stands: ClaimStands) -> Option<OffsetDateTime> {
    let taken = record.taken_on.as_mut()?;
    taken.stands = stands;
    Some(taken.claimed_at)
}

/// Has the server know the claim of `claimed_at` on the run's item as its member's.
pub(super) async fn hand_back(
    connection: &Connection,
    record: &Record,
    claimed_at: OffsetDateTime,
) -> Result<(), Failure> {
    let run = record.progress.run.key().clone();
    let request = PassBackRequest { run, claimed_at };
    let answer = connection
        .client
        .pass_claim_back(record.item(), &request)
        .await;
    match answer {
        Err(error) if !settles_it(error.code()) => Err(connection.failed(error)),
        Ok(_) | Err(_) => Ok(()),
    }
}

/// Gives the claim back as [`give_back`], and leaves it owed when that fails: whoever looks at the runs of
/// this machine next tries again.
pub(super) async fn give_back_or_owe(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
) {
    if let Err(failure) = give_back(connection, journal, record).await {
        tracing::debug!(code = failure.code, "a claim is still to be given back");
        journal.note("claim_not_given_back");
    }
}

/// Gives back what the run in `journal` still owes its member. A run that a process has in hand is left
/// to that.
pub(in crate::commands::run) async fn give_back_later(connection: &Connection, journal: &Journal) {
    let driving = journal.settle().unwrap_or_else(|error| {
        tracing::debug!(%error, "a run that owes a claim could not be locked");
        None
    });
    let (Some(_driving), Ok(mut record)) = (driving, journal.read()) else {
        return;
    };
    give_back_or_owe(connection, journal, &mut record).await;
}

/// Checks that the claims of a run that waits for its person are there for it to go on by the command
/// `again`: its own, or the one it gave back to them.
///
/// # Errors
/// The refusal that says that one is not.
pub(super) async fn verify_for_more(
    connection: &Connection,
    record: &Record,
    again: &str,
) -> Result<(), Failure> {
    if record.gave_its_claim_back() {
        given_back(connection, record, again).await?;
    }
    verify_claims(connection, record, again).await
}

/// The claim that the run gave back, as its member has it now, for the run to go on by the command `again`.
async fn given_back(
    connection: &Connection,
    record: &Record,
    again: &str,
) -> Result<TakenOn, Failure> {
    let governed = Governed::of(connection, &connection.me)?;
    let status = claims_now(connection).await?;
    let (me, item) = (&connection.me.member.handle, record.item());
    let claims = Claims {
        status: &status,
        me,
    };
    let refused = |lost: &Lost| claims.does_not_go_on(record, item, lost, again);
    let (Some(taken), Some(then)) = (&record.taken_on, record.begins_in()) else {
        return Err(refused(&Lost::Unwritten));
    };
    let link = LinkedClaim {
        item,
        issue: None,
        claimed_at: taken.claimed_at,
    };
    if let Some(lost) = claims.lost(&link, None, Needs::InReview(&then.asked.pr)) {
        return Err(refused(&lost));
    }
    match whose(&status, me, item, then, governed.repo())? {
        ItsClaim::Own(now) => Ok(now),
        ItsClaim::Nobodys => Err(refused(&Lost::Gone)),
    }
}

/// Takes on again the claim that the run gave back, for work that goes on by the command `again`.
///
/// # Errors
/// The refusal when its member has it no more or it does not pass, or the failure to ask.
pub(super) async fn take_again(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    again: &str,
) -> Result<(), Failure> {
    if !record.gave_its_claim_back() {
        return Ok(());
    }
    record.taken_on = Some(given_back(connection, record, again).await?);
    take_on(connection, journal, record).await?;
    checkpoint(journal, record)
}

#[cfg(test)]
#[path = "passing_tests.rs"]
mod tests;
