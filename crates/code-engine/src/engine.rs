//! The questions, and the forms of their answers.

use std::collections::BTreeSet;
use std::rc::Rc;

use yw_code_model::answer::{Answer, Exploration, TypeAnswer};
use yw_code_model::digest::Digest;
use yw_code_model::evidence::{Confidence, Evidence, Relation};
use yw_code_model::facts::{DeclarationKind, Visibility};
use yw_code_model::gaps::{Gap, StopReason};
use yw_code_model::names::RelativePath;
use yw_code_model::reader::{
    Budget, DeclarationRow, GraphReader, ReferenceId, ReferenceRow, Resolution, SymbolId, Used,
};

use crate::error::EngineError;
use crate::evaluation::Evaluation;
use crate::memory::Memory;
use crate::question::Question;
use crate::roots::ByWords;
use crate::scope::Scope;

/// Answers questions to one snapshot of a graph.
pub struct Engine<'a, R: GraphReader + ?Sized> {
    reader: &'a R,
    budget: &'a dyn Budget,
    scope: Digest,
    is_restricted: bool,
    /// What its questions read. The snapshot stands still, so that it is true for as long as the
    /// engine is there.
    memory: Rc<Memory>,
}

/// A definition that may run in place of another one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Implementation {
    /// The definition.
    pub declaration: DeclarationRow,
    /// Whether it is there for tests only.
    pub test: bool,
    /// What decides that this one runs.
    pub chosen_by: String,
    /// How sure it is that it fulfils or replaces the other.
    pub confidence: Confidence,
    /// What says so.
    pub evidence: Vec<Evidence>,
}

/// Some of the places that use a definition, in the order of their files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Uses {
    /// The uses that are proven.
    pub proven: Vec<Use>,
    /// The uses that lead to the definition or to something else.
    pub possible: Vec<Use>,
    /// The places of that name which may be uses, for all that is known. They are none that count.
    pub unresolved: Vec<Unresolved>,
    /// Where the name stands and no reference covers it. Only the first part of an answer tells it.
    pub hidden: Hidden,
    /// Behind which reference the next part begins; none when this is the last one. A part may hold
    /// nothing and still have another behind it.
    pub next: Option<ReferenceId>,
    /// The limit that ended this part before it was full.
    pub stopped: Option<StopReason>,
}

/// A place that uses a definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Use {
    /// The place.
    pub reference: ReferenceRow,
    /// How what stands there is related to the definition.
    pub relation: Relation,
    /// What says so.
    pub evidence: Vec<Evidence>,
    /// What was not known on the way.
    pub gaps: Vec<Gap>,
}

/// A place that names something of which it is not known what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unresolved {
    /// The place.
    pub reference: ReferenceRow,
    /// Why it is not known.
    pub gaps: Vec<Gap>,
}

/// The files that hold a name where no reference covers it, as inside a macro call.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hidden {
    /// The files, in the order of their paths.
    pub files: Vec<RelativePath>,
    /// The files that hold it and that nothing reads, in the order of their paths.
    pub unread: Vec<RelativePath>,
    /// Whether there are more.
    pub more: bool,
    /// That the words of some files are not known here, so that these may hold it too.
    pub unknown: Option<Gap>,
}

impl<'a, R: GraphReader + ?Sized> Engine<'a, R> {
    /// Answers over a snapshot for as long as the budget allows.
    pub fn new(reader: &'a R, budget: &'a dyn Budget) -> Self {
        Self {
            reader,
            budget,
            scope: Digest::from_bytes([0; 32]),
            is_restricted: false,
            memory: Rc::default(),
        }
    }

    /// Says by a digest what the one who asks may see. An answer goes on only for the same one.
    #[must_use]
    pub fn seen_by(self, scope: Digest) -> Self {
        Self { scope, ..self }
    }

    /// Answers for a caller who may read this much of the project. The scope hides nothing by itself:
    /// the graph has to be one that shows only what is open. The answers go on only for the same
    /// scope, and say whether anything of the project is closed.
    #[must_use]
    pub fn within(self, scope: &Scope) -> Self {
        Self {
            scope: scope.digest(),
            is_restricted: scope.is_restricted(),
            ..self
        }
    }

    /// The answer with the word whether anything of the project is closed.
    fn told<T>(&self, mut answer: Answer<T>) -> Answer<T> {
        answer.restricted = self.is_restricted;
        answer
    }

    /// Where a reference leads.
    ///
    /// # Errors
    /// [`EngineError`] when there is no such reference, or the question could not be answered.
    pub fn target_of(&self, reference: ReferenceId) -> Result<Resolution, EngineError> {
        let question = self.question();
        if let Some(kept) = question.lookups.kept(reference)? {
            return Ok(kept);
        }
        let row = question
            .lookups
            .reference(reference)?
            .ok_or(EngineError::NoSuchReference)?;
        let resolution = question.resolve(&row)?;
        question.lookups.keep(resolution)
    }

