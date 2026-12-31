//! What this machine remembers of the worktrees of a pool: whom it took each for, when somebody was last
//! seen in it, and why one is set aside. The files are named in the documentation of [`super`].

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_code_model::digest::Digest;
use yw_domain::ids::{ItemId, SessionId};
use yw_domain::repo::RepoId;
use yw_domain::slot::Purpose;
use yw_domain::worktree::{AgentKey, WorktreeName};

use super::{Moment, read_json, remove, write_json};

/// The file of a pool's [`PoolRecord`] in the pool's directory. No worktree's file is named so:
/// each of theirs is `<name>.<what>`, and no `<what>` is `json` alone.
const POOL_FILE: &str = "pool.json";

// What the files of one worktree are named by, after its name.

/// The holder of a worktree, as a take recorded it.
const HOLD: &str = "hold.json";
/// The holder's last sign of life.
const BEAT: &str = "beat";
/// When a worktree was last seen free.
const FREE_SINCE: &str = "free-since";
/// The session whose agent ended in a worktree and left it in use.
const LEFT: &str = "left";
/// When a worktree's environment was stopped for being left idle.
const STOPPED: &str = "stopped";
/// Why a worktree is set aside.
const BROKEN: &str = "broken";

/// What this machine knows of the worktrees of one pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeState {
    dir: PathBuf,
}

/// Where a pool's worktrees live and which repository they are of, as the checkout that lends the
/// pool names them: what a sending of the signs of life needs to read the branch each worktree is
/// on, as the pool itself is known here only by its id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolRecord {
    /// The directory the worktrees live in, each in `<root>/<name>`.
    pub root: PathBuf,
    /// The repository the worktrees are of.
    pub repo: RepoId,
}

/// The holder this machine took a worktree for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeHoldRecord {
    /// The holder's session.
    pub session_id: SessionId,
    /// The holder's agent; `None` for the session itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentKey>,
    /// Why it was taken, so that a hold the server let go of is taken again for the same reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<Purpose>,
    /// The work item the hold is for, by local id: the one the take named, or the one a beat's
    /// answer last said the server's hold had learned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<ItemId>,
    /// Whether the hold learned `item` from an edit rather than from the take, so that a hold the
    /// server let go of is taken again with an item a later edit may still replace.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub item_learned: bool,
    /// A run verifies and keeps this lease with its own heartbeat.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub managed_run: bool,
    /// When it was taken.
    #[serde(with = "time::serde::rfc3339")]
    pub taken_at: OffsetDateTime,
    /// Whether the worktree was rescued and reset (or prepared) for this holder to the end; a take
    /// answered again resumes one that did not finish.
    pub reset_done: bool,
    /// By which key this machine keeps what it learns of the worktree's code, so that it is found also
    /// once the worktree is gone. `None` when there was no worktree yet to ask for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_key: Option<Digest>,
}

/// Who left the last sign of life in a worktree: a session, and its agent when an agent did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BeatBy {
    /// The session.
    pub session_id: SessionId,
    /// The agent of the session; `None` for the session itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentKey>,
}

impl WorktreeHoldRecord {
    /// Whether it records this holder: the session and, for an agent, its key.
    pub fn is_of(&self, session: SessionId, agent: Option<&AgentKey>) -> bool {
        self.session_id == session && self.agent.as_ref() == agent
    }

    /// The record once a beat's answer said its hold is for `item`, when that changes it. An item
    /// other than the recorded one was learned from an edit, as the item a take names stays the
    /// hold's while it lasts. An answer that names no item changes nothing: a live hold never
    /// loses its item, and a server that does not answer it names none.
    pub fn answered(&self, item: Option<ItemId>) -> Option<Self> {
        let item = item.filter(|item| self.item != Some(*item))?;
        Some(Self {
            item: Some(item),
            item_learned: true,
            ..self.clone()
        })
    }

    /// What a take of the hold again names: the item, and the item learned, of which one at most.
    pub const fn retaken_item(&self) -> (Option<ItemId>, Option<ItemId>) {
        if self.item_learned {
            (None, self.item)
        } else {
            (self.item, None)
        }
    }
}

