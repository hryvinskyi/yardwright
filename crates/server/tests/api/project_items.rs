//! Every item of a project as one file: what a table and a document hold, what a reader who stopped
//! leaves free, and a file that could not be read to its end.

use axum::http::{Method, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use time::Duration;

use yw_domain::member::Role;

use crate::support::{Person, World, assert_error, request};
use crate::ui_support::sign_in;

const CSV: &str = "/v1/project/items.csv";
const JSON: &str = "/v1/project/items.json";

/// The names of the columns, in their order.
const COLUMNS: &str = "number,ref,title,summary,status,stage,priority,severity,module,environment,\
                       work_type,labels,parent,holder,pull_requests,created_at,changed_at,completed_at";

struct Team {
    world: World,
    alice: Person,
    bob: Person,
    board: Person,
}

impl Team {
    async fn new() -> Self {
        let world = World::new().await;
        let alice = world.project("widgets", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        let board = world.member(&alice, "board", Role::Importer).await;
        let settings = json!({
            "areas": [{"name": "billing", "paths": ["src/billing/**"]}],
            "lists": {
                "modules": ["billing"],
                "environments": ["staging"],
                "work_types": ["code"]
            }
        });
        world.settings(&alice, settings).await;
        Self {
            world,
            alice,
            bob,
            board,
        }
    }

    /// Sends what bob does, which must succeed.
    async fn bob_does(&self, path: &str, body: Value) -> Value {
        let done = self.world.post(&self.bob, path, body).await;
        assert!(done.status.is_success(), "{path}: {}", done.body);
        done.body
    }

    async fn bob_makes(&self, body: Value) -> u64 {
        let made = self.bob_does("/v1/items", body).await;
        made["item"]["id"].as_u64().unwrap()
    }

    /// Items named by their order, as many as `count`.
    async fn many(&self, count: usize) -> Vec<u64> {
        let items: Vec<Value> = (0..count)
            .map(|n| json!({"ref": format!("gh:acme/widgets#{}", n + 1), "title": format!("Item {n}")}))
            .collect();
        let batch = json!({"source": "board", "items": items});
        let brought = self.world.put(&self.board, "/v1/items", batch).await;
        assert_eq!(brought.status, StatusCode::OK, "{}", brought.body);
        let stored = brought.body["items"].as_array().unwrap();
        stored
            .iter()
            .map(|one| one["id"].as_u64().unwrap())
            .collect()
    }

    /// The file as bob reads it, none of it taken yet.
    async fn opened(&self, path: &str) -> axum::response::Response {
        let asked = request(Method::GET, path, Some(&self.bob.token), None);
        let answer = self.world.open(asked).await;
        assert_eq!(answer.status(), StatusCode::OK);
        answer
    }
}

#[tokio::test]
async fn a_table_has_a_row_of_text_for_each_item() {
    let team = Team::new().await;
    let labels = json!({"name": "bug", "colour": "red"});
    let labelled = team.world.put(&team.alice, "/v1/labels", labels).await;
    assert_eq!(labelled.status, StatusCode::OK, "{}", labelled.body);
    let formula = team
        .bob_makes(json!({"title": "=HYPERLINK(\"https://example.com\")", "summary": "+1"}))
        .await;
    let full = team
        .bob_makes(json!({
            "ref": "gh:acme/widgets#42", "title": "Totals, \"net\" ones",
            "summary": "They round down.\n\n=1+1", "priority": 1, "severity": "S2",
            "module": "billing", "environment": "staging", "work_type": "code",
            "labels": ["bug"], "parent": formula,
        }))
        .await;
    let session = team.world.session(&team.bob, "desk").await;
    let claim = json!({"session_id": session, "areas": ["billing"]});
    let done = team.bob_makes(json!({"title": "Refund mail"})).await;
    for item in [full, done] {
        let claim = if item == full {
            claim.clone()
        } else {
            json!({"session_id": session})
        };
        team.bob_does(&format!("/v1/items/{item}/claim"), claim)
            .await;
    }
    for (pr, more) in [("acme/widgets#7", true), ("acme/widgets#8", false)] {
        let review = json!({"pr": pr, "more": more});
        team.bob_does(&format!("/v1/items/{full}/review"), review)
            .await;
    }
    team.world.fakes.clock.advance(Duration::minutes(5));
    team.bob_does(&format!("/v1/items/{done}/done"), json!({}))
        .await;

    let answer = team.opened(CSV).await;
    let headers = answer.headers().clone();
    assert_eq!(headers[header::CONTENT_TYPE], "text/csv; charset=utf-8");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(
        headers[header::CONTENT_DISPOSITION],
        "attachment; filename=\"widgets-items-20260302T090500Z.csv\""
    );
    let file = answer.into_body().collect().await.unwrap().to_bytes();
    let at = "2026-03-02T09:00:00Z";
    let later = "2026-03-02T09:05:00Z";
    let expected = format!(
        "\u{feff}{COLUMNS}\r\n\
         {formula},,\"'=HYPERLINK(\"\"https://example.com\"\")\",'+1,open,open,2,,,,,,,,,{at},{at},\r\n\
         {full},gh:acme/widgets#42,\"Totals, \"\"net\"\" ones\",\"They round down.\n\n'=1+1\",\
         claimed,in_review,1,S2,billing,staging,code,bug,{formula},bob,\
         \"acme/widgets#7, acme/widgets#8\",{at},{at},\r\n\
         {done},,Refund mail,,done,closed,2,,,,,,,,,{at},{later},{later}\r\n"
    );
    assert_eq!(String::from_utf8(file.to_vec()).unwrap(), expected);
}

#[tokio::test]
async fn a_document_has_each_item_as_it_is_shown_alone_with_its_notes_whole() {
    let team = Team::new().await;
    let item = team.bob_makes(json!({"title": "Totals are off"})).await;
    team.bob_makes(json!({"title": "Refund mail"})).await;
    let long = "x".repeat(2_000);
    for _ in 0..6 {
        team.bob_does(&format!("/v1/items/{item}/notes"), json!({"text": long}))
            .await;
    }

    let page = sign_in(&team.world, &team.alice).await;
    let path = format!("/ui/api{}", JSON.trim_start_matches("/v1"));
    let file = page.get(&team.world, &path).await;
    assert_eq!(file.status, StatusCode::OK, "{}", file.text);
    assert_eq!(file.headers[header::CONTENT_TYPE], "application/json");
    assert_eq!(
        file.headers[header::CONTENT_DISPOSITION],
        "attachment; filename=\"widgets-items-20260302T090000Z.json\""
    );
    let mut told: Value = serde_json::from_str(&file.text).unwrap();
    assert_eq!(told["project"], json!({"slug": "widgets", "name": null}));
    assert_eq!(told["started_at"], "2026-03-02T09:00:00Z");
    assert_eq!(told["items"].as_array().unwrap().len(), 2);
    assert_eq!(
        told["items"][0]["context"]["notes"]
            .as_array()
            .unwrap()
            .len(),
        6
    );
    for one in told["items"].as_array_mut().unwrap() {
        let one = one.as_object_mut().unwrap();
        assert_eq!(one.remove("changed_at").unwrap(), "2026-03-02T09:00:00Z");
        assert_eq!(one.remove("completed_at").unwrap(), Value::Null);
        let id = one["item"]["id"].as_u64().unwrap();
        let alone = team
            .world
            .get(&team.alice, &format!("/v1/items/{id}"))
            .await;
        if id == item {
            assert_eq!(one["item"], alone.body["item"]);
        } else {
            assert_eq!(Value::Object(one.clone()), alone.body);
        }
    }
}

#[tokio::test]
async fn an_empty_project_is_a_whole_file_of_no_items() {
    let team = Team::new().await;
    let table = team.opened(CSV).await.into_body().collect().await.unwrap();
    assert_eq!(table.to_bytes(), format!("\u{feff}{COLUMNS}\r\n"));
    let told = team.world.get(&team.bob, JSON).await;
    assert_eq!(told.body["items"], json!([]));
}

#[tokio::test]
async fn a_reader_who_stopped_holds_nobody_up_and_reads_each_item_once() {
    let team = Team::new().await;
    let made = team.many(450).await;
    let answer = team.opened(JSON).await;

    let last = made[449];
    let change = json!({"title": "Changed meanwhile", "reason": "it said nothing"});
    let path = format!("/v1/items/{last}");
    let token = Some(team.alice.token.as_str());
    let changed = team
        .world
        .call(Method::PATCH, &path, token, Some(change))
        .await;
    assert_eq!(changed.status, StatusCode::OK, "{}", changed.body);

    let file = answer.into_body().collect().await.unwrap().to_bytes();
    let told: Value = serde_json::from_slice(&file).unwrap();
    let items = told["items"].as_array().unwrap();
    let ids: Vec<u64> = items
        .iter()
        .map(|one| one["item"]["id"].as_u64().unwrap())
        .collect();
    assert_eq!(ids, made);
    assert_eq!(items[449]["item"]["title"], "Changed meanwhile");
}

#[tokio::test]
async fn a_file_that_cannot_be_read_to_its_end_is_broken_off() {
    let team = Team::new().await;
    team.many(201).await;
    let files = [team.opened(CSV).await, team.opened(JSON).await];
    let removed = team
        .world
        .delete(&team.alice, "/v1/admin/members/bob")
        .await;
    assert_eq!(removed.status, StatusCode::OK, "{}", removed.body);
    for file in files {
        assert!(file.into_body().collect().await.is_err());
    }
}

#[tokio::test]
async fn an_integration_is_refused_the_file() {
    let team = Team::new().await;
    for path in [CSV, JSON] {
        let refused = team.world.get(&team.board, path).await;
        assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");
    }
}
