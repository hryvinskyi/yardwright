//! The retention's cutoffs and counts.

use std::collections::BTreeSet;

use time::{Duration, OffsetDateTime};

use crate::commit::CommitSha;
use crate::retention::{Cutoffs, Keeps, PruneCounts, status_outlived, thread_expired};
use crate::tracker::{LEDGER_WINDOW, TrackerRepo};

fn day(n: i64) -> OffsetDateTime {
    OffsetDateTime::UNIX_EPOCH + Duration::days(n)
}

#[test]
fn a_quiet_thread_goes_after_180_days_unless_its_item_or_escalation_is_open() {
    let cutoffs = Cutoffs::at(day(400));
    assert_eq!(cutoffs.threads, day(220));
    assert_eq!(cutoffs.events, day(310));
    assert_eq!(
        cutoffs.tracker_writes,
        day(400) - LEDGER_WINDOW,
        "a token's writes are kept for exactly the hour they are counted over"
    );
    let nothing = Keeps::default();
    assert!(thread_expired(day(219), nothing, &cutoffs));
    assert!(
        !thread_expired(day(220), nothing, &cutoffs),
        "180 days to the moment is kept"
    );
    let item = Keeps {
        open_item: true,
        ..Keeps::default()
    };
    assert!(
        !thread_expired(day(10), item, &cutoffs),
        "an open item's thread is kept"
    );
    let escalation = Keeps {
        open_escalation: true,
        ..Keeps::default()
    };
    assert!(
        !thread_expired(day(10), escalation, &cutoffs),
        "an escalation waiting for an arbiter is kept"
    );
}

#[test]
fn counts_say_when_nothing_went() {
    assert!(PruneCounts::default().is_empty());
    let counts = PruneCounts {
        threads: 1,
        messages: 3,
        events: 0,
        tracker_writes: 0,
        forge_statuses: 0,
        proposals: 0,
    };
    assert!(!counts.is_empty());
    for counts in [
        PruneCounts {
            tracker_writes: 2,
            ..PruneCounts::default()
        },
        PruneCounts {
            forge_statuses: 1,
            ..PruneCounts::default()
        },
        PruneCounts {
            proposals: 1,
            ..PruneCounts::default()
        },
    ] {
        assert!(!counts.is_empty(), "{counts:?}");
    }
    assert_eq!(
        serde_json::to_value(counts).unwrap(),
        serde_json::json!({"threads": 1, "messages": 3, "events": 0, "tracker_writes": 0,
                           "forge_statuses": 0, "proposals": 0})
    );
    let kept_before: PruneCounts =
        serde_json::from_value(serde_json::json!({"threads": 1, "messages": 3, "events": 0}))
            .unwrap();
    assert_eq!(
        kept_before,
        PruneCounts {
            threads: 1,
            messages: 3,
            ..PruneCounts::default()
        },
        "a pruned event logged before the counts grew still reads"
    );
}

#[test]
fn a_status_outlives_its_commit_once_no_open_pull_request_of_its_repository_has_it_as_head() {
    let repo = |name: &str| TrackerRepo::parse(name).unwrap();
    let sha = |text: &str| CommitSha::parse(text).unwrap();
    let open_heads = BTreeSet::from([
        (repo("acme/widgets"), sha("aaaa1111")),
        (repo("acme/gadgets"), sha("bbbb2222")),
    ]);
    for (on, commit, outlived) in [
        ("acme/widgets", "aaaa1111", false),
        ("acme/widgets", "bbbb2222", true),
        ("acme/widgets", "cccc3333", true),
    ] {
        assert_eq!(
            status_outlived(&repo(on), &sha(commit), &open_heads),
            outlived,
            "{on}@{commit}"
        );
    }
}
