//! The ready list: the work the caller can pick up now, in queue order, and why each other open
//! item cannot be picked up.

use std::collections::BTreeMap;
use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::area::QualifiedArea;
use yw_domain::handle::Handle;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{ItemId, MemberId};
use yw_domain::item::{Hold, Rank};
use yw_domain::ready::{NotReady, ReadyList, ready_items};
use yw_domain::ref_scheme::RefSchemeRegistry;
use yw_domain::settings::ProjectSettings;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::named::{ItemName, NamedItem, Names};
use crate::paging::{Page, QueueCursor};
use crate::ports::{Clock, Store, StoreError};
use crate::records::{ItemFilter, ItemRecord, QueuePosition};
use crate::work::Work;

/// An item the caller can pick up now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadyEntry {
    /// The item, with its creator's handle.
    pub item: NamedItem,
    /// The tracker's page for it.
    pub link: Option<String>,
    /// The member whose claim on it went stale; taking it is an explicit takeover.
    pub stale_holder: Option<Handle>,
}

/// Why an open item cannot be picked up now, its members named by handle and its items by
/// reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NamedNotReady {
    /// A member's live claim holds it.
    Claimed {
        /// The holder.
        holder: Handle,
    },
    /// It is held until something happens or someone decides.
    Held {
        /// Its holds, in the order they were set.
        holds: Vec<Hold>,
    },
    /// Items it waits for are neither done nor closed.
    BlockedBy {
        /// Those items, in id order.
        items: Vec<ItemName>,
    },
    /// An area of its hint is held by another member's live claim.
    AreaHeld {
        /// The area.
        area: QualifiedArea,
        /// The holder.
        holder: Handle,
        /// The item of the holder's claim.
        item: ItemName,
    },
}

/// An open item that is not ready, with every reason why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExcludedEntry {
    /// The item, with its creator's handle.
    pub item: NamedItem,
    /// The tracker's page for it.
    pub link: Option<String>,
    /// Why it is not ready: its claim first, then its holds, then its blockers, then the held
    /// areas.
    pub reasons: Vec<NamedNotReady>,
}

/// The ready list and the open items left out of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReadyView {
    /// The items the caller can pick up, in queue order.
    pub ready: Vec<ReadyEntry>,
    /// The open items that are not ready, in the same order.
    pub excluded: Vec<ExcludedEntry>,
    /// Every item of the project in queue order, whoever holds it and however far it got.
    pub queue: Vec<ItemId>,
}

/// One page of the ready list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReadyPage {
    /// Up to a page of the items the caller can pick up, in queue order, after the page's cursor.
    pub ready: Vec<ReadyEntry>,
    /// The open items that are not ready and sit between the page's cursor and its last ready
    /// item, in queue order; on the last page, every one after the cursor.
    pub excluded: Vec<ExcludedEntry>,
    /// Where the next page starts; `None` on the last page.
    pub next: Option<QueueCursor>,
}

/// Shows the ready list as the caller sees it. Every role may read it, the importer included.
pub struct Ready {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    hot_rules: Arc<HotRuleRegistry>,
    ref_schemes: Arc<RefSchemeRegistry>,
}

impl Ready {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            hot_rules: deps.hot_rules.clone(),
            ref_schemes: deps.ref_schemes.clone(),
        }
    }

    /// The ready list now.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub async fn execute(&self, actor: &Actor) -> Result<ReadyView, AppError> {
        Ok(self.read(actor).await?.0)
    }

    /// One page of the ready list now: up to the page's size of the items the caller can pick up
    /// after its cursor, with the items left out among them. The list is worked out whole each
    /// time, so a page read later follows the queue as it is then.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub async fn page(
        &self,
        actor: &Actor,
        page: Page<QueueCursor>,
    ) -> Result<ReadyPage, AppError> {
        let (view, positions) = self.read(actor).await?;
        let place = |id: ItemId| {
            positions.get(&id).cloned().ok_or_else(|| {
                AppError::Store(StoreError::Corrupt {
                    what: format!("the ready list names item {id}, which has no place"),
                })
            })
        };
        let ready = view
            .ready
            .into_iter()
            .map(|entry| Ok((place(entry.item.item.id)?, entry)))
            .collect::<Result<Vec<_>, AppError>>()?;
        let excluded = view
            .excluded
            .into_iter()
            .map(|entry| Ok((place(entry.item.item.id)?, entry)))
            .collect::<Result<Vec<_>, AppError>>()?;
        let after = page.after.as_ref().map(QueueCursor::position);
        let (ready, excluded, next) = page_span(ready, excluded, after, page.size.get());
        Ok(ReadyPage {
            ready,
            excluded,
            next: next.map(QueueCursor::from),
        })
    }

    async fn read(
        &self,
        actor: &Actor,
    ) -> Result<(ReadyView, BTreeMap<ItemId, QueuePosition>), AppError> {
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let settings = work.project_settings(&self.hot_rules).await?;
        let names = Names::load(&mut work).await?;
        let scope = ReadyScope {
            me: actor.member,
            now,
            settings: &settings,
            schemes: &self.ref_schemes,
        };
        scope.view_with_places(&mut work, &names).await
    }
}

