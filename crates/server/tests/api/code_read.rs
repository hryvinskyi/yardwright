//! Questions to published graphs through the router, over the database and a second file for the graphs.

use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};

use yw_code_model::digest::Digest;
use yw_code_model::names::{Directory, Ecosystem, RelativePath};
use yw_code_model::packages::{Dependency, Package, SourceRoot};
use yw_domain::member::Role;
use yw_server::code_graphs::{CodeGraphs, GraphLimits, run_graph_sweep};
use yw_server::percent::query_value;
use yw_server::stream::Shutdown;

use crate::captured::Captured;
use crate::publisher::{FILES, Machine, Publisher, revision};
use crate::support::{Answer, PEER, Person, World, assert_error, two_repositories};

/// The code of the package `far`, which is `api`.
const LIBRARY: [(&str, &str); 1] = [("src/lib.rs", "fn post { src/lib#own }\nfn own")];

/// The code of `web`, which is built from `far`.
const CONSUMER: [(&str, &str); 1] = [("src/app.rs", "fn ask { far::post }")];

/// The question who uses `post`, in every repository that the caller reads.
const USERS: &str = "/v1/code/api/explore?query=post&across=all";

fn a_package(name: &str) -> Package {
    Package {
        name: name.to_owned(),
        version: None,
        ecosystem: Ecosystem::cargo(),
        directory: Directory::default(),
        manifest: RelativePath::parse("manifest").unwrap(),
        roots: Vec::new(),
        dependencies: Vec::new(),
        features: Default::default(),
    }
}

/// The graph of `api` as this version of `far`.
fn library(digit: char, version: &str) -> Machine {
    let root = SourceRoot {
        directory: Directory::of(RelativePath::parse("src/lib").unwrap()),
        prefix: vec!["far".to_owned()],
        each_file_alone: false,
        test: false,
    };
    let far = Package {
        version: Some(version.to_owned()),
        roots: vec![root],
        ..a_package("far")
    };
    Machine::reads_of("api", digit, &LIBRARY, vec![far])
}

/// The graph of `web` with these files, whose lock file holds `far` 1.2.0.
fn consumer(digit: char, files: &[(&str, &str)]) -> Machine {
    let far = Dependency {
        name: "far".to_owned(),
        imported_as: Vec::new(),
        requirement: Some("^1".to_owned()),
        locked: vec!["1.2.0".to_owned()],
        local: None,
        development: false,
        site: None,
        manifest: RelativePath::parse("manifest").unwrap(),
    };
    let app = Package {
        dependencies: vec![far],
        ..a_package("app")
    };
    Machine::reads_of("web", digit, files, vec![app])
}

/// The graph of `api` with this definition of `total`, which two others use.
fn totals(digit: char, total: &str) -> Machine {
    let files = [
        ("src/bill.rs", "fn bill { src/total#total }"),
        ("src/cart.rs", "fn checkout { src/total#total }"),
        ("src/total.rs", total),
    ];
    Machine::reads(digit, &files)
}

/// The project `acme` with the repositories `api` and `web`, its admin alice and its member bob.
struct Team {
    world: World,
    alice: Person,
    bob: Person,
}

impl Team {
    async fn new() -> Self {
        let world = World::new().await.keeping_graphs(GraphLimits::default());
        let alice = world.project("acme", "alice").await;
        world.settings(&alice, two_repositories()).await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        Self { world, alice, bob }
    }

    /// Stores what the settings say of the graphs of a repository, and nothing of the other one.
    async fn settings(&self, repository: usize, code: Value) {
        let mut settings = two_repositories();
        settings["repos"][repository]["code"] = code;
        self.world.settings(&self.alice, settings).await;
    }

