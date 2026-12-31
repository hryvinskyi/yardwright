use time::{Duration, OffsetDateTime};
use yw_domain::worktree::AgentKey;

use super::*;

const HOLDER: SessionId = SessionId(4);

fn record() -> WorktreeHoldRecord {
    WorktreeHoldRecord {
        session_id: HOLDER,
        agent: Some(AgentKey::parse("agent-1").unwrap()),
        purpose: None,
        item: None,
        item_learned: false,
        managed_run: false,
        taken_at: OffsetDateTime::UNIX_EPOCH,
        reset_done: true,
        code_key: None,
    }
}

#[test]
fn the_code_of_a_tree_is_kept_for_its_holder_alone() {
    let (held, unready) = (
        record(),
        WorktreeHoldRecord {
            reset_done: false,
            ..record()
        },
    );
    let refused = |record: &WorktreeHoldRecord| Place::Refused(record.clone());
    for (tree, caller, expected) in [
        (Tree::Own, None, Place::Own),
        (Tree::Pooled(None), Some(HOLDER), Place::Memory),
        (
            Tree::Pooled(Some(&held)),
            Some(SessionId(5)),
            refused(&held),
        ),
        (Tree::Pooled(Some(&held)), None, refused(&held)),
        // What the holder before left still lies in it.
        (Tree::Pooled(Some(&unready)), Some(HOLDER), Place::Memory),
    ] {
        assert_eq!(Place::of(tree, caller), expected, "{tree:?} {caller:?}");
    }
    let place = Place::of(Tree::Pooled(Some(&held)), Some(HOLDER));
    assert!(matches!(place, Place::Hold(_)), "{place:?}");
}

#[test]
fn a_hold_has_one_name_as_long_as_it_lasts_and_no_other_hold_has_it() {
    let name = |record: &WorktreeHoldRecord| {
        Place::of(Tree::Pooled(Some(record)), Some(record.session_id)).directory()
    };
    let first = record();
    let named = name(&first);
    assert!(named.is_some());
    let learned = WorktreeHoldRecord {
        item: Some(yw_domain::ids::ItemId(7)),
        item_learned: true,
        ..record()
    };
    assert_eq!(name(&learned), named, "the same hold learned its item");
    for other in [
        WorktreeHoldRecord {
            session_id: SessionId(5),
            ..record()
        },
        WorktreeHoldRecord {
            agent: Some(AgentKey::parse("agent-2").unwrap()),
            ..record()
        },
        WorktreeHoldRecord {
            agent: None,
            ..record()
        },
        WorktreeHoldRecord {
            taken_at: first.taken_at + Duration::nanoseconds(1),
            ..record()
        },
    ] {
        assert_ne!(name(&other), named, "{other:?}");
    }
    assert_ne!(Place::Own.directory(), named);
    assert_eq!(Place::Memory.directory(), None);
}
