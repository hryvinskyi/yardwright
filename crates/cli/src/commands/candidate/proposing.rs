//! Proposing a candidate that passed its check to those who may approve it.

use std::ffi::OsString;
use std::fmt::Display;
use std::time::Duration;

use yw_candidate::{Revision, Verdict};
use yw_client::api::{DecidedProposal, ProposalStage};
use yw_client::git_dirs::GitDirs;
use yw_domain::commit::CommitSha;
use yw_domain::ids::ProposalId;
use yw_domain::item::{ExternalRef, ItemKey};
use yw_domain::proposal::{
    ByHand, CandidateDigest, LeftOut, ProposedBase, ProposedCandidate, ProposedChange,
    ProposedCheck, ProposedName,
};
use yw_domain::recipient::RecipientName;
use yw_domain::run::foreign_line::ForeignLine;
use yw_domain::run::story::plain_line;
use yw_domain::session::HostName;
use yw_run_local::{
    CANDIDATE_VAR, ReleaseProgram, ReleaseProgramRefused, ReleasePublication, Trees, done_by_hand,
};

use super::checkout::{checkout_around, git_failed};
use super::deciding::{not_done, not_within};
use super::journal::Journals;
use super::left_out::compared;
use super::proposed::text;
use super::record::Record;
use super::release_file::scenario_called;
use super::shown::ShownChange;
use crate::built_in::finder;
use crate::commands::trees_root::runs_root;
use crate::context::Context;
use crate::failure::{Failure, sentence};

/// Proposes the candidate whose name begins with `start`, as it was checked on this machine, and says what it
/// lacks of the version before it. The proposal that it has then, also when it had that before.
///
/// # Errors
/// A [`Failure`] when it did not pass, nothing here can publish it, or the server does not take it.
pub(super) async fn propose(start: &str, ctx: &Context) -> Result<ProposalId, Failure> {
    not_within(&[CANDIDATE_VAR], ctx)?;
    let dirs = checkout_around(ctx)?;
    let record = Journals::of(&dirs, ctx)?.beginning_with(start)?.record()?;
    let checkout = dirs.work_tree();
    let trees = Trees::new(checkout, &runs_root(checkout));
    let commit = passed(&record, &trees)?;
    let mut proposed = publishable(&record, commit, &trees, &dirs, ctx)?.proposed;
    let connection = ctx.connect().await?;
    proposed.leaves_out = compared(&proposed, checkout, &connection, ctx).await;
    let decided = connection.client.propose(&proposed).await;
    let decided = decided.map_err(|error| not_done(&connection, error))?;
    ctx.printer.show(&decided, || {
        let next = next_step(&decided, proposed.leaves_out.as_ref());
        format!("{}\n\n{next}", text(&decided.shown))
    });
    Ok(decided.shown.proposal.id)
}

/// How it goes on with a candidate that was `decided` to be proposed, and was `compared` with the version
/// before it for that.
fn next_step(decided: &DecidedProposal, compared: Option<&LeftOut>) -> String {
    let shown = &decided.shown;
    let id = shown.proposal.candidate.short();
    if decided.changed {
        return format!("It is proposed. To approve it: yw candidate approve {id}");
    }
    if shown.overtaken.is_some() {
        return format!(
            "It was proposed before, and nobody can publish it from that proposal any more. Take it back first, then propose it again: yw candidate withdraw {id}"
        );
    }
    let is_begun = match shown.proposal.state {
        ProposalStage::Waiting | ProposalStage::Approved => false,
        ProposalStage::Publishing | ProposalStage::Closed => true,
    };
    let is_new = compared.is_some() && compared != shown.proposed.leaves_out.as_ref();
    if is_begun || !is_new {
        return "It was proposed before, and that proposal stands.".to_owned();
    }
    format!(
        "It was proposed before, and that proposal stands with what it was compared to then. To propose it with the comparison of now, take it back first, and an approval that it has goes with it: yw candidate withdraw {id}"
    )
}

/// A candidate that was checked here, with what publishes it as the project says now.
pub(super) struct Publishable {
    /// The candidate as it is proposed.
    pub(super) proposed: ProposedCandidate,
    /// The program that publishes it.
    pub(super) program: ReleaseProgram,
    /// How long its version has to work after the request was accepted.
    pub(super) time: Duration,
}

