//! `yw run tree`: a tree in which a person looks at the work of a run and tries it, beside the run's
//! own. It is at the commit of the work and on no branch, so the run goes on with its branch as ever. It
//! stays until the person closes it or, once the run is over, until it holds nothing that is nowhere
//! else.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use yw_client::git_dirs::GitDirs;
use yw_domain::commit::CommitSha;
use yw_domain::run::RunReason;
use yw_domain::run::copied::CopiedPaths;
use yw_domain::run::output::OutputStage;
use yw_domain::run::tree::{OpenedTree, RunTrees, TreePath};
use yw_run::RunKey;
use yw_run_local::{Closed, RunSettings, TreeError, Trees, branch_at, opening_records};

use super::super::journal::record::Record;
use super::super::journal::{Journal, Opened, OpenedHold, OpenedStage, Removal};
use super::super::order::{Refusal, places};
use super::super::settings::run_file;
use super::branch_names::BranchNames;
use super::cleaning::LetGo;
use super::found::Found;
use super::layout::runs_root;
use super::reviewed::{settle_a_review, waits_for_a_review};
use super::tree::{linked_tree, pooled};
use crate::commands::stop_signals::signals;
use crate::context::Context;
use crate::failure::{Failure, sentence};

#[path = "opened_preparation.rs"]
mod preparation;

use preparation::prepared;

/// How long another process that has the tree in hand is waited for: one that only looks who has it is
/// gone at once.
const PATIENCE: Duration = Duration::from_secs(1);

/// Why a tree is not ready that is there still after the clean-up commands ran in it.
const CLEANED_UP: &str =
    "The clean-up commands ran in the tree, so it has to be prepared again before it is used.";

/// The trees in which the work of the run in `journal` can be looked at.
pub(in crate::commands::run) fn trees_of(journal: &Journal, record: &Record) -> RunTrees {
    RunTrees {
        own: own_tree(record).as_deref().and_then(told),
        opened: opened_of(journal, record),
    }
}

/// Where the opened tree of the run is, or will be.
pub(in crate::commands::run) fn opened_path(record: &Record) -> PathBuf {
    let key = record.progress.run.key();
    runs_root(&record.checkout).join(format!("{key}-open"))
}

/// A path as it is told; none for one that is no text on one line.
pub(in crate::commands::run) fn told(path: &Path) -> Option<TreePath> {
    path.to_str().and_then(|path| TreePath::parse(path).ok())
}

/// Whether the run is over, or may be once its pull request is looked at, and a tree is open for it or
/// files are left of one that was removed.
pub(in crate::commands::run) fn may_be_left_over(journal: &Journal, record: &Record) -> bool {
    let is_there = journal.opened().is_some_and(|opened| opened.is_there());
    (is_over(record) || waits_for_a_review(record)) && (is_there || !left_of(record).is_empty())
}

/// Where files are that could not be deleted of trees that were opened for the run and closed.
pub(in crate::commands::run) fn left_of(record: &Record) -> Vec<PathBuf> {
    trees(record).left_of(&opened_path(record))
}

fn is_over(record: &Record) -> bool {
    record.progress.run.state().plain().is_over()
}

/// The tree the run itself has now.
pub(in crate::commands::run) fn own_tree(record: &Record) -> Option<PathBuf> {
    let path = if pooled(record) {
        record.lease.as_ref().map(|lease| lease.path.clone())
    } else {
        record.place().map(|place| place.tree.clone())
    };
    path.filter(|path| path.is_dir())
}

fn opened_of(journal: &Journal, record: &Record) -> OpenedTree {
    let half_removed = half_removed(journal, record);
    let half_removed = half_removed.as_deref();
    let closed = |why: Option<&str>| {
        if own_tree(record).is_some() {
            return OpenedTree::None { why: None };
        }
        match commit_of(journal, record) {
            Ok(_) => OpenedTree::Closed {
                why: half_removed.or(why).and_then(RunReason::of),
            },
            Err(failure) => OpenedTree::None {
                why: match (half_removed, why) {
                    (Some(half_removed), _) => RunReason::of(half_removed),
                    (None, Some(why)) => RunReason::of(&format!("{why} {}", failure.message)),
                    (None, None) => RunReason::of(&failure.message),
                },
            },
        }
    };
    if half_removed.is_some() {
        return closed(None);
    }
    let Some(opened) = seen(journal) else {
        return closed(None);
    };
    let Some(path) = told(&opened.path) else {
        return OpenedTree::None {
            why: RunReason::of("The path of its tree cannot be told."),
        };
    };
    let is_ready = match opened.stage {
        OpenedStage::Failed => return closed(opened.why.as_deref()),
        OpenedStage::Making | OpenedStage::Preparing => return OpenedTree::Opening { path },
        OpenedStage::Unready => false,
        OpenedStage::Ready => true,
    };
    let why = match opened.removal {
        Some(Removal::Begun) => return OpenedTree::Closing { path },
        Some(Removal::Failed(why)) => Some(why),
        None => opened.why,
    };
    // One git cannot look at is kept: it may hold anything.
    let holds_changes = trees(record)
        .holds_changes(&opened.path, &opened.at)
        .unwrap_or(true);
    OpenedTree::Open {
        path,
        at: opened.at,
        is_ready,
        holds_changes,
        why: why.as_deref().and_then(RunReason::of),
    }
}

