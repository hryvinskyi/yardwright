//! The rows the store keeps of projects, and their settings.

use async_trait::async_trait;
use yw_domain::ids::ProjectId;
use yw_domain::project::ProjectSlug;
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
    /// Every project, those that moved to another server included, ordered by id.
    async fn project_ids(&mut self) -> StoreResult<Vec<ProjectId>>;
    /// Every project that has not moved to another server, ordered by id.
    async fn live_project_ids(&mut self) -> StoreResult<Vec<ProjectId>>;
    /// Marks the project as moved to another server, in place of any mark before, or as served
    /// here again with `None`.
    async fn set_project_moved(
        &mut self,
        project: ProjectId,
        moved: Option<&Moved>,
    ) -> StoreResult<()>;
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
