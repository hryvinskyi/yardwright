//! The claims of a run on the items it works on: taken, written down, confirmed and given back.

use std::collections::BTreeMap;

use yw_client::api::{
    Claim, ClaimOutcome, ClaimRequest, Claimed, Issue, ItemDetail, OwnedClaim, RunReviewIdentity,
    Status,
};
use yw_domain::handle::Handle;
use yw_domain::ids::{ItemId, SessionId};
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;

use super::super::journal::Journal;
use super::super::journal::record::{LinkedClaim, Record};
use super::lost_claim::{Claims, Lost, Needs};
use super::passing::hand_back;
use super::resume::Aim;
use super::saved::checkpoint;
use super::tree::{confirm_slot, pooled};
use crate::commands::work::branch::{self, NamedBranch};
use crate::context::{Connection, Context};
use crate::failure::Failure;

/// Somebody has the item of a run that was to start.
pub(super) const HELD: &str = "run_item_held";

/// Whether nobody holds the item. To the server a second claim of one member is a renewal, so a run
/// that nobody watches start asks before it claims.
///
/// # Errors
/// The refusal that names the holder, or the failure to ask.
pub(super) async fn unclaimed(connection: &Connection, item: ItemId) -> Result<(), Failure> {
    let detail = connection
        .client
        .item(item)
        .await
        .map_err(|error| connection.failed(error))?;
    match detail.claim {
        None => Ok(()),
        Some(claim) if claim.holder == connection.me.member.handle => Err(held_already()),
        Some(claim) => Err(held_by(&claim.holder)),
    }
}

pub(super) fn held_by(holder: &Handle) -> Failure {
    Failure::refused(
        HELD,
        format!("{holder} holds this item, so no run was started on it."),
    )
}

pub(super) fn held_already() -> Failure {
    Failure::refused(
        HELD,
        "You hold this item yourself, so no run was started on it. Record your pull request on it and start a run in that, or release it first.",
    )
}

/// Saves the session before a request can open a claim whose response might be lost.
pub(super) async fn begin_claim(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
) -> Result<SessionId, Failure> {
    let session = match record.claim_session {
        Some(session) => session,
        None => {
            connection
                .register("cli", record.progress.run.key().as_str(), false)
                .await?
                .session_id
        }
    };
    record.claim_session = Some(session);
    record.claim_in_flight = true;
    checkpoint(journal, record)?;
    Ok(session)
}

/// Claims the item of a run that was held up again: nothing renewed the claim while the run waited
/// for the person, and no pull request is opened under a stale one.
pub(super) async fn claim_held_up(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    ctx: &Context,
) -> Result<(), Failure> {
    if record.progress.run.held_up().is_none() {
        return Ok(());
    }
    confirm_slot(connection, ctx, record).await?;
    let again = Aim::GoOn.command(record.progress.run.key());
    verify_waiting_claims(connection, record, &again).await?;
    let session = begin_claim(connection, journal, record).await?;
    let claimed = claim(connection, record, session).await?;
    remember_claim(connection, record, claimed).await?;
    checkpoint(journal, record)
}

/// Claims the run's item, or claims it again, with its areas and the branch of its tree.
pub(super) async fn claim(
    connection: &Connection,
    record: &Record,
    session: SessionId,
) -> Result<Claimed, Failure> {
    let Some(place) = record.progress.run.workplace() else {
        return Err(Failure::config(
            "no_workplace",
            "the run has no tree to claim the item for",
        ));
    };
    claim_on(connection, record, &place.branch, session).await
}

/// Claims the run's item with its areas, and with `branch` where the run changes the code. One that only answers
/// puts nothing there, and its name was not looked for at the remote, where somebody can have such a branch.
pub(super) async fn claim_on(
    connection: &Connection,
    record: &Record,
    branch: &BranchName,
    session: SessionId,
) -> Result<Claimed, Failure> {
    let branches = if record.progress.run.may_work() {
        let named = NamedBranch::parse(branch.as_str())
            .map_err(|error| Failure::config("invalid_branch", error.to_string()))?;
        branch::branches(&[named], connection, &connection.me)?
    } else {
        BTreeMap::new()
    };
    let request = ClaimRequest {
        session_id: session,
        areas: record.areas.clone(),
        wide: None,
        kind: None,
        branches,
    };
    if pooled(record) {
        connection
            .client
            .claim_for_run(record.item(), &request, record.progress.run.key().as_str())
            .await
    } else {
        connection.client.claim(record.item(), &request).await
    }
    .map_err(|error| connection.failed(error))
}

