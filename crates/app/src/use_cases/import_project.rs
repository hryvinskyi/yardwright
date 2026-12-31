//! Reading a project another server exported into the store of this one.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use thiserror::Error;

use yw_domain::handle::Handle;
use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::project::ProjectSlug;

use crate::ports::{
    ArchiveError, ArrivingProject, IdGen, ProjectArchives, SealError, StoreError,
    StoredTrackerToken, TokenOwner, TokenSealer, Tx,
};
use crate::records::{ItemFilter, MemberRecord, ProjectRecord};
use crate::tracker_token::TrackerToken;

/// A project imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imported {
    /// The project, as it is here.
    pub project: ProjectRecord,
    /// How many members it has, those removed left out.
    pub members: usize,
    /// How many items it has.
    pub items: usize,
    /// How many of the members' GitHub tokens were encrypted again under this server's key.
    pub resealed: usize,
    /// The members whose GitHub token was not kept and who must store one again, in the order of
    /// their handles.
    pub ask_again: Vec<Handle>,
    /// Why theirs were not kept; `None` when there is nobody to ask.
    pub dropped_because: Option<TokensDropped>,
}

/// Why GitHub tokens of an imported project were not kept. Each message is the reason alone, for a
/// sentence that says whose tokens they were.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum TokensDropped {
    /// Nothing opens them.
    #[error("the key of the server they were stored on was not given")]
    NoSourceKey,
    /// Nothing encrypts them here.
    #[error("this server has no key to encrypt them with")]
    NoKeyHere,
    /// Nothing opens them, and nothing encrypts them here.
    #[error(
        "the key of the server they were stored on was not given, and this server has none to encrypt them with"
    )]
    NoKeys,
    /// The key given opens others of the project, but not these.
    #[error("they do not open under the key given for the server they were stored on")]
    OtherKey,
}

