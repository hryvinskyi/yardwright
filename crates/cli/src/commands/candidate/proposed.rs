//! Proposed candidates as a person is told of them.

use std::fmt::Write as _;

use yw_client::api::{CandidateProposal, CandidateProposals, ProposalStage, ShownProposal};
use yw_domain::commit::CommitSha;
use yw_domain::handle::Handle;
use yw_domain::proposal::{
    ByHand, CandidateStart, ProposalEnd, ProposalWords, ProposedChange, PublicationFault,
};

use super::deciding::{found, not_done};
use super::shown::counted;
use crate::context::Context;
use crate::failure::Failure;
use crate::output::moment;

/// How much of a commit's name a person is shown.
const SHORT: usize = 12;

/// Lists the proposals that are open; with `all`, the closed ones too.
///
/// # Errors
/// A [`Failure`] when the server cannot say.
pub(super) async fn list(all: bool, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let listed = connection.client.proposals(all).await;
    let listed = listed.map_err(|error| not_done(&connection, error))?;
    ctx.printer.show(&listed, || lines(&listed, all));
    Ok(())
}

/// Shows the proposal of the candidate whose name begins with `start`.
///
/// # Errors
/// A [`Failure`] when there is none, or the server cannot say.
pub(super) async fn show(start: &CandidateStart, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let shown = found(&connection, start).await?;
    ctx.printer.show(&shown, || text(&shown));
    Ok(())
}

fn lines(listed: &CandidateProposals, all: bool) -> String {
    let proposals = &listed.proposals;
    if proposals.is_empty() {
        let none = if all {
            "No candidate was proposed."
        } else {
            "No candidate waits to be approved or published. Those that are decided on: yw candidate proposals --all"
        };
        return none.to_owned();
    }
    let lines: Vec<String> = proposals.iter().map(line).collect();
    lines.join("\n")
}

fn line(proposal: &CandidateProposal) -> String {
    let CandidateProposal {
        candidate,
        name,
        recipient,
        changes,
        by,
        at,
        ..
    } = proposal;
    format!(
        "{} {name} for {recipient}: {}; {}, proposed by {by}, {}",
        candidate.short(),
        stands(proposal),
        counted(u64::try_from(*changes).unwrap_or(u64::MAX), "change"),
        moment(*at)
    )
}

/// Where a proposal stands, in a few words.
pub(super) fn stands(proposal: &CandidateProposal) -> String {
    let approved = proposal.approved.as_ref();
    let approved = approved.map_or_else(
        || "approved".to_owned(),
        |approved| format!("approved by {}", approved.by),
    );
    match proposal.state {
        ProposalStage::Waiting => "waits to be approved".to_owned(),
        ProposalStage::Approved => approved,
        ProposalStage::Publishing => format!("{approved}, its publication began"),
        ProposalStage::Closed => {
            let end = proposal.end.as_ref().map_or("closed".to_owned(), ended);
            match &proposal.closed {
                Some(closed) => format!("{end} ({}, {})", closed.by, moment(closed.at)),
                None => end,
            }
        }
    }
}

/// How a proposal ended, in a few words.
fn ended(end: &ProposalEnd) -> String {
    match end {
        ProposalEnd::Declined { .. } => "declined".to_owned(),
        ProposalEnd::Withdrawn { .. } => "taken back".to_owned(),
        ProposalEnd::Published {
            version,
            names_commit,
        } => {
            let more = if *names_commit {
                ""
            } else {
                "; the program does not say of which commit that version is"
            };
            format!("published as {version}{more}")
        }
        ProposalEnd::Failed { fault } => match fault {
            PublicationFault::Told { .. } => "its publication failed".to_owned(),
            PublicationFault::OtherCommit { version, commit } => format!(
                "its publication failed: {version} works there, and that is another commit, {}",
                short(commit)
            ),
            PublicationFault::NotKnown { .. } => {
                "given up, and whether it was published is not known".to_owned()
            }
        },
    }
}

/// What was said when a proposal ended.
fn said_at(end: &ProposalEnd) -> Option<&ProposalWords> {
    match end {
        ProposalEnd::Declined { why } => Some(why),
        ProposalEnd::Withdrawn { why } => why.as_ref(),
        ProposalEnd::Published { .. } => None,
        ProposalEnd::Failed { fault } => match fault {
            PublicationFault::Told { why } | PublicationFault::NotKnown { why } => Some(why),
            PublicationFault::OtherCommit { .. } => None,
        },
    }
}

/// Which candidate it is, and where its proposal stands.
fn head(proposal: &CandidateProposal) -> String {
    format!(
        "Candidate {} ({}) for {}: {}",
        proposal.candidate.short(),
        proposal.name,
        proposal.recipient,
        stands(proposal)
    )
}