/// Why a worktree is set aside until it is prepared again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrokenWorktree {
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// What failed, as a sentence.
    pub reason: String,
}

#[derive(Serialize, Deserialize)]
struct LeftBy {
    session_id: SessionId,
}

impl WorktreeState {
    /// The state kept in `dir`.
    pub(super) const fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The directory of the pool's files.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Where the pool's worktrees live and which repository they are of, when a take recorded it.
    pub fn pool(&self) -> Option<PoolRecord> {
        read_json(&self.dir.join(POOL_FILE))
    }

    /// Remembers where the pool's worktrees live and which repository they are of.
    ///
    /// # Errors
    /// The file system's failure.
    pub fn remember_pool(&self, record: &PoolRecord) -> io::Result<()> {
        write_json(&self.dir.join(POOL_FILE), record)
    }

    /// The holder this machine took `name` for, when it holds a record of one.
    pub fn hold(&self, name: &WorktreeName) -> Option<WorktreeHoldRecord> {
        read_json(&self.path(name, HOLD))
    }

    /// Remembers the holder `name` was taken for.
    ///
    /// # Errors
    /// The file system's failure.
    pub fn remember_hold(
        &self,
        name: &WorktreeName,
        record: &WorktreeHoldRecord,
    ) -> io::Result<()> {
        write_json(&self.path(name, HOLD), record)
    }

    /// Forgets the holder of `name`.
    ///
    /// # Errors
    /// The file system's failure other than the record being absent.
    pub fn forget_hold(&self, name: &WorktreeName) -> io::Result<()> {
        remove(&self.path(name, HOLD))
    }

