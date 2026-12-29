//! The item contract through the router: an item's context beside the keys it always had, the
//! changes a member makes to an item (fields, order, holds, notes, stage, drop, evidence, links),
//! its history, and the pages of the lists.

use axum::http::{Method, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};

use yw_domain::member::Role;

use crate::support::{Answer, Person, World, assert_error};

#[path = "run_note_recovery.rs"]
mod run_note_recovery;
#[path = "run_question_namespace.rs"]
mod run_question_namespace;
#[path = "run_questions.rs"]
mod run_questions;

/// The most bytes the answer about one item holds.
const ITEM_LIMIT: usize = 8 * 1024;

/// The most bytes one page of a list holds.
const LIST_LIMIT: usize = 16 * 1024;

/// One repository with the area `billing`, and the lists of names an item's fields take.
fn settings() -> Value {
    json!({
        "stale_after": "1h",
        "areas": [{"name": "billing", "paths": ["src/billing/**"]}],
        "lists": {
            "modules": ["billing", "search"],
            "environments": ["production", "staging"],
            "work_types": ["code"]
        }
    })
}

/// alice (admin) and bob (member) of a project with [`settings`].
struct Team {
    world: World,
    alice: Person,
    bob: Person,
}

impl Team {
    async fn new() -> Self {
        let world = World::new().await;
        let alice = world.project("acme", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        world.settings(&alice, settings()).await;
        Self { world, alice, bob }
    }

    /// bob's claim on `item` over `billing`.
    async fn bob_claims(&self, item: u64) {
        let session = self.world.session(&self.bob, "desk").await;
        let claimed = self
            .world
            .post(
                &self.bob,
                &format!("/v1/items/{item}/claim"),
                json!({"session_id": session, "areas": ["billing"]}),
            )
            .await;
        assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.body);
    }

    async fn context(&self, item: u64) -> Value {
        let shown = self
            .world
            .get(&self.alice, &format!("/v1/items/{item}"))
            .await;
        assert_eq!(shown.status, StatusCode::OK, "{}", shown.body);
        shown.body["context"].clone()
    }

    async fn ready_ids(&self) -> Vec<u64> {
        let ready = self.world.get(&self.alice, "/v1/ready").await;
        assert_eq!(ready.status, StatusCode::OK, "{}", ready.body);
        ids_at(&ready.body["ready"], |entry| &entry["item"]["id"])
    }
}

fn ids_at(list: &Value, id: impl Fn(&Value) -> &Value) -> Vec<u64> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|entry| id(entry).as_u64().unwrap())
        .collect()
}

/// What a forge that reads the item answer decodes of it: the item's reference, and its claim's
/// holder, moment, state and areas. Every other key is ignored, as the forge ignores it.
#[derive(Deserialize)]
struct ForgeItem {
    item: ForgeItemRef,
    claim: Option<ForgeClaim>,
}

#[derive(Deserialize)]
struct ForgeItemRef {
    id: u64,
    #[serde(rename = "ref")]
    reference: Option<String>,
}

#[derive(Deserialize)]
struct ForgeClaim {
    holder: String,
    claimed_at: String,
    state: String,
    areas: Vec<String>,
}

/// What a forge decodes of the items a member holds.
#[derive(Deserialize)]
struct ForgeHeld {
    items: Vec<ForgeHeldItem>,
}

#[derive(Deserialize)]
struct ForgeHeldItem {
    id: u64,
    #[serde(rename = "ref")]
    reference: Option<String>,
    source_status: Option<String>,
    closed: bool,
}

#[tokio::test]
async fn an_item_answer_keeps_the_keys_a_forge_reads_and_adds_the_items_context() {
    let team = Team::new().await;
    let created = team
        .world
        .post(
            &team.bob,
            "/v1/items",
            json!({"ref": "gh:acme/api#42", "title": "Invoice totals are off",
                   "severity": "S2", "module": "billing", "summary": "Totals round down."}),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let item = created.body["item"]["id"].as_u64().unwrap();
    team.bob_claims(item).await;
    let noted = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{item}/notes"),
            json!({"text": "Reproduced with two lines of 0.005."}),
        )
        .await;
    assert_eq!(noted.status, StatusCode::CREATED, "{}", noted.body);

    let shown = team
        .world
        .get(&team.alice, &format!("/v1/items/{item}"))
        .await;
    assert_eq!(shown.status, StatusCode::OK, "{}", shown.body);
    let forge: ForgeItem = serde_json::from_value(shown.body.clone()).unwrap();
    assert_eq!(forge.item.id, item);
    assert_eq!(forge.item.reference.as_deref(), Some("gh:acme/api#42"));
    let claim = forge.claim.unwrap();
    assert_eq!(claim.holder, "bob");
    assert_eq!(claim.state, "working");
    assert_eq!(claim.claimed_at, "2026-03-02T09:00:00Z");
    assert_eq!(claim.areas, ["default:billing"]);

    let context = &shown.body["context"];
    assert_eq!(context["stage"], "claimed", "{context}");
    assert_eq!(context["severity"], "S2");
    assert_eq!(context["module"], "billing");
    assert_eq!(context["summary"], "Totals round down.");
    assert_eq!(
        context["notes"][0]["text"],
        "Reproduced with two lines of 0.005."
    );
    assert_eq!(context["notes"][0]["author"], "bob");
    assert_eq!(context["notes_left_out"], 0);
}

