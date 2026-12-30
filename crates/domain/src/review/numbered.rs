//! The claim an open pull request is for by the number it names, where no claim is on its branch.

use crate::claim::Claim;
use crate::ids::MemberId;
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
}

/// The claim that `pull` is for by a number, when no claim among `claims`, the live ones of the
/// project, is on its branch: the only one a number of it fits, if its author holds it and no run
/// does. None when the numbers fit several claims, whoever holds them, since nothing tells which is
/// meant.
///
/// A number stands at the start of the branch or of a part of it, before a `-`, a `_` or its end
/// (`42-rates`, `bob/42-rates`): that of an item, or of the issue an item has in any repository. In
/// the title it is `#42`, and only the issue of the pull request's own repository, as the tracker
/// itself reads it.
pub fn claim_named_by<'a>(
    claims: &[ClaimedIssue<'a>],
    pull: &NamingPull<'_>,
    settings: &ProjectSettings,
) -> Option<&'a Claim> {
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
    let fits = |claimed: &&ClaimedIssue<'_>| {
        let issue = claimed
            .reference
            .and_then(|reference| Some((reference, issue_number(reference)?.get())));
        in_branch.contains(&claimed.claim.item.get())
            || issue.is_some_and(|(reference, number)| {
                in_branch.contains(&number)
                    || (in_title.contains(&number) && pull.repo.names(reference))
            })
    };
    let mut fitting = claims.iter().filter(fits).map(|claimed| claimed.claim);
    let (only, None) = (fitting.next()?, fitting.next()) else {
        return None;
    };
    (only.member == pull.author && only.run.is_none()).then_some(only)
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
