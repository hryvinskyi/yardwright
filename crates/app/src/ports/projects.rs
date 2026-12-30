//! The rows the store keeps of projects, and their settings.

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::ProjectId;
use yw_domain::project::{Ends, ProjectLook, ProjectSlug};
use yw_domain::settings::SettingsDocument;

use super::store::StoreResult;
use crate::records::{Moved, ProjectRecord};

/// Projects.
#[async_trait]
pub trait ProjectRows: Send {
    /// Stores a new project.
    async fn insert_project(&mut self, project: &ProjectRecord) -> StoreResult<()>;
    /// The project of this id.
    async fn project(&mut self, id: ProjectId) -> StoreResult<Option<ProjectRecord>>;
    /// The project of this slug.
    async fn project_by_slug(&mut self, slug: &ProjectSlug) -> StoreResult<Option<ProjectRecord>>;
    /// Every project, those that take no changes included, ordered by id.
    async fn project_ids(&mut self) -> StoreResult<Vec<ProjectId>>;
    /// Every project that takes changes ([`ProjectRecord::closed`]), ordered by id.
    async fn live_project_ids(&mut self) -> StoreResult<Vec<ProjectId>>;
    /// Marks the project as moved to another server, in place of any mark before, or as served
    /// here again with `None`.
    async fn set_project_moved(
        &mut self,
        project: ProjectId,
        moved: Option<&Moved>,
    ) -> StoreResult<()>;
    /// Stores how the project looks, in place of its look before.
    async fn set_project_look(&mut self, project: ProjectId, look: &ProjectLook)
    -> StoreResult<()>;
    /// Marks the project as one to be deleted, in place of any such mark before, or as kept with
    /// `None`.
    async fn set_project_ends(
        &mut self,
        project: ProjectId,
        ends: Option<&Ends>,
    ) -> StoreResult<()>;
    /// Every project whose time ran out, the one it ran out for first coming first.
    async fn ended_project_ids(&mut self, now: OffsetDateTime) -> StoreResult<Vec<ProjectId>>;
}

/// The project's settings document.
#[async_trait]
pub trait SettingsRows: Send {
    /// The stored settings, `None` when the project never had any.
    async fn settings(&mut self, project: ProjectId) -> StoreResult<Option<SettingsDocument>>;
    /// Stores the settings, replacing the previous ones.
    async fn put_settings(
        &mut self,
        project: ProjectId,
        document: &SettingsDocument,
    ) -> StoreResult<()>;
}