#[tokio::test]
async fn an_item_with_many_notes_answers_within_its_limit_keeping_its_context_and_counting_what_it_left_out()
 {
    let team = Team::new().await;
    let created = team
        .world
        .post(
            &team.bob,
            "/v1/items",
            json!({"ref": "gh:acme/api#42", "title": "Invoice totals are off",
                   "summary": "Totals round down."}),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let item = created.body["item"]["id"].as_u64().unwrap();
    let other = team.world.item(&team.alice, None, "Refund rounding").await;
    team.bob_claims(item).await;
    for pr in ["acme/api#7", "acme/api#8"] {
        let reviewed = team
            .world
            .post(
                &team.bob,
                &format!("/v1/items/{item}/review"),
                json!({"pr": pr, "more": true}),
            )
            .await;
        assert_eq!(reviewed.status, StatusCode::OK, "{}", reviewed.body);
    }
    let held = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{item}/holds"),
            json!({"until": {"kind": "needs_person"}, "text": "Finance decides the rule"}),
        )
        .await;
    assert_eq!(held.status, StatusCode::CREATED, "{}", held.body);
    let linked = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{item}/links"),
            json!({"to": other, "kind": "follow_up"}),
        )
        .await;
    assert_eq!(linked.status, StatusCode::CREATED, "{}", linked.body);
    for n in 1..=30 {
        let noted = team
            .world
            .post(
                &team.bob,
                &format!("/v1/items/{item}/notes"),
                json!({"text": format!("Note {n:02}: {}", "x".repeat(400))}),
            )
            .await;
        assert_eq!(noted.status, StatusCode::CREATED, "{}", noted.body);
    }

    let shown = team
        .world
        .get(&team.alice, &format!("/v1/items/{item}"))
        .await;
    assert_eq!(shown.status, StatusCode::OK, "{}", shown.body);
    let size = shown.body.to_string().len();
    assert!(size <= ITEM_LIMIT, "{size}");
    let context = &shown.body["context"];
    assert_eq!(context["summary"], "Totals round down.");
    assert_eq!(context["holds"][0]["text"], "Finance decides the rule");
    assert_eq!(context["holds_left_out"], 0);
    assert_eq!(context["links"][0]["to"], other);
    assert_eq!(context["links"][0]["kind"], "follow_up");
    assert_eq!(context["links_left_out"], 0);
    assert_eq!(
        context["pull_requests"],
        json!([{"pr": "acme/api#7", "state": "open"}, {"pr": "acme/api#8", "state": "open"}])
    );
    assert_eq!(context["pull_requests_left_out"], 0);
    let notes = context["notes"].as_array().unwrap();
    let left_out = context["notes_left_out"].as_u64().unwrap();
    assert!(!notes.is_empty() && left_out > 0, "{context}");
    assert_eq!(usize::try_from(left_out).unwrap() + notes.len(), 30);
    assert!(
        notes[0]["text"].as_str().unwrap().starts_with("Note 30:"),
        "the newest note stays"
    );
}

#[tokio::test]
async fn an_edit_sets_listed_fields_with_its_reason_and_a_name_off_the_list_changes_nothing() {
    let team = Team::new().await;
    let item = team.world.item(&team.bob, None, "Invoice totals").await;
    let path = format!("/v1/items/{item}");
    let edited = team
        .world
        .call(
            axum::http::Method::PATCH,
            &path,
            Some(&team.bob.token),
            Some(
                json!({"severity": "S2", "module": "billing", "summary": "Totals round down.",
                        "reason": "triage"}),
            ),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    let changed: Vec<&str> = edited.body["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|change| change["field"].as_str().unwrap())
        .collect();
    assert_eq!(
        changed,
        ["severity", "module", "summary"],
        "{}",
        edited.body
    );
    assert_eq!(edited.body["changes"][1]["before"], Value::Null);
    assert_eq!(edited.body["changes"][1]["after"], "billing");

    let refused = team
        .world
        .call(
            axum::http::Method::PATCH,
            &path,
            Some(&team.bob.token),
            Some(json!({"module": "payments", "reason": "triage"})),
        )
        .await;
    assert_error(&refused, StatusCode::UNPROCESSABLE_ENTITY, "unknown_module");
    let message = refused.body["error"]["message"].as_str().unwrap();
    assert!(message.contains("billing, search"), "{message}");
    assert_eq!(team.context(item).await["module"], "billing");

    let cleared = team
        .world
        .call(
            axum::http::Method::PATCH,
            &path,
            Some(&team.bob.token),
            Some(json!({"severity": null, "reason": "not a defect"})),
        )
        .await;
    assert_eq!(cleared.status, StatusCode::OK, "{}", cleared.body);
    assert_eq!(team.context(item).await["severity"], Value::Null);

    let unknown = team
        .world
        .call(
            axum::http::Method::PATCH,
            &path,
            Some(&team.bob.token),
            Some(json!({"colour": "red", "reason": "triage"})),
        )
        .await;
    assert_error(&unknown, StatusCode::BAD_REQUEST, "invalid_json");
    let unreasoned = team
        .world
        .call(
            axum::http::Method::PATCH,
            &path,
            Some(&team.bob.token),
            Some(json!({"module": "search"})),
        )
        .await;
    assert_error(
        &unreasoned,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_request",
    );
    assert_eq!(unreasoned.body["error"]["details"]["field"], "reason");
}

#[tokio::test]
async fn a_move_puts_the_item_before_another_in_the_queue() {
    let team = Team::new().await;
    let a = team.world.item(&team.alice, None, "A").await;
    let b = team.world.item(&team.alice, None, "B").await;
    let c = team.world.item(&team.alice, None, "C").await;
    let moved = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{c}/move"),
            json!({"before": a, "reason": "the release needs it first"}),
        )
        .await;
    assert_eq!(moved.status, StatusCode::OK, "{}", moved.body);
    assert_eq!(team.ready_ids().await, [c, a, b]);
    let to_the_end = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{c}/move"),
            json!({"bottom": true, "reason": "after all"}),
        )
        .await;
    assert_eq!(to_the_end.status, StatusCode::OK, "{}", to_the_end.body);
    assert_eq!(team.ready_ids().await, [a, b, c]);
    let two_places = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{c}/move"),
            json!({"top": true, "before": a, "reason": "?"}),
        )
        .await;
    assert_error(
        &two_places,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_request",
    );
}

