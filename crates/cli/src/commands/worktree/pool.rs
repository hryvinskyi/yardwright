//! A checkout's pool of worktrees as a command finds it: from any work tree of the repository that
//! lends it — its main work tree, one of the pool's worktrees, or another linked worktree — as a
//! worktree is never a pool of its own. The pool's worktrees, where each lives, what this machine
//! knows of each, the lock whatever resets, prepares or stops one holds, and the mark that says a
//! worktree was prepared.
//!
//! The pool is declared only by the settings file in the repository's git directory, which no
//! branch carries, so a command it names is only ever the member's own; its worktrees are told
//! apart by where they lie. A worktree is marked prepared in its own git directory, never in its
//! tree, and only when git says it is a worktree of the same repository.

use std::fmt;
use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use time::OffsetDateTime;

use yw_client::checkout::Checkout;
use yw_client::credentials::CredentialKey;
use yw_client::git_dirs::GitDirs;
use yw_client::paths::{canonical, plain, same_dir};
use yw_client::state::{PoolRecord, StateDir, WorktreeHoldRecord, WorktreeState};
use yw_client::worktree_pool::{
    PoolWorktree, WorktreeSettings, pool_id, read_marker, read_settings, settings_file,
    write_marker,
};
use yw_domain::ids::SessionId;
use yw_domain::worktree::{AgentKey, PoolId, Silence, WorktreeName};

use crate::commands::worktree::holders::Holders;
use crate::commands::worktree::locks::{self, Turn};
use crate::commands::worktree::select::Facts;
use crate::failure::{Failure, sentence};

/// Why a worktree was not marked prepared.
#[derive(Debug)]
pub enum NotMarked {
    /// The directory is no worktree of the checkout's repository.
    Refused(String),
    /// The file system failed.
    Io(io::Error),
}

impl NotMarked {
    /// What happened, as the end of a sentence about the worktree.
    pub fn reason(&self) -> String {
        match self {
            Self::Refused(reason) => reason.clone(),
            Self::Io(_) => "its mark of being prepared could not be written".to_owned(),
        }
    }
}

impl fmt::Display for NotMarked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(reason) => f.write_str(reason),
            Self::Io(error) => write!(f, "the file system failed: {error}"),
        }
    }
}

impl From<io::Error> for NotMarked {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// One checkout's pool of worktrees.
#[derive(Debug, Clone)]
pub struct Pool {
    checkout: Checkout,
    git: GitDirs,
    settings: WorktreeSettings,
    id: PoolId,
    /// The directory `state` is in, beside that of other projects.
    state_base: PathBuf,
    state: StateDir,
    files: WorktreeState,
}

impl Pool {
    /// The pool of the repository `here` is a work tree of, with this machine's state under
    /// `state_base`, and the worktree of it `here` is, when it is one.
    ///
    /// # Errors
    /// A configuration [`Failure`] saying that the repository declares no pool, why its declaration
    /// cannot be used, or that `here` belongs to another project than the checkout that lends the
    /// pool, whose worktrees are held in its own.
    pub fn locate(
        here: &Checkout,
        state_base: &Path,
    ) -> Result<(Self, Option<WorktreeName>), Failure> {
        Self::find(here, state_base)?.ok_or_else(|| no_pool(here))
    }

