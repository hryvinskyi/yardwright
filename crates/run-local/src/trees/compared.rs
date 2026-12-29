//! Two states of a tree compared by git, path by path.

use std::path::Path;

use super::TreeError;
use super::kept_out::listed;

/// What one state has at a path: a mode and an id, both zeros where it has nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Held {
    mode: Vec<u8>,
    id: Vec<u8>,
}

impl Held {
    pub(super) fn is_nothing(&self) -> bool {
        self.mode == b"000000"
    }

    pub(super) fn is_submodule(&self) -> bool {
        self.mode == b"160000"
    }

    /// The mode and the id as git writes them in front of a path of its index.
    pub(super) fn in_an_index(&self) -> Vec<u8> {
        [self.mode.as_slice(), &self.id].join(&b' ')
    }
}

/// A path at which the two states differ.
#[derive(Debug)]
pub(super) struct Change {
    pub(super) path: Vec<u8>,
    pub(super) before: Held,
    pub(super) after: Held,
}

/// What differs, as `command` of git answers with these `options`.
pub(super) fn changes(
    tree: &Path,
    command: &str,
    options: &[&str],
) -> Result<Vec<Change>, TreeError> {
    let raw = [command, "--raw", "-z", "--no-abbrev", "--no-renames"];
    let unreadable = || TreeError::Unreadable("what differs between two commits");
    let mut entries = listed(tree, command, &[&raw, options].concat())?.into_iter();
    let mut changes = Vec::new();
    while let Some(entry) = entries.next() {
        let entry = entry.strip_prefix(b":").ok_or_else(unreadable)?;
        let words: Vec<&[u8]> = entry.split(|byte| *byte == b' ').collect();
        let [mode_before, mode_after, id_before, id_after, _] = words[..] else {
            return Err(unreadable());
        };
        let held = |mode: &[u8], id: &[u8]| Held {
            mode: mode.to_vec(),
            id: id.to_vec(),
        };
        changes.push(Change {
            before: held(mode_before, id_before),
            after: held(mode_after, id_after),
            path: entries.next().ok_or_else(unreadable)?,
        });
    }
    Ok(changes)
}
