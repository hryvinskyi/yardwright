use serde_json::{Value, json};

use super::super::testing::{proposal, shown};
use super::*;

#[test]
fn whoever_decides_is_told_what_works_there_and_what_may_be_there_instead() {
    let live = json!({"kind": "published", "version": "1.4.2", "names_commit": false});
    let other = json!({"kind": "other_commit", "version": "1.5.0", "commit": "f".repeat(40)});
    let failed = json!({"kind": "failed", "fault": other});
    let told = text(&shown(&json!({
        "last_live": proposal('d', &json!({"end": live})),
        "failed_since": proposal('e', &json!({"end": failed})),
    })));
    let way_back = "\nThe way back:\n  \
        The last version known to work there before this one is candidate dddddddddddd at dddddddddddd, \
        published as 1.4.2; the program does not say of which commit that version is (carol, \
        2026-03-02 11:00 UTC)\n  \
        Something else may be there: after that came candidate eeeeeeeeeeee, its publication failed: \
        1.5.0 works there, and that is another commit, ffffffffffff (carol, 2026-03-02 11:00 UTC)\n\
        Whether it holds all of that version is not known: the two were not compared";
    assert!(told.ends_with(way_back), "{told}");
}

#[test]
fn whoever_decides_is_told_what_is_missing_of_the_version_that_works_there() {
    let part = |name: &str, digit: &str, how: &str| json!({"name": name, "revision": digit.repeat(40), "title": "Tax rates", "how": how});
    let base = json!({"name": "v2", "commit": "2".repeat(40), "how": "missing"});
    let changes = [
        part("#11", "1", "missing"),
        part("#12", "2", "other_revision"),
        part("#13", "3", "unclear"),
    ];
    let not_all = "\nNot all that candidate dddddddddddd brought is in it:\n  \
        - v2 at 222222222222, which that was joined to (not here, or not all of it)\n  \
        - #11 at 111111111111 (not here, or not all of it): Tax rates\n  \
        - #12 at 222222222222 (here at another commit, aaaaaaaaaaaa): Tax rates\n  \
        - #13 at 333333333333 (not known whether it is here): Tax rates";
    let all = "\nIt holds all that candidate dddddddddddd brought";
    let unclear = "\nIt is not known whether all that candidate dddddddddddd brought is in it:\n  \
        - #13 at 333333333333 (not known whether it is here): Tax rates";
    let other =
        "\nIt was compared with candidate dddddddddddd, which is not the last version there";
    let live = json!({"kind": "published", "version": "1.4.2", "names_commit": true});
    let told = |last: Option<char>, base: &Value, changes: &[Value]| {
        let left = json!({"since": "d".repeat(64), "base": base, "changes": changes});
        text(&shown(&json!({
            "last_live": last.map(|last| proposal(last, &json!({"end": live}))),
            "proposed": {"leaves_out": left},
        })))
    };
    let (known, none) = (
        "UTC)",
        "\n  yw knows of no version that worked there before",
    );
    for (told, end) in [
        (
            told(Some('d'), &base, &changes),
            format!("{known}{not_all}"),
        ),
        (
            told(Some('d'), &Value::Null, &changes[2..]),
            format!("{known}{unclear}"),
        ),
        (told(Some('d'), &Value::Null, &[]), format!("{known}{all}")),
        (
            told(Some('e'), &Value::Null, &[]),
            format!("{known}{other}{all}"),
        ),
        (told(None, &Value::Null, &[]), format!("{none}{all}")),
    ] {
        assert!(told.ends_with(&end), "{told}");
    }
}

