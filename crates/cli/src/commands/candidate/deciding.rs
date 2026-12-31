//! What a person decides on a proposed candidate.

use std::fmt::Write as _;

use yw_client::ClientError;
use yw_client::api::{DecidedProposal, ProposalStage, ShownProposal};
use yw_domain::proposal::{CandidateStart, ProposalEnd, ProposalWords};
use yw_run_local::{CANDIDATE_VAR, RUN_VAR};

use super::proposed::{overtaken_by, text};
use crate::commands::consent::agreed;
use crate::context::{Connection, Context};
use crate::failure::{Failure, Kind};

/// What the server refuses because the command names what is not there, or cannot be sent.
const ASKED_WRONGLY: [&str; 6] = [
    "ambiguous_candidate",
    "unknown_recipient",
    "recipient_written_otherwise",
    "proposal_incomplete",
    "proposal_too_large",
    "withdrawal_needs_words",
];

/// Approves the candidate whose name begins with `start`, once the person has seen all of it and agreed;
/// `is_agreed` says that they did so before. One that somebody approved already stays as it is.
///
/// # Errors
/// A [`Failure`] when they do not agree, or the server refuses it.
pub(super) async fn approve(
    start: &CandidateStart,
    is_agreed: bool,
    ctx: &Context,
) -> Result<(), Failure> {
    not_within(&[RUN_VAR, CANDIDATE_VAR], ctx)?;
    let connection = ctx.connect().await?;
    let shown = found(&connection, start).await?;
    let is_open = is_open(shown.proposal.state);
    let decided = if is_open && shown.approval_stands {
        let changed = false;
        Ok(DecidedProposal { shown, changed })
    } else {
        if is_open && shown.overtaken.is_none() {
            let question = format!(
                "{}\n\nWhoever approves this lets exactly these commits be published to {} in this way.",
                text(&shown),
                shown.proposal.recipient
            );
            agreed(&question, is_agreed, ctx)?;
        }
        connection.client.approve_proposal(shown.proposal.id).await
    };
    told(&connection, decided, ctx, approved)
}

/// What becomes of a candidate once it was `decided` to approve it.
fn approved(decided: &DecidedProposal) -> String {
    let proposal = &decided.shown.proposal;
    let id = proposal.candidate.short();
    let before = proposal.approved.as_ref().filter(|_| !decided.changed);
    let is_done = before.map_or_else(
        || "is approved".to_owned(),
        |approved| format!("was approved by {} before", approved.by),
    );
    let mut text = format!("Candidate {id} {is_done}.");
    match &decided.shown.overtaken {
        Some(last) => overtaken_by(&mut text, last, proposal),
        None => {
            let _ = write!(text, " To publish it: yw candidate publish {id}");
        }
    }
    text
}

/// Declines the candidate whose name begins with `start`, and says `why`.
///
/// # Errors
/// A [`Failure`] when the server refuses it.
pub(super) async fn decline(
    start: &CandidateStart,
    why: &ProposalWords,
    ctx: &Context,
) -> Result<(), Failure> {
    not_within(&[CANDIDATE_VAR], ctx)?;
    let connection = ctx.connect().await?;
    let shown = found(&connection, start).await?;
    let decided = connection
        .client
        .decline_proposal(shown.proposal.id, why)
        .await;
    told(&connection, decided, ctx, |decided| {
        let id = decided.shown.proposal.candidate.short();
        if decided.changed {
            format!("Candidate {id} is declined.")
        } else {
            format!("You declined candidate {id} before.")
        }
    })
}