#[tokio::test]
async fn a_hold_for_a_person_keeps_the_item_from_the_ready_list_until_a_member_lifts_it() {
    let team = Team::new().await;
    let item = team.world.item(&team.alice, None, "Refund rounding").await;
    let held = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{item}/holds"),
            json!({"until": {"kind": "needs_person"}, "text": "Finance decides the rule"}),
        )
        .await;
    assert_eq!(held.status, StatusCode::CREATED, "{}", held.body);
    assert_eq!(held.body["recorded"], "hold");
    assert_eq!(held.body["hold"]["kind"], "needs_person");
    let hold = held.body["hold"]["id"].as_u64().unwrap();
    let ready = team.world.get(&team.alice, "/v1/ready").await;
    assert_eq!(ready.body["ready"], json!([]), "{}", ready.body);
    assert_eq!(
        ready.body["excluded"][0]["reasons"][0],
        json!({"reason": "held", "holds": ["Finance decides the rule"]})
    );

    let lifted = team
        .world
        .delete(
            &team.bob,
            &format!("/v1/items/{item}/holds/{hold}?reason=Finance%20answered"),
        )
        .await;
    assert_eq!(lifted.status, StatusCode::OK, "{}", lifted.body);
    assert_eq!(team.ready_ids().await, [item]);
    let again = team
        .world
        .delete(
            &team.bob,
            &format!("/v1/items/{item}/holds/{hold}?reason=again"),
        )
        .await;
    assert_error(&again, StatusCode::NOT_FOUND, "hold_not_found");
}

#[tokio::test]
async fn a_hold_until_an_item_that_already_got_there_conflicts() {
    let team = Team::new().await;
    let awaited = team.world.item(&team.alice, None, "Old idea").await;
    let held = team.world.item(&team.alice, None, "Refund rounding").await;
    let dropped = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{awaited}/drop"),
            json!({"reason": "nobody needs it"}),
        )
        .await;
    assert_eq!(dropped.status, StatusCode::OK, "{}", dropped.body);

    let refused = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{held}/holds"),
            json!({"until": {"kind": "until_item", "item": awaited, "reaches": "merged"},
                   "text": "needs the old idea merged"}),
        )
        .await;
    assert_error(&refused, StatusCode::CONFLICT, "hold_already_met");
}

#[tokio::test]
async fn waiting_until_another_item_is_done_is_recorded_as_a_dependency_and_said_so() {
    let team = Team::new().await;
    let first = team.world.item(&team.alice, None, "Rate table").await;
    let second = team.world.item(&team.alice, None, "Refund rounding").await;
    let answer = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{second}/holds"),
            json!({"until": {"kind": "until_item", "item": first, "reaches": "done"},
                   "text": "needs the rate table"}),
        )
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(answer.body["recorded"], "dependency", "{}", answer.body);
    assert_eq!(answer.body["dependency"]["blocked_by"]["id"], first);
    assert_eq!(answer.body["dependency"]["changed"], true);
}

#[tokio::test]
async fn a_note_is_kept_and_only_an_admin_may_give_it_a_source_key() {
    let team = Team::new().await;
    let item = team.world.item(&team.alice, None, "Refund rounding").await;
    let path = format!("/v1/items/{item}/notes");
    let keyed = team
        .world
        .post(
            &team.bob,
            &path,
            json!({"text": "From the old board", "source_key": "board:7"}),
        )
        .await;
    assert_error(&keyed, StatusCode::FORBIDDEN, "forbidden");
    let first = team
        .world
        .post(
            &team.alice,
            &path,
            json!({"text": "From the old board", "source_key": "board:7"}),
        )
        .await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.body);
    assert_eq!(first.body["existing"], false);
    let again = team
        .world
        .post(
            &team.alice,
            &path,
            json!({"text": "From the old board", "source_key": "board:7"}),
        )
        .await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(again.body["existing"], true);
    assert_eq!(again.body["note"]["id"], first.body["note"]["id"]);
    let published = team
        .world
        .post(
            &team.bob,
            &path,
            json!({"text": "Deployed to staging", "publish": true}),
        )
        .await;
    assert_eq!(published.status, StatusCode::CREATED, "{}", published.body);
    assert_eq!(published.body["note"]["published"], true);
}