    fn publisher(&self) -> Publisher<'_> {
        Publisher {
            world: &self.world,
            who: &self.alice,
        }
    }

    /// Publishes a library and what is built from it.
    async fn publish_both(&self) {
        let publisher = self.publisher();
        for machine in [library('a', "1.2.0"), consumer('c', &CONSUMER)] {
            publisher.publish(&machine, None).await.pointer();
        }
    }

    /// The answer to somebody who says that they have the answer of this tag.
    async fn ask_again(&self, who: &Person, path: &str, tag: &str) -> Answer {
        let request = Request::builder()
            .uri(path)
            .header(header::AUTHORIZATION, format!("Bearer {}", who.token))
            .header(header::IF_NONE_MATCH, tag)
            .body(Body::empty())
            .unwrap();
        self.world.send(request, PEER).await
    }

    async fn ask(&self, who: &Person, path: &str) -> Answer {
        let answer = self.world.get(who, path).await;
        assert_eq!(answer.status, StatusCode::OK, "{path}: {}", answer.body);
        answer
    }

    /// A claim of a new item with this branch of `api`, which changes this path.
    async fn works_on(&self, who: &Person, branch: &str, path: &str) -> u64 {
        let session = self.world.session(who, branch).await;
        let item = self.world.item(who, None, "Work on the totals").await;
        let claim = json!({"session_id": session, "branches": {"api": branch}});
        let claimed = format!("/v1/items/{item}/claim");
        let claimed = self.world.post(who, &claimed, claim).await;
        assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.body);
        let footprint = json!({
            "repo": "api", "branch": branch, "base": "main", "base_sha": "a".repeat(40),
            "base_at": "2026-03-01T00:00:00Z", "paths": [path],
        });
        let told = format!("/v1/items/{item}/footprint");
        let told = self.world.put(&self.alice, &told, footprint).await;
        assert_eq!(told.body["stored"], true, "{}", told.body);
        item
    }
}

fn tag(answer: &Answer) -> &str {
    answer.headers[header::ETAG].to_str().unwrap()
}

/// The definitions of an answer, each behind its repository.
fn definitions(answer: &Answer) -> Vec<String> {
    let nodes = &answer.body["answer"]["result"]["nodes"];
    let nodes = nodes.as_array().unwrap_or_else(|| panic!("{nodes}"));
    let mut names: Vec<String> = nodes
        .iter()
        .map(|node| {
            let address = &node["address"];
            let of = |key: &str| address[key].as_str().unwrap();
            format!("{} {}", of("repository"), of("qualified"))
        })
        .collect();
    names.sort();
    names
}

/// The one link that begins in `web`.
fn use_of_the_library(answer: &Answer) -> &Value {
    let links = answer.body["answer"]["result"]["links"].as_array().unwrap();
    let mut links = links
        .iter()
        .filter(|link| link["from"].as_str().unwrap().starts_with("web:"));
    let found = links.next().unwrap_or_else(|| panic!("{}", answer.body));
    assert!(links.next().is_none(), "{}", answer.body);
    found
}

#[tokio::test]
async fn a_user_in_a_closed_repository_leaves_no_trace_but_that_something_is_closed() {
    let team = Team::new().await;
    team.settings(1, json!({"readers": ["alice"]})).await;
    team.publish_both().await;
    let whole = team.ask(&team.alice, USERS).await;
    assert_eq!(definitions(&whole), ["api own", "api post", "web ask"]);
    assert_eq!(whole.body["answer"]["restricted"], false);

    let less = team.ask(&team.bob, USERS).await;
    assert_eq!(definitions(&less), ["api own", "api post"]);
    let links = less.body["answer"]["result"]["links"].as_array().unwrap();
    assert_eq!(links.len(), 1, "{}", less.body);
    let told = less.body.to_string();
    for word in ["web", "app", "ask"] {
        assert!(!told.contains(word), "{word}: {told}");
    }
    assert_eq!(less.body["answer"]["restricted"], true);

    let here = team.ask(&team.alice, "/v1/code/api/explore?query=post");
    assert_eq!(definitions(&here.await), ["api own", "api post"]);
}

