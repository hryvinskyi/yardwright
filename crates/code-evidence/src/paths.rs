//! The paths of a graph, by any end of them that somebody may have written.

use std::collections::{BTreeMap, BTreeSet};

use yw_code_model::gaps::GapReason;
use yw_code_model::names::{Directory, RelativePath};
use yw_code_model::programs::is_program;
use yw_code_model::reader::{GapScope, GraphReader, ReadError};
use yw_code_model::selection::{exclusion, is_without_code};

use crate::found::Ground;

/// How many files are read at once.
const AT_ONCE: usize = 1000;

/// How many of the gaps are looked through for files that were left out for their size.
const MOST_GAPS: usize = 100_000;

/// The files and the directories of one snapshot.
#[derive(Debug, Default)]
pub struct Paths {
    /// In the order of their paths; false for one that the graph only names, because it was not read.
    files: BTreeMap<RelativePath, bool>,
    directories: BTreeSet<RelativePath>,
    /// Both of them by their last part, as [`key_of`] gives it.
    by_name: BTreeMap<String, Vec<Entry>>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Entry {
    File(RelativePath),
    Directory(RelativePath),
}

impl Entry {
    pub const fn path(&self) -> &RelativePath {
        match self {
            Self::File(path) | Self::Directory(path) => path,
        }
    }
}

/// Why a written path leads to nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Astray {
    /// There is one that is written with other upper and lower case.
    OtherCase(RelativePath),
    /// The graph would not know it if it were there.
    NotInGraph,
    /// It is the path of a file by its form, and there is none.
    NoFile,
    /// It may be no path at all.
    Nowhere,
}

