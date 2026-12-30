//! A member following an item, or no longer.

use std::sync::Arc;

use yw_domain::ids::ItemId;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::Store;
use crate::records::FollowedBy;
use crate::use_cases::lookups::existing_item;
use crate::work::Work;

/// Begins or ends a member's follow of an item, for themself alone. Whoever follows an item reads
/// what others do to it as news, from the moment they began. A member also begins to follow an item
/// they make, claim, take over or write a note on, unless they ended their follow of it: then only
/// they begin it again, here.
pub struct FollowItem {
    store: Arc<dyn Store>,
}

impl FollowItem {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
        }
    }

    /// Makes the member follow the item when `following`, and ends their follow otherwise.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] when the project has no
    /// such item; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        item: ItemId,
        following: bool,
    ) -> Result<(), AppError> {
        actor.require_person()?;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        existing_item(&mut work, item).await?;
        if following {
            work.follow(actor.project, item, actor.member, FollowedBy::Hand)
                .await?;
        } else {
            work.unfollow(actor.project, item, actor.member).await?;
        }
        work.commit_quietly().await
    }
}
