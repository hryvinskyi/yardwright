//! Which files are read, and why the others are not.

mod rules;
#[cfg(test)]
#[path = "selection_tests.rs"]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use yw_code_languages::Languages;
use yw_code_languages::parts::limits::{MOST_DOCUMENT_BYTES, MOST_FILE_BYTES};
use yw_code_model::digest::{Digest, Digester};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::snapshot::Revision;

pub use rules::Exclusion;
pub(crate) use rules::{RULES, exclusion};

use crate::error::Result;
use crate::git::{OnDisk, Repo, Stands, list};
use crate::texts::{Text, Texts};
use crate::view::Fixed;
use rules::{is_apart_directory, is_without_code};

/// The largest manifest or lock file that is read, in bytes.
const MOST_MANIFEST_BYTES: u64 = 64 * 1024 * 1024;

fn is_below(path: &RelativePath, directory: &RelativePath) -> bool {
    let mut parts = path.parts();
    directory.parts().all(|part| parts.next() == Some(part))
}

fn closed_directory(path: &RelativePath) -> Gap {
    Gap {
        path: Some(path.clone()),
        detail: Some(CLOSED_DIRECTORY.to_owned()),
        ..Gap::new(GapReason::GrammarError)
    }
}

const CLOSED_DIRECTORY: &str = "the directory was not opened, because its permissions do not allow it, \
                                and new files in it are not known";

/// The files of a view, as they were at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Selection {
    pub(crate) revision: Revision,
    /// The files that are read.
    pub(crate) files: BTreeMap<RelativePath, Chosen>,
    /// The files that are not, or not as source code.
    pub(crate) left: BTreeMap<RelativePath, Left>,
    /// The files that are too large to be read.
    pub(crate) large: BTreeMap<RelativePath, Large>,
    /// The directories that may not be opened. What Git tracks in them is among the files that are left.
    closed_directories: BTreeSet<RelativePath>,
    /// How many files have a path that is none.
    nameless: u64,
}

/// A file that is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Chosen {
    /// The language that it is read as. That of a file no adapter reads is [`Language::text`].
    pub(crate) language: Option<Language>,
    /// Whether it says something of the packages.
    pub(crate) is_manifest: bool,
    /// Whether it describes an interface.
    pub(crate) is_document: bool,
    pub(crate) text: Text,
}

/// A file that is over a limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Large {
    pub(crate) limit: Limit,
    pub(crate) size: u64,
    pub(crate) text: Text,
}

/// Why a file is not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Left {
    Excluded(Exclusion),
    /// Nothing reads it, and it is known to hold no code.
    WithoutCode,
    /// It is there, and may not be opened.
    Closed,
    TooLarge(Limit),
}

/// The limit that a file is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Limit {
    Source,
    Manifest,
    Document,
}

/// What the name of a file says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Named {
    kind: Kind,
    /// Whether it describes an interface, whatever else it is.
    is_document: bool,
}

/// What a file is by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    /// A language has an adapter that reads it.
    Source {
        language: Language,
        is_manifest: bool,
    },
    Manifest,
    /// Nothing reads it.
    Text,
    WithoutCode,
}

impl Named {
    fn of(path: &RelativePath, languages: &Languages) -> Self {
        Self {
            kind: Kind::of(path, languages),
            is_document: languages.interfaces_of(path).is_some(),
        }
    }

    /// Whether the file is opened at all.
    fn is_read(&self) -> bool {
        self.is_document || self.kind != Kind::WithoutCode
    }
}

impl Kind {
    fn of(path: &RelativePath, languages: &Languages) -> Self {
        let name = path.file_name();
        let is_manifest = languages.manifests().any(|reader| reader.reads(name));
        match languages.of(path) {
            Some(adapter) => Self::Source {
                language: adapter.language(),
                is_manifest,
            },
            None if is_manifest => Self::Manifest,
            None if is_without_code(path) => Self::WithoutCode,
            None => Self::Text,
        }
    }
}

impl Chosen {
    /// Whether no adapter reads it, so that only the names in it are known.
    pub(crate) fn is_text(&self) -> bool {
        self.language == Some(Language::text())
    }
}