#[tokio::test]
async fn what_a_member_makes_under_a_key_of_its_sending_is_made_once() {
    let team = Team::new().await;
    let item = team.world.item(&team.alice, None, "Refund rounding").await;
    let of_item = |what: &str| format!("/v1/items/{item}/{what}");
    let note = |text| json!({"text": text, "key": "s-1"});
    let hold = |text| json!({"text": text, "until": {"kind": "needs_person"}, "key": "s-1"});
    let new = |title| json!({"title": title, "key": "s-1"});
    let to = |handle, body| json!({"subject": "Refunds", "to": [handle], "label": "laptop/cli", "body": body, "key": "s-1"});
    let says = |body| json!({"label": "laptop/cli", "body": body, "key": "s-1"});
    let asked =
        json!({"subject": "Rates", "to": ["alice"], "label": "laptop/cli", "body": "Zero?"});
    let asked = team.world.post(&team.bob, "/v1/threads", asked).await;
    let thread = &asked.body["thread"]["id"];
    let sendings = [
        (of_item("notes"), "note", note("It rounds."), note("Seen.")),
        (of_item("holds"), "hold", hold("The rule"), hold("The rate")),
        (
            "/v1/items".to_owned(),
            "item",
            new("Export the orders"),
            new("Late fees"),
        ),
        (
            "/v1/threads".to_owned(),
            "thread",
            to("alice", "Half up?"),
            to("bob", "Half even."),
        ),
        (
            format!("/v1/threads/{thread}/messages"),
            "message",
            says("Or five?"),
            says("Zero."),
        ),
    ];
    for (path, made, mut his, hers) in sendings {
        let send = async |who: &Person, body: &Value| {
            let answer = team.world.post(who, &path, body.clone()).await;
            (answer.status, answer.body[made]["id"].clone())
        };
        let (status, first) = send(&team.bob, &his).await;
        assert_eq!(status, StatusCode::CREATED, "{made}: {first}");
        assert_eq!(send(&team.bob, &his).await, (StatusCode::OK, first.clone()));
        let (status, another) = send(&team.alice, &hers).await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "{made}: a key is its sender's own"
        );
        assert_ne!(another, first);

        his["key"] = json!("S 1");
        let refused = team.world.post(&team.bob, &path, his).await;
        assert_error(
            &refused,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
        );
        assert_eq!(refused.body["error"]["details"]["field"], "key", "{made}");
    }
    let both = json!({"text": "It rounds.", "key": "s-1", "source_key": "board:7"});
    let refused = team.world.post(&team.alice, &of_item("notes"), both).await;
    assert_error(
        &refused,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_request",
    );
    assert_eq!(refused.body["error"]["details"]["field"], "key");
}

#[tokio::test]
async fn people_can_replay_their_run_note_without_replacing_or_adopting_another_members_note() {
    let team = Team::new().await;
    let item = team
        .world
        .item(&team.alice, None, "Decide a refund rate")
        .await;
    let path = format!("/v1/items/{item}/notes");
    let note =
        |text| json!({"text": text, "run_note": {"run": "r-demo", "turn": 1, "kind": "answer"}});
    let first = team
        .world
        .post(&team.bob, &path, note("Use a zero rate."))
        .await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.body);
    let again = team
        .world
        .post(&team.bob, &path, note("Use a zero rate."))
        .await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(again.body["note"]["id"], first.body["note"]["id"]);
    let replaced = team
        .world
        .post(&team.bob, &path, note("Use a nonzero rate."))
        .await;
    assert_error(&replaced, StatusCode::CONFLICT, "run_note_changed");
    let other = team
        .world
        .post(&team.alice, &path, note("Use a zero rate."))
        .await;
    assert_eq!(other.status, StatusCode::CREATED, "{}", other.body);
    assert_ne!(other.body["note"]["id"], first.body["note"]["id"]);
}

#[tokio::test]
async fn a_claimed_items_stage_moves_with_a_reason_and_a_move_out_of_the_claim_is_refused() {
    let team = Team::new().await;
    let item = team.world.item(&team.alice, None, "Refund rounding").await;
    team.bob_claims(item).await;
    let path = format!("/v1/items/{item}/stage");
    let moved = team
        .world
        .post(
            &team.alice,
            &path,
            json!({"stage": "ready_for_qa", "reason": "merged and deployed"}),
        )
        .await;
    assert_eq!(moved.status, StatusCode::OK, "{}", moved.body);
    assert_eq!(moved.body["from"], "claimed");
    assert_eq!(moved.body["to"], "ready_for_qa");
    let guarded = team
        .world
        .post(
            &team.alice,
            &path,
            json!({"stage": "claimed", "reason": "QA found a bug", "only_from": ["in_review"]}),
        )
        .await;
    assert_eq!(guarded.status, StatusCode::OK, "{}", guarded.body);
    assert_eq!(guarded.body["to"], "ready_for_qa");
    for target in ["open", "in_review"] {
        let out = team
            .world
            .post(&team.alice, &path, json!({"stage": target, "reason": "?"}))
            .await;
        assert_error(&out, StatusCode::CONFLICT, "invalid_stage_move");
    }
}

