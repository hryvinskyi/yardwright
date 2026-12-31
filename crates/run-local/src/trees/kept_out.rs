//! What was copied into a tree, kept out of the commits of its run. The agent may have changed what git
//! ignores or offered a file to git itself, so neither says what may be committed.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Write as _};
use std::iter;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::thread;

use yw_domain::commit::CommitSha;
use yw_domain::run::copied::{CopiedPath, CopiedPaths};
use yw_run::{StartCommit, Workplace};

use super::brought_in::named;
use super::copied::shown;
use super::elsewhere::held_by;
use super::git::{answered, git, git_command, is_set, run};
use super::placed::UNFINISHED;
use super::{TreeError, Trees};

impl Trees {
    /// Has the trees keep what `paths` name out of every commit: files that [`Self::copy_into`] puts
    /// into them.
    #[must_use]
    pub fn with_copied(mut self, paths: CopiedPaths) -> Self {
        self.copied = paths.iter().cloned().collect();
        self
    }

    /// Puts all that changed in `tree` into the index, but for what was copied there and the new files
    /// elsewhere that are copies of it. What a commit holds already is work, whatever its path: a file
    /// that git tracks goes into the index also when it holds what a copied file holds, and only
    /// [`Self::verify_nothing_copied`] stops it. Answers the places of what was copied.
    pub(super) fn stage(&self, tree: &Path) -> Result<Vec<String>, TreeError> {
        let places = self.places_in(tree)?;
        if places.is_empty() {
            git(tree, ["add", "--all"])?;
            return Ok(places);
        }
        // To leave out a file is to leave out all that the index has under its name, and that can be a
        // folder that the work deleted.
        git(tree, ["add", "--update"])?;
        // Git refuses to be told to leave out what it ignores anyway, so only the others are named.
        let mut wanted = b".\0".to_vec();
        for file in self.taken_for_new(tree, &places)? {
            wanted.extend(b":(exclude,literal)");
            // A repository in the tree is listed as a folder, by a name that fits no path.
            wanted.extend(file.strip_suffix(b"/").unwrap_or(&file));
            wanted.push(0);
        }
        let from_input = ["--pathspec-from-file=-", "--pathspec-file-nul"];
        fed(
            git_command(tree).args(["add", "--all"]).args(from_input),
            "add",
            &wanted,
        )?;
        self.unstage(tree, &places)?;
        self.clear_unfinished_copy(tree)?;
        Ok(places)
    }

    /// Proves that git ignores what was copied into the tree of `place`, as it did when it was copied, and
    /// every new file elsewhere that is a copy of it.
    ///
    /// # Errors
    /// [`TreeError::NotIgnored`] naming what git would take for new.
    pub(crate) fn require_ignored(&self, place: &Workplace) -> Result<(), TreeError> {
        let places = self.places_in(&place.tree)?;
        if places.is_empty() {
            return Ok(());
        }
        let files = self.taken_for_new(&place.tree, &places)?;
        if files.is_empty() {
            return Ok(());
        }
        Err(TreeError::NotIgnored {
            files: files.iter().map(|file| in_words(file)).collect(),
            branch: place.branch.clone(),
        })
    }

    /// Proves that none of the commits that a push of `head` sends and others do not have adds or changes
    /// what was copied into the tree, or puts what a copied file holds into another one. One that another
    /// commit undoes goes to the remote all the same.
    ///
    /// # Errors
    /// [`TreeError::Committed`] naming the first of them, or git cannot say.
    pub(crate) fn verify_nothing_copied(
        &self,
        place: &Workplace,
        head: &CommitSha,
    ) -> Result<(), TreeError> {
        let places = self.places_in(&place.tree)?;
        if places.is_empty() {
            return Ok(());
        }
        let commits = sent(place, head)?;
        if let Some(at_a_place) = put_by(&place.tree, &commits, &places)?.into_iter().next() {
            return Err(at_a_place.committed());
        }
        let private = self.copied_ids(&place.tree)?;
        if private.is_empty() {
            return Ok(());
        }
        let mut copies = put_by(&place.tree, &commits, &[])?;
        copies.retain(|put| private.contains(&put.id));
        if copies.is_empty() {
            return Ok(());
        }
        let mut known = BTreeSet::new();
        for others in others_have(place) {
            known.extend(held_by(&place.tree, others.as_str())?);
        }
        match copies.into_iter().find(|put| !known.contains(&put.id)) {
            Some(copy) => Err(copy.committed()),
            None => Ok(()),
        }
    }

    /// What git would take for new in `tree` and no commit takes: what stands at the copied `places`, and
    /// the copies of it elsewhere. A file that git tracks is not new, whatever it holds now.
    fn taken_for_new(
        &self,
        tree: &Path,
        places: &[String],
    ) -> Result<BTreeSet<Vec<u8>>, TreeError> {
        let mut files = BTreeSet::from_iter(untracked(tree, places)?);
        files.extend(self.copies_among(tree, untracked(tree, &[])?)?);
        Ok(files)
    }

