//! The repositories of a comparison. Each holds the history up to one commit and nothing that came
//! after it, so that an agent cannot read there how its task was solved.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use thiserror::Error;

use yw_domain::commit::{CommitSha, CommitShaError};
use yw_domain::run::copied::CopiedPaths;

use super::git::{answered, git, git_in};
use super::laid::{NotLaid, lay_over, make_way};
use crate::launch::private_record;
use crate::trees::{CopyError, Trees, Unfit};

/// The branch that holds the commit a repository is made for.
const BRANCH: &str = "main";

/// The branch that git begins a repository on: it fetches into none that is checked out.
const UNBORN: &str = "unborn";

/// Who makes the commits of a comparison. The person's own name can stand in the settings of their
/// repository alone, and none of those is taken along.
const NAME: &str = "yw compare";
const EMAIL: &str = "compare@example.invalid";

/// When the first commit of an attempt is made: always then, so that the same files make the same
/// commit.
const DATE: &str = "2000-01-01T00:00:00Z";

/// Why a repository of a comparison cannot be made.
#[derive(Debug, Error)]
pub enum RepositoryError {
    /// The history ends somewhere.
    #[error("this clone is shallow, so a part of the history is missing: git fetch --unshallow")]
    Shallow,
    /// Files are fetched only once they are needed.
    #[error(
        "this clone is partial: git would fetch files from the remote for it. Compare in a full clone"
    )]
    Partial,
    /// The commit is not here.
    #[error("the commit {0} is not in this repository")]
    NoCommit(CommitSha),
    /// A part of the files lies in another repository.
    #[error("at {at} {path} is a submodule, and a comparison does not fetch what it holds")]
    Submodule {
        /// The commit.
        at: CommitSha,
        /// The submodule.
        path: String,
    },
    /// A file lies outside git.
    #[error("at {at} {path} is kept by Git LFS, and a comparison does not fetch what it holds")]
    KeptOutside {
        /// The commit.
        at: CommitSha,
        /// The file.
        path: String,
    },
    /// A folder does not go over the tree.
    #[error(transparent)]
    NotLaid(#[from] NotLaid),
    /// The files that git does not keep are not in the tree.
    #[error(transparent)]
    NotCopied(#[from] CopyError),
    /// There is no place for it.
    #[error("no repository can be made at {}: {error}", at.display())]
    NoPlace {
        /// Where it was to be.
        at: PathBuf,
        /// What the system said.
        #[source]
        error: io::Error,
    },
    /// Git refused.
    #[error("git {command} failed: {said}")]
    Refused {
        /// Git's command.
        command: String,
        /// What git said.
        said: String,
    },
    /// Git named a commit by something that is no commit's name.
    #[error(transparent)]
    Commit(#[from] CommitShaError),
    /// The system refused.
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl RepositoryError {
    /// Whether it comes to the same however often it is tried: something that the comparison is
    /// made from does not fit, and it is not the machine that failed.
    pub const fn is_lasting(&self) -> bool {
        match self {
            Self::Shallow
            | Self::Partial
            | Self::NoCommit(_)
            | Self::Submodule { .. }
            | Self::KeptOutside { .. }
            | Self::NotLaid(NotLaid::Unfit { .. })
            | Self::NotCopied(
                CopyError::Refused(_)
                | CopyError::Many(_)
                | CopyError::Large(_)
                | CopyError::OutOfTime,
            ) => true,
            Self::NotLaid(NotLaid::Unread { .. } | NotLaid::Unwritten { .. })
            | Self::NotCopied(CopyError::Unanswered | CopyError::Unnoted(_) | CopyError::Stopped)
            | Self::NoPlace { .. }
            | Self::Refused { .. }
            | Self::Commit(_)
            | Self::Io(_) => false,
        }
    }
}

/// The files by which a project says which server its work is on.
#[derive(Debug, Clone, Copy)]
pub struct ProjectFile<'a> {
    /// All names that such a file goes by, the one that is written first.
    pub names: &'a [&'a str],
    /// What stands in the one that an attempt finds.
    pub text: &'a str,
}

/// What an attempt begins with.
#[derive(Debug, Clone, Copy)]
pub struct Beginning<'a> {
    /// The commit that its work goes on from.
    pub at: &'a CommitSha,
    /// The folders whose files are laid over it, each over those before.
    pub folders: &'a [&'a Path],
    /// What takes the place of the files that would lead it to the project's own server.
    pub project: ProjectFile<'a>,
}

