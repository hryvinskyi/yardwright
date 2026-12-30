//! What was copied into a tree, deleted from the disk before the tree goes, so that whoever has the tree
//! next does not get it, and git does not refuse to remove the tree over it.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs::{self, Metadata};
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::Path;

use super::copied::shown;
use super::elsewhere::{all_in, place_of};
use super::found_before::{EVERY_FILE_GIT_DOES_NOT_TRACK, Note, not_tracked, take_away};
use super::git::git;
use super::kept_out::{among, listed, untracked};
use super::{TreeError, Trees};

impl Trees {
    /// Removes what was copied into `tree` since it was last cleared, by this run or by one before it that was
    /// killed, with all else that stands there and no commit holds, and the copies of it elsewhere, for a tree
    /// that goes on to another holder. A tree that nothing is copied into by these stays as it is.
    ///
    /// A file is such a copy when it holds
    /// just what a copied file holds and
    ///
    /// - git would take it for new, unless the commit of the tree holds those bytes too, which makes it
    ///   work: whoever takes a worktree of a pool next has what git takes for new there committed to a
    ///   branch first;
    /// - or git ignores it at a place that is new since the first file was copied, whatever the commit
    ///   holds: the next holder may stand on a commit that ignores other files.
    ///
    /// What stood in the tree before the first file was copied and git still ignores stays, whatever it
    /// holds. A tree without a note counts as one that nothing was copied into since it was last cleared: a
    /// copy that git ignores cannot be told from what stood there, and stays too. Where something that is
    /// no note stands at the note's name, each file that git ignores counts as new.
    ///
    /// A repository within the tree is not searched for copies: git adds no file of it to a commit of the
    /// tree, but at most the name of the commit that is checked out in it.
    ///
    /// # Errors
    /// [`TreeError`] when some of it is still there.
    pub fn clear_copied(&self, tree: &Path) -> Result<(), TreeError> {
        if self.copied.is_empty() {
            return Ok(());
        }
        let Some(note) = Note::of(tree)? else {
            return self.clear(tree, &self.places_in(tree)?, None);
        };
        let all = self.copying_also(&note);
        all.clear(tree, &all.places_in(tree)?, Some(&note))?;
        note.remove()
    }

    /// Removes from `tree` what was copied there since it was last cleared, with all else that stands in the
    /// same places and no commit holds, and all that git does not track and that came since the first copying,
    /// and then the note of both. It is for the tree of a pool that a run which copies nothing is to work in:
    /// a run that was killed there left its copies. A tree without a note stays as it is, and so does every
    /// one where files are copied into these trees.
    ///
    /// What somebody else brought into a folder that was found there and that git ignores as a whole cannot be
    /// told from what stood in it, and stays: a copy that an agent made there too. Where something that is no
    /// note stands at the note's name, all that git does not track counts as new.
    ///
    /// # Errors
    /// [`TreeError`] when some of it is still there; the note is then too.
    pub fn clear_since_copying(&self, tree: &Path) -> Result<(), TreeError> {
        if !self.copied.is_empty() {
            return Ok(());
        }
        let Some(note) = Note::of(tree)? else {
            return Ok(());
        };
        let killed = self.copying_also(&note);
        let places = killed.places_in(tree)?;
        if !places.is_empty() {
            killed.unstage(tree, &places)?;
            killed.clear_places(tree, &places)?;
        }
        let entries = listed(tree, "status", &EVERY_FILE_GIT_DOES_NOT_TRACK)?;
        let mut left = not_tracked(&entries);
        while let Some(entry) = left.pop() {
            if note.has(&entry) {
                continue;
            }
            let cleared = if note.reaches_into(&entry) {
                all_in(tree, &entry).map(|entries| left.extend(entries))
            } else {
                take_away(&place_of(tree, &entry))
            };
            let path = Path::new(OsStr::from_bytes(&entry));
            cleared.map_err(|error| not_cleared(path, &error))?;
        }
        note.remove()
    }

    /// Removes what was copied into `tree`, with all else that stands there and no commit holds, and the
    /// copies of it elsewhere that git would take for new, for a tree that [`Self::remove`] takes away next.
    /// A copy that git ignores keeps git from nothing and goes with the tree.
    ///
    /// # Errors
    /// [`TreeError`] when some of it is still there.
    pub fn clear_before_removal(&self, tree: &Path) -> Result<(), TreeError> {
        let places = self.places_in(tree)?;
        if places.is_empty() {
            return Ok(());
        }
        self.clear(tree, &places, None)
    }

    /// Removes what stands at the copied `places` of `tree`, the copies elsewhere that git would take for
    /// new, and with a `note` those that git ignores at a place that is not in it.
    fn clear(&self, tree: &Path, places: &[String], note: Option<&Note>) -> Result<(), TreeError> {
        self.unstage(tree, places)?;
        let is_elsewhere = |file: &Vec<u8>| !self.is_at_a_place(file);
        // The copies are known by what stands at the copied places, so that goes after them.
        let mut new = untracked(tree, &[])?;
        new.retain(is_elsewhere);
        let mut copies = self.copies_among(tree, new)?;
        if let Some(note) = note {
            let mut ignored = self.as_long_and_new(tree, note, ignored(tree)?);
            ignored.retain(is_elsewhere);
            copies.extend(self.same_as_copied(tree, ignored));
        }
        for copy in copies {
            let path = Path::new(OsStr::from_bytes(&copy));
            fs::remove_file(tree.join(path)).map_err(|error| not_cleared(path, &error))?;
        }
        self.clear_places(tree, places)
    }

