//! The programs outside that answer questions of the code of a checkout, as this crate needs them.
//!
//! Which programs there are, how one is started and what it speaks is known to whoever fulfils
//! [`AdapterHost`]. What a program says is held to the files of the view here.

use std::collections::BTreeSet;
use std::path::Path;

use thiserror::Error;
use yw_code_model::adapter::{
    AdapterProgram, AskedPlace, FetchedFile, FileAsked, Located, Operation,
};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{AdapterId, Language, RelativePath};
use yw_code_model::snapshot::{Layer, Revision};

/// The programs that a person allowed on this machine.
pub trait AdapterHost: Send + Sync {
    /// The programs, whether they can be started or not. They stay the same as long as this lives.
    fn programs(&self) -> &[Program];

    /// Starts a program and waits until it can be asked. The program ends when what is given here is
    /// dropped.
    ///
    /// # Errors
    /// [`AdapterFault`] when it is not there, may not be started or cannot be talked to.
    fn start(
        &self,
        program: &Program,
        about: &About<'_>,
    ) -> Result<Box<dyn RunningAdapter>, AdapterFault>;
}

/// A program that was allowed, and for what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// Which program, by the marks that were written down when it was allowed.
    pub program: AdapterProgram,
    /// What it sees of the code.
    pub sees: Sees,
    /// The languages that it answers for.
    pub languages: BTreeSet<Language>,
    /// The operations that it is used for.
    pub operations: BTreeSet<Operation>,
    /// The endings of the files of a language that no grammar here reads, without the dot.
    pub endings: BTreeSet<String>,
    /// Whether it stands before everything else that does the same for the same language.
    pub preferred: bool,
}

/// What a program sees of the code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sees {
    /// What it is asked about: a commit, the staging area or the working tree.
    TheView,
    /// The files on the disk, whatever it is asked about, as a language server does.
    TheDisk,
}

/// What a program is started for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct About<'a> {
    /// The root of the checkout.
    pub root: &'a Path,
    /// The commit, or the one that the local files lie on.
    pub revision: &'a Revision,
    /// Which files over it.
    pub layer: Layer,
}

/// A place that a program is asked about, with the text that it stands in.
#[derive(Debug, Clone, Copy)]
pub struct AskedAt<'a> {
    /// The place.
    pub place: &'a AskedPlace,
    /// The language of the file.
    pub language: &'a Language,
    /// The text of the file.
    pub text: &'a str,
}

/// A program that runs and can be asked. It is asked one thing at a time.
pub trait RunningAdapter: Send {
    /// The facts of a file, as the program states them.
    ///
    /// # Errors
    /// [`AdapterFault`] when it gives none.
    fn facts(&mut self, file: &FileAsked) -> Result<FetchedFile, AdapterFault>;

    /// The places that one of the operations about a place gives.
    ///
    /// # Errors
    /// [`AdapterFault`] when it gives none. That there is no such place is no fault.
    fn locate(&mut self, operation: Operation, at: AskedAt<'_>) -> Result<Located, AdapterFault>;

    /// The text that the program has for a question.
    ///
    /// # Errors
    /// [`AdapterFault`] when it gives none.
    fn overview(&mut self, question: &str) -> Result<String, AdapterFault>;
}

/// Why a program did not do what it was asked.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{detail}")]
pub struct AdapterFault {
    /// What kind of fault it is.
    pub kind: FaultKind,
    /// What happened and what to do, for a person.
    pub detail: String,
    /// What the program wrote to its standard error. Nobody knows what is in it, so it is told where the
    /// program ran and becomes no part of a graph.
    pub said: Option<String>,
    /// Whether it is of no use any more, whatever else it would be asked.
    pub ends: bool,
}

/// The kinds of faults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultKind {
    /// It is not there, or may not be started.
    Missing,
    /// It answered with an error or with something that cannot be used.
    Failed,
    /// It did not answer in time.
    Silent,
}

impl FaultKind {
    pub(crate) const fn reason(self) -> GapReason {
        match self {
            Self::Missing => GapReason::AdapterMissing,
            Self::Failed => GapReason::AdapterFailed,
            Self::Silent => GapReason::AdapterSilent,
        }
    }
}

impl AdapterFault {
    /// A program that is not there or may not be started.
    pub fn missing(detail: impl Into<String>) -> Self {
        Self {
            kind: FaultKind::Missing,
            detail: detail.into(),
            said: None,
            ends: true,
        }
    }

    /// A program that is of no use any more.
    pub fn broken(detail: impl Into<String>) -> Self {
        Self {
            kind: FaultKind::Failed,
            detail: detail.into(),
            said: None,
            ends: true,
        }
    }

    /// An answer that cannot be used. The next one may be.
    pub fn refused(detail: impl Into<String>) -> Self {
        Self {
            kind: FaultKind::Failed,
            detail: detail.into(),
            said: None,
            ends: false,
        }
    }

    /// A program that did not answer in time. What it would say later belongs to no question.
    pub fn silent(detail: impl Into<String>) -> Self {
        Self {
            kind: FaultKind::Silent,
            detail: detail.into(),
            said: None,
            ends: true,
        }
    }

    /// The same with what the program wrote to its standard error.
    #[must_use]
    pub fn having_said(self, said: impl Into<String>) -> Self {
        Self {
            said: Some(said.into()),
            ..self
        }
    }

    /// Everything that is known of the fault, for a person at this machine.
    #[must_use]
    pub fn in_full(&self) -> String {
        match &self.said {
            Some(said) => format!("{}, and wrote: {said}", self.detail),
            None => self.detail.clone(),
        }
    }

    /// The fault as something that a graph does not know, with the program that is to blame.
    pub(crate) fn gap(&self, id: &AdapterId) -> Gap {
        Gap {
            detail: Some(format!("{id}: {}", self.detail)),
            ..Gap::new(self.kind.reason())
        }
    }

    /// The same for an answer that is told at this machine.
    pub(crate) fn gap_in_answer(&self, id: &AdapterId, path: Option<RelativePath>) -> Gap {
        Gap {
            path,
            detail: Some(format!("{id}: {}", self.in_full())),
            ..Gap::new(self.kind.reason())
        }
    }
}
