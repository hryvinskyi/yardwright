//! The files of an item through the router: attached as they are, read back the same, sent with a
//! note, removed; and what the service does while many of them, or slow ones, are on their way.

use std::convert::Infallible;
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{Method, Request, StatusCode, header};
use futures_util::StreamExt;
use http_body_util::BodyExt;
use semver::Version;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;

use yw_domain::item::AttachedFile;
use yw_domain::member::Role;
use yw_server::file_traffic::{FileTrafficOptions, Lanes};
use yw_server::http::HttpOptions;
use yw_server::versions::ClientVersions;

use crate::support::{Answer, PEER, Person, World, assert_error, request};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot much of a picture";

/// alice (admin), bob (member) and an item of alice's.
struct Team {
    world: World,
    alice: Person,
    bob: Person,
    item: u64,
}

impl Team {
    async fn new() -> Self {
        Self::with(HttpOptions::default()).await
    }

    async fn with(options: HttpOptions) -> Self {
        let world = World::with_options(options).await;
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

    fn files(&self) -> String {
        format!("/v1/items/{}/files", self.item)
    }

    /// Sends `content` as `who`, with this query.
    async fn attach(&self, who: &Person, query: &str, content: impl Into<Body>) -> Answer {
        let request = upload(who, &format!("{}?{query}", self.files()), content.into());
        self.world.send(request, PEER).await
    }

    /// The id of a file `who` attached.
    async fn attached(&self, who: &Person, query: &str, content: &'static [u8]) -> u64 {
        let made = self.attach(who, query, content).await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
        made.body["file"]["id"].as_u64().unwrap()
    }

    /// The names of the item's files, as `who` lists them.
    async fn names(&self, who: &Person) -> Vec<String> {
        let listed = self.world.get(who, &self.files()).await;
        assert_eq!(listed.status, StatusCode::OK, "{}", listed.body);
        names(&listed.body["files"])
    }
}

fn names(files: &Value) -> Vec<String> {
    let files = files.as_array().unwrap().iter();
    files
        .map(|file| file["name"].as_str().unwrap().to_owned())
        .collect()
}

fn upload(who: &Person, path: &str, content: Body) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri(path)
        .header(header::AUTHORIZATION, format!("Bearer {}", who.token))
        .body(content)
        .unwrap()
}

/// A body that sends what the sender is given, and ends when the sender is dropped.
fn slow_body() -> (mpsc::Sender<&'static [u8]>, Body) {
    let (sender, receiver) = mpsc::channel::<&'static [u8]>(1);
    let chunks = futures_util::stream::unfold(receiver, |mut chunks| async {
        let chunk = chunks.recv().await?;
        Some((Ok::<_, Infallible>(Bytes::from_static(chunk)), chunks))
    });
    (sender, Body::from_stream(chunks))
}

#[tokio::test]
async fn a_file_is_attached_listed_read_and_removed_at_its_own_address() {
    let team = Team::new().await;
    let sent = team.attach(&team.bob, "name=totals.png&key=a-1", PNG).await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    assert_eq!(sent.body["existing"], false);
    let file = &sent.body["file"];
    assert_eq!(file["name"], "totals.png");
    assert_eq!(file["kind"], "png");
    assert_eq!(file["media_type"], "image/png");
    assert_eq!(file["size"], PNG.len());
    assert_eq!(file["by"], "bob");
    let again = team.attach(&team.bob, "name=totals.png&key=a-1", PNG).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(again.body, json!({"file": file, "existing": true}));

    let item = format!("/v1/items/{}", team.item);
    let shown = team.world.get(&team.alice, &item).await;
    let listed = team.world.get(&team.alice, &team.files()).await;
    assert_eq!(
        listed.body,
        json!({ "files": [file], "digest": shown.body["digest"] })
    );
    assert_eq!(shown.body["context"]["files"], json!([file]));
    assert_eq!(shown.body["context"]["files_left_out"], 0);

    let address = format!("{}/{}", team.files(), file["id"]);
    let read = request(Method::GET, &address, Some(&team.alice.token), None);
    let read = team.world.open(read).await;
    assert_eq!(read.status(), StatusCode::OK);
    assert_eq!(read.headers()[header::CONTENT_TYPE], "image/png");
    assert_eq!(read.headers()[header::CACHE_CONTROL], "private, no-cache");
    let length = PNG.len().to_string();
    assert_eq!(read.headers()[header::CONTENT_LENGTH], length.as_str());
    let tag = read.headers()[header::ETAG].clone();
    let content = read.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(content, PNG);
    let mut asked = request(Method::GET, &address, Some(&team.alice.token), None);
    asked.headers_mut().insert(header::IF_NONE_MATCH, tag);
    let unchanged = team.world.send(asked, PEER).await;
    assert_eq!(unchanged.status, StatusCode::NOT_MODIFIED);
    assert_eq!(unchanged.body, Value::Null);

    let removed = team.world.delete(&team.bob, &address).await;
    assert_eq!(removed.status, StatusCode::OK, "{}", removed.body);
    assert_eq!(removed.body, json!({"removed": true}));
    let gone = team.world.delete(&team.bob, &address).await;
    assert_eq!(gone.body, json!({"removed": false}));
    let read = team.world.get(&team.alice, &address).await;
    assert_error(&read, StatusCode::NOT_FOUND, "not_found");
}