impl Selection {
    /// Lists the files of a view and decides on each.
    pub(crate) fn of(
        repo: &Repo,
        view: &Fixed,
        languages: &Languages,
        texts: &Texts<'_>,
    ) -> Result<Self> {
        let revision = match view {
            Fixed::Revision(revision) => revision.clone(),
            Fixed::Working | Fixed::Staged => repo.head()?,
        };
        let listed = list(repo, view)?;
        let closed = listed.closed.into_iter();
        let mut selection = Self {
            revision,
            closed_directories: closed.filter(|path| !is_apart_directory(path)).collect(),
            files: BTreeMap::new(),
            left: BTreeMap::new(),
            large: BTreeMap::new(),
            nameless: 0,
        };
        let mut stored = Vec::new();
        for place in listed.files {
            let Some(path) = place.path else {
                selection.nameless += 1;
                continue;
            };
            let named = Named::of(&path, languages);
            let is_source = matches!(named.kind, Kind::Source { .. });
            if let Some(reason) = exclusion(&path, is_source) {
                selection.left.insert(path, Left::Excluded(reason));
                continue;
            }
            match place.stands {
                Stands::Object(object) => stored.push((path, named, object)),
                Stands::Nowhere => selection.leave_link(path),
                Stands::Disk => match texts.disk.look(&path)? {
                    Some(OnDisk::File { stamp, size }) => {
                        selection.decide(path, named, Text::Stamp(stamp), size, texts)?;
                    }
                    Some(OnDisk::Other) => selection.leave_link(path),
                    Some(OnDisk::Closed) => {
                        let left = if named.is_read() {
                            Left::Closed
                        } else {
                            Left::WithoutCode
                        };
                        selection.left.insert(path, left);
                    }
                    // It was deleted, and the staging area does not know that yet.
                    None => {}
                },
            }
        }
        let names: Vec<_> = stored
            .iter()
            .filter(|(_, named, _)| named.is_read())
            .map(|(_, _, object)| object.as_str())
            .collect();
        let mut sizes = texts.objects.sizes(&names)?.into_iter();
        for (path, named, object) in stored {
            // The size of a file that nobody reads was not asked for.
            let size = if named.is_read() { sizes.next() } else { None };
            let size = size.unwrap_or(0);
            selection.decide(path, named, Text::Object(object), size, texts)?;
        }
        Ok(selection)
    }

    fn leave_link(&mut self, path: RelativePath) {
        self.left.insert(path, Left::Excluded(Exclusion::NotAFile));
    }

    /// Decides on a file by what it is and by its size.
    fn decide(
        &mut self,
        path: RelativePath,
        named: Named,
        text: Text,
        size: u64,
        texts: &Texts<'_>,
    ) -> Result<()> {
        let is_small = usize::try_from(size).is_ok_and(|size| size <= MOST_FILE_BYTES);
        let mut is_document = named.is_document;
        let (language, mut is_manifest) = match named.kind {
            Kind::Source {
                language,
                is_manifest,
            } => (Some(language), is_manifest),
            Kind::Manifest => (None, true),
            Kind::Text if is_small || !texts.is_data(&path, &text)? => {
                (Some(Language::text()), false)
            }
            Kind::Text | Kind::WithoutCode if is_document => (None, false),
            Kind::Text | Kind::WithoutCode => {
                self.left.insert(path, Left::WithoutCode);
                return Ok(());
            }
        };
        let mut leave = |limit| {
            self.left.insert(path.clone(), Left::TooLarge(limit));
            let text = text.clone();
            let large = Large { limit, size, text };
            self.large.insert(path.clone(), large);
        };
        if is_manifest && size > MOST_MANIFEST_BYTES {
            leave(Limit::Manifest);
            is_manifest = false;
        }
        if language.is_some() && !is_small {
            leave(Limit::Source);
        }
        if is_document && usize::try_from(size).map_or(true, |size| size > MOST_DOCUMENT_BYTES) {
            leave(Limit::Document);
            is_document = false;
        }
        let language = language.filter(|_| is_small);
        if language.is_some() || is_manifest || is_document {
            let chosen = Chosen {
                language,
                is_manifest,
                is_document,
                text,
            };
            self.files.insert(path, chosen);
        }
        Ok(())
    }

    /// The paths of the view, without those that were left out.
    pub(crate) fn paths(&self) -> BTreeSet<RelativePath> {
        let left = self.left.iter().filter(|(_, left)| !left.is_excluded());
        self.files
            .keys()
            .chain(left.map(|(path, _)| path))
            .cloned()
            .collect()
    }

    /// What is not known because a file is not read.
    pub(crate) fn gaps(&self) -> impl Iterator<Item = Gap> {
        let closed = self.closed_directories.iter().map(closed_directory);
        let left = self.left.keys().filter_map(|path| self.gap_of(path));
        left.chain(closed)
    }

    /// What is not known because this file is there and is not read, or may be there; none when it is
    /// read, was left out on purpose or is known to hold no code.
    pub(crate) fn gap_of(&self, path: &RelativePath) -> Option<Gap> {
        let Some(left) = self.left.get(path) else {
            return self.closed_around(path).map(closed_directory);
        };
        let (reason, detail) = left.gap()?;
        Some(Gap {
            path: Some(path.clone()),
            detail: detail.map(str::to_owned),
            ..Gap::new(reason)
        })
    }

