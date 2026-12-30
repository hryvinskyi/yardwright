//! The graph of one checkout.

use std::path::Path;
use std::sync::Arc;

use serde::Serialize;
use yw_code_engine::EngineError;
use yw_code_languages::Languages;
use yw_code_model::digest::Digest;
use yw_code_model::names::RepositoryId;
use yw_code_model::publication::Requirements;
use yw_code_model::reader::{CoverageLevel, GapScope, GraphReader};
use yw_code_model::snapshot::Shelf;
use yw_code_store::{CoveredAt, Reader, SyncReport, ViewKey, ViewStatus};

use crate::base::levels;
use crate::cache::Cache;
use crate::census::Census;
use crate::error::{Error, Result};
use crate::extractor::Adapters;
use crate::git::Repo;
use crate::source::Files;
use crate::status::{Below, Kept, Status, below, is_current};
use crate::view::{Fixed, View};

/// The name under which a machine keeps the code of a checkout. Which project and which repository of a
/// team it belongs to is not known here.
const LOCAL: &str = "local";

/// The code of one checkout: its files as Git tells of them, what was learned of them before, and the
/// questions to it. Clones share what is kept.
#[derive(Clone)]
pub struct Graph {
    pub(crate) repo: Repo,
    pub(crate) languages: Arc<Languages>,
    cache: Arc<Cache>,
    shelf: Shelf,
}

/// What bringing a view up to date did, and what is kept now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Synchronised {
    /// What was done this time. In JSON its keys stand beside `kept`.
    #[serde(flatten)]
    pub did: SyncReport,
    /// The view as it is kept.
    pub kept: Kept,
    /// The files that are covered below what was required.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub below: Vec<Below>,
}

/// The name of a checkout on this machine, by which its cache is told from that of every other one: two
/// working trees of one repository have two.
///
/// # Errors
/// [`Error::Git`] when the directory is in no checkout.
pub fn worktree_key(directory: &Path) -> Result<String> {
    let repo = Repo::discover(directory)?;
    let mut paths = repo.root.as_os_str().as_encoded_bytes().to_vec();
    paths.push(0);
    paths.extend(repo.directory.as_os_str().as_encoded_bytes());
    Ok(Digest::of(&paths).to_string())
}

impl Graph {
    /// The graph of the checkout that holds a directory. What it learns is kept in the directory of the
    /// cache, which is made when there is something to keep; without one it is kept in memory and ends
    /// with the last clone.
    ///
    /// # Errors
    /// [`Error::Git`] when the directory is in no checkout.
    pub fn open(directory: &Path, cache: Option<&Path>, languages: Languages) -> Result<Self> {
        Ok(Self {
            repo: Repo::discover(directory)?,
            languages: Arc::new(languages),
            cache: Arc::new(Cache::new(cache)),
            shelf: Shelf {
                project: LOCAL.to_owned(),
                // The constant is a name, so that there is no error to choose a better word for.
                repository: RepositoryId::parse(LOCAL).map_err(|_| Error::Git)?,
            },
        })
    }

    /// The root of the checkout.
    pub fn root(&self) -> &Path {
        &self.repo.root
    }

    /// The languages and the ecosystems that are read.
    pub fn languages(&self) -> &Languages {
        &self.languages
    }

    /// What would be read of a view. Nothing is parsed and nothing is written.
    ///
    /// # Errors
    /// [`Error`] when the files cannot be listed.
    pub fn census(&self, view: &View) -> Result<Census> {
        Files::of(&self.repo, &self.languages, &self.fix(view)?)?.census()
    }

    /// Makes the kept view hold the files that the view has now. Only what is new is parsed.
    ///
    /// # Errors
    /// [`Error`] when the files cannot be read or the cache cannot be written. The view stays as it
    /// was then.
    pub fn synchronise(&self, view: &View) -> Result<Synchronised> {
        self.synchronise_requiring(view, &Requirements::default())
    }

    /// The same, and says which files are covered below a level.
    ///
    /// # Errors
    /// Those of [`Graph::synchronise`]. That a file falls short is none.
    pub fn synchronise_requiring(
        &self,
        view: &View,
        required: &Requirements,
    ) -> Result<Synchronised> {
        let view = self.fix(view)?;
        let files = self.files(&view)?;
        let did = self.take_in(&view, &files)?;
        self.told(&view, &files, did, required)
    }

    /// The same, with every file parsed anew.
    ///
    /// # Errors
    /// Those of [`Graph::synchronise`].
    pub fn rebuild(&self, view: &View) -> Result<Synchronised> {
        let view = self.fix(view)?;
        let files = Files::of(&self.repo, &self.languages, &view)?;
        let did = self
            .cache
            .store()?
            .rebuild(&self.key(&view), &files, &Adapters(&self.languages))
            .map_err(|error| self.cache.failed(error))?;
        self.take_documents(&view, &files)?;
        self.told(&view, &files, did, &Requirements::default())
    }