/// What is to be known of the opened tree when the process that removed it ended while the tree was on
/// its way out. Whatever is in its place then is not the tree.
fn half_removed(journal: &Journal, record: &Record) -> Option<String> {
    let path = opened_path(record);
    let is_leaving = || trees(record).is_leaving(&path);
    // Looked at again: the process that had it in hand may have been done just now.
    let is_half_removed = is_leaving() && !journal.is_opened_held() && is_leaving();
    let in_its_place = path.file_name().filter(|_| path.exists());
    is_half_removed.then(|| {
        let known =
            "The process that removed the tree ended before it was gone. The next one puts it back";
        match in_its_place {
            Some(name) => format!(
                "{known} once what is at {} now is moved away.",
                name.display()
            ),
            None => format!("{known}."),
        }
    })
}

/// The opened tree as somebody sees it who does not have it in hand; none when it is not there.
fn seen(journal: &Journal) -> Option<Opened> {
    let written = journal.opened()?;
    if written.is_worked_on() && journal.is_opened_held() {
        return Some(written);
    }
    // Read again: the process that had it in hand may have been done just now.
    in_hand(journal)
}

/// The opened tree as the process finds it that has it in hand; none when it is not there. What another
/// process began and did not end is accounted for.
fn in_hand(journal: &Journal) -> Option<Opened> {
    let mut opened = journal.opened()?;
    if opened.removal == Some(Removal::Begun) {
        // The tree leaves its place whole, with the file that git has in every worktree: what is there
        // without it is something else.
        if !opened.path.join(".git").is_file() {
            return None;
        }
        opened.removal = None;
    }
    let cut_off = |stage, why: &str| Opened {
        stage,
        why: Some(why.to_owned()),
        ..opened.clone()
    };
    let opened = match opened.stage {
        OpenedStage::Making => cut_off(
            OpenedStage::Failed,
            "The process that made the tree ended before it was there.",
        ),
        OpenedStage::Preparing => cut_off(
            OpenedStage::Unready,
            "The process that prepared the tree ended before it was done.",
        ),
        OpenedStage::Unready | OpenedStage::Ready | OpenedStage::Failed => opened,
    };
    (opened.stage == OpenedStage::Failed || opened.path.is_dir()).then_some(opened)
}

/// The commit a tree is opened at: the one that the branch of the run in `journal` stands at.
///
/// # Errors
/// The refusal that says why there is none to open.
fn commit_of(journal: &Journal, record: &Record) -> Result<CommitSha, Failure> {
    let run = &record.progress.run;
    let key = run.key();
    let place = run.workplace().ok_or_else(|| {
        Failure::refused(
            "run_without_work",
            format!("Run {key} has no work to look at yet."),
        )
    })?;
    let at = branch_at(&record.checkout, &place.branch).ok().flatten();
    let is_passed_on = || BranchNames::of(&journal.beside()).went_on_from(record);
    let at = at.filter(|at| record.has_its_branch(at) && !is_passed_on());
    if is_over(record) {
        let branch = &place.branch;
        let work = if at.is_some() {
            format!("Its work is in the branch {branch}.")
        } else {
            format!("Its branch {branch} is not in the checkout any more.")
        };
        return Err(Failure::refused(
            "run_over",
            format!("Run {key} is over, so no tree is opened for it. {work}"),
        ));
    }
    at.ok_or_else(|| {
        Failure::refused(
            "run_branch_gone",
            format!(
                "The branch {} of run {key} is not in the checkout any more.",
                place.branch
            ),
        )
    })
}

fn trees(record: &Record) -> Trees {
    Trees::new(&record.checkout, &runs_root(&record.checkout))
}

