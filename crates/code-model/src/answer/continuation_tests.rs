use super::{Continuation, ContinuationRefused, Cursor, Resumption};
use crate::digest::Digest;

fn stopped() -> Resumption {
    Resumption {
        snapshots: vec![Digest::of(b"before"), Digest::of(b"after")],
        question: Digest::of(b"who uses send"),
        scope: Digest::of(b"everything"),
        cursor: Cursor {
            nodes: 12,
            links: 3,
        },
    }
}

#[test]
fn an_answer_goes_on_where_it_stopped() {
    let sent = Continuation::seal(&stopped()).unwrap().to_string();
    let received: Continuation = serde_json::from_value(sent.into()).unwrap();
    let Resumption {
        snapshots,
        question,
        scope,
        cursor,
    } = stopped();
    assert_eq!(received.resume(&snapshots, question, scope), Ok(cursor));
}

#[test]
fn a_continuation_of_something_else_is_refused_and_says_of_what() {
    let sealed = Continuation::seal(&stopped()).unwrap();
    let Resumption {
        snapshots,
        question,
        scope,
        cursor: _,
    } = stopped();
    let other = Digest::of(b"other");
    let turned: Vec<Digest> = snapshots.iter().rev().copied().collect();
    for (snapshots, question, scope, refused) in [
        (
            &snapshots[..],
            other,
            scope,
            ContinuationRefused::OtherQuestion,
        ),
        (
            &snapshots[..],
            question,
            other,
            ContinuationRefused::ScopeChanged,
        ),
        (
            &snapshots[..1],
            question,
            scope,
            ContinuationRefused::SnapshotChanged,
        ),
        (
            &turned[..],
            question,
            scope,
            ContinuationRefused::SnapshotChanged,
        ),
    ] {
        assert_eq!(sealed.resume(snapshots, question, scope), Err(refused));
    }
}

#[test]
fn a_continuation_that_was_cut_or_changed_is_refused() {
    let sealed = Continuation::seal(&stopped()).unwrap().to_string();
    let changed: String = sealed
        .char_indices()
        .map(|(at, letter)| match (at, letter) {
            (40, 'A') => 'B',
            (40, _) => 'A',
            _ => letter,
        })
        .collect();
    let (_, tail) = sealed.split_at(8);
    let (head, _) = sealed.split_at(sealed.len() - 8);
    for text in [changed.as_str(), tail, head, "", "next page", "é.é"] {
        let refused = Continuation::from(text.to_owned()).open();
        assert_eq!(refused, Err(ContinuationRefused::Damaged), "{text:?}");
    }
}