/// The repository that tasks are taken from.
#[derive(Debug, Clone)]
pub struct TaskSource {
    checkout: PathBuf,
    object_format: String,
}

impl TaskSource {
    /// The repository of `checkout`.
    ///
    /// # Errors
    /// [`RepositoryError`] when it does not hold all of its history and files.
    pub fn of(checkout: &Path) -> Result<Self, RepositoryError> {
        if git(checkout, ["rev-parse", "--is-shallow-repository"])? == "true" {
            return Err(RepositoryError::Shallow);
        }
        let promises = r"^(remote\..*\.promisor|extensions\.partialclone)$";
        let promises = git_in(checkout)
            .args(["config", "--get-regexp", promises])
            .output()?;
        if promises.status.success() {
            return Err(RepositoryError::Partial);
        }
        Ok(Self {
            checkout: checkout.to_owned(),
            object_format: git(checkout, ["rev-parse", "--show-object-format"])?,
        })
    }

    /// The checkout it was found by.
    pub(super) fn checkout(&self) -> &Path {
        &self.checkout
    }

    /// Whether the commit `earlier` is one of those that `later` goes on from.
    pub(super) fn is_before(
        &self,
        earlier: &CommitSha,
        later: &CommitSha,
    ) -> Result<bool, RepositoryError> {
        let look = [
            "merge-base",
            "--is-ancestor",
            earlier.as_str(),
            later.as_str(),
        ];
        let look = git_in(&self.checkout).args(look).output()?;
        Ok(earlier != later && look.status.success())
    }

    /// Whether the repository itself holds every file of the commit `at`.
    ///
    /// # Errors
    /// [`RepositoryError`] naming what it does not hold.
    pub fn holds(&self, at: &CommitSha) -> Result<(), RepositoryError> {
        let commit = format!("{at}^{{commit}}");
        let look = git_in(&self.checkout)
            .args(["cat-file", "-e", &commit])
            .output()?;
        if !look.status.success() {
            return Err(RepositoryError::NoCommit(at.clone()));
        }
        let listed = git(&self.checkout, ["ls-tree", "-r", "-z", at.as_str()])?;
        let mut entries = listed
            .split('\0')
            .filter_map(|entry| entry.split_once('\t'));
        if let Some((_, path)) = entries.find(|(what, _)| what.starts_with("160000 ")) {
            return Err(RepositoryError::Submodule {
                at: at.clone(),
                path: path.to_owned(),
            });
        }
        match self.kept_outside(at)? {
            Some(path) => Err(RepositoryError::KeptOutside {
                at: at.clone(),
                path,
            }),
            None => Ok(()),
        }
    }

    /// The first file of the commit `at` that says where its text lies, and does not hold it.
    fn kept_outside(&self, at: &CommitSha) -> Result<Option<String>, RepositoryError> {
        const POINTER: &str = "version https://git-lfs.github.com/spec/v1\noid sha256:";
        let mut search = git_in(&self.checkout);
        search.args(["grep", "--files-with-matches", "--null", "--text"]);
        search.args(["--no-recurse-submodules", "--fixed-strings", "-e"]);
        search.args(["version https://git-lfs.github.com/spec/v1", at.as_str()]);
        let found = search.output()?;
        // Git grep answers 1 when it finds nothing.
        if found.status.code() == Some(1) {
            return Ok(None);
        }
        let found = answered("grep", found)?;
        let commit = format!("{at}:");
        for file in found.split('\0').filter(|file| !file.is_empty()) {
            if git(&self.checkout, ["cat-file", "blob", file])?.starts_with(POINTER) {
                let path = file.strip_prefix(&commit).unwrap_or(file);
                return Ok(Some(path.to_owned()));
            }
        }
        Ok(None)
    }

