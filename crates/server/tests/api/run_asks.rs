//! What a member asks of the machine of a run: in the browser (`/ui/api/runs/{run}/asks`), given to the
//! checkout that listens there (`/v1/run-listeners`) and answered by it (`/v1/runs/{run}/asks/{ask}`).

use std::fs;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use yw_app::use_cases::ExportProject;
use yw_domain::member::Role;
use yw_domain::project::ProjectSlug;
use yw_store_sqlite::SqliteArchives;

use crate::support::{Answer, Person, World, assert_error};
use crate::ui_support::{Browser, sign_in};

const LISTENER: &str = "/v1/run-listeners/0123456789abcdef0123456789abcdef";
const MACHINE: &str = "00000000000000000000000000000a11";
const RUN: &str = "r-0123456789ab";
/// The key of a run that nobody reported.
const UNREPORTED: &str = "r-ba9876543210";
const ASKS: &str = "/ui/api/runs/r-0123456789ab/asks";

/// Alice, whose machine listens and works on a run, with a browser.
struct Desk {
    world: World,
    alice: Person,
    browser: Browser,
    /// What her run works on.
    item: u64,
}

impl Desk {
    async fn new() -> Self {
        let world = World::new().await;
        let alice = world.project("acme", "alice").await;
        let browser = sign_in(&world, &alice).await;
        let item = world.item(&alice, None, "Round the bill").await;
        let desk = Self {
            world,
            alice,
            browser,
            item,
        };
        desk.reports(1, "checking").await;
        desk.listens().await;
        desk
    }

    /// The machine of alice reports for the `seq`th time where her run stands.
    async fn reports(&self, seq: u64, state: &str) {
        let report = json!({
            "seq": seq, "items": [{"item": self.item}], "state": state, "round": 1,
            "machine": {"id": MACHINE, "host": "alice-mac"},
        });
        let path = format!("/v1/runs/{RUN}");
        let kept = self.world.put(&self.alice, &path, report).await;
        assert_eq!(kept.status, StatusCode::OK, "{}", kept.body);
    }

    /// What the machine of alice is asked of her runs, once its `yw` is one that names files and does
    /// what else an older one does not.
    async fn names_files(&self) -> Value {
        self.hears(true).await["asks"].clone()
    }

    /// What alice's machine is asked of her runs.
    async fn listens(&self) -> Value {
        self.hears(false).await["asks"].clone()
    }

    /// Everything that alice's machine is told.
    async fn hears(&self, names_files: bool) -> Value {
        let mut listening = json!({
            "machine": {"id": MACHINE, "host": "alice-mac"},
            "repository": "web", "room": 2, "resting": [],
        });
        if names_files {
            listening["names_files"] = json!(true);
            listening["begins_from"] = json!(true);
        }
        let told = self.world.put(&self.alice, LISTENER, listening).await;
        assert_eq!(told.status, StatusCode::OK, "{}", told.body);
        told.body
    }

    async fn asks(&self, browser: &Browser, body: Value) -> Answer {
        browser
            .script(&self.world, Method::POST, ASKS, Some(body))
            .await
    }

    async fn reads(&self, ask: &Value) -> Answer {
        let path = format!("{ASKS}/{ask}");
        self.browser
            .script(&self.world, Method::GET, &path, None)
            .await
    }

    async fn answers(&self, ask: &Value, body: Value) -> Answer {
        let path = format!("/v1/runs/{RUN}/asks/{ask}");
        self.world.put(&self.alice, &path, body).await
    }
}

fn outputs() -> Value {
    json!([{
        "number": 3, "program": "tests", "stage": "checking", "round": 1, "stream": "all",
        "size": 262_144, "is_kept": true, "began_at": "2026-03-02T09:00:00Z",
        "ended_at": "2026-03-02T09:00:09Z", "end": "failed",
    }])
}

#[tokio::test]
async fn an_output_asked_for_in_the_browser_comes_back_from_the_machine_that_has_it() {
    let desk = Desk::new().await;
    let part = json!({"number": 3, "place": {"before": 262_144}});
    let outputs_and_part = json!({"want": "outputs", "part": part});
    let asked = desk.asks(&desk.browser, outputs_and_part).await;
    assert_eq!(asked.status, StatusCode::CREATED, "{}", asked.body);
    let ask = &asked.body["ask"];
    let given = json!([{"id": ask, "run": RUN, "want": "outputs", "part": part}]);
    assert_eq!(desk.listens().await, given);
    assert_eq!(desk.reads(ask).await.body, json!({"answer": null}));

    // The most there is of one part, in signs that take six times as much on the way.
    let text = "\u{1b}".repeat(262_144);
    let answer = json!({
        "outputs": outputs(),
        "part": {"number": 3, "from": 0, "to": 262_144, "text": text},
    });
    let taken = desk.answers(ask, answer.clone()).await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    let read = desk.reads(ask).await;
    assert_eq!(read.status, StatusCode::OK);
    assert!(read.body == json!({ "answer": answer }), "another answer");
    assert_eq!(desk.listens().await, json!([]));
}

