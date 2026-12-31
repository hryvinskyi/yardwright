//! Candidates through the router: proposed, decided on and led to their publication.

use axum::http::StatusCode;
use serde_json::{Value, json};
use time::Duration;

use yw_domain::member::Role;

use crate::support::{Answer, Person, World, assert_error};
use crate::ui_support::team;

/// A candidate of this many changes that was checked, whose id is this digit all over.
pub(crate) fn candidate(digit: char, changes: usize) -> Value {
    let change = |number: usize| {
        json!({
            "name": number.to_string(), "revision": "1".repeat(40), "title": "Invoices ".repeat(20),
            "item": format!("gh:acme/widgets#{}", number + 1), "adds": 1,
        })
    };
    let changes: Vec<Value> = (0..changes).map(change).collect();
    json!({
        "candidate": digit.to_string().repeat(64),
        "name": "release",
        "recipient": "production",
        "base": {"name": "main", "commit": "b".repeat(40)},
        "commit": "c".repeat(40),
        "changes": changes,
        "check": {"by": ["tests"], "at": "2026-03-02T08:50:00Z", "host": "bob-mac"},
        "way": {
            "program": "deploy",
            "version": "1.0.0",
            "settings": {"service": "\"shop\""},
            "variables": ["SHOP_TOKEN"],
            "digest": "d".repeat(64),
        },
        "way_back": "Deploy the version before it.",
        "by_hand": [{
            "what": "Restore the snapshot.", "files": [{"path": "migrations/7.sql", "change": "0"}],
            "more": 0,
        }],
        "leaves_out": {
            "since": "e".repeat(64),
            "base": {"name": "v1", "commit": "a".repeat(40), "how": "unclear"},
            "changes": [
                {"name": "7", "revision": "2".repeat(40), "title": "Taxes", "how": "missing"},
            ],
        },
    })
}

pub(crate) async fn proposes(world: &World, who: &Person, proposed: Value) -> Answer {
    let body = json!({"proposed": proposed});
    world.post(who, "/v1/proposals", body).await
}

/// The number of a proposal that `who` just made.
async fn proposed(world: &World, who: &Person, digit: char) -> u64 {
    let made = proposes(world, who, candidate(digit, 1)).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    made.body["proposal"]["id"].as_u64().unwrap()
}

/// Says something to a proposal.
async fn says(world: &World, who: &Person, id: u64, step: &str, body: Value) -> Answer {
    let path = format!("/v1/proposals/{id}/{step}");
    world.post(who, &path, body).await
}

/// As [`says`], and it is taken.
pub(crate) async fn done(world: &World, who: &Person, id: u64, step: &str, body: Value) -> Value {
    let answer = says(world, who, id, step, body).await;
    assert_eq!(answer.status, StatusCode::OK, "{step}: {}", answer.body);
    answer.body
}

/// A process that would publish in the way of [`candidate`]: what it sends to begin and to ask.
pub(crate) fn leads(hand: &str) -> Value {
    json!({"hand": hand, "way": "d".repeat(64), "host": "bob-mac"})
}

