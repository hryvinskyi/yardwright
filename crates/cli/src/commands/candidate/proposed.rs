//! Proposed candidates as a person is told of them.

use std::fmt::Write as _;

use yw_client::api::{
    CandidateProposal, CandidateProposals, ListedProposal, Overtaken, ProposalStage, ShownProposal,
};
use yw_domain::handle::Handle;
use yw_domain::proposal::{
    ByHand, CandidateStart, ProposalEnd, ProposalWords, ProposedChange, PublicationFault,
    WayToPublish,
};
use yw_domain::run::story::{plain_line, seen_text};

use super::deciding::{found, not_done};
use super::left_out;
use super::shown::counted;
use crate::context::Context;
use crate::failure::Failure;
use crate::output::moment;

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

fn line(listed: &ListedProposal) -> String {
    let proposal = &listed.proposal;
    let CandidateProposal {
        candidate,
        name,
        recipient,
        changes,
        by,
        at,
        ..
    } = proposal;
    let stands = match listed.overtaken_at {
        Some(_) => "needs to be proposed anew".to_owned(),
        None => stands(proposal),
    };
    format!(
        "{} {name} for {recipient}: {stands}; {}, proposed by {by}, {}",
        candidate.short(),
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
                commit.short()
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
        proposed.base.commit.short(),
        proposed.commit.short()
    );
    for (place, change) in proposed.changes.iter().enumerate() {
        let _ = write!(text, "\n{}. {}", place + 1, change_line(change));
    }
    let check = &proposed.check;
    let by: Vec<&str> = check.by.iter().map(|name| name.as_str()).collect();
    let _ = write!(
        text,
        "\nPassed on {}, {}: {}",
        check.host,
        moment(check.at),
        by.join(", ")
    );
    published_by(&mut text, &proposed.way);
    if !matches!(proposal.state, ProposalStage::Closed) && shown.overtaken.is_none() {
        let _ = write!(text, "\n{}", who_may(shown.approvers.as_deref()));
    }
    way_back(&mut text, shown);
    left_out::tell(&mut text, shown);
    text
}

/// The program that publishes a candidate, with what decides where it does that.
fn published_by(text: &mut String, way: &WayToPublish) {
    let _ = write!(text, "\nPublished by {} {}", way.program, way.version);
    for (name, value) in &way.settings {
        let _ = write!(text, "\n  {name} = {value}");
    }
    if !way.variables.is_empty() {
        let names: Vec<&str> = way.variables.iter().map(|name| name.as_str()).collect();
        let names = names.join(", ");
        let _ = write!(
            text,
            "\n  with {names} from the terminal of whoever publishes"
        );
    }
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
    if let Some(last) = &shown.overtaken {
        overtaken_by(text, last, proposal);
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
                "\nThe program was let publish it, with time until {}. What it did is not known yet",
                moment(until)
            );
        }
    }
    if let Some(refused) = &shown.refused {
        text.push_str("\nThe program refused to publish it:");
        indent(text, refused.as_str(), "  ");
    }
}

/// Why an open proposal cannot be published any more, and how the candidate goes on.
pub(super) fn overtaken_by(text: &mut String, last: &Overtaken, proposal: &CandidateProposal) {
    let (recipient, at) = (&proposal.recipient, moment(last.at));
    let _ = match &last.version {
        Some(version) => write!(
            text,
            "\nAfter it was proposed, {version} was published to {recipient} ({at})"
        ),
        None => write!(
            text,
            "\nAfter it was proposed, the publication of another candidate to {recipient} failed ({at})"
        ),
    };
    let id = proposal.candidate.short();
    let _ = write!(
        text,
        ". So nobody can publish it from this proposal any more. To compare it with the last version published there and propose it anew: yw candidate withdraw {id}, then yw candidate propose {id}"
    );
}

fn change_line(change: &ProposedChange) -> String {
    let adds = counted(u64::from(change.adds), "commit");
    let mut line = format!(
        "{} at {} (adds {adds})",
        change.name,
        change.revision.short()
    );
    let title = plain_line(change.title.as_str());
    if !title.is_empty() {
        let _ = write!(line, ": {title}");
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
                live.commit.short(),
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
        let path = plain_line(file.path.as_str());
        let _ = write!(text, "\n    - {path} ({})", file.change);
    }
    if work.more > 0 {
        let files = counted(u64::from(work.more), "file");
        let _ = write!(text, "\n    - and {files} more");
    }
}

/// Adds the lines of `words`, each behind `margin`, without what a reader would not see.
fn indent(text: &mut String, words: &str, margin: &str) {
    for line in seen_text(words).lines() {
        let _ = write!(text, "\n{margin}{line}");
    }
}

#[cfg(test)]
#[path = "proposed_tests.rs"]
mod tests;