#[tokio::test]
async fn a_tree_asked_for_in_the_browser_is_told_there_with_its_place_on_the_machine() {
    let desk = Desk::new().await;
    for want in ["trees", "open_tree", "close_tree"] {
        let asked = desk.asks(&desk.browser, json!({ "want": want })).await;
        let ask = &asked.body["ask"];
        assert_eq!(
            desk.listens().await,
            json!([{"id": ask, "run": RUN, "want": want}])
        );
        let trees = json!({
            "own": null,
            "opened": {
                "standing": "open", "path": "/home/alice/widgets-runs/r-0123456789ab-open",
                "at": "a".repeat(40), "is_ready": false, "holds_changes": true,
                "why": "What prepares it failed: install.",
            },
        });
        let answer = json!({ "trees": trees });
        let taken = desk.answers(ask, answer.clone()).await;
        assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
        assert_eq!(desk.reads(ask).await.body, json!({ "answer": answer }));
    }
}

#[tokio::test]
async fn an_ask_and_an_answer_that_break_a_rule_are_refused_naming_the_field() {
    let desk = Desk::new().await;
    let asks = async |ask: Value| desk.asks(&desk.browser, ask).await;
    let first = json!({"number": 1, "place": "end"});
    for (ask, field) in [
        (json!({}), "want"),
        (json!({"want": "/etc/hosts"}), "want"),
        (
            json!({"want": "outputs", "part": {"number": 0, "place": "end"}}),
            "part",
        ),
        (
            json!({"want": "outputs", "part": {"number": 1, "place": "/etc"}}),
            "part",
        ),
        (json!({"want": "open_tree", "part": first}), "part"),
        (json!({"want": "files", "sought": ""}), "sought"),
        (json!({"want": "outputs", "sought": "ask"}), "sought"),
        (
            json!({"want": "delete_work", "loses": "all of it"}),
            "loses",
        ),
        (json!({"want": "trees", "loses": "c".repeat(40)}), "loses"),
    ] {
        assert_field(&asks(ask).await, field);
    }
    let path = asks(json!({"want": "open_tree", "path": "/etc"})).await;
    assert_error(&path, StatusCode::BAD_REQUEST, "invalid_json");

    let ask = asks(json!({"want": "outputs"})).await.body["ask"].clone();
    let list = |list: Value| desk.answers(&ask, json!({ "outputs": list }));
    assert_field(&list(Value::Null).await, "outputs");
    let twice = [outputs()[0].clone(), outputs()[0].clone()];
    assert_field(&list(json!(twice)).await, "outputs");
    let longer = json!({"number": 3, "from": 0, "to": 1, "text": "more than a byte"});
    let answer = json!({"outputs": outputs(), "part": longer});
    assert_field(&desk.answers(&ask, answer).await, "part");
    let nowhere = json!({"own": "widgets-runs/r-1", "opened": {"standing": "none", "why": null}});
    let answer = json!({ "trees": nowhere });
    assert_field(&desk.answers(&ask, answer).await, "trees");
    let answer = json!({"files": {"names": ["src/a.rs", "../x"], "whole": true}});
    assert_field(&desk.answers(&ask, answer).await, "files");
    for (field, answer) in [
        (
            "conflicts",
            json!({"standing": "in_files", "files": {"names": ["../x"], "whole": true}}),
        ),
        ("deletion", json!({"standing": "gone"})),
    ] {
        let mut body = json!({});
        body[field] = answer;
        assert_field(&desk.answers(&ask, body).await, field);
    }
    assert_eq!(desk.reads(&ask).await.body, json!({"answer": null}));

    let nobody = desk.answers(&json!(7), json!({"outputs": []})).await;
    assert_error(&nobody, StatusCode::NOT_FOUND, "not_found");
}

#[tokio::test]
async fn another_member_is_told_that_there_is_no_such_run() {
    let desk = Desk::new().await;
    let bob = desk.world.member(&desk.alice, "bob", Role::Admin).await;
    let browser = sign_in(&desk.world, &bob).await;
    desk.names_files().await;
    for want in ["outputs", "files"] {
        let ask = json!({ "want": want });
        let hers = desk.asks(&browser, ask.clone()).await;
        assert_error(&hers, StatusCode::NOT_FOUND, "not_found");
        let nobodys = ASKS.replace(RUN, UNREPORTED);
        let nobodys = browser.script(&desk.world, Method::POST, &nobodys, Some(ask));
        let nobodys = nobodys.await;
        assert_eq!(nobodys.status, hers.status);
        let said = nobodys.body.to_string().replace(UNREPORTED, RUN);
        assert_eq!(hers.body.to_string(), said);
    }
    assert_eq!(desk.names_files().await, json!([]));
}

