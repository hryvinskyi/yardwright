//! Finding work items.

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::Store;
use yw_domain::handle::Handle;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::ItemId;
use yw_domain::item::{ExternalRef, ItemState, ItemStatus, Listed, Severity, Stage};
use yw_domain::label::LabelFilter;
use yw_domain::ref_scheme::RefSchemeRegistry;

use crate::named::{NamedItem, Names};
use crate::paging::{Page, QueueCursor};
use crate::records::{ItemFilter, PublishedFilter, QueueFilter, QueuePosition};
use crate::work::Work;

/// Which items to list, as a person asks. Every filter given must match.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemQuery {
    /// Only items with this status.
    pub status: Option<ItemStatus>,
    /// Only items the member of this handle holds a claim on, live or stale. A handle no member of
    /// the project has matches no item.
    pub holder: Option<Handle>,
    /// Only the item with this reference.
    pub external_ref: Option<ExternalRef>,
}

/// Which items to list in queue order, as a person asks. Every filter given must match.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemListQuery {
    /// Only items at one of these stages; every stage when empty.
    pub stages: BTreeSet<Stage>,
    /// Only items of this module, one of those the project's settings list.
    pub module: Option<String>,
    /// Only items of this severity.
    pub severity: Option<Severity>,
    /// Only items the member of this handle holds a claim on, live or stale. A handle no member of
    /// the project has matches no item.
    pub holder: Option<Handle>,
    /// Only items that hold a hold (`true`) or hold none (`false`).
    pub held: Option<bool>,
    /// Only items whose reference names an issue of a repository the project tracks (`true`), or
    /// only the others (`false`); with no tracker, no item is published.
    pub published: Option<bool>,
    /// Only items that are part of this one. An item the project does not have has no part.
    pub parent: Option<ItemId>,
    /// Only items told apart by their labels. A label the project does not have matches no item.
    pub labels: Option<LabelFilter>,
}

/// An item as a list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedItem {
    /// The item, with its fields, stage and holds.
    pub state: ItemState,
    /// The handle of the member who created it.
    pub created_by: Handle,
    /// The tracker's page for it.
    pub link: Option<String>,
    /// The issue yw writes it to, when its reference names one of a repository the project
    /// tracks.
    pub published: Option<ExternalRef>,
}

/// One page of a list of items in queue order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemsPage {
    /// Up to a page of the items, in queue order, after the page's cursor.
    pub items: Vec<ListedItem>,
    /// Where the next page starts; `None` on the last page.
    pub next: Option<QueueCursor>,
}

/// Lists the project's items matching a query, each with its creator's handle: whole and ordered
/// by id ([`ListItems::execute`]), or page by page in queue order ([`ListItems::page`]). A filter on
/// the reference is an exact lookup: it answers the one item of that reference, or none.
pub struct ListItems {
    store: Arc<dyn Store>,
    hot_rules: Arc<HotRuleRegistry>,
    ref_schemes: Arc<RefSchemeRegistry>,
}