#[tokio::test]
async fn a_right_that_was_withdrawn_counts_for_the_next_request_whatever_the_caller_holds() {
    let team = Team::new().await;
    team.publish_both().await;
    let bob = &team.bob;
    let before = team.ask(bob, USERS).await;
    assert_eq!(definitions(&before), ["api own", "api post", "web ask"]);
    let part = team.ask(bob, &format!("{USERS}&limit=1")).await;
    let more = part.body["answer"]["more"].as_str().unwrap();
    let going_on = format!("{USERS}&limit=1&continue={more}");
    assert_eq!(
        team.world.get(bob, &going_on).await.status,
        StatusCode::OK,
        "the answer goes on while nothing has changed"
    );

    team.settings(1, json!({"readers": ["alice"]})).await;
    let after = team.ask_again(bob, USERS, tag(&before)).await;
    assert_eq!(after.status, StatusCode::OK, "{}", after.body);
    assert_eq!(definitions(&after), ["api own", "api post"]);
    let going_on = team.world.get(bob, &going_on).await;
    assert_error(&going_on, StatusCode::CONFLICT, "scope_changed");
    let catalogue = team.ask(bob, "/v1/code").await;
    let listed = catalogue.body["repositories"].as_array().unwrap();
    let listed: Vec<&Value> = listed.iter().map(|one| &one["repository"]).collect();
    assert_eq!(listed, ["api"]);

    let removed = team
        .world
        .delete(&team.alice, "/v1/admin/members/bob")
        .await;
    assert!(removed.status.is_success(), "{}", removed.body);
    let gone = team.ask_again(bob, USERS, tag(&after)).await;
    assert_error(&gone, StatusCode::UNAUTHORIZED, "unauthorized");
}

#[tokio::test]
async fn a_closed_repository_answers_every_question_as_one_that_is_not_there() {
    let team = Team::new().await;
    team.settings(1, json!({"readers": ["alice"]})).await;
    team.publish_both().await;
    for question in [
        "explore?query=ask",
        "impact?branch=main",
        "type?at=src/app.rs:1:4",
    ] {
        let path = format!("/v1/code/web/{question}");
        let known = team.ask(&team.alice, &path).await;
        let closed = team.ask_again(&team.bob, &path, tag(&known)).await;
        assert_error(&closed, StatusCode::NOT_FOUND, "not_found");
        let nowhere = format!("/v1/code/attic/{question}");
        let nowhere = team.ask_again(&team.bob, &nowhere, tag(&known)).await;
        assert_eq!(
            (closed.status, &closed.headers, &closed.body),
            (nowhere.status, &nowhere.headers, &nowhere.body),
            "{question}"
        );
    }
}

#[tokio::test]
async fn a_use_of_a_library_is_proven_for_the_version_it_locks_and_possible_for_another() {
    let team = Team::new().await;
    let publisher = team.publisher();
    let main = publisher.publish(&library('a', "1.2.0"), None).await;
    publisher
        .publish_branch(&library('b', "2.0.0"), "next", revision('a'))
        .await;
    let newest = library('e', "3.0.0");
    publisher.publish(&newest, Some(main.pointer())).await;
    let main = publisher.publish(&consumer('c', &CONSUMER), None).await;
    let idle = consumer('d', &[("src/app.rs", "fn rest")]);
    publisher.publish(&idle, Some(main.pointer())).await;

    // The newest state of `web` uses nothing, and that of `api` has a third version.
    let users = |at: &str| {
        let consumer = revision('c');
        format!("/v1/code/api/explore?query=post&across=web@{consumer}&{at}")
    };
    let locked = users(&format!("revision={}", revision('a')));
    let locked = team.ask(&team.bob, &locked).await;
    let proven = use_of_the_library(&locked);
    assert_eq!(
        (&proven["relation"], &proven["confidence"]),
        (&json!("calls"), &json!("proven"))
    );
    let versions = &proven["evidence"][0];
    assert_eq!(
        (&versions["locked"], &versions["provided"]),
        (&json!(["1.2.0"]), &json!("1.2.0")),
        "{versions}"
    );

    let other = team.ask(&team.bob, &users("branch=next")).await;
    let possible = use_of_the_library(&other);
    assert_eq!(
        (&possible["relation"], &possible["confidence"]),
        (&json!("may_call"), &json!("possible"))
    );
    let gaps = other.body["answer"]["gaps"].to_string();
    assert!(gaps.contains("1.2.0") && gaps.contains("2.0.0"), "{gaps}");
}