#[tokio::test]
async fn the_files_of_a_run_are_named_by_a_machine_whose_yw_can_and_an_older_one_is_not_asked() {
    let desk = Desk::new().await;
    let files = json!({"want": "files", "sought": "ask"});
    let older = desk.asks(&desk.browser, files.clone()).await;
    assert_error(&older, StatusCode::CONFLICT, "files_unsupported");

    desk.names_files().await;
    let asked = desk.asks(&desk.browser, files).await;
    assert_eq!(asked.status, StatusCode::CREATED, "{}", asked.body);
    let ask = &asked.body["ask"];
    let given = json!([{"id": ask, "run": RUN, "want": "files", "sought": "ask"}]);
    assert_eq!(desk.names_files().await, given);
    let answer = json!({"files": {"names": ["src/task.rs", "docs/a mask.md"], "whole": false}});
    let taken = desk.answers(ask, answer.clone()).await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    assert_eq!(desk.reads(ask).await.body, json!({ "answer": answer }));
}

#[tokio::test]
async fn what_conflicts_and_what_became_of_the_work_of_a_run_come_back_from_its_machine() {
    let desk = Desk::new().await;
    desk.names_files().await;
    let deletes = json!({"want": "delete_work", "loses": "c".repeat(40)});
    let refused = desk.asks(&desk.browser, deletes.clone()).await;
    assert_error(&refused, StatusCode::CONFLICT, "run_not_over");
    desk.reports(2, "stopped").await;
    let only_here = json!({
        "standing": "only_here", "tip": "c".repeat(40), "more": 0,
        "commits": [{"commit": "c".repeat(40), "title": "Round the bill"}],
    });
    for (want, answer) in [
        (
            json!({"want": "conflicts"}),
            json!({"conflicts": {
                "standing": "in_files", "files": {"names": ["src/bill.rs"], "whole": true},
            }}),
        ),
        (deletes, json!({ "deletion": only_here })),
    ] {
        let asked = desk.asks(&desk.browser, want.clone()).await;
        assert_eq!(asked.status, StatusCode::CREATED, "{}", asked.body);
        let ask = &asked.body["ask"];
        let mut given = want;
        given["id"] = ask.clone();
        given["run"] = json!(RUN);
        assert_eq!(desk.names_files().await, json!([given]));
        let taken = desk.answers(ask, answer.clone()).await;
        assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
        assert_eq!(desk.reads(ask).await.body, json!({ "answer": answer }));
    }
}

#[tokio::test]
async fn a_token_asks_a_machine_for_nothing() {
    let desk = Desk::new().await;
    let nowhere = desk.world.get(&desk.alice, "/v1/nothing").await;
    for path in [format!("/v1/runs/{RUN}/asks"), format!("{LISTENER}/asks")] {
        let asked = desk
            .world
            .post(&desk.alice, &path, json!({"want": "files"}));
        let asked = asked.await;
        assert_eq!(asked.status, StatusCode::NOT_FOUND, "{path}");
        assert_eq!(asked.body, nowhere.body, "{path}");
    }
}

#[tokio::test]
async fn the_names_of_files_a_machine_told_are_in_neither_the_database_nor_an_export() {
    let desk = Desk::new().await;
    desk.names_files().await;
    let files = |name: &str| json!({"files": {"names": [name], "whole": true}});
    let want = json!({"want": "files", "sought": "sought-by-alice"});

    let of_the_run = files("src/told-of-the-run.rs");
    let asked = desk.asks(&desk.browser, want.clone()).await;
    let taken = desk.answers(&asked.body["ask"], of_the_run.clone()).await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    let read = desk.reads(&asked.body["ask"]).await;
    assert_eq!(read.body, json!({ "answer": of_the_run }));

    let of_the_checkout = json!({ "answer": files("src/told-of-the-checkout.rs") });
    let asks = format!("{LISTENER}/asks").replace("/v1/", "/ui/api/");
    let browser = async |method, path: &str, body| {
        let script = desk.browser.script(&desk.world, method, path, body);
        script.await.body
    };
    let ask = browser(Method::POST, &asks, Some(want)).await["ask"].clone();
    let answers = format!("{LISTENER}/asks/{ask}");
    let taken = desk
        .world
        .put(&desk.alice, &answers, of_the_checkout.clone());
    assert_eq!(taken.await.status, StatusCode::OK);
    let read = browser(Method::GET, &format!("{asks}/{ask}"), None).await;
    assert_eq!(read, of_the_checkout);

    let world = &desk.world;
    let (database, exported) = (world.path("yw.db"), world.path("acme.yw"));
    let mut stored = fs::read(&database).unwrap();
    stored.extend(fs::read(world.path("yw.db-wal")).unwrap());
    let archives = Arc::new(SqliteArchives::new(&database));
    ExportProject::new(world.store.clone(), world.fakes.clock.clone(), archives)
        .execute(&ProjectSlug::parse("acme").unwrap(), &exported, None)
        .await
        .unwrap();
    for (place, bytes) in [
        ("database", stored),
        ("export", fs::read(exported).unwrap()),
    ] {
        let holds = |text: &str| {
            bytes
                .windows(text.len())
                .any(|part| part == text.as_bytes())
        };
        assert!(holds("Round the bill"), "{place}");
        for unheld in ["told-of-the-run", "told-of-the-checkout", "sought-by-alice"] {
            assert!(!holds(unheld), "{unheld} is in the {place}");
        }
    }
}

fn assert_field(refused: &Answer, field: &str) {
    assert_error(refused, StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
    assert_eq!(refused.body["error"]["details"]["field"], field);
}