/// The ready entries after `after`, up to `size` of them, with the left-out entries after `after`
/// and at or before the last ready entry taken, and the place the next page starts after. When no
/// ready entry follows the ones taken, the page is the last: it takes every left-out entry after
/// `after` and has no next place. Both lists are in queue order.
fn page_span<R, E>(
    ready: Vec<(QueuePosition, R)>,
    excluded: Vec<(QueuePosition, E)>,
    after: Option<&QueuePosition>,
    size: usize,
) -> (Vec<R>, Vec<E>, Option<QueuePosition>) {
    let past = |position: &QueuePosition| after.is_none_or(|after| position > after);
    let mut following = ready.into_iter().filter(|(position, _)| past(position));
    let taken: Vec<(QueuePosition, R)> = following.by_ref().take(size).collect();
    let more = following.next().is_some();
    let next = if more {
        taken.last().map(|(position, _)| position.clone())
    } else {
        None
    };
    let excluded = excluded
        .into_iter()
        .filter(|(position, _)| past(position))
        .filter(|(position, _)| next.as_ref().is_none_or(|last| position <= last))
        .map(|(_, entry)| entry)
        .collect();
    let ready = taken.into_iter().map(|(_, entry)| entry).collect();
    (ready, excluded, next)
}

/// Whose ready list, when, under which settings, with which reference schemes.
pub(crate) struct ReadyScope<'a> {
    /// The member it is for.
    pub(crate) me: MemberId,
    /// The time it is computed at.
    pub(crate) now: OffsetDateTime,
    /// The project's settings.
    pub(crate) settings: &'a ProjectSettings,
    /// The reference schemes giving the trackers' pages.
    pub(crate) schemes: &'a RefSchemeRegistry,
}

impl ReadyScope<'_> {
    /// The ready list, read inside the transaction's project.
    pub(crate) async fn view(&self, work: &mut Work, names: &Names) -> Result<ReadyView, AppError> {
        Ok(self.view_with_places(work, names).await?.0)
    }

    /// The ready list, with the place in the queue of every item it names.
    async fn view_with_places(
        &self,
        work: &mut Work,
        names: &Names,
    ) -> Result<(ReadyView, BTreeMap<ItemId, QueuePosition>), AppError> {
        let project = work.project_id();
        let items = work.items(project, &ItemFilter::default()).await?;
        let claims = work.claims(project).await?;
        let graph = work.dependencies(project).await?;
        let queued = work.queue(project).await?;
        let queue = queued.iter().map(|queued| queued.id).collect();
        let ranks: BTreeMap<ItemId, Rank> = queued
            .into_iter()
            .map(|queued| (queued.id, queued.rank))
            .collect();
        let mut holds: BTreeMap<ItemId, Vec<Hold>> = BTreeMap::new();
        for (item, hold) in work.all_holds(project).await? {
            holds.entry(item).or_default().push(hold);
        }
        let candidates = items
            .iter()
            .map(|item| {
                let rank = ranks.get(&item.id).ok_or_else(|| {
                    AppError::Store(StoreError::Corrupt {
                        what: format!("item {} has no place in the queue", item.id),
                    })
                })?;
                let held = holds.get(&item.id).map_or(&[][..], Vec::as_slice);
                Ok(item.candidate(rank, held))
            })
            .collect::<Result<Vec<_>, AppError>>()?;
        let list = ready_items(
            &candidates,
            &claims,
            &graph,
            self.me,
            self.now,
            self.settings,
        );
        let by_id: BTreeMap<ItemId, &ItemRecord> =
            items.iter().map(|item| (item.id, item)).collect();
        let view = Naming {
            by_id,
            names,
            schemes: self.schemes,
        }
        .view(list, queue)?;
        let places = ranks
            .into_iter()
            .map(|(id, rank)| (id, QueuePosition { rank, id }))
            .collect();
        Ok((view, places))
    }
}