/// The candidate of the `record`, whose changes make the `commit`.
///
/// # Errors
/// A [`Failure`] when nothing publishes it, or it cannot stand in a proposal.
pub(super) fn publishable(
    record: &Record,
    commit: CommitSha,
    trees: &Trees,
    dirs: &GitDirs,
    ctx: &Context,
) -> Result<Publishable, Failure> {
    let candidate = &record.candidate;
    let publication = scenario_called(&candidate.name, dirs)?.publication;
    let publication = publication.ok_or_else(|| {
        Failure::config(
            "nothing_publishes",
            format!(
                "Nothing says how {} is published. Name the program in [candidates.publication] of release.toml.",
                candidate.name
            ),
        )
    })?;
    let terminal = |name: &str| ctx.var(name).map(OsString::from);
    let program = ReleaseProgram::find(&publication, trees, &finder(), &terminal)
        .map_err(|why| unusable(&why))?;
    let by_hand = by_hand(&publication, record, trees)?;
    let changes = candidate.changes.iter().map(change);
    let checks = record.checks.iter().map(|step| named(&step.name));
    let proposed = ProposedCandidate {
        candidate: said(candidate.id.as_str(), CandidateDigest::parse)?,
        name: named(&candidate.name)?,
        recipient: said(&candidate.recipient, RecipientName::parse)?,
        base: ProposedBase {
            name: named(&candidate.base.name)?,
            commit: commit_of(&candidate.base.revision)?,
        },
        commit,
        changes: changes.collect::<Result<_, _>>()?,
        check: ProposedCheck {
            by: checks.collect::<Result<_, _>>()?,
            at: record.tried_at.unwrap_or(record.began_at),
            host: said(&record.machine.name, HostName::parse_seen)?,
        },
        way: program.way().clone(),
        way_back: publication.way_back,
        by_hand,
        leaves_out: None,
    };
    Ok(Publishable {
        proposed,
        program,
        time: publication.time,
    })
}

/// That nothing can be published by the program that the file names. What its manifest says, and what the file sets
/// it to, is told here alone.
pub(super) fn unusable(why: &ReleaseProgramRefused) -> Failure {
    let failure = Failure::config("publication_unusable", sentence(&why.to_string()));
    match why {
        ReleaseProgramRefused::Unfit { .. } => {
            failure.telling("The program that publishes cannot be used.")
        }
        ReleaseProgramRefused::Settings(_) => {
            failure.telling("The program that publishes does not take its settings.")
        }
        ReleaseProgramRefused::Untold(_) => {
            failure.telling("The program that publishes cannot be told from others.")
        }
        ReleaseProgramRefused::Trees(_)
        | ReleaseProgramRefused::Folders(_)
        | ReleaseProgramRefused::NotGiven(_)
        | ReleaseProgramRefused::NotAsked(_)
        | ReleaseProgramRefused::NotExported(_)
        | ReleaseProgramRefused::Changed => failure,
    }
}

/// The commit that the changes of the `record` make, when they passed and it is still here.
///
/// # Errors
/// `candidate_not_passed`; a [`Failure`] when git cannot say.
pub(super) fn passed(record: &Record, trees: &Trees) -> Result<CommitSha, Failure> {
    let id = record.candidate.id.short();
    if !matches!(record.verdict, Some(Verdict::Passed)) {
        return Err(not_passed(format!(
            "Candidate {id} did not pass its last check here. What came of that: yw candidate report {id}"
        )));
    }
    let commit = joined(record)?;
    if trees.is_here(&commit).map_err(|error| git_failed(&error))? {
        return Ok(commit);
    }
    Err(not_joined(record))
}

/// The commit that the changes of the `record` make, whatever its check showed.
///
/// # Errors
/// `candidate_not_passed` when no trial joined all of them.
pub(super) fn joined(record: &Record) -> Result<CommitSha, Failure> {
    record
        .whole()
        .map_or_else(|| Err(not_joined(record)), commit_of)
}

fn not_joined(record: &Record) -> Failure {
    not_passed(format!(
        "The commit that the changes of candidate {} make is not here any more. Check them again: yw candidate check {}",
        record.candidate.id.short(),
        record.candidate.name
    ))
}

fn not_passed(message: String) -> Failure {
    Failure::refused("candidate_not_passed", message)
}

