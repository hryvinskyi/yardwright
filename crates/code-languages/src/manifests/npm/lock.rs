//! The versions that lock files hold.

mod package_lock;
mod pnpm;
mod yarn;

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::Directory;

use crate::manifests::ManifestFiles;
use crate::manifests::paths::above;
use crate::manifests::stream::Broken;
use crate::manifests::text::ManifestText;

/// How the lock files of the tools are called, and what reads each.
const READERS: [(&str, Reader); 3] = [
    ("package-lock.json", package_lock::read),
    ("pnpm-lock.yaml", pnpm::read),
    ("yarn.lock", yarn::read),
];

type Reader = fn(&str) -> Result<Versions, Unread>;

/// Every version of each package.
#[derive(Debug, Default)]
struct Versions(BTreeMap<String, BTreeSet<String>>);

/// Why a lock file says nothing, and where that is seen.
#[derive(Debug, thiserror::Error)]
enum Unread {
    #[error("the format of the lock file is not known")]
    Format(Range<usize>),
    #[error("{0}")]
    Broken(Broken, Range<usize>),
}

/// The lock files of a repository, by their directories.
pub(super) struct Locks(BTreeMap<Directory, Versions>);

pub(super) fn is_lock(file_name: &str) -> bool {
    READERS.iter().any(|(own, _)| *own == file_name)
}

impl Locks {
    pub(super) fn read(files: &ManifestFiles, gaps: &mut Vec<Gap>) -> Self {
        let mut locks: BTreeMap<Directory, Versions> = BTreeMap::new();
        for (name, read) in READERS {
            for (path, bytes) in files.named(name) {
                let own = locks.entry(path.directory()).or_default();
                let found = ManifestText::read(path, bytes).and_then(|text| {
                    read(text.all()).map_err(|unread| {
                        let detail = unread.to_string();
                        let (reason, at) = match unread {
                            Unread::Format(at) => (GapReason::VersionUnknown, at),
                            Unread::Broken(_, at) => (GapReason::GrammarError, at),
                        };
                        text.gap(reason, Some(at), &detail)
                    })
                });
                match found {
                    Ok(Versions(found)) => {
                        for (name, versions) in found {
                            own.0.entry(name).or_default().extend(versions);
                        }
                    }
                    Err(gap) => gaps.push(gap),
                }
            }
        }
        Self(locks)
    }

    /// Every version of a package in the lock file that holds for a directory: the nearest one.
    pub(super) fn versions(&self, directory: &Directory, package: &str) -> Vec<String> {
        let mut around = std::iter::once(directory.clone()).chain(above(directory));
        let own = around.find_map(|directory| self.0.get(&directory));
        let found = own.and_then(|own| own.0.get(package));
        found.into_iter().flatten().cloned().collect()
    }
}

impl Versions {
    /// Adds a version of a package, unless what stands there is a place that code is taken from.
    fn add(&mut self, package: &str, version: &str) {
        let is_version = version.starts_with(|sign: char| sign.is_ascii_digit());
        // So Yarn writes that a package is one of the repository.
        if is_version && !version.ends_with("-use.local") {
            let own = self.0.entry(package.to_owned()).or_default();
            own.insert(version.to_owned());
        }
    }
}

/// The lines of a text, each with its place and without its end.
fn lines(text: &str) -> impl Iterator<Item = (Range<usize>, &str)> {
    let mut start = 0;
    text.split_inclusive('\n').map(move |line| {
        let at = start;
        start += line.len();
        let line = line.trim_end();
        (at..at + line.len(), line)
    })
}