    /// Whether git finds anything in `tree` that no commit holds, but for what it would take for new at
    /// the copied `places` and the copies of it elsewhere. What counts of a submodule is as `options`
    /// say, else as the repository has it set.
    pub(super) fn is_unsaved(
        &self,
        tree: &Path,
        places: &[String],
        options: &[&str],
    ) -> Result<bool, TreeError> {
        let look = ["status", "--porcelain", "-z", "--untracked-files=all"];
        let entries = listed(tree, "status", &[&look, options].concat())?;
        let mut new = Vec::new();
        for entry in &entries {
            match entry.strip_prefix(b"?? ") {
                Some(file) => new.push(file.to_vec()),
                None => return Ok(true),
            }
        }
        if new.is_empty() || places.is_empty() {
            return Ok(!new.is_empty());
        }
        let copied = untracked(tree, places)?;
        new.retain(|file| !copied.contains(file));
        let found = new.len();
        Ok(self.copies_among(tree, new)?.len() < found)
    }

    /// Takes out of the index of `tree` the new files at the copied `places`, and those elsewhere that are
    /// copies of what was copied. New is what is in no commit that the next one comes after: a change of
    /// any other file stays in the index, also when the file holds what a copied file holds.
    pub(super) fn unstage(&self, tree: &Path, places: &[String]) -> Result<(), TreeError> {
        let anywhere = added(tree, &[])?;
        if anywhere.is_empty() {
            return Ok(());
        }
        let mut copied = added(tree, places)?;
        copied.extend(self.copies_among(tree, anywhere)?);
        if copied.is_empty() {
            return Ok(());
        }
        let mut forget = git_command(tree);
        forget.args(["update-index", "--force-remove", "-z", "--stdin"]);
        fed(&mut forget, "update-index", &copied.join(&0)).map(drop)
    }

    /// Where files were copied to in `tree`, as git is told of it, with what a copying that was cut off
    /// left; nowhere when nothing is copied.
    pub(super) fn places_in(&self, tree: &Path) -> Result<Vec<String>, TreeError> {
        if self.copied.is_empty() {
            return Ok(Vec::new());
        }
        // A name may hold what git reads as a pattern.
        let as_it_is = if is_set(tree, "core.ignoreCase")? {
            ":(literal,icase)"
        } else {
            ":(literal)"
        };
        let mut places = vec![format!(":(glob)**/{UNFINISHED}")];
        for path in &self.copied {
            places.push(format!("{as_it_is}{path}"));
            if let Some(spelled) = spelled_in(tree, path) {
                places.push(format!(":(literal){spelled}"));
            }
        }
        Ok(places)
    }
}

/// How the disk spells what it finds at `path` of `tree`, when that is another spelling: a disk may take
/// letters for the same that git tells apart. None behind a link, which leads to other files.
fn spelled_in(tree: &Path, path: &CopiedPath) -> Option<String> {
    let mut place = tree.to_owned();
    for part in path.parts() {
        place.push(part);
        if fs::symlink_metadata(&place).ok()?.is_symlink() {
            return None;
        }
    }
    let (tree, place) = (fs::canonicalize(tree).ok()?, fs::canonicalize(place).ok()?);
    let spelled = place.strip_prefix(tree).ok()?.to_str()?;
    (spelled != path.as_str()).then(|| spelled.to_owned())
}

/// The arguments of git that `command` begins, for these `places`.
pub(super) fn among<'a>(command: &[&'a str], places: &'a [String]) -> Vec<&'a str> {
    let places = places.iter().map(String::as_str);
    command.iter().copied().chain(places).collect()
}

/// What stands at `places` in `tree`, or anywhere when there are none, and git would take for new.
pub(super) fn untracked(tree: &Path, places: &[String]) -> Result<Vec<Vec<u8>>, TreeError> {
    let list = ["ls-files", "--others", "--exclude-standard", "-z", "--"];
    listed(tree, "ls-files", &among(&list, places))
}

/// What the index of `tree` holds at `places`, or anywhere when there are none, and is in no commit that
/// the next one comes after.
fn added(tree: &Path, places: &[String]) -> Result<Vec<Vec<u8>>, TreeError> {
    let added_to = |commit: &str| {
        let compare = [
            "diff-index",
            "--cached",
            "--name-only",
            "-z",
            "--diff-filter=A",
            "--no-renames",
            commit,
            "--",
        ];
        listed(tree, "diff-index", &among(&compare, places))
    };
    let mut added = added_to("HEAD")?;
    if !added.is_empty()
        && let Some(merged) = named(tree, "MERGE_HEAD")?
    {
        let beside = added_to(merged.as_str())?;
        added.retain(|file| beside.contains(file));
    }
    Ok(added)
}