/// Names the ids of a ready list.
struct Naming<'a> {
    by_id: BTreeMap<ItemId, &'a ItemRecord>,
    names: &'a Names,
    schemes: &'a RefSchemeRegistry,
}

impl Naming<'_> {
    fn view(&self, list: ReadyList, queue: Vec<ItemId>) -> Result<ReadyView, AppError> {
        let ready = list
            .ready
            .into_iter()
            .map(|ready| {
                let record = self.record(ready.item)?;
                Ok(ReadyEntry {
                    link: self.link(record),
                    item: self.names.item(record.clone())?,
                    stale_holder: ready
                        .stale_claim
                        .map(|member| self.names.handle(member))
                        .transpose()?,
                })
            })
            .collect::<Result<_, AppError>>()?;
        let excluded = list
            .excluded
            .into_iter()
            .map(|excluded| {
                let record = self.record(excluded.item)?;
                Ok(ExcludedEntry {
                    link: self.link(record),
                    item: self.names.item(record.clone())?,
                    reasons: excluded
                        .reasons
                        .into_iter()
                        .map(|reason| self.reason(reason))
                        .collect::<Result<_, AppError>>()?,
                })
            })
            .collect::<Result<_, AppError>>()?;
        Ok(ReadyView {
            ready,
            excluded,
            queue,
        })
    }

    fn reason(&self, reason: NotReady) -> Result<NamedNotReady, AppError> {
        Ok(match reason {
            NotReady::Claimed { member } => NamedNotReady::Claimed {
                holder: self.names.handle(member)?,
            },
            NotReady::Held { holds } => NamedNotReady::Held { holds },
            NotReady::BlockedBy { items } => NamedNotReady::BlockedBy {
                items: items
                    .into_iter()
                    .map(|id| self.name(id))
                    .collect::<Result<_, _>>()?,
            },
            NotReady::AreaHeld { area, member, item } => NamedNotReady::AreaHeld {
                area,
                holder: self.names.handle(member)?,
                item: self.name(item)?,
            },
        })
    }

    fn record(&self, id: ItemId) -> Result<&ItemRecord, AppError> {
        self.by_id.get(&id).copied().ok_or_else(|| {
            AppError::Store(StoreError::Corrupt {
                what: format!("the ready list names item {id}, which does not exist"),
            })
        })
    }

    fn name(&self, id: ItemId) -> Result<ItemName, AppError> {
        Ok(ItemName::of(self.record(id)?, self.schemes))
    }

    fn link(&self, record: &ItemRecord) -> Option<String> {
        ItemName::of(record, self.schemes).link
    }
}

#[cfg(test)]
mod page_tests;

#[cfg(test)]
mod tests {
    use yw_domain::ids::ItemId;
    use yw_domain::import::{ImportBatch, Listing, ReportedItem};
    use yw_domain::item::{ExternalRef, Priority, SourceId, Title};

    use super::*;
    use crate::use_cases::testing::{Env, Person};
    use crate::use_cases::{ClaimItem, ClaimItemInput, Status, UpsertItems};

    fn reported(text: &str, priority: u8, hint: &[&str], blocked_by: &[&str]) -> ReportedItem {
        ReportedItem {
            reference: ExternalRef::parse(text).unwrap(),
            title: Title::parse(&format!("Work on {text}")).unwrap(),
            closed: false,
            listing: Some(Listing {
                areas_hint: hint.iter().map(|h| (*h).to_owned()).collect(),
                priority: Priority::new(priority).unwrap(),
                source_status: None,
                blocked_by: blocked_by
                    .iter()
                    .map(|b| ExternalRef::parse(b).unwrap())
                    .collect(),
            }),
        }
    }