/// Takes the proposal of the candidate whose name begins with `start` back, and says `why`. Once its
/// publication began, the person has to agree, or have done so before as `is_agreed` says.
///
/// # Errors
/// A [`Failure`] when they do not agree, or the server refuses it.
pub(super) async fn withdraw(
    start: &CandidateStart,
    why: Option<&ProposalWords>,
    is_agreed: bool,
    ctx: &Context,
) -> Result<(), Failure> {
    not_within(&[CANDIDATE_VAR], ctx)?;
    let connection = ctx.connect().await?;
    let shown = found(&connection, start).await?;
    let proposal = &shown.proposal;
    if why.is_some() && matches!(proposal.state, ProposalStage::Publishing) {
        let id = proposal.candidate.short();
        let question = format!(
            "{}\n\nIts publication began, and nobody knows how it ended. When you give it up, {} is free for another candidate. When candidate {id} is proposed again, its publication gets another key, by which the program cannot see what it did for this one: it may do that a second time.",
            text(&shown),
            proposal.recipient
        );
        agreed(&question, is_agreed, ctx)?;
    }
    let outside = shown.outside.as_ref();
    let decided = (connection.client)
        .withdraw_proposal(proposal.id, why, outside)
        .await;
    told(&connection, decided, ctx, |decided| {
        let id = decided.shown.proposal.candidate.short();
        if !decided.changed {
            return format!("You took the proposal of candidate {id} back before.");
        }
        let end = decided.shown.proposal.end.as_ref();
        if matches!(end, Some(ProposalEnd::Failed { .. })) {
            format!(
                "The publication of candidate {id} is given up. Look at the recipient yourself: yw does not know what works there."
            )
        } else {
            format!("The proposal of candidate {id} is taken back.")
        }
    })
}

/// That a proposal can still be decided on.
const fn is_open(stage: ProposalStage) -> bool {
    match stage {
        ProposalStage::Waiting | ProposalStage::Approved | ProposalStage::Publishing => true,
        ProposalStage::Closed => false,
    }
}

/// The proposal of the candidate whose name begins with `start`.
///
/// # Errors
/// A [`Failure`] when there is none, or the server cannot say.
pub(super) async fn found(
    connection: &Connection,
    start: &CandidateStart,
) -> Result<ShownProposal, Failure> {
    let shown = connection.client.proposal_of(start).await;
    shown.map_err(|error| {
        let failure = not_done(connection, error);
        if failure.code != "not_found" {
            return failure;
        }
        Failure::config(
            "no_such_proposal",
            format!(
                "No candidate that was proposed begins with {start}. All of them: yw candidate proposals --all"
            ),
        )
    })
}

/// Prints what was `decided`, in the words that `said` finds for a person.
fn told(
    connection: &Connection,
    decided: Result<DecidedProposal, ClientError>,
    ctx: &Context,
    said: impl Fn(&DecidedProposal) -> String,
) -> Result<(), Failure> {
    let decided = decided.map_err(|error| not_done(connection, error))?;
    ctx.printer.show(&decided, || said(&decided));
    Ok(())
}

/// That the server did not do what a command asked of a proposal.
pub(super) fn not_done(connection: &Connection, error: ClientError) -> Failure {
    let failure = connection.failed(error);
    if ASKED_WRONGLY.contains(&failure.code.as_str()) {
        Failure {
            kind: Kind::Config,
            ..failure
        }
    } else {
        failure
    }
}

/// Refuses where one of the `variables` says that a run or the check of a candidate gave the command: these
/// run the code of the changes that are decided on.
///
/// # Errors
/// `not_from_here`.
pub(super) fn not_within(variables: &[&str], ctx: &Context) -> Result<(), Failure> {
    let Some(name) = variables.iter().find(|name| ctx.var(name).is_some()) else {
        return Ok(());
    };
    Err(Failure::refused(
        "not_from_here",
        format!(
            "{name} is set here, so a run or the check of a candidate gave this command. A person decides on candidates, in a terminal of their own."
        ),
    ))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::testing::shown;
    use super::*;

    #[test]
    fn whoever_approves_an_overtaken_candidate_is_not_sent_to_publish_it() {
        let state = json!({"state": "approved"});
        let approve = |overtaken| {
            let shown = shown(&json!({"proposal": state, "overtaken": overtaken}));
            let changed = false;
            approved(&DecidedProposal { shown, changed })
        };
        assert_eq!(
            approve(json!(null)),
            "Candidate aaaaaaaaaaaa was approved by alice before. To publish it: yw candidate publish aaaaaaaaaaaa"
        );
        let told = approve(json!({"version": "1.5.0", "at": "2026-03-02T12:00:00Z"}));
        assert!(!told.contains("yw candidate publish"), "{told}");
        assert!(
            told.ends_with(
                "yw candidate withdraw aaaaaaaaaaaa, then yw candidate propose aaaaaaaaaaaa"
            ),
            "{told}"
        );
    }
}
