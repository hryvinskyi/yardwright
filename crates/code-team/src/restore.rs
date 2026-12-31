//! Taking a published snapshot to another machine.

use yw_app::Actor;
use yw_code_model::digest::Digest;
use yw_code_model::publication::{Manifest, Pack, PackKind};
use yw_domain::repo::RepoId;

use crate::asking::Asking;
use crate::blocking::{Lane, done};
use crate::dependencies::Dependencies;
use crate::error::CodeError;
use crate::shelf::is_branch;

/// Gives out the packs of a snapshot of a branch, and keeps the snapshot meanwhile.
pub struct RestorePacks {
    deps: Dependencies,
}

impl RestorePacks {
    /// Builds the use case from its ports.
    pub fn new(deps: &Dependencies) -> Self {
        Self { deps: deps.clone() }
    }

    /// What the snapshot consists of. It says that there are texts only while they are given out.
    ///
    /// # Errors
    /// [`CodeError::NoRepository`] for a repository that the member may not read as for one that is not
    /// there; [`CodeError::ViewExpired`] when no branch has the snapshot any more.
    pub async fn manifest(
        &self,
        actor: &Actor,
        repo: &RepoId,
        snapshot: Digest,
    ) -> Result<Manifest, CodeError> {
        let asking = Asking::begin(&self.deps, actor, repo).await?;
        let read = move || {
            let found = asking.found_again(Some(&snapshot), is_branch)?;
            asking.lend([&found])?;
            let mut manifest = asking.deps.reads.manifest(&found)?;
            manifest.texts &= asking.view.has_texts(&asking.repo);
            Ok(manifest)
        };
        done(&*self.deps.blocking, Lane::Read, read).await
    }

    /// The pack behind the place where the last one ended; none when there are no more.
    ///
    /// # Errors
    /// As [`RestorePacks::manifest`]; [`CodeError::TextsOff`] for texts that the settings do not admit
    /// now; [`CodeError::Archive`] when there is no such place.
    pub async fn pack(
        &self,
        actor: &Actor,
        repo: &RepoId,
        snapshot: Digest,
        kind: PackKind,
        after: Option<String>,
    ) -> Result<Option<Pack>, CodeError> {
        let asking = Asking::begin(&self.deps, actor, repo).await?;
        if kind == PackKind::Texts && !asking.view.has_texts(repo) {
            return Err(CodeError::TextsOff);
        }
        let read = move || {
            let found = asking.found_again(Some(&snapshot), is_branch)?;
            asking.lend([&found])?;
            Ok(asking.deps.reads.export(&found, kind, after.as_deref())?)
        };
        done(&*self.deps.blocking, Lane::Read, read).await
    }
}
