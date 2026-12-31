//! What a candidate does not hold of the version that was published before it.

use std::iter;

use thiserror::Error;

use yw_domain::commit::CommitSha;
use yw_domain::proposal::{HowLeft, LeftBase, LeftChange, LeftOut, ProposedCandidate};

use crate::trees::{Added, Assembly, Obtained, TreeError, Trees};

/// Why a candidate could not be held against the version before it.
#[derive(Debug, Error)]
pub enum NotCompared {
    /// Nothing of that version can be looked at.
    #[error("none of its commits is in this repository")]
    NothingHere,
    /// None of its commits is here, and nothing says which of these remotes to ask.
    #[error(
        "none of its commits is in this repository, and nothing says which of its remotes has them: {}",
        .0.join(", ")
    )]
    NoRemoteToAsk(Vec<String>),
    /// Git could not look at any of them.
    #[error(transparent)]
    Git(#[from] TreeError),
}

/// What `proposed` lacks of `last`, the version that was published to the same recipient before it. What
/// that version stood on is looked at like its changes: a release that is joined to an older one than the
/// last takes back what the last stood on.
///
/// # Errors
/// [`NotCompared`] when nothing of `last` could be looked at. A part of it that could not is unclear.
pub fn left_out(
    trees: &Trees,
    proposed: &ProposedCandidate,
    last: &ProposedCandidate,
) -> Result<LeftOut, NotCompared> {
    let looking = Looking {
        trees,
        assembly: trees.assembly()?,
        whole: &proposed.commit,
        bases: [&proposed.base, &last.base].map(|base| base.name.as_str()),
    };
    let nothing = LeftOut {
        since: last.candidate.clone(),
        base: None,
        changes: Vec::new(),
    };
    if matches!(looking.at(&last.commit), Ok(Held::Whole)) {
        return Ok(nothing);
    }
    let base = looking.at(&last.base.commit);
    let looked = last.changes.iter().map(|one| looking.at(&one.revision));
    let looked: Vec<_> = looked.collect();
    if !was_seen(&base) && !looked.iter().any(was_seen) {
        return Err(not_seen(iter::once(base).chain(looked)));
    }
    let base = how(&base, false).map(|how| LeftBase {
        name: last.base.name.clone(),
        commit: last.base.commit.clone(),
        how,
    });
    let left = last.changes.iter().zip(&looked).filter_map(|(one, held)| {
        let is_named = proposed.changes.iter().any(|other| other.name == one.name);
        Some(LeftChange {
            how: how(held, is_named)?,
            name: one.name.clone(),
            revision: one.revision.clone(),
            title: one.title.clone(),
        })
    });
    Ok(LeftOut {
        base,
        changes: left.collect(),
        ..nothing
    })
}

/// How much of a commit a candidate holds.
enum Held {
    Whole,
    InPart,
    /// The two disagree about the same lines, or have no history in common.
    Disputed,
    /// The repository does not have the commit. When no remote was asked for it, these are the remotes.
    NotHere(Vec<String>),
}

/// Whether there was anything to look at.
fn was_seen(held: &Result<Held, TreeError>) -> bool {
    match held {
        Ok(Held::Whole | Held::InPart | Held::Disputed) => true,
        Ok(Held::NotHere(_)) | Err(_) => false,
    }
}

/// Why there was nothing to look at in all that was `looked` at.
fn not_seen(looked: impl Iterator<Item = Result<Held, TreeError>>) -> NotCompared {
    let mut why = NotCompared::NothingHere;
    for held in looked {
        match held {
            Err(error) => return NotCompared::Git(error),
            Ok(Held::NotHere(remotes)) if !remotes.is_empty() => {
                why = NotCompared::NoRemoteToAsk(remotes);
            }
            Ok(Held::Whole | Held::InPart | Held::Disputed | Held::NotHere(_)) => {}
        }
    }
    why
}

/// What is told of a commit; nothing when all of it is `held`. `is_named` says that the candidate has a
/// change of the same name.
fn how(held: &Result<Held, TreeError>, is_named: bool) -> Option<HowLeft> {
    match held {
        Ok(Held::Whole) => None,
        Ok(Held::InPart | Held::Disputed | Held::NotHere(_)) if is_named => {
            Some(HowLeft::OtherRevision)
        }
        Ok(Held::InPart) => Some(HowLeft::Missing),
        Ok(Held::Disputed | Held::NotHere(_)) | Err(_) => Some(HowLeft::Unclear),
    }
}

struct Looking<'a> {
    trees: &'a Trees,
    assembly: Assembly<'a>,
    /// The commit that the candidate's changes make.
    whole: &'a CommitSha,
    /// What the candidate and the version before it stand on. Either can be a branch of a remote.
    bases: [&'a str; 2],
}

impl Looking<'_> {
    /// How much of `commit` the candidate holds.
    fn at(&self, commit: &CommitSha) -> Result<Held, TreeError> {
        match self.trees.obtain(commit, &self.bases)? {
            Obtained::Here => {}
            Obtained::NotGiven => return Ok(Held::NotHere(Vec::new())),
            Obtained::NotAsked(remotes) => return Ok(Held::NotHere(remotes)),
        }
        if !self.trees.are_related(self.whole, commit)? {
            return Ok(Held::Disputed);
        }
        Ok(match self.assembly.added(self.whole, commit)? {
            Added::Nothing => Held::Whole,
            Added::Something => Held::InPart,
            Added::Disputed => Held::Disputed,
        })
    }
}
