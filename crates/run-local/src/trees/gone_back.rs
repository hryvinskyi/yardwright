//! The files of an earlier commit brought back by a new one on top of the work, so that no commit is
//! lost and nothing that git does not hold is touched.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;
use std::process::{Command, Stdio};

use yw_domain::commit::CommitSha;
use yw_run::Workplace;

use super::compared::{Change, Held, changes};
use super::found_before::{composed, gits_own_of, take_away};
use super::git::{answered, git, git_command};
use super::kept_out::{fed, in_words, listed};
use super::obstacles::{Disk, Obstacle, locked};
use super::{TreeError, Trees};

/// An index of its own, in the directory that git keeps for the tree, by which files are compared.
const COMPARED: &str = "yw-going-back";

/// Has git take the files, the index and the branch to a commit that comes after the one they are at.
/// A merge can be told not to write over a file that git ignores; `read-tree` cannot, and does. What the
/// settings of a repository could add to it is off.
const FOLLOW: [&str; 8] = [
    "merge",
    "--quiet",
    "--ff-only",
    "--no-squash",
    "--no-autostash",
    "--no-verify-signatures",
    "--no-overwrite-ignore",
    "--",
];

/// How the files of an earlier commit came back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoneBack {
    /// With this commit.
    By(CommitSha),
    /// They were the same already, so there is no commit for it.
    AlreadyThere,
}

impl Trees {
    /// Brings the files of the commit `to` back into the tree of `place`, by a commit with this `message`
    /// on top of `from`, where its branch stands and all its work is saved. The same call ends what an
    /// earlier one began that was cut off, and answers the commit when that was done. A file at the place
    /// of one that comes back counts as brought by such a call when it holds just the same.
    ///
    /// # Errors
    /// [`TreeError::InTheWay`], [`TreeError::WorkChanged`] when the tree is neither at `from` nor on this
    /// way, or a commit that may not be pushed: nothing is changed then. When git fails later or the files
    /// are not as the commit has them, they are taken back to `from`; [`TreeError::NotUndone`] when that
    /// fails too.
    pub fn go_back_to(
        &self,
        place: &Workplace,
        from: &CommitSha,
        to: &CommitSha,
        message: &str,
    ) -> Result<GoneBack, TreeError> {
        let tree = &place.tree;
        let head = self.head(place)?;
        let wanted = files_of(tree, to)?;
        if head != *from {
            if follows(tree, &head, from)?
                && files_of(tree, &head)? == wanted
                && self.clean(tree)?
            {
                return Ok(GoneBack::By(head));
            }
            return Err(TreeError::WorkChanged(
                "the branch moved from where the files were to be brought back",
            ));
        }
        if files_of(tree, from)? == wanted {
            self.require_at(place, from)?;
            return Ok(GoneBack::AlreadyThere);
        }

        let way = Way::between(tree, from, to)?;
        let reached = way.reached()?;
        let obstacles = self.obstacles_on(&way, &reached)?;
        if !obstacles.is_empty() {
            return Err(TreeError::InTheWay(obstacles));
        }
        if reached.is_changed || way.is_changed_beside()? {
            let changed = self.require_at(place, from).err();
            return Err(changed.unwrap_or(TreeError::WorkChanged(
                "the worktree changed while the files were brought back",
            )));
        }
        let commit = ["commit-tree", "-p", from.as_str(), "-m", message, &wanted];
        let commit = CommitSha::parse(&git(tree, commit)?)?;
        self.verify_messages(place, &commit)?;
        self.verify_nothing_copied(place, &commit)?;

        way.note(&reached)?;
        let why = match git(tree, FOLLOW.into_iter().chain([commit.as_str()])) {
            Ok(_) if self.is_at(tree, &commit)? => return Ok(GoneBack::By(commit)),
            Ok(_) => {
                let files = changed_in(tree)?;
                TreeError::NotAsCommitted(files.iter().map(|file| in_words(file)).collect())
            }
            Err(refused) if self.is_at(tree, from)? => return Err(refused),
            Err(refused) => refused,
        };
        Err(match self.undo(place, from, &commit) {
            Ok(()) => why,
            Err(error) => TreeError::NotUndone {
                files: tree.clone(),
                commit: from.clone(),
                why: Box::new(why),
                error: Box::new(error),
            },
        })
    }

    /// What keeps [`Self::go_back_to`] from bringing the files of `to` into the tree of `place`, whose work
    /// is saved as `from`: nothing that an earlier call brought there already. Changes nothing.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say, or the tree cannot be read.
    pub fn obstacles_between(
        &self,
        place: &Workplace,
        from: &CommitSha,
        to: &CommitSha,
    ) -> Result<Vec<Obstacle>, TreeError> {
        let way = Way::between(&place.tree, from, to)?;
        self.obstacles_on(&way, &way.reached()?)
    }

