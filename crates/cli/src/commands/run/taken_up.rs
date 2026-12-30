//! Work a person asks for on a pull request that waits for them: the run whose it is brings its branch
//! back into a tree, brings in what its base got meanwhile where they ask for that, has its agent do
//! what they said on the same pull request, and gives it back to them.

use std::iter;
use std::sync::atomic::Ordering;

use yw_domain::commit::CommitSha;
use yw_domain::item::SendingKey;
use yw_domain::run::sessions::RunSessions;
use yw_domain::run::wishes::WordsWish;
use yw_domain::run::words::SaidToRun;
use yw_run::{
    Bringing, PublicationTarget, ReviewRequest, Run, RunKey, StartCommit, State, Step, TakenUp,
    Workplace,
};
use yw_run_local::{Standing, Trees};

use super::super::journal::Journal;
use super::super::journal::record::{KeptWork, NewBase, Record};
use super::super::takeover::{LeftWaiting, Takeovers, outlasts_work};
use super::super::way_back::request_in;
use super::super::words::{let_go, look, take};
use super::crew::Team;
use super::gone_back::{InATree, apart, is_to_go_back_first};
use super::looked_over::{Asked, give_back, take_a_look};
use super::new_base::Chosen;
use super::open_pull::{
    OpenPull, Taking, left_here, not_brought_back, stands_at, within_its_limits,
};
use super::publication;
use super::questions::{lift_question, said_beside};
use super::rescue::rescue_work;
use super::resume::Aim;
use super::saved::checkpoint;
use super::start::{ForkRuns, may_go_onto, may_take_its_base};
use super::stepping::settle;
use super::taken_words::{Judge, can_be_next, is_beside, judged};
use super::told_apart::goes_elsewhere;
use crate::context::{Connection, Context};
use crate::failure::Failure;

/// Gives the run what its person said since its pull request became theirs, and what it had written
/// down before its work was cut short, and brings in what its base got meanwhile where the `aim` is
/// that: `record` is at work in a tree again, with the team this returns. Where they asked for a review, a
/// reviewer looks at the work instead, and what the run was told before that waits until it goes on again.
/// None when there is nothing to do, when the pull request was merged or closed, and when the run is
/// stopped meanwhile.
///
/// # Errors
/// A [`Failure`] when the server does not say whether anything was said, when a picture that goes with
/// it cannot be copied here, or when the run cannot work on:
/// a limit is spent, what it is told asks for agents or a session it cannot have here, its settings or its
/// claim changed, its agent lacks a variable, somebody else pushed
/// to its branch, or its branch cannot be brought back. What was said waits on.
pub(super) async fn take_up(
    with: Taking<'_>,
    record: &mut Record,
    aim: &Aim,
) -> Result<Option<Team>, Failure> {
    if !waits_for_its_person(record) {
        return Ok(None);
    }
    let Taking {
        connection,
        journal,
        stop,
        ..
    } = with;
    // What waits is taken with any work there is, so it is looked at whatever the aim.
    let waits = look(connection, journal, &record.progress.run, stop).await?;
    if waits.is_none() {
        leave(journal, record, None)?;
    }
    if aim.is_about_the_pull() {
        is_to_go_back_first(&record.progress.run)?;
    }
    let waits = waits.filter(|said| can_be_next(said, &record.progress.run, aim));
    let has_more = has_more(record, aim);
    if !(has_more || waits.is_some()) || stop.load(Ordering::Relaxed) {
        return Ok(None);
    }
    let mut waits_on = None;
    let request = waits.clone().map(ReviewRequest::try_from);
    let words = match request {
        None | Some(Err(_)) => waits,
        // What was asked of the pull request is done without it, and it waits on.
        Some(Ok(request)) if aim.is_about_the_pull() => {
            waits_on = Some(request.said().key.clone());
            None
        }
        Some(Ok(request)) => match take_a_look(with, record, request).await? {
            Asked::Taken(team) => return Ok(Some(*team)),
            // They may have said something to the agent in its place.
            Asked::Gone => {
                let since = look(connection, journal, &record.progress.run, stop).await?;
                since.filter(|said| said.wish.as_ref().and_then(WordsWish::review).is_none())
            }
            Asked::Waits(left) => {
                leave(journal, record, Some(&left))?;
                if !has_more {
                    return Err(left.into_failure(record.progress.run.key()));
                }
                waits_on = Some(left.put_off.key);
                None
            }
        },
    };
    let is_nothing = !(has_more || words.is_some()) || stop.load(Ordering::Relaxed);
    if is_nothing || !waits_for_its_person(record) {
        return Ok(None);
    }
    work_on(with, record, words, waits_on.as_ref(), aim).await
}