    /// [`Pool::locate`], `None` when the repository declares no pool.
    ///
    /// # Errors
    /// Those of [`Pool::locate`] but the first.
    pub fn find(
        here: &Checkout,
        state_base: &Path,
    ) -> Result<Option<(Self, Option<WorktreeName>)>, Failure> {
        let Some(dirs) = GitDirs::around(here.root()) else {
            return Ok(None);
        };
        let unusable = |text: String| Failure::config("no_worktree_pool", text);
        let Some(main) = dirs.main_work_tree().map(|main| plain(&main)) else {
            return match fs::symlink_metadata(settings_file(&dirs)) {
                Ok(_) => Err(unusable(format!(
                    "{} declares a pool, but its repository has no main work tree to lend it from.",
                    settings_file(&dirs).display()
                ))),
                Err(_) => Ok(None),
            };
        };
        let Some(settings) = read_settings(&dirs, &main)
            .map_err(|error| Failure::config("invalid_checkout", sentence(&error.to_string())))?
        else {
            return Ok(None);
        };
        let lender = Checkout::discover(&main)
            .map_err(|error| Failure::config("invalid_checkout", sentence(&error.to_string())))?
            .filter(|lender| lender.root() == main)
            .unwrap_or_else(|| {
                Checkout::new(main.clone(), here.file_name(), here.config().clone())
            });
        verify_project(&lender, here)?;
        let main_git = GitDirs::at(&main).ok_or_else(|| {
            unusable(format!(
                "The checkout at {} that lends the pool is no git work tree.",
                main.display()
            ))
        })?;
        let id = pool_id(&settings.root).map_err(|_| {
            unusable(format!(
                "The pool at {} cannot be named on this machine.",
                settings.root.display()
            ))
        })?;
        let state = StateDir::new(state_base, &project_of(&lender));
        let files = state.worktrees(&id);
        let pool = Self {
            checkout: lender,
            git: main_git,
            settings,
            id,
            state_base: state_base.to_path_buf(),
            state,
            files,
        };
        let inside = pool.worktree_of(dirs.work_tree());
        Ok(Some((pool, inside)))
    }

    /// The pool as its file says it now.
    ///
    /// # Errors
    /// Those of [`Pool::locate`], also for a checkout that belongs to another project by now.
    pub fn reread(&self) -> Result<Self, Failure> {
        Self::locate(&self.checkout, &self.state_base).map(|(now, _)| now)
    }

    /// The worktree of the pool whose top is `work_tree`, when it is one.
    fn worktree_of(&self, work_tree: &Path) -> Option<WorktreeName> {
        let here = canonical(work_tree).ok()?;
        self.names()
            .into_iter()
            .find(|name| canonical(&self.path(name)).is_ok_and(|path| path == here))
    }

    /// The pool's id.
    pub fn id(&self) -> &PoolId {
        &self.id
    }

    /// The pool's settings.
    pub fn settings(&self) -> &WorktreeSettings {
        &self.settings
    }

    /// The checkout that lends the pool.
    pub fn checkout(&self) -> &Checkout {
        &self.checkout
    }

    /// What this machine knows of the pool's worktrees.
    pub fn files(&self) -> &WorktreeState {
        &self.files
    }

    /// The project the pool is lent for: that of the lending checkout.
    pub fn project(&self) -> CredentialKey {
        project_of(&self.checkout)
    }

    /// What this machine remembers of the pool's project.
    pub fn state(&self) -> &StateDir {
        &self.state
    }

    /// Records the holder `name` was taken for, which every later sign of life is sent for, and
    /// then where the pool's worktrees live and the repository the lending checkout names, which
    /// those signs of life carry with the branch each worktree is on. The pool's record is
    /// optional: one that cannot be written is logged and the hold's record stands. What was learned
    /// of the worktree's code under another hold is deleted, and `tell` is told what could not be.
    ///
    /// # Errors
    /// The file system's failure to write the hold's record.
    pub fn remember_hold(
        &self,
        name: &WorktreeName,
        record: &WorktreeHoldRecord,
        tell: &dyn Fn(&str),
    ) -> io::Result<()> {
        self.holders(tell).remember(name, record)?;
        let pool = PoolRecord {
            root: self.settings.root.clone(),
            repo: self.checkout.named_repo(),
        };
        if let Err(error) = self.files.remember_pool(&pool) {
            tracing::debug!(error = %error, "where the pool's worktrees live could not be recorded");
        }
        Ok(())
    }

    /// Forgets who held the worktree `name`, and what was learned of its code under that hold. `tell`
    /// is told what of that could not be deleted.
    ///
    /// # Errors
    /// The file system's failure to delete the hold's record.
    pub fn forget_hold(&self, name: &WorktreeName, tell: &dyn Fn(&str)) -> io::Result<()> {
        self.holders(tell).forget(name)
    }

