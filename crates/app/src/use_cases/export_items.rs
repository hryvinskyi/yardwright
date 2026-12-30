//! Reading every item of a project, for a file of them.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::claim::Claim;
use yw_domain::ids::ItemId;
use yw_domain::item::ItemStatus;
use yw_domain::project::{ProjectName, ProjectSlug};
use yw_domain::ref_scheme::RefSchemeRegistry;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, Store};
use crate::use_cases::ItemView;
use crate::use_cases::authenticate::is_there;
use crate::use_cases::item_context::{Contexts, ItemContext, ItemContextInput};
use crate::work::Work;

/// The most items one part holds.
const PART: usize = 200;

/// Whose items are read, and since when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemsExport {
    /// The slug of the project.
    pub slug: ProjectSlug,
    /// Its name, when an admin gave it one.
    pub name: Option<ProjectName>,
    /// When the reading began.
    pub started_at: OffsetDateTime,
}

/// An item with all that is read of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedItem {
    /// The item and its claim.
    pub item: ItemView,
    /// Its context.
    pub context: ItemContext,
    /// When something of it last changed.
    pub changed_at: Option<OffsetDateTime>,
    /// When it was completed; `None` unless it is done.
    pub completed_at: Option<OffsetDateTime>,
}

/// Some of a project's items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemsPart {
    /// The items, ordered by id.
    pub items: Vec<ExportedItem>,
    /// The item the next part starts after; `None` on the last part.
    pub next: Option<ItemId>,
}

/// Reads the items of the caller's project part by part, for a person. Each part is a transaction of its
/// own, so whoever takes the parts slowly holds nothing between two of them. So the parts together are
/// not the project at one moment: each item is in them once, as it was when its part was read.
pub struct ExportItems {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ref_schemes: Arc<RefSchemeRegistry>,
}

impl ExportItems {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ref_schemes: deps.ref_schemes.clone(),
        }
    }

    /// Whose items the caller is about to read.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Store`] when the store fails.
    pub async fn begin(&self, actor: &Actor) -> Result<ItemsExport, AppError> {
        actor.require_person()?;
        let started_at = self.clock.now();
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let project = work.its_project().await?;
        Ok(ItemsExport {
            slug: project.slug,
            name: project.look.name,
            started_at,
        })
    }

    /// The part after the item `after`, or the first one without it. Each item has as many bytes of the
    /// text of its newest notes as `notes_budget` says.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Unauthorized`] for a member who is none
    /// any more, and once the time of a project that is to be deleted ran out;
    /// [`AppError::StoredSettings`] when the stored settings no longer parse; [`AppError::Store`] when
    /// the store fails.
    pub async fn next(
        &self,
        actor: &Actor,
        after: Option<ItemId>,
        notes_budget: usize,
    ) -> Result<ItemsPart, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let project = actor.project;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        if !is_there(&mut *work, project, now).await? {
            return Err(AppError::Unauthorized);
        }
        let mut ids = work.item_ids_after(project, after, PART + 1).await?;
        let goes_on = ids.len() > PART;
        ids.truncate(PART);
        let next = ids.last().copied().filter(|_| goes_on);
        let ids: BTreeSet<ItemId> = ids.into_iter().collect();

        let contexts = Contexts::load(&mut work, &self.ref_schemes).await?;
        let times = work.item_times(project, &ids).await?;
        let claims = work.claims(project).await?.into_iter();
        let mut claims: BTreeMap<ItemId, Claim> = claims.map(|claim| (claim.item, claim)).collect();
        let mut items = Vec::with_capacity(ids.len());
        for item in work.items_of(project, &ids).await? {
            let input = ItemContextInput {
                item: item.id,
                notes_budget,
            };
            let context = contexts.of(&mut work, actor.member, input).await?;
            let times = times.get(&item.id);
            let is_done = item.status == ItemStatus::Done;
            let claim = claims.remove(&item.id);
            let names = contexts.names();
            items.push(ExportedItem {
                item: ItemView {
                    item: names.item(item)?,
                    claim: claim.map(|claim| names.claim(claim)).transpose()?,
                },
                context,
                changed_at: times.map(|times| times.changed_at),
                completed_at: times
                    .filter(|_| is_done)
                    .and_then(|times| times.completed_at),
            });
        }
        Ok(ItemsPart { items, next })
    }
}

#[cfg(test)]
#[path = "export_items_tests.rs"]
mod tests;