/// Whether the run in `record` has work for this `aim` whatever its person says now.
pub(super) fn has_more(record: &Record, aim: &Aim) -> bool {
    let run = &record.progress.run;
    aim.is_about_the_pull() || run.has_work_left() || run.going_back().is_some()
}

/// Whether the run in `record` has its branch in a pull request and does nothing until its person says so.
fn waits_for_its_person(record: &Record) -> bool {
    record.in_a_pull().is_some()
        && matches!(record.progress.run.state(), State::WaitingForPerson(_))
}

/// Has the agent of the run do what its person said, which is in `waits` or written down already, or does
/// what they asked of the pull request, as the `aim` is. A request of theirs that this work leaves waiting,
/// under the key `waits_on`, keeps the reason it waits for.
async fn work_on(
    with: Taking<'_>,
    record: &mut Record,
    waits: Option<SaidToRun>,
    waits_on: Option<&SendingKey>,
    aim: &Aim,
) -> Result<Option<Team>, Failure> {
    let Taking {
        connection,
        journal,
        stop,
        ctx,
    } = with;
    let has_more = has_more(record, aim);
    let key = record.progress.run.key().clone();
    let Some(mut pull) = with.open_pull(record).await? else {
        return Ok(None);
    };
    if *aim == Aim::Publish {
        left_to_publish(record, &pull)?;
    }
    within_its_limits(record, aim)?;
    let team = with.team(record)?;
    let settings = &team.settings;
    let to = match aim {
        Aim::Retarget { base } => {
            let trees = with.looking(record, &pull);
            let mut chosen = Chosen::of(base, &key, &settings.base, &pull, &trees)?;
            chosen.has_fork_code = may_go_onto(base, record, &ForkRuns::of(&journal.beside()))?;
            Some(chosen)
        }
        // They agree to the commit first, whatever there is to say of the base.
        Aim::GoOnFrom { .. } => None,
        Aim::GoOn | Aim::BringInBase | Aim::Publish => {
            goes_as_before(&key, &pull)?;
            // A return takes nothing of the base, and the run gets no other one before it is made.
            if record.progress.run.going_back().is_none() {
                may_take_its_base(record, journal)?;
            }
            None
        }
    };
    let takeovers = Takeovers::of(record, &team.proofs, ctx);
    let waits = match waits {
        Some(said) => match judged(&said, record, &pull, &takeovers) {
            Ok(is_for_the_agent) => is_for_the_agent.then_some(said),
            Err(_) if has_more => None,
            Err(left) => {
                leave(journal, record, Some(&left))?;
                return Err(left.into_failure(&key));
            }
        },
        None => None,
    };
    if let Aim::GoOnFrom { commit } = aim {
        with.goes_on_from(record, settings, &mut pull, commit)
            .await?;
        goes_as_before(&key, &pull)?;
        may_take_its_base(record, journal)?;
    } else {
        let so = "so its agent does not work on it any more.";
        with.is_the_runs(record, settings, &pull, aim, so).await?;
    }
    let left = left_here(record, &pull);
    let is_beside = is_beside(left.as_ref(), &pull);
    if is_beside && record.progress.run.going_back().is_some() {
        return Err(apart(record));
    }
    let trees = with.trees(record, &pull, aim).await?;
    let target = PublicationTarget {
        base: to.as_ref().map_or(&pull.base, |to| &to.branch).clone(),
        ..pull.target.clone()
    };
    let standing = Standing {
        base: to.as_ref().map_or(&settings.base, |to| &to.base),
        target: &target,
        head: &pull.head,
        kept: left.as_ref().map(|kept| &kept.head),
    };
    let brought = with.bring_back(&trees, record, &standing).await;
    // They may have taken it back, said something else or stopped the run while the tree was made.
    let taken = match brought {
        Ok(_) if stop.load(Ordering::Relaxed) => Ok((None, None)),
        Ok(place) => match comes(
            with,
            record,
            &trees,
            &standing,
            to.as_ref(),
            (is_beside, aim),
        ) {
            Ok(brings) => {
                if *aim == Aim::BringInBase && !has_base(brings.as_ref()) {
                    println!("The branch of run {key} holds its base as it is now.");
                }
                let is_half_done = left.as_ref().is_some_and(|kept| kept.owed);
                let up = TakenUp {
                    place: Workplace {
                        from: others_until(record, &pull, to.as_ref()).map(StartCommit::Shown),
                        ..place
                    },
                    said: waits,
                    brings,
                    goes_back: None,
                    as_it_is: aim.judges().filter(|_| !is_half_done),
                };
                let judge = Judge {
                    takeovers: &takeovers,
                    trees: &trees,
                    progress: &record.progress,
                    issues: settings.referred(&pull.target.issues),
                    is_beside,
                    aim,
                };
                work_for(with, up, &judge).await
            }
            Err(failure) => Err(failure),
        },
        Err(failure) => Err(failure),
    };
    let (up, left) = match taken {
        Ok((Some(taken), left)) => (taken, left),
        not_taken => {
            with.give_tree_back(&trees, record).await;
            return match not_taken? {
                (_, Some(left)) => {
                    leave(journal, record, Some(&left))?;
                    Err(left.into_failure(&key))
                }
                (_, None) => Ok(None),
            };
        }
    };
    let asked = up.goes_back.as_ref().map(|going| going.request.said());
    let sending = up.said.as_ref().or(asked).map(|said| said.key.clone());
    let run = &record.progress.run;
    let has_new_words = sending.as_ref().is_some_and(|key| !run.knows(key));
    let is_left_as_before = !has_new_words
        && left.is_none()
        && waits_on.is_some_and(|key| is_still_put_off(record, key));
    let begins_at = stands_at(&record.checkout, &up.place.branch);
    // What its person asks for the pull request to have takes all the branch holds along.
    record.kept = record
        .kept
        .take()
        .filter(|kept| Some(&kept.head) == begins_at.as_ref())
        .map(|kept| KeptWork {
            goes_along: aim.judges().is_some() || has_base(up.brings.as_ref()),
            ..kept
        });
    if let Some((to, before)) = to.zip(record.progress.run.workplace()) {
        let began = begins_at.unwrap_or_else(|| pull.head.clone());
        record.new_base = Some(to.written(began, before));
    }
    record.shown = Some(pull.head).filter(|head| *head != pull.target.head);
    record.standing = record.publication.take();
    record.told = false;
    record.progress.run = settle(&record.progress.run, Step::TakenUp(Box::new(up)));
    if !is_left_as_before {
        puts_off(journal, record, left.as_ref());
    }
    checkpoint(journal, record)?;
    if let Some(sending) = sending {
        let_go(connection, &key, &sending).await;
    }
    journal.note("taken_up");
    Ok(Some(team))
}