    fn holders<'a>(&'a self, tell: &'a dyn Fn(&str)) -> Holders<'a> {
        Holders {
            files: &self.files,
            root: Some(&self.settings.root),
            state_base: &self.state_base,
            tell,
        }
    }

    /// The pool's worktrees, in order.
    pub fn names(&self) -> Vec<WorktreeName> {
        self.settings.names()
    }

    /// The worktree `name`, when it is one of the pool's.
    ///
    /// # Errors
    /// A configuration [`Failure`] naming the pool's worktrees.
    pub fn known(&self, name: &WorktreeName) -> Result<WorktreeName, Failure> {
        let names = self.names();
        if names.contains(name) {
            return Ok(name.clone());
        }
        let listed: Vec<&str> = names.iter().map(WorktreeName::as_str).collect();
        Err(Failure::config(
            "unknown_worktree",
            format!(
                "This pool has no worktree {name}; its worktrees are {}.",
                listed.join(", ")
            ),
        ))
    }

    /// The directory of the worktree `name`.
    pub fn path(&self, name: &WorktreeName) -> PathBuf {
        self.settings.path_of(name)
    }

    /// Whether the worktree `name` was prepared: its git directory holds the mark a preparation
    /// or a reset that ended well leaves, naming it as this worktree of this checkout.
    pub fn is_prepared(&self, name: &WorktreeName) -> bool {
        let Some(dirs) = self.own_worktree(name) else {
            return false;
        };
        read_marker(&dirs).is_some_and(|mark| {
            mark.name == *name && same_dir(&mark.checkout, self.checkout.root())
        })
    }

    /// The git directories of the worktree `name`, when it is a linked worktree of the checkout's
    /// repository.
    fn own_worktree(&self, name: &WorktreeName) -> Option<GitDirs> {
        GitDirs::at(&self.path(name))
            .filter(|dirs| dirs.is_linked() && dirs.same_repository(&self.git))
    }

    /// Whether the worktree `name` is a git worktree on disk.
    pub fn exists(&self, name: &WorktreeName) -> bool {
        self.path(name).join(".git").exists()
    }

    /// The git worktrees in the pool's directory that are none of its worktrees — left there when
    /// the pool was made smaller — by directory name, in order.
    pub fn beyond_count(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(&self.settings.root) else {
            return Vec::new();
        };
        let names = self.names();
        let mut beyond: Vec<String> = entries
            .flatten()
            .filter(|entry| entry.path().join(".git").exists())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|directory| !names.iter().any(|name| name.as_str() == directory))
            .collect();
        beyond.sort();
        beyond
    }

    /// What a take by the holder `session`/`agent` at `now` knows of the worktree `name`.
    pub fn facts(
        &self,
        name: &WorktreeName,
        session: SessionId,
        agent: Option<&AgentKey>,
        now: OffsetDateTime,
    ) -> Facts {
        let own = self
            .files
            .hold(name)
            .is_some_and(|record| record.is_of(session, agent));
        let worked_in = !own && self.in_use(name, now);
        let by_taker = worked_in && self.beat_is_of(name, session, agent);
        Facts {
            name: name.clone(),
            prepared: self.is_prepared(name),
            stopped: self.files.stopped_at(name).is_some(),
            broken: self.files.broken(name).is_some(),
            in_use: worked_in && !by_taker,
            worked_in_by_taker: by_taker,
            locked: self.is_locked(name),
        }
    }

    /// Whether the last sign of life in `name` was left by the holder `session` and `agent` name,
    /// or by `session` itself: a session's own work in a tree is no other holder's. A beat that
    /// names nobody is another's.
    fn beat_is_of(
        &self,
        name: &WorktreeName,
        session: SessionId,
        agent: Option<&AgentKey>,
    ) -> bool {
        self.files.beat_by(name).is_some_and(|by| {
            by.session_id == session && by.agent.as_ref().is_none_or(|left| Some(left) == agent)
        })
    }

    /// Whether somebody still works in `name` by this machine's beats: a sign of life newer than
    /// its last release here, younger than an agent's silence.
    pub fn in_use(&self, name: &WorktreeName, now: OffsetDateTime) -> bool {
        self.in_use_until(name, now).is_some()
    }

