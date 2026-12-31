//! The work of a case, as a commit in a repository of its own.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use tempfile::{Builder, TempDir};

/// The first second of 2026. Each commit has a date that is told from it.
const FIRST: u64 = 1_767_225_600;

/// What git is told beside its command. Nothing of a person's own settings is read, which could sign the
/// commit, run hooks or write other files than the case has.
const ENVIRONMENT: [(&str, &str); 8] = [
    ("GIT_CONFIG_NOSYSTEM", "1"),
    ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ("GIT_TERMINAL_PROMPT", "0"),
    ("GIT_AUTHOR_NAME", "Case"),
    ("GIT_AUTHOR_EMAIL", "case@example.com"),
    ("GIT_COMMITTER_NAME", "Case"),
    ("GIT_COMMITTER_EMAIL", "case@example.com"),
    ("LC_ALL", "C"),
];

/// A repository that is gone with this.
pub(crate) struct Repository {
    place: TempDir,
    tree: PathBuf,
    path: Option<OsString>,
    commit: String,
    /// The names of its files as a check is told them, each ended by a byte of zero.
    names: Vec<u8>,
}

impl Repository {
    /// The `files` as a commit, by the git that is found in this `path`. Each one is a commit that never was
    /// before, in a folder of its own, whatever is in it: an extension may keep something of those it judged.
    pub(crate) fn of(
        files: &BTreeMap<String, String>,
        turn: u64,
        path: Option<OsString>,
    ) -> io::Result<Self> {
        let place = Builder::new().prefix("yw-extension-case-").tempdir()?;
        // A check is told whole paths without links.
        let tree = place.path().canonicalize()?.join("work");
        fs::create_dir(&tree)?;
        for (name, text) in files {
            let file = tree.join(name);
            if let Some(folder) = file.parent() {
                fs::create_dir_all(folder)?;
            }
            // Two names can be one file on a disk that does not tell their letters apart.
            let mut file = File::create_new(&file).map_err(|error| named(name, &error))?;
            file.write_all(text.as_bytes())?;
        }
        let mut made = Self {
            place,
            tree,
            path,
            commit: String::new(),
            names: Vec::new(),
        };
        let date = format!("{} +0000", FIRST + turn);
        let message = format!("The case in {}", made.place.path().display());
        made.git(&["init", "--quiet", "--template=", "--initial-branch=main"])?;
        made.git(&["add", "--all", "--force"])?;
        made.answered(
            made.command(&["commit", "--quiet", "--allow-empty", "--message", &message])
                .env("GIT_AUTHOR_DATE", &date)
                .env("GIT_COMMITTER_DATE", &date),
        )?;
        made.commit = made.head()?;
        made.names = made.git(&["ls-tree", "-r", "-z", "--full-tree", "--name-only", "HEAD"])?;
        Ok(made)
    }

    /// Its folder, by the whole path without links.
    pub(crate) fn tree(&self) -> &Path {
        &self.tree
    }

    pub(crate) fn commit(&self) -> &str {
        &self.commit
    }

    pub(crate) fn names(&self) -> &[u8] {
        &self.names
    }

    /// A new folder beside the tree for the files of a call.
    pub(crate) fn beside(&self) -> io::Result<TempDir> {
        let folder = self.tree.parent().unwrap_or_else(|| self.place.path());
        Builder::new().prefix("call-").tempdir_in(folder)
    }

    /// Whether the tree is as it was made. A git that cannot say so any more was led astray by a change.
    pub(crate) fn is_unchanged(&self) -> bool {
        let changed = self.git(&[
            "status",
            "--porcelain",
            "-z",
            "--untracked-files=all",
            "--ignored",
        ]);
        changed.is_ok_and(|changed| changed.is_empty())
            && self.head().is_ok_and(|head| head == self.commit)
    }

    fn head(&self) -> io::Result<String> {
        let head = self.git(&["rev-parse", "HEAD"])?;
        Ok(String::from_utf8_lossy(&head).trim_end().to_owned())
    }

    fn git(&self, arguments: &[&str]) -> io::Result<Vec<u8>> {
        self.answered(&mut self.command(arguments))
    }

    fn command(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new("git");
        command
            .env_clear()
            .envs(self.path.iter().map(|path| ("PATH", path)))
            .envs(ENVIRONMENT)
            // Neither goes on by itself after git has ended.
            .args(["-c", "gc.auto=0", "-c", "maintenance.auto=false"])
            .args(arguments)
            .current_dir(&self.tree)
            .stdin(Stdio::null());
        command
    }

    fn answered(&self, command: &mut Command) -> io::Result<Vec<u8>> {
        let output = command.output().map_err(|error| {
            io::Error::new(error.kind(), format!("git could not be run: {error}"))
        })?;
        if output.status.success() {
            return Ok(output.stdout);
        }
        let said = String::from_utf8_lossy(&output.stderr);
        let said = said.lines().next().unwrap_or("it gives no reason");
        Err(io::Error::other(format!("git refused it: {said}")))
    }
}

fn named(name: &str, error: &io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("the file '{name}': {error}"))
}
