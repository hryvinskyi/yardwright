//! The pictures a member adds to what they say to the agent of a run of theirs
//! (`/v1/runs/{run}/words/pictures/{key}`, and the same under `/ui/api`): sent ahead of the words that
//! name them, given out with those, and there for nobody but the run's own member.

use std::convert::Infallible;

use axum::body::{Body, Bytes};
use axum::http::{Method, Request, StatusCode, header};
use futures_util::StreamExt;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use time::Duration;

use yw_domain::item::AttachedFile;
use yw_domain::member::Role;
use yw_domain::run::words::WordPictures;
use yw_server::ui::FORM_TOKEN_HEADER;

use crate::support::{Answer, PEER, Person, World, assert_error};
use crate::ui_support::{Browser, sign_in};

const RUN: &str = "r-0123456789ab";
/// A run nobody reported.
const NO_RUN: &str = "r-ba9876543210";

/// A PNG picture of this many bytes.
fn shot(length: usize) -> Vec<u8> {
    let mut content = b"\x89PNG\r\n\x1a\n".to_vec();
    content.resize(length, 0);
    content
}

fn words_of(run: &str) -> String {
    format!("/v1/runs/{run}/words")
}

fn picture_of(run: &str, key: &str) -> String {
    format!("/v1/runs/{run}/words/pictures/{key}")
}

/// The address a page shows a picture of the run at.
fn shown_at(run: &str, key: &str) -> String {
    format!("/ui/runs/{run}/words/pictures/{key}")
}

/// The admin alice, and bob with a run of his that an agent works on, each with a browser.
struct Desk {
    world: World,
    alice: Person,
    bob: Person,
    at_alice: Browser,
    at_bob: Browser,
}

impl Desk {
    async fn new() -> Self {
        Self::of(World::new().await).await
    }

