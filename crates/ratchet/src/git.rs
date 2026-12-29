//! What git and the disk hold of a change.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use super::RatchetError;

/// The mode of a symbolic link, whose content is the name of another file.
const LINK: &str = "120000";
/// The mode of a commit of another repository.
const SUBMODULE: &str = "160000";

/// A checkout.
pub struct Repo {
    root: PathBuf,
}

impl Repo {
    /// The one that `place` is in.
    ///
    /// # Errors
    /// [`RatchetError`] when it is in none, or git cannot be run.
    pub fn of(place: &Path) -> Result<Self, RatchetError> {
        let root = line(answer(place, &["rev-parse", "--show-toplevel"])?)?;
        Ok(Self { root: root.into() })
    }

    /// The commit where the change left `base`.
    ///
    /// # Errors
    /// [`RatchetError`] when `base` names no commit, or none that both come from is here.
    pub fn start_of_change(&self, base: &str) -> Result<String, RatchetError> {
        let commit = format!("{base}^{{commit}}");
        let asked = ["rev-parse", "--verify", "--end-of-options", &commit];
        let commit = answer(&self.root, &asked)
            .map_err(|error| refused_as(error, RatchetError::NoCommit(base.to_owned())))?;
        let commit = line(commit)?;
        let start = answer(&self.root, &["merge-base", &commit, "HEAD"])
            .map_err(|error| refused_as(error, RatchetError::NothingInCommon(base.to_owned())))?;
        line(start)
    }

    /// The files that are not as they were in `commit`, committed since or not, each with the object
    /// that held it there: `None` for one that is new, or was no file of its own. A file git ignores is
    /// not among them.
    ///
    /// # Errors
    /// [`RatchetError`] when git cannot say.
    pub fn changed_since(
        &self,
        commit: &str,
    ) -> Result<BTreeMap<String, Option<String>>, RatchetError> {
        let mut changed = BTreeMap::new();
        let compared = answer(
            &self.root,
            &[
                "diff",
                "--raw",
                "-z",
                "--no-abbrev",
                "--no-renames",
                "--no-relative",
                "--no-ext-diff",
                "--ignore-submodules=all",
                commit,
                "--",
            ],
        )?;
        let mut fields = fields(&compared);
        while let (Some(row), Some(file)) = (fields.next(), fields.next()) {
            let row = std::str::from_utf8(row).map_err(|_| RatchetError::Answer)?;
            let [mode, _, object, ..] = row.split(' ').collect::<Vec<_>>()[..] else {
                return Err(RatchetError::Answer);
            };
            let mode = mode.trim_start_matches(':');
            let was_file = ![LINK, SUBMODULE].contains(&mode) && object.contains(|c| c != '0');
            let before = changed.entry(name(file)?).or_insert(None);
            if was_file {
                *before = Some(object.to_owned());
            }
        }
        let untracked = ["ls-files", "-z", "--others", "--exclude-standard"];
        for file in self::fields(&answer(&self.root, &untracked)?) {
            changed.entry(name(file)?).or_insert(None);
        }
        Ok(changed)
    }

    /// What `file` holds now; `None` where there is no file of its own by that name.
    ///
    /// # Errors
    /// [`RatchetError::File`] when it cannot be read.
    pub fn content(&self, file: &str) -> Result<Option<Vec<u8>>, RatchetError> {
        let path = self.root.join(file);
        let is_file = match fs::symlink_metadata(&path) {
            Ok(standing) => standing.is_file(),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                false
            }
            Err(error) => return Err(RatchetError::File { path, error }),
        };
        if !is_file {
            return Ok(None);
        }
        fs::read(&path)
            .map(Some)
            .map_err(|error| RatchetError::File { path, error })
    }

    /// What reads the objects of the repository.
    ///
    /// # Errors
    /// [`RatchetError::NotRun`] when git cannot be run.
    pub fn blobs(&self) -> Result<Blobs, RatchetError> {
        let mut reader = git(&self.root)
            .args(["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(RatchetError::NotRun)?;
        let asked = reader.stdin.take().ok_or(RatchetError::Answer)?;
        let told = reader.stdout.take().ok_or(RatchetError::Answer)?;
        Ok(Blobs {
            reader,
            asked,
            told: BufReader::new(told),
        })
    }
}

/// A git that answers with the content of one object after another.
pub struct Blobs {
    reader: Child,
    asked: ChildStdin,
    told: BufReader<ChildStdout>,
}

impl Blobs {
    /// What `object` holds; `None` for none.
    ///
    /// # Errors
    /// [`RatchetError::Answer`] when git has no such object.
    pub fn of(&mut self, object: Option<&str>) -> Result<Option<Vec<u8>>, RatchetError> {
        let Some(object) = object else {
            return Ok(None);
        };
        self.read(object)
            .map(Some)
            .map_err(|_| RatchetError::Answer)
    }

    fn read(&mut self, object: &str) -> io::Result<Vec<u8>> {
        writeln!(self.asked, "{object}")?;
        self.asked.flush()?;
        let mut head = String::new();
        self.told.read_line(&mut head)?;
        let size = head
            .split_whitespace()
            .nth(2)
            .and_then(|size| size.parse().ok())
            .ok_or(io::ErrorKind::InvalidData)?;
        let mut content = vec![0; size];
        self.told.read_exact(&mut content)?;
        self.told.read_exact(&mut [0])?;
        Ok(content)
    }
}

impl Drop for Blobs {
    fn drop(&mut self) {
        // Its input is still open here, so it would go on waiting for the next object.
        let _ = self.reader.kill();
        let _ = self.reader.wait();
    }
}

fn git(place: &Path) -> Command {
    let mut git = Command::new("git");
    git.arg("-C")
        .arg(place)
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false"])
        // A hook of git's has these set for the repository it runs for.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_TERMINAL_PROMPT", "0");
    git
}

fn answer(place: &Path, asked: &[&str]) -> Result<Vec<u8>, RatchetError> {
    let told = git(place)
        .args(asked)
        .output()
        .map_err(RatchetError::NotRun)?;
    if told.status.success() {
        Ok(told.stdout)
    } else {
        let said = String::from_utf8_lossy(&told.stderr);
        let said = said.trim().trim_start_matches("fatal: ");
        Err(RatchetError::Git(said.to_owned()))
    }
}

/// `error`, or `instead` when it is that git refused.
fn refused_as(error: RatchetError, instead: RatchetError) -> RatchetError {
    if matches!(error, RatchetError::Git(_)) {
        instead
    } else {
        error
    }
}

fn line(answer: Vec<u8>) -> Result<String, RatchetError> {
    let text = String::from_utf8(answer).map_err(|_| RatchetError::Answer)?;
    Ok(text.trim_end_matches(['\n', '\r']).to_owned())
}

/// The fields of an answer that ends each with a zero byte.
fn fields(answer: &[u8]) -> impl Iterator<Item = &[u8]> {
    answer
        .split(|byte| *byte == 0)
        .filter(|field| !field.is_empty())
}

fn name(file: &[u8]) -> Result<String, RatchetError> {
    std::str::from_utf8(file)
        .map(str::to_owned)
        .map_err(|_| RatchetError::Name(String::from_utf8_lossy(file).into_owned()))
}
