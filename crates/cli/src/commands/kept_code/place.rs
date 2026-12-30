//! The rule where what a command learns of the code of a working tree is kept.

use yw_client::state::WorktreeHoldRecord;
use yw_code_model::digest::Digest;
use yw_domain::ids::SessionId;
use yw_domain::worktree::AgentKey;

/// Whose a working tree is.
#[derive(Debug, Clone, Copy)]
pub enum Tree<'a> {
    /// No pool lends it.
    Own,
    /// A pool lends it, to the holder whom this machine has a record of.
    Pooled(Option<&'a WorktreeHoldRecord>),
}

/// Where what is learned is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// In the directory of a tree that belongs to no pool.
    Own,
    /// In the directory of the hold that has this name.
    Hold(Digest),
    /// In memory, until the process ends.
    Memory,
    /// Nowhere: nobody but this holder is told of the code.
    Refused(WorktreeHoldRecord),
}

impl Place {
    /// The name of the directory of a tree that belongs to no pool.
    pub const OWN: &str = "own";

    /// The place for a command of the session `caller` in a tree.
    pub fn of(tree: Tree<'_>, caller: Option<SessionId>) -> Self {
        match tree {
            Tree::Own => Self::Own,
            Tree::Pooled(None) => Self::Memory,
            Tree::Pooled(Some(record)) if Some(record.session_id) != caller => {
                Self::Refused(record.clone())
            }
            // Until the tree is reset, what the holder before left still lies in it.
            Tree::Pooled(Some(record)) if !record.reset_done => Self::Memory,
            Tree::Pooled(Some(record)) => Self::kept_for(record),
        }
    }

    /// The place of a hold. Its name does not change while the hold lasts, whatever is learned of it.
    pub fn kept_for(record: &WorktreeHoldRecord) -> Self {
        let agent = record.agent.as_ref().map_or("", AgentKey::as_str);
        let taken_at = record.taken_at.unix_timestamp_nanos();
        let hold = format!("{}\0{agent}\0{taken_at}", record.session_id.0);
        Self::Hold(Digest::of(hold.as_bytes()))
    }

    /// The name of the directory; none when nothing is written.
    pub fn directory(&self) -> Option<String> {
        match self {
            Self::Own => Some(Self::OWN.to_owned()),
            Self::Hold(name) => Some(name.to_string()),
            Self::Memory | Self::Refused(_) => None,
        }
    }
}

#[cfg(test)]
mod tests;