/// Prints where the work of the run `key` can be looked at. When the run has no tree of its own now, one
/// is opened for it, or prepared again when it is not ready. With `in_turn` it waits for as long as
/// another process has that tree in hand.
///
/// # Errors
/// A [`Failure`] when there is no such run, no tree can be opened for it, or it is not ready.
pub fn open(key: &RunKey, in_turn: bool, ctx: &Context) -> Result<(), Failure> {
    let run = Found::of(key, ctx)?;
    let (run, _hold) = match own_tree(&run.record) {
        Some(_) => (run, None),
        None => {
            let hold = hold(&run, in_turn)?;
            // The run may have gone on until the tree was free.
            (Found::of(key, ctx)?, Some(hold))
        }
    };
    if let Some(own) = own_tree(&run.record) {
        show(&run, &own, ctx);
        return Ok(());
    }
    let opened = match in_hand(&run.journal) {
        Some(opened) if opened.stage != OpenedStage::Failed => opened,
        Some(_) | None => make(&run, ctx)?,
    };
    if opened.stage != OpenedStage::Ready {
        prepare(&run, opened.clone(), ctx).map_err(|failure| {
            unready(format!(
                "{} The tree is in {}; yw run tree {key} prepares it again.",
                sentence(&failure.message),
                opened.path.display()
            ))
        })?;
    }
    show(&run, &opened.path, ctx);
    Ok(())
}

/// Who has the opened tree of a run removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Closes {
    /// Its person, who then knows what is told of the tree before it.
    Person,
    /// A look at whether the run is over, which its person may not know of.
    Look,
}

/// Removes the tree that is opened for the run `key`. With `in_turn` it waits for as long as another
/// process has the tree in hand.
///
/// # Errors
/// A [`Failure`] when there is no such run, or the tree holds what is nowhere else.
pub fn close(key: &RunKey, in_turn: bool, ctx: &Context) -> Result<(), Failure> {
    remove(&Found::of(key, ctx)?, Closes::Person, in_turn, ctx)
}

/// Removes the tree that is opened for the run `key` when nothing more happens in the run. Its pull
/// request is looked at first: it may be merged by now. When the tree is gone already, what is written
/// of why not all was cleaned up after it stays.
///
/// # Errors
/// As [`close`], and when the pull request cannot be looked at.
pub async fn close_once_over(key: &RunKey, in_turn: bool, ctx: &Context) -> Result<(), Failure> {
    let mut run = Found::of(key, ctx)?;
    if waits_for_a_review(&run.record) {
        settle_a_review(&run.journal, ctx).await?;
        run = Found::of(key, ctx)?;
    }
    if is_over(&run.record) {
        remove(&run, Closes::Look, in_turn, ctx)?;
    }
    Ok(())
}

fn remove(run: &Found, closes: Closes, in_turn: bool, ctx: &Context) -> Result<(), Failure> {
    let _hold = hold(run, in_turn)?;
    closed(run, &remove_held(run, closes, ctx)?, ctx);
    Ok(())
}

/// The opened tree as the process finds it that has it in hand, when it can be worked in.
pub(super) fn there(run: &Found) -> Option<Opened> {
    in_hand(&run.journal).filter(|opened| opened.stage != OpenedStage::Failed)
}

/// What became of an opened tree that is not there any more.
pub(super) struct Removed {
    /// Whether it was there until now.
    was_open: bool,
    /// Where files of removed trees are that could not be deleted.
    pub left: Vec<PathBuf>,
    /// Why not all was cleaned up after it.
    pub uncleaned: Option<Failure>,
}