#[tokio::test]
async fn a_file_is_refused_with_what_is_wrong_and_nothing_is_kept() {
    let team = Team::new().await;
    let invalid = StatusCode::UNPROCESSABLE_ENTITY;
    for (query, content, field) in [
        ("key=a-1", PNG, "name"),
        ("name=..&key=a-1", PNG, "name"),
        ("name=a%2Fb.png&key=a-1", PNG, "name"),
        ("name=a.png", PNG, "key"),
        ("name=a.png&key=A_1", PNG, "key"),
        ("name=a.png&key=a-1", b"", "body"),
    ] {
        let refused = team.attach(&team.bob, query, content).await;
        assert_error(&refused, invalid, "invalid_request");
        assert_eq!(refused.body["error"]["details"]["field"], field, "{query}");
    }
    let most = usize::try_from(AttachedFile::MOST_BYTES).unwrap();
    let mut announced = upload(
        &team.bob,
        &format!("{}?name=a.png&key=a-1", team.files()),
        Body::from("short"),
    );
    let length = (most + 1).to_string().parse().unwrap();
    announced
        .headers_mut()
        .insert(header::CONTENT_LENGTH, length);
    let unannounced = futures_util::stream::iter([vec![b'a'; most], vec![b'a']])
        .map(|chunk| Ok::<_, Infallible>(Bytes::from(chunk)));
    let unannounced = Body::from_stream(unannounced);
    for refused in [
        team.world.send(announced, PEER).await,
        team.attach(&team.bob, "name=a.png&key=a-1", unannounced)
            .await,
    ] {
        assert_error(&refused, StatusCode::PAYLOAD_TOO_LARGE, "file_too_large");
        assert_eq!(refused.body["error"]["details"]["limit"], most);
    }
    assert!(team.names(&team.bob).await.is_empty());
}

#[tokio::test]
async fn only_a_person_of_the_project_attaches_and_only_its_author_or_an_admin_removes() {
    let team = Team::new().await;
    let file = team.attached(&team.alice, "name=a.txt&key=a-1", b"a").await;
    let address = format!("{}/{file}", team.files());
    let bot = team.world.member(&team.alice, "ci", Role::Importer).await;
    let refused = team.attach(&bot, "name=b.txt&key=b-1", "b").await;
    assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");
    let refused = team.world.delete(&team.bob, &address).await;
    assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");

    let stranger = team.world.project("globex", "carol").await;
    let read = team.world.get(&stranger, &address).await;
    assert_error(&read, StatusCode::NOT_FOUND, "not_found");
    let nobody = team.world.call(Method::GET, &address, None, None).await;
    assert_error(&nobody, StatusCode::UNAUTHORIZED, "unauthorized");
    let other = team.world.item(&team.alice, None, "Another").await;
    let elsewhere = format!("/v1/items/{other}/files/{file}");
    let read = team.world.get(&team.alice, &elsewhere).await;
    assert_error(&read, StatusCode::NOT_FOUND, "not_found");

    let theirs = team.attached(&team.bob, "name=c.txt&key=c-1", b"c").await;
    let theirs = format!("{}/{theirs}", team.files());
    let removed = team.world.delete(&team.alice, &theirs).await;
    assert_eq!(removed.body, json!({"removed": true}));
}

#[tokio::test]
async fn a_note_takes_the_files_its_author_sent_ahead_of_it() {
    let team = Team::new().await;
    let query = "name=log.txt&key=a-1&draft=true";
    let file = team.attached(&team.bob, query, b"late").await;
    assert!(team.names(&team.alice).await.is_empty(), "a draft is bob's");

    let notes = format!("/v1/items/{}/notes", team.item);
    let write = |body: Value| team.world.post(&team.bob, &notes, body);
    let keyed = write(json!({"text": "See the log.", "files": [file], "source_key": "k"})).await;
    assert_error(&keyed, StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
    assert_eq!(keyed.body["error"]["details"]["field"], "files");
    let sent = json!({"text": "See the log.", "files": [file], "key": "n-1"});
    let made = write(sent.clone()).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let again = write(sent).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(
        again.body,
        json!({"note": made.body["note"], "existing": true})
    );

    let item = format!("/v1/items/{}", team.item);
    let shown = team.world.get(&team.alice, &item).await;
    let context = &shown.body["context"];
    assert_eq!(names(&context["notes"][0]["files"]), ["log.txt"]);
    assert_eq!(
        context["files"],
        json!([]),
        "it is the note's, not the item's"
    );
    let listed = team.world.get(&team.alice, &team.files()).await;
    assert_eq!(names(&listed.body["files"]), ["log.txt"]);
    assert_eq!(listed.body["files"][0]["note"], made.body["note"]["id"]);

    let waits = team
        .attached(&team.bob, "name=b.txt&key=b-1&draft=true", b"b")
        .await;
    let taken = write(json!({"text": "Once more.", "files": [file, waits, 9_999_999]})).await;
    assert_error(&taken, StatusCode::CONFLICT, "file_gone");
    assert_eq!(
        taken.body["error"]["details"]["files"],
        json!([file, 9_999_999])
    );
}

#[tokio::test]
async fn a_draft_taken_back_goes_and_stays_once_a_note_has_it() {
    let team = Team::new().await;
    let draft = |key: &str| format!("name=log.txt&key={key}&draft=true");
    let waits = team.attached(&team.bob, &draft("a-1"), b"late").await;
    let noted = team.attached(&team.bob, &draft("a-2"), b"late").await;
    let notes = format!("/v1/items/{}/notes", team.item);
    let note = json!({"text": "See the log.", "files": [noted]});
    let made = team.world.post(&team.bob, &notes, note).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);

    for (file, removed) in [(waits, true), (waits, false), (noted, false)] {
        let address = format!("{}/{file}?draft=true", team.files());
        let answer = team.world.delete(&team.bob, &address).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        assert_eq!(answer.body, json!({ "removed": removed }), "{file}");
    }
    assert_eq!(team.names(&team.bob).await, ["log.txt"]);
}