#[tokio::test]
async fn a_drop_ends_an_open_item_and_a_claimed_one_is_refused() {
    let team = Team::new().await;
    let open = team.world.item(&team.alice, None, "Old idea").await;
    let claimed = team.world.item(&team.alice, None, "In work").await;
    team.bob_claims(claimed).await;
    let dropped = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{open}/drop"),
            json!({"reason": "nobody needs it"}),
        )
        .await;
    assert_eq!(dropped.status, StatusCode::OK, "{}", dropped.body);
    let shown = team
        .world
        .get(&team.alice, &format!("/v1/items/{open}"))
        .await;
    assert_eq!(shown.body["item"]["status"], "dropped");
    let refused = team
        .world
        .post(
            &team.alice,
            &format!("/v1/items/{claimed}/drop"),
            json!({"reason": "nobody needs it"}),
        )
        .await;
    assert_error(
        &refused,
        StatusCode::CONFLICT,
        "claimed_item_cannot_be_dropped",
    );
}

#[tokio::test]
async fn evidence_is_taken_at_completion_and_afterwards_once() {
    let team = Team::new().await;
    let item = team.world.item(&team.alice, None, "Refund rounding").await;
    team.bob_claims(item).await;
    let done = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{item}/done"),
            json!({"evidence": "Verified on staging: totals match."}),
        )
        .await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.body);
    let evidence = &team.context(item).await["evidence"];
    assert_eq!(evidence[0]["head"], "Verified on staging: totals match.");
    assert_eq!(evidence[0]["by"], "bob");

    let path = format!("/v1/items/{item}/evidence");
    let later = team
        .world
        .post(
            &team.alice,
            &path,
            json!({"evidence": "Checked in production."}),
        )
        .await;
    assert_eq!(later.status, StatusCode::OK, "{}", later.body);
    assert_eq!(later.body["recorded"], true);
    let twice = team
        .world
        .post(
            &team.alice,
            &path,
            json!({"evidence": "Checked in production."}),
        )
        .await;
    assert_eq!(twice.body["recorded"], false, "{}", twice.body);

    let open = team.world.item(&team.alice, None, "Not done yet").await;
    let early = team
        .world
        .post(
            &team.alice,
            &format!("/v1/items/{open}/evidence"),
            json!({"evidence": "Too early"}),
        )
        .await;
    assert_error(&early, StatusCode::CONFLICT, "evidence_not_accepted");
}

#[tokio::test]
async fn a_same_link_drops_the_newer_item() {
    let team = Team::new().await;
    let older = team.world.item(&team.alice, None, "Refund rounding").await;
    let newer = team
        .world
        .item(&team.bob, None, "Refunds round wrong")
        .await;
    let linked = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{newer}/links"),
            json!({"to": older, "kind": "same"}),
        )
        .await;
    assert_eq!(linked.status, StatusCode::CREATED, "{}", linked.body);
    assert_eq!(linked.body["dropped"], newer);
    assert_eq!(linked.body["link"]["kind"], "same");
    assert_eq!(team.ready_ids().await, [older]);
    let unknown = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{newer}/links"),
            json!({"to": older, "kind": "cousin"}),
        )
        .await;
    assert_error(
        &unknown,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_request",
    );
}

impl Team {
    async fn make(&self, body: Value) -> Answer {
        self.world.post(&self.bob, "/v1/items", body).await
    }

    async fn edit(&self, item: u64, body: Value) -> Answer {
        self.world
            .call(
                Method::PATCH,
                &format!("/v1/items/{item}"),
                Some(&self.bob.token),
                Some(body),
            )
            .await
    }
}

