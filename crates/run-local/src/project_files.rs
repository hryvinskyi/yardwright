//! What a project consists of, by the files in its folder as they are now. Nothing of it is run and nothing
//! is changed.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read as _};
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use yw_discovery::{Bounds, Files, Found, NotRead, Project, Told};
use yw_domain::run::commands::NamedCommand;
use yw_domain::run::story::{plain_line, seen_text};
use yw_supervise::{CaptureError, NEVER, capture_into};

use crate::trees::{by_entry, git_command, opened_in};

/// The most names that a look goes by.
const MOST_NAMES: usize = 200_000;

/// The most files that it opens.
const MOST_FILES: usize = 2000;

/// The longest file that it reads, in bytes.
const LONGEST_FILE: u64 = 1024 * 1024;

/// The most that it reads from all files, in bytes.
const MOST_BYTES: u64 = 32 * 1024 * 1024;

/// How git lists a repository inside another one.
const SUBMODULE: &[u8] = b"160000 ";

/// Folders that are not looked into where git does not say what to leave out.
const LEFT_OUT: [&str; 3] = ["node_modules", "target", "vendor"];

/// Why a project could not be looked at.
#[derive(Debug, thiserror::Error)]
pub enum NoLook {
    #[error("the names of its files were not there in time")]
    OutOfTime,
    /// With what git said.
    #[error("git did not name its files: {0}")]
    Git(String),
    #[error("its folder could not be read: {0}")]
    Folder(#[from] io::Error),
}

/// What a look at a project finds.
#[derive(Debug)]
pub struct ProjectLook {
    pub found: Found,
    /// How many files it went by.
    pub files: usize,
    /// How many files it left out, because there were too many or their names are no text.
    pub left_out: usize,
    /// The folders of other repositories in this one, which it did not look into.
    pub repositories: Vec<String>,
    /// The other readers that told of the project.
    pub told_by: Vec<String>,
}

/// The files of a project, by their names.
#[derive(Debug)]
pub struct ProjectFiles {
    top: PathBuf,
    is_repository: bool,
    names: Names,
}

impl ProjectFiles {
    /// Those in the folder `top`, which is the top of a work tree of git when it `is_repository`: the files
    /// that git tracks, and new ones that git does not ignore.
    ///
    /// # Errors
    /// [`NoLook`] when they are not known by the `deadline`.
    pub fn of(top: &Path, is_repository: bool, deadline: Instant) -> Result<Self, NoLook> {
        let mut names = Names::default();
        if is_repository {
            names.of_git(top, deadline)?;
        } else {
            names.of_folder(top, deadline)?;
        }
        Ok(Self {
            top: top.to_owned(),
            is_repository,
            names,
        })
    }

    /// The folder that they are named from.
    pub fn top(&self) -> &Path {
        &self.top
    }

    /// Whether they are those of a work tree of git.
    pub const fn is_repository(&self) -> bool {
        self.is_repository
    }

    /// Their names.
    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.names.files.iter().map(String::as_str)
    }

    /// Looks at what they say of the project, beside what other readers `told` of it. No file is opened after
    /// the `deadline`.
    pub fn look(self, told: &[Told], deadline: Instant) -> ProjectLook {
        let files = OnDisk {
            top: &self.top,
            deadline,
            opened: Cell::new(0),
            read: Cell::new(0),
        };
        let project = Project {
            files: &files,
            is_seen_whole: &|text| seen_text(text) == text,
            bounds: Bounds {
                command_bytes: NamedCommand::MAX_COMMAND_BYTES,
                name_chars: NamedCommand::MAX_NAME_CHARS,
            },
            told,
        };
        let files = self.names.files.len();
        let mut found = yw_discovery::look(self.names.files, &project);
        found.not_looked_at.files.extend(self.names.closed);
        ProjectLook {
            found,
            files,
            left_out: self.names.left_out,
            repositories: self.names.repositories.into_iter().collect(),
            told_by: told.iter().map(|one| one.by.clone()).collect(),
        }
    }
}

/// The names of the files of a project, from its top.
#[derive(Debug, Default)]
struct Names {
    files: BTreeSet<String>,
    left_out: usize,
    repositories: BTreeSet<String>,
    /// The folders that could not be read, and why.
    closed: Vec<(String, NotRead)>,
}

