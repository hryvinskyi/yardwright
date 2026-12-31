//! The texts a member keeps for themself to put into what they write.

use std::sync::Arc;

use yw_domain::saved_text::{SavedText, Saving, TextName, decide_saving};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, SavedTextRefused};
use crate::ports::Store;
use crate::work::Work;

/// Reads and changes a member's saved texts. They are theirs alone: nobody else reads them here, an
/// admin included, and a change of them is no event.
pub struct SavedTexts {
    store: Arc<dyn Store>,
}

impl SavedTexts {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
        }
    }

    /// The caller's texts, by name.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Store`] when the store fails.
    pub async fn list(&self, actor: &Actor) -> Result<Vec<SavedText>, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        Ok(work.saved_texts(actor.project, actor.member).await?)
    }

    /// Keeps `said` for the caller, in place of the text `instead_of` names. The same saving
    /// repeated after a lost answer changes nothing.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::SavedText`] when another text has
    /// the name or the caller keeps as many as they may; [`AppError::NotFound`] when the text to
    /// replace is not there; [`AppError::ProjectMoved`] or [`AppError::ProjectEnds`] when the
    /// project takes no changes; [`AppError::Store`] when the store fails.
    pub async fn save(
        &self,
        actor: &Actor,
        said: &SavedText,
        instead_of: Option<&TextName>,
    ) -> Result<(), AppError> {
        actor.require_person()?;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let kept = work.saved_texts(actor.project, actor.member).await?;
        let saving = decide_saving(&kept, said, instead_of)
            .map_err(|refused| SavedTextRefused::of(refused, &said.name, instead_of))?;
        let Saving::Put { drop } = saving else {
            return Ok(());
        };
        if let Some(name) = drop {
            work.delete_saved_text(actor.project, actor.member, &name)
                .await?;
        }
        work.save_text(actor.project, actor.member, said).await?;
        work.commit_quietly().await
    }

    /// Deletes the caller's text of that name. Deleted again, it changes nothing.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::ProjectMoved`] or
    /// [`AppError::ProjectEnds`] when the project takes no changes; [`AppError::Store`] when the
    /// store fails.
    pub async fn forget(&self, actor: &Actor, name: &TextName) -> Result<(), AppError> {
        actor.require_person()?;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        work.delete_saved_text(actor.project, actor.member, name)
            .await?;
        work.commit_quietly().await
    }
}
