//! Where the changes that are to go out stand in the history: which commit each is, what they are joined
//! to, and which of them holds another.

use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;

use yw_candidate::{Change, ChangeName, Need, Needed, Revision};
use yw_domain::commit::CommitSha;
use yw_domain::run::story::plain_line;

use super::scenario::ReleaseBase;
use super::source::ListedChange;
use super::trials::{commit_of, revision_of};
use crate::trees::{Obtained, ReleaseNotKnown, TreeError, Trees};

/// How a person is told that a change needs one whose commits it holds.
const BY_HISTORY: &str = "git: its history holds the other";

/// How a person is told that the project says so.
const BY_LIST: &str = "the list of changes says so";

/// What the changes are joined to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundBase {
    /// The ref or the tag that was found.
    pub name: String,
    /// The commit it is at.
    pub revision: Revision,
}

/// Changes with what git and the project know of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedChanges {
    /// What they are joined to.
    pub base: FoundBase,
    /// They, in the order in which they were listed.
    pub changes: Vec<Change>,
    /// The commits that each of them brings and the base does not hold, whoever made them.
    pub brings: BTreeMap<ChangeName, BTreeSet<CommitSha>>,
}

/// Why changes cannot be placed in the history.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Misplaced {
    /// Nothing is called what was named as a change.
    #[error("{0} is no commit here")]
    NoSuchChange(ChangeName),
    /// The commit of a change is nowhere.
    #[error("{change} is at {revision}, which is not here, and the remote did not give it")]
    NoSuchRevision {
        /// The change.
        change: ChangeName,
        /// The commit it is to be at.
        revision: Revision,
    },
    /// The commit of a change is not here, and nothing says which remote to ask for it.
    #[error(
        "{change} is at {revision}, which is not here, and none of the remotes {} is called origin",
        .remotes.join(", ")
    )]
    NoRemoteToAsk {
        /// The change.
        change: ChangeName,
        /// The commit it is to be at.
        revision: Revision,
        /// The remotes.
        remotes: Vec<String>,
    },
    /// The remote gave no branch by the name.
    #[error("{0} could not be fetched: the remote has no such branch, or does not let you read it")]
    NotFetched(String),
    /// The base is nothing.
    #[error("the base {0} is no commit here")]
    NoBase(String),
    /// No tag fits.
    #[error("no tag is like {0}; correct base_tag, or name a base")]
    NoTag(String),
    /// Which release is the last one is not known.
    #[error(
        "the tags like {0} could not be read: the remote does not answer, or does not let you read it"
    )]
    TagsNotRead(String),
    /// What a tag stands for is not here.
    #[error("the commit of the tag {0} is not here, and the remote did not give it")]
    TagNotGiven(String),
    /// Neither the names of two tags nor their commits say which of them is the later release.
    #[error(
        "which of the tags {one} and {other} is the later release is not known, and neither holds the commit of the other; name a base"
    )]
    TagsInNoOrder {
        /// One of them.
        one: String,
        /// The other.
        other: String,
    },
    /// Nothing says which remote has the tags.
    #[error(
        "the tags like {pattern} could not be read: none of the remotes {} is called origin",
        .remotes.join(", ")
    )]
    NoRemoteOfTags {
        /// What the tags are like.
        pattern: String,
        /// The remotes.
        remotes: Vec<String>,
    },
    /// A change has nothing in common with the base.
    #[error(
        "{change} and {base} have no commit in common here; a shallow clone may not show the one they have"
    )]
    Unrelated {
        /// The change.
        change: ChangeName,
        /// The base.
        base: String,
    },
}

