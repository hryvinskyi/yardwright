//! A member taking back how two items relate.

use std::sync::Arc;

use yw_domain::ids::ItemId;
use yw_domain::item::{ChangeReason, LinkKind};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, EventNotifier, Store};
use crate::use_cases::lookups::existing_item;
use crate::work::Work;

/// The link a member takes back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlinkItemsInput {
    /// The one item.
    pub item: ItemId,
    /// The other.
    pub other: ItemId,
    /// How they relate until now.
    pub kind: LinkKind,
    /// Why they no longer do.
    pub reason: ChangeReason,
}

/// Takes the link of a kind between two items back, for any member and from either of the two. When
/// each is linked to the other this way, the one recorded on `item` goes. A `same` link stays,
/// since it closed one of the items. Taking back a link that is not there changes nothing.
pub struct UnlinkItems {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl UnlinkItems {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Takes the link back, and answers whether there was one.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an item the project
    /// does not have; [`AppError::Item`] for a `same` link; [`AppError::Store`] when the store
    /// fails.
    pub async fn execute(&self, actor: &Actor, input: UnlinkItemsInput) -> Result<bool, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let project = actor.project;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        existing_item(&mut work, input.item).await?;
        existing_item(&mut work, input.other).await?;
        let links = work.links_of(project, input.item).await?;
        let recorded = |from, to| {
            links
                .iter()
                .find(|link| link.kind == input.kind && link.answers(from, to))
        };
        let Some(link) =
            recorded(input.item, input.other).or_else(|| recorded(input.other, input.item))
        else {
            return Ok(false);
        };
        let taken_back = link.take_back(actor.member, input.reason)?;
        work.delete_link(project, link).await?;
        work.record(now, taken_back).await?;
        work.commit(&*self.notifier).await?;
        Ok(true)
    }
}