    /// Makes the repository of an attempt at `place`, where nothing may stand yet, and answers the
    /// commit that its work goes on from.
    ///
    /// # Errors
    /// [`RepositoryError`]. What was made till then stays.
    pub fn begin(
        &self,
        place: &Path,
        beginning: &Beginning<'_>,
    ) -> Result<CommitSha, RepositoryError> {
        self.make(place, &self.checkout, beginning.at, None)?;
        for who in ["user", "author", "committer"] {
            git(place, ["config", &format!("{who}.name"), NAME])?;
            git(place, ["config", &format!("{who}.email"), EMAIL])?;
        }
        git(place, ["config", "commit.gpgSign", "false"])?;
        for folder in beginning.folders {
            lay_over(place, folder)?;
        }
        // The project can ignore what is laid there, and it is to be a part of the commit.
        git(place, ["add", "--all", "--force"])?;
        lead_nowhere(place, beginning.project)?;
        let mut commit = git_in(place);
        commit
            .args(["-c", "i18n.commitEncoding=UTF-8", "commit", "--quiet"])
            .args(["--allow-empty", "--no-verify", "--no-gpg-sign"])
            .args(["--cleanup=verbatim", "-m", "What the work begins with"])
            .env("GIT_AUTHOR_NAME", NAME)
            .env("GIT_AUTHOR_EMAIL", EMAIL)
            .env("GIT_AUTHOR_DATE", DATE)
            .env("GIT_COMMITTER_NAME", NAME)
            .env("GIT_COMMITTER_EMAIL", EMAIL)
            .env("GIT_COMMITTER_DATE", DATE);
        answered("commit", commit.output()?)?;
        let made = git(place, ["rev-parse", "HEAD"])?;
        Ok(CommitSha::parse_full(&made)?)
    }

    /// Makes a repository at `place`, where nothing may stand yet, with the work that `attempt`
    /// ended at the commit `done`, and with nothing else of the attempt's own repository: an agent
    /// can have changed its settings. The commit `before` is there too, whatever became of the
    /// history.
    ///
    /// # Errors
    /// [`RepositoryError`]. What was made till then stays.
    pub fn take_over(
        &self,
        place: &Path,
        attempt: &Path,
        before: &CommitSha,
        done: &CommitSha,
    ) -> Result<(), RepositoryError> {
        self.make(place, attempt, done, Some(before))
    }

    /// Makes a repository at `place` whose one branch is at `commit` of the repository of `from`.
    /// It gets no tag, no note, no other branch, no remote and none of the other's settings. The
    /// commit `beside` comes along when there is one, and no branch leads to it.
    fn make(
        &self,
        place: &Path,
        from: &Path,
        commit: &CommitSha,
        beside: Option<&CommitSha>,
    ) -> Result<(), RepositoryError> {
        self.make_empty(place, &[])?;
        // Git takes the commits from this side: in `from` it would work by the settings there,
        // which an agent can have changed so that they lead elsewhere.
        let mut fetch = git_in(place);
        fetch
            // The log of the branch would name the place that it came from.
            .args(["-c", "core.logAllRefUpdates=false"])
            // Any commit can be asked for by its name, and not only what a branch is at.
            .args(["-c", "protocol.version=2"])
            .args(["-c", "protocol.file.allow=always"])
            .args(["-c", "fetch.fsckObjects=false"])
            .args(["fetch", "--quiet", "--no-tags", "--no-prune"])
            .args(["--no-recurse-submodules", "--no-write-fetch-head", "--"])
            .arg(from)
            .arg(format!("{commit}:refs/heads/{BRANCH}"))
            .args(beside.map(CommitSha::as_str));
        answered("fetch", fetch.output()?)?;
        git(place, ["checkout", "--quiet", BRANCH]).map(drop)
    }

