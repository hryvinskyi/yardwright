//! A review of the work of a run that its person asked for while the pull request waits for them. A
//! reviewer looks at the branch as it stands on this machine, and the pull request is its person's again as
//! it was.

use std::iter;
use std::sync::atomic::Ordering;

use yw_agent_host::text::Text;
use yw_domain::run::words::SaidToRun;
use yw_run::{LookOver, LookedOver, ReviewRequest, Step};
use yw_run_local::{Standing, Trees};

use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::super::order::{Refusal, places};
use super::super::takeover::{LeftWaiting, Looker, Refused, Takeovers};
use super::super::wording::without_its_agent;
use super::super::words::{let_go, take};
use super::crew::Team;
use super::open_pull::{Taking, has_limits_left, left_here, not_brought_back};
use super::rescue::can_rescue_ending_tree;
use super::resume::Aim;
use super::saved::checkpoint;
use super::start::may_take_its_base;
use super::stepping::{broken, settle};
use super::told_apart::goes_elsewhere;
use super::tree::owned_tree;
use crate::context::{Connection, Context};
use crate::failure::Failure;

/// What became of a request for a review.
pub(super) enum Asked {
    /// The reviewer of this team is to look at the work, which is in a tree again.
    Taken(Box<Team>),
    /// Nobody asks for it any more, or the run is stopped.
    Gone,
    /// It waits on, as it cannot be done here now.
    Waits(LeftWaiting),
}

/// Has the run in `record`, whose pull request waits for its person, take their `request` for a review.
///
/// # Errors
/// A [`Failure`] when a limit is spent, the settings or the claim of the run changed, somebody else pushed to
/// its branch, or the branch cannot be brought back. The request waits on.
pub(super) async fn take_a_look(
    with: Taking<'_>,
    record: &mut Record,
    request: ReviewRequest,
) -> Result<Asked, Failure> {
    let Some(pull) = with.open_pull(record).await? else {
        return Ok(Asked::Gone);
    };
    if pull.base != pull.target.base {
        return Err(goes_elsewhere(record.progress.run.key(), &pull));
    }
    // The forge can have brought that base into what the pull request shows.
    may_take_its_base(record, with.journal)?;
    let instead = without_its_agent(record);
    has_limits_left(record, "have its work reviewed", &instead)?;
    let team = with.team(record)?;
    let key = request.said().key.clone();
    let looks = {
        let takeovers = Takeovers::of(record, &team.proofs, with.ctx);
        if let Err(left) = takeovers.can_look(&request) {
            return Ok(Asked::Waits(left));
        }
        let so = "so no reviewer looks at it for the run any more. Have it reviewed there.";
        with.is_the_runs(record, &team.settings, &pull, &Aim::GoOn, so)
            .await?;
        let left = left_here(record, &pull);
        if left.as_ref().is_some_and(|kept| kept.on != pull.head) {
            return Ok(Asked::Waits(Refused::branches_apart().leaves(&key)));
        }
        let trees = with.trees(record, &pull, &Aim::GoOn).await?;
        let standing = Standing {
            base: &team.settings.base,
            target: &pull.target,
            head: &pull.head,
            kept: left.as_ref().map(|kept| &kept.head),
        };
        let begun = begin(with, record, &standing, &trees, request, &takeovers).await;
        if !matches!(begun, Ok(Begun::Taken(_))) {
            with.give_tree_back(&trees, record).await;
        }
        match begun? {
            Begun::Taken(looks) => *looks,
            Begun::Gone => return Ok(Asked::Gone),
            Begun::Waits(left) => return Ok(Asked::Waits(left)),
        }
    };
    let_go(with.connection, record.progress.run.key(), &key).await;
    with.journal.note("asked_to_look");
    Ok(Asked::Taken(Box::new(team.with_reviewer(looks))))
}

/// What came of a request once the tree was there.
enum Begun {
    Taken(Box<Looker>),
    Gone,
    Waits(LeftWaiting),
}