    /// Until when the last sign of life in `name` keeps it from a take; none when nobody still
    /// works in it by this machine's beats.
    pub fn in_use_until(&self, name: &WorktreeName, now: OffsetDateTime) -> Option<OffsetDateTime> {
        let beat = self.files.beat_at(name)?;
        let after_release = self.files.free_since(name).is_none_or(|free| beat > free);
        let until = beat + Silence::DEFAULT.agent;
        (after_release && now < until).then_some(until)
    }

    /// Marks the worktree `name` prepared, in its own git directory: nothing is written into its
    /// tree. Refused when the directory is no linked worktree of the checkout's repository.
    ///
    /// # Errors
    /// [`NotMarked`] saying why.
    pub fn mark_prepared(&self, name: &WorktreeName) -> Result<(), NotMarked> {
        let dirs = self.own_worktree(name).ok_or_else(|| {
            NotMarked::Refused(format!(
                "{} is no worktree of the repository of {}",
                self.path(name).display(),
                self.checkout.root().display()
            ))
        })?;
        let checkout =
            canonical(self.checkout.root()).unwrap_or_else(|_| plain(self.checkout.root()));
        write_marker(
            &dirs,
            &PoolWorktree {
                checkout,
                name: name.clone(),
            },
        )?;
        Ok(())
    }

    /// The lock of the worktree `name`, taken; `None` when another run still holds it after
    /// `patience`.
    ///
    /// # Errors
    /// The file system's failure.
    pub async fn lock(&self, name: &WorktreeName, patience: Duration) -> io::Result<Option<File>> {
        locks::locked(self.open_lock(name)?, patience).await
    }

    /// The turn of the holder `session`, or `agent` of it, at this pool: one take of a holder at a time asks
    /// for a worktree and makes it ready. `None` when another still has it after `patience`.
    ///
    /// # Errors
    /// The file system's failure.
    pub async fn turn(
        &self,
        session: SessionId,
        agent: Option<&AgentKey>,
        patience: Duration,
    ) -> io::Result<Option<Turn>> {
        let file = self.state.take_lock(&self.id, session, agent)?;
        Turn::wait(file, patience).await
    }

    /// Whether another run holds the lock of the worktree `name` now.
    pub fn is_locked(&self, name: &WorktreeName) -> bool {
        let Ok(lock) = self.open_lock(name) else {
            return false;
        };
        matches!(lock.try_lock(), Err(TryLockError::WouldBlock))
    }

    /// The log the project's commands write for the worktree `name` when no person reads their
    /// output: one per worktree, emptied as each step starts, in a directory of its own.
    pub fn log(&self, name: &WorktreeName) -> PathBuf {
        self.files.dir().join("logs").join(format!("{name}.log"))
    }

    fn open_lock(&self, name: &WorktreeName) -> io::Result<File> {
        locks::open(&self.state.worktree_lock(&self.id, name)?)
    }
}

/// Refuses the pool of `lender` to `here`, a checkout of another project.
fn verify_project(lender: &Checkout, here: &Checkout) -> Result<(), Failure> {
    let (own, asked) = (project_of(lender), project_of(here));
    if own == asked {
        return Ok(());
    }
    Err(Failure::config(
        "project_mismatch",
        format!(
            "The checkout at {} lends its worktrees for the project '{}' on {}, not for '{}' on {}. Run the command in that checkout; a tool server that runs already has to be started again.",
            lender.root().display(),
            own.project,
            own.server,
            asked.project,
            asked.server
        ),
    ))
}

/// The project `checkout` belongs to, on its server.
fn project_of(checkout: &Checkout) -> CredentialKey {
    let named = checkout.config();
    CredentialKey {
        server: named.server.clone(),
        project: named.project.clone(),
    }
}