    /// Makes a repository without a commit at `place`, where nothing may stand yet, `also` with
    /// these options of git's.
    fn make_empty(&self, place: &Path, also: &[&str]) -> Result<(), RepositoryError> {
        fs::create_dir(place).map_err(|error| RepositoryError::NoPlace {
            at: place.to_owned(),
            error,
        })?;
        let format = format!("--object-format={}", self.object_format);
        let branch = format!("--initial-branch={UNBORN}");
        let init = ["init", "--quiet", "--template=", &format, &branch];
        git(place, init.iter().chain(also)).map(drop)
    }

    /// Writes what the work changed that went on from the commit `before` and ended at `done`, both
    /// of them in the repository of the `attempt`, as a patch to the file `to`, which only its
    /// owner can read.
    ///
    /// # Errors
    /// [`RepositoryError`].
    pub fn write_patch(
        &self,
        attempt: &Path,
        before: &CommitSha,
        done: &CommitSha,
        to: &Path,
    ) -> Result<(), RepositoryError> {
        let written = private_record(to)?;
        let apart = to.with_extension("git");
        let drawn = self.make_empty(&apart, &["--bare"]).and_then(|()| {
            // Git knows of the attempt's repository only what it holds, and of the person nothing:
            // the settings of both change how a patch looks, and whether it can be applied.
            let mut diff = git_in(&apart);
            diff.env("GIT_DIR", &apart)
                .env("GIT_OBJECT_DIRECTORY", attempt.join(".git/objects"))
                .env("GIT_ATTR_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .args(["-c", "core.attributesFile=/dev/null"])
                .args(["diff", "--binary", "--full-index", "--no-color"])
                .args(["--no-ext-diff", "--no-textconv"])
                .args(["--no-renames", before.as_str(), done.as_str(), "--"])
                .stdout(written);
            answered("diff", diff.output()?).map(drop)
        });
        let removed = fs::remove_dir_all(&apart);
        drawn.and(removed.map_err(RepositoryError::Io))
    }

    /// Brings the files at `paths`, which git does not keep, from the checkout to the repository at
    /// `place`, with what the checkout alone has git ignore. Those of the `project` stay behind.
    ///
    /// # Errors
    /// [`RepositoryError`] when it did not get every file.
    pub fn bring_copied(
        &self,
        place: &Path,
        paths: &CopiedPaths,
        project: ProjectFile<'_>,
        time: Duration,
        stop: &AtomicBool,
    ) -> Result<(), RepositoryError> {
        let own = [
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "info/exclude",
        ];
        let (ignored, place_of_it) = (git(&self.checkout, own)?, git(place, own)?);
        match fs::read(ignored) {
            Ok(ignored) => {
                let at = Path::new(&place_of_it);
                fs::create_dir_all(at.parent().unwrap_or(at))?;
                fs::write(at, ignored)?;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let trees = Trees::new(&self.checkout, place);
        trees.copy_into(place, paths, Unfit::StopsAll, time, stop)?;
        remove_all(place, project)
    }
}

/// Puts the file of `project` at the top of the tree in place of every other that stands somewhere
/// in it: the nearest one governs, and one of the project's own leads to its real server.
pub(super) fn lead_nowhere(place: &Path, project: ProjectFile<'_>) -> Result<(), RepositoryError> {
    let remove = ["rm", "-r", "--quiet", "--force", "--ignore-unmatch", "--"];
    let own = named_by(project);
    git(place, remove.map(str::to_owned).into_iter().chain(own))?;
    remove_all(place, project)?;
    if let Some(name) = project.names.first() {
        let at = place.join(name);
        make_way(&at)?;
        fs::write(at, project.text)?;
        git(place, ["add", "--force", "--", name])?;
    }
    Ok(())
}

/// Removes the files of `project` that git does not keep from everywhere in the tree at `place`.
fn remove_all(place: &Path, project: ProjectFile<'_>) -> Result<(), RepositoryError> {
    let clean = ["clean", "--quiet", "-ffdx", "--"].map(str::to_owned);
    git(place, clean.into_iter().chain(named_by(project))).map(drop)
}

/// The files of `project` wherever they stand in a tree, as git is told of them.
fn named_by(project: ProjectFile<'_>) -> impl Iterator<Item = String> {
    let names = project.names.iter();
    names.map(|name| format!(":(top,glob)**/{name}"))
}
