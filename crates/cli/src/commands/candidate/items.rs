//! What the work items of the changes say of the order in which these go out.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use yw_candidate::{ChangeName, Need, Needed};
use yw_client::ClientError;
use yw_client::api::{ItemContext, RelatedItem};
use yw_domain::dependency::stops_blocking;
use yw_domain::ids::ItemId;
use yw_domain::item::ItemKey;
use yw_run_local::ListedChange;

use crate::context::{Connection, Context};
use crate::failure::Failure;

/// How much is known of what the items wait for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum BlockersRead {
    /// No change names its item, so nobody was asked.
    NoItems,
    /// Everything.
    All,
    /// The server told of some of them only.
    Some,
}

/// What the changes need because of their items.
pub(super) struct ItemNeeds {
    /// For each change, what its item waits for.
    pub(super) of: BTreeMap<ChangeName, Vec<Need>>,
    /// How much is known.
    pub(super) read: BlockersRead,
}

/// Asks the server what the items of `changes` wait for, until `stop`. The changes `beside` them are not asked
/// about: one of them can be what an item waits for, and it does not matter when its own item is unknown.
///
/// # Errors
/// A [`Failure`] when the server cannot be reached or does not have an item of `changes`.
pub(super) async fn needs_of_items(
    changes: &[ListedChange],
    beside: &[ListedChange],
    stop: &AtomicBool,
    ctx: &Context,
) -> Result<ItemNeeds, Failure> {
    let mut needs = ItemNeeds {
        of: BTreeMap::new(),
        read: BlockersRead::NoItems,
    };
    if changes.iter().all(|change| change.item.is_none()) {
        return Ok(needs);
    }
    needs.read = BlockersRead::All;
    let connection = ctx.connect().await?;
    let mut made_for: BTreeMap<ItemId, Vec<ChangeName>> = BTreeMap::new();
    let mut items: BTreeMap<ItemId, Item> = BTreeMap::new();
    for change in changes {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let Some(key) = &change.item else {
            continue;
        };
        let id = connection
            .client
            .resolve(key)
            .await
            .map_err(|error| not_there(&connection, change, key, error))?;
        made_for.entry(id).or_default().push(change.name.clone());
        if items.contains_key(&id) {
            continue;
        }
        let detail = connection.client.item(id).await;
        let detail = detail.map_err(|error| not_there(&connection, change, key, error))?;
        items.insert(
            id,
            Item {
                key: key.clone(),
                context: detail.context,
            },
        );
    }
    for change in beside {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let Some(key) = &change.item else {
            continue;
        };
        match connection.client.resolve(key).await {
            Ok(id) => made_for.entry(id).or_default().push(change.name.clone()),
            Err(error) if error.code() == "not_found" => {}
            Err(error) => return Err(connection.failed(error)),
        }
    }
    for (id, item) in &items {
        let Some(context) = &item.context else {
            needs.read = BlockersRead::Some;
            continue;
        };
        if context.waits_for_left_out > 0 {
            needs.read = BlockersRead::Some;
        }
        let waits_for = context.waits_for.iter();
        let of_this: Vec<Need> = waits_for
            .flat_map(|blocker| needed(&item.key, blocker, &made_for))
            .collect();
        for change in made_for.get(id).into_iter().flatten() {
            needs.of.insert(change.clone(), of_this.clone());
        }
    }
    Ok(needs)
}

/// An item that changes were made for.
struct Item {
    key: ItemKey,
    /// What is known around it; none from a server that does not tell.
    context: Option<ItemContext>,
}

/// What the item `key` needs because it waits for `blocker`: the changes that were `made_for` that one, or
/// else that it is over.
fn needed(
    key: &ItemKey,
    blocker: &RelatedItem,
    made_for: &BTreeMap<ItemId, Vec<ChangeName>>,
) -> Vec<Need> {
    let reference = blocker.external_ref.as_ref();
    let name = reference.map_or_else(|| blocker.id.to_string(), ToString::to_string);
    let known_from = format!("item {key} waits for item {name}");
    let of = match made_for.get(&blocker.id) {
        Some(changes) => changes.iter().cloned().map(Needed::Change).collect(),
        None if stops_blocking(blocker.status, blocker.closed) => Vec::new(),
        None => vec![Needed::Outside(format!("item {name}, {}", blocker.title))],
    };
    let of = of.into_iter();
    of.map(|of| Need {
        of,
        known_from: known_from.clone(),
    })
    .collect()
}

/// Why the item of `change` was not read.
fn not_there(
    connection: &Connection,
    change: &ListedChange,
    key: &ItemKey,
    error: ClientError,
) -> Failure {
    if error.code() == "not_found" {
        return Failure::config(
            "no_such_item",
            format!(
                "{} is listed for the item {key}, which the project does not have.",
                change.name
            ),
        );
    }
    connection.failed(error)
}