    fn obstacles_on(&self, way: &Way<'_>, reached: &Reached) -> Result<Vec<Obstacle>, TreeError> {
        let mut obstacles = self.obstacles_beside(way.tree, way.goal, &reached.known)?;
        obstacles.extend(locked(way.tree)?);
        Ok(obstacles)
    }

    /// Takes the tree of `place` and its branch from `commit`, or from the middle of the way there, back
    /// to `from`.
    fn undo(
        &self,
        place: &Workplace,
        from: &CommitSha,
        commit: &CommitSha,
    ) -> Result<(), TreeError> {
        let tree = &place.tree;
        let changed = || TreeError::WorkChanged("it changed while the files were brought back");
        let head = self.head(place)?;
        if head != *from && head != *commit {
            return Err(changed());
        }
        let way = Way::between(tree, commit, from)?;
        let reached = way.reached()?;
        if reached.is_changed {
            return Err(changed());
        }
        // A branch follows no way back, and git writes over an ignored file when it moves the files without
        // the branch, so nothing but this look keeps it from that.
        let obstacles = self.obstacles_beside(tree, from, &reached.known)?;
        if !obstacles.is_empty() {
            return Err(TreeError::InTheWay(obstacles));
        }
        way.note(&reached)?;
        let back = ["read-tree", "-m", "-u", commit.as_str(), from.as_str()];
        git(tree, back)?;
        if head == *commit {
            let branch = format!("refs/heads/{}", place.branch);
            let put = ["update-ref", &branch, from.as_str(), commit.as_str()];
            git(tree, put)?;
        }
        Ok(())
    }
}

/// The way of a tree from the files of one commit to those of another.
struct Way<'a> {
    tree: &'a Path,
    start: &'a CommitSha,
    changes: Vec<Change>,
    goal: &'a CommitSha,
}

/// How far a tree is on its way.
struct Reached {
    /// The files that are as at the start or as at the goal, each name composed.
    known: BTreeSet<Vec<u8>>,
    /// What the index has to say for git to go on from here, where it says something else.
    index: Vec<u8>,
    /// Whether a file or the index has something that is neither of the start nor of the goal.
    is_changed: bool,
}

impl<'a> Way<'a> {
    fn between(
        tree: &'a Path,
        start: &'a CommitSha,
        goal: &'a CommitSha,
    ) -> Result<Self, TreeError> {
        let compare = ["-r", start.as_str(), goal.as_str(), "--"];
        Ok(Self {
            tree,
            start,
            changes: changes(tree, "diff-tree", &compare)?,
            goal,
        })
    }

    /// Git deletes a file before it writes the new one, so a file that is missing belongs to the way: it
    /// is written again and nothing is lost by that.
    fn reached(&self) -> Result<Reached, TreeError> {
        let mut disk = Disk::of(self.tree);
        let mut standing = BTreeSet::new();
        for Change { path, .. } in &self.changes {
            if disk.holds(Path::new(OsStr::from_bytes(path)))? {
                standing.insert(path.as_slice());
            }
        }
        let not_at_start = self.unlike(self.start, |change| &change.before, &standing)?;
        let not_at_goal = self.unlike(self.goal, |change| &change.after, &standing)?;
        let index = index_of(self.tree)?;
        let mut reached = Reached {
            known: BTreeSet::new(),
            index: Vec::new(),
            is_changed: false,
        };
        for Change {
            path,
            before,
            after,
        } in &self.changes
        {
            let is_at_start = !not_at_start.contains(path);
            let has_come = !is_at_start && !not_at_goal.contains(path);
            let is_there = standing.contains(path.as_slice());
            let has = |side: &Held| match index.get(path) {
                Some(held) => *held == side.in_an_index(),
                None => side.is_nothing(),
            };
            reached.is_changed |= !is_at_start && !has_come && is_there;
            reached.is_changed |= !has(before) && !has(after);
            let side = if has_come { after } else { before };
            if !has(side) {
                reached.index.extend(line(side, path));
            }
            if is_there && (is_at_start || has_come) {
                reached.known.insert(composed(path).into_owned());
            }
        }
        Ok(reached)
    }