    /// Every holder this machine holds a record of, with the worktree, in the order of the names.
    pub fn holds(&self) -> Vec<(WorktreeName, WorktreeHoldRecord)> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut holds: Vec<(WorktreeName, WorktreeHoldRecord)> = entries
            .flatten()
            .filter_map(|entry| {
                let name = worktree_of(&entry.file_name(), HOLD)?;
                let record = self.hold(&name)?;
                Some((name, record))
            })
            .collect();
        holds.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
        holds
    }

    /// The file whose time of last change is the holder's last sign of life in `name`.
    pub fn beat_file(&self, name: &WorktreeName) -> PathBuf {
        self.path(name, BEAT)
    }

    /// When the holder of `name` was last seen in it, by the beat file's time of last change.
    pub fn beat_at(&self, name: &WorktreeName) -> Option<OffsetDateTime> {
        let modified = fs::metadata(self.beat_file(name)).ok()?.modified().ok()?;
        Some(OffsetDateTime::from(modified))
    }

    /// Leaves a sign of life in `name` at `at`, left by the holder `by` when it is known: its beat
    /// file, made when missing, naming that holder and last changed then.
    ///
    /// # Errors
    /// The file system's failure.
    pub fn touch_beat(
        &self,
        name: &WorktreeName,
        at: OffsetDateTime,
        by: Option<&BeatBy>,
    ) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let text = match by {
            Some(by) => serde_json::to_vec(by).map_err(io::Error::other)?,
            None => Vec::new(),
        };
        let mut file = fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(self.beat_file(name))?;
        file.write_all(&text)?;
        file.set_modified(at.into())
    }

    /// The holder that left the last sign of life in `name`, when the beat file names one.
    pub fn beat_by(&self, name: &WorktreeName) -> Option<BeatBy> {
        read_json(&self.beat_file(name))
    }

    /// The newest sign of life left in any worktree of the pool.
    pub fn newest_beat(&self) -> Option<OffsetDateTime> {
        let entries = fs::read_dir(&self.dir).ok()?;
        entries
            .flatten()
            .filter(|entry| worktree_of(&entry.file_name(), BEAT).is_some())
            .filter_map(|entry| entry.metadata().ok()?.modified().ok())
            .map(OffsetDateTime::from)
            .max()
    }

    /// When `name` was last seen free: released here, or found free by the server.
    pub fn free_since(&self, name: &WorktreeName) -> Option<OffsetDateTime> {
        read_json::<Moment>(&self.path(name, FREE_SINCE)).map(|moment| moment.at)
    }

    /// Remembers that `name` is free since `at`, and forgets which session left it.
    ///
    /// # Errors
    /// The file system's failure.
    pub fn mark_free(&self, name: &WorktreeName, at: OffsetDateTime) -> io::Result<()> {
        write_json(&self.path(name, FREE_SINCE), &Moment { at })?;
        remove(&self.path(name, LEFT))
    }

    /// Remembers that an agent of `session` ended in `name` and left it in use for a while.
    ///
    /// # Errors
    /// The file system's failure.
    pub fn mark_left(&self, name: &WorktreeName, session: SessionId) -> io::Result<()> {
        write_json(
            &self.path(name, LEFT),
            &LeftBy {
                session_id: session,
            },
        )
    }

    /// The worktrees an agent of `session` ended in and left in use, in the order of the names.
    pub fn left_by(&self, session: SessionId) -> Vec<WorktreeName> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut left: Vec<WorktreeName> = entries
            .flatten()
            .filter_map(|entry| {
                let name = worktree_of(&entry.file_name(), LEFT)?;
                let by: LeftBy = read_json(&entry.path())?;
                (by.session_id == session).then_some(name)
            })
            .collect();
        left.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        left
    }

    /// When the environment of `name` was stopped for being left idle.
    pub fn stopped_at(&self, name: &WorktreeName) -> Option<OffsetDateTime> {
        read_json::<Moment>(&self.path(name, STOPPED)).map(|moment| moment.at)
    }

    /// Remembers that the environment of `name` was stopped at `at`.
    ///
    /// # Errors
    /// The file system's failure.
    pub fn mark_stopped(&self, name: &WorktreeName, at: OffsetDateTime) -> io::Result<()> {
        write_json(&self.path(name, STOPPED), &Moment { at })
    }

    /// Forgets that `name` was free, which session left it, and that its environment was stopped:
    /// it was just taken.
    ///
    /// # Errors
    /// The file system's failure other than the marks being absent.
    pub fn mark_taken(&self, name: &WorktreeName) -> io::Result<()> {
        remove(&self.path(name, FREE_SINCE))?;
        remove(&self.path(name, LEFT))?;
        remove(&self.path(name, STOPPED))
    }

    /// Why `name` is set aside, when it is.
    pub fn broken(&self, name: &WorktreeName) -> Option<BrokenWorktree> {
        let path = self.path(name, BROKEN);
        read_json(&path).or_else(|| {
            path.exists().then(|| BrokenWorktree {
                at: OffsetDateTime::UNIX_EPOCH,
                reason: "it was set aside".to_owned(),
            })
        })
    }

    /// Sets `name` aside until it is prepared again.
    ///
    /// # Errors
    /// The file system's failure.
    pub fn mark_broken(&self, name: &WorktreeName, broken: &BrokenWorktree) -> io::Result<()> {
        write_json(&self.path(name, BROKEN), broken)
    }

    /// Takes `name` back into the pool.
    ///
    /// # Errors
    /// The file system's failure other than the mark being absent.
    pub fn clear_broken(&self, name: &WorktreeName) -> io::Result<()> {
        remove(&self.path(name, BROKEN))
    }

    fn path(&self, name: &WorktreeName, what: &str) -> PathBuf {
        self.dir.join(format!("{name}.{what}"))
    }
}

/// The worktree whose file of the kind `what` is named `file`.
fn worktree_of(file: &OsStr, what: &str) -> Option<WorktreeName> {
    let name = file.to_str()?.strip_suffix(what)?.strip_suffix('.')?;
    WorktreeName::parse(name).ok()
}

#[cfg(test)]
mod tests {
    use time::Duration;
    use yw_domain::worktree::PoolId;

    use super::super::StateDir;
    use super::super::tests::key;
    use super::*;