/// Where a proposal stands, and the way back from there.
pub(super) fn with_way_back(shown: &ShownProposal) -> String {
    let mut text = head(&shown.proposal);
    way_back(&mut text, shown);
    text
}

/// All that somebody who decides on a proposal looks at.
pub(super) fn text(shown: &ShownProposal) -> String {
    let (proposal, proposed) = (&shown.proposal, &shown.proposed);
    let mut text = head(proposal);
    if let Some(words) = proposal.end.as_ref().and_then(said_at) {
        indent(&mut text, words.as_str(), "  ");
    }
    under_way(&mut text, shown);
    let _ = write!(
        text,
        "\nProposed by {}, {}; key {}\nOn {} at {}, together {}:",
        proposal.by,
        moment(proposal.at),
        shown.key,
        proposed.base.name,
        short(&proposed.base.commit),
        short(&proposed.commit)
    );
    for (place, change) in proposed.changes.iter().enumerate() {
        let _ = write!(text, "\n{}. {}", place + 1, change_line(change));
    }
    let check = &proposed.check;
    let by: Vec<&str> = check.by.iter().map(|name| name.as_str()).collect();
    let _ = write!(
        text,
        "\nPassed on {}, {}: {}\nPublished by {} {}",
        check.host,
        moment(check.at),
        by.join(", "),
        proposed.way.program,
        proposed.way.version
    );
    if !matches!(proposal.state, ProposalStage::Closed) {
        let _ = write!(text, "\n{}", who_may(shown.approvers.as_deref()));
    }
    way_back(&mut text, shown);
    text
}

/// What is happening to an open proposal, or happened to it last.
fn under_way(text: &mut String, shown: &ShownProposal) {
    let proposal = &shown.proposal;
    let is_approved = matches!(
        proposal.state,
        ProposalStage::Approved | ProposalStage::Publishing
    );
    if let Some(approved) = proposal
        .approved
        .as_ref()
        .filter(|_| is_approved && !shown.approval_stands)
    {
        let _ = write!(
            text,
            "\n{} may not approve it any more: somebody else has to",
            approved.by
        );
    }
    if let Some(led) = &proposal.led {
        let _ = write!(
            text,
            "\n{} publishes it on {} since {}",
            led.by,
            led.host,
            moment(led.since)
        );
    }
    if let Some(outside) = &shown.outside {
        if let Some(taken) = &outside.taken {
            let _ = write!(text, "\nThe request to publish it was accepted as {taken}");
        } else if let Some(begun) = &outside.begun {
            text.push_str("\nThe program began and did not finish:");
            indent(text, begun.as_str(), "  ");
        } else if let Some(until) = outside.asked_until {
            let _ = write!(
                text,
                "\nThe program was let publish it, and may work until {}",
                moment(until)
            );
        }
    }
    if let Some(refused) = &shown.refused {
        text.push_str("\nThe program refused to publish it:");
        indent(text, refused.as_str(), "  ");
    }
}

fn change_line(change: &ProposedChange) -> String {
    let adds = counted(u64::from(change.adds), "commit");
    let mut line = format!(
        "{} at {} (adds {adds})",
        change.name,
        short(&change.revision)
    );
    if !change.title.as_str().is_empty() {
        let _ = write!(line, ": {}", change.title);
    }
    if let Some(item) = &change.item {
        let _ = write!(line, " (item {item})");
    }
    line
}

fn who_may(approvers: Option<&[Handle]>) -> String {
    match approvers {
        None => "Nobody may approve it: the project's settings name recipients, and not this one"
            .to_owned(),
        Some([]) => "Nobody in the project may approve it".to_owned(),
        Some(approvers) => {
            let names: Vec<&str> = approvers.iter().map(Handle::as_str).collect();
            format!("Who may approve it: {}", names.join(", "))
        }
    }
}

/// How the version before a candidate is brought back.
fn way_back(text: &mut String, shown: &ShownProposal) {
    text.push_str("\nThe way back:");
    match &shown.last_live {
        None => text.push_str("\n  yw knows of no version that worked there before"),
        Some(live) => {
            let _ = write!(
                text,
                "\n  The last version known to work there before this one is candidate {} at {}, {}",
                live.candidate.short(),
                short(&live.commit),
                stands(live)
            );
        }
    }
    if let Some(failed) = &shown.failed_since {
        let _ = write!(
            text,
            "\n  Something else may be there: after that came candidate {}, {}",
            failed.candidate.short(),
            stands(failed)
        );
    }
    if let Some(words) = &shown.proposed.way_back {
        indent(text, words.as_str(), "  ");
    }
    for work in &shown.proposed.by_hand {
        text.push_str("\n  An older version does not take this back. By hand:");
        by_hand(text, work);
    }
}

