//! Who follows an item and what of its news they read, of the in-memory store.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;

use yw_domain::ids::{EventId, ItemId, MemberId, ProjectId};

use super::MemoryTx;
use crate::ports::{EventRows, NewsRows, StoreResult};
use crate::records::{FollowedBy, StoredNews, WhichNews};

/// Whether a member follows an item, and the newest event when that was last decided.
#[derive(Debug, Clone, Copy)]
struct Follow {
    following: bool,
    since: Option<EventId>,
}

/// What each member follows and read.
#[derive(Debug, Clone, Default)]
pub(super) struct NewsState {
    follows: BTreeMap<(ProjectId, MemberId, ItemId), Follow>,
    through: BTreeMap<(ProjectId, MemberId), EventId>,
    opened: BTreeSet<(ProjectId, MemberId, EventId)>,
}

impl NewsState {
    /// Whether every item and member named is there, as `item` and `member` tell.
    pub(super) fn holds(
        &self,
        item: impl Fn(ProjectId, ItemId) -> bool,
        member: impl Fn(ProjectId, MemberId) -> bool,
    ) -> bool {
        let followers = self.follows.keys();
        followers
            .map(|(project, by, on)| member(*project, *by) && item(*project, *on))
            .chain(self.through.keys().map(|(p, by)| member(*p, *by)))
            .chain(self.opened.iter().map(|(p, by, _)| member(*p, *by)))
            .all(|there| there)
    }

    fn has_read(&self, project: ProjectId, member: MemberId, event: EventId) -> bool {
        self.through
            .get(&(project, member))
            .is_some_and(|through| event <= *through)
            || self.opened.contains(&(project, member, event))
    }

    /// Whether the member followed the item already when `event` happened.
    fn followed_at(
        &self,
        (project, member, item): (ProjectId, MemberId, ItemId),
        event: EventId,
    ) -> bool {
        self.follows
            .get(&(project, member, item))
            .is_some_and(|follow| {
                follow.following && follow.since.is_none_or(|since| event > since)
            })
    }
}

#[async_trait]
impl NewsRows for MemoryTx {
    async fn follow(
        &mut self,
        project: ProjectId,
        item: ItemId,
        member: MemberId,
        by: FollowedBy,
    ) -> StoreResult<bool> {
        let since = self.latest_event(project).await?;
        let key = (project, member, item);
        let begins = match self.work.news.follows.get(&key) {
            None => true,
            Some(before) => !before.following && by == FollowedBy::Hand,
        };
        if begins {
            let follow = Follow {
                following: true,
                since,
            };
            self.work.news.follows.insert(key, follow);
        }
        Ok(begins)
    }

    async fn unfollow(
        &mut self,
        project: ProjectId,
        item: ItemId,
        member: MemberId,
    ) -> StoreResult<()> {
        let ended = Follow {
            following: false,
            since: None,
        };
        self.work
            .news
            .follows
            .insert((project, member, item), ended);
        Ok(())
    }

    async fn follows(
        &mut self,
        project: ProjectId,
        item: ItemId,
        member: MemberId,
    ) -> StoreResult<bool> {
        let follow = self.work.news.follows.get(&(project, member, item));
        Ok(follow.is_some_and(|follow| follow.following))
    }

    async fn news_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
        which: &WhichNews,
        limit: usize,
    ) -> StoreResult<Vec<StoredNews>> {
        let news = &self.work.news;
        Ok(self
            .work
            .events
            .iter()
            .rev()
            .filter(|event| event.project == project && event.kind.is_news_to(member))
            .filter_map(|event| {
                let mut named = event.kind.items().into_iter();
                let item =
                    named.find(|item| news.followed_at((project, member, *item), event.id))?;
                Some(StoredNews {
                    event: event.clone(),
                    item,
                    read: news.has_read(project, member, event.id),
                })
            })
            .filter(|found| match which {
                WhichNews::All => true,
                WhichNews::Unread => !found.read,
                WhichNews::These(events) => events.contains(&found.event.id),
            })
            .take(limit)
            .collect())
    }

    async fn unread_news(
        &mut self,
        project: ProjectId,
        member: MemberId,
        limit: usize,
    ) -> StoreResult<usize> {
        let unread = self.news_of(project, member, &WhichNews::Unread, limit);
        Ok(unread.await?.len())
    }

    async fn open_news(
        &mut self,
        project: ProjectId,
        member: MemberId,
        events: &BTreeSet<EventId>,
    ) -> StoreResult<()> {
        let opened = events.iter().map(|event| (project, member, *event));
        self.work.news.opened.extend(opened);
        Ok(())
    }

    async fn read_news_through(
        &mut self,
        project: ProjectId,
        member: MemberId,
        through: EventId,
    ) -> StoreResult<()> {
        let news = &mut self.work.news;
        let reached = news.through.entry((project, member)).or_insert(through);
        *reached = (*reached).max(through);
        Ok(())
    }

    async fn forget_news_of(&mut self, project: ProjectId, member: MemberId) -> StoreResult<()> {
        let news = &mut self.work.news;
        news.follows
            .retain(|(p, by, _), _| (*p, *by) != (project, member));
        news.through.remove(&(project, member));
        news.opened
            .retain(|(p, by, _)| (*p, *by) != (project, member));
        Ok(())
    }
}
