//! A note after it was written, through the router: its author changes and deletes it, and everybody
//! reacts to it.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use yw_domain::member::Role;

use crate::support::{Answer, Person, World, assert_error};

/// alice (admin), bob (member) and an item of alice's.
struct Team {
    world: World,
    alice: Person,
    bob: Person,
    item: u64,
}

impl Team {
    async fn new() -> Self {
        let world = World::new().await;
        let alice = world.project("acme", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        let item = world.item(&alice, None, "Refund rounding").await;
        Self {
            world,
            alice,
            bob,
            item,
        }
    }

    /// The address of a note `who` writes on the item.
    async fn note(&self, who: &Person, note: Value) -> String {
        let notes = format!("/v1/items/{}/notes", self.item);
        let made = self.world.post(who, &notes, note).await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
        format!("{notes}/{}", made.body["note"]["id"])
    }

    async fn change(&self, who: &Person, note: &str, body: Value) -> Answer {
        self.world
            .call(Method::PATCH, note, Some(&who.token), Some(body))
            .await
    }

    /// The item's notes, newest first, as alice reads them.
    async fn notes(&self) -> Value {
        let path = format!("/v1/items/{}", self.item);
        self.world.get(&self.alice, &path).await.body["context"]["notes"].clone()
    }
}

#[tokio::test]
async fn a_note_is_changed_and_deleted_at_its_own_address_by_its_author() {
    let team = Team::new().await;
    let note = team.note(&team.bob, json!({"text": "Half up."})).await;
    assert!(team.notes().await[0].get("edited_at").is_none());

    let late = json!({"text": "Half even.", "only_from": "Half down."});
    let late = team.change(&team.bob, &note, late).await;
    assert_error(&late, StatusCode::CONFLICT, "note_edited_meanwhile");
    let wordless = team.change(&team.bob, &note, json!({"text": " "})).await;
    assert_error(
        &wordless,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_request",
    );
    assert_eq!(wordless.body["error"]["details"]["field"], "text");

    let asked = json!({"text": "Half even.", "only_from": "Half up."});
    let changed = team.change(&team.bob, &note, asked).await;
    assert_eq!(changed.status, StatusCode::OK, "{}", changed.body);
    assert_eq!(changed.body["changed"], true);
    assert_eq!(changed.body["note"]["text"], "Half even.");
    let shown = &team.notes().await[0];
    assert_eq!(shown["text"], "Half even.");
    assert_eq!(shown["edited_at"], changed.body["note"]["edited_at"]);
    assert!(shown["edited_at"].is_string(), "{shown}");
    let same = json!({"text": "Half even."});
    let again = team.change(&team.bob, &note, same).await;
    assert_eq!(again.body["changed"], false, "{}", again.body);

    let by_admin = team.world.delete(&team.alice, &note).await;
    assert_error(&by_admin, StatusCode::FORBIDDEN, "forbidden");
    for removed in [true, false] {
        let deleted = team.world.delete(&team.bob, &note).await;
        assert_eq!(deleted.status, StatusCode::OK, "{}", deleted.body);
        assert_eq!(deleted.body, json!({"removed": removed}));
    }
    assert_eq!(team.notes().await, json!([]));

    let posted = json!({"text": "Deployed.", "publish": true});
    let posted = team.note(&team.bob, posted).await;
    let stays = team
        .change(&team.bob, &posted, json!({"text": "Deployed twice."}))
        .await;
    assert_error(&stays, StatusCode::CONFLICT, "note_stays");
}

#[tokio::test]
async fn a_reaction_to_a_note_is_given_and_taken_back_and_shown_with_who_gave_it() {
    let team = Team::new().await;
    let note = team.note(&team.bob, json!({"text": "Half up."})).await;
    assert!(team.notes().await[0].get("reactions").is_none());

    let agree = format!("{note}/reactions/agree");
    let give = |who| {
        let agree = agree.as_str();
        let team = &team;
        async move { team.world.put(who, agree, json!({})).await }
    };
    for (who, changed) in [(&team.alice, true), (&team.alice, false), (&team.bob, true)] {
        let given = give(who).await;
        assert_eq!(given.status, StatusCode::OK, "{}", given.body);
        assert_eq!(given.body, json!({"given": true, "changed": changed}));
    }
    assert_eq!(
        team.notes().await[0]["reactions"],
        json!([{"reaction": "agree", "by": ["alice", "bob"]}])
    );
    let taken = team.world.delete(&team.alice, &agree).await;
    assert_eq!(taken.body, json!({"given": false, "changed": true}));
    assert_eq!(
        team.notes().await[0]["reactions"],
        json!([{"reaction": "agree", "by": ["bob"]}])
    );

    let unknown = format!("{note}/reactions/applause");
    let unknown = team.world.put(&team.bob, &unknown, json!({})).await;
    assert_error(
        &unknown,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_request",
    );
    assert_eq!(unknown.body["error"]["details"]["field"], "reaction");
}