/// Takes the request from its person's hands once the branch stands in a tree, and writes down that the
/// reviewer is to look at it.
async fn begin(
    with: Taking<'_>,
    record: &mut Record,
    standing: &Standing<'_>,
    trees: &Trees,
    request: ReviewRequest,
    takeovers: &Takeovers<'_>,
) -> Result<Begun, Failure> {
    let place = with.bring_back(trees, record, standing).await?;
    let at = trees.head(&place).map_err(not_brought_back)?;
    let judge = |said: &SaidToRun| match ReviewRequest::try_from(said.clone()) {
        Ok(request) => takeovers.can_look(&request).map(|()| true),
        Err(_) => Ok(false),
    };
    // They may have taken it back, asked for something else or stopped the run while the tree was made.
    let (run, seen) = (&record.progress.run, Some(request.into()));
    let taken = if with.stop.load(Ordering::Relaxed) {
        Ok(None)
    } else {
        take(with.connection, with.journal, run, seen, with.stop, &judge).await?
    };
    let request = match taken {
        Ok(Some(said)) if !with.stop.load(Ordering::Relaxed) => ReviewRequest::try_from(said),
        Ok(_) => return Ok(Begun::Gone),
        Err(left) => return Ok(Begun::Waits(left)),
    };
    let Ok(request) = request else {
        return Ok(Begun::Gone);
    };
    let looks = match takeovers.looker(&request) {
        Ok(looks) => looks,
        Err(refused) => return Ok(Begun::Waits(refused.leaves(&request.said().key))),
    };
    record.begin_look(looks.program.name(), standing.head, at);
    let asked = Step::LookOver(Box::new(LookOver { place, request }));
    record.progress.run = settle(&record.progress.run, asked);
    record.progress.puts_off(None);
    checkpoint(with.journal, record)?;
    Ok(Begun::Taken(Box::new(looks)))
}

/// The `team` of a run that goes on where its process ended, with the reviewer that its person asked for
/// when such a review was under way. When that one cannot work here any more, the review ends with the
/// reason.
///
/// # Errors
/// A [`Failure`] when the run cannot be written down.
pub(super) fn gone_on_with(
    team: Team,
    journal: &Journal,
    record: &mut Record,
    ctx: &Context,
) -> Result<Team, Failure> {
    let Some(request) = record.progress.run.review_request() else {
        return Ok(team);
    };
    if team.crew.is_none() {
        return Ok(team);
    }
    let looks = Takeovers::of(record, &team.proofs, ctx).looker(request);
    match looks {
        Ok(looks) => {
            if let Some(look) = &mut record.look {
                looks.program.name().clone_into(&mut look.reviewer);
            }
            Ok(team.with_reviewer(looks))
        }
        Err(refused) => {
            let why = Refusal::of(&refused.failure, &places(ctx)).why;
            let why = format!("the reviewer cannot work here any more: {why}");
            record.progress.run = settle(&record.progress.run, broken(why));
            checkpoint(journal, record)?;
            Ok(team)
        }
    }
}

/// Gives the pull request back to its person as it was before the review they asked for, and tells them
/// what the reviewer found. The branch goes back to the commit it looked at, whatever was left in the tree
/// when it ended: nothing of a reviewer becomes work of the run.
pub(super) async fn give_back(
    connection: &Connection,
    trees: &Trees,
    journal: &Journal,
    record: &mut Record,
    ctx: &Context,
) -> Result<(), Failure> {
    let run = &record.progress.run;
    if let Some(look) = &record.look
        && let Some(place) = run.workplace()
        && !run.tree_changed()
        && place.tree.exists()
        && can_rescue_ending_tree(connection, ctx, record).await?
    {
        let undone = owned_tree(record, &place.tree, ctx).and_then(|_| {
            trees
                .leave_as_found(place, &look.at)
                .map_err(not_brought_back)
        });
        if let Err(failure) = undone {
            tracing::debug!(
                code = failure.code,
                "the tree is not as it was before the review"
            );
            journal.note("review_not_undone");
        }
    }
    print!("{}", found(record));
    record.end_look();
    checkpoint(journal, record)
}

/// The lines that say what the reviewer found; empty when it found nothing or did not judge the work.
fn found(record: &Record) -> String {
    let Some(LookedOver::Judged(review)) = record.progress.run.looked_over() else {
        return String::new();
    };
    if review.findings().is_empty() {
        return String::new();
    }
    let found = review.findings().iter().map(|finding| {
        let finding = Text::new(finding.to_string());
        format!("- {}\n", finding.one_line())
    });
    iter::once("The reviewer found:\n".to_owned())
        .chain(found)
        .collect()
}