#[tokio::test]
async fn an_upload_that_gets_no_turn_is_refused_while_everything_else_is_answered() {
    let team = Team::with(HttpOptions {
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
    let (chunks, body) = slow_body();
    let slow = team.attach(&team.alice, "name=a.txt&key=a-1", body);
    let others = async {
        chunks.send(b"first ").await.unwrap();
        // A body is read in its turn alone, so there is room for more once the turn is taken.
        drop(chunks.reserve().await.unwrap());
        let crowded = team.attach(&team.bob, "name=b.txt&key=b-1", "b").await;
        assert_error(
            &crowded,
            StatusCode::SERVICE_UNAVAILABLE,
            "too_many_uploads",
        );
        assert!(team.names(&team.bob).await.is_empty());
        chunks.send(b"second").await.unwrap();
        drop(chunks);
    };
    let (slow, ()) = tokio::join!(slow, others);
    assert_eq!(slow.status, StatusCode::CREATED, "{}", slow.body);
    assert_eq!(slow.body["file"]["size"], 12);
    let after = team.attach(&team.bob, "name=b.txt&key=b-1", "b").await;
    assert_eq!(after.status, StatusCode::CREATED, "{}", after.body);
}

#[tokio::test]
async fn a_file_may_take_longer_than_another_request_and_not_forever() {
    let team = Team::with(HttpOptions {
        timeout: Duration::from_millis(300),
        files: FileTrafficOptions {
            timeout: Duration::from_millis(1500),
            ..FileTrafficOptions::default()
        },
        ..HttpOptions::default()
    })
    .await;
    let (chunks, body) = slow_body();
    let (made, ()) = tokio::join!(
        team.attach(&team.bob, "name=a.txt&key=a-1", body),
        async move {
            chunks.send(b"first ").await.unwrap();
            tokio::time::sleep(Duration::from_millis(500)).await;
            chunks.send(b"second").await.unwrap();
        }
    );
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);

    let (_never, body) = slow_body();
    let stuck = team.attach(&team.bob, "name=b.txt&key=b-1", body).await;
    assert_error(&stuck, StatusCode::SERVICE_UNAVAILABLE, "timeout");
}

#[tokio::test]
async fn a_sender_who_is_refused_can_send_the_rest_and_reads_why() {
    let version = |text| Some(Version::parse(text).unwrap());
    let team = Team::with(HttpOptions {
        versions: ClientVersions::new(version("0.4.0"), version("0.5.0")).unwrap(),
        ..HttpOptions::default()
    })
    .await;
    let (address, served) = team.world.serve().await;
    let length = 5 * 1024 * 1024;
    let token = team.bob.token.as_str();
    for (name, token, agent, status, code) in [
        ("..", token, "curl/8.5.0", 422, "invalid_request"),
        ("a.txt", "yw_unknown", "curl/8.5.0", 401, "unauthorized"),
        ("a.txt", token, "yw/0.3.9", 426, "client_too_old"),
    ] {
        let head = format!(
            "POST {}?name={name}&key=a-1 HTTP/1.1\r\nHost: yw\r\nAuthorization: Bearer {token}\r\n\
             User-Agent: {agent}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n",
            team.files(),
        );
        let mut connection = tokio::net::TcpStream::connect(address).await.unwrap();
        connection.write_all(head.as_bytes()).await.unwrap();
        for sent in 0..length / (64 * 1024) {
            let chunk = connection.write_all(&[b'a'; 64 * 1024]).await;
            chunk.unwrap_or_else(|error| panic!("{code}, after {sent} chunks: {error}"));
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
    team.world.shutdown.stop();
    served.await.unwrap();
}