    async fn import(env: &Env, items: Vec<ReportedItem>) {
        let batch =
            ImportBatch::new(Some(SourceId::parse("board").unwrap()), false, items).unwrap();
        UpsertItems::new(&env.deps)
            .execute(&env.importer, batch)
            .await
            .unwrap();
    }

    async fn claim(env: &Env, who: &Person, item: ItemId, areas: &[&str]) {
        ClaimItem::new(&env.deps)
            .execute(
                &who.actor,
                ClaimItemInput {
                    branches: Default::default(),
                    wide: None,
                    item,
                    session: who.session,
                    areas: areas.iter().map(|a| (*a).to_owned()).collect(),
                    kind: None,
                },
            )
            .await
            .unwrap();
    }

    fn refs(entries: &[ReadyEntry]) -> Vec<String> {
        entries
            .iter()
            .filter_map(|entry| {
                entry
                    .item
                    .item
                    .external_ref
                    .as_ref()
                    .map(ToString::to_string)
            })
            .collect()
    }

    #[tokio::test]
    async fn the_ready_list_is_soonest_first_and_names_why_the_rest_is_not_ready() {
        let env = Env::new().await;
        import(
            &env,
            vec![
                reported("gh:acme/web#1", 2, &[], &[]),
                reported("gh:acme/web#2", 0, &[], &["gh:acme/web#1"]),
                reported("gh:acme/web#3", 1, &["billing"], &[]),
                reported("gh:acme/web#4", 3, &[], &[]),
            ],
        )
        .await;
        let held = env.item("gh:acme/web#9").await;
        claim(&env, &env.bob, held, &["billing"]).await;
        let view = Ready::new(&env.deps)
            .execute(&env.alice.actor)
            .await
            .unwrap();
        assert_eq!(refs(&view.ready), ["gh:acme/web#1", "gh:acme/web#4"]);
        let link = view.ready[0].link.as_deref();
        assert_eq!(link, Some("https://github.com/acme/web/issues/1"));
        let reasons: Vec<(String, Vec<NamedNotReady>)> = view
            .excluded
            .iter()
            .map(|entry| {
                (
                    entry.item.item.external_ref.as_ref().unwrap().to_string(),
                    entry.reasons.clone(),
                )
            })
            .collect();
        assert_eq!(reasons.len(), 3);
        assert_eq!(reasons[0].0, "gh:acme/web#2");
        let NamedNotReady::BlockedBy { items } = &reasons[0].1[0] else {
            panic!("not blocked: {reasons:?}");
        };
        assert_eq!(
            items[0].external_ref.as_ref().unwrap().to_string(),
            "gh:acme/web#1"
        );
        assert_eq!(reasons[1].0, "gh:acme/web#3");
        let NamedNotReady::AreaHeld { holder, item, .. } = &reasons[1].1[0] else {
            panic!("not held: {reasons:?}");
        };
        assert_eq!(holder.as_str(), "bob");
        assert_eq!(item.id, held);
        assert_eq!(reasons[2].0, "gh:acme/web#9");
        assert_eq!(
            reasons[2].1,
            [NamedNotReady::Claimed {
                holder: holder.clone()
            }]
        );
    }

    #[tokio::test]
    async fn each_member_sees_the_list_from_where_they_stand() {
        let env = Env::new().await;
        import(&env, vec![reported("gh:acme/web#3", 1, &["billing"], &[])]).await;
        let held = env.item("gh:acme/web#9").await;
        claim(&env, &env.bob, held, &["billing"]).await;
        let ready = Ready::new(&env.deps);
        let bobs = ready.execute(&env.bob.actor).await.unwrap();
        assert_eq!(
            refs(&bobs.ready),
            ["gh:acme/web#3"],
            "bob holds the area himself"
        );
        let alices = ready.execute(&env.alice.actor).await.unwrap();
        assert!(alices.ready.is_empty());
    }

    #[tokio::test]
    async fn the_importer_reads_the_ready_list_and_the_status_carries_it() {
        let env = Env::new().await;
        import(&env, vec![reported("gh:acme/web#1", 2, &[], &[])]).await;
        let view = Ready::new(&env.deps).execute(&env.importer).await.unwrap();
        assert_eq!(refs(&view.ready), ["gh:acme/web#1"]);
        let status = Status::new(&env.deps)
            .execute(&env.alice.actor)
            .await
            .unwrap();
        assert_eq!(status.ready, view);
    }
}
