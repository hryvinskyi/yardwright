//! How git is run for the trees: what it never does by itself, what is said of a refusal, and how long
//! a command that can wait for the remote is waited for.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use yw_domain::commit::CommitSha;
use yw_supervise::{CaptureError, NEVER, capture};

use super::{TreeError, Trees};

impl Trees {
    pub(super) fn git_remote<A: AsRef<OsStr>>(
        &self,
        dir: &Path,
        operation: &'static str,
        arguments: impl IntoIterator<Item = A>,
    ) -> Result<String, TreeError> {
        let mut command = git_command(dir);
        command.args(arguments);
        let output = self.within_budget(command, operation)?;
        if !output.status.success() {
            return Err(TreeError::Refused {
                command: operation.to_owned(),
                said: "the remote operation did not succeed".to_owned(),
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_owned())
    }

    /// Runs `command`, which can wait for the remote, until the run's time is up or it is stopped.
    pub(super) fn within_budget(
        &self,
        command: Command,
        operation: &'static str,
    ) -> Result<Output, TreeError> {
        let (deadline, stop) = self.budget.as_ref().map_or_else(
            || (Instant::now() + Duration::from_secs(120), &NEVER),
            |(deadline, stop)| (*deadline, stop.as_ref()),
        );
        capture(command, None, deadline, stop).map_err(|failure| match failure.error {
            CaptureError::Io(error) => TreeError::NotRun(error),
            CaptureError::OutOfTime => TreeError::RemoteOutOfTime,
            CaptureError::Stopped => TreeError::RemoteStopped,
            CaptureError::TooLarge => TreeError::Refused {
                command: operation.to_owned(),
                said: "the remote operation exceeded its output limit".to_owned(),
            },
        })
    }
}

/// What git prints for `arguments` in `dir`, without the line's end.
pub(super) fn git<A: AsRef<OsStr>>(
    dir: &Path,
    arguments: impl IntoIterator<Item = A>,
) -> Result<String, TreeError> {
    let arguments: Vec<A> = arguments.into_iter().collect();
    let output = run(dir, &arguments)?;
    let command = arguments
        .iter()
        .map(|argument| argument.as_ref().to_string_lossy())
        .find(|argument| !argument.starts_with('-') && !argument.contains('='))
        .unwrap_or_default();
    let said = answered(&command, output)?;
    Ok(String::from_utf8_lossy(&said).trim_end().to_owned())
}

/// The git directory that all worktrees of the repository of `dir` share.
pub(super) fn common_dir(dir: &Path) -> Result<PathBuf, TreeError> {
    let ask = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
    git(dir, ask).map(PathBuf::from)
}

/// What git printed for its `command`.
pub(super) fn answered(command: &str, output: Output) -> Result<Vec<u8>, TreeError> {
    if output.status.success() {
        return Ok(output.stdout);
    }
    Err(TreeError::Refused {
        command: command.to_owned(),
        said: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
    })
}

/// Runs git in `dir`, asking nobody anything.
pub(super) fn run<A: AsRef<OsStr>>(
    dir: &Path,
    arguments: impl IntoIterator<Item = A>,
) -> io::Result<Output> {
    git_command(dir)
        .args(arguments)
        .stdin(Stdio::null())
        .output()
}

/// Has `take` each entry of what a command of git prints with `-z`, without the byte that ends it. The
/// output comes in pieces, which end anywhere.
pub(crate) fn by_entry(
    mut take: impl FnMut(&[u8]) -> Result<(), CaptureError> + Send,
) -> impl FnMut(&[u8]) -> Result<(), CaptureError> + Send {
    let mut entry = Vec::new();
    move |bytes| {
        for piece in bytes.split_inclusive(|byte| *byte == 0) {
            match piece.split_last() {
                Some((0, end)) => {
                    entry.extend_from_slice(end);
                    take(&entry)?;
                    entry.clear();
                }
                Some(_) | None => entry.extend_from_slice(piece),
            }
        }
        Ok(())
    }
}

/// Whether the repository of `dir` has `commit`.
pub(super) fn has_commit(dir: &Path, commit: &CommitSha) -> io::Result<bool> {
    let look = ["cat-file", "-e", &format!("{commit}^{{commit}}")];
    Ok(run(dir, look)?.status.success())
}

/// Whether `commit` is `head` or one of those before it. One that the repository of `dir` does not have
/// is neither.
pub(super) fn is_within(dir: &Path, commit: &CommitSha, head: &CommitSha) -> io::Result<bool> {
    let look = [
        "merge-base",
        "--is-ancestor",
        commit.as_str(),
        head.as_str(),
    ];
    Ok(run(dir, look)?.status.success())
}

/// Whether the repository of `dir` has the `setting` on.
pub(super) fn is_set(dir: &Path, setting: &str) -> io::Result<bool> {
    let set = run(dir, ["config", "--type=bool", "--get", setting])?;
    Ok(set.stdout.starts_with(b"true"))
}

/// What of the caller's environment has git work with another repository than the one of the directory
/// that it is given. Git sets it for a hook, and a hook can have started yw.
const LEADS_ELSEWHERE: [&str; 12] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_DIR",
    "GIT_GRAFT_FILE",
    "GIT_INDEX_FILE",
    "GIT_NAMESPACE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_PREFIX",
    "GIT_QUARANTINE_PATH",
    "GIT_REPLACE_REF_BASE",
    "GIT_SHALLOW_FILE",
    "GIT_WORK_TREE",
];

/// What of the caller's environment has git take a pattern of paths for another one than was meant. An
/// option of the git command that started yw is handed down so.
const CHANGES_PATTERNS: [&str; 4] = [
    "GIT_GLOB_PATHSPECS",
    "GIT_ICASE_PATHSPECS",
    "GIT_LITERAL_PATHSPECS",
    "GIT_NOGLOB_PATHSPECS",
];

/// Git in `dir`, which asks nobody anything. It starts no upkeep of its own behind a fetch, a commit
/// or a rebase: that would clear away the record of a worktree that is still being added. No hook
/// runs unless the command names where its hooks are: a repository may keep them among the files of
/// the tree, where an agent writes, and git runs one for as little as a look at the tree.
///
/// An agent can change the settings of the repository as well. So none of them names a program that tells
/// git which files were changed, or has git go by less than the system says of when a file was changed. What
/// says how a file is turned into what is committed (filters, line ends, encodings), whether its mode counts
/// and whether a file can stand for a link is believed, since work can be right only with it.
pub(crate) fn git_command(dir: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .args(["-c", "maintenance.auto=false", "-c", "gc.auto=0"])
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(["-c", "core.fsmonitor=false", "-c", "core.ignoreStat=false"])
        .args(["-c", "core.trustctime=true", "-c", "core.checkStat=default"])
        .arg("-C")
        .arg(dir)
        .env("GIT_TERMINAL_PROMPT", "0");
    for variable in LEADS_ELSEWHERE.into_iter().chain(CHANGES_PATTERNS) {
        command.env_remove(variable);
    }
    command
}

/// [`git_command`] for what a commit itself holds, whatever the repository has in its place, and without
/// going to a remote for what a partial clone lacks.
pub(crate) fn git_as_committed(dir: &Path) -> Command {
    let mut command = git_command(dir);
    command
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_NO_LAZY_FETCH", "1");
    command
}
