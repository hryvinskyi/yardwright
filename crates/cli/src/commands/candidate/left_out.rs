//! What a candidate lacks of the version that was published to the same recipient before it.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use yw_client::api::ShownProposal;
use yw_domain::commit::CommitSha;
use yw_domain::proposal::{HowLeft, LeftOut, ProposedCandidate, ProposedName};
use yw_domain::run::story::plain_line;
use yw_run_local::{Trees, left_out};

use crate::commands::trees_root::runs_root;
use crate::context::{Connection, Context};

/// How long the two may be compared. What nobody could look at until then is told as not known.
const PATIENCE: Duration = Duration::from_secs(2 * 60);

/// What `proposed` lacks of the version that was published to its recipient last, by the commits that the
/// `checkout` and its remote have. Nothing when there is no such version, or when the two cannot be compared:
/// the person is told why, and the candidate can be proposed all the same.
pub(super) async fn compared(
    proposed: &ProposedCandidate,
    checkout: &Path,
    connection: &Connection,
    ctx: &Context,
) -> Option<LeftOut> {
    let recipient = &proposed.recipient;
    let not_known = |why: String| {
        ctx.printer.warn(&format!(
            "What this candidate lacks of the last version at {recipient} is not known: {why}."
        ));
    };
    let last = match connection.client.last_live(recipient).await {
        Ok(last) => last?,
        Err(error) => {
            not_known(error.to_string());
            return None;
        }
    };
    ctx.printer.note(&format!(
        "Its commits are compared with those of candidate {}, the last version at {recipient}.",
        last.candidate.short()
    ));
    let trees = Trees::new(checkout, &runs_root(checkout))
        .with_budget(Instant::now() + PATIENCE, Arc::default());
    left_out(&trees, proposed, &last)
        .inspect_err(|why| not_known(why.to_string()))
        .ok()
}

/// Tells whoever decides on a proposal what the candidate lacks of the version before it, or that this is
/// not known.
pub(super) fn tell(text: &mut String, shown: &ShownProposal) {
    let live = shown.last_live.as_ref().map(|live| &live.candidate);
    let Some(left) = &shown.proposed.leaves_out else {
        if live.is_some() {
            text.push_str(
                "\nWhether it holds all of that version is not known: the two were not compared",
            );
        }
        return;
    };
    let since = left.since.short();
    if live.is_some_and(|live| *live != left.since) {
        let _ = write!(
            text,
            "\nIt was compared with candidate {since}, which is not the last version there"
        );
    }
    if left.is_nothing() {
        let _ = write!(text, "\nIt holds all that candidate {since} brought");
        return;
    }
    let _ = if left.is_only_unclear() {
        write!(
            text,
            "\nIt is not known whether all that candidate {since} brought is in it:"
        )
    } else {
        write!(text, "\nNot all that candidate {since} brought is in it:")
    };
    if let Some(base) = &left.base {
        let (name, commit) = (&base.name, base.commit.short());
        let how = told(base.how, None);
        let _ = write!(
            text,
            "\n  - {name} at {commit}, which that was joined to ({how})"
        );
    }
    for change in &left.changes {
        let here = named(&shown.proposed, &change.name);
        let how = told(change.how, here);
        let _ = write!(
            text,
            "\n  - {} at {} ({how})",
            change.name,
            change.revision.short()
        );
        let title = plain_line(change.title.as_str());
        if !title.is_empty() {
            let _ = write!(text, ": {title}");
        }
    }
}

/// The commit of the candidate's change of this `name`.
fn named<'a>(proposed: &'a ProposedCandidate, name: &ProposedName) -> Option<&'a CommitSha> {
    let change = proposed.changes.iter().find(|change| change.name == *name);
    change.map(|change| &change.revision)
}

/// What is known of a part of the version before, in a few words. The candidate has a change of its name at
/// the commit `here`.
fn told(how: HowLeft, here: Option<&CommitSha>) -> String {
    match (how, here) {
        (HowLeft::Missing, _) => "not here, or not all of it".to_owned(),
        (HowLeft::OtherRevision, Some(here)) => format!("here at another commit, {}", here.short()),
        (HowLeft::OtherRevision, None) => "here at another commit".to_owned(),
        (HowLeft::Unclear, _) => "not known whether it is here".to_owned(),
    }
}
