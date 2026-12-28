use std::collections::BTreeSet;

use yw_domain::event::{EventKind, PrMerged, PrReported, ReviewStarted};
use yw_domain::ids::{ItemId, MemberId};
use yw_domain::review::PrRef;

use super::*;

const ITEM: ItemId = ItemId(1);
const BOB: MemberId = MemberId(2);

fn pr(number: u32) -> PrRef {
    PrRef::parse(&format!("acme/widgets#{number}")).unwrap()
}

fn recorded(numbers: &[u32]) -> EventKind {
    EventKind::ReviewStarted(ReviewStarted {
        item: ITEM,
        member: BOB,
        prs: numbers.iter().map(|n| pr(*n)).collect::<BTreeSet<_>>(),
    })
}

fn reported(number: u32) -> PrReported {
    PrReported {
        item: ITEM,
        member: BOB,
        pr: pr(number),
    }
}

fn merged(number: u32) -> EventKind {
    EventKind::PrMerged(PrMerged {
        item: ITEM,
        member: BOB,
        pr: pr(number),
        delivered: Some(true),
    })
}

fn state_of(events: &[EventKind]) -> Vec<(u32, PrState)> {
    pull_requests(events)
        .into_iter()
        .map(|reported| {
            let number = reported.pr.to_string();
            let number = number.rsplit('#').next().unwrap().parse().unwrap();
            (number, reported.state)
        })
        .collect()
}

#[test]
fn each_pull_request_takes_the_state_last_reported_of_it_in_the_order_it_was_first_recorded() {
    type Case = (&'static str, Vec<EventKind>, Vec<(u32, PrState)>);
    let cases: Vec<Case> = vec![
        ("recorded", vec![recorded(&[7])], vec![(7, PrState::Open)]),
        (
            "merged",
            vec![recorded(&[7]), merged(7)],
            vec![(7, PrState::Merged)],
        ),
        (
            "closed unmerged",
            vec![recorded(&[7]), EventKind::PrClosed(reported(7))],
            vec![(7, PrState::Closed)],
        ),
        (
            "dropped by its holder",
            vec![recorded(&[7, 8]), EventKind::PrDropped(reported(7))],
            vec![(8, PrState::Open)],
        ),
        (
            "recorded again after it was dropped",
            vec![
                recorded(&[7]),
                EventKind::PrDropped(reported(7)),
                recorded(&[7]),
            ],
            vec![(7, PrState::Open)],
        ),
        (
            "a later recording keeps a merge",
            vec![recorded(&[7]), merged(7), recorded(&[7, 9])],
            vec![(7, PrState::Merged), (9, PrState::Open)],
        ),
        (
            "merged with its recording gone from the log",
            vec![merged(7)],
            vec![(7, PrState::Merged)],
        ),
        (
            "first recorded first",
            vec![recorded(&[9]), recorded(&[7, 9])],
            vec![(9, PrState::Open), (7, PrState::Open)],
        ),
    ];
    for (case, events, expected) in cases {
        assert_eq!(state_of(&events), expected, "{case}");
    }
}

#[test]
fn the_pull_request_the_work_stands_in_comes_first() {
    let first = |events: &[EventKind]| -> Vec<String> {
        let shown = foremost_first(pull_requests(events)).into_iter();
        shown.map(|reported| reported.pr.to_string()).collect()
    };
    let closed = |number| EventKind::PrClosed(reported(number));
    assert_eq!(
        first(&[recorded(&[6, 7, 8, 9]), closed(6), merged(7)]),
        [
            "acme/widgets#8",
            "acme/widgets#9",
            "acme/widgets#7",
            "acme/widgets#6"
        ],
        "the open ones as they were recorded, then the merged, then the closed"
    );
}
