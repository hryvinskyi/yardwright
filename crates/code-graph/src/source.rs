//! The files of a view as what the store asks for them.

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use yw_code_languages::{InterfaceReport, Languages, ManifestFiles};
use yw_code_model::answer::TextOrigin;
use yw_code_model::digest::Digest;
use yw_code_model::gaps::Gap;
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::packages::Package;
use yw_code_model::reader::CoverageLevel;
use yw_code_model::selection::RULES;
use yw_code_model::snapshot::Layer;
use yw_code_store::{DocumentKey, ListedFile, Listing, SourceError, ViewSource};

use crate::census::{Adapter, Census};
use crate::documents::{Documents, MOST_BYTES, to_keep};
use crate::error::{Error, Result};
use crate::git::Repo;
use crate::local::WorkingTree;
use crate::selection::Selection;
use crate::texts::{Text, Texts};
use crate::view::Fixed;

/// The files of a view as they were when this was made.
pub(crate) struct Files<'g> {
    repo: &'g Repo,
    languages: &'g Languages,
    view: &'g Fixed,
    texts: Texts<'g>,
    selection: Selection,
    /// What is not known because a program that was to read files gave out.
    outages: Vec<Gap>,
    /// What the documents say, once it was asked for.
    documents: OnceLock<Documents>,
}

impl<'g> Files<'g> {
    pub(crate) fn of(repo: &'g Repo, languages: &'g Languages, view: &'g Fixed) -> Result<Self> {
        let texts = Texts::new(&repo.root);
        let selection = Selection::of(repo, view, languages, &texts)?;
        Ok(Self {
            repo,
            languages,
            view,
            texts,
            selection,
            outages: Vec::new(),
            documents: OnceLock::new(),
        })
    }

    /// The same files, with what is not known of them because programs gave out.
    pub(crate) fn without(self, outages: Vec<Gap>) -> Self {
        Self { outages, ..self }
    }

    pub(crate) const fn selection(&self) -> &Selection {
        &self.selection
    }

    pub(crate) const fn layer(&self) -> Layer {
        self.view.layer()
    }

    /// Whether the view still has these files. A commit has the same ones for ever.
    pub(crate) fn are_still(&self) -> Result<bool> {
        match self.view {
            Fixed::Revision(_) => Ok(true),
            Fixed::Working | Fixed::Staged => {
                // What was learned of the directories for the first look may hold no more.
                let texts = Texts::new(&self.repo.root);
                let now = Selection::of(self.repo, self.view, self.languages, &texts)?;
                Ok(now == self.selection)
            }
        }
    }

    pub(crate) fn text(&self, path: &RelativePath) -> Result<Vec<u8>> {
        let chosen = self.selection.files.get(path).ok_or(Error::Moved)?;
        self.texts.read(path, &chosen.text)
    }

    /// The text of a file that is too large to be read as code.
    pub(crate) fn large_text(&self, path: &RelativePath) -> Result<Vec<u8>> {
        let large = self.selection.large.get(path).ok_or(Error::Moved)?;
        self.texts.read(path, &large.text)
    }