    /// What is kept of a view, and whether it is still what the checkout holds. Nothing is written.
    ///
    /// # Errors
    /// [`Error`] when the files or the cache cannot be read.
    pub fn status(&self, view: &View) -> Result<Status> {
        let view = self.fix(view)?;
        let files = Files::of(&self.repo, &self.languages, &view)?;
        let (kept, current) = match self.kept(&view)? {
            Some((status, reader)) => {
                let adapters = Adapters(&self.languages);
                let current = is_current(&status, &reader, &files, &view, &adapters)?;
                let base = self.base_of(&view, &files)?;
                let levels = levels(&reader, base.as_ref())?;
                (Some(self.describe(status, &reader, &levels)?), current)
            }
            None => (None, false),
        };
        Ok(Status {
            root: self.repo.root.clone(),
            revision: files.selection().revision.clone(),
            layer: view.layer(),
            current,
            kept,
            cache: self.cache.file(),
        })
    }

    /// Brings a view up to date and deletes every other one, with what builds said of them, and what
    /// earlier versions of this program kept.
    ///
    /// # Errors
    /// Those of [`Graph::synchronise`].
    pub fn prune(&self, view: &View) -> Result<Synchronised> {
        let view = self.fix(view)?;
        let files = self.files(&view)?;
        let did = self.take_in(&view, &files)?;
        self.cache
            .store()?
            .prune(&[self.key(&view)])
            .map_err(|error| self.cache.failed(error))?;
        self.cache.delete_earlier()?;
        self.told(&view, &files, did, &Requirements::default())
    }

    pub(crate) fn fix(&self, view: &View) -> Result<Fixed> {
        Ok(match view {
            View::Working => Fixed::Working,
            View::Staged => Fixed::Staged,
            View::Revision(name) => Fixed::Revision(self.repo.revision(name)?),
        })
    }

    pub(crate) fn key(&self, view: &Fixed) -> ViewKey {
        ViewKey {
            shelf: self.shelf.clone(),
            name: view.name(),
        }
    }

    pub(crate) fn cache(&self) -> &Cache {
        &self.cache
    }

    pub(crate) fn bring_up_to_date(&self, view: &Fixed) -> Result<SyncReport> {
        self.take_in(view, &self.files(view)?)
    }

    pub(crate) fn files<'g>(&'g self, view: &'g Fixed) -> Result<Files<'g>> {
        Files::of(&self.repo, &self.languages, view)
    }

    /// Makes the kept view hold these files of it.
    pub(crate) fn take_in(&self, view: &Fixed, files: &Files<'_>) -> Result<SyncReport> {
        let did = self
            .cache
            .store()?
            .synchronise(&self.key(view), None, files, &Adapters(&self.languages))
            .map_err(|error| self.cache.failed(error))?;
        self.take_documents(view, files)?;
        Ok(did)
    }

    /// Writes what the documents say when it is not what the view has. The code decides on it too, so
    /// that it is looked at again whichever file changed.
    fn take_documents(&self, view: &Fixed, files: &Files<'_>) -> Result<()> {
        let reader = self.reader(view)?;
        let interfaces = files.documents()?.over(&reader)?;
        let is_kept = *reader.interfaces().map_err(EngineError::from)? == *interfaces;
        // A store in memory is not written to while somebody reads it.
        drop(reader);
        if is_kept {
            return Ok(());
        }
        let store = self.cache.store()?;
        store
            .replace_interfaces(&self.key(view), &interfaces)
            .map_err(|error| self.cache.failed(error))
    }

    /// The view as it is kept, whatever is written meanwhile.
    pub(crate) fn reader(&self, view: &Fixed) -> Result<Reader> {
        let reader = self.cache.store()?.reader(&self.key(view));
        reader.map_err(|error| self.cache.failed(error))
    }

    fn kept(&self, view: &Fixed) -> Result<Option<(ViewStatus, Reader)>> {
        let Some(store) = self.cache.kept()? else {
            return Ok(None);
        };
        let status = store.status(&self.key(view));
        match status.map_err(|error| self.cache.failed(error))? {
            Some(status) => Ok(Some((status, self.reader(view)?))),
            None => Ok(None),
        }
    }

    fn describe(&self, status: ViewStatus, reader: &Reader, levels: &[CoveredAt]) -> Result<Kept> {
        let mut coverage = reader.coverage().map_err(EngineError::from)?;
        coverage.languages.clear();
        for file in levels {
            let language = coverage.languages.entry(file.language.clone()).or_default();
            match file.level {
                CoverageLevel::Syntax => language.syntax += 1,
                CoverageLevel::Declared => language.declared += 1,
                CoverageLevel::Semantic => language.semantic += 1,
            }
        }
        let gaps = reader.gaps(GapScope::Everything, usize::MAX);
        Ok(Kept::new(
            status,
            coverage,
            &gaps.map_err(EngineError::from)?,
        ))
    }

    fn told(
        &self,
        view: &Fixed,
        files: &Files<'_>,
        did: SyncReport,
        required: &Requirements,
    ) -> Result<Synchronised> {
        // Somebody else may have deleted the view since it was written.
        let (status, reader) = self.kept(view)?.ok_or(Error::Moved)?;
        let base = self.base_of(view, files)?;
        let levels = levels(&reader, base.as_ref())?;
        let kept = self.describe(status, &reader, &levels)?;
        Ok(Synchronised {
            did,
            kept,
            below: below(levels, required),
        })
    }
}
