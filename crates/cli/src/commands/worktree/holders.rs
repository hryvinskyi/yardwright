//! This machine's records of who holds the worktrees of one pool, as they change. Every change of a
//! record deletes what was learned of the code of its worktree under the holds before, so a record is
//! written and forgotten here only.

use std::io;
use std::path::Path;

use yw_client::state::{WorktreeHoldRecord, WorktreeState};
use yw_domain::worktree::WorktreeName;

use crate::commands::kept_code;

/// The records of one pool.
pub struct Holders<'a> {
    /// What this machine knows of the pool's worktrees.
    pub files: &'a WorktreeState,
    /// The directory the pool's worktrees live in; none when this machine does not know it. What was
    /// learned under an earlier hold is then left to the next change.
    pub root: Option<&'a Path>,
    /// The state directory of the client.
    pub state_base: &'a Path,
    /// Who is told what could not be deleted.
    pub tell: &'a dyn Fn(&str),
}

impl Holders<'_> {
    /// Records who holds the worktree `name`.
    ///
    /// # Errors
    /// The file system's failure to write the record.
    pub fn remember(&self, name: &WorktreeName, record: &WorktreeHoldRecord) -> io::Result<()> {
        self.files.remember_hold(name, record)?;
        self.forget_code(name);
        Ok(())
    }

    /// Forgets who held the worktree `name`.
    ///
    /// # Errors
    /// The file system's failure to delete the record.
    pub fn forget(&self, name: &WorktreeName) -> io::Result<()> {
        self.files.forget_hold(name)?;
        self.forget_code(name);
        Ok(())
    }

    fn forget_code(&self, name: &WorktreeName) {
        if let Some(root) = self.root {
            let tree = root.join(name.as_str());
            let record = || self.files.hold(name);
            kept_code::forget_earlier(self.state_base, &tree, record, self.tell);
        }
    }
}
