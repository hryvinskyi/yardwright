//! `yw run delete`: what a run that is over left on this machine is deleted: its trees, what its programs
//! printed and its branch. The run itself stays written down, and nothing changes on the forge.
//!
//! Everything is looked at before anything goes, and one thing that would be lost keeps all of it. The trees
//! go first: a command that cleans up after one can still leave something there that keeps it, and prints
//! something itself. The branch goes last: while it is there, a deletion that was cut off is known not to be
//! done. The next run of the item can have the name of that branch, so the run writes down that its own is
//! gone.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_domain::run::RunReason;
use yw_domain::run::deletion::WorkDeletion;
use yw_run::{Forge as _, PrState, RunKey, State};
use yw_run_local::{Closed, GhForge, LetGo, OnlyHere, TreeError, Trees, branch_at};

use super::super::journal::record::{BranchDeletion, Record};
use super::super::journal::{Deletion, Journal};
use super::branch_names::BranchNames;
use super::cleaning::{clean_up_alone, give_up_left_standing};
use super::destination::GH;
use super::found::Found;
use super::layout::{checkout_of, run_trees};
use super::opened::{self, Closes, elsewhere, is_locked, kept, opened_path};
use super::refusals::{being_deleted, unwritable, worked_on};
use super::reviewed::waits_for_a_review;
use super::saved::checkpoint;
use super::tree::{pooled, standalone_tree};
use crate::context::Context;
use crate::failure::{Failure, sentence};

/// How long a process that only tells the server of the run is waited for.
const PATIENCE: Duration = Duration::from_secs(1);

/// How long it may take to see how a pull request stands.
const LOOK: Duration = Duration::from_secs(60);

/// How a deletion ended.
enum Ended {
    /// All of it is gone. The sentences say what was not cleaned up after the trees.
    Gone(Vec<String>),
    /// The branch holds commits that are nowhere else, and is there still.
    OnlyHere(OnlyHere),
}

/// Deletes the work that the run `key` left on this machine. Commits that are nowhere else go only with
/// somebody who `agreed` to it and named the commit the branch is at. What came of it is `noted` for the
/// listener that began this, which also waits for as long as another process has the opened tree in hand.
///
/// # Errors
/// A [`Failure`] when there is no such run, and with whatever keeps its work.
pub async fn delete(
    key: &RunKey,
    agreed: Option<&CommitSha>,
    noted: bool,
    ctx: &Context,
) -> Result<(), Failure> {
    let journal = Found::of(key, ctx)?.journal;
    let hold = journal
        .hold_deletion()
        .map_err(|error| unwritable(key, &error))?;
    let _hold = hold.ok_or_else(|| being_deleted(key))?;
    let ended = deleted(&journal, agreed, noted, ctx).await;
    if noted {
        note(&journal, agreed, &ended, ctx)?;
    }
    let record = Found::of(key, ctx)?.record;
    tell(&record, ended?, ctx)
}

/// Writes down for the listener how the deletion `ended`.
fn note(
    journal: &Journal,
    agreed: Option<&CommitSha>,
    ended: &Result<Ended, Failure>,
    ctx: &Context,
) -> Result<(), Failure> {
    let (became, uncleaned) = match ended {
        Ok(Ended::Gone(uncleaned)) => (WorkDeletion::Deleted, uncleaned.as_slice()),
        Ok(Ended::OnlyHere(only)) => (only_here(only), [].as_slice()),
        Err(failure) => {
            let why = RunReason::of(&elsewhere(failure, ctx));
            // A failure without a word leaves no note, which the listener has a sentence for.
            let Some(why) = why else { return Ok(()) };
            (WorkDeletion::Kept { why }, [].as_slice())
        }
    };
    let deletion = Deletion {
        agreed: agreed.cloned(),
        ended_at: OffsetDateTime::now_utc(),
        became,
        uncleaned: (!uncleaned.is_empty()).then(|| uncleaned.join(" ")),
    };
    let written = journal.write_deletion(Some(&deletion));
    written.map_err(|error| unwritable(journal.key(), &error))
}

fn only_here(only: &OnlyHere) -> WorkDeletion {
    WorkDeletion::OnlyHere {
        tip: only.tip.clone(),
        commits: only.commits.clone(),
        more: only.more,
    }
}