/// Writes down which words of its person the run leaves waiting, when that is news.
fn leave(
    journal: &Journal,
    record: &mut Record,
    left: Option<&LeftWaiting>,
) -> Result<(), Failure> {
    if puts_off(journal, record, left) {
        checkpoint(journal, record)?;
    }
    Ok(())
}

/// Whether the words under `key` are left waiting by the `record` for a reason that work on something else does
/// not lift.
fn is_still_put_off(record: &Record, key: &SendingKey) -> bool {
    let sessions = record.progress.sessions.as_ref();
    let put_off = sessions.and_then(RunSessions::put_off);
    put_off.is_some_and(|left| left.key == *key && outlasts_work(left.why))
}

/// Has the `record` say which words the run leaves waiting, and the `journal` why. Whether that is news.
fn puts_off(journal: &Journal, record: &mut Record, left: Option<&LeftWaiting>) -> bool {
    let put_off = left.map(|left| &left.put_off);
    let sessions = record.progress.sessions.as_ref();
    if sessions.is_none_or(|sessions| sessions.put_off() == put_off) {
        return false;
    }
    if let Some(left) = left {
        left.note_in(journal);
    }
    record.progress.puts_off(put_off.cloned());
    true
}

/// Refuses what is not about the base of the `pull` request of run `key` while others have given it another.
fn goes_as_before(key: &RunKey, pull: &OpenPull) -> Result<(), Failure> {
    if pull.base == pull.target.base {
        return Ok(());
    }
    Err(goes_elsewhere(key, pull))
}

/// Refuses to publish for a run that left nothing on its branch which its `pull` request lacks.
fn left_to_publish(record: &Record, pull: &OpenPull) -> Result<(), Failure> {
    let left = left_here(record, pull);
    if left.as_ref().is_some_and(KeptWork::stays_off) {
        return Ok(());
    }
    let key = record.progress.run.key();
    let why = if left.is_some() {
        format!("Run {key} is not done with what it left: have it go on by yw run resume {key}.")
    } else {
        format!("Run {key} has nothing to publish: its branch here has no work that it left.")
    };
    Err(Failure::refused("run_nothing_to_publish", why))
}

