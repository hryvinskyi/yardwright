//! Who follows an item, and what of its news they read.

use std::collections::BTreeSet;

use async_trait::async_trait;

use yw_domain::ids::{EventId, ItemId, MemberId, ProjectId};

use super::store::StoreResult;
use crate::records::{FollowedBy, StoredNews, WhichNews};

/// The members who follow items, and how far each read what happened to them. News is not kept apart:
/// it is read from the log, of the events [`yw_domain::event::EventKind::is_news_to`] answers for.
#[async_trait]
pub trait NewsRows: Send {
    /// Makes the member follow the item from the newest event of the project on. Changes nothing
    /// for one who follows it already, nor, for a [`FollowedBy::Deed`], for one who ended their
    /// follow. Answers whether the follow began.
    async fn follow(
        &mut self,
        project: ProjectId,
        item: ItemId,
        member: MemberId,
        by: FollowedBy,
    ) -> StoreResult<bool>;
    /// Ends the member's follow of the item, and remembers that they ended it, also for one who
    /// never followed it.
    async fn unfollow(
        &mut self,
        project: ProjectId,
        item: ItemId,
        member: MemberId,
    ) -> StoreResult<()>;
    /// Whether the member follows the item.
    async fn follows(
        &mut self,
        project: ProjectId,
        item: ItemId,
        member: MemberId,
    ) -> StoreResult<bool>;
    /// Up to `limit` events that are news to the member: of the items they follow, each since they
    /// began to follow its item, newest first, an event of two such items once.
    async fn news_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
        which: &WhichNews,
        limit: usize,
    ) -> StoreResult<Vec<StoredNews>>;
    /// How many events [`Self::news_of`] would answer of what the member has not read, counted no
    /// further than `limit`.
    async fn unread_news(
        &mut self,
        project: ProjectId,
        member: MemberId,
        limit: usize,
    ) -> StoreResult<usize>;
    /// Marks these events as read by the member.
    async fn open_news(
        &mut self,
        project: ProjectId,
        member: MemberId,
        events: &BTreeSet<EventId>,
    ) -> StoreResult<()>;
    /// Marks every event up to `through` as read by the member. What they read further stays read.
    async fn read_news_through(
        &mut self,
        project: ProjectId,
        member: MemberId,
        through: EventId,
    ) -> StoreResult<()>;
    /// Forgets what the member follows and what they read.
    async fn forget_news_of(&mut self, project: ProjectId, member: MemberId) -> StoreResult<()>;
}