    /// The working tree, when these are the files of something else.
    pub(crate) fn working_tree(&self) -> Option<WorkingTree<'g>> {
        match self.view {
            Fixed::Working => None,
            Fixed::Staged | Fixed::Revision(_) => Some(WorkingTree::new(self.repo, self.languages)),
        }
    }

    /// Where the text of a file is taken from.
    pub(crate) fn origin(&self, path: &RelativePath) -> TextOrigin {
        match self.selection.files.get(path).map(|chosen| &chosen.text) {
            Some(Text::Object(_)) => TextOrigin::Revision,
            Some(Text::Stamp(_)) => TextOrigin::Checkout,
            None => TextOrigin::None,
        }
    }

    /// The packages that the manifests declare, and what could not be read of these.
    fn packages(&self) -> Result<(Vec<Package>, Vec<Gap>)> {
        let mut manifests = ManifestFiles::new(self.selection.paths());
        for (path, chosen) in &self.selection.files {
            if chosen.is_manifest {
                manifests.add(path.clone(), self.texts.read(path, &chosen.text)?);
            }
        }
        let (mut packages, mut gaps) = (Vec::new(), Vec::new());
        for reader in self.languages.manifests() {
            let report = reader.packages(&manifests);
            packages.extend(report.packages);
            gaps.extend(report.gaps);
        }
        Ok((packages, gaps))
    }

    /// The operations that the documents describe, and what could not be read of these.
    pub(crate) fn documents(&self) -> Result<&Documents> {
        if let Some(documents) = self.documents.get() {
            return Ok(documents);
        }
        self.hear_documents(|_| Ok(None))?;
        self.documents.get().ok_or(Error::Moved)
    }

    /// Finds out what the documents say. What is known of a text by its key is taken, and what was read
    /// is given back with its key.
    pub(crate) fn hear_documents(
        &self,
        known: impl Fn(&DocumentKey<'_>) -> Result<Option<InterfaceReport>>,
    ) -> Result<Vec<(DocumentKey<'_>, String)>> {
        let mut read = Vec::new();
        if self.documents.get().is_some() {
            return Ok(read);
        }
        let mut documents = Documents::default();
        for (path, chosen) in &self.selection.files {
            if chosen.is_document
                && let Some(reader) = self.languages.interfaces_of(path)
            {
                let text = self.texts.read(path, &chosen.text)?;
                let key = DocumentKey {
                    path,
                    content: Digest::of(&text),
                    reader: reader.version(),
                };
                let report = if let Some(known) = known(&key)? {
                    known
                } else {
                    let report = reader.operations(path, &text);
                    read.extend(to_keep(&report).map(|text| (key, text)));
                    report
                };
                documents.take(path, report, MOST_BYTES);
            }
        }
        for (path, why) in self.selection.unread_documents(self.languages) {
            documents.leave(path, why);
        }
        self.documents.get_or_init(|| documents);
        Ok(read)
    }

    pub(crate) fn listing(&self) -> Result<Listing> {
        let (packages, more) = self.packages()?;
        let more = more
            .into_iter()
            .chain(self.documents()?.gaps.iter().cloned())
            .chain(self.outages.iter().cloned());
        let mut gaps: Vec<_> = self.selection.gaps().chain(more).collect();
        gaps.sort();
        let files = self.selection.files.iter();
        Ok(Listing {
            revision: self.selection.revision.clone(),
            layer: self.layer(),
            // A time that cannot be written is left out, and nothing rests on it.
            at: OffsetDateTime::now_utc().format(&Rfc3339).ok(),
            selection: RULES,
            files: files
                .filter_map(|(path, chosen)| {
                    Some(ListedFile {
                        path: path.clone(),
                        stamp: chosen.text.told().to_owned(),
                        language: chosen.language.clone()?,
                    })
                })
                .collect(),
            packages,
            gaps,
            unread: self.selection.unread_count(),
        })
    }

    pub(crate) fn census(&self) -> Result<Census> {
        let listing = self.listing()?;
        let mut languages = BTreeMap::new();
        let read = listing.files.into_iter().map(|file| file.language);
        for language in read.filter(|language| *language != Language::text()) {
            *languages.entry(language).or_default() += 1;
        }
        let mut unread = BTreeMap::new();
        for path in self.selection.unread() {
            *unread.entry(ending(path.file_name())).or_default() += 1;
        }
        let adapters: Vec<_> = self.languages.census().languages;
        let adapters: Vec<_> = adapters.into_iter().map(Adapter::from).collect();
        let states_types = adapters.iter().filter(|adapter| adapter.types);
        let states_types: BTreeSet<_> = states_types.map(|adapter| &adapter.language).collect();
        let expected = languages.keys().map(|language: &Language| {
            let level = if states_types.contains(language) {
                CoverageLevel::Declared
            } else {
                CoverageLevel::Syntax
            };
            (language.clone(), level)
        });
        let expected = expected.collect();
        Ok(Census {
            root: self.repo.root.clone(),
            revision: listing.revision,
            layer: listing.layer,
            selection: listing.selection,
            languages,
            packages: listing.packages,
            adapters,
            expected,
            excluded: self.selection.excluded(),
            unread,
            gaps: listing.gaps,
        })
    }
}

/// The ending of a name, or all of it when it has none.
fn ending(name: &str) -> String {
    let ending = name.rsplit_once('.').map(|(_, ending)| ending);
    ending.map_or_else(|| name.to_owned(), str::to_ascii_lowercase)
}

impl ViewSource for Files<'_> {
    fn list(&self) -> std::result::Result<Listing, SourceError> {
        Ok(self.listing()?)
    }

    fn read(&self, file: &ListedFile) -> std::result::Result<Vec<u8>, SourceError> {
        Ok(self.text(&file.path)?)
    }

    fn is_still(&self, _listing: &Listing) -> std::result::Result<bool, SourceError> {
        Ok(self.are_still()?)
    }
}
