//! Which files are read, and why the others are not.

mod rules;
#[cfg(test)]
#[path = "selection_tests.rs"]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use yw_code_languages::Languages;
use yw_code_languages::parts::limits::MOST_FILE_BYTES;
use yw_code_model::digest::{Digest, Digester};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::snapshot::Revision;

pub use rules::Exclusion;
pub(crate) use rules::{RULES, exclusion};

use crate::error::Result;
use crate::git::{OnDisk, Repo, Stands, files};
use crate::texts::{Text, Texts};
use crate::view::Fixed;
use rules::is_without_code;

/// The largest manifest or lock file that is read, in bytes.
const MOST_MANIFEST_BYTES: u64 = 64 * 1024 * 1024;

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
    TooLarge(Limit),
}

/// The limit that a file is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Limit {
    Source,
    Manifest,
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
        let mut selection = Self {
            revision,
            files: BTreeMap::new(),
            left: BTreeMap::new(),
            large: BTreeMap::new(),
            nameless: 0,
        };
        let mut stored = Vec::new();
        for place in files(repo, view)? {
            let Some(path) = place.path else {
                selection.nameless += 1;
                continue;
            };
            let kind = Kind::of(&path, languages);
            if let Some(reason) = exclusion(&path, matches!(kind, Kind::Source { .. })) {
                selection.left.insert(path, Left::Excluded(reason));
                continue;
            }
            match place.stands {
                Stands::Object(object) => stored.push((path, kind, object)),
                Stands::Nowhere => selection.leave_link(path),
                Stands::Disk => match texts.disk.look(&path)? {
                    Some(OnDisk::File { stamp, size }) => {
                        selection.decide(path, kind, Text::Stamp(stamp), size, texts)?;
                    }
                    Some(OnDisk::Other) => selection.leave_link(path),
                    // It was deleted, and the staging area does not know that yet.
                    None => {}
                },
            }
        }
        let read = |kind: &Kind| *kind != Kind::WithoutCode;
        let names: Vec<_> = stored
            .iter()
            .filter(|(_, kind, _)| read(kind))
            .map(|(_, _, object)| object.as_str())
            .collect();
        let mut sizes = texts.objects.sizes(&names)?.into_iter();
        for (path, kind, object) in stored {
            // The size of a file that nobody reads was not asked for.
            let size = if read(&kind) { sizes.next() } else { None };
            let size = size.unwrap_or(0);
            selection.decide(path, kind, Text::Object(object), size, texts)?;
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
        kind: Kind,
        text: Text,
        size: u64,
        texts: &Texts<'_>,
    ) -> Result<()> {
        let is_small = usize::try_from(size).is_ok_and(|size| size <= MOST_FILE_BYTES);
        let (language, mut is_manifest) = match kind {
            Kind::Source {
                language,
                is_manifest,
            } => (Some(language), is_manifest),
            Kind::Manifest => (None, true),
            Kind::Text if is_small || !texts.is_data(&path, &text)? => {
                (Some(Language::text()), false)
            }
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
        let language = language.filter(|_| is_small);
        if language.is_some() || is_manifest {
            let chosen = Chosen {
                language,
                is_manifest,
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
        self.left.iter().filter_map(|(path, left)| {
            let (reason, detail) = left.gap()?;
            Some(Gap {
                path: Some(path.clone()),
                detail: detail.map(str::to_owned),
                ..Gap::new(reason)
            })
        })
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
            Self::WithoutCode | Self::TooLarge(_) => false,
        }
    }

    const fn gap(self) -> Option<(GapReason, Option<&'static str>)> {
        match self {
            Self::Excluded(_) | Self::WithoutCode => None,
            Self::TooLarge(Limit::Source) => Some((
                GapReason::FileTooLarge,
                Some("a source file is read up to a size of 2 MiB"),
            )),
            Self::TooLarge(Limit::Manifest) => Some((
                GapReason::FileTooLarge,
                Some("a manifest is read up to a size of 64 MiB"),
            )),
        }
    }
}
