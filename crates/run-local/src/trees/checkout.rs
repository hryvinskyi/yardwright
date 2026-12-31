//! The files of a commit with those of its submodules, each looked at and changed through the repository
//! it was checked out of.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::TreeError;
use super::git::git;

/// The files of a commit, and the repository they were checked out of. Both are named to git, which
/// finds neither by the other once the files were moved. The repository stands for the files where
/// there are none.
pub(super) struct Checkout {
    pub(super) repository: PathBuf,
    pub(super) files: PathBuf,
}

impl Checkout {
    /// The one whose files are in `files`.
    pub(super) fn of(files: &Path) -> Result<Self, TreeError> {
        let named = files.join(".git");
        let repository = git(
            files,
            [
                OsStr::new("rev-parse"),
                OsStr::new("--resolve-git-dir"),
                named.as_os_str(),
            ],
        )?;
        Ok(Self {
            repository: fs::canonicalize(repository)?,
            files: files.to_owned(),
        })
    }

    /// The same once its files are in `files`.
    pub(super) fn moved_to(self, files: &Path) -> Self {
        Self {
            files: files.to_owned(),
            ..self
        }
    }

    pub(super) fn git(&self, arguments: &[&str]) -> Result<String, TreeError> {
        let named = |option: &str, place: &Path| {
            let mut option = OsString::from(option);
            option.push(place);
            option
        };
        let places = [
            named("--git-dir=", &self.repository),
            named("--work-tree=", &self.files),
        ];
        let arguments = arguments.iter().map(OsString::from);
        git(&self.files, places.into_iter().chain(arguments))
    }

    /// Whether every file is as its commit has it, and every submodule at the commit it is to be at.
    /// What is changed in a submodule is for a look at that one to say.
    pub(super) fn is_clean(&self) -> Result<bool, TreeError> {
        let status = [
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--ignore-submodules=dirty",
        ];
        Ok(self.git(&status)?.is_empty())
    }

    /// The submodules whose files are there.
    pub(super) fn submodules(&self) -> Result<Vec<Self>, TreeError> {
        let listed = self.git(&["ls-files", "--stage", "-z"])?;
        submodules_in(&listed)
            .map(|(_, path)| self.files.join(path))
            .filter(|files| files.join(".git").exists())
            .map(|files| Self::of(&files))
            .collect()
    }

    /// Has each submodule whose files are there, and those of its own, hold the commit that it is to be at,
    /// where its repository has that one, and else the one it is at. What was added to it stays. Answers all
    /// of them.
    pub(super) fn put_submodules_back(&self) -> Result<Vec<Self>, TreeError> {
        let mut all = Vec::new();
        let listed = self.git(&["ls-files", "--stage", "-z"])?;
        for (wanted, path) in submodules_in(&listed) {
            let files = self.files.join(path);
            if !files.join(".git").exists() {
                continue;
            }
            let submodule = Self::of(&files)?;
            let look = ["rev-list", "--no-walk", "--ignore-missing", wanted];
            let is_there = !submodule.git(&look)?.is_empty();
            let at = if is_there { wanted } else { "HEAD" };
            submodule.git(&["checkout", "--quiet", "--force", "--detach", at])?;
            let own = submodule.put_submodules_back()?;
            all.push(submodule);
            all.extend(own);
        }
        Ok(all)
    }

    /// The commits that submodules are at in those of `commits` that this repository has.
    pub(super) fn recorded_in(
        &self,
        commits: &BTreeSet<String>,
    ) -> Result<BTreeSet<String>, TreeError> {
        let mut recorded = BTreeSet::new();
        if commits.is_empty() {
            return Ok(recorded);
        }
        let mut asked = vec!["rev-list", "--no-walk", "--ignore-missing"];
        asked.extend(commits.iter().map(String::as_str));
        for commit in self.git(&asked)?.lines() {
            let listed = self.git(&["ls-tree", "-r", "-z", commit])?;
            recorded.extend(submodules_in(&listed).map(|(at, _)| at.to_owned()));
        }
        Ok(recorded)
    }

    /// Whether the repository of a submodule holds a commit that neither its remote has nor one of
    /// `known` leads to: on a branch, put away, or the one it is at.
    pub(super) fn has_unsent(&self, known: &BTreeSet<String>) -> Result<bool, TreeError> {
        // One of `known` may be of another repository, and one whose making was cut off is at no
        // commit yet.
        let mut asked = vec!["rev-list", "--max-count=1", "--ignore-missing"];
        asked.extend(["HEAD", "--branches", "--glob=refs/stas[h]"]);
        asked.extend(["--not", "--remotes"]);
        asked.extend(known.iter().map(String::as_str));
        Ok(!self.git(&asked)?.is_empty())
    }
}

/// The submodules among the entries that git lists of its index or of a commit: the commit each is at,
/// and where it is.
fn submodules_in(listed: &str) -> impl Iterator<Item = (&str, &str)> {
    listed
        .split('\0')
        .filter_map(|entry| entry.strip_prefix("160000 "))
        .filter_map(|entry| entry.split_once('\t'))
        .filter_map(|(entry, path)| {
            // A commit says before it what the entry is, and the index behind it which side it is of.
            let entry = entry.strip_prefix("commit ").unwrap_or(entry);
            Some((entry.split(' ').next()?, path))
        })
}

/// Adds to `found` the repositories that git keeps in `dir` for submodules, by their names, each before
/// those of its own submodules.
pub(super) fn repositories_in(dir: &Path, found: &mut Vec<PathBuf>) -> io::Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let place = entry.path();
        if place.join("HEAD").is_file() {
            let of_its_own = place.join("modules");
            found.push(place);
            repositories_in(&of_its_own, found)?;
        } else {
            // A name may have more than one part.
            repositories_in(&place, found)?;
        }
    }
    Ok(())
}
