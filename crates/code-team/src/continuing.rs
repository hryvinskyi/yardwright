//! How the next part of an answer is asked for.

use yw_code_model::answer::{Continuation, ContinuationRefused};
use yw_code_model::digest::{Digest, Digester};
use yw_domain::repo::RepoId;

use crate::asks::Across;
use crate::error::CodeError;

/// What separates the parts of a continuation.
const JOINT: char = '.';

/// What an answer is bound to, beside what the engine holds it to: the rights of the caller, and what
/// was asked for before a snapshot was chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Bond {
    /// The digest of what the caller reads.
    pub scope: Digest,
    /// The digest of the place that was asked about.
    pub asked: Digest,
}

/// How an answer began to which a part is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Begun {
    /// With this part.
    Here,
    /// Earlier, and nothing was looked for by meaning.
    ByWords,
    /// Earlier, with what lay close by the vectors of the model that has this mark.
    ByMeaning(Digest),
}

/// An answer that is gone on with.
pub(crate) struct Resumed {
    /// What the engine goes on with.
    pub inner: Continuation,
    /// How it began.
    pub begun: Begun,
    /// The snapshots it began with, in the engine's order.
    pub snapshots: Vec<Digest>,
}

/// The fields of a continuation, each as it stands there.
struct Fields<'a> {
    scope: Digest,
    asked: Digest,
    begun: Begun,
    inner: &'a str,
}

impl Bond {
    /// Binds what the engine says to this caller and place, and to the mark of the model whose
    /// vectors led to definitions of the answer.
    pub fn seal(&self, inner: &Continuation, mark: Option<Digest>) -> Continuation {
        let Self { scope, asked } = self;
        let mark = mark.map_or_else(String::new, |mark| mark.to_string());
        Continuation::from(format!("{scope}{JOINT}{asked}{JOINT}{mark}{JOINT}{inner}"))
    }

    /// Reads a continuation back. That the rights have changed is told before anything else that
    /// differs.
    pub fn open(&self, more: &Continuation) -> Result<Resumed, CodeError> {
        let fields = Fields::of(more)?;
        let inner = Continuation::from(fields.inner.to_owned());
        let snapshots = inner.open()?.snapshots;
        if fields.scope != self.scope {
            return Err(ContinuationRefused::ScopeChanged.into());
        }
        if fields.asked != self.asked {
            return Err(ContinuationRefused::OtherQuestion.into());
        }
        Ok(Resumed {
            inner,
            begun: fields.begun,
            snapshots,
        })
    }
}

impl Begun {
    /// How the answer began to which a part is asked for.
    ///
    /// # Errors
    /// [`ContinuationRefused::Damaged`] when the continuation cannot be read.
    pub fn of(more: Option<&Continuation>) -> Result<Self, ContinuationRefused> {
        more.map_or(Ok(Self::Here), |more| Ok(Fields::of(more)?.begun))
    }
}

impl<'a> Fields<'a> {
    /// Takes a continuation apart. The third field is empty when nothing was looked for by meaning.
    fn of(more: &'a Continuation) -> Result<Self, ContinuationRefused> {
        let mut parts = more.as_str().splitn(4, JOINT);
        let mut next = || parts.next().ok_or(ContinuationRefused::Damaged);
        let digest = |part| Digest::parse(part).map_err(|_| ContinuationRefused::Damaged);
        Ok(Self {
            scope: digest(next()?)?,
            asked: digest(next()?)?,
            begun: match next()? {
                "" => Begun::ByWords,
                mark => Begun::ByMeaning(digest(mark)?),
            },
            inner: next()?,
        })
    }
}

/// The digest of a place that is asked about: the words for it, the repository, and which others the
/// answer goes on into.
pub(crate) fn place(repo: &RepoId, words: &[&str], across: Option<&Across>) -> Digest {
    let mut digester = Digester::new();
    digester.part(repo.as_str().as_bytes());
    for word in words {
        digester.part(word.as_bytes());
    }
    if let Some(revisions) = across {
        digester.number(u64::try_from(revisions.len()).unwrap_or(u64::MAX));
        for (repo, revision) in revisions {
            digester.part(repo.as_str().as_bytes());
            digester.part(revision.as_str().as_bytes());
        }
    }
    digester.finish()
}
