//! Clearing away what a project's state holds only to spare questions to the server.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use super::{SessionFile, StateDir, read_json};

/// What the names of lock files end with.
const LOCK: &str = "lock";

/// How long after a look at whether a lock is free the next one is.
const AGAIN: Duration = Duration::from_millis(20);

/// Every lock of a project's cache and sessions, held for as long as this lives: nobody is at work with
/// what they guard.
#[derive(Debug)]
pub struct AllLocks(Vec<File>);

impl Drop for AllLocks {
    /// Closing the files is not enough: a program that is being started has them open until it begins.
    fn drop(&mut self) {
        for file in &self.0 {
            if let Err(error) = file.unlock() {
                tracing::debug!(%error, "a lock could not be let go");
            }
        }
    }
}

/// Why the locks of a project are not all held.
#[derive(Debug, thiserror::Error)]
pub enum NotHeld {
    /// Another process has the lock at this path.
    #[error("another process holds {}", .0.display())]
    ByAnother(PathBuf),
    /// The file system's failure.
    #[error(transparent)]
    Unusable(#[from] io::Error),
}

impl StateDir {
    /// Takes every lock of the project's cache and sessions. One that another process has is waited for
    /// while `patience` lasts, for all of them together.
    ///
    /// # Errors
    /// [`NotHeld`].
    pub fn hold_all_locks(&self, patience: Duration) -> Result<AllLocks, NotHeld> {
        let mut waited = Duration::ZERO;
        let mut held = AllLocks(Vec::new());
        for dir in [&self.cache, &self.sessions] {
            for path in paths_in(dir)?.into_iter().filter(|path| is_lock(path)) {
                let file = OpenOptions::new().write(true).open(&path)?;
                loop {
                    match file.try_lock() {
                        Ok(()) => break,
                        Err(TryLockError::WouldBlock) if waited < patience => {
                            thread::sleep(AGAIN);
                            waited += AGAIN;
                        }
                        Err(TryLockError::WouldBlock) => return Err(NotHeld::ByAnother(path)),
                        Err(TryLockError::Error(error)) => return Err(error.into()),
                    }
                }
                held.0.push(file);
            }
        }
        Ok(held)
    }

    /// Deletes what the server can be asked for again: the cached answers and the sessions this machine
    /// registered. Three things stay. What runs and pools of worktrees keep leads to files of the
    /// person's work. The session of a run is how its hold on a worktree is known. A lock file that were
    /// deleted while a process has it would let another process take the same lock.
    ///
    /// # Errors
    /// The file system's failure.
    pub fn forget(&self) -> io::Result<()> {
        for path in paths_in(&self.cache)?.iter().filter(|path| !is_lock(path)) {
            remove(path)?;
        }
        for path in paths_in(&self.sessions)? {
            if !is_lock(&path) && !self.is_of_a_run(&path) {
                remove(&path)?;
            }
        }
        Ok(())
    }

    /// Whether the file at `path` remembers the session of a run that is recorded here. Such a session is
    /// labelled `<machine>/<run>`.
    fn is_of_a_run(&self, path: &Path) -> bool {
        read_json::<SessionFile>(path).is_some_and(|session| {
            let run = session.label.as_str().rsplit_once('/');
            run.is_some_and(|(_, run)| self.runs.join(run).is_dir())
        })
    }
}

fn is_lock(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == LOCK)
}

/// What lies in `dir`; nothing where there is no such directory.
fn paths_in(dir: &Path) -> io::Result<Vec<PathBuf>> {
    match fs::read_dir(dir) {
        Ok(entries) => entries.map(|entry| Ok(entry?.path())).collect(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

/// Deletes the file or the directory at `path`, which may be gone already.
fn remove(path: &Path) -> io::Result<()> {
    let removed = if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    match removed {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        Ok(()) | Err(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use time::OffsetDateTime;

    use yw_domain::settings::SettingsDocument;

    use super::super::tests::{key, session};
    use super::*;

    #[test]
    fn a_lock_that_another_process_has_is_waited_for_and_then_named() {
        let dir = tempfile::tempdir().unwrap();
        let state = StateDir::new(dir.path(), &key("acme"));
        assert!(state.hold_all_locks(Duration::ZERO).is_ok(), "none is made");
        for name in ["report", "sync"] {
            fs::create_dir_all(&state.cache).unwrap();
            File::create(state.lock_file(name).unwrap()).unwrap();
        }
        let path = state.lock_file("sync").unwrap();
        let others = File::open(&path).unwrap();
        others.lock().unwrap();
        let refused = state.hold_all_locks(Duration::ZERO).unwrap_err();
        assert!(matches!(refused, NotHeld::ByAnother(named) if named == path));

        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(AGAIN * 2);
                others.unlock().unwrap();
            });
            assert!(state.hold_all_locks(Duration::from_secs(10)).is_ok());
        });
    }

    #[test]
    fn the_locks_the_runs_and_their_sessions_outlive_what_is_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let state = StateDir::new(dir.path(), &key("acme"));
        state
            .remember_settings(&SettingsDocument::default(), OffsetDateTime::UNIX_EPOCH)
            .unwrap();
        let spool = state.spool_dir("report");
        fs::create_dir_all(&spool).unwrap();
        fs::write(spool.join("one.json"), "{}").unwrap();
        let lock = state.lock_file("sync").unwrap();
        fs::write(&lock, "").unwrap();
        let run = state.runs().join("r-0123456789ab");
        fs::create_dir_all(&run).unwrap();
        let of_the_run = session("laptop/r-0123456789ab", 7);
        let of_an_agent = session("laptop/cli", 8);
        for session in [&of_the_run, &of_an_agent] {
            state.remember_session(session).unwrap();
        }

        state.forget().unwrap();
        assert!(state.settings().is_none());
        assert!(!spool.exists());
        assert!(lock.is_file());
        assert!(run.is_dir());
        assert_eq!(
            state.session(&of_the_run.label),
            Some(of_the_run.session_id)
        );
        assert_eq!(state.session(&of_an_agent.label), None);
        state.forget().unwrap();
    }
}