impl ListItems {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            hot_rules: deps.hot_rules.clone(),
            ref_schemes: deps.ref_schemes.clone(),
        }
    }

    /// One page of the items matching `query`, in queue order (by rank, then id), after the page's
    /// cursor.
    ///
    /// # Errors
    /// [`AppError::Item`] for a module the project's settings do not list; [`AppError::Store`]
    /// when the store fails.
    pub async fn page(
        &self,
        actor: &Actor,
        query: ItemListQuery,
        page: Page<QueueCursor>,
    ) -> Result<ItemsPage, AppError> {
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let settings = work.project_settings(&self.hot_rules).await?;
        let module = query
            .module
            .as_deref()
            .map(|name| Listed::parse(name, settings.lists()))
            .transpose()?;
        let names = Names::load(&mut work).await?;
        let holder = match &query.holder {
            None => None,
            Some(handle) => match names.member(handle) {
                Some(member) => Some(member),
                None => return Ok(ItemsPage::default()),
            },
        };
        let tracker = settings.tracker();
        let filter = QueueFilter {
            stages: query.stages,
            module,
            severity: query.severity,
            holder,
            held: query.held,
            published: query.published.map(|published| PublishedFilter {
                published,
                prefixes: tracker
                    .map(|tracker| {
                        tracker
                            .repos()
                            .iter()
                            .map(|tracked| tracked.repo.reference_prefix())
                            .collect()
                    })
                    .unwrap_or_default(),
            }),
            parent: query.parent,
            labels: query.labels,
        };
        let size = page.size.get();
        let after = page.after.as_ref().map(QueueCursor::position);
        let mut states = work
            .items_in_queue(actor.project, &filter, after, size + 1)
            .await?;
        let more = states.len() > size;
        states.truncate(size);
        let next = states.last().filter(|_| more).map(|state| {
            QueueCursor::from(QueuePosition {
                rank: state.rank.clone(),
                id: state.id,
            })
        });
        let items = states
            .into_iter()
            .map(|state| {
                Ok(ListedItem {
                    created_by: names.handle(state.created_by)?,
                    published: tracker.and_then(|tracker| {
                        tracker
                            .publication(state.external_ref.as_ref())
                            .issue()
                            .cloned()
                    }),
                    link: state
                        .external_ref
                        .as_ref()
                        .and_then(|reference| self.ref_schemes.link(reference)),
                    state,
                })
            })
            .collect::<Result<_, AppError>>()?;
        Ok(ItemsPage { items, next })
    }

    /// The matching items.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        query: ItemQuery,
    ) -> Result<Vec<NamedItem>, AppError> {
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let names = Names::load(&mut work).await?;
        let holder = match &query.holder {
            None => None,
            Some(handle) => match names.member(handle) {
                Some(member) => Some(member),
                None => return Ok(Vec::new()),
            },
        };
        let filter = ItemFilter {
            status: query.status,
            holder,
            external_ref: query.external_ref,
        };
        work.items(actor.project, &filter)
            .await?
            .into_iter()
            .map(|item| names.item(item))
            .collect()
    }
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::use_cases::testing::Env;
    use crate::use_cases::{ClaimItem, ClaimItemInput, Complete};

    #[tokio::test]
    async fn items_filter_by_status_holder_and_reference() {
        let env = Env::new().await;
        let open = env.item("gh:acme/widgets#1").await;
        let held = env.item("gh:acme/widgets#2").await;
        let done = env.item("gh:acme/widgets#3").await;
        let claim = ClaimItem::new(&env.deps);
        for item in [held, done] {
            claim
                .execute(
                    &env.bob.actor,
                    ClaimItemInput {
                        branches: Default::default(),
                        wide: None,
                        item,
                        session: env.bob.session,
                        areas: Vec::new(),
                        kind: None,
                    },
                )
                .await
                .unwrap();
        }
        Complete::new(&env.deps)
            .execute(&env.bob.actor, done)
            .await
            .unwrap();
        let list = ListItems::new(&env.deps);
        let ids = |items: Vec<NamedItem>| {
            items
                .into_iter()
                .map(|named| named.item.id)
                .collect::<Vec<_>>()
        };
        let all = list
            .execute(&env.bob.actor, ItemQuery::default())
            .await
            .unwrap();
        assert_eq!(ids(all), [open, held, done]);
        let by_status = |status| ItemQuery {
            status: Some(status),
            ..ItemQuery::default()
        };
        assert_eq!(
            ids(list
                .execute(&env.bob.actor, by_status(ItemStatus::Open))
                .await
                .unwrap()),
            [open]
        );
        assert_eq!(
            ids(list
                .execute(&env.bob.actor, by_status(ItemStatus::Claimed))
                .await
                .unwrap()),
            [held]
        );
        assert_eq!(
            ids(list
                .execute(&env.bob.actor, by_status(ItemStatus::Done))
                .await
                .unwrap()),
            [done]
        );
        let held_by = |handle: &str| ItemQuery {
            holder: Some(Handle::parse(handle).unwrap()),
            ..ItemQuery::default()
        };
        assert_eq!(
            ids(list
                .execute(&env.alice.actor, held_by("bob"))
                .await
                .unwrap()),
            [held]
        );
        assert!(
            ids(list
                .execute(&env.alice.actor, held_by("nobody"))
                .await
                .unwrap())
            .is_empty(),
            "a handle no member has matches nothing"
        );
        let by_ref = ItemQuery {
            external_ref: Some(ExternalRef::parse("gh:acme/widgets#2").unwrap()),
            ..ItemQuery::default()
        };
        let found = list.execute(&env.alice.actor, by_ref).await.unwrap();
        assert_eq!(found[0].created_by.as_str(), "alice");
        assert_eq!(ids(found), [held]);
    }
}
