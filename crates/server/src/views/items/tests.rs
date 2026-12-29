use std::collections::BTreeSet;

use time::macros::datetime;

use yw_domain::area::QualifiedArea;
use yw_domain::handle::Handle;
use yw_domain::ids::{FileId, ItemId, NoteId};
use yw_domain::item::{FileName, ItemStatus, Priority, Stage, Summary, Title};

use super::*;
use crate::views::{ExcludedItemView, ItemView, ReadyItemView};

fn handle(text: &str) -> Handle {
    Handle::parse(text).unwrap()
}

fn item() -> ItemView {
    ItemView {
        id: ItemId(7),
        external_ref: None,
        title: Title::parse("Invoice totals are off").unwrap(),
        status: ItemStatus::Open,
        repo: None,
        unlisted_remote: None,
        priority: Priority::default(),
        areas_hint: BTreeSet::new(),
        source_status: None,
        closed: false,
        source: None,
        created_by: handle("alice"),
        tracker_author: None,
        created_at: datetime!(2026-03-02 09:00:00 UTC),
    }
}

/// Notes `newest..=1`, newest first, each `len` characters long.
fn notes(newest: u64, len: usize) -> Vec<NoteView> {
    (1..=newest)
        .rev()
        .map(|n| NoteView {
            id: NoteId(n),
            author: handle("bob"),
            at: datetime!(2026-03-02 09:00:00 UTC),
            text: "n".repeat(len),
            published: false,
            tracker_author: None,
            edited_at: None,
            reactions: Vec::new(),
            files: Vec::new(),
        })
        .collect()
}

/// Evidence `1..=count`, oldest first, each with a head of `len` bytes.
fn evidence(count: usize, len: usize) -> Vec<EvidenceView> {
    (1..=count)
        .map(|n| EvidenceView {
            by: handle("bob"),
            at: datetime!(2026-03-02 09:00:00 UTC),
            head: format!("{n:03}{}", "e".repeat(len)),
            size: len + 3,
        })
        .collect()
}

fn answer(notes: Vec<NoteView>, evidence: Vec<EvidenceView>) -> ItemAnswer {
    ItemAnswer {
        item: item(),
        claim: None,
        digest: ItemDigest::parse(&"a".repeat(64)).unwrap(),
        context: ContextView {
            stage: Stage::Open,
            severity: None,
            module: None,
            environment: None,
            work_type: None,
            labels: BTreeSet::new(),
            summary: Summary::default(),
            link: None,
            holds: Vec::new(),
            holds_left_out: 0,
            qa: None,
            pull_requests: Vec::new(),
            pull_requests_left_out: 0,
            parent: None,
            subtask_count: None,
            subtasks: Vec::new(),
            subtasks_left_out: 0,
            waits_for: Vec::new(),
            waits_for_left_out: 0,
            holds_back: Vec::new(),
            holds_back_left_out: 0,
            links: Vec::new(),
            links_left_out: 0,
            footprints: Vec::new(),
            footprints_left_out: 0,
            files: Vec::new(),
            files_left_out: 0,
            evidence,
            evidence_left_out: 0,
            notes,
            notes_left_out: 0,
        },
    }
}

fn size(answer: &ItemAnswer) -> usize {
    serde_json::to_vec(answer).unwrap().len()
}

#[test]
fn an_item_answer_leaves_out_its_oldest_notes_and_only_as_many_as_it_must() {
    let mut fitted = answer(notes(30, 1_000), evidence(1, 100));
    fitted.fit(ITEM_ANSWER_LIMIT);
    assert!(size(&fitted) <= ITEM_ANSWER_LIMIT, "{}", size(&fitted));
    let shown: Vec<u64> = fitted.context.notes.iter().map(|n| n.id.get()).collect();
    let newest: Vec<u64> = (1..=30).rev().take(shown.len()).collect();
    assert_eq!(shown, newest, "the newest notes stay");
    assert_eq!(fitted.context.notes_left_out, 30 - shown.len());
    assert_eq!(fitted.context.evidence.len(), 1, "notes go before evidence");

    let mut one_more = fitted;
    let next = notes(30, 1_000).remove(shown.len());
    one_more.context.notes.push(next);
    one_more.context.notes_left_out -= 1;
    assert!(
        size(&one_more) > ITEM_ANSWER_LIMIT,
        "no note was left out that fits"
    );
}

