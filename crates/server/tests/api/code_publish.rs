//! Publishing graphs of code through the router, over the database and a second file for the graphs.

use std::fs;
use std::time::Duration;

use axum::http::{StatusCode, header};
use serde_json::{Value, json};

use yw_app::ports::Meaning;
use yw_code_model::digest::Digest;
use yw_code_model::publication::{MOST_PACK_BYTES, MOST_SENT_BYTES, PackKind, Pointer};
use yw_domain::member::Role;
use yw_server::code_graphs::{CodeGraphs, GraphLimits, run_checks};

use crate::publisher::{Machine, Publisher, gzip, main_branch, revision};
use crate::support::{Answer, Person, START, World, assert_error, two_repositories};

/// A world that keeps graphs, with a project of the repositories `api` and `web` and its admin.
async fn team() -> (World, Person) {
    let world = World::new().await.keeping_graphs(GraphLimits::default());
    let alice = world.project("acme", "alice").await;
    world.settings(&alice, two_repositories()).await;
    (world, alice)
}

/// What the catalogue says to somebody of the repository `api`.
async fn api(world: &World, who: &Person) -> Value {
    let told = world.get(who, "/v1/code").await;
    assert_eq!(told.status, StatusCode::OK, "{}", told.body);
    let repositories = told.body["repositories"].as_array().unwrap();
    let api = repositories.iter().find(|one| one["repository"] == "api");
    api.unwrap_or_else(|| panic!("{}", told.body)).clone()
}

fn count(value: &Value) -> usize {
    value.as_array().map_or(0, Vec::len)
}

/// The path of the snapshot that the last generation of `main` is read by.
async fn last_snapshot(world: &World, who: &Person) -> String {
    let main = &api(world, who).await["targets"][0];
    let snapshot = main["generations"][0]["snapshot"].as_str().unwrap();
    format!("/v1/code/api/snapshots/{snapshot}")
}

#[tokio::test]
async fn only_the_facts_that_the_server_does_not_have_are_sent() {
    let (world, alice) = team().await;
    let publisher = Publisher {
        world: &world,
        who: &alice,
    };
    let machine = Machine::reads('a', &[]);
    let first = publisher.publish(&machine, None).await;
    assert_eq!(first.asked, 3);

    let again = publisher.publish(&machine, Some(first.pointer())).await;
    assert_eq!(again.asked, 0);
    assert_eq!(again.answer.body["was_there"], true);
    assert_eq!(again.pointer(), first.pointer());
    let main = &api(&world, &alice).await["targets"][0];
    assert_eq!(count(&main["generations"]), 1, "{main}");

    let changed = Machine::reads('b', &[("src/cart.rs", "fn pay")]);
    let third = publisher.publish(&changed, Some(first.pointer())).await;
    assert_eq!(third.asked, 1);
    assert_eq!(third.pointer().revision, revision('b'));
    let main = &api(&world, &alice).await["targets"][0];
    assert_eq!(count(&main["generations"]), 2, "{main}");
}

#[tokio::test]
async fn a_publication_that_broke_off_goes_on_after_the_server_was_started_again() {
    let (world, alice) = team().await;
    let publisher = Publisher {
        world: &world,
        who: &alice,
    };
    let old = publisher.publish(&Machine::reads('a', &[]), None).await;
    let old = old.pointer();
    world.fakes.clock.advance(time::Duration::hours(1));
    let changed = [("src/cart.rs", "fn pay"), ("src/total.rs", "fn sum")];
    let machine = Machine::reads('b', &changed);
    let new = machine.announces(main_branch(), Some(old.clone()));
    let publication = publisher.announce(new.clone()).await;
    let promised = machine.promised();
    assert!(!publisher.send(&publication, &promised[0]).await);
    let missing = publisher.missing(&publication).await;
    assert_eq!(missing.len(), 2);
    for pack in machine.facts(&missing[..1]) {
        publisher.send(&publication, &pack).await;
    }

    let world = world.keeping_graphs(GraphLimits::default());
    let publisher = Publisher {
        world: &world,
        who: &alice,
    };
    let told = api(&world, &alice).await;
    assert_eq!(count(&told["publications"]), 1, "{told}");
    let main = &told["targets"][0];
    let standing: Pointer = serde_json::from_value(main["pointer"].clone()).unwrap();
    assert_eq!(standing, old);
    assert_eq!(main["moves"][0]["at"], START.unix_timestamp(), "{main}");
    let snapshot = last_snapshot(&world, &alice).await;
    let manifest = world.get(&alice, &snapshot).await;
    assert_eq!(manifest.status, StatusCode::OK, "{}", manifest.body);

    assert_eq!(publisher.announce(new).await, publication);
    let was_there = publisher.send(&publication, &promised[0]).await;
    assert!(was_there, "it arrived before the server was stopped");
    for pack in &promised[1..] {
        publisher.send(&publication, pack).await;
    }
    let left = publisher.missing(&publication).await;
    assert_eq!(left, missing[1..]);
    for pack in machine.facts(&left) {
        publisher.send(&publication, &pack).await;
    }
    let published = publisher.finish(&publication).await;
    assert_eq!(published.body["pointer"]["revision"], json!(revision('b')));
}

