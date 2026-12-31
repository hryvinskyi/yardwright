//! A server that is not there, is too slow, refuses the token, or answers something that is not
//! yw.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use serde_json::json;

use yw_client::api::{
    ChangeNoteRequest, CreateOutcome, EditRequest, HistoryEvent, HoldRecorded, HoldRequest,
    HoldUntil, ItemFile, ItemFilter, ItemsQuery, LeadRequest, NewFile, NewItem, NewProject,
    NoteRequest, PageRequest, PostMessage, Recipients, SaveLabelRequest, StartThread,
    UnlinkRequest,
};
use yw_client::server_url::ServerUrl;
use yw_client::token::Token;
use yw_client::{Client, ClientError, ClientOptions};
use yw_domain::ids::{EventId, FileId, ItemId, NoteId, ProposalId};
use yw_domain::item::{ExternalRef, LinkKind, Reaction, SendingKey};
use yw_domain::label::{LabelFilter, LabelName};
use yw_domain::message::Importance;
use yw_domain::proposal::{CandidateStart, Hand, ProposalWords, PublicationFact, WayDigest};
use yw_domain::session::HostName;
use yw_fake_endpoints::{FakeHttp, HttpAnswer};

use crate::support::{World, client, run};

#[test]
fn nothing_listening_is_a_network_failure() {
    let url = yw_test_server::unreachable().unwrap();
    let error = run(client(&url, "yw_token").me()).unwrap_err();
    // A closed port refuses at once on Unix; on Windows the connect retries until it times out.
    assert!(
        matches!(
            error,
            ClientError::Network { .. } | ClientError::Timeout { .. }
        ),
        "{error:?}"
    );
    assert!(error.is_unavailable());
    assert!(error.to_string().contains(&url), "{error}");
}

