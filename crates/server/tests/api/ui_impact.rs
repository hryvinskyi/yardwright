//! What the window of an item reads of the code that its branch affects, through the real router and out
//! of graphs that were published by requests.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use yw_domain::member::Role;
use yw_server::code_graphs::GraphLimits;

use crate::publisher::{CONSUMER, LIBRARY, Machine, Publisher, consumer, library, revision};
use crate::support::{Answer, Person, World, assert_error, two_repositories};
use crate::ui_support::{Browser, sign_in};

/// The project `acme` with the repositories `api` and `web`, which keeps graphs of code.
struct Team {
    world: World,
    alice: Person,
    bob: Person,
}

impl Team {
    async fn new() -> Self {
        Self::of(World::new().await.keeping_graphs(GraphLimits::default())).await
    }

    async fn of(world: World) -> Self {
        let alice = world.project("acme", "alice").await;
        world.settings(&alice, two_repositories()).await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        Self { world, alice, bob }
    }

    fn publisher(&self) -> Publisher<'_> {
        Publisher {
            world: &self.world,
            who: &self.alice,
        }
    }

    /// An item that `who` claims with this branch of `api`.
    async fn claims(&self, who: &Person, branch: &str) -> u64 {
        let session = self.world.session(who, branch).await;
        let item = self.world.item(who, None, "Work on the totals").await;
        let claim = json!({"session_id": session, "branches": {"api": branch}});
        let claimed = format!("/v1/items/{item}/claim");
        let claimed = self.world.post(who, &claimed, claim).await;
        assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.body);
        item
    }

    /// An item that `who` claims with this branch of `api`, on which this path is changed.
    async fn works_on(&self, who: &Person, branch: &str, path: &str) -> u64 {
        let item = self.claims(who, branch).await;
        let footprint = json!({
            "repo": "api", "branch": branch, "base": "main", "base_sha": "a".repeat(40),
            "base_at": "2026-03-01T00:00:00Z", "paths": [path],
        });
        let told = format!("/v1/items/{item}/footprint");
        // An integration measures it, or an admin; no member reports a branch of their own.
        let told = self.world.put(&self.alice, &told, footprint).await;
        assert_eq!(told.body["stored"], true, "{}", told.body);
        item
    }

    async fn asks(&self, browser: &Browser, item: u64, query: &str) -> Answer {
        let path = format!("/ui/api/kanban/items/{item}/impact{query}");
        browser.script(&self.world, Method::GET, &path, None).await
    }

    /// What the window of an item is told of its branches.
    async fn told(&self, browser: &Browser, item: u64, query: &str) -> Value {
        let answer = self.asks(browser, item, query).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        answer.body
    }
}

/// A graph of `api` with this definition of `total`, which `bill` uses.
fn totals(digit: char, total: &str) -> Machine {
    let bill = ("src/bill.rs", "fn bill { src/total#total }");
    Machine::reads(digit, &[bill, ("src/total.rs", total)])
}

/// The forge's page of the first line of a file of `api` at a commit.
fn page(digit: char, path: &str) -> String {
    page_of("api", digit, path)
}

fn page_of(repository: &str, digit: char, path: &str) -> String {
    let commit = revision(digit);
    format!("https://github.com/acme/{repository}/blob/{commit}/{path}#L1")
}

#[tokio::test]
async fn a_window_shows_whom_a_branch_affects_at_the_revision_that_its_reader_picks() {
    let team = Team::new().await;
    let publisher = team.publisher();
    let main = totals('a', "fn total { 1 }");
    publisher.publish(&main, None).await.pointer();
    let (older, newer) = (totals('e', "fn total { 2 }"), totals('f', "fn total { 1 }"));
    let first = publisher
        .publish_branch(&older, "totals", revision('a'))
        .await;
    publisher
        .move_branch(&newer, "totals", revision('a'), Some(first))
        .await;
    let item = team.works_on(&team.alice, "totals", "src/total.rs").await;
    let user = team.works_on(&team.bob, "bills", "src/bill.rs").await;
    let browser = sign_in(&team.world, &team.bob).await;

    let newest = team.told(&browser, item, "").await;
    let branch = &newest["told"]["branches"][0];
    assert_eq!(
        branch["revisions"],
        json!([
            {"revision": revision('f'), "base": revision('a'), "current": true},
            {"revision": revision('e'), "base": revision('a'), "current": false},
        ])
    );
    let compared = &branch["told"]["compared"];
    assert_eq!(compared["revision"], json!(revision('f')));
    assert_eq!(compared["changes"], json!([]), "{compared}");

    let asked = format!("?revision={},{}", revision('e'), revision('9'));
    let picked = team.told(&browser, item, &asked).await;
    assert_eq!(picked["told"]["gone"], json!([revision('9')]));
    let compared = &picked["told"]["branches"][0]["told"]["compared"];
    assert_eq!(compared["revision"], json!(revision('e')));
    let changed = &compared["changes"][0];
    assert_eq!(
        (&changed["name"], &changed["spot"]["link"]["href"]),
        (&json!("total"), &json!(page('e', "src/total.rs"))),
        "{compared}"
    );
    // Whoever uses it is read in the state before the change, and the forge is asked for that one.
    let used = &compared["uses"][0];
    let from = usize::try_from(used["from"].as_u64().unwrap()).unwrap();
    let user_of = &compared["definitions"][from];
    assert_eq!(
        (&user_of["name"], &used["confidence"], &used["side"]),
        (&json!("bill"), &json!("proven"), &json!("before")),
        "{compared}"
    );
    assert_eq!(
        used["spot"]["link"]["href"],
        json!(page('a', "src/bill.rs"))
    );
    let other = &compared["others"]["items"][0];
    assert_eq!(
        (&other["item"]["label"], &other["shared"]),
        (
            &json!(format!("#{user}")),
            &json!([{"ground": "consumer", "path": "src/bill.rs"}])
        )
    );
}

