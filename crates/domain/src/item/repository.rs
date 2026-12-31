//! The repository that a new item belongs to, and who may create an item in it.

use thiserror::Error;

use super::ExternalRef;
use crate::member::Role;
use crate::ref_scheme::RefSchemeRegistry;
use crate::repo::{RemoteUrl, RepoId};
use crate::settings::ProjectSettings;

/// The repository a new work item belongs to, as far as its reference says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemRepository {
    /// One of the project's repositories.
    Listed(RepoId),
    /// A repository the project does not list. Only the importer creates such items; they may be
    /// claimed, but no area exists for them.
    Unlisted(RemoteUrl),
    /// The reference names no repository (a local item, or a scheme that names none).
    Unnamed,
}

/// Why a work item may not be created.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CreateRefused {
    /// A person named a repository the project does not list.
    #[error("the reference names the repository {remote}, which this project does not list")]
    UnlistedRepository {
        /// The repository the reference named.
        remote: RemoteUrl,
    },
    /// The repository asked for is not the one the item's reference names.
    #[error(
        "the reference names another repository than {asked}; leave the repository out or name the one the reference names"
    )]
    RepositoryDiffers {
        /// The repository asked for.
        asked: RepoId,
    },
}

impl ItemRepository {
    /// The repository of an item whose creator asked for `asked`: the one asked for when the
    /// reference names none, and the reference's own when it names the same one.
    ///
    /// # Errors
    /// [`CreateRefused::RepositoryDiffers`] when the reference names another repository, listed
    /// or not.
    pub fn asked(self, asked: Option<RepoId>) -> Result<Self, CreateRefused> {
        match (self, asked) {
            (named, None) => Ok(named),
            (Self::Unnamed, Some(asked)) => Ok(Self::Listed(asked)),
            (Self::Listed(named), Some(asked)) if named == asked => Ok(Self::Listed(named)),
            (Self::Listed(_) | Self::Unlisted(_), Some(asked)) => {
                Err(CreateRefused::RepositoryDiffers { asked })
            }
        }
    }
}

/// Decides whether `by` may create an item with this reference, and which repository it belongs to.
///
/// A person (admin or member) is refused an item in a repository the project does not list, so a
/// typo in a reference never opens a second item beside the real one. The importer is not refused:
/// a blocker it found in another repository must exist to block anything. A project whose settings
/// list no repositories has no remote to compare with, so there every item is accepted as naming
/// none.
///
/// # Errors
/// [`CreateRefused::UnlistedRepository`] for a person naming an unlisted repository.
pub fn decide_create_item(
    reference: Option<&ExternalRef>,
    by: Role,
    settings: &ProjectSettings,
    schemes: &RefSchemeRegistry,
) -> Result<ItemRepository, CreateRefused> {
    let named = reference.and_then(|r| schemes.repository_of(r));
    let Some(remote) = named.filter(|_| settings.lists_repositories()) else {
        return Ok(ItemRepository::Unnamed);
    };
    if let Some(repo) = settings.repo_by_remote(&remote) {
        return Ok(ItemRepository::Listed(repo.id.clone()));
    }
    if by.is_person() {
        Err(CreateRefused::UnlistedRepository { remote })
    } else {
        Ok(ItemRepository::Unlisted(remote))
    }
}

#[cfg(test)]
#[path = "repository_tests.rs"]
mod tests;
