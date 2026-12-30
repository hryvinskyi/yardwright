//! This machine's records of who holds the worktrees of one pool, as they change. Every change of a
//! record deletes what was learned of the code of its worktree under the holds before, so a record is
//! written and forgotten here only.

use std::io;
use std::path::{Path, PathBuf};

use yw_client::state::{WorktreeHoldRecord, WorktreeState};
use yw_domain::worktree::WorktreeName;

use crate::commands::kept_code::{self, Changed};

/// The records of one pool.
pub struct Holders<'a> {
    /// What this machine knows of the pool's worktrees.
    pub files: &'a WorktreeState,
    /// The directory the pool's worktrees live in; none when this machine does not know it. What was
    /// learned under an earlier hold is then found by its record alone, or left to the next change.
    pub root: Option<&'a Path>,
    /// The state directory of the client.
    pub state_base: &'a Path,
    /// Who is told what could not be deleted.
    pub tell: &'a dyn Fn(&str),
}

impl Holders<'_> {
    /// Records who holds the worktree `name`, with the key by which what is learned of its code is kept.
    /// While there is no worktree to ask for it, that is the key in the record before.
    ///
    /// # Errors
    /// The file system's failure to write the record.
    pub fn remember(&self, name: &WorktreeName, record: &WorktreeHoldRecord) -> io::Result<()> {
        let before = self.files.hold(name);
        let tree = self.tree(name);
        let key = tree.as_deref().map_or(Ok(None), kept_code::key_of);
        let known = key.as_ref().ok().copied().flatten();
        let record = WorktreeHoldRecord {
            code_key: known.or_else(|| before.as_ref().and_then(|before| before.code_key)),
            ..record.clone()
        };
        self.files.remember_hold(name, &record)?;
        let changed = Changed {
            tree: tree.as_deref(),
            before: before.as_ref(),
            key,
        };
        self.forget_code(name, changed);
        Ok(())
    }

    /// Forgets who held the worktree `name`.
    ///
    /// # Errors
    /// The file system's failure to delete the record.
    pub fn forget(&self, name: &WorktreeName) -> io::Result<()> {
        let before = self.files.hold(name);
        self.files.forget_hold(name)?;
        let tree = self.tree(name);
        let changed = Changed {
            tree: tree.as_deref(),
            before: before.as_ref(),
            key: tree.as_deref().map_or(Ok(None), kept_code::key_of),
        };
        self.forget_code(name, changed);
        Ok(())
    }

    fn tree(&self, name: &WorktreeName) -> Option<PathBuf> {
        self.root.map(|root| root.join(name.as_str()))
    }

    fn forget_code(&self, name: &WorktreeName, changed: Changed<'_>) {
        let record = || self.files.hold(name);
        kept_code::forget_earlier(self.state_base, changed, record, self.tell);
    }
}
