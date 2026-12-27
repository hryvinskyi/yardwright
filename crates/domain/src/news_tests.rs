use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::event::samples::one_of_each;
use crate::event::{
    Completed, CompletedByMerge, ForceReleased, HandledFile, ItemUpdated, NoteAdded, ReviewEnded,
};
use crate::ids::{FileId, ItemId, NoteId};
use crate::item::FileName;
use crate::testing::{ALICE, BOB};

#[test]
fn news_is_kept_in_the_log_and_names_its_item() {
    for kind in one_of_each().iter().filter(|kind| kind.is_news()) {
        assert!(kind.kept(), "{}", kind.name());
        assert!(!kind.items().is_empty(), "{}", kind.name());
    }
}

#[test]
fn what_nobody_in_the_project_did_is_nobodys_whomever_the_event_names() {
    let nobodys: BTreeSet<&str> = one_of_each()
        .iter()
        .filter(|kind| kind.is_news() && kind.done_by().is_none())
        .map(EventKind::name)
        .collect();
    assert_eq!(
        nobodys,
        BTreeSet::from([
            "completed_by_close",
            "completed_by_merge",
            "hold_lifted",
            "item_updated",
            "released_stale",
        ])
    );
}

#[test]
fn an_act_is_news_to_everyone_but_its_doer() {
    let item = ItemId(4);
    let note = |from_tracker| {
        EventKind::NoteAdded(NoteAdded {
            item,
            note: NoteId(9),
            by: ALICE,
            publish: false,
            from_tracker,
        })
    };
    let ended = |by| {
        EventKind::ForceReleased(ForceReleased {
            item,
            member: ALICE,
            by,
        })
    };
    let member = ALICE;
    let updated = |from_tracker| {
        EventKind::ItemUpdated(ItemUpdated {
            item,
            by: ALICE,
            from_tracker,
        })
    };
    let review = |by| EventKind::ReviewEnded(ReviewEnded { item, member, by });
    let attached = |by| {
        EventKind::FileAttached(HandledFile {
            item,
            file: FileId(21),
            by,
            name: FileName::parse("log.txt").unwrap(),
        })
    };
    let cases = BTreeMap::from([
        ("fields she reported", (updated(false), false)),
        (
            "fields her token read in the tracker",
            (updated(true), true),
        ),
        ("her review, ended by herself", (review(Some(ALICE)), false)),
        (
            "her review, ended with its pull request",
            (review(None), true),
        ),
        (
            "completed",
            (EventKind::Completed(Completed { item, member }), false),
        ),
        (
            "merged",
            (
                EventKind::CompletedByMerge(CompletedByMerge { item, member }),
                true,
            ),
        ),
        ("her note", (note(false), false)),
        (
            "a stranger's note she read in the tracker",
            (note(true), true),
        ),
        ("her claim, ended by bob", (ended(Some(BOB)), true)),
        ("her claim, ended by herself", (ended(Some(ALICE)), false)),
        ("her claim, ended by the operator", (ended(None), true)),
        ("a file bob attached", (attached(BOB), true)),
        ("a file she attached", (attached(ALICE), false)),
    ]);
    for (case, (kind, to_alice)) in cases {
        assert!(kind.is_news(), "{case}");
        assert_eq!(kind.is_news_to(ALICE), to_alice, "{case}");
        assert!(kind.is_news_to(crate::testing::CAROL), "{case}");
    }
}