#[tokio::test]
async fn a_use_in_another_repository_is_shown_to_whoever_reads_it_and_to_nobody_else() {
    let team = Team::new().await;
    let mut settings = two_repositories();
    settings["repos"][1]["code"] = json!({"readers": ["alice"]});
    team.world.settings(&team.alice, settings).await;
    let publisher = team.publisher();
    let main = library('a', "1.2.0", &LIBRARY);
    publisher.publish(&main, None).await.pointer();
    let user = consumer('c', &CONSUMER);
    publisher.publish(&user, None).await.pointer();
    let changed = [("src/lib.rs", "fn post { src/lib#own 2 }\nfn own")];
    let changed = library('e', "1.2.0", &changed);
    publisher
        .publish_branch(&changed, "posts", revision('a'))
        .await;
    let item = team.works_on(&team.alice, "posts", "src/lib.rs").await;

    let alice = sign_in(&team.world, &team.alice).await;
    let told = team.told(&alice, item, "").await;
    let compared = &told["told"]["branches"][0]["told"]["compared"];
    assert_eq!(compared["repositories"], json!(["api", "web"]));
    assert_eq!(compared["restricted"], json!(false));
    let uses = compared["uses"].as_array().unwrap();
    let used = uses.iter().find(|one| one["spot"]["repository"] == "web");
    let used = used.unwrap_or_else(|| panic!("no use in web: {compared}"));
    // `api` is compared at two commits, and `web` was read at a third one.
    let there = json!({"href": page_of("web", 'c', "src/app.rs"), "outside": true});
    assert_eq!(
        (&used["spot"]["link"], &used["confidence"]),
        (&there, &json!("proven"))
    );

    let bob = sign_in(&team.world, &team.bob).await;
    let told = team.told(&bob, item, "").await;
    let compared = &told["told"]["branches"][0]["told"]["compared"];
    assert_eq!(compared["changes"][0]["name"], json!("post"));
    assert_eq!(compared["repositories"], json!(["api"]));
    assert_eq!(compared["restricted"], json!(true));
    assert_eq!(compared["uses"], json!([]));
    assert_eq!(compared["gaps_left_out"], json!(0));
    let said = told.to_string();
    assert!(!said.contains("web") && !said.contains("\"ask\""), "{said}");
}

#[tokio::test]
async fn a_branch_that_cannot_be_compared_is_shown_with_the_command_that_publishes_it() {
    let team = Team::new().await;
    let publisher = team.publisher();
    let main = totals('a', "fn total { 1 }");
    publisher.publish(&main, None).await.pointer();
    let item = team.works_on(&team.alice, "totals", "src/total.rs").await;
    let browser = sign_in(&team.world, &team.alice).await;
    let command = "yw code publish --target totals";

    let told = team.told(&browser, item, "").await;
    let state = &told["told"]["branches"][0]["told"];
    assert_eq!(*state, json!({"unpublished": {"command": command}}));

    let after = totals('e', "fn total { 2 }");
    publisher
        .publish_branch(&after, "totals", revision('9'))
        .await;
    let told = team.told(&browser, item, "").await;
    let state = &told["told"]["branches"][0]["told"];
    assert_eq!(
        *state,
        json!({"no_base": {
            "revision": revision('e'), "base": revision('9'), "command": command,
        }})
    );
}

#[tokio::test]
async fn a_window_says_nothing_of_the_default_branch_whether_it_is_published_or_not() {
    let team = Team::new().await;
    let publisher = team.publisher();
    let item = team.claims(&team.alice, "main").await;
    let browser = sign_in(&team.world, &team.alice).await;
    let other = totals('e', "fn total { 2 }");
    publisher
        .publish_branch(&other, "totals", revision('a'))
        .await;
    let unpublished = team.told(&browser, item, "").await;
    let main = totals('a', "fn total { 1 }");
    publisher.publish(&main, None).await.pointer();
    let published = team.told(&browser, item, "").await;
    assert_eq!([unpublished, published], [json!("none"), json!("none")]);
}

#[tokio::test]
async fn a_window_says_nothing_of_code_that_its_reader_may_not_read_or_that_nobody_works_on() {
    let team = Team::new().await;
    let main = totals('a', "fn total { 1 }");
    team.publisher().publish(&main, None).await.pointer();
    let claimed = team.works_on(&team.alice, "totals", "src/total.rs").await;
    let free = team.world.item(&team.alice, None, "Nobody's work").await;
    let (alice, bob) = (
        sign_in(&team.world, &team.alice).await,
        sign_in(&team.world, &team.bob).await,
    );
    assert!(team.told(&bob, claimed, "").await["told"].is_object());
    assert_eq!(team.told(&bob, free, "").await, json!("none"));

    let mut closed = two_repositories();
    closed["repos"][0]["code"] = json!({"readers": ["alice"]});
    team.world.settings(&team.alice, closed).await;
    assert!(team.told(&alice, claimed, "").await["told"].is_object());
    assert_eq!(team.told(&bob, claimed, "").await, json!("none"));

    let unknown = team.asks(&alice, 999, "").await;
    assert_error(&unknown, StatusCode::NOT_FOUND, "not_found");
    let unread = team.asks(&alice, claimed, "?revision=main").await;
    assert_error(&unread, StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
}

#[tokio::test]
async fn a_window_has_no_code_to_show_on_a_server_that_keeps_none() {
    let team = Team::of(World::new().await).await;
    let item = team.works_on(&team.alice, "totals", "src/total.rs").await;
    let browser = sign_in(&team.world, &team.alice).await;
    assert_eq!(team.told(&browser, item, "").await, json!("none"));
}