    /// Removes what stands at the copied `places` of `tree` and no commit holds.
    fn clear_places(&self, tree: &Path, places: &[String]) -> Result<(), TreeError> {
        let clean = ["clean", "--quiet", "-ffdx", "--"];
        git(tree, among(&clean, places))?;
        // Git skips what lies in a repository within the tree, and says nothing of it.
        let held = Held::at(tree, places)?;
        for path in &self.copied {
            let path = Path::new(path.as_str());
            clear_place(tree, path, &held).map_err(|error| not_cleared(path, &error))?;
        }
        Ok(())
    }

    /// These trees with what the `note` of one says was copied there beside what they get themselves.
    fn copying_also(&self, note: &Note) -> Self {
        let mut all = self.clone();
        let others = note.copied().iter();
        let others = others.filter(|path| !self.copied.contains(path)).cloned();
        all.copied.extend(others);
        all
    }

    /// Whether `file` is what was copied, or in a folder that was.
    pub(super) fn is_at_a_place(&self, file: &[u8]) -> bool {
        let file = Path::new(OsStr::from_bytes(file));
        self.copied
            .iter()
            .any(|path| file.starts_with(path.as_str()))
    }
}

/// What the index holds of a tree, known by what the disk tells files apart by: it may spell their
/// names in another way than the index does.
struct Held {
    /// The files, and the submodules with all that stands in them.
    whole: BTreeSet<(u64, u64)>,
    /// The folders that lead to them.
    folders: BTreeSet<(u64, u64)>,
}

impl Held {
    /// What it holds at `places` of `tree`, and every submodule: one that a place lies in is not listed
    /// for that place.
    fn at(tree: &Path, places: &[String]) -> Result<Self, TreeError> {
        let id_of = |path: &Path| match standing_at(&tree.join(path)) {
            Ok(standing) => Ok(standing.as_ref().map(id)),
            Err(error) => Err(not_cleared(path, &error)),
        };
        let mut held = Self {
            whole: BTreeSet::new(),
            folders: BTreeSet::new(),
        };
        let list = ["ls-files", "--cached", "-z", "--"];
        for file in listed(tree, "ls-files", &among(&list, places))? {
            let file = Path::new(OsStr::from_bytes(&file));
            held.whole.extend(id_of(file)?);
            for folder in file.ancestors().skip(1) {
                held.folders.extend(id_of(folder)?);
            }
        }
        for entry in listed(tree, "ls-files", &["ls-files", "--stage", "-z"])? {
            let submodule = entry.strip_prefix(b"160000 ");
            let path = submodule.and_then(|entry| entry.splitn(2, |byte| *byte == b'\t').nth(1));
            if let Some(path) = path {
                held.whole
                    .extend(id_of(Path::new(OsStr::from_bytes(path)))?);
            }
        }
        Ok(held)
    }

    /// Deletes what stands at `place`, but for what the index holds of it. A link is deleted and not
    /// followed.
    fn clear_around(&self, place: &Path, standing: &Metadata) -> io::Result<()> {
        if self.whole.contains(&id(standing)) {
            return Ok(());
        }
        if !standing.is_dir() {
            return fs::remove_file(place);
        }
        if !self.folders.contains(&id(standing)) {
            return fs::remove_dir_all(place);
        }
        for entry in fs::read_dir(place)? {
            let entry = entry?;
            self.clear_around(&entry.path(), &entry.metadata()?)?;
        }
        Ok(())
    }
}

pub(super) fn id(standing: &Metadata) -> (u64, u64) {
    (standing.dev(), standing.ino())
}

/// `file` may be in the tree still, for this reason.
pub(super) fn not_cleared(file: &Path, error: &io::Error) -> TreeError {
    TreeError::Refused {
        command: "clean".to_owned(),
        said: format!("{}: {error}", shown(file)),
    }
}

/// Deletes what stands at `path` of `tree` and is not `held`. Behind a link on the way there nothing
/// is the tree's, and in a submodule nothing was copied.
fn clear_place(tree: &Path, path: &Path, held: &Held) -> io::Result<()> {
    let mut place = tree.to_owned();
    let mut standing = fs::metadata(tree)?;
    for part in path {
        if !standing.is_dir() || held.whole.contains(&id(&standing)) {
            return Ok(());
        }
        place.push(part);
        let Some(found) = standing_at(&place)? else {
            return Ok(());
        };
        standing = found;
    }
    held.clear_around(&place, &standing)
}

/// Whether `error` says that nothing stands where something was looked for.
pub(super) fn is_absence(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

/// What stands at `place` itself, which may be a link.
pub(super) fn standing_at(place: &Path) -> io::Result<Option<Metadata>> {
    match fs::symlink_metadata(place) {
        Ok(standing) => Ok(Some(standing)),
        Err(error) if is_absence(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

/// What stands in `tree` and git ignores, as [`EVERY_FILE_GIT_DOES_NOT_TRACK`] has it named.
fn ignored(tree: &Path) -> Result<Vec<Vec<u8>>, TreeError> {
    let entries = listed(tree, "status", &EVERY_FILE_GIT_DOES_NOT_TRACK)?;
    let ignored = entries
        .iter()
        .filter_map(|entry| entry.strip_prefix(b"!! "));
    Ok(ignored.map(<[u8]>::to_vec).collect())
}