    async fn of(world: World) -> Self {
        let alice = world.project("acme", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        let item = world.item(&alice, None, "Round the bill").await;
        let report = json!({
            "seq": 1, "items": [{"item": item}], "state": "implementing", "round": 1,
        });
        let reported = world.put(&bob, &format!("/v1/runs/{RUN}"), report).await;
        assert_eq!(reported.status, StatusCode::OK, "{}", reported.body);
        let at_alice = sign_in(&world, &alice).await;
        let at_bob = sign_in(&world, &bob).await;
        Self {
            world,
            alice,
            bob,
            at_alice,
            at_bob,
        }
    }

    /// Sends `content` to `path` as `who`.
    async fn send(&self, who: &Person, path: &str, content: impl Into<Body>) -> Answer {
        let request = Request::builder()
            .method(Method::PUT)
            .uri(path)
            .header(header::AUTHORIZATION, format!("Bearer {}", who.token))
            .body(content.into())
            .unwrap();
        self.world.send(request, PEER).await
    }

    /// Bob adds a small picture under each of these keys.
    async fn adds(&self, keys: &[&str]) {
        for key in keys {
            let path = format!("{}?name={key}.png", picture_of(RUN, key));
            let made = self.send(&self.bob, &path, shot(64)).await;
            assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
        }
    }

    async fn says(&self, words: Value) -> Answer {
        self.world.put(&self.bob, &words_of(RUN), words).await
    }

    /// Bob says something that is kept.
    async fn said(&self, words: Value) {
        let answer = self.says(words).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    }

    /// The words that wait, as the page is told of them.
    async fn waits(&self) -> Value {
        let path = format!("/ui/api/runs/{RUN}/steps");
        let feed = self.at_bob.script(&self.world, Method::GET, &path, None);
        let feed = feed.await;
        assert_eq!(feed.status, StatusCode::OK, "{}", feed.body);
        feed.body["words"].clone()
    }

    /// The keys of the pictures that go with the words that wait.
    async fn shown(&self) -> Vec<String> {
        let waits = self.waits().await;
        assert!(waits.is_object(), "nothing waits");
        keys(&waits["pictures"])
    }

    /// Whether the server has this picture for bob.
    async fn has(&self, key: &str) -> bool {
        let read = self.open(&picture_of(RUN, key), None).await;
        read.status() == StatusCode::OK
    }

    /// Reads a path as bob, who has what `tag` names.
    async fn open(&self, path: &str, tag: Option<&str>) -> axum::response::Response {
        let mut request = Request::builder()
            .uri(path)
            .header(header::AUTHORIZATION, format!("Bearer {}", self.bob.token));
        if let Some(tag) = tag {
            request = request.header(header::IF_NONE_MATCH, tag);
        }
        self.world.open(request.body(Body::empty()).unwrap()).await
    }

    /// What the process at the run's work is given when it asks with `query`.
    async fn is_given(&self, query: &str) -> Value {
        let path = format!("{}/take{query}", words_of(RUN));
        let answer = self.world.post(&self.bob, &path, json!({})).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        answer.body["words"].clone()
    }
}

fn keys(pictures: &Value) -> Vec<String> {
    let listed = pictures.as_array().into_iter().flatten();
    listed
        .map(|picture| picture["key"].as_str().unwrap().to_owned())
        .collect()
}

async fn bytes(answer: axum::response::Response) -> Bytes {
    answer.into_body().collect().await.unwrap().to_bytes()
}

#[tokio::test]
async fn a_picture_whose_answer_was_lost_is_kept_once_and_given_to_the_run_with_its_words() {
    let desk = Desk::new().await;
    // Longer than most requests may be.
    let content = shot(200 * 1024);
    let path = format!("{}?name=cart%20total.png", picture_of(RUN, "p-1"));
    let picture = json!({
        "key": "p-1", "name": "cart total.png", "kind": "png", "size": content.len(),
    });
    let words = json!({"key": "w-1", "text": "Like this.", "pictures": ["p-1"]});
    for status in [StatusCode::CREATED, StatusCode::OK] {
        let sent = desk.send(&desk.bob, &path, content.clone()).await;
        assert_eq!(sent.status, status, "{}", sent.body);
        assert_eq!(sent.body, json!({ "picture": picture }));
        desk.said(words.clone()).await;
    }
    assert_eq!(desk.waits().await["pictures"], json!([picture]));
    let given = json!({"key": "w-1", "text": "Like this.", "pictures": [picture]});
    assert_eq!(desk.is_given("?pictures=true").await, given);

    let read = desk.open(&picture_of(RUN, "p-1"), None).await;
    assert_eq!(read.status(), StatusCode::OK);
    let tag = read.headers()[header::ETAG].to_str().unwrap().to_owned();
    assert!(tag.contains(RUN) && tag.contains("p-1"), "{tag}");
    let named = read.headers()[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap();
    assert!(named.contains("cart total.png"), "{named}");
    assert_eq!(bytes(read).await, content);
    let unchanged = desk.open(&picture_of(RUN, "p-1"), Some(&tag)).await;
    assert_eq!(unchanged.status(), StatusCode::NOT_MODIFIED);
    assert!(bytes(unchanged).await.is_empty());
}

#[tokio::test]
async fn a_picture_under_the_key_of_one_taken_back_is_not_taken_for_that_one() {
    let desk = Desk::new().await;
    desk.adds(&["p-1"]).await;
    let path = picture_of(RUN, "p-1");
    let first = desk.open(&path, None).await;
    let tag = first.headers()[header::ETAG].to_str().unwrap();
    let removed = desk.world.delete(&desk.bob, &path).await;
    assert_eq!(removed.body, json!({"removed": true}));
    desk.world.fakes.clock.advance(Duration::seconds(1));
    let another = shot(65);
    let sent = format!("{path}?name=p-1.png");
    let sent = desk.send(&desk.bob, &sent, another.clone()).await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    let read = desk.open(&path, Some(tag)).await;
    assert_eq!(read.status(), StatusCode::OK);
    assert_eq!(bytes(read).await, another);
}

#[tokio::test]
async fn a_picture_that_is_refused_leaves_the_words_that_wait_and_theirs_as_they_are() {
    let desk = Desk::new().await;
    desk.adds(&["p-1"]).await;
    desk.said(json!({"key": "w-1", "text": "Like this.", "pictures": ["p-1"]}))
        .await;
    let before = desk.waits().await;
    let most = usize::try_from(AttachedFile::MOST_BYTES).unwrap();
    // It does not say how long it is, so only reading it tells.
    let unannounced = futures_util::stream::iter([shot(most), vec![0]])
        .map(|chunk| Ok::<_, Infallible>(Bytes::from(chunk)));
    let invalid = StatusCode::UNPROCESSABLE_ENTITY;
    let too_large = StatusCode::PAYLOAD_TOO_LARGE;
    for (name, content, status, code, detail) in [
        (
            "a.pdf",
            Body::from(&b"%PDF-1.7\n\0\x01"[..]),
            invalid,
            "not_a_picture",
            Value::Null,
        ),
        (
            "a.svg",
            Body::from("<svg/>"),
            invalid,
            "not_a_picture",
            Value::Null,
        ),
        (
            "a.png",
            Body::from("a text"),
            invalid,
            "not_a_picture",
            Value::Null,
        ),
        (
            "a.png",
            Body::empty(),
            invalid,
            "invalid_request",
            json!({"field": "body"}),
        ),
        (
            "a.png",
            Body::from_stream(unannounced),
            too_large,
            "file_too_large",
            json!({"limit": most}),
        ),
    ] {
        let path = format!("{}?name={name}", picture_of(RUN, "p-2"));
        let refused = desk.send(&desk.bob, &path, content).await;
        assert_error(&refused, status, code);
        assert_eq!(refused.body["error"]["details"], detail, "{name}");
        assert_eq!(desk.waits().await, before, "{name}");
    }

    let many: Vec<String> = (2..=50).map(|number| format!("p-{number}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    desk.adds(&many).await;
    let path = format!("{}?name=a.png", picture_of(RUN, "p-51"));
    let refused = desk.send(&desk.bob, &path, shot(64)).await;
    assert_error(&refused, StatusCode::CONFLICT, "too_many_pictures");
    assert_eq!(refused.body["error"]["details"], json!({"limit": 50}));
    for named in [&many[..=WordPictures::MOST], &["p-2", "p-2"]] {
        let more = json!({
            "key": "w-2", "text": "And this.", "instead_of": "w-1", "pictures": named,
        });
        let refused = desk.says(more).await;
        assert_error(&refused, invalid, "invalid_request");
        assert_eq!(refused.body["error"]["details"]["field"], "pictures");
    }
    assert_eq!(desk.waits().await, before);
    assert!(desk.has("p-1").await);
}

#[tokio::test]
async fn to_anybody_else_a_picture_is_what_there_is_not() {
    let desk = Desk::new().await;
    desk.adds(&["p-1"]).await;
    let (world, alice) = (&desk.world, &desk.alice);
    let alike = |of_bob: &Answer, of_nobody: &Answer| {
        assert_error(of_bob, StatusCode::NOT_FOUND, "not_found");
        assert_eq!(of_bob.status, of_nobody.status);
        let told = of_bob.body.to_string().replace(RUN, NO_RUN);
        assert_eq!(told, of_nobody.body.to_string());
    };
    for key in ["p-1", "p-2"] {
        let [bobs, nobodys] = [RUN, NO_RUN].map(|run| picture_of(run, key));
        alike(
            &world.get(alice, &bobs).await,
            &world.get(alice, &nobodys).await,
        );
        alike(
            &world.delete(alice, &bobs).await,
            &world.delete(alice, &nobodys).await,
        );
        let [bobs, nobodys] = [bobs, nobodys].map(|path| format!("{path}?name=p-1.png"));
        alike(
            &desk.send(alice, &bobs, shot(64)).await,
            &desk.send(alice, &nobodys, shot(64)).await,
        );
        let [bobs, nobodys] = [RUN, NO_RUN].map(|run| shown_at(run, key));
        let there = desk.at_alice.get(world, &bobs).await;
        let nowhere = desk.at_alice.get(world, &nobodys).await;
        assert_eq!(there.status, StatusCode::NOT_FOUND);
        assert_eq!(there.status, nowhere.status);
        assert_eq!(there.text.replace(RUN, NO_RUN), nowhere.text);
    }
    assert!(desk.has("p-1").await, "bob has it still");
}

#[tokio::test]
async fn words_that_replace_others_keep_their_pictures_unless_they_name_some() {
    let desk = Desk::new().await;
    desk.adds(&["p-1", "p-2", "p-3", "p-4"]).await;
    desk.said(json!({"key": "w-1", "text": "Like this.", "pictures": ["p-2", "p-1"]}))
        .await;
    desk.said(json!({"key": "w-2", "text": "Like that.", "instead_of": "w-1"}))
        .await;
    assert_eq!(desk.shown().await, ["p-2", "p-1"]);
    desk.said(json!({
        "key": "w-3", "text": "Like that.", "instead_of": "w-2", "pictures": ["p-3", "p-2"],
    }))
    .await;
    assert_eq!(desk.shown().await, ["p-3", "p-2"]);
    assert!(!desk.has("p-1").await, "no words name it any more");
    desk.said(json!({"key": "w-4", "text": "Stop.", "instead_of": "w-3", "pictures": []}))
        .await;
    assert_eq!(desk.waits().await.get("pictures"), None);
    assert!(!desk.has("p-2").await);

    let own = picture_of(RUN, "p-4");
    desk.said(json!({
        "key": "w-5", "text": "Like this.", "instead_of": "w-4", "pictures": ["p-4"],
    }))
    .await;
    let named = desk.world.delete(&desk.bob, &own).await;
    assert_eq!(named.body, json!({"removed": false}), "words name it");
    let back = format!("{}?key=w-5", words_of(RUN));
    let back = desk.world.delete(&desk.bob, &back).await;
    assert_eq!(back.status, StatusCode::OK, "{}", back.body);
    assert!(!desk.has("p-4").await);
}

#[tokio::test]
async fn a_picture_the_run_has_heard_of_goes_with_no_other_words() {
    let desk = Desk::new().await;
    desk.adds(&["p-1", "p-2"]).await;
    desk.said(json!({"key": "w-1", "text": "Like this.", "pictures": ["p-1"]}))
        .await;
    desk.is_given("?pictures=true").await;
    let heard = format!("{}/heard", words_of(RUN));
    desk.world
        .post(&desk.bob, &heard, json!({"key": "w-1"}))
        .await;
    let again = json!({"key": "w-2", "text": "Again.", "pictures": ["p-2", "p-1", "p-9"]});
    let refused = desk.says(again).await;
    assert_error(&refused, StatusCode::CONFLICT, "picture_gone");
    let gone = &refused.body["error"]["details"];
    assert_eq!(*gone, json!({"pictures": ["p-1", "p-9"]}));
    assert_eq!(desk.waits().await, Value::Null);

    desk.said(json!({"key": "w-2", "text": "Again."})).await;
    assert_eq!(desk.waits().await.get("pictures"), None);
    assert!(desk.has("p-1").await, "what it heard stays with the run");
}

#[tokio::test]
async fn words_with_a_picture_wait_for_a_yw_that_takes_them_and_the_page_is_told_why() {
    let desk = Desk::new().await;
    desk.adds(&["p-1"]).await;
    desk.said(json!({"key": "w-1", "text": "Like this.", "pictures": ["p-1"]}))
        .await;
    assert_eq!(desk.waits().await.get("pictures_not_taken"), None);
    let words = words_of(RUN);
    let looked = desk.world.get(&desk.bob, &words).await;
    assert_eq!(looked.body, json!({"words": null}));
    assert_eq!(desk.waits().await["pictures_not_taken"], true);
    desk.said(json!({"key": "w-2", "text": "Like that.", "instead_of": "w-1"}))
        .await;
    let waits = desk.waits().await;
    assert_eq!(
        waits.get("pictures_not_taken"),
        None,
        "nobody came for these"
    );
    assert_eq!(desk.is_given("").await, Value::Null);
    let waits = desk.waits().await;
    assert_eq!(waits["pictures_not_taken"], true);
    assert_eq!(waits["taken"], false, "they can be changed");

    let looked = format!("{words}?pictures=true");
    let looked = desk.world.get(&desk.bob, &looked).await;
    assert_eq!(keys(&looked.body["words"]["pictures"]), ["p-1"]);
    assert_eq!(desk.waits().await.get("pictures_not_taken"), None);
}

#[tokio::test]
async fn a_project_without_room_takes_no_picture_and_still_hears_words() {
    let desk = Desk::of(World::with_files_limit(100).await).await;
    desk.adds(&["p-1"]).await;
    let path = format!("{}?name=a.png", picture_of(RUN, "p-2"));
    let refused = desk.send(&desk.bob, &path, shot(64)).await;
    assert_error(&refused, StatusCode::CONFLICT, "files_full");
    let room = &refused.body["error"]["details"];
    assert_eq!(*room, json!({"limit": 100, "used": 64}));
    desk.said(json!({"key": "w-1", "text": "Like this.", "pictures": ["p-1"]}))
        .await;
    assert_eq!(desk.shown().await, ["p-1"]);
}

#[tokio::test]
async fn a_page_sends_shows_and_removes_a_picture_under_its_session() {
    let desk = Desk::new().await;
    let path = format!("/ui/api/runs/{RUN}/words/pictures/p-1");
    let send = |token: Option<&str>| {
        let mut request = Request::builder()
            .method(Method::PUT)
            .uri(format!("{path}?name=cart.png"))
            .header(header::COOKIE, &desk.at_bob.cookie);
        if let Some(token) = token {
            request = request.header(FORM_TOKEN_HEADER, token);
        }
        let request = request.body(Body::from(shot(64))).unwrap();
        desk.world.send(request, PEER)
    };
    let bare = send(None).await;
    assert_error(&bare, StatusCode::FORBIDDEN, "form_expired");
    let sent = send(Some(&desk.at_bob.token)).await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);

    let shown = Request::builder()
        .uri(shown_at(RUN, "p-1"))
        .header(header::COOKIE, &desk.at_bob.cookie)
        .body(Body::empty())
        .unwrap();
    let shown = desk.world.open(shown).await;
    assert_eq!(shown.status(), StatusCode::OK);
    assert_eq!(shown.headers()[header::CONTENT_TYPE], "image/png");
    assert_eq!(bytes(shown).await, shot(64));
    for removed in [true, false] {
        let gone = desk
            .at_bob
            .script(&desk.world, Method::DELETE, &path, None)
            .await;
        assert_eq!(gone.body, json!({ "removed": removed }));
    }
}