/// Says how it ended. The same is said of a run whose work was gone before.
fn tell(record: &Record, ended: Ended, ctx: &Context) -> Result<(), Failure> {
    let key = record.progress.run.key();
    match ended {
        Ended::Gone(uncleaned) => {
            ctx.printer.show(&WorkDeletion::Deleted, || {
                let mut said = format!(
                    "The work of run {key} is deleted from this machine. The run stays written down here, and nothing changed on the forge."
                );
                if let Some(then) = record.begins_in() {
                    said.push_str(&format!(
                        " The branch {} stays: it is that of the pull request the run went on in.",
                        then.branch
                    ));
                }
                for why in uncleaned {
                    said.push_str(&format!(" {why}"));
                }
                said
            });
            Ok(())
        }
        Ended::OnlyHere(only) => {
            // The refusal names the commits, for whoever reads no JSON.
            ctx.printer.show(&only_here(&only), String::new);
            let tip = &only.tip;
            let mut said =
                format!("The branch of run {key} stays: these commits are nowhere else.");
            for commit in &only.commits {
                said.push_str(&format!("\n  {} {}", commit.commit, commit.title));
            }
            if only.more > 0 {
                said.push_str(&format!("\n  and {} more", only.more));
            }
            said.push_str(&format!(
                "\nTo delete them too: yw run delete {key} --with-commits {tip}"
            ));
            Err(Failure::refused("run_commits_only_here", said).after_answer())
        }
    }
}

/// Whether the run in `record` left its work behind: it is over, and holds nothing any more.
///
/// # Errors
/// The refusal that says what its work is still for.
fn is_left(record: &Record) -> Result<(), Failure> {
    let run = &record.progress.run;
    let key = run.key();
    if record.hands_over() {
        return Err(Failure::refused(
            "run_not_over",
            format!(
                "Run {key} is not over: its item is still to be handed over to you. yw run resume {key} finishes that."
            ),
        ));
    }
    if !run.state().plain().is_over() {
        return Err(Failure::refused(
            "run_not_over",
            format!(
                "Run {key} is not over, so its work stays. {}",
                how_it_ends(record)
            ),
        ));
    }
    if record.lease.is_some() {
        return Err(Failure::refused(
            "run_holds_worktree",
            format!(
                "Run {key} still holds a worktree of the pool. yw run resume {key} gives it back."
            ),
        ));
    }
    Ok(())
}

/// How the person of the run in `record`, at whose work no process is, has it end. A run without a pull
/// request ends when it is stopped; one that has a pull request gives that back to them then, and ends once it
/// is merged or closed.
fn how_it_ends(record: &Record) -> String {
    let run = &record.progress.run;
    let key = run.key();
    let state = run.state();
    // One that may have pushed is not stopped.
    let can_stop = state.is_open()
        && (record.publication.is_none() || matches!(state, State::WaitingForCi(_)));
    match record.shown_in() {
        None if can_stop => format!("End it by yw run stop {key} first."),
        None => format!(
            "Its work may be on the forge already: have it finish there by yw run resume {key} first."
        ),
        Some(pull) if waits_for_a_review(record) => {
            format!("Merge or close {pull}, then use yw run status.")
        }
        Some(pull) => {
            let first = if can_stop {
                format!("End what it is at by yw run stop {key}")
            } else {
                format!("Have it give {pull} to you by yw run resume {key}")
            };
            format!("{first}, then merge or close {pull} and use yw run status.")
        }
    }
}

/// The branch that the run made for itself, where one stands `at` this commit by its name; none once yw
/// deleted that one, and none for a run that went on in a pull request, whose branch it is.
fn own_branch(record: &Record, at: &CommitSha) -> Option<BranchName> {
    let is_its_own = record.begins_in().is_none() && record.has_its_branch(at);
    let place = record.place().filter(|_| is_its_own);
    place.map(|place| place.branch.clone())
}

/// Where the tree is that the run has for itself alone; none for a run in a worktree of the pool, which it
/// gave back.
fn own_path(record: &Record) -> Option<PathBuf> {
    let place = record.place().filter(|_| !pooled(record));
    place.map(|place| place.tree.clone())
}

/// The pull requests that show the work of the run.
fn pulls_of(record: &Record) -> Vec<PrRef> {
    let mut pulls: Vec<PrRef> = Vec::new();
    let shown = [&record.publication, &record.standing]
        .into_iter()
        .flatten()
        .filter_map(|attempt| attempt.shown_in());
    let known = record.progress.run.published().into_iter().chain(shown);
    let asked = record.begins_in().map(|then| &then.asked.pr);
    for pull in known.chain(asked) {
        if !pulls.contains(pull) {
            pulls.push(pull.clone());
        }
    }
    pulls
}

