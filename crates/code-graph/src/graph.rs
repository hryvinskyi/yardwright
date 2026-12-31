//! The graph of one checkout.

use std::collections::{BTreeMap, BTreeSet};
use std::iter;
use std::path::Path;
use std::sync::Arc;

use serde::Serialize;
use yw_code_engine::EngineError;
use yw_code_languages::Languages;
use yw_code_model::adapter::Operation;
use yw_code_model::digest::Digest;
use yw_code_model::names::{Language, RepositoryId};
use yw_code_model::publication::Requirements;
use yw_code_model::reader::{CoverageLevel, GapScope, GraphReader};
use yw_code_model::snapshot::Shelf;
use yw_code_store::{CoveredAt, Reader, Store, StoreError, SyncReport, ViewKey, ViewStatus};

use crate::base::{commit_under, levels};
use crate::cache::Cache;
use crate::census::Census;
use crate::documents::from_kept;
use crate::error::{Error, Result};
use crate::extractor::Adapters;
use crate::git::Repo;
use crate::ports::AdapterHost;
use crate::programs::Programs;
use crate::source::Files;
use crate::status::{Below, Kept, Status, below, is_current};
use crate::view::{Fixed, View};

/// The name under which a machine keeps the code of a checkout. Which project and which repository of a
/// team it belongs to is not known here.
const LOCAL: &str = "local";

/// How many commits are kept of those that were asked about, beside the one at `HEAD`.
const MOST_COMMITS: usize = 8;

/// How often a kept view is looked for that others give up meanwhile.
const MOST_TRIES: usize = 3;