#[tokio::test]
async fn an_item_is_made_part_of_another_listed_under_it_and_taken_out_again() {
    let team = Team::new().await;
    let parent = team.world.item(&team.alice, None, "Refunds").await;
    let made = team
        .make(json!({"title": "Round each line", "parent": parent, "check_similar": true}))
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    assert_eq!(made.body["parent"], parent);
    let part = made.body["item"]["id"].as_u64().unwrap();
    let waiting = team.world.item(&team.alice, None, "Export totals").await;
    let waits = team
        .world
        .post(
            &team.alice,
            &format!("/v1/items/{waiting}/dependencies"),
            json!({"blocked_by": part}),
        )
        .await;
    assert_eq!(waits.status, StatusCode::OK, "{}", waits.body);

    let shown = team.context(part).await;
    assert_eq!(
        shown["parent"],
        json!({"id": parent, "ref": null, "title": "Refunds", "status": "open", "closed": false})
    );
    assert_eq!(shown["holds_back"][0]["id"], waiting);
    assert_eq!(shown["subtask_count"], Value::Null);
    let over = team.context(parent).await;
    assert_eq!(over["subtasks"][0]["id"], part);
    assert_eq!(over["subtask_count"], json!({"done": 0, "of": 1}));
    assert_eq!(team.context(waiting).await["waits_for"][0]["id"], part);
    let listed = team
        .world
        .get(&team.alice, &format!("/v1/items?parent={parent}"))
        .await;
    assert_eq!(ids_at(&listed.body["items"], |item| &item["id"]), [part]);
    assert_eq!(listed.body["items"][0]["parent"], parent);

    let cycle = team
        .edit(parent, json!({"parent": part, "reason": "the other way"}))
        .await;
    assert_error(&cycle, StatusCode::CONFLICT, "parent_cycle");
    let itself = team
        .edit(part, json!({"parent": part, "reason": "a slip"}))
        .await;
    assert_error(&itself, StatusCode::UNPROCESSABLE_ENTITY, "own_parent");

    let elsewhere = json!({"parent": null, "only_from_parent": waiting, "reason": "a late press"});
    let stays = team.edit(part, elsewhere).await;
    assert_eq!(stays.status, StatusCode::OK, "{}", stays.body);
    assert_eq!(stays.body["item"]["parent"], parent);
    assert_eq!(stays.body["changes"], json!([]));

    let out = team
        .edit(part, json!({"parent": null, "reason": "work of its own"}))
        .await;
    assert_eq!(out.status, StatusCode::OK, "{}", out.body);
    assert_eq!(out.body["item"]["parent"], Value::Null);
    assert_eq!(
        out.body["changes"],
        json!([{"field": "parent", "before": format!("#{parent}"), "after": null}])
    );
    let again = team
        .edit(part, json!({"parent": null, "reason": "work of its own"}))
        .await;
    assert_eq!(
        again.body["changes"],
        json!([]),
        "nothing is left to change"
    );
    assert_eq!(team.context(parent).await["subtasks"], json!([]));
}

#[tokio::test]
async fn a_creation_that_finds_an_item_says_what_that_item_is_part_of_and_moves_nothing() {
    let team = Team::new().await;
    let parent = team.world.item(&team.alice, None, "Refunds").await;
    let other = team.world.item(&team.alice, None, "Exports").await;
    let reference = "gh:acme/api#42";
    let first = team
        .make(json!({"ref": reference, "title": "Rounding", "parent": parent}))
        .await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.body);
    let again = team
        .make(json!({"ref": reference, "title": "Rounding", "parent": other}))
        .await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(again.body["created"], false);
    assert_eq!(again.body["parent"], parent);
    assert_eq!(team.context(other).await["subtasks"], json!([]));

    let nowhere = team
        .make(json!({"ref": "gh:acme/api#43", "title": "Lost", "parent": 9999}))
        .await;
    assert_error(&nowhere, StatusCode::NOT_FOUND, "not_found");
    let found = team
        .world
        .get(&team.alice, "/v1/items?ref=gh:acme/api%2343")
        .await;
    assert_eq!(found.body["items"], json!([]), "nothing was created");
}

#[tokio::test]
async fn a_link_is_taken_back_with_a_reason_and_a_same_link_stays() {
    let team = Team::new().await;
    let one = team.world.item(&team.alice, None, "Refund rounding").await;
    let two = team.world.item(&team.alice, None, "Export totals").await;
    for kind in ["follow_up", "same"] {
        let linked = team
            .world
            .post(
                &team.bob,
                &format!("/v1/items/{two}/links"),
                json!({"to": one, "kind": kind}),
            )
            .await;
        assert_eq!(linked.status, StatusCode::CREATED, "{}", linked.body);
    }
    let path = |query: &str| format!("/v1/items/{one}/links?to={two}&{query}");
    let unexplained = team.world.delete(&team.bob, &path("kind=follow_up")).await;
    assert_error(
        &unexplained,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_request",
    );
    let taken = team
        .world
        .delete(&team.bob, &path("kind=follow_up&reason=other%20work"))
        .await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    assert_eq!(taken.body, json!({"removed": true}));
    let stays = team
        .world
        .delete(&team.bob, &path("kind=same&reason=other%20work"))
        .await;
    assert_error(&stays, StatusCode::CONFLICT, "link_stays");
    let left = team.context(one).await;
    assert_eq!(left["links"].as_array().unwrap().len(), 1);
    assert_eq!(left["links"][0]["kind"], "same");
}