#[test]
fn a_long_summary_stays_whole_and_takes_no_room_from_the_notes() {
    let mut brief = answer(notes(30, 1_000), Vec::new());
    brief.fit(ITEM_ANSWER_LIMIT);
    let mut long = answer(notes(30, 1_000), Vec::new());
    let whole = Summary::parse(&format!("{}s", "\u{20000}\t".repeat(3_999))).unwrap();
    long.context.summary = whole.clone();
    long.fit(ITEM_ANSWER_LIMIT);

    assert_eq!(long.context.summary, whole);
    assert_eq!(long.context.notes.len(), brief.context.notes.len());
    assert!(long.context.notes_left_out > 0, "the rest keeps its limit");
}

#[test]
fn with_no_note_left_to_leave_out_the_oldest_evidence_goes_next() {
    let mut fitted = answer(notes(2, 1_000), evidence(12, 1_000));
    fitted.fit(ITEM_ANSWER_LIMIT);
    assert!(size(&fitted) <= ITEM_ANSWER_LIMIT, "{}", size(&fitted));
    assert!(fitted.context.notes.is_empty());
    assert_eq!(fitted.context.notes_left_out, 2);
    let kept: Vec<&str> = fitted
        .context
        .evidence
        .iter()
        .map(|given| &given.head[..3])
        .collect();
    let left_out = fitted.context.evidence_left_out;
    assert!(left_out > 0 && !kept.is_empty(), "{left_out} {kept:?}");
    let newest: Vec<String> = (left_out + 1..=12).map(|n| format!("{n:03}")).collect();
    assert_eq!(kept, newest, "the newest evidence stays");
}

#[test]
fn the_last_files_are_left_out_after_the_evidence_and_the_first_ones_stay() {
    let mut fitted = answer(Vec::new(), evidence(2, 1_000));
    fitted.context.files = (1..=50)
        .map(|n| FileView {
            id: FileId(n),
            note: None,
            name: FileName::parse(&"f".repeat(200)).unwrap(),
            kind: "text",
            media_type: "text/plain; charset=utf-8",
            size: 10,
            by: handle("bob"),
            at: datetime!(2026-03-02 09:00:00 UTC),
        })
        .collect();
    fitted.fit(ITEM_ANSWER_LIMIT);
    let context = &fitted.context;
    assert!(size(&fitted) <= ITEM_ANSWER_LIMIT, "{}", size(&fitted));
    assert!(context.evidence.is_empty(), "evidence goes before files");
    let shown: Vec<u64> = context.files.iter().map(|file| file.id.get()).collect();
    assert!(!shown.is_empty() && shown.len() < 50, "{shown:?}");
    let first: Vec<u64> = (1..=50).take(shown.len()).collect();
    assert_eq!(shown, first);
    assert_eq!(context.files_left_out, 50 - shown.len());
}

/// Items `1..=count`, each with the longest title there is.
fn related(count: u64) -> Vec<RelatedView> {
    (1..=count)
        .map(|n| RelatedView {
            id: ItemId(n),
            external_ref: None,
            title: Title::parse(&"t".repeat(200)).unwrap(),
            status: ItemStatus::Open,
            closed: false,
        })
        .collect()
}

