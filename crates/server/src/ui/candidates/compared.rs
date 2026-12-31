//! What a candidate lacks of the version that was published to its recipient before it.

use yw_domain::proposal::{CandidateDigest, HowLeft, LeftOut, ProposedCandidate};
use yw_domain::run::story::plain_line;

use super::inspector::CommitView;

/// What is known of a candidate beside the version before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Compared {
    /// Nothing is known to have worked there before.
    Nothing,
    /// The two were not compared.
    NotDone,
    /// They were.
    With(Comparison),
}

/// A candidate compared with another one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    /// The beginning of the other one's id.
    pub since: String,
    /// Whether another version is known to have worked there after that one.
    pub is_outdated: bool,
    /// Whether nothing of it is known to be missing, only not known to be here.
    pub is_only_unclear: bool,
    /// What of it is not here, or not surely.
    pub left: Vec<LeftView>,
}

/// A part of the version before that the candidate does not hold as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftView {
    pub name: String,
    pub commit: CommitView,
    /// What it is about. It may be empty.
    pub title: String,
    /// Whether it is what that version stood on, and no change.
    pub is_base: bool,
    pub how: HowLeft,
    /// At which commit the candidate has a change of that name.
    pub here: Option<CommitView>,
}

impl Compared {
    /// What is known of `proposed` beside the version `last` that works at its recipient.
    pub fn of(proposed: &ProposedCandidate, last: Option<&CandidateDigest>) -> Self {
        match (&proposed.leaves_out, last) {
            (Some(left), _) => Self::With(Comparison::of(proposed, left, last)),
            (None, Some(_)) => Self::NotDone,
            (None, None) => Self::Nothing,
        }
    }
}

impl Comparison {
    fn of(proposed: &ProposedCandidate, left: &LeftOut, last: Option<&CandidateDigest>) -> Self {
        let base = left.base.iter().map(|base| LeftView {
            name: base.name.to_string(),
            commit: CommitView::of(&base.commit),
            title: String::new(),
            is_base: true,
            how: base.how,
            here: None,
        });
        let changes = left.changes.iter().map(|change| {
            let here = proposed.changes.iter().find(|one| one.name == change.name);
            LeftView {
                name: change.name.to_string(),
                commit: CommitView::of(&change.revision),
                title: plain_line(change.title.as_str()),
                is_base: false,
                how: change.how,
                here: here.map(|one| CommitView::of(&one.revision)),
            }
        });
        Self {
            since: left.since.short().to_owned(),
            is_outdated: last.is_some_and(|last| *last != left.since),
            is_only_unclear: left.is_only_unclear(),
            left: base.chain(changes).collect(),
        }
    }

    /// Whether whoever decides has to look at it.
    pub fn is_to_look_at(&self) -> bool {
        self.is_outdated || !self.left.is_empty()
    }
}
