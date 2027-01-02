//! A project that moved to another server, through the real router over a real SQLite file: a
//! member's change is refused with where the project moved, every question a member asks is
//! answered as before, and the pages still sign a member in, show a conversation and sign them
//! out, while nothing of the project changes.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};

use yw_app::ports::Store;
use yw_app::public_url::PublicUrl;
use yw_app::records::Moved;
use yw_domain::event::Event;
use yw_domain::ids::{MemberId, MessageId, ThreadId};
use yw_domain::member::Role;
use yw_domain::slot::SlotBoard;
use yw_domain::worktree::WorktreePool;
use yw_server::http::HttpOptions;
use yw_server::ui::SESSION_COOKIE;

use crate::support::{Person, World, assert_error};
use crate::ui_support::sign_in;

/// One repository whose pull requests show a status, and one slot held for an hour at most.
fn settings() -> Value {
    json!({
        "repos": [{
            "id": "api",
            "remote": "https://github.com/acme/widgets",
            "areas": [{"name": "billing", "paths": ["src/billing/**"]}],
            "pr_status": {"enabled": true}
        }],
        "slots": [{"name": "deploy:prod", "max_hold": "1h"}]
    })
}

/// alice (admin), bob and an integration; bob has an unread conversation alice started, a slot
/// held past its time and a worktree whose agent went silent, and a free item waits for a claim.
struct Team {
    world: World,
    alice: Person,
    bob: Person,
    worker: Person,
    session: u64,
    item: u64,
    thread: u64,
}

async fn team() -> Team {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let bob = world.member(&alice, "bob", Role::Member).await;
    let worker = world.member(&alice, "worker", Role::Importer).await;
    world.settings(&alice, settings()).await;
    let session = world.session(&bob, "desktop").await;
    let item = world
        .item(&alice, Some("gh:acme/widgets#42"), "Refund rounding")
        .await;
    let thread = world
        .thread(&alice, json!(["bob"]), "Billing", "The totals are off.")
        .await;
    let slot = world
        .post(
            &bob,
            "/v1/slots/deploy:prod/take",
            json!({"session_id": session, "purpose": "ship 2.4"}),
        )
        .await;
    assert_eq!(slot.status, StatusCode::OK, "{}", slot.body);
    let worktree = world
        .post(
            &bob,
            "/v1/worktrees/take",
            json!({"session_id": session, "agent": "agent-1",
                   "machine": "0123456789abcdef0123456789abcdef", "pool": "c0ffee42",
                   "names": ["worktree1"], "purpose": "fix the invoice totals"}),
        )
        .await;
    assert_eq!(worktree.status, StatusCode::OK, "{}", worktree.body);
    world.fakes.clock.advance(Duration::hours(2));
    Team {
        world,
        alice,
        bob,
        worker,
        session,
        item,
        thread,
    }
}

/// What a project stores that a question could change: its event log, its slots and worktrees, who
/// read the messages of a conversation, and when its integrations last called.
#[derive(Debug, PartialEq)]
struct Stored {
    events: Vec<Event>,
    slots: SlotBoard,
    worktrees: Vec<WorktreePool>,
    read: Vec<(MessageId, usize)>,
    calls: Vec<(MemberId, OffsetDateTime)>,
}

impl Team {
    /// Marks the project as moved, at this address when one is given.
    async fn move_away(&self, to: Option<&str>) {
        self.mark(Some(Moved {
            at: OffsetDateTime::UNIX_EPOCH,
            to: to.map(|address| PublicUrl::parse(address).unwrap()),
        }))
        .await;
    }