    /// The directory that may not be opened and in which this file may stand without anybody knowing; none
    /// for a file that is known.
    pub(crate) fn closed_around(&self, path: &RelativePath) -> Option<&RelativePath> {
        if self.files.contains_key(path) || self.left.contains_key(path) {
            return None;
        }
        let mut closed = self.closed_directories.iter();
        closed.find(|closed| is_below(path, closed))
    }

    /// Whether the view has a file at this path that is not read as code or as text.
    pub(crate) fn leaves(&self, path: &RelativePath) -> bool {
        let chosen = self.files.get(path);
        self.left.contains_key(path) || chosen.is_some_and(|chosen| chosen.language.is_none())
    }

    /// The files that may not be opened.
    pub(crate) fn closed(&self) -> impl Iterator<Item = &RelativePath> {
        let closed = self.left.iter().filter(|(_, left)| **left == Left::Closed);
        closed.map(|(path, _)| path)
    }

    /// How many files are left out, by the reason.
    pub(crate) fn excluded(&self) -> BTreeMap<Exclusion, u64> {
        let mut counts = BTreeMap::new();
        if self.nameless > 0 {
            counts.insert(Exclusion::Name, self.nameless);
        }
        for left in self.left.values() {
            if let Left::Excluded(reason) = left {
                *counts.entry(*reason).or_default() += 1;
            }
        }
        counts
    }

    /// The files that nothing reads.
    pub(crate) fn unread(&self) -> impl Iterator<Item = &RelativePath> {
        let texts = self.files.iter().filter(|(_, chosen)| chosen.is_text());
        let left = self.left.iter();
        left.filter(|(_, left)| matches!(left, Left::WithoutCode))
            .map(|(path, _)| path)
            .chain(texts.map(|(path, _)| path))
    }

    /// The documents of interfaces that are there and are not read, each with the reason when no gap of
    /// the file tells it.
    pub(crate) fn unread_documents<'s>(
        &'s self,
        languages: &'s Languages,
    ) -> impl Iterator<Item = (&'s RelativePath, Option<&'static str>)> {
        let large = self.large.iter();
        let large = large.filter(|(_, large)| large.limit == Limit::Document);
        let left = self.left.iter().filter_map(|(path, left)| {
            let why = match left {
                Left::Excluded(Exclusion::NotAFile) => {
                    Some("it is a link or stands behind one, and no link is followed")
                }
                Left::Excluded(Exclusion::Secret) => {
                    Some("it has a name that secrets are kept under, and is never read")
                }
                Left::Closed => None,
                Left::Excluded(Exclusion::Directory | Exclusion::Name)
                | Left::WithoutCode
                | Left::TooLarge(_) => return None,
            };
            languages.interfaces_of(path)?;
            Some((path, why))
        });
        large.map(|(path, _)| (path, None)).chain(left)
    }

    /// How many files give no facts though they were not left out on purpose.
    pub(crate) fn unread_count(&self) -> u64 {
        let left = self.left.values().filter(|left| !left.is_excluded());
        u64::try_from(left.count()).unwrap_or(u64::MAX)
    }

    /// A digest that is another one whenever a file that is read may have changed.
    pub(crate) fn digest(&self) -> Digest {
        let mut digester = Digester::new();
        digester.part(self.revision.as_str().as_bytes());
        for (path, chosen) in &self.files {
            digester.part(path.as_str().as_bytes());
            digester.part(chosen.text.told().as_bytes());
        }
        digester.finish()
    }
}

impl Left {
    const fn is_excluded(self) -> bool {
        match self {
            Self::Excluded(_) => true,
            Self::WithoutCode | Self::Closed | Self::TooLarge(_) => false,
        }
    }

    const fn gap(self) -> Option<(GapReason, Option<&'static str>)> {
        match self {
            Self::Excluded(_) | Self::WithoutCode => None,
            Self::Closed => Some((
                GapReason::GrammarError,
                Some("the file was not opened, because its permissions do not allow it"),
            )),
            Self::TooLarge(Limit::Source) => Some((
                GapReason::FileTooLarge,
                Some("a source file is read up to a size of 2 MiB"),
            )),
            Self::TooLarge(Limit::Manifest) => Some((
                GapReason::FileTooLarge,
                Some("a manifest is read up to a size of 64 MiB"),
            )),
            Self::TooLarge(Limit::Document) => Some((
                GapReason::FileTooLarge,
                Some("a document of an interface is read up to a size of 16 MiB"),
            )),
        }
    }
}