    #[test]
    fn a_pool_keeps_where_its_worktrees_live_and_their_repository_beside_their_holds() {
        let dir = tempfile::tempdir().unwrap();
        let state = StateDir::new(dir.path(), &key("acme"));
        let worktrees = state.worktrees(&PoolId::parse("c0ffee").unwrap());
        let other = state.worktrees(&PoolId::parse("beef").unwrap());
        assert_eq!(
            worktrees.pool(),
            None,
            "a pool taken before it was recorded"
        );
        let record = PoolRecord {
            root: dir.path().join("widgets-worktrees"),
            repo: RepoId::parse("api").unwrap(),
        };
        worktrees.remember_pool(&record).unwrap();
        assert_eq!(worktrees.pool(), Some(record.clone()));
        assert_eq!(other.pool(), None, "another pool's record is its own");
        let moved = PoolRecord {
            repo: RepoId::parse("web").unwrap(),
            ..record
        };
        worktrees.remember_pool(&moved).unwrap();
        assert_eq!(worktrees.pool(), Some(moved));

        let name = WorktreeName::parse("pool").unwrap();
        let hold = WorktreeHoldRecord {
            session_id: SessionId(4),
            agent: None,
            purpose: None,
            item: None,
            item_learned: false,
            managed_run: false,
            taken_at: OffsetDateTime::UNIX_EPOCH,
            reset_done: true,
            code_key: None,
        };
        worktrees.remember_hold(&name, &hold).unwrap();
        assert_eq!(
            worktrees.holds(),
            vec![(name, hold)],
            "the pool's record is no worktree's, even one named pool"
        );
        assert!(worktrees.pool().is_some());
    }

    #[test]
    fn a_hold_record_follows_the_item_a_beats_answer_names_as_learned() {
        let record = |item: Option<u64>, item_learned| WorktreeHoldRecord {
            session_id: SessionId(4),
            agent: None,
            purpose: None,
            item: item.map(ItemId),
            item_learned,
            managed_run: false,
            taken_at: OffsetDateTime::UNIX_EPOCH,
            reset_done: true,
            code_key: None,
        };
        let none = record(None, false);
        assert_eq!(none.retaken_item(), (None, None));
        assert_eq!(none.answered(None), None, "nothing said, nothing learned");
        let learned = none.answered(Some(ItemId(3)));
        assert_eq!(learned, Some(record(Some(3), true)));
        assert_eq!(
            learned.as_ref().map(WorktreeHoldRecord::retaken_item),
            Some((None, Some(ItemId(3)))),
            "taken again with the item it learned"
        );
        let learned = record(Some(3), true);
        assert_eq!(learned.answered(Some(ItemId(3))), None);
        assert_eq!(learned.answered(None), None, "a hold keeps its item");
        assert_eq!(
            learned.answered(Some(ItemId(4))),
            Some(record(Some(4), true)),
            "an edit taught it another"
        );
        let named = record(Some(7), false);
        assert_eq!(named.answered(Some(ItemId(7))), None);
        assert_eq!(named.retaken_item(), (Some(ItemId(7)), None));
        let read: WorktreeHoldRecord = serde_json::from_str(
            r#"{"session_id":4,"item":7,"taken_at":"1970-01-01T00:00:00Z","reset_done":true}"#,
        )
        .unwrap();
        assert_eq!(
            read, named,
            "a record written before it said how reads as named"
        );
        let written = serde_json::to_value(&named).unwrap();
        assert!(written.get("item_learned").is_none());
    }