    async fn mark(&self, moved: Option<Moved>) {
        let mut tx = Store::begin(&*self.world.store).await.unwrap();
        tx.set_project_moved(self.alice.actor.project, moved.as_ref())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn stored(&self) -> Stored {
        let project = self.alice.actor.project;
        let mut tx = Store::read(&*self.world.store).await.unwrap();
        let mut read = Vec::new();
        for message in tx.messages(project, ThreadId(self.thread)).await.unwrap() {
            let reads = tx.reads_of(project, message.id).await.unwrap();
            read.push((message.id, reads.len()));
        }
        Stored {
            events: tx.events_after(project, None, 10_000).await.unwrap(),
            slots: tx.slot_board(project).await.unwrap(),
            worktrees: tx.worktree_pools(project).await.unwrap(),
            read,
            calls: tx.last_calls(project).await.unwrap(),
        }
    }
}

#[tokio::test]
async fn a_claim_on_a_moved_project_is_refused_with_its_address_and_nothing_is_stored() {
    let team = team().await;
    team.move_away(Some("https://yw.example.com")).await;
    let before = team.stored().await;
    let claim = format!("/v1/items/{}/claim", team.item);
    let body = json!({"session_id": team.session});

    let refused = team.world.post(&team.bob, &claim, body.clone()).await;
    assert_error(&refused, StatusCode::CONFLICT, "project_moved");
    assert_eq!(
        refused.body["error"]["message"],
        "This project moved to https://yw.example.com; here it can only be read, so work on it there."
    );
    assert_eq!(
        refused.body["error"]["details"],
        json!({"moved_to": "https://yw.example.com"})
    );

    team.move_away(None).await;
    let refused = team.world.post(&team.bob, &claim, body).await;
    assert_error(&refused, StatusCode::CONFLICT, "project_moved");
    assert!(
        refused.body["error"]["details"].get("moved_to").is_none(),
        "{}",
        refused.body
    );
    assert_eq!(team.stored().await, before);
}

#[tokio::test]
async fn notes_labels_and_news_of_a_moved_project_are_read_there_and_not_changed() {
    let team = team().await;
    let world = &team.world;
    let item = format!("/v1/items/{}", team.item);
    let claim = json!({"session_id": team.session});
    let claimed = world.post(&team.bob, &format!("{item}/claim"), claim).await;
    assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.body);
    let written = json!({"text": "Half up."});
    let made = world
        .post(&team.alice, &format!("{item}/notes"), written)
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let note = format!("{item}/notes/{}", made.body["note"]["id"]);
    let label = json!({"name": "bug"});
    let kept = world.put(&team.bob, "/v1/labels", label).await;
    assert_eq!(kept.status, StatusCode::OK, "{}", kept.body);
    team.move_away(None).await;
    let before = team.stored().await;

    let shown = world.get(&team.bob, &item).await;
    assert_eq!(shown.body["context"]["notes"][0]["text"], "Half up.");
    let labels = world.get(&team.bob, "/v1/labels").await;
    assert_eq!(labels.body["labels"][0]["name"], "bug");
    let news = world.get(&team.bob, "/v1/news").await;
    assert_eq!(news.status, StatusCode::OK, "{}", news.body);
    assert_eq!(news.body["news"][0]["by"], "alice", "{}", news.body);

    let page = sign_in(world, &team.bob).await;
    let page = page.get(world, "/ui/inbox?tab=news").await;
    assert!(page.text.contains("wrote a note"), "{}", page.text);
    assert!(!page.text.contains("/ui/news/read"), "{}", page.text);

    let agree = format!("{note}/reactions/agree");
    let follow = format!("{item}/follow");
    let through = news.body["through"].clone();
    for (method, path, body) in [
        (
            Method::PATCH,
            note.as_str(),
            Some(json!({"text": "Half even."})),
        ),
        (Method::DELETE, &note, None),
        (Method::PUT, &agree, None),
        (Method::DELETE, &follow, None),
        (Method::PUT, "/v1/labels", Some(json!({"name": "ui"}))),
        (Method::DELETE, "/v1/labels?name=bug", None),
        (
            Method::POST,
            "/v1/news/read",
            Some(json!({"through": through})),
        ),
    ] {
        let refused = world
            .call(method, path, Some(&team.alice.token), body)
            .await;
        assert_error(&refused, StatusCode::CONFLICT, "project_moved");
    }
    assert_eq!(team.stored().await, before);
}

#[tokio::test]
async fn the_documents_of_a_moved_project_are_read_there_and_not_changed() {
    let world = World::with_options(HttpOptions {
        trial_knowledge: true,
        ..HttpOptions::default()
    })
    .await;
    let alice = world.project("acme", "alice").await;
    let on = json!({"knowledge": {"enabled": true}});
    world.settings(&alice, on).await;
    let document = "/v1/knowledge/document";
    let put = format!("{document}?path=a.md&key=first");
    let made = world.put_text(&alice, &put, "Half up.\n").await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let moved = Moved {
        at: OffsetDateTime::UNIX_EPOCH,
        to: None,
    };
    let mut tx = Store::begin(&*world.store).await.unwrap();
    tx.set_project_moved(alice.actor.project, Some(&moved))
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let parts = world
        .get(&alice, &format!("{document}/paragraphs?path=a.md"))
        .await;
    assert_eq!(parts.status, StatusCode::OK, "{}", parts.body);
    assert_eq!(parts.body["paragraphs"][0]["text"], "Half up.");

    let from = &made.body["version"];
    let put = format!("{document}?path=a.md&key=second&from={from}");
    let refused = world.put_text(&alice, &put, "Half even.\n").await;
    assert_error(&refused, StatusCode::CONFLICT, "project_moved");
    // Nothing is worked out for a change that cannot be stored.
    let gone = json!({"do": "remove", "fingerprint": "0".repeat(64)});
    let edit = json!({"path": "a.md", "key": "third", "edits": [gone]});
    let refused = world.post(&alice, &format!("{document}/edit"), edit).await;
    assert_error(&refused, StatusCode::CONFLICT, "project_moved");
}