#[tokio::test]
async fn a_check_that_takes_long_is_told_as_under_way_and_ends_after_a_restart_by_itself() {
    let (world, alice) = team().await;
    let publisher = Publisher {
        world: &world,
        who: &alice,
    };
    // Every look at the clock takes longer than one piece of a check may.
    world.fakes.clock.run_by(time::Duration::seconds(3));
    let begun = publisher.publish(&Machine::reads('a', &[]), None).await;
    assert_eq!(begun.answer.status, StatusCode::ACCEPTED);
    assert_eq!(begun.answer.body, json!({"state": "checking"}));
    world.fakes.clock.run_by(time::Duration::ZERO);

    let world = world.keeping_graphs(GraphLimits::default());
    let CodeGraphs::On(graphs) = &world.graphs else {
        panic!("the graphs are kept");
    };
    run_checks(graphs.clone(), Duration::ZERO, world.shutdown.signal()).await;
    let main = &api(&world, &alice).await["targets"][0];
    assert_eq!(main["pointer"]["generation"], 1, "{main}");
}

#[tokio::test]
async fn a_pack_is_taken_only_as_one_short_gzip_member_of_what_its_digest_names() {
    let (world, alice) = team().await;
    let publisher = Publisher {
        world: &world,
        who: &alice,
    };
    let machine = Machine::reads('a', &[]);
    let new = machine.announces(main_branch(), None);
    let publication = publisher.announce(new).await;
    let pack = &machine.promised()[0];
    let text = pack.encode().unwrap().into_bytes();
    let digest = Digest::of(&text);

    let bomb = vec![b' '; MOST_PACK_BYTES + 1];
    let two = [gzip(&text), gzip(b"")].concat();
    let invalid = (StatusCode::UNPROCESSABLE_ENTITY, "invalid_pack");
    let too_large = (StatusCode::PAYLOAD_TOO_LARGE, "pack_too_large");
    for (named, sent, (status, code)) in [
        (Digest::of(&bomb), gzip(&bomb), too_large),
        (digest, vec![0; MOST_SENT_BYTES + 1], too_large),
        (digest, two, invalid),
        (Digest::of(b"another"), gzip(&text), invalid),
    ] {
        let refused = publisher.put(&publication, &named, sent).await;
        assert_error(&refused, status, code);
    }
    let was_there = publisher.send(&publication, pack).await;
    assert!(!was_there, "nothing was kept of what was refused");
}

#[tokio::test]
async fn a_member_without_a_claim_of_the_branch_does_not_publish_it() {
    let (world, alice) = team().await;
    let bob = world.member(&alice, "bob", Role::Member).await;
    let new = Machine::reads('a', &[]).announces(main_branch(), None);
    let refused = world.post(&bob, "/v1/code/api/publications", new).await;
    assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");
}

fn same(one: &Answer, other: &Answer) {
    assert_eq!((one.status, &one.body), (other.status, &other.body));
}

#[tokio::test]
async fn nothing_tells_a_closed_repository_from_one_that_is_not_there() {
    let (world, alice) = team().await;
    let bob = world.member(&alice, "bob", Role::Member).await;
    let publisher = Publisher {
        world: &world,
        who: &alice,
    };
    publisher.publish(&Machine::reads('a', &[]), None).await;
    let snapshot = last_snapshot(&world, &alice).await;
    assert_eq!(world.get(&bob, &snapshot).await.status, StatusCode::OK);

    let mut settings = two_repositories();
    settings["repos"][0]["code"] = json!({"readers": ["alice"]});
    world.settings(&alice, settings).await;
    let closed = world.get(&bob, &snapshot).await;
    assert_error(&closed, StatusCode::NOT_FOUND, "not_found");
    for other in ["none", "Not_a_name"] {
        let path = snapshot.replacen("/api/", &format!("/{other}/"), 1);
        same(&closed, &world.get(&bob, &path).await);
    }
}

#[tokio::test]
async fn a_repository_of_the_same_name_in_another_project_has_its_own_graphs() {
    let (world, alice) = team().await;
    let publisher = Publisher {
        world: &world,
        who: &alice,
    };
    publisher.publish(&Machine::reads('a', &[]), None).await;
    let snapshot = last_snapshot(&world, &alice).await;

    let carol = world.project("gadgets", "carol").await;
    world.settings(&carol, two_repositories()).await;
    assert_eq!(count(&api(&world, &carol).await["targets"]), 0);
    let theirs = world.get(&carol, &snapshot).await;
    assert_error(&theirs, StatusCode::GONE, "view_expired");
}

