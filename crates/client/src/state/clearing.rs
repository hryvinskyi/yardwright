//! Clearing away what a project's state holds: what only spares questions to the server, or all of it.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use time::OffsetDateTime;

use super::{CachedInbox, SessionFile, StateDir, read_json, write_json};
use crate::api::Inbox;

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
    /// registered. These stay:
    ///
    /// - the files callers keep under a name of `untold`, which hold what the server was not told yet;
    /// - the deliveries this machine claimed, because the server gives each out once;
    /// - what runs and pools of worktrees keep, which leads to files of the person's work;
    /// - the session of a run, by which its hold on a worktree is known;
    /// - the lock files: one that were deleted while a process has it would let another process take the
    ///   same lock.
    ///
    /// # Errors
    /// The file system's failure.
    pub fn forget(&self, untold: &[&str]) -> io::Result<()> {
        let keeps_claims = self.forget_all_but_claims()?;
        for path in paths_in(&self.cache)? {
            let stays = is_lock(&path)
                || is_of_a_caller(&path, untold)
                || (keeps_claims && path == self.inbox_file());
            if !stays {
                remove(&path)?;
            }
        }
        for path in paths_in(&self.sessions)? {
            if !is_lock(&path) && !self.is_of_a_run(&path) {
                remove(&path)?;
            }
        }
        Ok(())
    }

    /// Deletes everything that is kept for the project, for a server that is no longer there.
    ///
    /// # Errors
    /// The file system's failure.
    pub fn erase(&self) -> io::Result<()> {
        let Self {
            sessions,
            cache,
            runs,
            run_orders,
            worktrees,
        } = self;
        [sessions, cache, runs, run_orders, worktrees]
            .into_iter()
            .try_for_each(|dir| remove(dir))
    }

    /// Has the inbox be asked for again while the deliveries claimed beside it stay; whether there are any.
    fn forget_all_but_claims(&self) -> io::Result<bool> {
        let claims = self.inbox().map(|cached| cached.claims).unwrap_or_default();
        if claims.is_empty() {
            return Ok(false);
        }
        let unread = CachedInbox {
            fetched_at: OffsetDateTime::UNIX_EPOCH,
            inbox: Inbox::default(),
            claims,
        };
        write_json(&self.inbox_file(), &unread)?;
        Ok(true)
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

/// Whether what lies at `path` of the cache is kept by a caller under one of `names`, such as
/// `report.json` and `report.spool` under `report`.
fn is_of_a_caller(path: &Path, names: &[&str]) -> bool {
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    file.split_once('.')
        .is_some_and(|(name, _)| names.contains(&name))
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
    use yw_domain::settings::SettingsDocument;

    use crate::api::UnreadConversations;

    use super::super::ClaimedDelivery;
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
        let lock = state.lock_file("sync").unwrap();
        fs::write(&lock, "").unwrap();
        let run = state.runs().join("r-0123456789ab");
        fs::create_dir_all(&run).unwrap();
        let of_the_run = session("laptop/r-0123456789ab", 7);
        let of_an_agent = session("laptop/cli", 8);
        for session in [&of_the_run, &of_an_agent] {
            state.remember_session(session).unwrap();
        }

        state.forget(&[]).unwrap();
        assert!(state.settings().is_none());
        assert!(lock.is_file());
        assert!(run.is_dir());
        assert_eq!(
            state.session(&of_the_run.label),
            Some(of_the_run.session_id)
        );
        assert_eq!(state.session(&of_an_agent.label), None);
        state.forget(&[]).unwrap();

        state.erase().unwrap();
        assert!(!run.exists());
        assert!(!lock.exists());
        assert_eq!(state.session(&of_the_run.label), None);
        state.erase().unwrap();
    }

    #[test]
    fn what_the_server_was_not_told_or_gives_out_once_outlives_what_is_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let state = StateDir::new(dir.path(), &key("acme"));
        let spool = state.spool_dir("counts");
        fs::create_dir_all(&spool).unwrap();
        fs::write(spool.join("one.json"), "{}").unwrap();
        for name in ["counts", "countless"] {
            fs::write(state.json_file(name), "{}").unwrap();
        }
        let now = OffsetDateTime::UNIX_EPOCH + Duration::from_secs(60);
        let seen = Inbox {
            unread_conversations: Some(UnreadConversations {
                from_people: 1,
                from_dibs: 0,
            }),
            ..Inbox::default()
        };
        state.remember_inbox(&seen, now).unwrap();
        let won = ClaimedDelivery {
            subject: "7".to_owned(),
            host: "some-agent".to_owned(),
            session: "sess-1".to_owned(),
            won: true,
            at: now,
            message: None,
            offer: None,
        };
        state.remember_claims(std::slice::from_ref(&won)).unwrap();

        state.forget(&["counts"]).unwrap();
        assert!(spool.join("one.json").is_file());
        assert!(state.json_file("counts").is_file());
        assert!(!state.json_file("countless").exists());
        let inbox = state.inbox().unwrap();
        assert_eq!(inbox.claims, [won]);
        assert_eq!(inbox.inbox, Inbox::default());
        assert!(inbox.fetched_at < now, "it is asked for again");
    }
}