/// The code of one checkout: its files as Git tells of them, what was learned of them before, and the
/// questions to it. Clones share what is kept.
#[derive(Clone)]
pub struct Graph {
    pub(crate) repo: Repo,
    pub(crate) languages: Arc<Languages>,
    pub(crate) programs: Arc<Programs>,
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
        Self::opened(directory, cache, languages, None)
    }

    /// The same, with the programs outside that a person allowed on this machine. None is started
    /// before it is needed, and all of them end with the last clone.
    ///
    /// # Errors
    /// Those of [`Graph::open`].
    pub fn open_with(
        directory: &Path,
        cache: Option<&Path>,
        languages: Languages,
        host: Box<dyn AdapterHost>,
    ) -> Result<Self> {
        Self::opened(directory, cache, languages, Some(host))
    }

    fn opened(
        directory: &Path,
        cache: Option<&Path>,
        languages: Languages,
        host: Option<Box<dyn AdapterHost>>,
    ) -> Result<Self> {
        let repo = Repo::discover(directory)?;
        let programs = Arc::new(Programs::of(&repo.root, host));
        Ok(Self {
            languages: Arc::new(programs.reading(languages)),
            programs,
            repo,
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
        self.files(&self.fix(view)?)?.census()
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
        let (files, did) = self.brought(&view)?;
        self.told(&view, &files, did, required)
    }

    /// The same, with every file parsed anew.
    ///
    /// # Errors
    /// Those of [`Graph::synchronise`].
    pub fn rebuild(&self, view: &View) -> Result<Synchronised> {
        let view = self.fix(view)?;
        let is_new = self.is_new(&view)?;
        let (files, did) = self.with_programs(|| {
            let files = self.files(&view)?;
            let _turn = self.programs.look_at(&files);
            let store = self.cache.store()?;
            let did = store.rebuild(
                &self.key(&view),
                &files,
                &Adapters::of(&self.languages),
                &self.programs.allowed(),
            );
            Ok((files, did.map_err(|error| self.cache.failed(error))?))
        })?;
        self.take_documents(&view, &files)?;
        self.forget_for(is_new, &[&view])?;
        self.told(&view, &files, did, &Requirements::default())
    }

    /// What is kept of a view, and whether it is still what the checkout holds. Nothing is written.
    ///
    /// # Errors
    /// [`Error`] when the files or the cache cannot be read.
    pub fn status(&self, view: &View) -> Result<Status> {
        let view = self.fix(view)?;
        let files = self.files(&view)?;
        let (kept, current) = match self.kept(&view)? {
            Some((status, reader)) => {
                let adapters = Adapters::of(&self.languages);
                let base = self.base_of(&view, &files)?;
                let is_allowed = self.programs.allows_all(&reader)?
                    && match &base {
                        // What was restored has the word of the publisher's programs, which this machine
                        // need not allow.
                        Some(base) if !base.is_restored() => {
                            self.programs.allows_all(base.reader())?
                        }
                        Some(_) | None => true,
                    };
                let current = is_allowed && is_current(&status, &reader, &files, &view, &adapters)?;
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
            unasked: self.unasked(&files),
        })
    }

    /// The operations that no program does, for each language of these files. That files are read without
    /// a program needs no word.
    fn unasked(&self, files: &Files<'_>) -> BTreeMap<Language, Vec<Operation>> {
        if self.programs.all().is_empty() {
            return BTreeMap::new();
        }
        let read = files.selection().files.values();
        let languages: BTreeSet<&Language> = read
            .filter_map(|chosen| chosen.language.as_ref())
            .filter(|language| **language != Language::text())
            .collect();
        let unasked = languages.into_iter().map(|language| {
            let is_unasked = |operation: &Operation| {
                *operation != Operation::Facts
                    && self.programs.that_does(*operation, language).is_none()
            };
            let operations = Operation::ALL.into_iter().filter(is_unasked);
            (language.clone(), operations.collect())
        });
        unasked
            .filter(|(_, operations): &(_, Vec<_>)| !operations.is_empty())
            .collect()
    }

    /// Brings a view up to date and deletes every other one but the restored snapshot that it lies on,
    /// with what builds said of them.
    ///
    /// # Errors
    /// Those of [`Graph::synchronise`].
    pub fn prune(&self, view: &View) -> Result<Synchronised> {
        let view = self.fix(view)?;
        let (files, did) = self.brought(&view)?;
        // What lends its facts to the view belongs to it.
        let lender = self.lender_of(&view)?;
        let kept: Vec<_> = iter::once(self.key(&view)).chain(lender).collect();
        self.cache
            .store()?
            .prune(&kept)
            .map_err(|error| self.cache.failed(error))?;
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

    /// The files that a view has now, once the kept view holds them.
    pub(crate) fn brought<'g>(&'g self, view: &'g Fixed) -> Result<(Files<'g>, SyncReport)> {
        self.brought_for(view, &[])
    }

    /// The same for a question about several views. What is brought in for one of them takes the place
    /// of none of the others.
    pub(crate) fn brought_for<'g>(
        &'g self,
        view: &'g Fixed,
        asked: &[&Fixed],
    ) -> Result<(Files<'g>, SyncReport)> {
        let is_new = self.is_new(view)?;
        let brought = self.with_programs(|| {
            let files = self.files(view)?;
            let did = self.take_in(view, &files)?;
            Ok((files, did))
        })?;
        let stay: Vec<&Fixed> = asked.iter().copied().chain([view]).collect();
        self.forget_for(is_new, &stay)?;
        Ok(brought)
    }

    /// Whether a view is a commit of which nothing is kept yet.
    fn is_new(&self, view: &Fixed) -> Result<bool> {
        match view {
            Fixed::Working | Fixed::Staged => Ok(false),
            Fixed::Revision(_) => Ok(self.kept_reader(view)?.is_none()),
        }
    }

    /// Once a new commit was brought in, gives up the one that was asked about longest ago. The commit
    /// at `HEAD` stays whenever that was: local files take from it what builds and reports said. So do the
    /// views that the question is about: that they were asked about is not noted while others write.
    fn forget_for(&self, is_new: bool, asked: &[&Fixed]) -> Result<()> {
        if !is_new {
            return Ok(());
        }
        let head = Fixed::Revision(self.repo.head()?);
        let stay = asked.iter().copied().chain([&head]);
        let stay: Vec<ViewKey> = stay.map(|view| self.key(view)).collect();
        let store = self.cache.store()?;
        match store.forget_revisions(&self.shelf, MOST_COMMITS, &stay) {
            // The next new commit takes it along.
            Ok(_) | Err(StoreError::Busy) => Ok(()),
            Err(error) => Err(self.cache.failed(error)),
        }
    }

    pub(crate) fn files<'g>(&'g self, view: &'g Fixed) -> Result<Files<'g>> {
        let files = Files::of(&self.repo, &self.languages, view)?;
        Ok(files.without(self.programs.gaps()))
    }

    /// Does work that may read files. When a program gave out meanwhile the work is done once more, and
    /// the files are read as if there were no such program. Each program gives out at most once.
    pub(crate) fn with_programs<T>(&self, work: impl Fn() -> Result<T>) -> Result<T> {
        loop {
            let before = self.programs.outages();
            let done = work();
            if done.is_ok() || self.programs.outages() == before {
                return done;
            }
        }
    }

    /// Makes the kept view hold these files of it. This machine wrote every view that is kept here, so
    /// that in each of them only the word of programs counts that are allowed on it.
    fn take_in(&self, view: &Fixed, files: &Files<'_>) -> Result<SyncReport> {
        self.take_in_under(view, files)?;
        let _turn = self.programs.look_at(files);
        let lender = self.lender_of(view)?;
        let store = self.cache.store()?;
        let read = files.hear_documents(|key| {
            let said = store.said_by_document(&self.shelf, key);
            let said = said.map_err(|error| self.cache.failed(error))?;
            Ok(said.as_deref().and_then(from_kept))
        })?;
        let adapters = Adapters::of(&self.languages);
        let did = store.synchronise_own(
            &self.key(view),
            lender.as_ref(),
            files,
            &adapters,
            &self.programs.allowed(),
        );
        let did = did.map_err(|error| self.cache.failed(error))?;
        if !read.is_empty() {
            match store.keep_said(&self.shelf, &read) {
                // The next question reads them again.
                Ok(()) | Err(StoreError::Busy) => {}
                Err(error) => return Err(self.cache.failed(error)),
            }
        }
        self.take_documents(view, files)?;
        Ok(did)
    }

    /// Brings the commit that local files lie on up to date when a program spoke of it that is not
    /// allowed: what was said of the commit counts for the local files too.
    fn take_in_under(&self, view: &Fixed, files: &Files<'_>) -> Result<()> {
        let Some(commit) = commit_under(view, files) else {
            return Ok(());
        };
        let is_allowed = match self.kept_reader(&commit)? {
            Some(reader) => self.programs.allows_all(&reader)?,
            None => true,
        };
        if !is_allowed {
            self.take_in(&commit, &self.files(&commit)?)?;
        }
        Ok(())
    }

    /// Writes what the documents say when it is not what the view has. The code decides on it too, so
    /// that it is looked at again whichever file changed.
    fn take_documents(&self, view: &Fixed, files: &Files<'_>) -> Result<()> {
        let Some(reader) = self.kept_reader(view)? else {
            // Others gave the view up by now. Whoever reads it brings it in once more, with these.
            return Ok(());
        };
        let interfaces = files.documents()?.over(&reader)?;
        let is_kept = *reader.interfaces().map_err(EngineError::from)? == *interfaces;
        // A store in memory is not written to while somebody reads it.
        drop(reader);
        if is_kept {
            return Ok(());
        }
        let store = self.cache.store()?;
        match store.replace_interfaces(&self.key(view), &interfaces) {
            Ok(()) | Err(StoreError::NoView) => Ok(()),
            Err(error) => Err(self.cache.failed(error)),
        }
    }

    /// Writes something to a view that was read before, for a question that is about others too. Another
    /// process may have given the view up since. It is brought in once more then, and takes the place of
    /// none of the others.
    ///
    /// # Errors
    /// Those of writing, and those of [`Graph::readers`].
    pub(crate) fn write_to<T>(
        &self,
        view: &Fixed,
        others: &[&Fixed],
        write: impl Fn(&Store, &ViewKey) -> std::result::Result<T, StoreError>,
    ) -> Result<T> {
        let key = self.key(view);
        let store = self.cache.store()?;
        let mut written = write(store, &key);
        for _ in 1..MOST_TRIES {
            if !matches!(written, Err(StoreError::NoView)) {
                break;
            }
            // A store in memory cannot be written while it is read.
            drop(self.reader_for(view, others)?);
            written = write(store, &key);
        }
        written.map_err(|error| self.cache.failed(error))
    }

    /// The view as it is kept, whatever is written meanwhile. It has to be brought in before.
    ///
    /// # Errors
    /// As [`Graph::readers`].
    pub(crate) fn reader(&self, view: &Fixed) -> Result<Reader> {
        self.reader_for(view, &[])
    }

    /// The same for a question about several views. When the view has to be brought in once more, it takes
    /// the place of none of the others.
    ///
    /// # Errors
    /// As [`Graph::readers`].
    pub(crate) fn reader_for(&self, view: &Fixed, others: &[&Fixed]) -> Result<Reader> {
        let [reader] = self.readers_beside([view], others)?;
        Ok(reader)
    }

    /// The same for all views of a question. Another process gives up views for its own questions, and
    /// may have deleted one since it was brought in. It is brought in once more then.
    ///
    /// # Errors
    /// [`StoreError::NoView`] when one of them is gone each time that it is looked for, and those of
    /// bringing a view in.
    pub(crate) fn readers<const VIEWS: usize>(
        &self,
        views: [&Fixed; VIEWS],
    ) -> Result<[Reader; VIEWS]> {
        self.readers_beside(views, &[])
    }

    fn readers_beside<const VIEWS: usize>(
        &self,
        views: [&Fixed; VIEWS],
        others: &[&Fixed],
    ) -> Result<[Reader; VIEWS]> {
        let asked: Vec<&Fixed> = views.iter().chain(others).copied().collect();
        for round in 0..MOST_TRIES {
            if round > 0 {
                for view in views {
                    self.brought_for(view, &asked)?;
                }
            }
            let kept = views.iter().map(|view| self.kept_reader(view));
            let kept: Vec<Reader> = kept.filter_map(Result::transpose).collect::<Result<_>>()?;
            // Those that are there end here when one is missing: a store in memory cannot be written
            // while somebody reads it.
            if let Ok(readers) = kept.try_into() {
                return Ok(readers);
            }
        }
        Err(self.cache.failed(StoreError::NoView))
    }

    /// The view as it is kept; none when nothing is kept of it. Nothing is made for it.
    pub(crate) fn kept_reader(&self, view: &Fixed) -> Result<Option<Reader>> {
        let Some(store) = self.cache.kept()? else {
            return Ok(None);
        };
        match store.reader(&self.key(view)) {
            Ok(reader) => Ok(Some(reader)),
            Err(StoreError::NoView) => Ok(None),
            Err(error) => Err(self.cache.failed(error)),
        }
    }

    fn kept(&self, view: &Fixed) -> Result<Option<(ViewStatus, Reader)>> {
        let Some(store) = self.cache.kept()? else {
            return Ok(None);
        };
        let status = store.status(&self.key(view));
        match status.map_err(|error| self.cache.failed(error))? {
            Some(status) => Ok(self.kept_reader(view)?.map(|reader| (status, reader))),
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