#[tokio::test]
async fn an_items_history_comes_newest_first_page_by_page() {
    let team = Team::new().await;
    let item = team.world.item(&team.bob, None, "Refund rounding").await;
    for severity in ["S3", "S2", "S1"] {
        let edited = team
            .world
            .call(
                axum::http::Method::PATCH,
                &format!("/v1/items/{item}"),
                Some(&team.bob.token),
                Some(json!({"severity": severity, "reason": "triage"})),
            )
            .await;
        assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    }
    let path = format!("/v1/items/{item}/history");
    let first = team
        .world
        .get(&team.alice, &format!("{path}?limit=2"))
        .await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    let events = first.body["events"].as_array().unwrap();
    assert_eq!(events.len(), 2, "{}", first.body);
    assert_eq!(
        events[0]["payload"]["changes"][0]["after"], "S1",
        "{}",
        first.body
    );
    assert_eq!(events[0]["members"].as_object().unwrap().len(), 1);
    let cursor = first.body["next"].as_str().unwrap();
    let rest = team
        .world
        .get(&team.alice, &format!("{path}?limit=2&cursor={cursor}"))
        .await;
    let rest_events = rest.body["events"].as_array().unwrap();
    assert_eq!(rest_events.len(), 2, "{}", rest.body);
    assert_eq!(rest_events[1]["kind"], "item_created");
    if let Some(cursor) = rest.body["next"].as_str() {
        let past = team
            .world
            .get(&team.alice, &format!("{path}?limit=2&cursor={cursor}"))
            .await;
        assert_eq!(past.body["events"], json!([]), "{}", past.body);
        assert_eq!(past.body["next"], Value::Null);
    }
    let bad = team
        .world
        .get(&team.alice, &format!("{path}?cursor=yesterday"))
        .await;
    assert_error(&bad, StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
    assert_eq!(bad.body["error"]["details"]["field"], "cursor");
}

#[tokio::test]
async fn the_ready_list_comes_page_by_page_in_queue_order() {
    let team = Team::new().await;
    let mut made = Vec::new();
    for n in 1..=5 {
        made.push(
            team.world
                .item(&team.alice, None, &format!("Item {n}"))
                .await,
        );
    }
    let mut seen = Vec::new();
    let mut path = "/v1/ready?limit=2".to_owned();
    loop {
        let page = team.world.get(&team.alice, &path).await;
        assert_eq!(page.status, StatusCode::OK, "{}", page.body);
        let ids = ids_at(&page.body["ready"], |entry| &entry["item"]["id"]);
        assert!(ids.len() <= 2, "{}", page.body);
        seen.extend(ids);
        match page.body["next"].as_str() {
            Some(cursor) => path = format!("/v1/ready?limit=2&cursor={cursor}"),
            None => break,
        }
    }
    assert_eq!(seen, made);
    let none = team.world.get(&team.alice, "/v1/ready?limit=0").await;
    assert_error(&none, StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
    assert_eq!(none.body["error"]["details"]["field"], "limit");
}

#[tokio::test]
async fn items_page_by_stages_and_holder_and_a_holders_claimed_items_are_found_as_before() {
    let team = Team::new().await;
    let open = team
        .world
        .item(&team.alice, Some("gh:acme/api#1"), "Open")
        .await;
    let working = team
        .world
        .item(&team.alice, Some("gh:acme/api#2"), "Working")
        .await;
    let checked = team
        .world
        .item(&team.alice, Some("gh:acme/api#3"), "Checked")
        .await;
    team.bob_claims(working).await;
    let session = team.world.session(&team.bob, "laptop").await;
    let claimed = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{checked}/claim"),
            json!({"session_id": session}),
        )
        .await;
    assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.body);
    let staged = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{checked}/stage"),
            json!({"stage": "ready_for_qa", "reason": "deployed"}),
        )
        .await;
    assert_eq!(staged.status, StatusCode::OK, "{}", staged.body);

    let ids = |answer: &Answer| ids_at(&answer.body["items"], |item| &item["id"]);
    let by_stage = team
        .world
        .get(&team.alice, "/v1/items?stage=open,ready_for_qa")
        .await;
    assert_eq!(by_stage.status, StatusCode::OK, "{}", by_stage.body);
    assert_eq!(ids(&by_stage), [open, checked]);
    assert_eq!(by_stage.body["items"][1]["stage"], "ready_for_qa");
    let mine = team
        .world
        .get(&team.alice, "/v1/items?holder=bob&limit=1")
        .await;
    assert_eq!(ids(&mine), [working]);
    let cursor = mine.body["next"].as_str().unwrap().to_owned();
    let more = team
        .world
        .get(
            &team.alice,
            &format!("/v1/items?holder=bob&limit=1&cursor={cursor}"),
        )
        .await;
    assert_eq!(ids(&more), [checked]);
    assert_eq!(more.body["next"], Value::Null);

    let held = team
        .world
        .get(&team.alice, "/v1/items?status=claimed&holder=bob")
        .await;
    assert_eq!(held.status, StatusCode::OK, "{}", held.body);
    let forge: ForgeHeld = serde_json::from_value(held.body).unwrap();
    let found: Vec<(u64, Option<String>, Option<String>, bool)> = forge
        .items
        .into_iter()
        .map(|item| (item.id, item.reference, item.source_status, item.closed))
        .collect();
    assert_eq!(
        found,
        [
            (working, Some("gh:acme/api#2".to_owned()), None, false),
            (checked, Some("gh:acme/api#3".to_owned()), None, false),
        ]
    );
    let bad = team.world.get(&team.alice, "/v1/items?stage=waiting").await;
    assert_error(&bad, StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
    assert_eq!(bad.body["error"]["details"]["field"], "stage");
}