impl Names {
    fn of_git(&mut self, top: &Path, deadline: Instant) -> Result<(), NoLook> {
        let listed = |arguments: &[&str]| {
            let mut git = git_command(top);
            git.args(["ls-files", "-z"])
                .args(arguments)
                // A setting of the repository can name another folder.
                .env("GIT_WORK_TREE", top)
                .env("GIT_NO_LAZY_FETCH", "1");
            git
        };
        each(listed(&["--stage"]), deadline, |line| {
            let mut parts = line.splitn(2, |byte| *byte == b'\t');
            let is_repository = parts
                .next()
                .is_some_and(|about| about.starts_with(SUBMODULE));
            self.take(parts.next().unwrap_or_default(), is_repository);
        })?;
        each(
            listed(&["--others", "--exclude-standard"]),
            deadline,
            |name| {
                // Git names the folder alone when it is a repository.
                let repository = name.strip_suffix(b"/");
                self.take(repository.unwrap_or(name), repository.is_some());
            },
        )?;
        each(listed(&["--deleted"]), deadline, |name| {
            if let Ok(name) = str::from_utf8(name) {
                self.files.remove(name);
            }
        })
    }

    fn of_folder(&mut self, top: &Path, deadline: Instant) -> Result<(), NoLook> {
        let mut folders = vec![PathBuf::new()];
        // One is opened after another, because a process can have only so many open.
        while let Some(folder) = folders.pop() {
            let entries = match fs::read_dir(top.join(&folder)) {
                Ok(entries) => entries,
                Err(error) if folder.as_os_str().is_empty() => return Err(error.into()),
                Err(error) => {
                    let folder = folder.to_string_lossy().into_owned();
                    let why = NotRead::Failed(error.to_string());
                    self.closed.push((folder, why));
                    continue;
                }
            };
            for entry in entries {
                if Instant::now() > deadline {
                    return Err(NoLook::OutOfTime);
                }
                let entry = entry?;
                let kind = entry.file_type()?;
                let path = folder.join(entry.file_name());
                if kind.is_file() {
                    self.take(path.as_os_str().as_bytes(), false);
                } else if kind.is_dir() && !is_left_out(&entry.file_name()) {
                    folders.push(path);
                }
            }
        }
        Ok(())
    }

    fn take(&mut self, name: &[u8], is_repository: bool) {
        match str::from_utf8(name) {
            Ok(name) if is_repository => {
                self.repositories.insert(name.to_owned());
            }
            Ok(name) if self.files.len() < MOST_NAMES => {
                self.files.insert(name.to_owned());
            }
            Ok(_) | Err(_) => self.left_out += 1,
        }
    }
}

fn is_left_out(folder: &OsStr) -> bool {
    folder.as_bytes().starts_with(b".") || LEFT_OUT.iter().any(|name| folder == *name)
}

/// Has `take` what `git` prints, entry by entry.
fn each(git: Command, deadline: Instant, mut take: impl FnMut(&[u8]) + Send) -> Result<(), NoLook> {
    let take = by_entry(|entry| {
        take(entry);
        Ok(())
    });
    let ended = capture_into(git, None, deadline, &NEVER, take).map_err(|failure| failure.error);
    match ended {
        Ok((status, _)) if status.success() => Ok(()),
        Ok((_, said)) => Err(NoLook::Git(plain_line(&String::from_utf8_lossy(&said)))),
        Err(CaptureError::OutOfTime) => Err(NoLook::OutOfTime),
        Err(error) => Err(NoLook::Git(error.to_string())),
    }
}

/// The files of a project on the disk.
struct OnDisk<'a> {
    top: &'a Path,
    deadline: Instant,
    /// How many files were opened.
    opened: Cell<usize>,
    /// How many bytes were read.
    read: Cell<u64>,
}

impl Files for OnDisk<'_> {
    fn read(&self, name: &str) -> Result<String, NotRead> {
        if Instant::now() > self.deadline {
            return Err(NotRead::OutOfTime);
        }
        if self.opened.get() >= MOST_FILES || self.read.get() >= MOST_BYTES {
            return Err(NotRead::Enough);
        }
        self.opened.set(self.opened.get() + 1);
        let failed = |error: io::Error| NotRead::Failed(error.to_string());
        let file = opened_in(self.top, Path::new(name)).map_err(failed)?;
        let mut file = file.ok_or(NotRead::NotOrdinary)?.take(LONGEST_FILE + 1);
        let mut text = Vec::new();
        let read = file.read_to_end(&mut text).map_err(failed)?;
        let read = u64::try_from(read).unwrap_or(u64::MAX);
        self.read.set(self.read.get().saturating_add(read));
        if read > LONGEST_FILE {
            return Err(NotRead::TooLong(LONGEST_FILE));
        }
        String::from_utf8(text).map_err(|_| NotRead::NotText)
    }
}