#[test]
fn a_list_does_not_say_of_an_overtaken_proposal_that_it_waits() {
    let row = |digit, overtaken_at| {
        let listed = json!({"state": "waiting", "approved": null, "overtaken_at": overtaken_at});
        proposal(digit, &listed)
    };
    let rows = [
        row('b', json!(null)),
        row('a', json!("2026-03-02T12:00:00Z")),
    ];
    let listed = serde_json::from_value(json!({"proposals": rows})).unwrap();
    let about = "1 change, proposed by bob, 2026-03-02 09:00 UTC";
    let of = "release for production";
    assert_eq!(
        lines(&listed, false),
        format!(
            "bbbbbbbbbbbb {of}: waits to be approved; {about}\naaaaaaaaaaaa {of}: needs to be proposed anew; {about}"
        )
    );
}

#[test]
fn whoever_looks_at_a_proposal_that_another_publication_overtook_is_told_how_it_goes_on() {
    let on = "So nobody can publish it from this proposal any more. To compare it with the last version published there and \
        propose it anew: yw candidate withdraw aaaaaaaaaaaa, then yw candidate propose aaaaaaaaaaaa";
    for (version, happened) in [
        (Some("1.5.0"), "1.5.0 was published to production"),
        (
            None,
            "the publication of another candidate to production failed",
        ),
    ] {
        let told = text(&shown(&json!({
            "proposal": {"state": "waiting", "approved": null},
            "overtaken": {"version": version, "at": "2026-03-02T12:00:00Z"},
        })));
        let line = format!("\nAfter it was proposed, {happened} (2026-03-02 12:00 UTC). {on}\n");
        assert!(told.contains(&line), "{told}");
        assert!(!told.contains("Who may approve it"), "{told}");
    }
}

#[test]
fn whoever_decides_sees_what_the_program_that_publishes_is_set_to() {
    let told = text(&shown(&json!({})));
    let way = "\nPublished by example.deploy 2.1.0\n  service = \"shop\"\n  \
        with SHOP_TOKEN from the terminal of whoever publishes\n";
    assert!(told.contains(way), "{told}");
}

#[test]
fn nothing_that_was_proposed_writes_over_what_whoever_decides_reads() {
    let change = json!({"name": "#12", "revision": "a".repeat(40), "item": null, "adds": 1,
        "title": "Tax\u{202e} rates"});
    let work = json!({"what": "Restore it.", "more": 0,
        "files": [{"path": "sql/\u{1b}[1A7\u{200b}.sql", "change": "#12"}]});
    let told = text(&shown(&json!({"proposed": {
        "changes": [change],
        "way_back": "Roll\u{2066} back\u{2028}by hand.",
        "by_hand": [work],
    }})));
    for line in [
        "\n1. #12 at aaaaaaaaaaaa (adds 1 commit): Tax rates\n",
        "\n  Roll back\n  by hand.\n",
        "\n    - sql/ [1A7.sql (#12)",
    ] {
        assert!(told.contains(line), "{line:?} is not in {told:?}");
    }
}

#[test]
fn a_publication_that_began_is_told_with_what_is_known_of_it() {
    let outside = |begun: Option<&str>, taken: Option<&str>| {
        let until = "2026-03-02T10:06:00Z";
        json!({"outside": {"asked_until": until, "begun": begun, "taken": taken}})
    };
    for (known, line) in [
        (
            outside(None, None),
            "The program was let publish it, with time until 2026-03-02 10:06 UTC. What it did is not known yet",
        ),
        (
            outside(Some("one of\ntwo servers"), None),
            "The program began and did not finish:\n  one of\n  two servers",
        ),
        (
            outside(Some("one of two servers"), Some("job 7")),
            "The request to publish it was accepted as job 7",
        ),
        (
            json!({"approval_stands": false, "approvers": []}),
            "alice may not approve it any more: somebody else has to",
        ),
    ] {
        let told = text(&shown(&known));
        let head = "Candidate aaaaaaaaaaaa (release) for production: approved by alice, its publication began";
        let start = format!("{head}\n{line}\nProposed by bob, 2026-03-02 09:00 UTC; key ");
        assert!(told.starts_with(&start), "{told}");
    }
}