    /// The paths of the way at which the files are not as `side` of each change has them, which is how
    /// `commit` has them. A file is read by the attributes of that commit: those in the tree may be of the
    /// other one still.
    fn unlike(
        &self,
        commit: &CommitSha,
        side: impl Fn(&Change) -> &Held,
        standing: &BTreeSet<&[u8]>,
    ) -> Result<BTreeSet<Vec<u8>>, TreeError> {
        let mut unlike = BTreeSet::new();
        let mut held = Vec::new();
        for change in &self.changes {
            let is_there = standing.contains(change.path.as_slice());
            if side(change).is_nothing() == is_there {
                unlike.insert(change.path.clone());
            } else if is_there {
                held.extend(line(side(change), &change.path));
            }
        }
        if held.is_empty() {
            return Ok(unlike);
        }
        let index = gits_own_of(self.tree)?.join(COMPARED);
        let remove = || {
            take_away(&index)?;
            take_away(&index.with_extension("lock"))
        };
        remove()?;
        let git = || {
            let mut git = reading_as(self.tree, commit);
            git.env("GIT_INDEX_FILE", &index);
            git
        };
        write_into_index(&mut git(), &held)?;
        refresh(&mut git())?;
        let list = ["diff-files", "--name-only", "-z"];
        let differ = git().args(list).stdin(Stdio::null()).output()?;
        let differ = answered("diff-files", differ)?;
        remove()?;
        let differ = differ.split(|byte| *byte == 0);
        unlike.extend(differ.filter(|path| !path.is_empty()).map(<[u8]>::to_vec));
        Ok(unlike)
    }

    /// Whether anything changed in the tree that is not on the way.
    fn is_changed_beside(&self) -> Result<bool, TreeError> {
        let on_the_way: BTreeSet<&[u8]> = self
            .changes
            .iter()
            .map(|change| change.path.as_slice())
            .collect();
        let changed = changed_in(self.tree)?;
        Ok(changed
            .iter()
            .any(|path| !on_the_way.contains(path.as_slice())))
    }

    /// Has the index say what was `reached`, so that git leaves the files that have come and moves the
    /// others.
    fn note(&self, reached: &Reached) -> Result<(), TreeError> {
        if reached.index.is_empty() {
            return Ok(());
        }
        write_into_index(&mut git_command(self.tree), &reached.index)?;
        refresh(&mut reading_as(self.tree, self.start))
    }
}

/// A line that has git put `held` at `path` of an index, or take away what is there.
fn line(held: &Held, path: &[u8]) -> Vec<u8> {
    [&held.in_an_index(), b"\t".as_slice(), path, b"\0"].concat()
}

/// Git in `tree`, which reads files by the attributes that `commit` has.
fn reading_as(tree: &Path, commit: &CommitSha) -> Command {
    let mut git = git_command(tree);
    git.env("GIT_ATTR_SOURCE", commit.as_str());
    git
}

fn write_into_index(git: &mut Command, lines: &[u8]) -> Result<(), TreeError> {
    git.args(["update-index", "-z", "--index-info"]);
    fed(git, "update-index", lines).map(drop)
}

/// Has the index know again which files are as it says.
fn refresh(git: &mut Command) -> Result<(), TreeError> {
    let refresh = git.args(["update-index", "-q", "--refresh"]);
    answered("update-index", refresh.stdin(Stdio::null()).output()?).map(drop)
}

/// The modes and ids in the index of `tree` by their paths. One that is not merged has its side beside it.
fn index_of(tree: &Path) -> Result<BTreeMap<Vec<u8>, Vec<u8>>, TreeError> {
    let entries = listed(tree, "ls-files", &["ls-files", "--stage", "-z"])?;
    let entries = entries.iter().filter_map(|entry| {
        let mut parts = entry.splitn(2, |byte| *byte == b'\t');
        let (held, path) = (parts.next()?, parts.next()?);
        let held = held.strip_suffix(b" 0").unwrap_or(held);
        Some((path.to_vec(), held.to_vec()))
    });
    Ok(entries.collect())
}

/// The paths at which `tree` is not as its commit, but for what git ignores.
fn changed_in(tree: &Path) -> Result<Vec<Vec<u8>>, TreeError> {
    let look = [
        "status",
        "--porcelain",
        "-z",
        "--no-renames",
        "--untracked-files=all",
        "--ignore-submodules=none",
    ];
    let entries = listed(tree, "status", &look)?.into_iter();
    // Two letters and a space say what changed at the path.
    Ok(entries
        .filter_map(|entry| entry.get(3..).map(<[u8]>::to_vec))
        .collect())
}

/// The name git has for all the files of `commit` together.
fn files_of(tree: &Path, commit: &CommitSha) -> Result<String, TreeError> {
    let files = format!("{commit}^{{tree}}");
    git(tree, ["rev-parse", "--verify", &files])
}

/// Whether `commit` comes after `before` and after nothing else.
fn follows(tree: &Path, commit: &CommitSha, before: &CommitSha) -> Result<bool, TreeError> {
    let parents = ["rev-list", "--parents", "--max-count=1", commit.as_str()];
    Ok(git(tree, parents)? == format!("{commit} {before}"))
}