/// The failure of a command run where the repository declares no pool.
fn no_pool(here: &Checkout) -> Failure {
    let home = GitDirs::around(here.root()).map_or_else(
        || ".git/yw/worktrees.toml".to_owned(),
        |dirs| settings_file(&dirs).display().to_string(),
    );
    let mut text = format!(
        "This checkout lends no worktrees: {home} declares no pool. Write a [worktrees] table with count, prepare and reset there to give it one."
    );
    if let Some(ignored) = here.ignored_tables() {
        text.push(' ');
        text.push_str(&ignored);
    }
    Failure::config("no_worktree_pool", text)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::process::Command;

    use yw_client::checkout::FILE_NAME;
    use yw_client::state::BeatBy;
    use yw_code_graph::worktree_key;
    use yw_domain::ids::ItemId;

    use super::*;
    use crate::commands::kept_code::Place;

    fn git(dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// A repository `widgets` with a committed `.yw.toml`, one commit made, where git starts no
    /// upkeep of its own: behind a commit it clears away the record of a worktree that is still
    /// being added.
    fn repository(dir: &Path) -> PathBuf {
        let main = canonical(dir).unwrap().join("widgets");
        fs::create_dir_all(&main).unwrap();
        git(&main, &["init", "-q", "-b", "main"]);
        git(&main, &["config", "maintenance.auto", "false"]);
        fs::write(
            main.join(FILE_NAME),
            "server = \"https://yw.example.com\"\nproject = \"widgets\"\n",
        )
        .unwrap();
        git(&main, &["add", "-A"]);
        git(
            &main,
            &[
                "-c",
                "user.name=a",
                "-c",
                "user.email=a@example.com",
                "commit",
                "-q",
                "-m",
                "first",
            ],
        );
        main
    }

    const POOL: &str = "[worktrees]\ncount = 2\nprepare = \"true\"\nreset = \"true\"\n";

    #[test]
    fn a_pool_is_not_read_again_from_a_checkout_that_belongs_to_another_project_by_now() {
        let home = tempfile::tempdir().unwrap();
        let main = repository(home.path());
        fs::create_dir_all(main.join(".git/yw")).unwrap();
        fs::write(main.join(".git/yw/worktrees.toml"), POOL).unwrap();
        let here = Checkout::discover(&main).unwrap().unwrap();
        let (pool, _) = Pool::locate(&here, &home.path().join("state")).unwrap();
        assert_eq!(pool.reread().unwrap().names().len(), 2);

        let file = main.join(FILE_NAME);
        let moved = fs::read_to_string(&file).unwrap();
        fs::write(&file, moved.replace("widgets", "gadgets")).unwrap();
        let refused = pool.reread().unwrap_err();
        let why = "lends its worktrees for the project 'gadgets'";
        assert!(refused.message.contains(why), "{}", refused.message);

        fs::write(&file, "<<<<<<< HEAD\n").unwrap();
        assert_eq!(pool.reread().unwrap_err().code, "invalid_checkout");
    }

    /// Makes the directory of what was learned of `tree` under the name `kept`, and gives the one above.
    fn learned(state_base: &Path, tree: &Path, kept: &str) -> PathBuf {
        let above = state_base.join("code").join(worktree_key(tree).unwrap());
        fs::create_dir_all(above.join(kept)).unwrap();
        above
    }

    fn names_in(directory: &Path) -> Vec<String> {
        let entries = fs::read_dir(directory).unwrap();
        entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    fn a_hold() -> WorktreeHoldRecord {
        WorktreeHoldRecord {
            session_id: SessionId(4),
            agent: None,
            purpose: None,
            item: None,
            item_learned: false,
            managed_run: false,
            taken_at: OffsetDateTime::UNIX_EPOCH,
            reset_done: true,
            code_key: None,
        }
    }

    #[test]
    fn what_cannot_be_looked_for_once_a_worktree_is_gone_is_told() {
        let home = tempfile::tempdir().unwrap();
        let main = repository(home.path());
        fs::create_dir_all(main.join(".git/yw")).unwrap();
        fs::write(main.join(".git/yw/worktrees.toml"), POOL).unwrap();
        let here = Checkout::discover(&main).unwrap().unwrap();
        let state_base = home.path().join("state");
        let (pool, _) = Pool::locate(&here, &state_base).unwrap();
        let name = WorktreeName::parse("worktree1").unwrap();
        fs::create_dir_all(state_base.join("code")).unwrap();
        // Nobody held it before, so nothing can have been learned of it.
        let silent = |text: &str| panic!("{text}");
        pool.remember_hold(&name, &a_hold(), &silent).unwrap();

        let told = RefCell::new(Vec::new());
        let tell = |text: &str| told.borrow_mut().push(text.to_owned());
        pool.forget_hold(&name, &tell).unwrap();
        let told = told.into_inner();
        let [sentence] = told.as_slice() else {
            panic!("{told:?}")
        };
        let tree = pool.path(&name).display().to_string();
        assert!(sentence.contains(&tree), "{sentence}");
        assert!(sentence.contains("could not be looked for"), "{sentence}");
    }

    #[test]
    fn a_change_of_a_hold_record_deletes_what_was_learned_under_every_other_hold_of_that_tree() {
        let home = tempfile::tempdir().unwrap();
        let around = canonical(home.path()).unwrap();
        git(&around, &["init", "-q", "-b", "main"]);
        let main = repository(&around);
        fs::create_dir_all(main.join(".git/yw")).unwrap();
        fs::write(main.join(".git/yw/worktrees.toml"), POOL).unwrap();
        let here = Checkout::discover(&main).unwrap().unwrap();
        let state_base = around.join("state");
        let (pool, _) = Pool::locate(&here, &state_base).unwrap();
        let [lent, unmade] = ["worktree1", "worktree2"].map(|n| WorktreeName::parse(n).unwrap());
        let path = pool.path(&lent);
        let path = path.to_str().unwrap();
        git(&main, &["worktree", "add", "-q", "--detach", path]);
        fs::create_dir(pool.path(&unmade)).unwrap();
        let hold = a_hold();
        let standing = Place::kept_for(&hold).directory().unwrap();
        let over = "0".repeat(64);
        let of_lent = learned(&state_base, &pool.path(&lent), &standing);
        learned(&state_base, &pool.path(&lent), &over);
        let of_around = learned(&state_base, &around, "own");
        let tell = |text: &str| panic!("{text}");

        let rewritten = WorktreeHoldRecord {
            item: Some(ItemId(7)),
            item_learned: true,
            ..hold
        };
        pool.remember_hold(&lent, &rewritten, &tell).unwrap();
        assert_eq!(names_in(&of_lent), [standing], "the same hold goes on");
        pool.forget_hold(&lent, &tell).unwrap();
        assert_eq!(names_in(&of_lent), Vec::<String>::new());

        // Git takes a directory that is no worktree yet for a part of the repository around it.
        pool.remember_hold(&unmade, &rewritten, &tell).unwrap();
        assert_eq!(names_in(&of_around), ["own"]);
    }

    #[test]
    fn a_pool_is_declared_only_in_the_git_directory_and_found_from_every_work_tree() {
        let home = tempfile::tempdir().unwrap();
        let main = repository(home.path());
        let state = home.path().join("state");
        let here = Checkout::discover(&main).unwrap().unwrap();
        assert!(Pool::find(&here, &state).unwrap().is_none());
        let refused = Pool::locate(&here, &state).unwrap_err();
        assert_eq!(refused.code, "no_worktree_pool");
        assert!(
            refused.message.contains(
                &plain(&main.join(".git/yw/worktrees.toml"))
                    .display()
                    .to_string()
            ),
            "{}",
            refused.message
        );

        fs::create_dir_all(main.join(".git/yw")).unwrap();
        fs::write(main.join(".git/yw/worktrees.toml"), POOL).unwrap();
        let (pool, inside) = Pool::locate(&here, &state).unwrap();
        assert_eq!(pool.names().len(), 2);
        assert_eq!(inside, None);
        assert_eq!(pool.checkout().root(), main);

        let worktree1 = pool.path(&pool.names()[0]);
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                "--detach",
                &worktree1.to_string_lossy(),
                "HEAD",
            ],
        );
        let in_worktree = Checkout::discover(&worktree1).unwrap().unwrap();
        let (from_inside, inside) = Pool::locate(&in_worktree, &state).unwrap();
        assert_eq!(inside, Some(pool.names()[0].clone()));
        assert_eq!(from_inside.id(), pool.id());
        assert_eq!(
            from_inside.checkout().root(),
            main,
            "never a pool of its own"
        );
        assert!(!pool.is_prepared(&pool.names()[0]));
        pool.mark_prepared(&pool.names()[0]).unwrap();
        assert!(pool.is_prepared(&pool.names()[0]));
        assert!(
            main.join(".git/worktrees/worktree1/yw/pool-worktree.toml")
                .is_file(),
            "the mark lies in the worktree's git directory"
        );
    }

    #[test]
    fn a_sign_of_life_keeps_a_worktree_from_other_sessions_but_not_from_the_one_that_left_it() {
        let home = tempfile::tempdir().unwrap();
        let main = repository(home.path());
        fs::create_dir_all(main.join(".git/yw")).unwrap();
        fs::write(main.join(".git/yw/worktrees.toml"), POOL).unwrap();
        let here = Checkout::discover(&main).unwrap().unwrap();
        let (pool, _) = Pool::locate(&here, &home.path().join("state")).unwrap();
        let name = pool.names()[0].clone();
        let now = OffsetDateTime::now_utc();
        let mine = SessionId(1);
        let theirs = SessionId(2);
        let agent = |key: &str| AgentKey::parse(key).unwrap();
        let (fresh, minted) = (agent("cli-0123456789ab"), agent("a1b2"));
        let facts = |session, taker: &AgentKey| pool.facts(&name, session, Some(taker), now);
        let beat = |by: Option<BeatBy>, ago: i64| {
            pool.files()
                .touch_beat(&name, now - time::Duration::minutes(ago), by.as_ref())
                .unwrap();
        };
        let session_itself = |session_id| BeatBy {
            session_id,
            agent: None,
        };

        pool.files()
            .mark_free(&name, now - time::Duration::hours(1))
            .unwrap();
        beat(Some(session_itself(mine)), 1);
        let own = facts(mine, &fresh);
        assert!(
            !own.in_use && own.worked_in_by_taker,
            "the session that went on working in it after its hold ended takes it back"
        );
        let other = facts(theirs, &fresh);
        assert!(
            other.in_use && !other.worked_in_by_taker,
            "another session is kept from resetting over that work"
        );

        beat(
            Some(BeatBy {
                session_id: mine,
                agent: Some(minted.clone()),
            }),
            1,
        );
        assert!(
            facts(mine, &fresh).in_use,
            "a tree an agent works in is kept from the session's other agents"
        );
        assert!(
            facts(mine, &minted).worked_in_by_taker,
            "but not from that agent"
        );

        beat(None, 1);
        assert!(
            facts(mine, &fresh).in_use,
            "a beat that names nobody counts as another's"
        );

        beat(Some(session_itself(theirs)), 30);
        let silent = facts(mine, &fresh);
        assert!(
            !silent.in_use && !silent.worked_in_by_taker,
            "a silence longer than an agent's ends it"
        );
    }

    #[test]
    fn a_directory_that_is_no_worktree_of_the_repository_is_never_marked() {
        let home = tempfile::tempdir().unwrap();
        let main = repository(home.path());
        fs::create_dir_all(main.join(".git/yw")).unwrap();
        fs::write(main.join(".git/yw/worktrees.toml"), POOL).unwrap();
        let here = Checkout::discover(&main).unwrap().unwrap();
        let (pool, _) = Pool::locate(&here, &home.path().join("state")).unwrap();
        let name = pool.names()[0].clone();
        let elsewhere = pool.path(&name).with_file_name("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        let stranger = repository(&elsewhere);
        fs::rename(&stranger, pool.path(&name)).unwrap();
        let refused = pool.mark_prepared(&name).unwrap_err();
        assert!(
            refused
                .reason()
                .contains("is no worktree of the repository"),
            "{refused}"
        );
        assert!(!pool.is_prepared(&name));
        assert!(!pool.path(&name).join(".git/yw").exists());
    }
}