    #[test]
    fn a_pools_worktrees_keep_their_holder_marks_and_lock_apart_from_other_pools() {
        let dir = tempfile::tempdir().unwrap();
        let state = StateDir::new(dir.path(), &key("acme"));
        let pool = PoolId::parse("c0ffee").unwrap();
        let other = state.worktrees(&PoolId::parse("beef").unwrap());
        let worktrees = state.worktrees(&pool);
        let name = WorktreeName::parse("worktree2").unwrap();
        let at = OffsetDateTime::UNIX_EPOCH + Duration::hours(5);
        assert_eq!(worktrees.hold(&name), None);
        let record = WorktreeHoldRecord {
            session_id: SessionId(4),
            agent: Some(AgentKey::parse("a1b2").unwrap()),
            purpose: Some(Purpose::parse("fix the totals").unwrap()),
            item: Some(ItemId(7)),
            item_learned: false,
            managed_run: false,
            taken_at: at,
            reset_done: false,
            code_key: Some(Digest::of(b"worktree2")),
        };
        worktrees.remember_hold(&name, &record).unwrap();
        assert_eq!(worktrees.hold(&name), Some(record.clone()));
        assert_eq!(worktrees.holds(), vec![(name.clone(), record.clone())]);
        assert!(record.is_of(SessionId(4), Some(&AgentKey::parse("a1b2").unwrap())));
        assert!(!record.is_of(SessionId(4), None));
        assert_eq!(
            other.hold(&name),
            None,
            "another pool's records are its own"
        );
        worktrees.forget_hold(&name).unwrap();
        worktrees.forget_hold(&name).unwrap();
        assert_eq!(worktrees.hold(&name), None);

        worktrees.mark_left(&name, SessionId(4)).unwrap();
        assert_eq!(worktrees.left_by(SessionId(4)), vec![name.clone()]);
        assert!(worktrees.left_by(SessionId(5)).is_empty());
        assert!(other.left_by(SessionId(4)).is_empty());
        worktrees.mark_taken(&name).unwrap();
        assert!(worktrees.left_by(SessionId(4)).is_empty(), "taken again");
        worktrees.mark_left(&name, SessionId(4)).unwrap();
        worktrees.mark_free(&name, at).unwrap();
        assert!(worktrees.left_by(SessionId(4)).is_empty(), "free now");
        worktrees
            .mark_stopped(&name, at + Duration::minutes(30))
            .unwrap();
        assert_eq!(worktrees.free_since(&name), Some(at));
        assert_eq!(
            worktrees.stopped_at(&name),
            Some(at + Duration::minutes(30))
        );
        worktrees.mark_taken(&name).unwrap();
        assert_eq!(
            (worktrees.free_since(&name), worktrees.stopped_at(&name)),
            (None, None)
        );

        let broken = BrokenWorktree {
            at,
            reason: "Its reset failed.".to_owned(),
        };
        worktrees.mark_broken(&name, &broken).unwrap();
        assert_eq!(worktrees.broken(&name), Some(broken));
        worktrees.clear_broken(&name).unwrap();
        assert_eq!(worktrees.broken(&name), None);

        assert_eq!(worktrees.beat_at(&name), None);
        assert_eq!(worktrees.newest_beat(), None);
        assert_eq!(state.newest_worktree_beat(), None);
        fs::write(worktrees.beat_file(&name), b"").unwrap();
        assert!(worktrees.beat_at(&name).is_some());
        let beat = OffsetDateTime::UNIX_EPOCH + Duration::days(20_000);
        assert_eq!(worktrees.beat_by(&name), None, "an empty beat names nobody");
        let by = BeatBy {
            session_id: SessionId(7),
            agent: Some(AgentKey::parse("a1b2").unwrap()),
        };
        worktrees.touch_beat(&name, beat, Some(&by)).unwrap();
        let earlier = WorktreeName::parse("worktree1").unwrap();
        other
            .touch_beat(&earlier, beat - Duration::hours(1), None)
            .unwrap();
        assert_eq!(worktrees.beat_at(&name), Some(beat));
        assert_eq!(worktrees.beat_by(&name), Some(by));
        assert_eq!(other.beat_by(&earlier), None);
        worktrees.touch_beat(&name, beat, None).unwrap();
        assert_eq!(
            worktrees.beat_by(&name),
            None,
            "a sign of life of nobody known forgets the session of the one before"
        );
        assert_eq!(worktrees.newest_beat(), Some(beat));
        assert_eq!(
            state.newest_worktree_beat(),
            Some(beat),
            "the newest of every pool"
        );
        let pools: Vec<String> = state
            .worktree_pools()
            .iter()
            .map(|(pool, _)| pool.to_string())
            .collect();
        assert_eq!(pools, ["beef", "c0ffee"]);
        assert!(
            worktrees
                .beat_file(&name)
                .starts_with(dir.path().join("worktrees"))
        );

        let lock = state.worktree_lock(&pool, &name).unwrap();
        assert_eq!(lock.file_name().unwrap(), "worktree-c0ffee-worktree2.lock");
        assert!(lock.parent().unwrap().is_dir());
    }
}