#[tokio::test]
async fn whoever_works_on_a_user_of_what_a_branch_changes_is_named_and_so_is_one_who_comes_later() {
    let team = Team::new().await;
    let publisher = team.publisher();
    let before = totals('a', "fn total { 1 }");
    publisher.publish(&before, None).await.pointer();
    let after = totals('f', "fn total { 2 }");
    let left = revision('a');
    publisher.publish_branch(&after, "totals", left).await;
    team.works_on(&team.alice, "totals", "src/total.rs").await;
    let carts = team.works_on(&team.bob, "carts", "src/cart.rs").await;

    let path = "/v1/code/api/impact?branch=totals";
    let first = team.ask(&team.alice, path).await;
    let a_place = |item: u64, branch: &str, ground: &str, path: &str| {
        json!({
            "item": item, "branch": branch, "repository": "api",
            "shared": [{"ground": ground, "path": path}], "more_shared": 0,
        })
    };
    let user = a_place(carts, "carts", "consumer", "api:src/cart.rs");
    assert_eq!(
        first.body["related"],
        json!({"items": [user], "left_out": 0, "not_compared": 0})
    );

    let sums = team.works_on(&team.bob, "sums", "src/total.rs").await;
    let second = team.ask_again(&team.alice, path, tag(&first)).await;
    assert_eq!(second.status, StatusCode::OK, "{}", second.body);
    let changes_it_too = a_place(sums, "sums", "declaration", "api:src/total.rs");
    assert_eq!(
        second.body["related"]["items"],
        json!([user, changes_it_too])
    );

    let chosen = format!("{path}&base={}", revision('9'));
    let chosen = team.ask(&team.alice, &chosen).await;
    assert_eq!(chosen.body["before"]["state"], "missing");
    assert_eq!(chosen.body["before"]["revision"], json!(revision('9')));
}

#[tokio::test]
async fn a_text_is_shown_only_while_the_settings_say_so_although_it_was_published() {
    let team = Team::new().await;
    team.settings(0, json!({"texts": true})).await;
    let machine = Machine::reads('a', &[]).with_texts_of(&FILES);
    team.publisher().publish(&machine, None).await.pointer();
    let path = "/v1/code/api/explore?query=total";
    let first = team.ask(&team.bob, path).await;
    let shown = &first.body["answer"]["result"]["fragments"][0];
    assert_eq!(shown["text"], "fn total", "{}", first.body);
    assert_eq!(shown["origin"], "archive");

    team.settings(0, json!({"texts": false})).await;
    let second = team.ask_again(&team.bob, path, tag(&first)).await;
    assert_eq!(second.status, StatusCode::OK, "{}", second.body);
    let hidden = &second.body["answer"]["result"]["fragments"][0];
    assert_eq!(hidden["address"], shown["address"]);
    assert_eq!(hidden["origin"], "none");
    assert!(!second.body.to_string().contains("fn total"));
}

#[tokio::test]
async fn an_answer_whose_snapshot_was_swept_cannot_be_gone_on_with() {
    let team = Team::new().await;
    team.settings(0, json!({"keep": 1})).await;
    let publisher = team.publisher();
    let old = publisher
        .publish(&totals('a', "fn total { 1 }"), None)
        .await;
    let path = "/v1/code/api/explore?query=total&limit=1";
    let first = team.ask(&team.bob, path).await;
    let more = first.body["answer"]["more"].as_str().unwrap();
    let new = totals('b', "fn total { 2 }");
    publisher.publish(&new, Some(old.pointer())).await.pointer();
    team.world.fakes.clock.advance(time::Duration::minutes(16));
    let CodeGraphs::On(graphs) = &team.world.graphs else {
        panic!("the graphs are not kept");
    };
    let stopped = Shutdown::new();
    stopped.stop();
    run_graph_sweep(graphs.clone(), Duration::from_secs(60), stopped.signal()).await;

    let expired = format!("{path}&continue={more}");
    let expired = team.world.get(&team.bob, &expired).await;
    assert_error(&expired, StatusCode::GONE, "view_expired");
}

