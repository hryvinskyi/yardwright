use std::sync::mpsc;

use time::OffsetDateTime;
use yw_client::private_file::Principal;
use yw_run::Step;

use super::super::super::super::journal::record::{ClaimStands, TakenOn};
use super::super::super::super::sample::record;
use super::*;

const FIRST: &str = "r-00000000000a";
const SECOND: &str = "r-00000000000b";

fn key(run: &str) -> RunKey {
    RunKey::parse(run).unwrap()
}

/// What the pictures of a run are known by that shows those of `names`.
fn showing(names: &str) -> Vec<PictureDigest> {
    let digest = |name| PictureDigest::parse(&format!("{:064x}", u32::from(name)));
    names.chars().map(|name| digest(name).unwrap()).collect()
}

fn due(run: &str, is_unheard: bool, pictures: &str) -> Due {
    Due {
        run: key(run),
        is_unheard,
        pictures: showing(pictures),
    }
}

fn wait_until_free(reports: &Reports) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while reports.is_busy_beside() {
        assert!(Instant::now() < deadline, "the pictures are sent for ever");
        thread::yield_now();
    }
}

/// The server refused or missed the first request; the listener is what asks again while nobody runs yw.
#[test]
fn a_run_that_is_over_and_told_is_due_until_its_member_has_their_claim() {
    let dir = tempfile::tempdir().unwrap();
    let journal = Journal::of(dir.path(), &key(FIRST), Principal::from_env(&|_| None));
    let mut over = record(vec![Step::Stopped], true);
    let at = OffsetDateTime::UNIX_EPOCH;
    for (stands, is_due) in [(ClaimStands::GoesBack, true), (ClaimStands::Back, false)] {
        over.taken_on = Some(TakenOn {
            claimed_at: at,
            renewed_at: at,
            pull: "acme/widgets#7".parse().unwrap(),
            stands,
        });
        assert_eq!(Due::of(&journal, &over).is_some(), is_due, "{stands:?}");
    }
}

#[test]
fn pictures_that_do_not_get_through_keep_nothing_of_another_run_from_the_server() {
    let from = Instant::now();
    let at = |seconds| from + Duration::from_secs(seconds);
    let mut reports = Reports::default();
    let (let_go, held) = mpsc::channel::<()>();
    reports.send_beside(&key(FIRST), showing("a"), from, || {
        Some(move || held.recv().unwrap())
    });
    let word = vec![due(FIRST, false, "a"), due(SECOND, true, "a")];
    assert_eq!(reports.in_turn(word, at(1)), [key(SECOND)]);
    reports.told.insert(key(SECOND), at(1));
    let pictures = || vec![due(FIRST, false, "a"), due(SECOND, false, "a")];
    assert_eq!(
        reports.in_turn(pictures(), at(1)),
        [],
        "one run at a time has its pictures sent"
    );

    let_go.send(()).unwrap();
    wait_until_free(&reports);
    let [first, second] = [key(FIRST), key(SECOND)];
    let turns = reports.in_turn(pictures(), at(61));
    assert_eq!(turns, [second.clone(), first.clone()]);
    reports.send_beside(&second, showing("a"), at(61), || Some(|| {}));
    wait_until_free(&reports);
    assert_eq!(reports.in_turn(pictures(), at(121)), [first, second]);
}

#[test]
fn pictures_are_tried_less_and_less_often_until_some_get_through() {
    let mut reports = Reports::default();
    let mut now = Instant::now();
    let turns = [
        ("abc", 1),
        ("abc", 2),
        ("abc", 4),
        ("bc", 1),
        ("bc", 2),
        ("bc", 4),
        ("bc", 8),
        ("bc", 16),
        ("bc", 32),
        ("bc", 60),
        ("bc", 60),
    ];
    for (pictures, minutes) in turns {
        reports.send_beside(&key(FIRST), showing(pictures), now, || None::<fn()>);
        let next = now + Duration::from_secs(minutes * 60);
        let is_due = |at| {
            !reports
                .in_turn(vec![due(FIRST, false, pictures)], at)
                .is_empty()
        };
        assert!(!is_due(next.checked_sub(Duration::from_secs(1)).unwrap()));
        assert!(is_due(next), "{pictures} after {minutes} minutes");
        now = next;
    }

    // Another story of the run has another picture, and waits for no long pause.
    reports.send_beside(&key(FIRST), showing("bc"), now, || None::<fn()>);
    let is_due = |seconds| {
        let at = now + Duration::from_secs(seconds);
        !reports
            .in_turn(vec![due(FIRST, false, "bd")], at)
            .is_empty()
    };
    assert_eq!([59, 60].map(is_due), [false, true]);
}
