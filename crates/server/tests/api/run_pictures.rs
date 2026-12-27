//! The pictures the story of a run names: asked for in the answer to its report, sent to
//! `/v1/runs/{run}/pictures/{sha256}`, and read at `/ui/runs/{run}/pictures/{sha256}` by whoever
//! reads the story.

use std::convert::Infallible;
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;

use yw_domain::member::Role;
use yw_server::file_answer::FILE_SECURITY_POLICY;
use yw_server::file_traffic::{FileTrafficOptions, Lanes};
use yw_server::http::HttpOptions;

use crate::support::{Answer, PEER, Person, World, assert_error};
use crate::ui_support::{Browser, sign_in};

const RUN: &str = "/v1/runs/r-0123456789ab";
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

/// A picture of 8 by 6 pixels and `length` bytes that no other `tag` gives.
fn shot(tag: u8, length: usize) -> Vec<u8> {
    let mut content = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x08\0\0\0\x06".to_vec();
    content.resize(length, tag);
    content
}

fn digest(content: &[u8]) -> String {
    let digits = Sha256::digest(content);
    digits.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A picture as a story names it.
fn named(content: &[u8]) -> Value {
    json!({
        "sha256": digest(content), "width": 8, "height": 6, "size": content.len(),
        "commit": COMMIT,
    })
}

/// alice (admin) and bob, each with a browser, and an item bob's run works on.
struct Desk {
    world: World,
    bob: Person,
    at_alice: Browser,
    at_bob: Browser,
    item: u64,
}

impl Desk {
    async fn with(options: HttpOptions) -> Self {
        let world = World::with_options(options).await;
        let alice = world.project("acme", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        let item = world.item(&alice, None, "Round the bill").await;
        let at_alice = sign_in(&world, &alice).await;
        let at_bob = sign_in(&world, &bob).await;
        Self {
            world,
            bob,
            at_alice,
            at_bob,
            item,
        }
    }

    /// Reports bob's run with a story that shows `after`. Answers what the server said.
    async fn report(&self, seq: u64, after: &[u8], shared: bool) -> Value {
        let report = json!({
            "seq": seq,
            "items": [{"item": self.item}],
            "state": "waiting_for_person",
            "round": 1,
            "story": {
                "title": "Round the bill", "why": "Cents get lost.", "changes": [], "checks": [],
                "pull": "acme/widgets#7", "shared": shared,
                "views": [{"name": "cart", "caption": "The total", "after": named(after)}],
            },
        });
        let answer = self.world.put(&self.bob, RUN, report).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        answer.body
    }

    async fn send(&self, sha256: &str, content: impl Into<Body>) -> Answer {
        let request = Request::builder()
            .method(Method::PUT)
            .uri(format!("{RUN}/pictures/{sha256}"))
            .header(header::AUTHORIZATION, format!("Bearer {}", self.bob.token))
            .body(content.into())
            .unwrap();
        self.world.send(request, PEER).await
    }

    /// The only view of the run's story, as the window of the item shows it in `browser`.
    async fn view(&self, browser: &Browser) -> Value {
        let window = format!("/ui/api/kanban/items/{}", self.item);
        let read = browser.script(&self.world, Method::GET, &window, None);
        read.await.body["runs"][0]["story"]["views"][0].clone()
    }

    async fn open(
        &self,
        browser: &Browser,
        sha256: &str,
        tag: Option<&str>,
    ) -> axum::response::Response {
        let mut request = Request::builder()
            .uri(format!("/ui/runs/r-0123456789ab/pictures/{sha256}"))
            .header(header::COOKIE, &browser.cookie);
        if let Some(tag) = tag {
            request = request.header(header::IF_NONE_MATCH, tag);
        }
        let request = request.body(Body::empty()).unwrap();
        self.world.open(request).await
    }
}

async fn text(answer: axum::response::Response) -> String {
    let bytes = answer.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[tokio::test]
async fn a_picture_a_report_names_is_wanted_until_it_is_sent_and_then_shown_at_its_address() {
    let desk = Desk::with(HttpOptions::default()).await;
    // Longer than most requests may be.
    let shot = shot(1, 200 * 1024);
    let sha256 = digest(&shot);
    let answer = desk.report(1, &shot, true).await;
    assert_eq!(answer, json!({"seq": 1, "taken": true, "wanted": [sha256]}));
    let mut after = json!({"width": 8, "height": 6, "commit": COMMIT, "missing": "awaited"});
    let view = |after: &Value| json!({"name": "cart", "caption": "The total", "before": null, "after": after});
    assert_eq!(desk.view(&desk.at_alice).await, view(&after));

    for _ in 0..2 {
        let sent = desk.send(&sha256, shot.clone()).await;
        assert_eq!(sent.status, StatusCode::NO_CONTENT, "{}", sent.body);
    }
    let answer = desk.report(2, &shot, true).await;
    assert_eq!(answer, json!({"seq": 2, "taken": true}));
    let address = format!("/ui/runs/r-0123456789ab/pictures/{sha256}");
    after.as_object_mut().unwrap().remove("missing");
    after["address"] = json!(address);
    assert_eq!(desk.view(&desk.at_alice).await, view(&after));

    let read = desk.open(&desk.at_alice, &sha256, None).await;
    assert_eq!(read.status(), StatusCode::OK);
    let headers = read.headers().clone();
    for (name, value) in [
        (header::CONTENT_TYPE, "image/png"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::CONTENT_SECURITY_POLICY, FILE_SECURITY_POLICY),
        (header::CACHE_CONTROL, "private, no-cache"),
        (header::CONTENT_LENGTH, "204800"),
    ] {
        assert_eq!(headers[&name], value, "{name}");
    }
    let shown = headers[header::CONTENT_DISPOSITION].to_str().unwrap();
    assert!(shown.starts_with("inline"), "{shown}");
    let content = read.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(content, shot);
    let tag = headers[header::ETAG].to_str().unwrap();
    assert!(tag.contains(&sha256), "{tag}");
    let unchanged = desk.open(&desk.at_alice, &sha256, Some(tag)).await;
    assert_eq!(unchanged.status(), StatusCode::NOT_MODIFIED);
    assert_eq!(text(unchanged).await, "");
}

#[tokio::test]
async fn a_picture_of_a_story_kept_back_is_to_others_one_there_is_not_whatever_they_have() {
    let desk = Desk::with(HttpOptions::default()).await;
    let shot = shot(1, 100);
    let sha256 = digest(&shot);
    desk.report(1, &shot, false).await;
    desk.send(&sha256, shot.clone()).await;
    assert_eq!(desk.view(&desk.at_alice).await, Value::Null);
    let read = desk.open(&desk.at_bob, &sha256, None).await;
    assert_eq!(read.status(), StatusCode::OK);
    let tag = read.headers()[header::ETAG].to_str().unwrap().to_owned();

    let absent = "f".repeat(64);
    let missing = desk.open(&desk.at_alice, &absent, None).await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let words = text(missing).await.replace(&absent, &sha256);
    assert!(words.contains("not_found"), "{words}");
    for tag in [None, Some(tag.as_str()), Some("*")] {
        let hers = desk.open(&desk.at_alice, &sha256, tag).await;
        assert_eq!(hers.status(), StatusCode::NOT_FOUND, "{tag:?}");
        assert_eq!(text(hers).await, words, "{tag:?}");
    }
}

#[tokio::test]
async fn a_picture_waits_for_its_turn_among_the_files_and_may_take_as_long_as_one() {
    let desk = Desk::with(HttpOptions {
        timeout: Duration::from_secs(1),
        files: FileTrafficOptions {
            uploads: Lanes {
                all: 1,
                per_member: 1,
            },
            patience: Duration::from_millis(100),
            ..FileTrafficOptions::default()
        },
        ..HttpOptions::default()
    })
    .await;
    let shot = shot(1, 100);
    let sha256 = digest(&shot);
    desk.report(1, &shot, true).await;
    let (sender, receiver) = mpsc::channel::<Bytes>(1);
    let body = Body::from_stream(futures_util::stream::unfold(receiver, |mut chunks| async {
        let chunk = chunks.recv().await?;
        Some((Ok::<_, Infallible>(chunk), chunks))
    }));
    let (slow, ()) = tokio::join!(desk.send(&sha256, body), async {
        let (first, second) = shot.split_at(50);
        sender.send(Bytes::copy_from_slice(first)).await.unwrap();
        // A body is read in its turn alone, so there is room for more once the turn is taken.
        drop(sender.reserve().await.unwrap());
        let crowded = desk.send(&sha256, shot.clone()).await;
        assert_error(
            &crowded,
            StatusCode::SERVICE_UNAVAILABLE,
            "too_many_uploads",
        );
        tokio::time::sleep(Duration::from_millis(1200)).await;
        sender.send(Bytes::copy_from_slice(second)).await.unwrap();
        drop(sender);
    });
    assert_eq!(slow.status, StatusCode::NO_CONTENT, "{}", slow.body);
}

#[tokio::test]
async fn a_machine_whose_picture_is_refused_can_send_the_rest_and_reads_why() {
    let desk = Desk::with(HttpOptions::default()).await;
    let shot = shot(1, 100);
    desk.report(1, &shot, true).await;
    let (address, served) = desk.world.serve().await;
    let chunk = 64 * 1024;
    let token = desk.bob.token.as_str();
    let (named, unnamed) = (digest(&shot), "f".repeat(64));
    let most = 5 * 1024 * 1024;
    for (sha256, token, length, status, code) in [
        (&named, "yw_unknown", most, 401, "unauthorized"),
        (&unnamed, token, most, 409, "picture_not_named"),
        (&named, token, most, 422, "not_a_picture"),
        (&named, token, most + chunk, 413, "\"limit\":5242880"),
    ] {
        let head = format!(
            "PUT {RUN}/pictures/{sha256} HTTP/1.1\r\nHost: yw\r\nAuthorization: Bearer {token}\r\n\
             Content-Length: {length}\r\nConnection: close\r\n\r\n",
        );
        let mut connection = tokio::net::TcpStream::connect(address).await.unwrap();
        connection.write_all(head.as_bytes()).await.unwrap();
        for sent in 0..length / chunk {
            let written = connection.write_all(&vec![b'a'; chunk]).await;
            written.unwrap_or_else(|error| panic!("{code}, after {sent} chunks: {error}"));
        }
        let mut answer = String::new();
        let read = connection.read_to_string(&mut answer).await;
        read.unwrap_or_else(|error| panic!("{code}: {error}"));
        assert!(
            answer.starts_with(&format!("HTTP/1.1 {status}")),
            "{answer}"
        );
        assert!(answer.contains(code), "{answer}");
    }
    desk.world.shutdown.stop();
    served.await.unwrap();
}
