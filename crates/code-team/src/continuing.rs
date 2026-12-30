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

/// An answer that is gone on with.
pub(crate) struct Resumed {
    /// What the engine goes on with.
    pub inner: Continuation,
    /// The snapshots it began with, in the engine's order.
    pub snapshots: Vec<Digest>,
}

impl Bond {
    /// Binds what the engine says to this caller and place.
    pub fn seal(&self, inner: &Continuation) -> Continuation {
        let Self { scope, asked } = self;
        Continuation::from(format!("{scope}{JOINT}{asked}{JOINT}{inner}"))
    }

    /// Reads a continuation back. That the rights have changed is told before anything else that
    /// differs.
    pub fn open(&self, more: &Continuation) -> Result<Resumed, CodeError> {
        let mut parts = more.as_str().splitn(3, JOINT);
        let mut digest = || {
            let part = parts.next().ok_or(ContinuationRefused::Damaged)?;
            Digest::parse(part).map_err(|_| ContinuationRefused::Damaged)
        };
        let (scope, asked) = (digest()?, digest()?);
        let inner = parts.next().ok_or(ContinuationRefused::Damaged)?;
        let inner = Continuation::from(inner.to_owned());
        let snapshots = inner.open()?.snapshots;
        if scope != self.scope {
            return Err(ContinuationRefused::ScopeChanged.into());
        }
        if asked != self.asked {
            return Err(ContinuationRefused::OtherQuestion.into());
        }
        Ok(Resumed { inner, snapshots })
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