#[tokio::test]
async fn a_candidate_goes_from_its_proposal_to_the_version_that_works() {
    let (world, alice, bob) = team().await;
    let made = proposes(&world, &bob, candidate('1', 1)).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let id = made.body["proposal"]["id"].as_u64().unwrap();
    let thread = &made.body["thread_id"];
    assert!(thread.is_u64(), "{}", made.body);
    let mut line = json!({
        "id": id, "candidate": "1".repeat(64), "name": "release", "recipient": "production",
        "commit": "c".repeat(40), "changes": 1, "by": "bob", "at": "2026-03-02T09:00:00Z",
        "state": "waiting", "approved": null, "led": null, "closed": null, "end": null,
    });
    let mut whole = json!({
        "proposal": line, "proposed": candidate('1', 1), "key": format!("111111111111-{id}"),
        "thread_id": thread, "refused": null, "outside": null, "approval_stands": false,
        "approvers": ["alice"], "last_live": null, "failed_since": null, "overtaken": null,
        "changed": true,
    });
    assert_eq!(made.body, whole);
    let again = proposes(&world, &bob, candidate('1', 1)).await;
    assert_eq!(again.status, StatusCode::OK);
    whole["changed"] = json!(false);
    assert_eq!(again.body, whole);

    let approved = done(&world, &alice, id, "approve", json!({})).await;
    line["state"] = json!("approved");
    line["approved"] = json!({"by": "alice", "at": "2026-03-02T09:00:00Z"});
    whole["proposal"] = line.clone();
    whole["approval_stands"] = json!(true);
    whole["changed"] = json!(true);
    assert_eq!(approved, whole);

    let live = "/v1/proposals/live?recipient=production";
    let nothing = world.get(&bob, live).await;
    assert_eq!(nothing.body, json!({"proposed": null}));
    let begun = done(&world, &bob, id, "publication/begin", leads("one")).await;
    assert_eq!(begun, json!({"standing": "unasked"}));
    let may = done(&world, &bob, id, "publication/ask", leads("one")).await;
    assert_eq!(may, json!({"asking": "allowed"}));
    let heard = done(&world, &bob, id, "publication/beat", json!({"hand": "one"})).await;
    assert_eq!(heard, json!({"standing": "asked", "seconds_left": 360}));
    let not_yet = done(&world, &bob, id, "publication/ask", leads("one")).await;
    assert_eq!(not_yet, json!({"asking": "not_yet", "seconds_left": 360}));
    let taken = json!({"hand": "one", "fact": {"kind": "taken", "reference": "run 7"}});
    let recorded = done(&world, &bob, id, "publication/record", taken).await;
    line["state"] = json!("publishing");
    line["led"] = json!({"by": "bob", "host": "bob-mac", "since": "2026-03-02T09:00:00Z"});
    assert_eq!(recorded, json!({"proposal": line}));
    let shown = world.get(&alice, "/v1/candidates/111/proposal").await;
    let outside = json!({"asked_until": "2026-03-02T09:06:00Z", "begun": null, "taken": "run 7"});
    assert_eq!(shown.body["outside"], outside);
    done(
        &world,
        &bob,
        id,
        "publication/let-go",
        json!({"hand": "one"}),
    )
    .await;

    let taken_on = done(&world, &alice, id, "publication/begin", leads("two")).await;
    assert_eq!(taken_on, json!({"standing": "taken"}));
    let fact = json!({"kind": "live", "version": "1.4.0", "names_commit": true});
    let body = json!({"hand": "two", "fact": fact});
    done(&world, &alice, id, "publication/record", body).await;
    let open = world.get(&bob, "/v1/proposals").await;
    assert_eq!(open.body, json!({"proposals": []}));
    let all = world.get(&bob, "/v1/proposals?all=true").await;
    line["state"] = json!("closed");
    line["led"] = Value::Null;
    line["closed"] = json!({"by": "alice", "at": "2026-03-02T09:00:00Z"});
    line["end"] = json!({"kind": "published", "version": "1.4.0", "names_commit": true});
    let mut listed = line.clone();
    listed["overtaken_at"] = Value::Null;
    assert_eq!(all.body, json!({"proposals": [listed]}));

    let next = proposes(&world, &bob, candidate('2', 1)).await;
    assert_eq!(next.body["last_live"], line);
    let works = world.get(&bob, live).await;
    assert_eq!(works.body, json!({"proposed": candidate('1', 1)}));
}