#[tokio::test]
async fn a_snapshot_is_given_out_as_it_was_sent() {
    let (world, alice) = team().await;
    let publisher = Publisher {
        world: &world,
        who: &alice,
    };
    let machine = Machine::reads('a', &[]);
    publisher.publish(&machine, None).await;
    let snapshot = last_snapshot(&world, &alice).await;

    let manifest = world.get(&alice, &snapshot).await;
    let packs = &manifest.body["packs"];
    assert_eq!(
        packs["files"],
        json!(machine.manifest().packs[&PackKind::Files])
    );
    for kind in [PackKind::Files, PackKind::Facts] {
        let sent = machine.packs_of(kind);
        assert!(!sent.is_empty());
        assert_eq!(publisher.restore(&snapshot, kind).await, sent);
    }
}

#[tokio::test]
async fn a_target_goes_back_only_from_where_the_caller_saw_it() {
    let (world, alice) = team().await;
    let publisher = Publisher {
        world: &world,
        who: &alice,
    };
    let first = publisher.publish(&Machine::reads('a', &[]), None).await;
    let first = first.pointer();
    let second = Machine::reads('b', &[]);
    let second = publisher.publish(&second, Some(first.clone())).await;
    let second = second.pointer();
    let back = async |expected: &Pointer| {
        let body = json!({"target": main_branch(), "expected": expected, "to": 1});
        world.post(&alice, "/v1/code/api/targets/back", body).await
    };

    let refused = back(&first).await;
    assert_error(&refused, StatusCode::CONFLICT, "target_moved");
    assert_eq!(refused.body["error"]["details"]["now"], json!(second));
    let went = back(&second).await;
    assert_eq!(went.status, StatusCode::OK, "{}", went.body);
    let main = &api(&world, &alice).await["targets"][0];
    assert_eq!(main["pointer"], went.body);
    assert_eq!(main["pointer"]["revision"], json!(revision('a')));
}

#[tokio::test]
async fn a_publication_that_was_given_up_takes_nothing_more() {
    let (world, alice) = team().await;
    let publisher = Publisher {
        world: &world,
        who: &alice,
    };
    let machine = Machine::reads('a', &[]);
    let new = machine.announces(main_branch(), None);
    let publication = publisher.announce(new).await;
    let given_up = world.delete(&alice, &publication).await;
    assert_eq!(given_up.status, StatusCode::OK, "{}", given_up.body);
    let text = machine.promised()[0].encode().unwrap();
    let sent = gzip(text.as_bytes());
    let digest = Digest::of(text.as_bytes());
    let refused = publisher.put(&publication, &digest, sent).await;
    assert_error(&refused, StatusCode::CONFLICT, "publication_state");
}

#[tokio::test]
async fn texts_are_not_asked_for_while_the_settings_keep_none() {
    let (world, alice) = team().await;
    let publisher = Publisher {
        world: &world,
        who: &alice,
    };
    let new = Machine::reads('a', &[]).announces(main_branch(), None);
    let publication = publisher.announce(new).await;
    let path = format!("{publication}/missing?kind=texts");
    let refused = world.get(&alice, &path).await;
    assert_error(&refused, StatusCode::CONFLICT, "texts_off");
}

#[tokio::test]
async fn a_server_that_has_no_room_for_a_question_says_when_to_ask_again() {
    let world = World::new().await.keeping_graphs(GraphLimits {
        reads: 0,
        patience: Duration::ZERO,
        ..GraphLimits::default()
    });
    let alice = world.project("acme", "alice").await;
    let refused = world.get(&alice, "/v1/code").await;
    assert_error(&refused, StatusCode::TOO_MANY_REQUESTS, "code_graph_busy");
    let wait = refused.headers[header::RETRY_AFTER].to_str().unwrap();
    assert!(wait.parse::<u64>().unwrap() > 0);
}

#[tokio::test]
async fn a_server_without_graphs_serves_everything_else() {
    let off = World::new().await;
    let damaged = World::new().await;
    fs::write(damaged.path("code.db"), "no database".repeat(1000)).unwrap();
    let damaged = damaged.keeping_graphs(GraphLimits::default());
    for (world, told) in [(off, "YW_CODE_DATABASE"), (damaged, "log")] {
        let alice = world.project("acme", "alice").await;
        let refused = world.get(&alice, "/v1/code").await;
        let status = StatusCode::SERVICE_UNAVAILABLE;
        assert_error(&refused, status, "code_graph_unavailable");
        let sentence = refused.body["error"]["message"].as_str().unwrap();
        assert!(sentence.contains(told), "{sentence}");
        assert!(!sentence.contains("code.db"), "{sentence}");
        assert_eq!(world.get(&alice, "/v1/items").await.status, StatusCode::OK);
    }
}

#[tokio::test]
async fn a_file_of_graphs_is_kept_by_one_server_at_a_time() {
    let (world, _) = team().await;
    let deps = world.fakes.dependencies();
    let file = world.path("code.db");
    let limits = GraphLimits::default();
    let second = CodeGraphs::open(&deps, &file, limits, Meaning::Off);
    assert!(matches!(second, CodeGraphs::Unusable));
    drop(world.graphs);
    drop(world.router);
    let after = CodeGraphs::open(&deps, &file, limits, Meaning::Off);
    assert!(matches!(after, CodeGraphs::On(_)));
}