/// Asks the forge itself whether `pull` is closed, whatever its base is by now: the run may have been over
/// for long, and a pull request can be opened again.
///
/// # Errors
/// The pull request is open, or the forge does not say.
fn is_closed(pull: &PrRef, checkout: &Path) -> Result<(), Failure> {
    let forge =
        GhForge::new(Path::new(GH), checkout).with_budget(Instant::now() + LOOK, Arc::default());
    match forge.state(pull) {
        Ok(PrState::Merged | PrState::Closed) => Ok(()),
        Ok(PrState::Open) => Err(Failure::refused(
            "run_pull_open",
            format!(
                "{pull} is open and the work may have to go on, so nothing was deleted. Close it or merge it first."
            ),
        )),
        Err(error) => {
            let unsaid =
                format!("GitHub did not say whether {pull} is closed, so nothing was deleted.");
            let why = sentence(&error.to_string());
            Err(Failure::refused("run_pull_unread", format!("{unsaid} {why}")).telling(unsaid))
        }
    }
}

/// The work of a run as it was found, once nothing keeps it.
struct Work<'a> {
    run: &'a Found,
    trees: Trees,
    /// The run's own tree, where it is or was.
    own: Option<PathBuf>,
    /// The commit the run's work is at.
    at: Option<CommitSha>,
    branch: Option<BranchName>,
}

/// Deletes the work of the run in `journal`, unless something keeps it.
async fn deleted(
    journal: &Journal,
    agreed: Option<&CommitSha>,
    in_turn: bool,
    ctx: &Context,
) -> Result<Ended, Failure> {
    let key = journal.key();
    let driving = journal.drive_within(PATIENCE).await;
    let driving = driving.map_err(|error| unwritable(key, &error))?;
    let _driving = driving.ok_or_else(|| worked_on(journal))?;
    // Read once nobody else can write it.
    let mut run = Found::of(key, ctx)?;
    is_left(&run.record)?;
    checkout_of(&run.record)?;
    let _opened = opened::hold(&run, in_turn)?;
    let work = Work::of(&run)?;
    let left = give_up_left_standing(journal, &run.record, ctx);
    let mut still: Vec<String> = left.iter().map(|left| sentence(left)).collect();
    let uncleaned = if work.is_gone()? {
        Vec::new()
    } else {
        for pull in pulls_of(&run.record) {
            is_closed(&pull, &run.record.checkout)?;
        }
        if let Some(only) = work.may_go(agreed)? {
            return Ok(Ended::OnlyHere(only));
        }
        let uncleaned = work.trees_go(ctx)?;
        let Work { trees, branch, .. } = work;
        if let Some(branch) = &branch {
            let gone = branch_goes(&trees, journal, &mut run.record, branch, agreed)?;
            if let LetGo::Stays(only) = gone {
                return Ok(Ended::OnlyHere(only));
            }
        }
        uncleaned
    };
    all_is_gone(journal, run.record)?;
    still.extend(uncleaned);
    Ok(Ended::Gone(still))
}

/// Writes down that nothing is left here of the work of the run in `record`.
fn all_is_gone(journal: &Journal, mut record: Record) -> Result<(), Failure> {
    let made_a_branch = record.place().is_some() && record.begins_in().is_none();
    let is_unwritten = made_a_branch && record.branch_deletion != Some(BranchDeletion::Done);
    if is_unwritten {
        record.branch_deletion = Some(BranchDeletion::Done);
    }
    if record.cleanup_pending {
        record.cleanup_pending = false;
        record.preparing_tree = None;
        return checkpoint(journal, &record);
    }
    if is_unwritten {
        write_down(journal, &record)?;
    }
    Ok(())
}

fn write_down(journal: &Journal, record: &Record) -> Result<(), Failure> {
    let written = journal.write(record);
    written.map_err(|error| unwritable(journal.key(), &error))
}

/// Deletes `branch`, which the run in `record` made. The commit it goes with is written down first: when this
/// process is cut off once it is gone, a branch of that name at another commit is known not to be the run's.
/// Of one that stays nothing is written, since its person can commit there.
///
/// # Errors
/// The branch could not be deleted, or the run cannot be written down. All else of its work is gone by then.
fn branch_goes(
    trees: &Trees,
    journal: &Journal,
    record: &mut Record,
    branch: &BranchName,
    agreed: Option<&CommitSha>,
) -> Result<LetGo, Failure> {
    let kept = |error: TreeError| branch_kept(branch, &error);
    let Some(at) = branch_at(&record.checkout, branch).map_err(kept)? else {
        return Ok(LetGo::Gone);
    };
    record.branch_deletion = Some(BranchDeletion::Begun { at });
    write_down(journal, record)?;
    let gone = trees.let_go(branch, agreed);
    if !matches!(gone, Ok(LetGo::Gone)) {
        record.branch_deletion = None;
        write_down(journal, record)?;
    }
    gone.map_err(kept)
}