pub(super) async fn remember_claim(
    connection: &Connection,
    record: &mut Record,
    claimed: Claimed,
) -> Result<(), Failure> {
    let item = record.item();
    let old_issue = record.primary.as_ref().and_then(|link| link.issue.clone());
    let ownership = OwnedClaim {
        session_id: claimed.claim.session_id,
        claimed_at: claimed.claim.claimed_at,
    };
    record.primary_ownership = (claimed.outcome == ClaimOutcome::New
        || record.primary_ownership == Some(ownership))
    .then_some(ownership);
    record.claim_in_flight = false;
    record.primary = Some(LinkedClaim {
        item,
        issue: old_issue,
        claimed_at: claimed.claim.claimed_at,
    });
    let issue = match claimed.issue {
        Some(Issue::Opened { reference, .. }) => Some(reference),
        Some(Issue::Pending(_)) | None => match claimed.item {
            Some(item) => item.external_ref,
            None => {
                connection
                    .client
                    .item(item)
                    .await
                    .map_err(|error| connection.failed(error))?
                    .item
                    .external_ref
            }
        },
    };
    if let Some(primary) = &mut record.primary {
        primary.issue = issue;
    }
    Ok(())
}

pub(super) fn linked(detail: ItemDetail, claim: Claim) -> LinkedClaim {
    LinkedClaim {
        item: detail.item.id,
        issue: detail.item.external_ref,
        claimed_at: claim.claimed_at,
    }
}

/// The run as the server knows the owner of the claim on `item`; none for a claim that is its member's
/// own.
pub(super) fn managed_owner(record: &Record, item: ItemId) -> Option<&str> {
    let is_the_runs = item == record.item() && pooled(record) && !record.gave_its_claim_back();
    is_the_runs.then(|| record.progress.run.key().as_str())
}

/// The claims that the server has now.
pub(super) async fn claims_now(connection: &Connection) -> Result<Status, Failure> {
    let status = connection.client.status().await;
    status.map_err(|error| connection.failed(error))
}

/// Checks that the claims of the run are there for it to go on by the command `again`.
///
/// # Errors
/// The refusal that says what became of one, and what its person can do.
pub(super) async fn verify_claims(
    connection: &Connection,
    record: &Record,
    again: &str,
) -> Result<(), Failure> {
    verify_recorded_claims(connection, record, Needs::Live, again).await
}

/// The same of a run whose agent waited for a person.
pub(super) async fn verify_waiting_claims(
    connection: &Connection,
    record: &Record,
    again: &str,
) -> Result<(), Failure> {
    // No claim is renewed while an agent waits for a person. The answer renews the run's own one;
    // a related one that went stale has to be claimed again before the pull request can be made.
    verify_recorded_claims(connection, record, Needs::Held, again).await
}

/// The same of a run that has the answer its agent waited for, and that its person has go on. The
/// run claims its item once more before it does, so it needs only that nobody else has it.
pub(super) async fn verify_answered_claims(
    connection: &Connection,
    record: &Record,
    again: &str,
) -> Result<(), Failure> {
    let needs = Needs::Free(record.claim_session);
    verify_recorded_claims(connection, record, needs, again).await
}

async fn verify_recorded_claims(
    connection: &Connection,
    record: &Record,
    needs_its_own: Needs<'_>,
    again: &str,
) -> Result<(), Failure> {
    let status = claims_now(connection).await?;
    let claims = Claims {
        status: &status,
        me: &connection.me.member.handle,
    };
    let refused = |item, lost: &Lost| Err(claims.does_not_go_on(record, item, lost, again));
    if record.primary.is_none() {
        return refused(record.item(), &Lost::Unwritten);
    }
    for link in record.primary.iter().chain(&record.related) {
        let needs = if record.primary.as_ref() == Some(link) {
            needs_its_own
        } else {
            Needs::Live
        };
        let run = managed_owner(record, link.item);
        if let Some(lost) = claims.lost(link, run, needs) {
            return refused(link.item, &lost);
        }
    }
    Ok(())
}

pub(super) fn review_identity(link: &LinkedClaim, pull: &PrRef) -> RunReviewIdentity {
    RunReviewIdentity {
        pr: pull.clone(),
        claimed_at: link.claimed_at,
    }
}

pub(super) async fn release_primary(
    connection: &Connection,
    record: &Record,
) -> Result<(), Failure> {
    let item = record.item();
    if let Some(owner) = &record.primary_ownership {
        match connection.client.release_owned(item, owner).await {
            Ok(_) => return Ok(()),
            // One that waits in review already is not released: its member has it.
            Err(error) if error.code() == "no_claim" && record.begins_in().is_some() => {
                return match hand_back(connection, record, owner.claimed_at).await {
                    // Such a server gives no claim back, now or later.
                    Err(failure) if failure.code == "server_too_old" => Ok(()),
                    done => done,
                };
            }
            Err(error) if error.code() == "no_claim" => {}
            Err(error) => return Err(connection.failed(error)),
        }
    }
    // The server checks acquisition history before releasing a claim using its session alone.
    if let Some(session) = record.claim_session
        && (record.claim_in_flight || record.primary_ownership.is_none())
        && let Err(error) = connection.client.release_acquired(item, session).await
        && error.code() != "no_claim"
    {
        return Err(connection.failed(error));
    }
    Ok(())
}