#[tokio::test]
async fn the_runs_of_a_moved_project_are_listed_there_and_what_is_kept_of_them_is_not_changed() {
    let team = team().await;
    let world = &team.world;
    let report = json!({"seq": 1, "items": [{"item": team.item}], "state": "merged", "round": 1});
    let kept = world
        .put(&team.bob, "/v1/runs/r-0123456789ab", report)
        .await;
    assert_eq!(kept.status, StatusCode::OK, "{}", kept.body);
    team.move_away(None).await;
    let browser = sign_in(world, &team.bob).await;
    let listed = browser
        .script(world, Method::GET, "/ui/api/runs", None)
        .await;
    assert_eq!(listed.body["writable"], false, "{}", listed.body);
    assert_eq!(listed.body["runs"][0]["run"], "r-0123456789ab");
    let run = "/ui/api/runs/r-0123456789ab";
    for (method, path, body) in [
        (Method::PATCH, run.to_owned(), json!({"name": "The last"})),
        (Method::PUT, format!("{run}/seen"), json!({"turned": 1})),
        // Its machines listen to where it moved.
        (
            Method::POST,
            format!("/ui/api/run-listeners/{}/asks", "a".repeat(32)),
            json!({"want": "read"}),
        ),
    ] {
        let refused = browser.script(world, method, &path, Some(body)).await;
        assert_error(&refused, StatusCode::CONFLICT, "project_moved");
    }
}

#[tokio::test]
async fn every_question_about_a_moved_project_is_answered_and_stores_nothing() {
    let team = team().await;
    team.move_away(Some("https://yw.example.com")).await;
    let before = team.stored().await;
    let world = &team.world;
    let ask = |who, path: &str| (who, Method::GET, path.to_owned(), None);
    let mark = |path: String, body| (&team.bob, Method::POST, path, Some(body));
    let questions = [
        ask(&team.bob, "/v1/status"),
        ask(&team.bob, "/v1/inbox"),
        ask(&team.bob, "/v1/claims"),
        ask(&team.bob, "/v1/slots"),
        ask(&team.bob, "/v1/slots/deploy:prod"),
        ask(&team.bob, "/v1/worktrees"),
        ask(&team.worker, "/v1/review-claims"),
        ask(&team.worker, "/v1/pr-status?repo=api&base=main"),
        mark(format!("/v1/threads/{}/read", team.thread), json!({})),
        mark("/v1/threads/read".to_owned(), json!({"from": "dibs"})),
    ];
    let mut refused = Vec::new();
    for (who, method, path, body) in questions {
        let answer = world.call(method, &path, Some(&who.token), body).await;
        if answer.status != StatusCode::OK {
            refused.push(format!("{path}: {} {}", answer.status, answer.body));
        }
    }
    assert!(refused.is_empty(), "{refused:#?}");
    assert_eq!(team.stored().await, before);

    team.mark(None).await;
    for (who, path) in [
        (&team.bob, "/v1/slots"),
        (&team.bob, "/v1/worktrees"),
        (&team.worker, "/v1/review-claims"),
    ] {
        world.get(who, path).await;
    }
    world
        .post(
            &team.bob,
            &format!("/v1/threads/{}/read", team.thread),
            json!({}),
        )
        .await;
    let after = team.stored().await;
    assert_ne!(after.slots, before.slots, "the hold's time was over");
    assert_ne!(after.worktrees, before.worktrees, "the agent was silent");
    assert_ne!(after.read, before.read, "the message was unread");
    assert_ne!(after.calls, before.calls, "the integration called again");
}

