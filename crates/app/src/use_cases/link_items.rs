//! A member relating one item to another.

use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::dependency::hand_over;
use yw_domain::event::{DependencyAdded, DependencyRemoved, EventKind};
use yw_domain::ids::{ItemId, MemberId};
use yw_domain::item::{ChangeReason, FieldEdit, Item, ItemChanges, Link, LinkKind, after_merge};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, EventNotifier, Store};
use crate::work::Work;

/// The link a member records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkItemsInput {
    /// The item it is recorded on.
    pub from: ItemId,
    /// The item it points to.
    pub to: ItemId,
    /// How they relate.
    pub kind: LinkKind,
}

/// The link stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkMade {
    /// The link.
    pub link: Link,
    /// The item a `same` link dropped into the other, when it dropped one.
    pub dropped: Option<ItemId>,
    /// Whether the two items were already related this way; nothing changed then.
    pub existing: bool,
}

/// Links one item to another. A `same` link drops the newer of the two into the older in the same
/// transaction, and is refused while the newer is claimed; the older then takes over what waited
/// for the newer and what was part of it. A pair already related this way — a `differs` answer
/// either way round — is answered as it is and changes nothing.
pub struct LinkItems {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl LinkItems {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Records the link.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an unknown item;
    /// [`AppError::Item`] for a link of an item to itself or a `same` link whose newer item is
    /// claimed; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: LinkItemsInput,
    ) -> Result<LinkMade, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let project = actor.project;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let mut from = work.aggregate(input.from).await?;
        let mut to = work.aggregate(input.to).await?;
        let stored = work
            .links_of(project, input.from)
            .await?
            .into_iter()
            .find(|link| link.kind == input.kind && link.answers(input.from, input.to));
        if let Some(link) = stored {
            return Ok(LinkMade {
                link,
                dropped: None,
                existing: true,
            });
        }
        let (link, dropped) =
            link_loaded(&mut work, &mut from, &mut to, input.kind, actor.member, now).await?;
        work.commit(&*self.notifier).await?;
        Ok(LinkMade {
            link,
            dropped,
            existing: false,
        })
    }
}

/// Links item `from` to item `to` as `kind` in `work`, by `by` at `now`, and answers the link and
/// the item a `same` link dropped.
///
/// # Errors
/// [`AppError::NotFound`] for an unknown item; [`AppError::Item`] for a link the items refuse;
/// [`AppError::Store`] when the store fails.
pub(crate) async fn record_link(
    work: &mut Work,
    from: ItemId,
    to: ItemId,
    kind: LinkKind,
    by: MemberId,
    now: OffsetDateTime,
) -> Result<(Link, Option<ItemId>), AppError> {
    let mut from = work.aggregate(from).await?;
    let mut to = work.aggregate(to).await?;
    link_loaded(work, &mut from, &mut to, kind, by, now).await
}

/// Links the loaded item `from` to the loaded item `to`, storing the link and both items' changes.
/// An item a `same` link drops hands what waited for it, and what is part of it, to the item it
/// went into.
async fn link_loaded(
    work: &mut Work,
    from: &mut Item,
    to: &mut Item,
    kind: LinkKind,
    by: MemberId,
    now: OffsetDateTime,
) -> Result<(Link, Option<ItemId>), AppError> {
    let project = work.project_id();
    let events = from.link(to, kind, by, now)?;
    let dropped = events.iter().find_map(|event| {
        if let EventKind::ItemDropped(dropped) = event {
            Some((dropped.item, dropped.into))
        } else {
            None
        }
    });
    let link = Link {
        from: from.state().id,
        to: to.state().id,
        kind,
        by,
        at: now,
    };
    work.insert_link(project, &link).await?;
    work.save_item_state(project, to.state()).await?;
    work.save_item(from, now, events).await?;
    if let Some((dropped, Some(into))) = dropped {
        hand_waiters_over(work, dropped, into, by, now).await?;
        hand_subtasks_over(work, dropped, into, by, now).await?;
    }
    Ok((link, dropped.map(|(dropped, _)| dropped)))
}

/// Makes everything that waited for `dropped` wait for `into`, the item it was dropped into: the
/// dependencies on it, then the holds until it reaches a point, each change recorded on the item
/// that waits. A hold `into` already met, by its status and the pull requests of it reported
/// merged, is lifted rather than handed over.
async fn hand_waiters_over(
    work: &mut Work,
    dropped: ItemId,
    into: ItemId,
    by: MemberId,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    let project = work.project_id();
    let graph = work.dependencies(project).await?;
    for handed in hand_over(&graph, dropped, into) {
        let removed = handed.removed;
        work.delete_dependency(project, removed.item, removed.blocked_by)
            .await?;
        work.record(
            now,
            EventKind::DependencyRemoved(DependencyRemoved {
                item: removed.item,
                blocked_by: removed.blocked_by,
                by,
            }),
        )
        .await?;
        if let Some(added) = handed.added {
            work.save_dependency(project, &added).await?;
            work.record(
                now,
                EventKind::DependencyAdded(DependencyAdded {
                    item: added.item,
                    blocked_by: added.blocked_by,
                    by,
                }),
            )
            .await?;
        }
    }
    let into_status = work.aggregate(into).await?.state().status;
    let into_merged = work.computed_links(project, into).await?.merged();
    for held in work.items_waiting_for(project, dropped).await? {
        let mut item = work.aggregate(held).await?;
        let events = item.hand_holds_over(dropped, into, into_status, &into_merged, by);
        work.save_item(&item, now, events).await?;
    }
    Ok(())
}

/// Moves everything that is part of `dropped` to where merging it into `into` puts it, each change
/// recorded on the item that moves. `dropped` stays part of what it was.
async fn hand_subtasks_over(
    work: &mut Work,
    dropped: ItemId,
    into: ItemId,
    by: MemberId,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    let project = work.project_id();
    let tree = work.subtasks(project).await?;
    for (part, parent) in after_merge(&tree, dropped, into) {
        let changes = ItemChanges {
            parent: Some(parent.map_or(FieldEdit::Clear, FieldEdit::Set)),
            ..ItemChanges::default()
        };
        let reason = ChangeReason::parse(&format!("#{dropped} is the same work as #{into}."))?;
        let mut item = work.aggregate(part).await?;
        let events = item.edit(changes, by, reason)?;
        work.save_item(&item, now, events).await?;
    }
    Ok(())
}