/// Removes the opened tree, for the process that has it in hand.
///
/// # Errors
/// The tree is still there, as it holds what is nowhere else or git keeps it.
pub(super) fn remove_held(run: &Found, closes: Closes, ctx: &Context) -> Result<Removed, Failure> {
    if is_cut_off(run) {
        clear_unmade(run, &opened_path(&run.record))?;
    }
    let Some(mut opened) = there(run) else {
        trees(&run.record).clear_away(&opened_path(&run.record));
        let kept = match closes {
            Closes::Person => None,
            Closes::Look => run.journal.opened().filter(|opened| !opened.is_there()),
        };
        write(run, kept.as_ref())?;
        return Ok(Removed {
            was_open: false,
            left: left_of(&run.record),
            uncleaned: None,
        });
    };
    let became = match holds_changes(run, &opened) {
        Ok(true) => Ok((Closed::Stays, None)),
        Ok(false) => removed(run, &mut opened, ctx),
        Err(failure) => Err(failure),
    };
    match became {
        Ok((Closed::Gone(left), uncleaned)) => {
            let gone = uncleaned.as_ref().map(|why| Opened {
                stage: OpenedStage::Failed,
                why: Some(outside(why, ctx)),
                removal: None,
                ..opened
            });
            write(run, gone.as_ref())?;
            Ok(Removed {
                was_open: true,
                left,
                uncleaned,
            })
        }
        Ok((Closed::Stays, _)) => {
            // Why is not written: whether it holds changes is looked at each time the tree is told.
            let kept = Opened {
                removal: None,
                ..opened
            };
            write(run, Some(&kept))?;
            Err(changed(&kept))
        }
        Err(failure) => {
            // That it is not in its place is looked at each time the tree is told.
            let is_leaving = trees(&run.record).is_leaving(&opened.path);
            let kept = Opened {
                removal: (!is_leaving).then(|| Removal::Failed(elsewhere(&failure, ctx))),
                ..opened
            };
            write(run, Some(&kept))?;
            Err(failure)
        }
    }
}

/// Says that no tree is open for the run now, where the files are that could not be deleted, and what was
/// not cleaned up after it.
fn closed(run: &Found, removed: &Removed, ctx: &Context) {
    let Removed {
        was_open,
        left,
        uncleaned,
    } = removed;
    let key = run.journal.key();
    let uncleaned = uncleaned.as_ref().map(|why| why.message.as_str());
    let left: Vec<_> = left.iter().map(|path| path.display().to_string()).collect();
    ctx.printer.show(
        &serde_json::json!({
            "run": key,
            "closed": was_open,
            "left": left,
            "not_cleaned_up": uncleaned,
        }),
        || {
            let mut said = if *was_open {
                format!("The tree of run {key} is removed.")
            } else {
                format!("No tree is open for run {key}.")
            };
            if !left.is_empty() {
                let left = left.join(", ");
                said.push_str(&format!(
                    " Files of removed trees could not be deleted: {left}."
                ));
            }
            if let Some(why) = uncleaned {
                said.push_str(&format!(" {why}"));
            }
            said
        },
    );
}

/// Why something failed, as it is told in the browser: without what must not leave this machine.
pub(super) fn elsewhere(failure: &Failure, ctx: &Context) -> String {
    Refusal::of(failure, &places(ctx)).why
}

/// The same without where the rest of it is said.
fn outside(failure: &Failure, ctx: &Context) -> String {
    let told = failure.told.clone();
    told.unwrap_or_else(|| elsewhere(failure, ctx))
}

pub(super) fn holds_changes(run: &Found, opened: &Opened) -> Result<bool, Failure> {
    linked_tree(&run.record, &opened.path)?;
    trees(&run.record)
        .holds_changes(&opened.path, &opened.at)
        .map_err(|error| kept(&opened.path, &error))
}

fn changed(opened: &Opened) -> Failure {
    let path = opened.path.display();
    Failure::refused(
        "run_tree_changed",
        format!(
            "The tree in {path} stays: it holds changes that are nowhere else. Commit them to a branch or undo them, and close it again. git worktree remove --force removes it with them."
        ),
    )
}

fn changed_meanwhile(opened: &Opened) -> Failure {
    let path = opened.path.display();
    Failure::refused(
        "run_tree_changed",
        format!(
            "The tree in {path} stays: changes appeared in it while the clean-up commands ran, and git does not ignore them. Look at them there. When a command left them, delete them or have the commands leave none. Then close the tree again. git worktree remove --force removes it with them."
        ),
    )
}

fn locked(opened: &Opened) -> Failure {
    let path = opened.path.display();
    Failure::refused(
        "run_tree_locked",
        format!(
            "The tree in {path} was not removed: it is locked. Unlock it with git worktree unlock {path}, and close it again."
        ),
    )
}

/// Whether git keeps the worktree at `path` because somebody locked it: git has a file for the lock.
pub(super) fn is_locked(path: &Path) -> bool {
    GitDirs::at(path).is_some_and(|dirs| dirs.git_dir().join("locked").exists())
}

pub(super) fn kept(path: &Path, error: &TreeError) -> Failure {
    tracing::debug!(%error, "an opened tree could not be removed");
    let path = path.display();
    let why = error.diagnostic();
    let said = if let TreeError::NotPutBack { files, .. } = error {
        let files = files.display();
        format!("The tree of {path} is in {files}: {why}. Move away what is there and try again.")
    } else {
        format!("The tree in {path} was not removed: {why}.")
    };
    Failure::refused("run_tree_kept", said)
}