#[tokio::test]
async fn the_pages_of_a_moved_project_sign_a_member_in_show_a_conversation_and_a_board_to_read_and_sign_them_out()
 {
    let team = team().await;
    team.move_away(None).await;
    let before = team.stored().await;

    let browser = sign_in(&team.world, &team.bob).await;
    let shown = browser
        .get(&team.world, &format!("/ui/inbox/{}", team.thread))
        .await;
    assert_eq!(shown.status, StatusCode::OK, "{}", shown.text);
    assert!(shown.text.contains("The totals are off."), "{}", shown.text);
    let unread = r#"People<span class="k">1</span>"#;
    assert!(shown.text.contains(unread), "{}", shown.text);
    assert!(!shown.text.contains("/ui/inbox/read"), "{}", shown.text);
    let board = browser
        .script(&team.world, Method::GET, "/ui/api/kanban", None)
        .await;
    assert_eq!(board.status, StatusCode::OK, "{}", board.body);
    assert_eq!(board.body["writable"], false);
    assert_eq!(team.stored().await, before);

    let out = browser
        .post(&team.world, "/ui/logout", &[("csrf", &browser.token)])
        .await;
    assert_eq!(out.status, StatusCode::SEE_OTHER, "{}", out.text);
    assert_eq!(out.set_cookie(SESSION_COOKIE).as_deref(), Some(""));
    let after = browser.get(&team.world, "/ui/").await;
    assert_eq!(after.status, StatusCode::UNAUTHORIZED, "{}", after.text);
}

/// The notice a page of a moved project carries: the sentence, and the link it ends with.
const MOVED_SENTENCE: &str = "Here it can only be read.";

/// Where a page's script finds the form of a new item.
const NEW_ITEM: &str = r#"data-new-item="/ui/kanban?new=1""#;

#[tokio::test]
async fn a_screen_of_a_moved_project_says_so_links_to_where_it_moved_and_offers_no_new_item() {
    let team = team().await;
    let browser = sign_in(&team.world, &team.bob).await;
    let screens = ["/ui/".to_owned(), format!("/ui/inbox/{}", team.thread)];

    for path in &screens {
        let page = browser.get(&team.world, path).await;
        assert_eq!(page.status, StatusCode::OK, "{}", page.text);
        assert!(page.text.contains("Signed in as bob"), "{path}");
        assert!(!page.text.contains("This project moved"), "{path}");
        assert!(!page.text.contains("Open it there"), "{path}");
        assert!(page.text.contains(NEW_ITEM), "{path}: {}", page.text);
    }

    team.move_away(None).await;
    for path in &screens {
        let page = browser.get(&team.world, path).await;
        assert_eq!(page.status, StatusCode::OK, "{}", page.text);
        assert!(
            page.text.contains(&format!(
                "This project moved to another server. {MOVED_SENTENCE}"
            )),
            "{path}: {}",
            page.text
        );
        assert!(!page.text.contains("Open it there"), "{path}");
        assert!(!page.text.contains(NEW_ITEM), "{path}: {}", page.text);
    }

    team.move_away(Some("https://yw.example.com:8443")).await;
    for path in &screens {
        let page = browser.get(&team.world, path).await;
        assert_eq!(page.status, StatusCode::OK, "{}", page.text);
        assert!(
            page.text.contains(&format!(
                "This project moved to https://yw.example.com:8443. {MOVED_SENTENCE}"
            )),
            "{path}: {}",
            page.text
        );
        assert!(
            page.text.contains(
                r#"href="https://yw.example.com:8443" rel="noopener noreferrer">Open it there</a>"#
            ),
            "{path}: {}",
            page.text
        );
    }
}

#[tokio::test]
async fn what_i_am_names_where_a_moved_project_went_and_when_it_was_marked() {
    let team = team().await;
    let served = team.world.get(&team.bob, "/v1/me").await;
    assert_eq!(served.status, StatusCode::OK, "{}", served.body);
    assert_eq!(served.body["project"]["slug"], "acme");
    assert!(
        served.body["project"].get("moved").is_none(),
        "{}",
        served.body
    );

    team.move_away(None).await;
    let moved = team.world.get(&team.bob, "/v1/me").await;
    assert_eq!(
        moved.body["project"]["moved"],
        json!({"at": "1970-01-01T00:00:00Z"})
    );

    team.move_away(Some("https://yw.example.com")).await;
    let moved = team.world.get(&team.bob, "/v1/me").await;
    assert_eq!(
        moved.body["project"]["moved"],
        json!({"at": "1970-01-01T00:00:00Z", "to": "https://yw.example.com"})
    );
}