impl<'a> Work<'a> {
    fn of(run: &'a Found) -> Result<Self, Failure> {
        let record = &run.record;
        let trees = run_trees(record);
        let own = own_path(record);
        if let Some(own) = &own {
            // It left its place when an earlier deletion was cut off.
            trees.put_back(own).map_err(|error| kept(own, &error))?;
        }
        let place = record.place();
        let stands = place.map(|place| branch_at(&record.checkout, &place.branch));
        let stands = stands
            .transpose()
            .map_err(|error| unread(&error))?
            .flatten();
        let is_passed_on = || BranchNames::of(&run.journal.beside()).went_on_from(record);
        let stands = stands.filter(|at| record.has_its_branch(at) && !is_passed_on());
        // One that is not there is not looked for again: a run that begins meanwhile can get its name.
        let branch = stands.as_ref().and_then(|at| own_branch(record, at));
        Ok(Self {
            run,
            trees,
            own,
            at: stands.or_else(|| place.map(|place| place.base.clone())),
            branch,
        })
    }

    /// Whether nothing of it is on this machine any more.
    fn is_gone(&self) -> Result<bool, Failure> {
        let record = &self.run.record;
        let opened = opened_path(record);
        let is_there = |tree: &Path| tree.exists() || !self.trees.left_of(tree).is_empty();
        if is_there(&opened) || self.own.as_deref().is_some_and(is_there) || self.is_printed()? {
            return Ok(false);
        }
        let branch = self.branch.as_ref();
        let at = branch.map(|branch| branch_at(&record.checkout, branch));
        let at = at.transpose().map_err(|error| unread(&error))?.flatten();
        Ok(at.is_none())
    }

    /// Whether something that the programs of the run printed is there.
    fn is_printed(&self) -> Result<bool, Failure> {
        let told = self.run.outputs().told(|_| false, None);
        let told = told.map_err(|error| unprinted(&error))?;
        Ok(told.iter().any(|output| output.is_kept))
    }

    /// Looks at all of it before any of it goes. The commits that would be lost with the branch and nobody
    /// `agreed` to lose; none when all of it may go.
    ///
    /// # Errors
    /// What keeps it: a tree that holds what is nowhere else or that git does not remove, or somebody who
    /// has the branch open.
    fn may_go(&self, agreed: Option<&CommitSha>) -> Result<Option<OnlyHere>, Failure> {
        let record = &self.run.record;
        if let (Some(own), Some(at)) = (&self.own, &self.at)
            && own.exists()
        {
            standalone_tree(record, own)?;
            let holds_work = self.trees.holds_work(own, at);
            may_go(own, holds_work.map_err(|error| kept(own, &error))?)?;
        }
        let opened_path = opened_path(record);
        if let Some(opened) = opened::there(self.run) {
            may_go(&opened.path, opened::holds_changes(self.run, &opened)?)?;
        } else if opened_path.exists() && !opened::is_cut_off(self.run) {
            // Nobody wrote down whose that is, so it could be anybody's work.
            return Err(Failure::refused(
                "run_tree_unknown",
                format!(
                    "What is in {} is not known here as a tree of the run, so nothing was deleted. Move it away and ask again.",
                    opened_path.display()
                ),
            ));
        }
        let Some(branch) = &self.branch else {
            return Ok(None);
        };
        let mut trees = vec![opened_path.as_path()];
        trees.extend(self.own.as_deref());
        let elsewhere = self.trees.open_elsewhere(branch, &trees);
        if let Some(tree) = elsewhere.map_err(|error| unread(&error))? {
            return Err(Failure::refused(
                "run_branch_open",
                format!(
                    "The branch {branch} is open in {}, so nothing was deleted. Switch to another one there and ask again.",
                    tree.display()
                ),
            ));
        }
        let only = self.trees.only_in(branch).map_err(|error| unread(&error))?;
        Ok(only.filter(|only| !only.may_go(agreed)))
    }