/// A file as a commit puts it into the tree.
struct Put {
    commit: CommitSha,
    file: Vec<u8>,
    /// What git calls what it holds.
    id: Vec<u8>,
}

impl Put {
    fn committed(self) -> TreeError {
        TreeError::Committed {
            file: in_words(&self.file),
            commit: self.commit,
        }
    }
}

/// Git in `tree` for what a push sends: the commits themselves, and not what stands in for them on this
/// machine.
pub(super) fn as_sent(tree: &Path) -> Command {
    let mut git = git_command(tree);
    git.env("GIT_NO_REPLACE_OBJECTS", "1");
    git
}

/// The commits that others have with all that is below them, as far as the work at `place` is concerned: its
/// base, and what they have of the commit it began from.
fn others_have(place: &Workplace) -> impl Iterator<Item = &CommitSha> {
    let from = place.from.as_ref().and_then(StartCommit::shown);
    iter::once(&place.base).chain(from)
}

/// What has git list the commits that the run answers for among those that `head` holds: all that others do
/// not have. The end of a branch that another run left here is among them, for nobody may have looked at it.
pub(super) fn own_commits<'a>(
    place: &'a Workplace,
    head: &'a CommitSha,
) -> impl Iterator<Item = &'a str> {
    [head.as_str(), "--not"]
        .into_iter()
        .chain(others_have(place).map(CommitSha::as_str))
}

/// The commits that a push of `head` sends and the run answers for, one in a line.
fn sent(place: &Workplace, head: &CommitSha) -> Result<Vec<u8>, TreeError> {
    let listed = as_sent(&place.tree)
        .args(["rev-list", "--reverse"])
        .args(own_commits(place, head))
        .stdin(Stdio::null())
        .output()?;
    answered("rev-list", listed)
}

/// What each of `commits` adds or changes at `places`, or anywhere when there are none.
fn put_by(tree: &Path, commits: &[u8], places: &[String]) -> Result<Vec<Put>, TreeError> {
    // Of a merge it names what none of the sides has, and a path of the tree never begins with '/'.
    let compare = ["diff-tree", "--stdin", "--root", "-r", "-c", "--no-renames"];
    let shown = ["--raw", "--no-abbrev", "-z", "--format=/%H", "--"];
    let changed = fed(
        as_sent(tree)
            .args(compare)
            .arg("--diff-filter=d")
            .args(shown)
            .args(places),
        "diff-tree",
        commits,
    )?;
    let unreadable = || TreeError::Unreadable("which commit holds a file");
    let mut put = Vec::new();
    let mut commit = None;
    let mut entries = changed.split(|byte| *byte == 0);
    while let Some(entry) = entries.next() {
        let entry = entry.strip_prefix(b"\n").unwrap_or(entry);
        if let Some(at) = entry.strip_prefix(b"/") {
            commit = Some(CommitSha::parse(&String::from_utf8_lossy(at))?);
        } else if !entry.is_empty() {
            // The id is the last word but one, after those of the commits before, and the path follows.
            let id = entry.rsplit(|byte| *byte == b' ').nth(1);
            put.push(Put {
                commit: commit.clone().ok_or_else(unreadable)?,
                file: entries.next().ok_or_else(unreadable)?.to_vec(),
                id: id.ok_or_else(unreadable)?.to_vec(),
            });
        }
    }
    Ok(put)
}

/// The files that git lists for `arguments`, each ended by a zero byte.
pub(super) fn listed(
    tree: &Path,
    command: &str,
    arguments: &[&str],
) -> Result<Vec<Vec<u8>>, TreeError> {
    entries(command, run(tree, arguments)?)
}

/// What git `printed` for its `command`, entry by entry: a zero byte ends each.
pub(super) fn entries(command: &str, printed: Output) -> Result<Vec<Vec<u8>>, TreeError> {
    let printed = answered(command, printed)?;
    let entries = printed.split(|byte| *byte == 0);
    Ok(entries
        .filter(|entry| !entry.is_empty())
        .map(<[u8]>::to_vec)
        .collect())
}

/// What git prints when it is given `input` to read.
pub(super) fn fed(git: &mut Command, command: &str, input: &[u8]) -> Result<Vec<u8>, TreeError> {
    let mut child = git
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdin = child.stdin.take();
    let output: io::Result<Output> = thread::scope(|scope| {
        scope.spawn(|| {
            // Git that ends before it read everything says why itself.
            if let Some(Err(error)) = stdin.map(|mut stdin| stdin.write_all(input)) {
                tracing::debug!(%error, "git did not read all it was given");
            }
        });
        child.wait_with_output()
    });
    answered(command, output?)
}

pub(super) fn in_words(file: &[u8]) -> String {
    shown(Path::new(&*String::from_utf8_lossy(file)))
}