/// The commit until which the branch is not the run's own work, where that is another one than before: what
/// others put there, or brought into the pull request with the base they gave it.
fn others_until(record: &Record, pull: &OpenPull, to: Option<&Chosen>) -> Option<CommitSha> {
    if to.is_some_and(|to| to.is_there) {
        return Some(pull.head.clone());
    }
    let attempt = record.publication.as_ref()?;
    let is_of_others = attempt.published_in().is_none();
    is_of_others.then(|| attempt.target.head.clone())
}

/// What comes into the branch of the run in `record` for this `aim`, with what the pull request shows when the
/// commits left here are `is_beside` that.
///
/// # Errors
/// A [`Failure`] when the pull request would bring more than the work into the base it goes `to`, and when git
/// cannot say.
fn comes(
    with: Taking<'_>,
    record: &Record,
    trees: &Trees,
    standing: &Standing<'_>,
    to: Option<&Chosen>,
    (is_beside, aim): (bool, &Aim),
) -> Result<Option<Bringing>, Failure> {
    let run = &record.progress.run;
    if let (Some(to), Some(before), Some(policy)) = (to, run.workplace(), &record.policy) {
        let old = &policy.settings.base;
        let stands_at = stands_at(&record.checkout, &standing.target.branch);
        let heads: Vec<_> = iter::once(standing.head).chain(&stands_at).collect();
        to.takes_along(trees, with.journal, run.item(), old, before, &heads)?;
    }
    coming(trees, standing, is_beside, aim).map_err(not_brought_back)
}

/// Whether what comes into the branch is, at the last, what the base got and the pull request does not
/// show.
fn has_base(brings: Option<&Bringing>) -> bool {
    brings.is_some_and(Bringing::leads_to_the_base)
}

/// What the pull request shows, when the commits the run left here are `is_beside` that, and then the
/// base as it is now, when the `aim` is to have it and the pull request does not hold it. Commits of the run
/// that hold it already show it to nobody.
fn coming(
    trees: &Trees,
    standing: &Standing<'_>,
    is_beside: bool,
    aim: &Aim,
) -> Result<Option<Bringing>, yw_run_local::TreeError> {
    let holds = trees.base_in(standing.head, standing.base)?;
    let base = match aim {
        Aim::GoOn | Aim::Publish | Aim::GoOnFrom { .. } => None,
        Aim::BringInBase | Aim::Retarget { .. } => {
            Some(trees.base_now(standing.base)?).filter(|base_now| *base_now != holds)
        }
    }
    .map(Bringing::of_base);
    Ok(if is_beside {
        Some(Bringing {
            commit: standing.head.clone(),
            base: holds,
            conflicts: Vec::new(),
            then: base.map(Box::new),
        })
    } else {
        base
    })
}

/// `up`, whose words are those its person was seen to have said, with what they say now in their
/// place; none when there is nothing to do. Beside it, the words that wait on as this machine cannot do what
/// they ask for. Words that ask to go back become the return that the run is to make.
async fn work_for(
    with: Taking<'_>,
    up: TakenUp,
    judge: &Judge<'_>,
) -> Result<(Option<TakenUp>, Option<LeftWaiting>), Failure> {
    let Taking {
        connection,
        journal,
        stop,
        ..
    } = with;
    let run = &judge.progress.run;
    let takes = |said: &SaidToRun| judge.takes(said, &up.place);
    let taking = take(connection, journal, run, up.said.clone(), stop, &takes).await?;
    // Stopped, it may lack a picture of what was said, which waits on.
    if stop.load(Ordering::Relaxed) {
        return Ok((None, None));
    }
    let (said, left) = match taking {
        Ok(said) => (said, None),
        Err(left) => (None, Some(left)),
    };
    let in_a_tree = InATree {
        trees: judge.trees,
        place: &up.place,
        progress: judge.progress,
        issues: judge.issues,
    };
    let (said, goes_back) = match said.as_ref().and_then(request_in) {
        Some(request) => (None, Some(in_a_tree.asked(request)?)),
        None => (said, in_a_tree.left_undone()?),
    };
    let is_return = goes_back.is_some() || run.going_back().is_some();
    let is_work = is_return
        || said.is_some()
        || run.has_work_left()
        || has_base(up.brings.as_ref())
        || up.as_it_is.is_some();
    let up = TakenUp {
        said,
        goes_back,
        ..up
    };
    Ok((is_work.then_some(up), left))
}