    /// Deletes its trees and then what its programs printed. The sentences say what was not cleaned up after
    /// the trees.
    ///
    /// # Errors
    /// Something of it could not be deleted. The branch is there then, and so is what was printed when it is a
    /// tree that stays.
    fn trees_go(&self, ctx: &Context) -> Result<Vec<String>, Failure> {
        let record = &self.run.record;
        let mut uncleaned = Vec::new();
        let mut left = Vec::new();
        if let (Some(own), Some(at)) = (&self.own, &self.at) {
            if own.exists() {
                uncleaned.extend(self.own_tree_goes(own, at, ctx)?);
            }
            self.forget(own);
            // A deletion that was cut off may have left them.
            self.trees.clear_away(own);
            left.extend(self.trees.left_of(own));
        }
        let closed = opened::remove_held(self.run, Closes::Person, ctx)?;
        uncleaned.extend(closed.uncleaned.map(|why| why.message));
        left.extend(closed.left);
        self.forget(&opened_path(record));
        if !left.is_empty() {
            let left: Vec<_> = left.iter().map(|path| path.display().to_string()).collect();
            return Err(Failure::refused(
                "run_files_left",
                format!(
                    "Files of removed trees could not be deleted: {}.",
                    left.join(", ")
                ),
            )
            .telling("Files of removed trees could not be deleted."));
        }
        self.delete_outputs()?;
        Ok(uncleaned)
    }

    fn delete_outputs(&self) -> Result<(), Failure> {
        let outputs = self.run.outputs();
        let deleted = outputs.delete_after(Duration::ZERO, OffsetDateTime::now_utc());
        deleted.map_err(|error| unprinted(&error))?;
        if self.is_printed()? {
            return Err(Failure::refused(
                "run_outputs_kept",
                "What the programs of the run printed could not all be deleted.",
            ));
        }
        Ok(())
    }

    /// Removes the run's own tree, once the project's commands cleaned up after it. Why not all of them
    /// did.
    fn own_tree_goes(
        &self,
        own: &Path,
        at: &CommitSha,
        ctx: &Context,
    ) -> Result<Vec<String>, Failure> {
        let Found {
            journal, record, ..
        } = self.run;
        let uncleaned = clean_up_alone(own, &self.trees, journal, record, ctx);
        let closed = self
            .trees
            .clear_before_removal(own)
            .and_then(|()| self.trees.close(own, at))
            .map_err(|error| kept(own, &error))?;
        match closed {
            Closed::Gone(_) => {
                let said = |why: &_| sentence(&format!("when the tree was to go, {why}"));
                Ok(uncleaned.iter().map(said).collect())
            }
            Closed::Stays => Err(Failure::refused(
                "run_tree_changed",
                format!(
                    "The tree in {} stays: changes appeared in it meanwhile. Look at them there and ask again.",
                    own.display()
                ),
            )),
        }
    }

    /// Has git forget the worktree at `tree`, whose files are gone: it would keep the branch for it.
    fn forget(&self, tree: &Path) {
        if tree.exists() {
            return;
        }
        if let Err(error) = self.trees.remove(tree) {
            tracing::debug!(%error, "git knew no worktree there");
        }
    }
}

/// Refuses for a tree that git would keep, or that holds something which is nowhere else.
fn may_go(tree: &Path, holds_something: bool) -> Result<(), Failure> {
    let place = tree.display();
    if holds_something {
        return Err(Failure::refused(
            "run_tree_changed",
            format!(
                "The tree in {place} holds changes that are nowhere else, so nothing was deleted. Commit them to a branch or undo them, and ask again."
            ),
        ));
    }
    if is_locked(tree) {
        return Err(Failure::refused(
            "run_tree_locked",
            format!(
                "The tree in {place} is locked, so nothing was deleted. Unlock it with git worktree unlock {place}, and ask again."
            ),
        ));
    }
    Ok(())
}

/// What git was asked before anything went.
fn unread(error: &TreeError) -> Failure {
    tracing::debug!(%error, "the branch of a run could not be looked at");
    let why = error.diagnostic();
    Failure::refused(
        "run_branch_unread",
        format!("What would be gone with the branch is not known, so nothing was deleted: {why}."),
    )
}

fn branch_kept(branch: &BranchName, error: &TreeError) -> Failure {
    tracing::debug!(%error, "the branch of a run could not be deleted");
    let why = error.diagnostic();
    Failure::refused(
        "run_branch_kept",
        format!("The branch {branch} was not deleted: {why}. All else of the run's work is."),
    )
}

fn unprinted(error: &io::Error) -> Failure {
    Failure::config(
        "run_outputs_unread",
        format!("What the programs of the run printed cannot be looked at: {error}."),
    )
}

#[cfg(test)]
#[path = "deleted_tests.rs"]
mod tests;
