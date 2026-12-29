//! Git supplies the file list. Never follow a symlink, run a checkout filter or build the project.
use crate::syntax::Language;
use crate::{Error, Result, View};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

const MAX_FILE: u64 = 2 * 1024 * 1024;
const SKIP: &[&str] = &[
    "vendor",
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    "coverage",
    "__pycache__",
    "var",
];
#[derive(Debug, Clone)]
pub(crate) struct Repo {
    pub root: PathBuf,
    pub directory: PathBuf,
}

fn git(path: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(path)
        .args([
            "--no-replace-objects",
            "--no-optional-locks",
            "-c",
            "core.fsmonitor=false",
        ])
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0");
    cmd
}

fn output(path: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let result = git(path).args(args).output()?;
    if result.status.success() {
        Ok(result.stdout)
    } else {
        Err(Error::Git)
    }
}

fn one_line(path: &Path, args: &[&str]) -> Result<String> {
    let s = String::from_utf8(output(path, args)?).map_err(|_| Error::Git)?;
    let line = s.trim_end_matches(['\n', '\r']);
    if line.is_empty() || line.contains('\n') {
        return Err(Error::Git);
    }
    Ok(line.to_owned())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Source {
    Blob(String),
    File(String),
}

impl Source {
    pub fn stamp(&self) -> &str {
        match self {
            Self::Blob(id) | Self::File(id) => id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub src: Source,
    pub lang: Language,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Census {
    pub root: PathBuf,
    pub revision: String,
    pub snapshot: String,
    pub languages: BTreeMap<&'static str, usize>,
    pub excluded: usize,
    pub unsupported: usize,
    pub max_file_bytes: u64,
    pub excluded_directories: &'static [&'static str],
    #[serde(skip)]
    pub(crate) files: BTreeMap<String, Entry>,
    #[serde(skip)]
    pub(crate) unreadable: BTreeSet<String>,
}

pub(crate) fn allowed(name: &str) -> bool {
    name.len() <= 1024
        && !name.is_empty()
        && !name.contains('\\')
        && !name.contains(':')
        && !name.chars().any(char::is_control)
        && Path::new(name)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
        && name
            .split('/')
            .all(|c| !c.is_empty() && !c.starts_with('.') && !SKIP.contains(&c))
}

fn safe_file(root: &Path, rel: &str) -> Result<Option<fs::Metadata>> {
    let path = root.join(rel);
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if !meta.is_file() || meta.len() > MAX_FILE || path.canonicalize()? != path {
        return Ok(None);
    }
    Ok(Some(meta))
}

#[cfg(unix)]
fn stamp(meta: &fs::Metadata, _path: &Path) -> Result<String> {
    use std::os::unix::fs::MetadataExt;
    Ok(format!(
        "f:{}:{}:{}:{}:{}:{}:{}",
        meta.dev(),
        meta.ino(),
        meta.len(),
        meta.mtime(),
        meta.mtime_nsec(),
        meta.ctime(),
        meta.ctime_nsec()
    ))
}

#[cfg(not(unix))]
fn stamp(_meta: &fs::Metadata, path: &Path) -> Result<String> {
    let mut digest = Sha256::new();
    let mut input = File::open(path)?.take(MAX_FILE + 1);
    let mut buf = [0u8; 16384];
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        digest.update(&buf[..n]);
    }
    Ok(format!("f:{}", crate::hex(&digest.finalize())))
}

impl Repo {
    pub fn discover(dir: &Path) -> Result<Self> {
        let root =
            PathBuf::from(one_line(dir, &["rev-parse", "--show-toplevel"])?).canonicalize()?;
        let directory =
            PathBuf::from(one_line(&root, &["rev-parse", "--absolute-git-dir"])?).canonicalize()?;
        Ok(Self { root, directory })
    }

    pub fn revision(&self, spec: &str) -> Result<String> {
        one_line(
            &self.root,
            &[
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{spec}^{{commit}}"),
            ],
        )
        .map_err(|_| Error::Revision)
    }

    pub fn census(&self, view: &View) -> Result<Census> {
        let rev = match view {
            View::Revision(spec) => self.revision(spec)?,
            View::Working | View::Staged => {
                self.revision("HEAD").unwrap_or_else(|_| "unborn".into())
            }
        };
        let listing = match view {
            View::Working => output(
                &self.root,
                &[
                    "ls-files",
                    "-z",
                    "--cached",
                    "--others",
                    "--exclude-standard",
                    "--full-name",
                ],
            )?,
            View::Staged => output(&self.root, &["ls-files", "-z", "--stage", "--full-name"])?,
            View::Revision(_) => output(&self.root, &["ls-tree", "-rz", "--full-tree", &rev])?,
        };
        let mut files = BTreeMap::new();
        let mut unreadable = BTreeSet::new();
        let mut languages = BTreeMap::new();
        let (mut unsupported, mut excluded) = (0, 0);
        for raw in listing.split(|b| *b == 0).filter(|r| !r.is_empty()) {
            let Ok(line) = std::str::from_utf8(raw) else {
                excluded += 1;
                continue;
            };
            let (path, blob) = match view {
                View::Working => (line, None),
                View::Staged | View::Revision(_) => {
                    let (header, path) = line.split_once('\t').ok_or(Error::Git)?;
                    let mut fields = header.split_whitespace();
                    let mode = fields.next().ok_or(Error::Git)?;
                    let a = fields.next().ok_or(Error::Git)?;
                    let b = fields.next().ok_or(Error::Git)?;
                    if !mode.starts_with("100") {
                        unreadable.insert(path.to_owned());
                        excluded += 1;
                        continue;
                    }
                    let id = if matches!(view, View::Staged) {
                        if b != "0" {
                            return Err(Error::Unmerged);
                        }
                        a
                    } else {
                        b
                    };
                    (path, Some(id))
                }
            };
            if !allowed(path) {
                excluded += 1;
                continue;
            }
            let Some(lang) = Language::of(path) else {
                unsupported += 1;
                continue;
            };
            let src = if let Some(id) = blob {
                Source::Blob(id.to_owned())
            } else {
                let Some(meta) = safe_file(&self.root, path)? else {
                    if fs::symlink_metadata(self.root.join(path)).is_ok() {
                        unreadable.insert(path.to_owned());
                    }
                    excluded += 1;
                    continue;
                };
                Source::File(stamp(&meta, &self.root.join(path))?)
            };
            if files.insert(path.to_owned(), Entry { src, lang }).is_none() {
                *languages.entry(lang.name()).or_insert(0) += 1;
            }
        }
        let mut digest = Sha256::new();
        digest.update(rev.as_bytes());
        for (path, entry) in &files {
            digest.update(path.as_bytes());
            digest.update([0]);
            digest.update(entry.src.stamp());
            digest.update([0]);
        }
        Ok(Census {
            root: self.root.clone(),
            revision: rev,
            snapshot: crate::hex(&digest.finalize()),
            languages,
            excluded,
            unsupported,
            files,
            unreadable,
            max_file_bytes: MAX_FILE,
            excluded_directories: SKIP,
        })
    }

    pub fn read(
        &self,
        src: &Source,
        path: &str,
        batch: &mut Option<Batch>,
    ) -> Result<Option<Vec<u8>>> {
        match src {
            Source::File(s) => {
                let absolute = self.root.join(path);
                let current = safe_file(&self.root, path)?.ok_or(Error::Moved)?;
                let file = File::open(&absolute)?;
                if stamp(&current, &absolute)? != *s || stamp(&file.metadata()?, &absolute)? != *s {
                    return Err(Error::Moved);
                }
                let mut bytes = Vec::with_capacity(usize::try_from(current.len()).unwrap_or(0));
                file.take(MAX_FILE + 1).read_to_end(&mut bytes)?;
                if bytes.len() as u64 != current.len() {
                    return Err(Error::Moved);
                }
                Ok(Some(bytes))
            }
            Source::Blob(id) => {
                if batch.is_none() {
                    *batch = Some(Batch::new(&self.root)?)
                }
                batch.as_mut().ok_or(Error::Git)?.read(id)
            }
        }
    }
}

/// A single git process per pass, even for thousands of changed blobs.
pub(crate) struct Batch {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Batch {
    fn new(root: &Path) -> Result<Self> {
        let mut child = git(root)
            .args(["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let input = child.stdin.take().ok_or(Error::Git)?;
        let output = BufReader::new(child.stdout.take().ok_or(Error::Git)?);
        Ok(Self {
            child,
            input,
            output,
        })
    }
    fn read(&mut self, oid: &str) -> Result<Option<Vec<u8>>> {
        writeln!(self.input, "{oid}")?;
        self.input.flush()?;
        let mut line = String::new();
        self.output.read_line(&mut line)?;
        let mut fields = line.split_whitespace();
        if fields.next() != Some(oid) || fields.next() != Some("blob") {
            return Err(Error::Git);
        }
        let size = fields
            .next()
            .and_then(|s| s.parse::<u64>().ok())
            .ok_or(Error::Git)?;
        let result = if size > MAX_FILE {
            std::io::copy(&mut self.output.by_ref().take(size), &mut std::io::sink())?;
            None
        } else {
            let mut bytes = vec![0; usize::try_from(size).map_err(|_| Error::Git)?];
            self.output.read_exact(&mut bytes)?;
            Some(bytes)
        };
        let mut newline = [0];
        self.output.read_exact(&mut newline)?;
        if newline != *b"\n" {
            return Err(Error::Git);
        }
        Ok(result)
    }
}
impl Drop for Batch {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