fn by_hand(text: &mut String, work: &ByHand) {
    indent(text, work.what.as_str(), "    ");
    for file in &work.files {
        let _ = write!(text, "\n    - {} ({})", file.path, file.change);
    }
    if work.more > 0 {
        let files = counted(u64::from(work.more), "file");
        let _ = write!(text, "\n    - and {files} more");
    }
}

/// Adds the lines of `words`, each behind `margin`.
fn indent(text: &mut String, words: &str, margin: &str) {
    for line in words.lines() {
        let _ = write!(text, "\n{margin}{line}");
    }
}

/// As much of a commit's name as a person needs.
fn short(commit: &CommitSha) -> &str {
    let whole = commit.as_str();
    whole.get(..SHORT).unwrap_or(whole)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const APPROVED: &str = "2026-03-02T10:00:00Z";

    /// A proposal in a list, with what `more` says of it.
    fn proposal(digit: char, more: Value) -> Value {
        let mut proposal = json!({
            "id": 12,
            "candidate": digit.to_string().repeat(64),
            "name": "release",
            "recipient": "production",
            "commit": digit.to_string().repeat(40),
            "changes": 1,
            "by": "bob",
            "at": "2026-03-02T09:00:00Z",
            "state": "closed",
            "approved": {"by": "alice", "at": APPROVED},
            "led": null,
            "closed": {"by": "carol", "at": "2026-03-02T11:00:00Z"},
            "end": null,
        });
        for (key, value) in more.as_object().unwrap() {
            proposal[key] = value.clone();
        }
        proposal
    }

    /// Candidate `a`, whose publication began, with what `more` says of it.
    fn shown(more: Value) -> String {
        let commit = "a".repeat(40);
        let open = json!({"state": "publishing", "closed": null});
        let mut shown = json!({
            "proposal": proposal('a', open),
            "proposed": {
                "candidate": "a".repeat(64),
                "name": "release",
                "recipient": "production",
                "base": {"name": "main", "commit": "b".repeat(40)},
                "commit": commit,
                "changes": [{"name": "#12", "revision": commit, "title": "", "item": null, "adds": 2}],
                "check": {"by": ["tests"], "at": "2026-03-02T08:00:00Z", "host": "bob-mac"},
                "way": {"program": "example.deploy", "version": "2.1.0", "digest": "c".repeat(64)},
                "way_back": null,
                "by_hand": [],
            },
            "key": "aaaaaaaaaaaa-12",
            "thread_id": null,
            "refused": null,
            "outside": null,
            "approval_stands": true,
            "approvers": ["alice"],
            "last_live": null,
            "failed_since": null,
        });
        for (key, value) in more.as_object().unwrap() {
            shown[key] = value.clone();
        }
        text(&serde_json::from_value(shown).unwrap())
    }

    #[test]
    fn whoever_decides_is_told_what_works_there_and_what_may_be_there_instead() {
        let live = json!({"kind": "published", "version": "1.4.2", "names_commit": false});
        let other = json!({"kind": "other_commit", "version": "1.5.0", "commit": "f".repeat(40)});
        let failed = json!({"kind": "failed", "fault": other});
        let told = shown(json!({
            "last_live": proposal('d', json!({"end": live})),
            "failed_since": proposal('e', json!({"end": failed})),
        }));
        let way_back = "\nThe way back:\n  \
            The last version known to work there before this one is candidate dddddddddddd at dddddddddddd, \
            published as 1.4.2; the program does not say of which commit that version is (carol, \
            2026-03-02 11:00 UTC)\n  \
            Something else may be there: after that came candidate eeeeeeeeeeee, its publication failed: \
            1.5.0 works there, and that is another commit, ffffffffffff (carol, 2026-03-02 11:00 UTC)";
        assert!(told.ends_with(way_back), "{told}");
    }

    #[test]
    fn a_publication_that_began_is_told_with_what_is_known_of_it() {
        let until = "2026-03-02T10:06:00Z";
        let outside = |begun: Option<&str>, taken: Option<&str>| {
            shown(json!({
                "outside": {"asked_until": until, "begun": begun, "taken": taken},
            }))
        };
        for (told, line) in [
            (
                outside(None, None),
                "The program was let publish it, and may work until 2026-03-02 10:06 UTC",
            ),
            (
                outside(Some("one of\ntwo servers"), None),
                "The program began and did not finish:\n  one of\n  two servers",
            ),
            (
                outside(Some("one of two servers"), Some("job 7")),
                "The request to publish it was accepted as job 7",
            ),
            (
                shown(json!({"approval_stands": false, "approvers": []})),
                "alice may not approve it any more: somebody else has to",
            ),
        ] {
            let head = "Candidate aaaaaaaaaaaa (release) for production: approved by alice, its publication began";
            let start = format!("{head}\n{line}\nProposed by bob, 2026-03-02 09:00 UTC; key ");
            assert!(told.starts_with(&start), "{told}");
        }
    }
}