#[test]
fn what_an_item_holds_back_is_left_out_before_its_subtasks_and_those_before_what_it_waits_for() {
    let mut fitted = answer(Vec::new(), Vec::new());
    fitted.context.waits_for = related(12);
    fitted.context.subtasks = related(30);
    fitted.context.holds_back = related(5);
    fitted.context.subtask_count = Some(SubtaskCountView { done: 0, of: 30 });
    fitted.fit(ITEM_ANSWER_LIMIT);
    let context = &fitted.context;
    assert!(size(&fitted) <= ITEM_ANSWER_LIMIT, "{}", size(&fitted));
    assert_eq!(context.holds_back.len(), 0);
    assert_eq!(context.holds_back_left_out, 5);
    assert_eq!(context.waits_for.len(), 12);
    let shown: Vec<u64> = context.subtasks.iter().map(|item| item.id.get()).collect();
    assert!(!shown.is_empty() && shown.len() < 30, "{shown:?}");
    let first: Vec<u64> = (1..=30).take(shown.len()).collect();
    assert_eq!(shown, first, "the first in the queue stay");
    assert_eq!(context.subtasks_left_out, 30 - shown.len());
    assert_eq!(
        context.subtask_count.map(|count| count.of),
        Some(30),
        "the count is of all of them"
    );
}

#[test]
fn the_labels_stay_whole_also_in_an_answer_that_is_too_long_with_them() {
    let long = |chars: usize| "\u{20000}".repeat(chars);
    let names: Vec<String> = (10..30).map(|n| format!("{n}{}", long(38))).collect();
    let mut fitted = answer(Vec::new(), evidence(1, 100));
    fitted.item.title = Title::parse(&long(200)).unwrap();
    fitted.item.areas_hint = (10..30)
        .map(|n| QualifiedArea::parse(&format!("api:{n}{}", "a".repeat(62))).unwrap())
        .collect();
    fitted.context.parent = related(1).pop().map(|parent| RelatedView {
        title: Title::parse(&long(200)).unwrap(),
        ..parent
    });
    fitted.context.qa = Some(QaOutcomeView {
        result: QaResult::Failed,
        commit: None,
        summary: QaSummary::parse(&long(280)).unwrap(),
        needs_person: None,
        hold: None,
        by: handle("bob"),
        at: datetime!(2026-03-02 09:00:00 UTC),
        standing: QaStanding::Current,
    });
    fitted.context.labels = (names.iter())
        .map(|name| LabelName::parse(name).unwrap())
        .collect();
    fitted.fit(ITEM_ANSWER_LIMIT);
    assert!(size(&fitted) > ITEM_ANSWER_LIMIT, "{}", size(&fitted));
    assert_eq!(fitted.context.evidence_left_out, 1);
    let shown = fitted.context.labels.iter().map(LabelName::as_str);
    assert!(shown.eq(names.iter().map(String::as_str)));
}

#[test]
fn a_ready_page_leaves_out_the_last_waiting_items_before_its_ready_ones() {
    let waiting = |n: usize| ExcludedItemView {
        item: ItemView {
            id: ItemId(u64::try_from(n).unwrap()),
            title: Title::parse(&"w".repeat(200)).unwrap(),
            ..item()
        },
        link: None,
        reasons: Vec::new(),
    };
    let mut page = ReadyPageView {
        ready: vec![ReadyItemView {
            item: item(),
            link: None,
            stale_holder: None,
        }],
        excluded: (1..=100).map(waiting).collect(),
        excluded_left_out: 0,
        next: None,
        shrunk: false,
    };
    page.trim(LIST_ANSWER_LIMIT);
    let bytes = serde_json::to_vec(&page).unwrap().len();
    assert!(bytes <= LIST_ANSWER_LIMIT, "{bytes}");
    assert_eq!(page.ready.len(), 1, "the ready items stay");
    let kept: Vec<u64> = page
        .excluded
        .iter()
        .map(|entry| entry.item.id.get())
        .collect();
    assert_eq!(
        kept,
        (1..=u64::try_from(kept.len()).unwrap()).collect::<Vec<_>>()
    );
    assert_eq!(page.excluded_left_out, 100 - kept.len());
}