    /// The definition whose name stands at an offset, or those that the name there leads to.
    ///
    /// # Errors
    /// [`EngineError`] when the snapshot has no such place, or the question could not be answered.
    pub fn declaration_at(
        &self,
        path: &RelativePath,
        offset: u32,
    ) -> Result<Answer<Exploration>, EngineError> {
        let answer = self.question().definition_there(path, offset)?;
        Ok(self.told(answer))
    }

    /// The definitions of a name, wherever they stand. Nothing is said of who uses which.
    ///
    /// # Errors
    /// [`EngineError`] when the question could not be answered.
    pub fn declarations_named(&self, name: &str) -> Result<Answer<Exploration>, EngineError> {
        let answer = self.question().definitions_named(name)?;
        Ok(self.told(answer))
    }

    /// The types of what stands at an offset: of a definition, of a use of one, or of a local
    /// variable.
    ///
    /// # Errors
    /// [`EngineError`] when the snapshot has no such place, or the question could not be answered.
    pub fn type_at(
        &self,
        path: &RelativePath,
        offset: u32,
    ) -> Result<Answer<TypeAnswer>, EngineError> {
        let answer = self.question().type_there(path, offset)?;
        Ok(self.told(answer))
    }

    /// Who uses a definition: what stands behind the reference `after`, from at most `most` places
    /// that may.
    ///
    /// # Errors
    /// [`EngineError`] when there is no such definition, or the question could not be answered.
    pub fn uses_of(
        &self,
        symbol: SymbolId,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Uses, EngineError> {
        self.users(symbol, after, most)
    }

    /// The definitions that the words of a question lead to, the best match first; none when the
    /// question names a definition or has something that can only be a name. Likeness has no place
    /// there.
    ///
    /// # Errors
    /// [`EngineError::TooManyNames`] when more words name definitions than a question may have names,
    /// and another [`EngineError`] when the question could not be answered.
    pub fn by_words(&self, question: &Question) -> Result<Option<ByWords>, EngineError> {
        self.question().by_words(question)
    }

    /// What may run where a definition is called, those for tests last.
    ///
    /// # Errors
    /// [`EngineError`] when there is no such definition, or the question could not be answered.
    pub fn implementations_of(&self, symbol: SymbolId) -> Result<Vec<Implementation>, EngineError> {
        self.replacements(symbol)
    }

    /// The same, with everything that the answer rests on. It holds until one of these changes.
    ///
    /// # Errors
    /// Those of [`Engine::implementations_of`].
    pub fn implementations_with_grounds(
        &self,
        symbol: SymbolId,
    ) -> Result<(Vec<Implementation>, BTreeSet<Used>), EngineError> {
        self.memory.noting(|| self.replacements(symbol))
    }

    /// The definition of a name that a document leads to; none when there is not exactly one. What
    /// is there for tests only does not count, and with `is_offered` neither does what is not public.
    ///
    /// # Errors
    /// [`EngineError`] when the question could not be answered.
    pub fn definition_named(
        &self,
        name: &str,
        is_offered: bool,
    ) -> Result<Option<DeclarationRow>, EngineError> {
        let question = self.question();
        let named = question.lookups.named(name, |row| {
            let is_code = match row.declaration.kind {
                DeclarationKind::Module | DeclarationKind::Implementation => false,
                DeclarationKind::Function
                | DeclarationKind::Method
                | DeclarationKind::Field
                | DeclarationKind::Constant
                | DeclarationKind::Type
                | DeclarationKind::Interface
                | DeclarationKind::Trait
                | DeclarationKind::Enum
                | DeclarationKind::Variant
                | DeclarationKind::Alias
                | DeclarationKind::Other => true,
            };
            is_code && (!is_offered || row.declaration.visibility == Visibility::Public)
        })?;
        let mut only = None;
        for row in named.rows {
            if row.declaration.test || question.is_for_tests(&row.file.path)? {
                continue;
            }
            if only.is_some() {
                return Ok(None);
            }
            only = Some(row);
        }
        // Behind the most that are looked at there may be another one.
        let only = only.filter(|_| !named.cut);
        Ok(only.map(|row| (*row).clone()))
    }

    pub(crate) const fn reader(&self) -> &'a R {
        self.reader
    }

    pub(crate) const fn budget(&self) -> &'a dyn Budget {
        self.budget
    }

    pub(crate) const fn scope(&self) -> Digest {
        self.scope
    }

    pub(crate) const fn is_restricted(&self) -> bool {
        self.is_restricted
    }

    /// A question that knows nothing yet.
    pub(crate) fn question(&self) -> Evaluation<'a, R> {
        Evaluation::new(self.reader, self.budget, Rc::clone(&self.memory))
    }
}
