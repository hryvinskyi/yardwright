//! Two states of a tree compared by git, path by path.

use std::collections::BTreeSet;
use std::path::Path;

use yw_domain::commit::CommitSha;
use yw_run::Workplace;

use super::kept_out::{in_words, listed, untracked};
use super::{TreeError, Trees};

/// Asks git for the paths that differ. A file that moved has both its paths.
const NAMED: [&str; 5] = ["diff", "--name-only", "-z", "--no-renames", "--no-ext-diff"];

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

impl Trees {
    /// The paths of all that the run at `place` changed, as a person reads them: what differs from the base that its branch holds, and
    /// also from the commit that the run `began` from where that is not the base. It is what stands at the
    /// commit `until`, or in the tree now. A new file counts there also before a commit holds it, unless
    /// git ignores it. A file that moved has both its paths. One that others changed both in the commit where
    /// the run began and in a base that came in since is named too: it differs from either.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub(crate) fn changed_files(
        &self,
        place: &Workplace,
        began: Option<&CommitSha>,
        until: Option<&CommitSha>,
    ) -> Result<Vec<String>, TreeError> {
        let files = self.changed_paths(place, began, until)?;
        Ok(files.iter().map(|file| in_words(file)).collect())
    }

    /// The same paths as git has them, for whoever compares them with others.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub(crate) fn changed_paths(
        &self,
        place: &Workplace,
        began: Option<&CommitSha>,
        until: Option<&CommitSha>,
    ) -> Result<BTreeSet<Vec<u8>>, TreeError> {
        let since = |commit: &CommitSha| {
            let mut compare = NAMED.to_vec();
            compare.push(commit.as_str());
            compare.extend(until.map(CommitSha::as_str));
            compare.push("--");
            Ok::<_, TreeError>(BTreeSet::from_iter(listed(&place.tree, "diff", &compare)?))
        };
        let mut files = since(&place.base)?;
        if let Some(began) = began {
            let since_it_began = since(began)?;
            files.retain(|file| since_it_began.contains(file));
        }
        if until.is_none() {
            files.extend(untracked(&place.tree, &[])?);
        }
        Ok(files)
    }

    /// The paths at which the two commits differ. A file that moved has both its paths.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub(crate) fn differing(
        &self,
        one: &CommitSha,
        other: &CommitSha,
    ) -> Result<BTreeSet<String>, TreeError> {
        let commits = [one.as_str(), other.as_str(), "--"];
        let files = listed(self.checkout(), "diff", &[&NAMED[..], &commits].concat())?;
        Ok(files.iter().map(|file| in_words(file)).collect())
    }
}