#[tokio::test]
async fn a_proposal_that_another_publication_overtook_says_so_and_is_not_approved() {
    let (world, alice, bob) = team().await;
    let id = proposed(&world, &bob, '1').await;
    world.fakes.clock.advance(Duration::minutes(1));
    let next = proposed(&world, &bob, '2').await;
    done(&world, &alice, next, "approve", json!({})).await;
    done(&world, &bob, next, "publication/begin", leads("one")).await;
    done(&world, &bob, next, "publication/ask", leads("one")).await;
    let fact = json!({"kind": "live", "version": "1.5.0", "names_commit": true});
    let body = json!({"hand": "one", "fact": fact});
    done(&world, &bob, next, "publication/record", body).await;

    let overtaken = json!({"version": "1.5.0", "at": "2026-03-02T09:01:00Z"});
    let shown = world.get(&alice, "/v1/candidates/1/proposal").await;
    assert_eq!(shown.body["overtaken"], overtaken);
    let listed = world.get(&alice, "/v1/proposals").await;
    assert_eq!(listed.body["proposals"][0]["overtaken_at"], overtaken["at"]);
    let refused = says(&world, &alice, id, "approve", json!({})).await;
    assert_error(&refused, StatusCode::CONFLICT, "recipient_moved");
    assert_eq!(refused.body["error"]["details"], overtaken);
}

#[tokio::test]
async fn a_refusal_tells_the_way_on() {
    let (world, alice, bob) = team().await;
    let id = proposed(&world, &bob, '1').await;
    let not_he = says(&world, &bob, id, "approve", json!({})).await;
    assert_error(&not_he, StatusCode::FORBIDDEN, "not_an_approver");
    assert_eq!(not_he.body["error"]["details"], json!({"may": ["alice"]}));
    let early = says(&world, &bob, id, "publication/begin", leads("one")).await;
    assert_error(&early, StatusCode::CONFLICT, "not_approved");

    let mut other = candidate('1', 1);
    other["way"]["version"] = json!("2.0.0");
    other["way"]["digest"] = json!("e".repeat(64));
    let other = proposes(&world, &bob, other).await;
    assert_error(&other, StatusCode::CONFLICT, "proposal_differs");
    assert_eq!(other.body["error"]["details"], json!({"parts": ["way"]}));

    done(&world, &alice, id, "approve", json!({})).await;
    done(&world, &bob, id, "publication/begin", leads("one")).await;
    let second = says(&world, &alice, id, "publication/begin", leads("two")).await;
    assert_error(&second, StatusCode::CONFLICT, "publication_runs");
    assert_eq!(
        second.body["error"]["details"],
        json!({
            "member": "bob", "candidate": "1".repeat(64), "host": "bob-mac",
            "since": "2026-03-02T09:00:00Z",
        })
    );
    done(&world, &bob, id, "publication/ask", leads("one")).await;
    world.fakes.clock.advance(Duration::minutes(3));
    let outside = json!({"asked_until": "2026-03-02T09:06:00Z", "begun": null, "taken": null});
    let given_up = json!({"why": "It hangs", "outside": outside});
    let running = says(&world, &alice, id, "withdraw", given_up.clone()).await;
    assert_error(&running, StatusCode::CONFLICT, "publication_still_asked");
    assert_eq!(
        running.body["error"]["details"],
        json!({"seconds_left": 180})
    );
    world.fakes.clock.advance(Duration::minutes(3));
    let unseen = says(&world, &alice, id, "withdraw", json!({"why": "It hangs"})).await;
    assert_error(&unseen, StatusCode::CONFLICT, "publication_began");
    let mut earlier = given_up.clone();
    earlier["outside"]["asked_until"] = json!("2026-03-02T09:05:00Z");
    let earlier = says(&world, &alice, id, "withdraw", earlier).await;
    assert_error(&earlier, StatusCode::CONFLICT, "publication_went_on");
    let wordless = says(&world, &alice, id, "withdraw", json!({"outside": outside})).await;
    assert_error(
        &wordless,
        StatusCode::UNPROCESSABLE_ENTITY,
        "withdrawal_needs_words",
    );
    let closed = done(&world, &alice, id, "withdraw", given_up).await;
    assert_eq!(
        closed["proposal"]["end"],
        json!({"kind": "failed", "fault": {"kind": "not_known", "why": "It hangs"}})
    );
}

