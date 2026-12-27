//! The items that are part of another one: the tree they make, which places in it an item may take,
//! and how much of an item's subtasks is done.

use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;

use super::ItemStatus;
use crate::ids::ItemId;

/// An item that is part of another, as the project's tree holds it. An item is part of one other at
/// most; the parent neither waits for its subtasks nor holds them back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Subtask {
    /// The item.
    pub item: ItemId,
    /// The item it is part of.
    pub parent: ItemId,
    /// Its claim state.
    pub status: ItemStatus,
    /// Whether its tracker closed it.
    pub closed: bool,
}

/// Why an item may not be part of another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ParentRefused {
    /// The item would be part of itself.
    #[error("an item cannot be part of itself")]
    Itself,
    /// The other item is part of this one already, directly or through other items.
    #[error(
        "the item it would be part of is part of this item already, directly or through other items, so each would be part of the other"
    )]
    Cycle,
}

/// Decides whether `item` may be part of `parent` in `tree`, the project's subtasks: an item is not
/// part of itself, nor of an item that is part of it, however deep.
///
/// # Errors
/// [`ParentRefused`] naming why not.
pub fn may_be_part(tree: &[Subtask], item: ItemId, parent: ItemId) -> Result<(), ParentRefused> {
    if parent == item {
        return Err(ParentRefused::Itself);
    }
    if is_part_of(tree, parent, item) {
        return Err(ParentRefused::Cycle);
    }
    Ok(())
}

/// What merging `dropped` into `into`, the item that carries its work on, does to the subtasks of
/// `dropped`: each becomes part of `into`. The one that is `into` itself, or that `into` is a part
/// of, takes the place of `dropped` instead, so it becomes part of what `dropped` is part of, or of
/// nothing. Each with its new parent, in the order of `tree`.
pub fn after_merge(
    tree: &[Subtask],
    dropped: ItemId,
    into: ItemId,
) -> Vec<(ItemId, Option<ItemId>)> {
    let above = tree
        .iter()
        .find(|one| one.item == dropped)
        .map(|one| one.parent);
    tree.iter()
        .filter(|one| one.parent == dropped)
        .map(|one| {
            let branch_of_into = one.item == into || is_part_of(tree, into, one.item);
            (one.item, if branch_of_into { above } else { Some(into) })
        })
        .collect()
}

/// Whether `under` is part of `item` in `tree`, directly or through other items.
fn is_part_of(tree: &[Subtask], under: ItemId, item: ItemId) -> bool {
    let parents: BTreeMap<ItemId, ItemId> = tree.iter().map(|one| (one.item, one.parent)).collect();
    let mut seen = BTreeSet::new();
    let mut current = under;
    while let Some(parent) = parents.get(&current) {
        if *parent == item {
            return true;
        }
        if !seen.insert(*parent) {
            return false;
        }
        current = *parent;
    }
    false
}

/// How many of an item's subtasks are done, of those that are still to be done or were.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubtaskCount {
    /// Those that are done, or that their tracker closed.
    pub done: usize,
    /// All of them but the dropped ones, which nobody will do.
    pub of: usize,
}

impl SubtaskCount {
    /// The count of these subtasks; `None` when there is none to count.
    pub fn of<'a>(subtasks: impl IntoIterator<Item = &'a Subtask>) -> Option<Self> {
        let count = subtasks
            .into_iter()
            .filter(|one| one.status != ItemStatus::Dropped)
            .fold(Self { done: 0, of: 0 }, |count, one| Self {
                done: count.done + usize::from(one.closed || one.status == ItemStatus::Done),
                of: count.of + 1,
            });
        (count.of > 0).then_some(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(item: u64, parent: u64) -> Subtask {
        Subtask {
            item: ItemId(item),
            parent: ItemId(parent),
            status: ItemStatus::Open,
            closed: false,
        }
    }

    #[test]
    fn an_item_is_not_part_of_itself_nor_of_anything_that_is_part_of_it() {
        let tree = [part(42, 40), part(43, 42), part(44, 40)];
        let may = |item, parent| may_be_part(&tree, ItemId(item), ItemId(parent));
        assert_eq!(may(40, 40), Err(ParentRefused::Itself));
        assert_eq!(may(40, 42), Err(ParentRefused::Cycle));
        assert_eq!(may(40, 43), Err(ParentRefused::Cycle), "however deep");
        assert_eq!(may(43, 40), Ok(()), "a deep subtask may move up");
        assert_eq!(may(42, 44), Ok(()), "or beside");
        assert_eq!(may(40, 41), Ok(()));
    }

    #[test]
    fn a_tree_with_a_loop_elsewhere_is_still_walked_to_its_end() {
        let tree = [part(1, 2), part(2, 1)];
        assert_eq!(may_be_part(&tree, ItemId(3), ItemId(1)), Ok(()));
    }

    #[test]
    fn a_merge_hands_the_subtasks_over_and_puts_the_branch_of_the_item_that_stays_in_the_place_of_the_dropped_one()
     {
        let moved = |tree: &[Subtask]| after_merge(tree, ItemId(41), ItemId(40));
        let (to_40, to_30) = (Some(ItemId(40)), Some(ItemId(30)));
        assert_eq!(
            moved(&[part(42, 41), part(43, 42), part(44, 41), part(45, 9)]),
            [(ItemId(42), to_40), (ItemId(44), to_40)],
            "what is part of a subtask goes along with it"
        );
        assert_eq!(
            moved(&[part(41, 30), part(42, 41), part(40, 41)]),
            [(ItemId(42), to_40), (ItemId(40), to_30)]
        );
        assert_eq!(
            moved(&[part(41, 30), part(43, 41), part(44, 43), part(40, 44)]),
            [(ItemId(43), to_30)],
            "the branch it stands deep in goes up whole"
        );
        assert_eq!(moved(&[part(40, 41)]), [(ItemId(40), None)]);
    }

    #[test]
    fn a_dropped_subtask_is_not_counted_and_one_its_tracker_closed_is_done() {
        let of = |status, closed| Subtask {
            status,
            closed,
            ..part(42, 40)
        };
        let dropped = of(ItemStatus::Dropped, false);
        let subtasks = [
            of(ItemStatus::Done, false),
            of(ItemStatus::Open, true),
            dropped,
            of(ItemStatus::Open, false),
            of(ItemStatus::Claimed, false),
        ];
        assert_eq!(
            SubtaskCount::of(&subtasks),
            Some(SubtaskCount { done: 2, of: 4 })
        );
        assert_eq!(SubtaskCount::of(&[dropped]), None);
    }
}