/// Why a project was not imported. Each message is the reason, for the operator; the options that
/// help are named by the command line that asked.
#[derive(Debug, Error)]
pub enum ImportError {
    /// The file could not be opened.
    #[error(transparent)]
    Archive(#[from] ArchiveError),
    /// The project was imported before, or left from this very server.
    #[error("this project is already on this server as '{slug}'; a project is imported once")]
    AlreadyHere {
        /// What it is called here.
        slug: ProjectSlug,
    },
    /// Another project has the slug.
    #[error("this server has a project '{slug}' already")]
    SlugTaken {
        /// The slug.
        slug: ProjectSlug,
    },
    /// The key given opens none of the GitHub tokens.
    #[error(
        "the key given for the server the project comes from opens none of the GitHub tokens in the file, so the project was not imported"
    )]
    WrongKey,
    /// A GitHub token could not be encrypted under this server's key.
    #[error("a GitHub token could not be encrypted, so the project was not imported; try again")]
    Seal(#[from] SealError),
    /// The store failed.
    #[error("the server's database failed, so the project was not imported; try again")]
    Store(#[from] StoreError),
}

/// Reads a project from the file another server exported it to, and serves it here under an id of
/// its own. An import stores the whole project or nothing, in one transaction.
///
/// The members' GitHub tokens are sealed for the project's id, so each is opened with the key of
/// the server it comes from and sealed again for the id it has here, under the key of this one.
pub struct ImportProject {
    archives: Arc<dyn ProjectArchives>,
    ids: Arc<dyn IdGen>,
    sealer: Option<Arc<dyn TokenSealer>>,
}

/// What became of the GitHub tokens of an arriving project.
struct Resealing {
    resealed: usize,
    dropped: BTreeSet<MemberId>,
}

impl ImportProject {
    /// Builds the use case; `sealer` is this server's own, `None` when it keeps no GitHub tokens.
    pub fn new(
        archives: Arc<dyn ProjectArchives>,
        ids: Arc<dyn IdGen>,
        sealer: Option<Arc<dyn TokenSealer>>,
    ) -> Self {
        Self {
            archives,
            ids,
            sealer,
        }
    }

    /// Imports the project in the file at `from`, under the slug `named` or else its own. `source`
    /// opens the GitHub tokens in it; a token that does not open, or that this server cannot
    /// keep, is dropped and its member named.
    ///
    /// # Errors
    /// [`ImportError`] saying why the project was not imported. Nothing was stored then.
    pub async fn execute(
        &self,
        from: &Path,
        named: Option<ProjectSlug>,
        source: Option<Arc<dyn TokenSealer>>,
    ) -> Result<Imported, ImportError> {
        let arriving = self.archives.open(from).await?;
        let outcome = self.admit(&*arriving, named, source.as_deref()).await;
        arriving.close().await;
        outcome
    }

    /// Stores the arriving project. The transaction ends in here, whatever the outcome: the export
    /// is closed next, and closing it waits for every transaction that sees it.
    async fn admit(
        &self,
        arriving: &dyn ArrivingProject,
        named: Option<ProjectSlug>,
        source: Option<&dyn TokenSealer>,
    ) -> Result<Imported, ImportError> {
        let left = arriving.project();
        let mut tx = arriving.begin().await?;
        if let Some(slug) = tx.already_here().await? {
            return Err(ImportError::AlreadyHere { slug });
        }
        let slug = named.unwrap_or_else(|| left.slug.clone());
        if tx.project_by_slug(&slug).await?.is_some() {
            return Err(ImportError::SlugTaken { slug });
        }
        let project = ProjectRecord {
            look: left.look.clone(),
            ..ProjectRecord::new(ProjectId(self.ids.next()), slug, left.created_at)
        };
        tx.insert_project(&project).await?;
        tx.copy_rows(project.id).await?;
        let Resealing { resealed, dropped } =
            self.reseal(&mut *tx, left.id, project.id, source).await?;
        let mut members = tx.members(project.id).await?;
        members.retain(MemberRecord::is_present);
        let items = tx.items(project.id, &ItemFilter::default()).await?.len();
        tx.commit().await?;
        let ask_again: Vec<Handle> = members
            .iter()
            .filter(|member| dropped.contains(&member.id))
            .map(|member| member.handle.clone())
            .collect();
        Ok(Imported {
            project,
            members: members.len(),
            items,
            resealed,
            dropped_because: (!ask_again.is_empty()).then(|| self.why_dropped(source)),
            ask_again,
        })
    }

    /// Seals every GitHub token of the project `into` for it, each of them sealed for its id
    /// `from` so far, and deletes the ones that cannot be. What else is known of a token stays.
    async fn reseal(
        &self,
        tx: &mut dyn Tx,
        from: ProjectId,
        into: ProjectId,
        source: Option<&dyn TokenSealer>,
    ) -> Result<Resealing, ImportError> {
        let opened: Vec<(StoredTrackerToken, Option<TrackerToken>)> = tx
            .tracker_tokens(into)
            .await?
            .into_iter()
            .map(|stored| {
                let owner = TokenOwner {
                    project: from,
                    member: stored.member,
                };
                let token = source.and_then(|source| source.open(&stored.sealed, owner));
                (stored, token)
            })
            .collect();
        let none_opens = opened.iter().all(|(_, token)| token.is_none());
        if source.is_some() && !opened.is_empty() && none_opens {
            return Err(ImportError::WrongKey);
        }
        let mut done = Resealing {
            resealed: 0,
            dropped: BTreeSet::new(),
        };
        for (stored, token) in opened {
            let member = stored.member;
            if let (Some(token), Some(sealer)) = (token, &self.sealer) {
                let owner = TokenOwner {
                    project: into,
                    member,
                };
                let sealed = sealer.seal(&token, owner)?;
                tx.put_tracker_token(into, &StoredTrackerToken { sealed, ..stored })
                    .await?;
                done.resealed += 1;
            } else {
                tx.delete_tracker_token(into, member).await?;
                done.dropped.insert(member);
            }
        }
        Ok(done)
    }

    /// Why a token was dropped, given the key the import was asked to open them with.
    fn why_dropped(&self, source: Option<&dyn TokenSealer>) -> TokensDropped {
        match (source, &self.sealer) {
            (None, None) => TokensDropped::NoKeys,
            (None, Some(_)) => TokensDropped::NoSourceKey,
            (Some(_), None) => TokensDropped::NoKeyHere,
            (Some(_), Some(_)) => TokensDropped::OtherKey,
        }
    }
}

#[cfg(test)]
mod tests;