impl Paths {
    /// Reads the paths of a graph.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    pub fn of<R: GraphReader + ?Sized>(graph: &R) -> Result<Self, ReadError> {
        let mut paths = Self::default();
        let mut after: Option<RelativePath> = None;
        loop {
            let page = graph.files(after.as_ref(), AT_ONCE)?;
            after = page.rows.last().map(|row| row.file.path.clone());
            for row in page.rows {
                paths.add(row.file.path.clone(), true);
            }
            if !page.more || after.is_none() {
                break;
            }
        }
        for gap in graph.gaps(GapScope::Listed, MOST_GAPS)? {
            if let (GapReason::FileTooLarge, Some(path)) = (gap.reason, gap.path) {
                paths.add(path, false);
            }
        }
        Ok(paths)
    }

    fn add(&mut self, path: RelativePath, is_read: bool) {
        if self.files.contains_key(&path) {
            return;
        }
        let mut above = path.directory();
        while let Some(directory) = above.path().cloned() {
            above = directory.directory();
            if !self.directories.insert(directory.clone()) {
                break;
            }
            self.name(Entry::Directory(directory));
        }
        self.name(Entry::File(path.clone()));
        self.files.insert(path, is_read);
    }

    fn name(&mut self, entry: Entry) {
        let key = key_of(entry.path().file_name());
        self.by_name.entry(key).or_default().push(entry);
    }

    /// Whether the graph holds what the file says, and not only its name.
    pub(crate) fn is_read(&self, path: &RelativePath) -> bool {
        self.files.get(path).copied().unwrap_or_default()
    }

    /// Where a written path leads: to exactly that, or else to that below the directory of the package
    /// whose text it stands in, or else to what ends so. Several fit as well as each other; it is never none.
    pub(crate) fn find(
        &self,
        written: &str,
        package: Option<&Directory>,
        grounds: &mut BTreeSet<Ground>,
    ) -> Result<Vec<Entry>, Astray> {
        let trimmed = written.strip_prefix("./").unwrap_or(written);
        let (path, is_directory) = trimmed
            .strip_suffix('/')
            .map_or((trimmed, false), |path| (path, true));
        let Ok(path) = RelativePath::parse(path) else {
            return Err(Astray::Nowhere);
        };
        grounds.extend(path.parts().next().map(ground_of));
        grounds.insert(ground_of(path.file_name()));
        let below = package.and_then(|package| below(package, &path));
        for exact in std::iter::once(&path).chain(&below) {
            if !is_directory && self.files.contains_key(exact) {
                return Ok(vec![Entry::File(exact.clone())]);
            }
            if self.directories.contains(exact) {
                return Ok(vec![Entry::Directory(exact.clone())]);
            }
        }
        let ending = self.ending_with(&path, is_directory);
        if !ending.is_empty() {
            return Ok(ending);
        }
        if let Some(right) = self.in_other_case(&path, below.as_ref()) {
            return Err(Astray::OtherCase(right));
        }
        Err(self.of_nothing(&path, below.as_ref()))
    }

    /// What ends with the written path: files with their ending, or else files without it, or else
    /// directories.
    fn ending_with(&self, path: &RelativePath, is_directory: bool) -> Vec<Entry> {
        let named = self.by_name.get(&key_of(path.file_name()));
        let named = named.into_iter().flatten();
        let (mut whole, mut bare, mut directories) = (Vec::new(), Vec::new(), Vec::new());
        for entry in named {
            match entry {
                Entry::File(file) if !is_directory => {
                    if ends_with(file.as_str(), path.as_str()) {
                        whole.push(entry.clone());
                    } else if ends_with(without_ending(file.as_str()), path.as_str()) {
                        bare.push(entry.clone());
                    }
                }
                Entry::Directory(directory) if ends_with(directory.as_str(), path.as_str()) => {
                    directories.push(entry.clone());
                }
                Entry::File(_) | Entry::Directory(_) => {}
            }
        }
        let all = [whole, bare, directories].into_iter();
        all.into_iter()
            .find(|found| !found.is_empty())
            .unwrap_or_default()
    }

    /// The only entry that is the written path, or ends with it, but for upper and lower case.
    fn in_other_case(
        &self,
        path: &RelativePath,
        below: Option<&RelativePath>,
    ) -> Option<RelativePath> {
        let lower = path.as_str().to_lowercase();
        let below = below.map(|path| path.as_str().to_lowercase());
        let named = self.by_name.get(&key_of(path.file_name()))?;
        let alike = |is_alike: &dyn Fn(&str) -> bool| {
            let mut alike = named
                .iter()
                .filter(|entry| is_alike(&entry.path().as_str().to_lowercase()));
            let only = alike.next()?;
            alike.next().is_none().then(|| only.path().clone())
        };
        alike(&|one| one == lower || Some(one) == below.as_deref())
            .or_else(|| alike(&|one| ends_with(one, &lower)))
    }

    fn of_nothing(&self, path: &RelativePath, below: Option<&RelativePath>) -> Astray {
        let name = path.file_name();
        let has_ending = without_ending(name) != name;
        if exclusion(path, is_program(name)).is_some() || (has_ending && is_without_code(path)) {
            return Astray::NotInGraph;
        }
        let begins_here = [Some(path), below].into_iter().flatten().any(|path| {
            let first = first_directory(path, below.filter(|below| *below == path));
            first.is_some_and(|first| self.directories.contains(&first))
        });
        if has_ending && begins_here {
            Astray::NoFile
        } else {
            Astray::Nowhere
        }
    }
}

/// The directory that holds the others on the way to a path: the first one, or the one right above the file
/// where the path goes on from a package.
fn first_directory(path: &RelativePath, below: Option<&RelativePath>) -> Option<RelativePath> {
    if below.is_some() {
        return path.directory().path().cloned();
    }
    let (first, _) = path.as_str().split_once('/')?;
    RelativePath::parse(first).ok()
}

fn below(package: &Directory, path: &RelativePath) -> Option<RelativePath> {
    let directory = package.path()?;
    RelativePath::parse(&format!("{directory}/{path}")).ok()
}

/// Whether the parts of `end` are the last ones of `path`.
fn ends_with(path: &str, end: &str) -> bool {
    path.strip_suffix(end)
        .is_some_and(|before| before.is_empty() || before.ends_with('/'))
}

fn without_ending(path: &str) -> &str {
    let start = path.rfind('/').map_or(0, |at| at.saturating_add(1));
    match path.rfind('.') {
        Some(at) if at > start => path.get(..at).unwrap_or(path),
        Some(_) | None => path,
    }
}

/// A part of a path in lower case and without the ending of a file, so that whatever is written for it finds
/// it.
fn key_of(part: &str) -> String {
    without_ending(part).to_lowercase()
}

fn ground_of(part: &str) -> Ground {
    Ground::Part(key_of(part))
}

/// What changes for those who look for paths when a file comes or goes.
pub(crate) fn parts_of(path: &RelativePath) -> BTreeSet<Ground> {
    path.parts().map(ground_of).collect()
}