#[tokio::test]
async fn creation_takes_the_items_fields_and_an_import_key_only_from_an_admin() {
    let team = Team::new().await;
    let created = team
        .world
        .post(
            &team.bob,
            "/v1/items",
            json!({"title": "Search is slow", "priority": 0, "severity": "S1", "module": "search",
                   "environment": "production", "work_type": "code",
                   "summary": "Queries take seconds."}),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let item = created.body["item"]["id"].as_u64().unwrap();
    assert_eq!(created.body["item"]["priority"], 0);
    let context = team.context(item).await;
    assert_eq!(
        (
            &context["severity"],
            &context["module"],
            &context["environment"],
            &context["work_type"]
        ),
        (
            &json!("S1"),
            &json!("search"),
            &json!("production"),
            &json!("code")
        )
    );
    let keyed = team
        .world
        .post(
            &team.bob,
            "/v1/items",
            json!({"title": "From the old board", "import_key": "board:7"}),
        )
        .await;
    assert_error(&keyed, StatusCode::FORBIDDEN, "forbidden");
    let off_list = team
        .world
        .post(
            &team.bob,
            "/v1/items",
            json!({"title": "Somewhere", "environment": "moon"}),
        )
        .await;
    assert_error(
        &off_list,
        StatusCode::UNPROCESSABLE_ENTITY,
        "unknown_environment",
    );
}

#[tokio::test]
async fn a_page_too_large_for_its_answer_shrinks_and_its_cursor_misses_nothing() {
    let team = Team::new().await;
    let long = "€".repeat(200);
    let mut made = Vec::new();
    for n in 0..40 {
        let title = format!("{n:02}{}", &long[..long.len() - 6]);
        made.push(team.world.item(&team.alice, None, &title).await);
    }
    let mut seen = Vec::new();
    let mut path = "/v1/ready?limit=40".to_owned();
    let mut shrunk = false;
    loop {
        let page = team.world.get(&team.alice, &path).await;
        assert_eq!(page.status, StatusCode::OK, "{}", page.body);
        let size = page.body.to_string().len();
        assert!(size <= LIST_LIMIT, "{size}");
        shrunk |= page.body["shrunk"] == true;
        seen.extend(ids_at(&page.body["ready"], |entry| &entry["item"]["id"]));
        match page.body["next"].as_str() {
            Some(cursor) => path = format!("/v1/ready?limit=40&cursor={cursor}"),
            None => break,
        }
    }
    assert!(shrunk, "the first page should have held fewer than asked");
    assert_eq!(seen, made);

    let mut listed = Vec::new();
    let mut path = "/v1/items?limit=40".to_owned();
    let mut shrunk = false;
    loop {
        let page = team.world.get(&team.alice, &path).await;
        assert_eq!(page.status, StatusCode::OK, "{}", page.body);
        let size = page.body.to_string().len();
        assert!(size <= LIST_LIMIT, "{size}");
        shrunk |= page.body["shrunk"] == true;
        listed.extend(ids_at(&page.body["items"], |entry| &entry["id"]));
        match page.body["next"].as_str() {
            Some(cursor) => path = format!("/v1/items?limit=40&cursor={cursor}"),
            None => break,
        }
    }
    assert!(
        shrunk,
        "the first page of items should have held fewer than asked"
    );
    assert_eq!(listed, made);
}

#[tokio::test]
async fn a_summary_of_8000_characters_is_kept_and_read_whole_beside_the_notes_and_a_longer_one_refused()
 {
    let team = Team::new().await;
    let long = format!("Steps:\n\t{}", "s".repeat(7992));
    assert_eq!(long.len(), 8000);
    let made = team
        .make(json!({"title": "Refund rounding", "summary": long}))
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let item = made.body["item"]["id"].as_u64().unwrap();
    let noted = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{item}/notes"),
            json!({"text": "Half up. ".repeat(100)}),
        )
        .await;
    assert_eq!(noted.status, StatusCode::CREATED, "{}", noted.body);

    let context = team.context(item).await;
    assert_eq!(context["summary"], long);
    assert_eq!(context["notes"].as_array().unwrap().len(), 1);

    let refused = team
        .make(json!({"title": "Export totals", "summary": "s".repeat(8001)}))
        .await;
    assert_error(
        &refused,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_request",
    );
    assert_eq!(refused.body["error"]["details"]["field"], "summary");
}

#[tokio::test]
async fn an_edit_made_from_a_summary_that_changed_meanwhile_conflicts_and_changes_no_field() {
    let team = Team::new().await;
    let item = team.world.item(&team.bob, None, "Refund rounding").await;
    let first = json!({"summary": "Half up.", "only_from_summary": "", "reason": "triage"});
    let first = team.edit(item, first).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);

    let late = json!({"summary": "Half down.", "severity": "S1", "only_from_summary": "",
                      "reason": "a late press"});
    let late = team.edit(item, late).await;
    assert_error(&late, StatusCode::CONFLICT, "item_edited_meanwhile");
    let context = team.context(item).await;
    assert_eq!(
        [&context["summary"], &context["severity"]],
        [&json!("Half up."), &Value::Null]
    );

    let too_long = json!({"only_from_summary": "s".repeat(8001), "reason": "triage"});
    let too_long = team.edit(item, too_long).await;
    assert_error(
        &too_long,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_request",
    );
    assert_eq!(
        too_long.body["error"]["details"]["field"],
        "only_from_summary"
    );
}