/// Gives the pull request back to its person as it was last published when work on it ended there.
/// Whether that work was cut short: what there is of it is kept on the run's local branch. An agent
/// that was only asked something adds nothing to what was kept there before. What the agent said is
/// printed, of work that was cut short only when it `was_heard` in this stretch: its last words may be
/// of an earlier one. After a review that its person asked for, all is as it was before that.
pub(super) async fn leave_standing(
    connection: &Connection,
    trees: &Trees,
    journal: &Journal,
    record: &mut Record,
    was_heard: bool,
    ctx: &Context,
) -> Result<bool, Failure> {
    if !ended_on_standing(record) {
        return Ok(false);
    }
    if record.look.is_some() {
        give_back(connection, trees, journal, record, ctx).await?;
        // Whatever the checks or its work before still ask for waits for the person as well.
        return Ok(true);
    }
    let cut_short = record.progress.run.unfinished().is_some();
    if cut_short {
        rescue_work(connection, trees, journal, record, ctx).await?;
    }
    // Work that was not owed may have been brought together with what the pull request got.
    record.kept = if record.new_base.is_some() {
        gives_up_its_base(record, trees, journal)
    } else {
        kept(record, trees)
    };
    if let Some(said) = said_beside(record).filter(|_| was_heard || !cut_short) {
        print!("{said}");
    }
    if !cut_short && record.kept.is_some() {
        println!("The work it left before is on its branch and not in the pull request yet.");
    }
    lift_question(connection, journal, record, "ended").await?;
    record.publication = record.standing.take();
    record.shown = None;
    record.pending = None;
    checkpoint(journal, record)?;
    Ok(cut_short)
}

/// Takes the base that the pull request was to get out of the branch again, with all that was done on top of
/// it: the pull request keeps the base it has, and nothing of the other one may reach that with later work.
/// What the run had left on its branch before stays there.
fn gives_up_its_base(record: &mut Record, trees: &Trees, journal: &Journal) -> Option<KeptWork> {
    let new = record.new_base.take()?;
    let place = record.progress.run.workplace()?.clone();
    let at = match trees.put_branch_back(&place.tree, &place.branch, &new.began) {
        Ok(at) => at,
        Err(error) => {
            tracing::debug!(%error, "the run's branch could not be put back");
            None
        }
    };
    let NewBase { branch, began, .. } = new;
    let Some(at) = at else {
        journal.note(&format!("its branch still has {branch} in it"));
        println!(
            "The branch {} still has {branch} in it: its worktree could not be put back to commit {began}.",
            place.branch
        );
        return None;
    };
    record.progress.run.stands_on(new.counted_from);
    if at != began {
        journal.note(&format!("the work with {branch} in it was commit {at}"));
        println!("The work with {branch} in it is not on the branch any more: it was commit {at}.");
    }
    let kept = record.kept.take().filter(|kept| kept.head == began)?;
    Some(KeptWork {
        goes_along: false,
        ..kept
    })
}

/// Whether what `run` leaves on its branch is published also when nothing is added to it, as all work on an
/// item that is still owed is. What was left there `before` and is not owed stays so, whatever was said of
/// it.
pub(super) fn is_owed(run: &Run, before: Option<&KeptWork>) -> bool {
    run.owes_its_item() || (!run.told().is_empty() && before.is_none_or(|kept| kept.owed))
}

/// What the run's branch holds on this machine and its pull request does not show, when only the run
/// has worked on it.
fn kept(record: &Record, trees: &Trees) -> Option<KeptWork> {
    let run = &record.progress.run;
    let place = run.workplace().filter(|_| !run.tree_changed())?;
    let head = stands_at(&record.checkout, &place.branch)?;
    let on = publication::replaced(record)?;
    // Work that is not owed stays so while nothing is added to it, whatever was said of it. That it was
    // brought together with what the pull request shows adds nothing.
    let is_still = |kept: &KeptWork| {
        kept.head == head
            || trees.joins(&head, &kept.head, &on).unwrap_or_else(|error| {
                tracing::debug!(%error, "what the run's branch joins could not be read");
                false
            })
    };
    let before = record.kept.as_ref().filter(|kept| is_still(kept));
    let owed = is_owed(run, before);
    (head != on).then_some(KeptWork {
        head,
        on,
        owed,
        goes_along: false,
    })
}

/// Whether work on the run's open pull request ended before it was published.
pub(super) fn ended_on_standing(record: &Record) -> bool {
    record.standing.is_some()
        && record.publication.is_none()
        && matches!(record.progress.run.state(), State::WaitingForPerson(_))
}