/// Removes a tree in which no changes were seen, once the project's commands cleaned up after it.
/// Beside what became of it, why not all of them did. A tree they ran in is not ready any more, which
/// `opened` says from then on. None run for a tree that git would keep.
///
/// # Errors
/// The tree is still there, also when that is because of what appeared in it while the commands ran.
fn removed(
    run: &Found,
    opened: &mut Opened,
    ctx: &Context,
) -> Result<(Closed, Option<Failure>), Failure> {
    if is_locked(&opened.path) {
        return Err(locked(opened));
    }
    let settings = settings_now(&run.record);
    let cleans_up = settings
        .as_ref()
        .is_ok_and(|settings| !settings.clean_up.is_empty());
    if cleans_up {
        // Written before they run: this process may be cut off meanwhile.
        opened.stage = OpenedStage::Unready;
        opened.why = Some(CLEANED_UP.to_owned());
    }
    let closing = Opened {
        removal: Some(Removal::Begun),
        ..opened.clone()
    };
    write(run, Some(&closing))?;
    let uncleaned = match settings {
        Ok(settings) => clean_up(run, &opened.path, &settings, ctx),
        Err(failure) => Some(nothing_cleaned_up(failure)),
    };
    let closed = trees(&run.record)
        .close(&opened.path, &opened.at)
        .map_err(|error| kept(&opened.path, &error));
    match (closed, uncleaned) {
        (Ok(Closed::Stays), uncleaned) if cleans_up => {
            Err(with(changed_meanwhile(opened), uncleaned, ctx))
        }
        (Ok(closed), uncleaned) => Ok((closed, uncleaned)),
        (Err(failure), uncleaned) => Err(with(failure, uncleaned, ctx)),
    }
}

/// Cleans up after the opened tree at `path`. Why not all of it is done; none when it is, or there is
/// nothing to do.
fn clean_up(run: &Found, path: &Path, settings: &RunSettings, ctx: &Context) -> Option<Failure> {
    let records = run.journal.records();
    let goes = LetGo {
        run: run.journal.key(),
        tree: path,
        trees: &trees(&run.record),
        settings,
        records: &records,
    };
    if !goes.has_something() {
        return None;
    }
    let printed = opening_records(&records, &run.record.progress.run);
    let (stop, _heard) = signals();
    let uncleaned = goes.clean_up(&settings.clean_up, printed, stop, ctx);
    if uncleaned.is_empty() {
        return None;
    }
    Some(Failure::refused(
        "run_tree_not_cleaned_up",
        format!("When the tree was to go, {}.", uncleaned.join(", ")),
    ))
}

fn nothing_cleaned_up(failure: Failure) -> Failure {
    let said = |why: String| format!("No clean-up command ran for the tree: {why}");
    Failure {
        message: said(failure.message),
        told: failure.told.map(said),
        ..failure
    }
}

/// A failure that tells too why not all was cleaned up.
fn with(failure: Failure, uncleaned: Option<Failure>, ctx: &Context) -> Failure {
    let Some(uncleaned) = uncleaned else {
        return failure;
    };
    let told = (failure.told.is_some() || uncleaned.told.is_some()).then(|| {
        [&failure, &uncleaned]
            .map(|why| outside(why, ctx))
            .join(" ")
    });
    Failure {
        message: format!("{} {}", failure.message, uncleaned.message),
        told,
        ..failure
    }
}

/// The settings of the project's runs as they are now, which hold for a tree opened for a person. The
/// code of a fork gets no file of the checkout there either.
pub(super) fn settings_now(record: &Record) -> Result<RunSettings, Failure> {
    let dirs = GitDirs::at(&record.checkout)
        .ok_or_else(|| unready("The checkout of the run is not there any more."))?;
    let mut settings = run_file(&dirs)?.settings;
    if record.works_with_fork_code() {
        settings.copy = CopiedPaths::default();
    }
    Ok(settings)
}

/// Whether the process that made the tree ended before it was there. Asked by whoever has the tree in
/// hand.
pub(super) fn is_cut_off(run: &Found) -> bool {
    let opened = run.journal.opened();
    opened.is_some_and(|opened| opened.stage == OpenedStage::Making)
}

