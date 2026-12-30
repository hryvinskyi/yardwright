//! The claim an open pull request is for by the number it names, where no claim is on its branch.

use crate::claim::Claim;
use crate::ids::{ItemId, MemberId};
use crate::item::ExternalRef;
use crate::radar::BranchName;
use crate::ref_scheme::RefSchemeRegistry;
use crate::repo::RepoId;
use crate::run::foreign_line::ForeignLine;
use crate::settings::ProjectSettings;
use crate::text_refs::{RefContext, TextRef, scan};
use crate::tracker::{TrackerRepo, issue_number};

/// A claim, and what the outside tracker calls its item.
#[derive(Debug, Clone, Copy)]
pub struct ClaimedIssue<'a> {
    /// The claim.
    pub claim: &'a Claim,
    /// The reference of its item, when it has one.
    pub reference: Option<&'a ExternalRef>,
}

/// An item, and what the outside tracker calls it.
#[derive(Debug, Clone, Copy)]
pub struct NumberedItem<'a> {
    /// The item.
    pub item: ItemId,
    /// Its reference, when it has one.
    pub reference: Option<&'a ExternalRef>,
}

impl NumberedItem<'_> {
    /// Whether people call the item by `number`: it is its own, or that of its issue in any repository.
    fn goes_by(&self, number: u64) -> bool {
        self.item.get() == number
            || self
                .reference
                .and_then(issue_number)
                .is_some_and(|issue| issue.get() == number)
    }
}

/// The claim a pull request names, and by what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Naming<'a> {
    /// The claim.
    pub claim: &'a Claim,
    /// Whether the title names the issue of its item.
    in_title: bool,
    /// The numbers of its item that the branch names.
    in_branch: Vec<u64>,
}

impl Naming<'_> {
    /// Whether the claim is meant, given the `open` items of the project. A number in a branch does not
    /// say whether it is that of an item or of an issue, so one that another open item goes by as well
    /// says nothing. A title names the issue of one repository, which is one item's.
    pub fn is_meant_among<'i>(
        &self,
        open: impl IntoIterator<Item = NumberedItem<'i>> + Clone,
    ) -> bool {
        let is_its_own = |number: &u64| {
            let mut others = open.clone().into_iter();
            !others.any(|other| other.item != self.claim.item && other.goes_by(*number))
        };
        self.in_title || self.in_branch.iter().any(is_its_own)
    }
}

/// An open pull request, by what may say which item it is for.
#[derive(Debug, Clone, Copy)]
pub struct NamingPull<'a> {
    /// The member who opened it.
    pub author: MemberId,
    /// Its repository, as the project lists it.
    pub listed: &'a RepoId,
    /// Its repository, as the tracker names it.
    pub repo: &'a TrackerRepo,
    /// Its head branch, of the same repository.
    pub branch: &'a BranchName,
    /// Its title, when it is known.
    pub title: Option<&'a ForeignLine>,
    /// The default branch of its repository, when it is known.
    pub default: Option<&'a BranchName>,
}

/// The claim that `pull` names by a number, when no claim among `claims`, the live ones of the
/// project, is on its branch: the only one a number of it fits, if its author holds it and no run
/// does. None when the numbers fit several claims, whoever holds them, since nothing tells which is
/// meant. No number fits a claim that is on another branch of that repository, since its work is there;
/// one on the default branch has no branch of its own yet. Whether the claim is meant depends on the
/// items nobody claimed as well: [`Naming::is_meant_among`].
///
/// A number stands at the start of the branch or of a part of it, before a `-`, a `_` or its end
/// (`42-rates`, `bob/42-rates`): that of an item, or of the issue an item has in any repository. In
/// the title it is `#42`, and only the issue of the pull request's own repository, as the tracker
/// itself reads it.
pub fn claim_named_by<'a>(
    claims: &[ClaimedIssue<'a>],
    pull: &NamingPull<'_>,
    settings: &ProjectSettings,
) -> Option<Naming<'a>> {
    let on_its_branch =
        |claimed: &ClaimedIssue<'_>| claimed.claim.branch(pull.listed) == Some(pull.branch);
    if claims.iter().any(on_its_branch) {
        return None;
    }
    let in_branch = numbers_of_branch(pull.branch);
    let in_title = pull
        .title
        .map(|title| numbers_of_title(title, pull.listed, settings))
        .unwrap_or_default();
    let naming = |claimed: &ClaimedIssue<'a>| {
        let item = NumberedItem {
            item: claimed.claim.item,
            reference: claimed.reference,
        };
        let issue = claimed
            .reference
            .filter(|reference| pull.repo.names(reference))
            .and_then(issue_number);
        Naming {
            claim: claimed.claim,
            in_title: issue.is_some_and(|issue| in_title.contains(&issue.get())),
            in_branch: in_branch
                .iter()
                .copied()
                .filter(|number| item.goes_by(*number))
                .collect(),
        }
    };
    let mut fitting = claims
        .iter()
        .filter(|claimed| {
            let on = claimed.claim.branch(pull.listed);
            on.is_none() || on == pull.default
        })
        .map(naming)
        .filter(|naming| naming.in_title || !naming.in_branch.is_empty());
    let (only, None) = (fitting.next()?, fitting.next()) else {
        return None;
    };
    (only.claim.member == pull.author && only.claim.run.is_none()).then_some(only)
}

/// The numbers `branch` names.
fn numbers_of_branch(branch: &BranchName) -> Vec<u64> {
    branch
        .as_str()
        .split('/')
        .filter_map(|part| part.split(['-', '_']).next())
        .filter(|word| word.chars().all(|c| c.is_ascii_digit()))
        .filter_map(|digits| digits.parse().ok())
        .collect()
}

/// The numbers `title` names by their sign alone, as a text about the repository `listed` does.
fn numbers_of_title(title: &ForeignLine, listed: &RepoId, settings: &ProjectSettings) -> Vec<u64> {
    let schemes = RefSchemeRegistry::empty();
    let context = RefContext {
        schemes: &schemes,
        settings,
        home: Some(listed),
    };
    scan(title.as_str(), &context)
        .into_iter()
        .filter(|piece| piece.text.starts_with('#'))
        .filter_map(|piece| match piece.reference? {
            TextRef::Numbered { number, .. } => Some(number),
            TextRef::Url(_) | TextRef::Ticket(_) | TextRef::Area(_) | TextRef::Commit { .. } => {
                None
            }
        })
        .collect()
}
