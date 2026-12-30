//! A question over several repositories.

use std::collections::BTreeSet;

use yw_code_model::answer::{Answer, Continuation, Exploration, FoundBy, Impact};
use yw_code_model::digest::{Digest, Digester};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::RepositoryId;
use yw_code_model::reader::{GraphReader, SymbolId};
use yw_code_model::snapshot::Version;

use crate::delta::Delta;
use crate::engine::Engine;
use crate::error::EngineError;
use crate::impact::impact_beside;
use crate::limits::Limits;
use crate::question::Question;
use crate::telling::MOST_VISITED;

/// One repository that questions are asked of, and others into which the answers go on.
///
/// A name leads from one repository into another only where the one is built from a package that the
/// other declares, or where documents of both describe one operation. An equal name joins nothing.
pub struct Federation<'a, R: GraphReader + ?Sized> {
    home: Engine<'a, R>,
    beside: Beside<'a, R>,
}

/// The repositories into which an answer goes on.
pub(crate) struct Beside<'a, R: ?Sized> {
    /// Their graphs, in the order of their names.
    pub readers: Vec<&'a R>,
    /// Those that were named and of which there is no graph.
    missing: BTreeSet<RepositoryId>,
}

impl<R: ?Sized> Default for Beside<'_, R> {
    fn default() -> Self {
        Self {
            readers: Vec::new(),
            missing: BTreeSet::new(),
        }
    }
}

impl<'a, R: GraphReader + ?Sized> Federation<'a, R> {
    /// The repository of an engine with others beside it, one snapshot of each. Each graph has to be
    /// one that shows only what the caller may read.
    ///
    /// # Errors
    /// [`EngineError::RepositoryTwice`] when two of them are of one repository.
    pub fn new(home: Engine<'a, R>, mut others: Vec<&'a R>) -> Result<Self, EngineError> {
        others.sort_by(|one, other| name_of(*one).cmp(name_of(*other)));
        let mut names = BTreeSet::from([name_of(home.reader())]);
        if !others.iter().all(|other| names.insert(name_of(*other))) {
            return Err(EngineError::RepositoryTwice);
        }
        Ok(Self {
            home,
            beside: Beside {
                readers: others,
                missing: BTreeSet::new(),
            },
        })
    }

    /// Says of a repository that it was asked for and that there is no graph of it, or none that
    /// the caller may read: the answers tell both alike.
    #[must_use]
    pub fn without(mut self, repository: RepositoryId) -> Self {
        self.beside.missing.insert(repository);
        self
    }

    /// What stands around the definitions that a question names, as [`Engine::explore`] tells it,
    /// where the walk goes on into the other repositories. The definitions themselves are looked for
    /// only in the one that is asked.
    ///
    /// # Errors
    /// [`EngineError`] when the continuation is not one of this question over these snapshots, or
    /// the question could not be answered.
    pub fn explore(
        &self,
        question: &Question,
        more_roots: &[(SymbolId, FoundBy)],
        limits: &Limits,
        more: Option<&Continuation>,
    ) -> Result<Answer<Exploration>, EngineError> {
        let asked = (question, more_roots);
        self.home
            .explore_beside(&self.beside, asked, limits, more, MOST_VISITED)
    }

    /// What changed since an older state of the repository that is asked, as [`crate::impact`] tells
    /// it, and who depends on it in all of them.
    ///
    /// # Errors
    /// [`EngineError`] when the continuation is not one of this change, or the question could not be
    /// answered.
    pub fn impact(
        &self,
        before: &Engine<'_, R>,
        delta: &Delta,
        limits: &Limits,
        more: Option<&Continuation>,
    ) -> Result<Answer<Impact>, EngineError> {
        impact_beside(&self.beside, (before, &self.home), delta, limits, more)
    }
}

impl<R: GraphReader + ?Sized> Beside<'_, R> {
    /// The versions that an answer names beside its own.
    pub fn versions(&self) -> Vec<Version> {
        let readers = self.readers.iter();
        readers.map(|reader| reader.version().clone()).collect()
    }

    /// The snapshots that an answer rests on, those of the repository that is asked first.
    pub fn snapshots<'s>(&self, own: impl IntoIterator<Item = &'s Version>) -> Vec<Digest> {
        let own = own.into_iter().map(|version| version.snapshot);
        let others = self.readers.iter().map(|reader| reader.version().snapshot);
        own.chain(others).collect()
    }

    /// The digest of a question with the repositories that were asked for and are not here.
    pub fn asked(&self, question: Digest) -> Digest {
        if self.missing.is_empty() {
            return question;
        }
        let mut digester = Digester::new();
        digester.part(question.as_bytes());
        for repository in &self.missing {
            digester.part(repository.as_str().as_bytes());
        }
        digester.finish()
    }

    /// What is not known because repositories are not here.
    pub fn gaps(&self) -> Vec<Gap> {
        let missing = self.missing.iter();
        missing
            .map(|repository| Gap {
                repository: Some(repository.clone()),
                ..Gap::new(GapReason::NoSnapshot)
            })
            .collect()
    }
}

fn name_of<R: GraphReader + ?Sized>(reader: &R) -> &RepositoryId {
    &reader.version().repository
}