#[tokio::test]
async fn an_approval_reaches_the_proposal_that_was_shown_and_no_later_one() {
    let (world, alice, bob) = team().await;
    let shown = proposed(&world, &bob, '1').await;
    done(&world, &bob, shown, "withdraw", json!({})).await;
    let later = proposed(&world, &bob, '1').await;
    let late = says(&world, &alice, shown, "approve", json!({})).await;
    assert_error(&late, StatusCode::CONFLICT, "proposal_closed");
    let found = world.get(&alice, "/v1/candidates/1/proposal").await;
    assert_eq!(found.body["proposal"]["id"], later);
    assert_eq!(found.body["proposal"]["state"], "waiting");
}

#[tokio::test]
async fn the_recipients_of_the_settings_are_the_only_ones() {
    let (world, alice, bob) = team().await;
    let settings = json!({"recipients": [
        {"name": "staging", "approvers": ["bob"]}, {"name": "customers", "approvers": ["alice"]},
    ]});
    world.settings(&alice, settings).await;
    let unknown = proposes(&world, &bob, candidate('1', 1)).await;
    assert_error(
        &unknown,
        StatusCode::UNPROCESSABLE_ENTITY,
        "unknown_recipient",
    );
    assert_eq!(
        unknown.body["error"]["details"],
        json!({"recipient": "production", "recipients": ["staging", "customers"]})
    );
}

#[tokio::test]
async fn as_many_changes_as_a_proposal_holds_fit_into_a_request() {
    let (world, _alice, bob) = team().await;
    let most = proposes(&world, &bob, candidate('1', 500)).await;
    assert_eq!(most.status, StatusCode::CREATED, "{}", most.body);
    assert_eq!(most.body["proposal"]["changes"], 500);
    let more = proposes(&world, &bob, candidate('2', 501)).await;
    assert_error(
        &more,
        StatusCode::UNPROCESSABLE_ENTITY,
        "proposal_too_large",
    );
}

#[tokio::test]
async fn an_integration_has_no_say_and_a_request_that_makes_no_sense_names_its_field() {
    let (world, alice, bob) = team().await;
    let id = proposed(&world, &bob, '1').await;
    let board = world.member(&alice, "board", Role::Importer).await;
    for step in [
        "approve",
        "decline",
        "withdraw",
        "publication/begin",
        "publication/beat",
        "publication/ask",
        "publication/record",
        "publication/let-go",
    ] {
        let refused = says(&world, &board, id, step, json!({})).await;
        assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");
    }
    for path in [
        "/v1/proposals",
        "/v1/proposals/live?recipient=production",
        "/v1/candidates/1/proposal",
    ] {
        let refused = world.get(&board, path).await;
        assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");
    }
    let refused = proposes(&world, &board, candidate('2', 1)).await;
    assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");

    let mut short = candidate('2', 1);
    short["commit"] = json!("c0ffee");
    let mut hidden = leads("one");
    hidden["host"] = json!("bob\u{202e}-mac");
    let field = |answer: &Answer| answer.body["error"]["details"]["field"].clone();
    for (answer, name) in [
        (proposes(&world, &bob, short).await, "proposed"),
        (says(&world, &alice, id, "decline", json!({})).await, "why"),
        (
            says(
                &world,
                &bob,
                id,
                "publication/begin",
                json!({"hand": "one"}),
            )
            .await,
            "way",
        ),
        (
            says(&world, &bob, id, "publication/begin", hidden).await,
            "host",
        ),
        (
            says(
                &world,
                &bob,
                id,
                "publication/record",
                json!({"hand": "one", "fact": {"kind": "live"}}),
            )
            .await,
            "fact",
        ),
        (
            says(&world, &bob, id, "withdraw", json!({"outside": "all"})).await,
            "outside",
        ),
        (world.get(&bob, "/v1/proposals/live").await, "recipient"),
        (world.get(&bob, "/v1/candidates/zz/proposal").await, "start"),
    ] {
        assert_error(&answer, StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
        assert_eq!(field(&answer), name);
    }
    let nobody = world.get(&bob, "/v1/candidates/ff/proposal").await;
    assert_error(&nobody, StatusCode::NOT_FOUND, "not_found");
    let none = says(&world, &alice, 999_999, "approve", json!({})).await;
    assert_error(&none, StatusCode::NOT_FOUND, "not_found");
}