/// Clears away what is at `path` of a tree that never came to be. Nobody worked in it yet.
fn clear_unmade(run: &Found, path: &Path) -> Result<(), Failure> {
    // Git makes the directory first, and until something is in it nothing says whose it is.
    if let Err(error) = fs::remove_dir(path) {
        tracing::debug!(%error, "no empty directory was cleared away");
    }
    linked_tree(&run.record, path)?;
    match trees(&run.record).discard(path) {
        Err(error) if path.exists() => Err(kept(path, &error)),
        // Git knows a tree still whose directory somebody removed, and says so when it knows none.
        Ok(()) | Err(_) => Ok(()),
    }
}

/// The hold on the tree, for a process that does something with it: `in_turn`, or soon. A tree that
/// the one before it left half removed is back in its place.
pub(super) fn hold(run: &Found, in_turn: bool) -> Result<OpenedHold, Failure> {
    let key = run.journal.key();
    let held = if in_turn {
        run.journal.hold_opened_in_turn().map(Some)
    } else {
        run.journal.hold_opened(PATIENCE)
    };
    let held = held.map_err(|error| {
        Failure::config(
            "run_tree_lock",
            format!("The lock of the tree of run {key} cannot be used: {error}."),
        )
    })?;
    let held = held.ok_or_else(|| {
        Failure::refused(
            "run_tree_busy",
            format!("Another process has the tree of run {key} in hand; try again in a moment."),
        )
    })?;
    run.journal
        .end_unseen(|stage| stage == OutputStage::Opening);
    let path = opened_path(&run.record);
    trees(&run.record)
        .put_back(&path)
        .map_err(|error| kept(&path, &error))?;
    Ok(held)
}

/// Makes a tree at the commit of the run's work. Why that failed is written down.
fn make(run: &Found, ctx: &Context) -> Result<Opened, Failure> {
    let opened = Opened {
        path: opened_path(&run.record),
        at: commit_of(&run.journal, &run.record)?,
        stage: OpenedStage::Making,
        why: None,
        removal: None,
    };
    if let Err(failure) = made(run, &opened) {
        let failed = Opened {
            stage: OpenedStage::Failed,
            why: Some(elsewhere(&failure, ctx)),
            ..opened
        };
        write(run, Some(&failed))?;
        return Err(failure);
    }
    Ok(opened)
}

fn made(run: &Found, opened: &Opened) -> Result<(), Failure> {
    let is_free = is_cut_off(run) || !opened.path.exists();
    if is_free {
        clear_unmade(run, &opened.path)?;
    } else {
        linked_tree(&run.record, &opened.path)?;
    }
    write(run, Some(opened))?;
    let trees = trees(&run.record);
    trees.open(&opened.path, &opened.at).map_err(|error| {
        tracing::debug!(%error, "a tree could not be opened");
        if is_free && let Err(error) = trees.discard(&opened.path) {
            tracing::debug!(%error, "nothing was left of a tree that could not be opened");
        }
        let why = error.diagnostic();
        Failure::refused(
            "run_tree_not_made",
            format!("The tree could not be made: {why}."),
        )
    })
}

fn unready(why: impl Into<String>) -> Failure {
    Failure::refused("run_tree_unready", why)
}

/// Copies the files that git does not keep into a tree and runs the project's own commands that prepare
/// it, and writes down whether all of that succeeded.
///
/// # Errors
/// Why the tree is not ready.
fn prepare(run: &Found, opened: Opened, ctx: &Context) -> Result<(), Failure> {
    let preparing = Opened {
        stage: OpenedStage::Preparing,
        why: None,
        removal: None,
        ..opened
    };
    write(run, Some(&preparing))?;
    let prepared = settings_now(&run.record)
        .and_then(|settings| prepared(run, &preparing.path, &settings, ctx));
    let stage = if prepared.is_ok() {
        OpenedStage::Ready
    } else {
        OpenedStage::Unready
    };
    let opened = Opened {
        stage,
        why: prepared.as_ref().err().map(|why| elsewhere(why, ctx)),
        ..preparing
    };
    write(run, Some(&opened))?;
    prepared
}

fn write(run: &Found, opened: Option<&Opened>) -> Result<(), Failure> {
    run.journal.write_opened(opened).map_err(|error| {
        Failure::config(
            "run_tree_unwritable",
            format!(
                "What is known of the tree of run {} could not be written: {error}.",
                run.journal.key()
            ),
        )
    })
}

fn show(run: &Found, path: &Path, ctx: &Context) {
    ctx.printer.show(
        &serde_json::json!({
            "run": run.journal.key(),
            "path": told(path),
        }),
        || path.display().to_string(),
    );
}

#[cfg(test)]
#[path = "opened_tests.rs"]
mod tests;
