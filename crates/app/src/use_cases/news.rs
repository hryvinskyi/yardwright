//! News: what others did to the items a member follows, and what of it they read.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_domain::handle::Handle;
use yw_domain::ids::{EventId, ItemId};
use yw_domain::ref_scheme::RefSchemeRegistry;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::named::{ItemName, NamedEvent, Names};
use crate::ports::Store;
use crate::records::{StoredNews, WhichNews};
use crate::work::Work;

/// The most news a list holds.
pub const MOST_LISTED: usize = 100;

/// The most unread news that is counted.
pub const MOST_COUNTED: usize = 99;

/// One piece of news.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsEntry {
    /// What happened, with the handles of the members it names.
    pub event: NamedEvent,
    /// Who did it; `None` for what a merge, the tracker or yw itself did.
    pub by: Option<Handle>,
    /// The item the member follows.
    pub item: ItemName,
    /// The other item the event names: of a link, a dependency, or a drop into another item.
    pub other: Option<ItemName>,
    /// Whether the member read it.
    pub read: bool,
}

/// The news of a member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsList {
    /// The news, newest first, at most [`MOST_LISTED`].
    pub news: Vec<NewsEntry>,
    /// The newest event of the project when the list was read: marking the news as read up to it
    /// marks nothing that came later. `None` when the project has no event.
    pub through: Option<EventId>,
    /// Whether there is older news than the list holds.
    pub more: bool,
}

/// How much news a member has not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnreadNews {
    /// How many, at most [`MOST_COUNTED`].
    pub count: usize,
    /// Whether there is more than was counted.
    pub more: bool,
}

/// Reads a member's news from the log, and keeps what of it they read. What they did themself is no
/// news to them. Reading is theirs alone: it is no event, and nobody else sees it.
pub struct News {
    store: Arc<dyn Store>,
    ref_schemes: Arc<RefSchemeRegistry>,
}

impl News {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            ref_schemes: deps.ref_schemes.clone(),
        }
    }

    /// The member's newest news, all of it or, when `unread`, what they have not read.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Store`] when the store fails.
    pub async fn list(&self, actor: &Actor, unread: bool) -> Result<NewsList, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let through = work.latest_event(actor.project).await?;
        let which = if unread {
            WhichNews::Unread
        } else {
            WhichNews::All
        };
        let mut found = work
            .news_of(actor.project, actor.member, &which, MOST_LISTED + 1)
            .await?;
        let more = found.len() > MOST_LISTED;
        found.truncate(MOST_LISTED);
        let named: BTreeSet<ItemId> = found
            .iter()
            .flat_map(|news| news.event.kind.items())
            .collect();
        let items: BTreeMap<ItemId, ItemName> = work
            .items_of(actor.project, &named)
            .await?
            .iter()
            .map(|item| (item.id, ItemName::of(item, &self.ref_schemes)))
            .collect();
        let names = Names::load(&mut work).await?;
        let news = found
            .into_iter()
            .filter_map(|news| entry(news, &items, &names).transpose())
            .collect::<Result<_, AppError>>()?;
        Ok(NewsList {
            news,
            through,
            more,
        })
    }

    /// How much news the member has not read.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Store`] when the store fails.
    pub async fn unread(&self, actor: &Actor) -> Result<UnreadNews, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let unread = work
            .unread_news(actor.project, actor.member, MOST_COUNTED + 1)
            .await?;
        Ok(UnreadNews {
            count: unread.min(MOST_COUNTED),
            more: unread > MOST_COUNTED,
        })
    }

    /// Marks these events as read, those of them that are news to the member.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Store`] when the store fails.
    pub async fn open(&self, actor: &Actor, events: BTreeSet<EventId>) -> Result<(), AppError> {
        actor.require_person()?;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let limit = events.len();
        let news = work
            .news_of(
                actor.project,
                actor.member,
                &WhichNews::These(events),
                limit,
            )
            .await?;
        let opened: BTreeSet<EventId> = news
            .iter()
            .filter(|news| !news.read)
            .map(|news| news.event.id)
            .collect();
        if opened.is_empty() {
            return Ok(());
        }
        work.open_news(actor.project, actor.member, &opened).await?;
        work.commit_quietly().await
    }

    /// Marks every event up to `through` as read, but none that did not happen yet.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Store`] when the store fails.
    pub async fn read_through(&self, actor: &Actor, through: EventId) -> Result<(), AppError> {
        actor.require_person()?;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let Some(newest) = work.latest_event(actor.project).await? else {
            return Ok(());
        };
        work.read_news_through(actor.project, actor.member, through.min(newest))
            .await?;
        work.commit_quietly().await
    }
}

/// The news with its names; `None` when the item it is of is not among `items`.
fn entry(
    news: StoredNews,
    items: &BTreeMap<ItemId, ItemName>,
    names: &Names,
) -> Result<Option<NewsEntry>, AppError> {
    let Some(item) = items.get(&news.item) else {
        return Ok(None);
    };
    let other = news.event.kind.items().into_iter();
    let other = other
        .filter(|named| *named != news.item)
        .find_map(|named| items.get(&named).cloned());
    let by = news.event.kind.done_by();
    Ok(Some(NewsEntry {
        by: by.map(|by| names.handle(by)).transpose()?,
        event: names.event(news.event)?,
        item: item.clone(),
        other,
        read: news.read,
    }))
}