/// Why it is not known where changes stand.
#[derive(Debug, Error)]
pub enum PlacingError {
    /// They cannot be used as they are: all that is wrong.
    #[error("{}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    Misplaced(Vec<Misplaced>),
    /// Git could not say.
    #[error(transparent)]
    Git(#[from] TreeError),
}

/// The changes that a person named, each by anything that git understands.
///
/// # Errors
/// [`PlacingError`] naming every one that stands for nothing.
pub fn named_changes(
    trees: &Trees,
    names: Vec<ChangeName>,
) -> Result<Vec<ListedChange>, PlacingError> {
    let mut found = Vec::with_capacity(names.len());
    let mut missing = Vec::new();
    for name in names {
        match commit_by(trees, name.as_str())? {
            Ok(Some(at)) => found.push(ListedChange {
                revision: revision_of(&at)?,
                name,
                needs: Vec::new(),
                item: None,
                title: None,
            }),
            Ok(None) => missing.push(Misplaced::NoSuchChange(name)),
            Err(not_fetched) => missing.push(not_fetched),
        }
    }
    unless(missing, found)
}

/// What `changes` are about: what the list says, or else what the author of the commit wrote first.
///
/// # Errors
/// [`TreeError`] when git cannot say.
pub fn title_of(trees: &Trees, change: &ListedChange) -> Result<String, TreeError> {
    match &change.title {
        Some(title) => Ok(title.clone()),
        None => Ok(plain_line(
            &trees.subject_of(&commit_of(&change.revision)?)?,
        )),
    }
}

/// Finds the `base` and where each of the `listed` changes stands to it and to the others. From here on
/// only full names of commits count, whatever the branches do.
///
/// # Errors
/// [`PlacingError`] naming everything that is in the way.
pub fn place_changes(
    trees: &Trees,
    base: &ReleaseBase,
    listed: &[ListedChange],
) -> Result<PlacedChanges, PlacingError> {
    let mut wrong = Vec::new();
    let mut commits = Vec::with_capacity(listed.len());
    let near = match base {
        ReleaseBase::Ref(name) | ReleaseBase::Tag(name) => name.as_str(),
    };
    for change in listed {
        let commit = commit_of(&change.revision)?;
        let (name, revision) = (&change.name, &change.revision);
        match trees.obtain(&commit, &[near])? {
            Obtained::Here => {}
            Obtained::NotAsked(remotes) if !remotes.is_empty() => {
                wrong.push(Misplaced::NoRemoteToAsk {
                    change: name.clone(),
                    revision: revision.clone(),
                    remotes,
                });
            }
            Obtained::NotGiven | Obtained::NotAsked(_) => wrong.push(Misplaced::NoSuchRevision {
                change: name.clone(),
                revision: revision.clone(),
            }),
        }
        commits.push(commit);
    }
    let commits = unless(wrong, commits)?;
    let (name, base) = found(trees, base)?;
    let mut wrong = Vec::new();
    for (change, commit) in listed.iter().zip(&commits) {
        if !trees.are_related(&base, commit)? {
            wrong.push(Misplaced::Unrelated {
                change: change.name.clone(),
                base: name.clone(),
            });
        }
    }
    let commits = unless(wrong, commits)?;
    let mut changes = Vec::with_capacity(listed.len());
    let mut all = BTreeMap::new();
    for (change, commit) in listed.iter().zip(&commits) {
        let brings = trees.beyond(&base, commit)?;
        let others = listed.iter().zip(&commits);
        let held = others.filter(|(_, other)| *other != commit && brings.contains(*other));
        let held = held.map(|(other, _)| (&other.name, BY_HISTORY));
        let named = change.needs.iter().map(|name| (name, BY_LIST));
        let needs = held.chain(named).map(|(name, known_from)| Need {
            of: Needed::Change(name.clone()),
            known_from: known_from.to_owned(),
        });
        changes.push(Change {
            name: change.name.clone(),
            revision: change.revision.clone(),
            needs: needs.collect(),
            is_in_base: brings.is_empty(),
        });
        all.insert(change.name.clone(), brings);
    }
    Ok(PlacedChanges {
        base: FoundBase {
            name,
            revision: revision_of(&base)?,
        },
        changes,
        brings: all,
    })
}

/// The name and the commit of `base`.
fn found(trees: &Trees, base: &ReleaseBase) -> Result<(String, CommitSha), PlacingError> {
    let (found, wrong) = match base {
        ReleaseBase::Ref(name) => {
            let at = match commit_by(trees, name)? {
                Ok(at) => at,
                Err(not_fetched) => return Err(PlacingError::Misplaced(vec![not_fetched])),
            };
            let found = at.map(|at| (name.clone(), at));
            (found, Misplaced::NoBase(name.clone()))
        }
        ReleaseBase::Tag(pattern) => match trees.last_release(pattern) {
            Ok(found) => (found, Misplaced::NoTag(pattern.clone())),
            Err(ReleaseNotKnown::NoRemote(remotes)) => {
                let pattern = pattern.clone();
                (None, Misplaced::NoRemoteOfTags { pattern, remotes })
            }
            Err(ReleaseNotKnown::InNoOrder { one, other }) => {
                (None, Misplaced::TagsInNoOrder { one, other })
            }
            Err(ReleaseNotKnown::NotGiven(tag)) => (None, Misplaced::TagNotGiven(tag)),
            Err(ReleaseNotKnown::Git(TreeError::Refused { .. })) => {
                (None, Misplaced::TagsNotRead(pattern.clone()))
            }
            Err(ReleaseNotKnown::Git(error)) => return Err(error.into()),
        },
    };
    found.ok_or_else(|| PlacingError::Misplaced(vec![wrong]))
}

/// The commit that `name` stands for, or that its remote did not give it.
fn commit_by(trees: &Trees, name: &str) -> Result<Result<Option<CommitSha>, Misplaced>, TreeError> {
    match trees.commit_named(name) {
        Ok(at) => Ok(Ok(at)),
        Err(TreeError::Refused { .. }) => Ok(Err(Misplaced::NotFetched(name.to_owned()))),
        Err(error) => Err(error),
    }
}

/// `value` where nothing is `wrong`.
fn unless<T>(wrong: Vec<Misplaced>, value: T) -> Result<T, PlacingError> {
    if wrong.is_empty() {
        Ok(value)
    } else {
        Err(PlacingError::Misplaced(wrong))
    }
}