#[tokio::test]
async fn an_answer_is_sent_again_only_when_it_is_another_one() {
    let team = Team::new().await;
    let publisher = team.publisher();
    let old = publisher
        .publish(&totals('a', "fn total { 1 }"), None)
        .await;
    let path = "/v1/code/api/explore?query=total&limit=1";
    let request = Request::builder()
        .uri(path)
        .header(header::AUTHORIZATION, format!("Bearer {}", team.bob.token))
        .body(Body::empty())
        .unwrap();
    let answer = team.world.open(request).await;
    assert_eq!(answer.headers()[header::CACHE_CONTROL], "private, no-cache");
    assert_eq!(answer.headers()[header::CONTENT_TYPE], "application/json");
    let held = answer.headers()[header::ETAG].clone();
    let held = held.to_str().unwrap();
    let sent = answer.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(held, format!("\"{}\"", Digest::of(&sent)));
    let part: Value = serde_json::from_slice(&sent).unwrap();
    assert!(part["answer"]["more"].is_string(), "{part}");

    let same = team.ask_again(&team.bob, path, held).await;
    assert_eq!(
        (same.status, &same.body),
        (StatusCode::NOT_MODIFIED, &Value::Null)
    );
    assert_eq!(same.headers[header::CACHE_CONTROL], "private, no-cache");
    assert_eq!(tag(&same), held);

    let new = totals('b', "fn total { 2 }");
    publisher.publish(&new, Some(old.pointer())).await.pointer();
    let other = team.ask_again(&team.bob, path, held).await;
    assert_eq!(other.status, StatusCode::OK, "{}", other.body);
    assert_ne!(tag(&other), held);
}

#[tokio::test]
async fn a_question_that_cannot_be_read_is_refused_with_the_name_of_its_field() {
    let team = Team::new().await;
    let known = revision('c');
    for (question, field) in [
        ("explore", "query"),
        ("explore?query=post&branch=no..name", "branch"),
        ("explore?query=post&revision=main", "revision"),
        (
            &format!("explore?query=post&branch=main&revision={known}"),
            "revision",
        ),
        ("explore?query=post&depth=two", "depth"),
        ("explore?query=post&limit=-1", "limit"),
        ("explore?query=post&across=web", "across"),
        ("explore?query=post&across=web@main", "across"),
        (
            &format!("explore?query=post&across=web@{known},web@{known}"),
            "across",
        ),
        ("impact", "branch"),
        ("impact?branch=main&base=main", "base"),
        ("type", "at"),
        ("type?at=src/total.rs:4", "at"),
        ("type?at=src/total.rs:0:1", "at"),
        ("type?at=/etc/total.rs:1:1", "at"),
    ] {
        let path = format!("/v1/code/api/{question}");
        let refused = team.world.get(&team.bob, &path).await;
        assert_error(
            &refused,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
        );
        let named = &refused.body["error"]["details"]["field"];
        assert_eq!(named, field, "{question}: {}", refused.body);
    }
}

#[tokio::test]
async fn no_word_of_a_question_reaches_the_log_or_a_refusal() {
    let captured = Captured::default();
    let _log = captured.listen();
    let team = Team::new().await;
    captured.begin();
    let publisher = team.publisher();
    publisher.publish(&library('a', "1.2.0"), None).await;
    let word = "madeUpSecret";
    let long = query_value(&format!("{word} é").repeat(200));
    for (question, status) in [
        (format!("query={word}"), StatusCode::OK),
        (format!("query={long}"), StatusCode::UNPROCESSABLE_ENTITY),
        (
            format!("query={word}&continue={word}"),
            StatusCode::BAD_REQUEST,
        ),
        (
            format!("query=post&depth={word}"),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            format!("query=post&across={word}"),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            format!("query={word}&query={word}"),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let path = format!("/v1/code/api/explore?{question}");
        let answer = team.world.get(&team.bob, &path).await;
        let told = answer.body.to_string();
        assert!(!told.contains(word), "{told}");
        assert_eq!(answer.status, status, "{told}");
    }
    let log = captured.text();
    assert!(log.contains("finished processing request"), "{log}");
    assert!(!log.contains(word), "{log}");
}