/// What a person does when the version of the candidate of the `record` is taken back.
fn by_hand(
    publication: &ReleasePublication,
    record: &Record,
    trees: &Trees,
) -> Result<Vec<ByHand>, Failure> {
    let candidate = &record.candidate;
    let joined = candidate.changes.iter();
    let joined: Vec<_> = joined.map(|one| (&one.name, &one.revision)).collect();
    let by_hand = done_by_hand(
        trees,
        &publication.by_hand,
        &candidate.base.revision,
        &joined,
    );
    by_hand.map_err(|error| git_failed(&error))
}

fn change(change: &ShownChange) -> Result<ProposedChange, Failure> {
    Ok(ProposedChange {
        name: named(change.name.as_str())?,
        revision: commit_of(&change.revision)?,
        title: ForeignLine::of(&change.title),
        item: change.item.as_deref().map_or(Ok(None), reference)?,
        adds: u32::try_from(change.adds).unwrap_or(u32::MAX),
    })
}

/// The name that the item has outside the server.
fn reference(item: &str) -> Result<Option<ExternalRef>, Failure> {
    match ItemKey::parse(item) {
        Ok(ItemKey::External(_)) => said(item, ExternalRef::parse_seen).map(Some),
        Ok(ItemKey::Local(_)) | Err(_) => Ok(None),
    }
}

fn commit_of(revision: &Revision) -> Result<CommitSha, Failure> {
    said(revision.as_str(), CommitSha::parse_full)
}

fn named(text: &str) -> Result<ProposedName, Failure> {
    said(text, ProposedName::parse)
}

/// What `read` makes of `text`.
fn said<T, E: Display>(text: &str, read: impl Fn(&str) -> Result<T, E>) -> Result<T, Failure> {
    read(text).map_err(|why| {
        let message = format!("'{}' cannot stand in a proposal: {why}.", plain_line(text));
        Failure::config("candidate_not_proposable", message)
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::testing::{proposal, shown};
    use super::*;

    #[test]
    fn whoever_proposes_it_again_is_advised_to_take_it_back_only_for_a_new_comparison() {
        let since = |digit: char| json!({"since": digit.to_string().repeat(64), "base": null, "changes": []});
        let stands = |state: &str, compared: Option<&LeftOut>| {
            let shown = shown(&json!({
                "proposal": proposal('1', &json!({"state": state})),
                "proposed": {"leaves_out": since('b')},
            }));
            let changed = false;
            next_step(&DecidedProposal { shown, changed }, compared)
        };
        let then: LeftOut = serde_json::from_value(since('b')).unwrap();
        let now: LeftOut = serde_json::from_value(since('d')).unwrap();
        let again = "It was proposed before, and that proposal stands.";
        assert_eq!(stands("waiting", Some(&then)), again);
        assert_eq!(stands("waiting", None), again);
        assert_eq!(stands("publishing", Some(&now)), again);
        for state in ["waiting", "approved"] {
            let told = stands(state, Some(&now));
            let advice = "an approval that it has goes with it: yw candidate withdraw 111111111111";
            assert!(told.ends_with(advice), "{told}");
        }
    }

    #[test]
    fn whoever_proposes_an_overtaken_candidate_again_is_not_told_that_its_proposal_stands() {
        let overtaken = json!({"version": null, "at": "2026-03-02T12:00:00Z"});
        let state = json!({"state": "waiting"});
        let shown = shown(&json!({"proposal": state, "overtaken": overtaken}));
        let changed = false;
        assert_eq!(
            next_step(&DecidedProposal { shown, changed }, None),
            "It was proposed before, and nobody can publish it from that proposal any more. Take it back first, then propose it again: yw candidate withdraw aaaaaaaaaaaa"
        );
    }

    #[test]
    fn whoever_proposes_is_told_of_the_item_that_holds_what_nobody_sees() {
        let with = |item: &str| {
            let shown = json!({
                "name": "#42",
                "revision": "2".repeat(40),
                "adds": 1,
                "title": "Taxes",
                "item": item,
                "needs": [],
            });
            change(&serde_json::from_value(shown).unwrap())
        };
        let item = with("gh:acme/widgets#7").unwrap().item;
        assert_eq!(item.unwrap().to_string(), "gh:acme/widgets#7");
        assert!(with("7").unwrap().item.is_none());
        let refused = with("desk:7\u{200b}").unwrap_err();
        assert_eq!(refused.code, "candidate_not_proposable");
        assert!(
            refused.message.contains("'desk:7' cannot stand"),
            "{}",
            refused.message
        );
    }
}