#[test]
fn a_server_that_never_answers_times_out_within_the_limit() {
    let url = yw_test_server::silent().unwrap();
    let options = ClientOptions {
        timeout: Duration::from_millis(300),
        ..ClientOptions::default()
    };
    let slow = Client::new(
        ServerUrl::parse(&url).unwrap(),
        Token::parse("yw_token").unwrap(),
        options,
    )
    .unwrap();
    let started = Instant::now();
    let error = run(slow.me()).unwrap_err();
    assert!(matches!(error, ClientError::Timeout { .. }), "{error:?}");
    assert!(error.is_unavailable());
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn a_challenge_page_is_unexpected_and_never_shown() {
    let url = yw_test_server::fixed_answer(
        403,
        "text/html; charset=UTF-8",
        "<!DOCTYPE html><title>Attention Required</title>",
    )
    .unwrap();
    let error = run(client(&url, "yw_token").me()).unwrap_err();
    assert!(
        matches!(error, ClientError::Unexpected { status: 403, .. }),
        "{error:?}"
    );
    assert!(error.is_unavailable());
    assert!(!error.to_string().contains("Attention"));
}

#[test]
fn a_proxy_error_in_json_of_another_shape_is_unexpected() {
    let url = yw_test_server::fixed_answer(502, "application/json", r#"{"message":"bad gateway"}"#)
        .unwrap();
    let error = run(client(&url, "yw_token").me()).unwrap_err();
    assert!(matches!(error, ClientError::Unexpected { status: 502, .. }));
}

#[test]
fn an_unknown_token_is_unauthorized_with_the_servers_sentence() {
    let world = World::new();
    let error =
        run(client(&world.server.url(), "yw_unknown_token_of_nobody_here").me()).unwrap_err();
    let ClientError::Unauthorized { message } = &error else {
        panic!("{error:?}");
    };
    assert!(message.ends_with('.'), "{message}");
    assert!(!error.is_unavailable());
}

fn person_client(url: &str, token: &str) -> Client {
    Client::new(
        ServerUrl::parse(url).unwrap(),
        Token::parse(token).unwrap(),
        ClientOptions::for_person(),
    )
    .unwrap()
}

#[test]
fn a_persons_read_is_sent_once_more_when_its_connection_is_reset() {
    let world = World::new();
    let resetting = yw_test_server::resetting_first_connection(&world.server.url()).unwrap();
    let me = run(person_client(&resetting, &world.bob.token).me()).unwrap();
    assert_eq!(me.member.handle.as_str(), "bob");
    assert_eq!(world.server.requests_to("/v1/me"), 1);
}

#[test]
fn without_a_persons_options_a_reset_connection_is_not_tried_again() {
    let world = World::new();
    let resetting = yw_test_server::resetting_first_connection(&world.server.url()).unwrap();
    let error = run(client(&resetting, &world.bob.token).me()).unwrap_err();
    assert!(matches!(error, ClientError::Network { .. }), "{error:?}");
    assert!(error.is_unavailable());
    assert_eq!(world.server.requests_to("/v1/me"), 0);
}

#[test]
fn what_a_repeat_would_find_there_already_is_not_sent_again_after_a_reset() {
    let world = World::new();
    let person = || {
        let resetting = yw_test_server::resetting_first_connection(&world.server.url()).unwrap();
        person_client(&resetting, &world.bob.token)
    };
    let named = NewItem::new(
        Some(ExternalRef::parse("gh:acme/api#4").unwrap()),
        "Rounding".parse().unwrap(),
    );
    let error = run(person().create_item(&named)).unwrap_err();
    assert!(
        matches!(error, ClientError::Network { .. }),
        "it would be answered as one that already existed: {error:?}"
    );
    assert_eq!(world.server.requests_to("/v1/items"), 0);

    let dependency = HoldRequest {
        until: HoldUntil::UntilItem {
            item: ItemId(2),
            reaches: "done".to_owned(),
        },
        text: "After the sort".to_owned(),
        key: None,
    };
    let error = run(person().hold(ItemId(1), &dependency)).unwrap_err();
    assert!(
        matches!(error, ClientError::Network { .. }),
        "it would be answered as a dependency that changed nothing: {error:?}"
    );
    assert_eq!(world.server.requests_to("/v1/items/1/holds"), 0);
}

#[test]
fn a_project_whose_answer_was_lost_is_made_once_and_the_token_that_came_signs_in() {
    let world = World::new();
    let losing = yw_test_server::losing_first_answer(&world.server.url()).unwrap();
    let new = |key: u8| NewProject {
        slug: "globex".parse().unwrap(),
        name: None,
        colour: None,
        key: Token::from_random([key; 32]),
    };
    run(async {
        let alice = person_client(&losing, &world.alice.token);
        let made = alice.make_project(&new(1)).await.unwrap();
        let there = client(&world.server.url(), made.token.expose());
        assert_eq!(there.me().await.unwrap().project.slug.as_str(), "globex");
        assert_eq!(world.server.requests_to("/v1/projects"), 2);
        let another = alice.make_project(&new(2)).await.unwrap_err();
        assert_eq!(another.code(), "project_exists");
    });
}

#[test]
fn a_page_in_place_of_the_table_of_a_projects_items_is_no_table() {
    let page = HttpAnswer::new(200, "<p>Sign in to the network first.</p>");
    let server = FakeHttp::start(page).unwrap();
    let error = run(client(&server.url(), "yw_token").items_table()).unwrap_err();
    assert!(
        matches!(error, ClientError::Unexpected { status: 200, .. }),
        "{error:?}"
    );
}

#[test]
fn what_a_person_makes_is_sent_again_when_its_answer_is_lost_and_made_once() {
    let world = World::new();
    let bob = world.client(&world.bob);
    // A person whose first sending reaches the server and whose first answer is lost.
    let person = || {
        let losing = yw_test_server::losing_first_answer(&world.server.url()).unwrap();
        person_client(&losing, &world.bob.token)
    };
    run(async {
        let new = NewItem::new(None, "Rounding".parse().unwrap());
        let made = person().create_item(&new).await.unwrap();
        assert!(made.created, "this call created it");
        assert!(matches!(made.outcome, None | Some(CreateOutcome::Created)));
        assert_eq!(bob.items(&ItemFilter::default()).await.unwrap().len(), 1);
        let item = made.item.id;

        let note = NoteRequest {
            text: "Half even.".to_owned(),
            publish: false,
            files: Vec::new(),
            key: None,
        };
        assert!(!person().note(item, &note).await.unwrap().existing);
        let hold = HoldRequest {
            until: HoldUntil::NeedsPerson {},
            text: "Finance decides".to_owned(),
            key: None,
        };
        let held = person().hold(item, &hold).await.unwrap();
        assert!(matches!(
            held,
            HoldRecorded::Hold {
                existing: false,
                ..
            }
        ));
        let context = bob.item(item).await.unwrap().context.unwrap();
        assert_eq!((context.notes.len(), context.holds.len()), (1, 1));

        let start = StartThread {
            subject: "Refunds".parse().unwrap(),
            to: Recipients::Project,
            item: None,
            label: "laptop/cli".parse().unwrap(),
            body: "Half up?".parse().unwrap(),
            importance: Importance::Normal,
            ack_required: false,
        };
        let thread = person().start_thread(&start).await.unwrap().thread.id;
        assert_eq!(bob.threads(None).await.unwrap().threads.len(), 1);
        let reply = PostMessage {
            label: "laptop/cli".parse().unwrap(),
            body: "Half even.".parse().unwrap(),
            importance: Importance::Normal,
            ack_required: false,
        };
        person().post_message(thread, &reply).await.unwrap();
        assert_eq!(bob.thread(thread).await.unwrap().messages.len(), 2);
    });
    let sent = |path: &str| world.server.requests_to(path);
    assert_eq!(
        (sent("/v1/items"), sent("/v1/threads")),
        (3, 3),
        "two made, one read"
    );
}

#[test]
fn a_server_that_does_not_look_at_keys_is_sent_what_a_person_makes_once() {
    let older = FakeHttp::start(HttpAnswer::new(200, r#"{"server":"0.9.0"}"#)).unwrap();
    let resetting = yw_test_server::resetting_first_connection(&older.url()).unwrap();
    let new = NewItem::new(None, "Rounding".parse().unwrap());
    let error = run(person_client(&resetting, "yw_token").create_item(&new)).unwrap_err();
    assert!(matches!(error, ClientError::Network { .. }), "{error:?}");
    assert_eq!(
        older.requests().len(),
        1,
        "it was asked for its version alone"
    );
}

#[test]
fn a_server_that_refuses_a_key_is_sent_the_same_without_one() {
    let refusing = FakeHttp::start(HttpAnswer::new(500, "")).unwrap();
    refusing.then_answer(HttpAnswer::new(
        422,
        r#"{"error":{"code":"invalid_json","message":"unknown field `key`"}}"#,
    ));
    let new = NewItem::new(None, "Rounding".parse().unwrap());
    let _ = run(person_client(&refusing.url(), "yw_token").create_item(&new));
    let named: Vec<bool> = refusing
        .requests()
        .iter()
        .map(|request| String::from_utf8_lossy(&request.body).contains("\"key\""))
        .collect();
    assert_eq!(named, [true, false]);
}

#[test]
fn a_person_waits_out_an_answer_slower_than_the_default_limit() {
    let world = World::new();
    world.server.delay_answers(Duration::from_secs(6));
    let started = Instant::now();
    let me = run(person_client(&world.server.url(), &world.bob.token).me()).unwrap();
    assert_eq!(me.member.handle.as_str(), "bob");
    assert!(started.elapsed() >= Duration::from_secs(6));

    let started = Instant::now();
    let error = run(world.client(&world.bob).me()).unwrap_err();
    assert!(matches!(error, ClientError::Timeout { .. }), "{error:?}");
    let waited = started.elapsed();
    assert!(
        waited < Duration::from_secs(6),
        "the default limit of five seconds holds: {waited:?}"
    );
}

fn narrowed_areas(world: &World, client: &Client) -> Result<usize, ClientError> {
    use yw_client::api::{ClaimRequest, NarrowRequest};

    let bob = world.client(&world.bob);
    run(async {
        let item = bob
            .create_item(&NewItem::new(None, "Billing".parse().unwrap()))
            .await
            .unwrap()
            .item
            .id;
        let session = crate::support::session(&bob, "desk/cli").await.session_id;
        bob.claim(
            item,
            &ClaimRequest {
                branches: BTreeMap::new(),
                session_id: session,
                areas: vec!["billing".to_owned()],
                wide: None,
                kind: None,
            },
        )
        .await
        .unwrap();
        client
            .narrow(
                item,
                &NarrowRequest {
                    areas: vec!["billing".to_owned()],
                },
            )
            .await
            .map(|narrowed| narrowed.areas.len())
    })
}

#[test]
fn a_reset_under_a_change_is_reported_as_the_failure_it_is_and_never_sent_again() {
    let world = World::new();
    let resetting = yw_test_server::resetting_first_connection(&world.server.url()).unwrap();
    let error = narrowed_areas(&world, &person_client(&resetting, &world.bob.token)).unwrap_err();
    assert!(
        matches!(error, ClientError::Network { .. }),
        "a lost answer is a failure, not an answer that nothing changed: {error:?}"
    );
    assert!(
        !world
            .server
            .request_paths()
            .iter()
            .any(|path| path.ends_with("/claim/narrow")),
        "{:?}",
        world.server.request_paths()
    );
}

#[test]
fn a_change_a_busy_store_refused_is_sent_once_more_when_its_repeat_changes_nothing() {
    let busy = HttpAnswer::new(
        503,
        r#"{"error":{"code":"store_busy","message":"Try again."}}"#,
    );
    let read = BTreeSet::from([EventId(7)]);

    let server = FakeHttp::start(HttpAnswer::new(200, "{}")).unwrap();
    server.then_answer(busy.clone());
    run(person_client(&server.url(), "yw_token").read_news(&read)).unwrap();
    assert_eq!(server.requests().len(), 2);

    let server = FakeHttp::start(busy).unwrap();
    let person = person_client(&server.url(), "yw_token");
    let error = run(person.read_news(&read)).unwrap_err();
    assert_eq!(error.code(), "store_busy");
    assert_eq!(
        server.requests().len(),
        2,
        "sent once more, not until it works"
    );

    let error = run(person.publish(ItemId(7))).unwrap_err();
    assert_eq!(error.code(), "store_busy");
    assert_eq!(server.requests().len(), 3, "any other change is sent once");
}

// Only Linux keeps a connection unopened while the queue it waits in is full: it drops the
// connection's first packet, so the client waits out its connect limit. macOS and Windows refuse
// the connection at once, which is no connect timeout.
#[cfg(target_os = "linux")]
#[test]
fn a_change_whose_connection_never_opened_is_sent_once_more() {
    let world = World::new();
    let unopened =
        yw_test_server::unopened_for(&world.server.url(), Duration::from_secs(3)).unwrap();
    let options = ClientOptions {
        connect_timeout: Duration::from_millis(2500),
        ..ClientOptions::for_person()
    };
    let client = Client::new(
        ServerUrl::parse(&unopened).unwrap(),
        Token::parse(&world.bob.token).unwrap(),
        options,
    )
    .unwrap();
    assert_eq!(narrowed_areas(&world, &client).unwrap(), 1);
    let narrows = world
        .server
        .request_paths()
        .iter()
        .filter(|path| path.ends_with("/claim/narrow"))
        .count();
    assert_eq!(narrows, 1, "sent once: the first sending never left");

    let unopened =
        yw_test_server::unopened_for(&world.server.url(), Duration::from_secs(3)).unwrap();
    let without = Client::new(
        ServerUrl::parse(&unopened).unwrap(),
        Token::parse(&world.bob.token).unwrap(),
        ClientOptions {
            connect_timeout: Duration::from_millis(2500),
            ..ClientOptions::default()
        },
    )
    .unwrap();
    let error = run(without.me()).unwrap_err();
    assert!(matches!(error, ClientError::Timeout { .. }), "{error:?}");
}

#[test]
fn revoking_ones_own_token_answers_that_it_is_revoked() {
    let world = World::new();
    let prefix: String = world
        .bob
        .token
        .trim_start_matches("yw_")
        .chars()
        .take(8)
        .collect();
    let mine = person_client(&world.server.url(), &world.alice.token);
    let alice_prefix: String = world
        .alice
        .token
        .trim_start_matches("yw_")
        .chars()
        .take(8)
        .collect();
    let revoked = run(mine.revoke_token(&alice_prefix)).unwrap();
    assert_eq!(revoked.token.member.as_str(), "alice");
    assert!(revoked.token.revoked_at.is_some());
    let after = run(mine.revoke_token(&prefix)).unwrap_err();
    assert!(
        matches!(after, ClientError::Unauthorized { .. }),
        "the revoked token signs in no more: {after:?}"
    );
}

/// A server that answers every request the same.
fn answer(status: u16, body: &str) -> String {
    yw_test_server::fixed_answer(status, "application/json", body).unwrap()
}

fn refusal(code: &str, message: &str) -> String {
    format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#)
}

/// A server that cannot read a field of the body.
fn unreading() -> String {
    answer(400, &refusal("invalid_json", "No."))
}

/// A server that has none of the routes.
fn routeless() -> String {
    answer(404, &refusal("not_found", "There is no such route."))
}

/// A page of items as a server writes it that knows neither what an item is part of nor labels.
const ONE_ITEM_WITHOUT_LABELS: &str = r#"{"items":[{"id":7,"ref":null,"title":"Export totals",
    "status":"open","repo":null,"unlisted_remote":null,"created_by":"alice",
    "created_at":"2026-03-02T09:00:00Z","stage":"open","severity":null,"module":null,
    "environment":null,"work_type":null,"holds":[],"link":null}],"next":null,"shrunk":false}"#;

#[test]
fn a_server_before_subtasks_is_named_too_old_only_where_it_was_asked_about_one() {
    let unread = unreading();
    let parent = ItemId(40);
    let part = NewItem {
        parent: Some(parent),
        ..NewItem::new(None, "Rounding".parse().unwrap())
    };
    let whole = NewItem::new(None, "Rounding".parse().unwrap());
    let out_of_it = EditRequest {
        parent: Some(None),
        ..EditRequest::default()
    };
    let link = UnlinkRequest {
        to: parent,
        kind: LinkKind::Twin,
        reason: "a slip".to_owned(),
    };
    let subtasks = ItemsQuery {
        parent: Some(parent),
        ..ItemsQuery::default()
    };
    run(async {
        let old = client(&unread, "yw_token");
        let made = old.create_item(&part).await.unwrap_err();
        assert_eq!(made.code(), "server_too_old", "{made:?}");
        let edited = old.edit_item(ItemId(42), &out_of_it).await.unwrap_err();
        assert_eq!(edited.code(), "server_too_old", "{edited:?}");
        let plain = old.create_item(&whole).await.unwrap_err();
        assert_eq!(plain.code(), "invalid_json", "{plain:?}");

        let no_method = answer(405, &refusal("method_not_allowed", "No."));
        let unlinked = client(&no_method, "yw_token")
            .unlink(ItemId(42), &link)
            .await;
        assert_eq!(unlinked.unwrap_err().code(), "server_too_old");

        let everything = answer(200, ONE_ITEM_WITHOUT_LABELS);
        let listing = client(&everything, "yw_token");
        let listed = listing.items_page(&subtasks).await;
        assert_eq!(listed.unwrap_err().code(), "server_too_old");
        let all = listing.items_page(&ItemsQuery::default()).await.unwrap();
        assert_eq!(all.items.len(), 1);
    });
}

#[test]
fn a_server_before_labels_is_named_too_old_only_where_it_was_asked_about_one() {
    let bug = || BTreeSet::from([LabelName::parse("bug").unwrap()]);
    let unread = unreading();
    let labelled = NewItem {
        labels: bug(),
        ..NewItem::new(None, "Rounding".parse().unwrap())
    };
    let put_on = EditRequest {
        add_labels: bug(),
        ..EditRequest::default()
    };
    let taken_off = EditRequest {
        remove_labels: bug(),
        ..EditRequest::default()
    };
    let no_route = routeless();
    let saved = SaveLabelRequest {
        name: LabelName::parse("bug").unwrap(),
        colour: None,
        instead_of: None,
    };
    // Such a server leaves the filter out, and answers items that say nothing of labels.
    let everything = answer(200, ONE_ITEM_WITHOUT_LABELS);
    let with = |labels: &str| ItemsQuery {
        labels: Some(LabelFilter::parse(labels).unwrap()),
        ..ItemsQuery::default()
    };
    run(async {
        let old = client(&unread, "yw_token");
        let without = client(&no_route, "yw_token");
        let listing = client(&everything, "yw_token");
        let refused = [
            old.create_item(&labelled).await.unwrap_err(),
            old.edit_item(ItemId(42), &put_on).await.unwrap_err(),
            old.edit_item(ItemId(42), &taken_off).await.unwrap_err(),
            without.labels().await.unwrap_err(),
            without.save_label(&saved).await.unwrap_err(),
            without.delete_label(&saved.name).await.unwrap_err(),
            listing.items_page(&with("bug")).await.unwrap_err(),
        ];
        for error in refused {
            assert_eq!(error.code(), "server_too_old", "{error:?}");
        }
        let unlabelled = listing.items_page(&with("bug,none")).await.unwrap();
        assert_eq!(unlabelled.items.len(), 1);
    });
}

#[test]
fn a_server_before_changed_notes_and_news_is_named_too_old_by_each_of_their_calls() {
    let url = routeless();
    let (item, note) = (ItemId(42), NoteId(7));
    let change = ChangeNoteRequest {
        text: "Half even.".to_owned(),
        only_from: None,
    };
    run(async {
        let old = client(&url, "yw_token");
        let refused = [
            old.change_note(item, note, &change).await.unwrap_err(),
            old.remove_note(item, note).await.unwrap_err(),
            old.react(item, note, Reaction::Agree, true)
                .await
                .unwrap_err(),
            old.follow(item, true).await.unwrap_err(),
            old.news(true).await.unwrap_err(),
            old.read_news_through(EventId(9)).await.unwrap_err(),
            old.read_news(&BTreeSet::from([EventId(9)]))
                .await
                .unwrap_err(),
        ];
        for error in refused {
            assert_eq!(error.code(), "server_too_old", "{error:?}");
        }
    });
}

fn steps_file() -> NewFile {
    NewFile {
        name: "steps.txt".parse().unwrap(),
        key: SendingKey::parse("a1").unwrap(),
        draft: false,
    }
}

#[test]
fn a_file_whose_connection_was_reset_is_sent_again_under_its_key_and_stored_once() {
    let world = World::new();
    let bob = world.client(&world.bob);
    let resetting = yw_test_server::resetting_first_connection(&world.server.url()).unwrap();
    let sending = person_client(&resetting, &world.bob.token);
    run(async {
        let item = NewItem::new(None, "Rounding".parse().unwrap());
        let item = bob.create_item(&item).await.unwrap().item.id;
        let content = b"Open the refund.".to_vec();
        let sent = sending
            .attach_file(item, &steps_file(), content.clone())
            .await
            .unwrap();
        assert!(!sent.existing);
        // The answer was lost, and the same sending is made once more.
        let again = bob
            .attach_file(item, &steps_file(), content.clone())
            .await
            .unwrap();
        assert!(again.existing);
        assert_eq!(again.file, sent.file);
        let listed = bob.files(item).await.unwrap();
        assert_eq!(listed.files, std::slice::from_ref(&sent.file));
        assert_eq!(bob.file_content(item, &sent.file).await.unwrap(), content);
    });
}

#[test]
fn a_note_with_a_key_is_sent_again_when_its_answer_is_lost_and_written_once() {
    let world = World::new();
    let bob = world.client(&world.bob);
    let item = run(async {
        let item = NewItem::new(None, "Rounding".parse().unwrap());
        bob.create_item(&item).await.unwrap().item.id
    });
    let note = NoteRequest {
        text: "Half even.".to_owned(),
        publish: false,
        files: Vec::new(),
        key: Some(SendingKey::parse("n-1").unwrap()),
    };
    let resetting = yw_test_server::resetting_first_connection(&world.server.url()).unwrap();
    let sending = person_client(&resetting, &world.bob.token);
    let kept = run(async { sending.note(item, &note).await }).unwrap();
    let again = run(async { bob.note(item, &note).await }).unwrap();
    assert_eq!((again.note.id, again.existing), (kept.note.id, true));
}

/// A file as a server lists it.
fn listed_file() -> ItemFile {
    serde_json::from_value(json!({
        "id": 3, "name": "steps.txt", "kind": "text", "media_type": "text/plain", "size": 16,
        "by": "alice", "at": "2026-03-02T09:00:00Z"
    }))
    .unwrap()
}

#[test]
fn an_answer_that_is_not_the_file_asked_for_is_never_taken_for_it() {
    let file = listed_file();
    let page = yw_test_server::fixed_answer(200, "text/html", "<html>Sign in</html>").unwrap();
    let busy = r#"{"error":{"code":"too_many_downloads","message":"Try again."}}"#;
    let busy = yw_test_server::fixed_answer(503, "application/json", busy).unwrap();
    run(async {
        let read = client(&page, "yw_token")
            .file_content(ItemId(42), &file)
            .await;
        assert_eq!(read.unwrap_err().code(), "unexpected");
        let read = client(&busy, "yw_token")
            .file_content(ItemId(42), &file)
            .await;
        assert_eq!(read.unwrap_err().code(), "too_many_downloads");
    });
}

#[test]
fn a_server_before_files_is_named_too_old_by_each_call_about_one() {
    let (no_route, unread) = (routeless(), unreading());
    let item = ItemId(42);
    let note = |files, key| NoteRequest {
        text: "Half even.".to_owned(),
        publish: false,
        files,
        key,
    };
    run(async {
        let old = client(&no_route, "yw_token");
        let refused = [
            old.attach_file(item, &steps_file(), vec![1])
                .await
                .unwrap_err(),
            old.files(item).await.unwrap_err(),
            old.file_content(item, &listed_file()).await.unwrap_err(),
            old.remove_file(item, FileId(3)).await.unwrap_err(),
            old.take_back_draft(item, FileId(3)).await.unwrap_err(),
        ];
        for error in refused {
            assert_eq!(error.code(), "server_too_old", "{error:?}");
        }
        let old = client(&unread, "yw_token");
        for newer in [
            note(vec![FileId(3)], None),
            note(Vec::new(), Some(steps_file().key)),
        ] {
            let refused = old.note(item, &newer).await.unwrap_err();
            assert_eq!(refused.code(), "server_too_old", "{refused:?}");
        }
        let plain = note(Vec::new(), None);
        let plain = old.note(item, &plain).await.unwrap_err();
        assert_eq!(plain.code(), "invalid_json", "{plain:?}");
    });
}

#[test]
fn a_server_before_proposals_is_named_too_old_by_each_call_about_one() {
    let old = routeless();
    let id = ProposalId(12);
    let hand = Hand::parse("process-1").unwrap();
    let why = ProposalWords::parse("Not on a Friday").unwrap();
    let lead = LeadRequest {
        hand: hand.clone(),
        way: WayDigest::parse(&"d".repeat(64)).unwrap(),
    };
    let host = HostName::parse("alice-mac").unwrap();
    let start = CandidateStart::parse("0a1b").unwrap();
    let proposed = serde_json::from_value(json!({
        "candidate": "a".repeat(64), "name": "release", "recipient": "production",
        "base": {"name": "main", "commit": "b".repeat(40)}, "commit": "c".repeat(40), "changes": [],
        "check": {"by": ["tests"], "at": "2026-03-02T08:00:00Z", "host": "alice-mac"},
        "way": {"program": "deploy", "version": "1.0.0", "settings": {}, "variables": [],
                "digest": "d".repeat(64)},
        "way_back": null, "by_hand": [],
    }));
    let proposed = proposed.unwrap();
    run(async {
        let old = client(&old, "yw_token");
        let refused = [
            old.proposals(true).await.unwrap_err(),
            old.proposal_of(&start).await.unwrap_err(),
            old.propose(&proposed).await.unwrap_err(),
            old.approve_proposal(id).await.unwrap_err(),
            old.decline_proposal(id, &why).await.unwrap_err(),
            old.withdraw_proposal(id, None, None).await.unwrap_err(),
            old.last_live(&proposed.recipient).await.unwrap_err(),
            old.begin_publication(id, &lead, &host).await.unwrap_err(),
            old.beat_publication(id, &hand).await.unwrap_err(),
            old.ask_to_publish(id, &lead).await.unwrap_err(),
            old.record_publication(id, &hand, &PublicationFact::Absent)
                .await
                .unwrap_err(),
            old.let_go_of_publication(id, &hand).await.unwrap_err(),
        ];
        for error in refused {
            assert_eq!(error.code(), "server_too_old", "{error:?}");
        }
    });
}

#[test]
fn an_event_only_a_newer_client_reads_is_named_and_kept_as_it_was_sent() {
    let sent = json!({
        "events": [
            {"id": 12, "at": "2026-03-02T09:03:00Z", "kind": "item_praised",
             "payload": {"item": 7, "stars": 5}, "members": {"2": "alice"}},
            {"id": 11, "at": "2026-03-02T09:02:00Z", "kind": "item_changed",
             "payload": {"item": 7, "by": 2, "reason": "louder",
                         "changes": [{"field": "volume", "before": null, "after": "11"}]},
             "members": {"2": "alice"}},
            {"id": 10, "at": "2026-03-02T09:01:00Z", "kind": "item_changed",
             "payload": {"item": 7, "by": 2, "reason": "clearer",
                         "changes": [{"field": "title", "before": "A", "after": "B"}]},
             "members": {"2": "alice"}},
            {"id": 9, "at": "2026-03-02T09:00:30Z", "kind": "item_changed",
             "payload": {"item": 7, "by": 2, "reason": "clearer",
                         "changes": [{"field": "title", "before": null, "after": "A", "words": 1}]},
             "members": {"2": "alice"}},
            {"id": 8, "at": "2026-03-02T09:00:00Z", "kind": "item_created",
             "payload": {"item": 7, "external_ref": null, "title": "A", "by": 2, "estimate": null},
             "members": {"2": "alice"}}
        ],
        "next": null, "shrunk": false
    });
    let url = yw_test_server::fixed_answer(200, "application/json", &sent.to_string()).unwrap();
    let history = run(client(&url, "yw_token").history(ItemId(7), &PageRequest::default()));
    let history = history.unwrap();
    let read: Vec<(u64, &str, bool)> = history
        .events
        .iter()
        .map(|event| {
            let known = matches!(event, HistoryEvent::Known(_));
            (event.id().get(), event.name(), known)
        })
        .collect();
    assert_eq!(
        read,
        [
            (12, "item_praised", false),
            (11, "item_changed", false),
            (10, "item_changed", true),
            (9, "item_changed", false),
            (8, "item_created", false)
        ]
    );
    assert_eq!(serde_json::to_value(&history).unwrap(), sent);
}
