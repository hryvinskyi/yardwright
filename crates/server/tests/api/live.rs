//! Documents that people have open, over real connections: who may open one, what one writes that the others get,
//! what is stored when it is said to be, and how a document or a connection is closed.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error, Message as Frame};

use yw_app::public_url::PublicUrl;
use yw_domain::member::Role;
use yw_joint_text::{JointText, Message, Put, Writer};
use yw_server::http::HttpOptions;
use yw_server::live::{LiveDocuments, LiveOptions};
use yw_server::serve::SHUTDOWN_GRACE;

use crate::support::{Person, World, assert_error};
use crate::ui_support::sign_in;

/// How long a test waits for what has to come.
const SOON: Duration = Duration::from_secs(10);

const TEXT: &str = "One\n\nTwo\n";

/// alice (admin) and bob (member) in a project with one note, served over a real port.
struct Base {
    world: World,
    live: LiveDocuments,
    address: SocketAddr,
    alice: Person,
    bob: Person,
    document: u64,
}

impl Base {
    async fn new(options: LiveOptions) -> Self {
        let trial = HttpOptions {
            trial_knowledge: true,
            ..HttpOptions::default()
        };
        let (world, live) = World::with_options(trial).await.with_live(options);
        let alice = world.project("acme", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        world.settings(&alice, switched(true)).await;
        let path = "/v1/knowledge/document?path=Plan.md&key=first";
        let made = world.put_text(&alice, path, TEXT).await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
        let (address, _) = world.serve().await;
        Self {
            world,
            live,
            address,
            alice,
            bob,
            document: made.body["document"]["id"].as_u64().unwrap(),
        }
    }

    async fn ticket(&self, who: &Person) -> String {
        let answer = self.world.post(who, "/v1/live/ticket", json!({})).await;
        assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.body);
        answer.body["ticket"].as_str().unwrap().to_owned()
    }

    async fn connect(&self, who: &Person) -> Line {
        let protocols = format!("yw.live.1, yw.ticket.{}", self.ticket(who).await);
        let mut line = Line {
            socket: asked(self.address, &protocols, None).await.unwrap(),
            texts: BTreeMap::new(),
        };
        line.told("welcome").await;
        line
    }

    /// Opens the note on a new connection, under the number `writer`.
    async fn opens(&self, who: &Person, writer: u64) -> Line {
        let mut line = self.connect(who).await;
        line.say(
            &json!({"kind": "open", "channel": 1, "document": self.document, "writer": writer}),
        )
        .await;
        line.told("opened").await;
        line.take_text(1, writer).await;
        line
    }

    /// The note as a reader of the base finds it once all that was written live is a version.
    async fn settled(&self) -> String {
        self.world.fakes.clock.advance(time::Duration::minutes(1));
        self.world
            .app
            .gather_live_documents
            .execute()
            .await
            .unwrap();
        let path = "/v1/knowledge/document/content?path=Plan.md";
        let asked = crate::support::request(Method::GET, path, Some(&self.alice.token), None);
        let answer = self.world.open(asked).await;
        let body = axum::body::to_bytes(answer.into_body(), usize::MAX).await;
        String::from_utf8(body.unwrap().to_vec()).unwrap()
    }
}

fn switched(is_on: bool) -> Value {
    json!({"knowledge": {"enabled": is_on}})
}

type Socket = WebSocketStream<TcpStream>;

/// Asks for a connection with these protocols, as a page of `origin` when one is given.
async fn asked(
    address: SocketAddr,
    protocols: &str,
    origin: Option<&str>,
) -> Result<Socket, (StatusCode, Value)> {
    let mut request = format!("ws://{address}/v1/live")
        .into_client_request()
        .unwrap();
    let headers = request.headers_mut();
    headers.insert("sec-websocket-protocol", protocols.parse().unwrap());
    if let Some(origin) = origin {
        headers.insert("origin", origin.parse().unwrap());
    }
    let stream = TcpStream::connect(address).await.unwrap();
    match tokio_tungstenite::client_async(request, stream).await {
        Ok((socket, answer)) => {
            assert_eq!(answer.headers()["sec-websocket-protocol"], "yw.live.1");
            Ok(socket)
        }
        Err(Error::Http(answer)) => {
            let body = answer.body().as_deref().unwrap_or_default();
            let body = serde_json::from_slice(body).unwrap_or(Value::Null);
            Err((answer.status(), body))
        }
        Err(error) => panic!("{error}"),
    }
}

/// A program that has documents open.
struct Line {
    socket: Socket,
    texts: BTreeMap<u32, JointText>,
}

impl Line {
    async fn say(&mut self, words: &Value) {
        let frame = Frame::text(words.to_string());
        self.socket.send(frame).await.unwrap();
    }

    async fn send(&mut self, channel: u32, message: &Message) {
        let frame = Frame::binary(message.bytes(channel));
        self.socket.send(frame).await.unwrap();
    }

    /// The next message, but for the questions whether it is there; `None` once the connection ended.
    async fn next(&mut self) -> Option<Frame> {
        loop {
            let next = tokio::time::timeout(SOON, self.socket.next()).await;
            match next.expect("something should have come") {
                Some(Ok(Frame::Ping(_) | Frame::Pong(_))) => {}
                Some(Ok(Frame::Close(_)) | Err(_)) | None => return None,
                Some(Ok(frame)) => return Some(frame),
            }
        }
    }

    /// The next thing of this kind that is told in words. What comes of the texts before it is put into them.
    async fn told(&mut self, kind: &str) -> Value {
        loop {
            match self.next().await.expect("the connection ended") {
                Frame::Text(words) => {
                    let words: Value = serde_json::from_str(&words).unwrap();
                    if words["kind"] == kind {
                        return words;
                    }
                    assert_ne!(words["kind"], "closed", "{words}");
                }
                frame => self.hear(&frame),
            }
        }
    }

    fn hear(&self, frame: &Frame) {
        let Frame::Binary(bytes) = frame else {
            return;
        };
        let (channel, message) = Message::read(bytes).unwrap();
        if let (Some(text), Message::Missing(change) | Message::Change(change)) =
            (self.texts.get(&channel), message)
        {
            text.put_all([change.as_slice()]).unwrap();
        }
    }

    /// Takes the whole text of a document that was just opened.
    async fn take_text(&mut self, channel: u32, writer: u64) {
        let Some(Frame::Binary(bytes)) = self.next().await else {
            panic!("the text should have come");
        };
        let (_, Message::Missing(state)) = Message::read(&bytes).unwrap() else {
            panic!("the text should have come first");
        };
        let text = JointText::kept(&state, [], Writer::of(writer)).unwrap();
        self.texts.insert(channel, text);
        self.asked(channel).await;
        self.send(channel, &Message::Missing(vec![0, 0])).await;
        assert_eq!(self.told("kept").await["count"], 1);
    }

    /// Waits until the server asks what it is missing of the text.
    async fn asked(&mut self, channel: u32) {
        loop {
            if let Frame::Binary(bytes) = self.next().await.expect("the connection ended")
                && let Ok((of, Message::AskMissing(_))) = Message::read(&bytes)
                && of == channel
            {
                return;
            }
        }
    }

    fn says(&self, channel: u32) -> String {
        self.texts[&channel].text().unwrap()
    }

    /// Waits until the text says this.
    async fn comes_to_say(&mut self, channel: u32, words: &str) {
        while self.says(channel) != words {
            let frame = self.next().await.expect("the connection ended");
            self.hear(&frame);
        }
    }

    async fn types(&mut self, channel: u32, at: usize, words: &str) {
        let put = Put {
            at: at..at,
            text: words.to_owned(),
        };
        let change = self.texts[&channel].replace(&[put]).unwrap().unwrap();
        self.send(channel, &Message::Change(change)).await;
    }

    /// Everything that is told in words until the connection ends.
    async fn told_until_it_ends(&mut self) -> Vec<Value> {
        let mut told = Vec::new();
        while let Some(frame) = self.next().await {
            if let Frame::Text(words) = frame {
                told.push(serde_json::from_str(&words).unwrap());
            }
        }
        told
    }
}

#[tokio::test]
async fn what_one_writes_the_others_get_and_every_change_made_elsewhere_reaches_them_all() {
    let base = Base::new(LiveOptions::default()).await;
    let mut alice = base.opens(&base.alice, 101).await;
    let mut bob = base.opens(&base.bob, 202).await;
    let people = loop {
        let told = alice.told("people").await;
        if told["people"].as_array().unwrap().len() == 2 {
            break told["people"].clone();
        }
    };
    assert_eq!(
        people,
        json!([
            {"writer": 101, "handle": "alice", "name": "alice"},
            {"writer": 202, "handle": "bob", "name": "bob"},
        ])
    );

    alice.types(1, 3, " of alice").await;
    assert_eq!(
        alice.told("kept").await,
        json!({"kind": "kept", "channel": 1, "count": 2})
    );
    bob.comes_to_say(1, "One of alice\n\nTwo\n").await;

    assert_eq!(base.settled().await, "One of alice\n\nTwo\n");
    let version = bob.told("version").await;
    let sha256 = version["sha256"].as_str().unwrap();
    assert_eq!(sha256.len(), 64, "{version}");

    let path = format!(
        "/v1/knowledge/document?path=Plan.md&key=second&from={}",
        version["version"]
    );
    let put = base
        .world
        .put_text(&base.bob, &path, "One of alice\n\nTwo of bob\n")
        .await;
    assert_eq!(put.status, StatusCode::OK, "{}", put.body);
    for line in [&mut alice, &mut bob] {
        line.comes_to_say(1, "One of alice\n\nTwo of bob\n").await;
    }
    let body = json!({"path": "Plan.md", "to": "Old/Plan.md", "from": put.body["version"]});
    let moved = base
        .world
        .post(&base.bob, "/v1/knowledge/document/move", body)
        .await;
    assert_eq!(moved.status, StatusCode::OK, "{}", moved.body);
    assert_eq!(alice.told("moved").await["path"], "Old/Plan.md");

    base.world.settings(&base.alice, switched(false)).await;
    assert_eq!(bob.told_closed(1).await, "knowledge_off");
}

impl Line {
    /// Why the document of the channel was closed.
    async fn told_closed(&mut self, channel: u32) -> String {
        loop {
            if let Frame::Text(words) = self.next().await.expect("the connection ended") {
                let words: Value = serde_json::from_str(&words).unwrap();
                if words["kind"] == "closed" {
                    assert_eq!(words["channel"], channel, "{words}");
                    return words["code"].as_str().unwrap().to_owned();
                }
            }
        }
    }
}

#[tokio::test]
async fn whoever_lost_the_connection_goes_on_with_what_they_wrote_without_it() {
    let base = Base::new(LiveOptions::default()).await;
    let mut alice = base.opens(&base.alice, 101).await;
    let opened = {
        let mut again = base.connect(&base.alice).await;
        again
            .say(&json!({"kind": "open", "channel": 1, "document": base.document, "writer": 102}))
            .await;
        again.told("opened").await
    };
    let text = alice.texts.remove(&1).unwrap();
    let known = text.known().unwrap();
    let sha256 = {
        use sha2::Digest;
        format!("{:x}", sha2::Sha256::digest(TEXT))
    };
    drop(alice);
    let put = Put {
        at: 0..0,
        text: "Zero\n\n".to_owned(),
    };
    text.replace(&[put]).unwrap();

    let mut again = base.connect(&base.alice).await;
    again
        .say(&json!({
            "kind": "open", "channel": 7, "document": base.document, "writer": 101, "held": {
                "lineage": opened["lineage"], "writer": opened["writer"],
                "known": BASE64_STANDARD.encode(known.bytes()),
                "confirmed": {"sha256": sha256, "version": opened["version"]},
                "versions": [opened["version"]], "unsent": true, "away": 5,
            },
        }))
        .await;
    again.told("opened").await;
    again
        .send(7, &Message::Missing(text.since(&known).unwrap()))
        .await;
    again.told("kept").await;
    assert_eq!(base.settled().await, format!("Zero\n\n{TEXT}"));
}

#[tokio::test]
async fn a_ticket_opens_one_connection_for_the_people_of_a_project_with_a_knowledge_base() {
    let base = Base::new(LiveOptions::default()).await;
    let ticket = base.ticket(&base.bob).await;
    let protocols = format!("yw.ticket.{ticket}, yw.live.1");
    let first = asked(base.address, &protocols, None).await;
    assert!(first.is_ok());
    for refused in [protocols.as_str(), "yw.live.1"] {
        let (status, body) = asked(base.address, refused, None).await.unwrap_err();
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    }
    let later = format!("yw.live.9, yw.ticket.{}", base.ticket(&base.bob).await);
    let (status, body) = asked(base.address, &later, None).await.unwrap_err();
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], "protocol_unsupported");
    assert_eq!(body["error"]["details"]["protocols"], json!(["yw.live.1"]));

    let plain = base.world.get(&base.bob, "/v1/live").await;
    assert_error(&plain, StatusCode::UPGRADE_REQUIRED, "upgrade_required");
    let feeder = base
        .world
        .member(&base.alice, "feeder", Role::Importer)
        .await;
    let refused = base.world.post(&feeder, "/v1/live/ticket", json!({})).await;
    assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");
    base.world.settings(&base.alice, switched(false)).await;
    let off = base
        .world
        .post(&base.bob, "/v1/live/ticket", json!({}))
        .await;
    assert_error(&off, StatusCode::CONFLICT, "knowledge_off");
}

#[tokio::test]
async fn a_browser_connects_from_a_page_of_yw_alone() {
    let named = LiveOptions {
        public_url: Some(PublicUrl::parse("https://yw.example.com").unwrap()),
        ..LiveOptions::default()
    };
    for (options, own) in [
        (named, Some("https://yw.example.com")),
        (LiveOptions::default(), None),
    ] {
        let base = Base::new(options).await;
        let browser = sign_in(&base.world, &base.bob).await;
        let host = format!("http://{}", base.address);
        let own = own.unwrap_or(&host);
        for (origin, may) in [
            (Some(own), true),
            (Some("https://evil.example.net"), false),
            (None, false),
        ] {
            let path = "/ui/api/live/ticket";
            let answer = browser.script(&base.world, Method::POST, path, None).await;
            assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.body);
            let ticket = answer.body["ticket"].as_str().unwrap();
            let protocols = format!("yw.live.1, yw.ticket.{ticket}");
            let connected = asked(base.address, &protocols, origin).await;
            match connected {
                Ok(_) => assert!(may, "{origin:?}"),
                Err((status, _)) => {
                    assert!(!may, "{origin:?}");
                    assert_eq!(status, StatusCode::UNAUTHORIZED);
                }
            }
        }
    }
}

#[tokio::test]
async fn nothing_is_stored_of_somebody_whose_token_was_revoked() {
    let base = Base::new(LiveOptions::default()).await;
    let mut alice = base.opens(&base.alice, 101).await;
    let mut bob = base.opens(&base.bob, 202).await;
    let prefix = &base.bob.token["yw_".len().."yw_".len() + 8];
    let path = format!("/v1/admin/tokens/{prefix}");
    let revoked = base.world.delete(&base.alice, &path).await;
    assert!(
        revoked.status.is_success(),
        "{} {}",
        revoked.status,
        revoked.body
    );
    bob.types(1, 0, "Bob was here. ").await;
    let told = bob.told_until_it_ends().await;
    assert_eq!(
        told.last().unwrap(),
        &json!({"kind": "closed", "code": "signed_out"})
    );
    assert!(told.iter().all(|told| told["kind"] != "kept"), "{told:?}");
    alice.types(1, 3, " of alice").await;
    alice.told("kept").await;
    assert_eq!(alice.says(1), "One of alice\n\nTwo\n");
    assert_eq!(base.settled().await, "One of alice\n\nTwo\n");
}

#[tokio::test]
async fn a_server_that_stops_stores_and_tells_what_it_was_given() {
    let slow = LiveOptions {
        beat: Duration::from_secs(3600),
        ..LiveOptions::default()
    };
    let base = Base::new(slow).await;
    let mut alice = base.opens(&base.alice, 101).await;
    alice.types(1, 3, " of alice").await;
    // The answer to a later question shows that the room has taken what came before it.
    let here = [1, 101, 1, 2, b'{', b'}'];
    alice.send(1, &Message::Presence(here.to_vec())).await;
    alice.send(1, &Message::AskPresence).await;
    alice.told_of_presence().await;
    base.world.shutdown.stop();
    let told = alice.told_until_it_ends().await;
    assert_eq!(
        told,
        [
            json!({"kind": "kept", "channel": 1, "count": 2}),
            json!({"kind": "closed", "channel": 1, "code": "stopping"}),
            json!({"kind": "closed", "code": "stopping"}),
        ]
    );
    tokio::time::timeout(SOON, base.live.ended()).await.unwrap();
    assert_eq!(base.settled().await, "One of alice\n\nTwo\n");
}

impl Line {
    /// Waits for the places of people that were asked for.
    async fn told_of_presence(&mut self) {
        loop {
            if let Frame::Binary(bytes) = self.next().await.expect("the connection ended")
                && let Ok((_, Message::Presence(_))) = Message::read(&bytes)
            {
                return;
            }
        }
    }
}

#[tokio::test]
async fn a_connection_gets_no_more_than_its_share() {
    let small = LiveOptions {
        connections_of_member: 1,
        documents_of_connection: 1,
        messages_a_second: 2,
        ..LiveOptions::default()
    };
    let base = Base::new(small).await;
    let mut alice = base.opens(&base.alice, 101).await;
    let mut second = Line {
        socket: {
            let protocols = format!("yw.live.1, yw.ticket.{}", base.ticket(&base.alice).await);
            asked(base.address, &protocols, None).await.unwrap()
        },
        texts: BTreeMap::new(),
    };
    assert_eq!(
        second.told_until_it_ends().await,
        [json!({"kind": "closed", "code": "too_many_connections"})]
    );
    let other = json!({"kind": "open", "channel": 2, "document": base.document, "writer": 102});
    alice.say(&other).await;
    assert_eq!(alice.told_closed(2).await, "too_many_documents");
    for _ in 0..8 {
        alice.say(&json!({"kind": "something_later"})).await;
    }
    let told = alice.told_until_it_ends().await;
    assert_eq!(
        told.last().unwrap(),
        &json!({"kind": "closed", "code": "too_fast"})
    );
}

#[tokio::test]
async fn documents_that_do_not_exist_take_no_place_from_those_that_do() {
    let small = LiveOptions {
        documents: 2,
        ..LiveOptions::default()
    };
    let base = Base::new(small).await;
    let mut bob = base.connect(&base.bob).await;
    for channel in [1, 2] {
        let open = json!({"kind": "open", "channel": channel, "document": 900 + channel, "writer": channel});
        bob.say(&open).await;
        assert_eq!(bob.told_closed(channel).await, "not_found");
    }
    let mut alice = base.connect(&base.alice).await;
    let soon = tokio::time::Instant::now() + SOON;
    for channel in 1.. {
        let open = json!({"kind": "open", "channel": channel, "document": base.document, "writer": channel});
        alice.say(&open).await;
        let Some(Frame::Text(words)) = alice.next().await else {
            panic!("an answer should have come");
        };
        let words: Value = serde_json::from_str(&words).unwrap();
        if words["kind"] == "opened" {
            return;
        }
        assert_eq!(words["code"], "too_many_documents");
        assert!(tokio::time::Instant::now() < soon, "there is no place");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test]
async fn the_server_has_as_many_connections_and_a_member_as_many_documents_as_they_may() {
    let small = LiveOptions {
        connections: 2,
        documents_of_member: 1,
        ..LiveOptions::default()
    };
    let base = Base::new(small).await;
    let _alice = base.opens(&base.alice, 101).await;
    let mut again = base.connect(&base.alice).await;
    let open = json!({"kind": "open", "channel": 1, "document": base.document, "writer": 102});
    again.say(&open).await;
    assert_eq!(again.told_closed(1).await, "too_many_documents");
    let protocols = format!("yw.live.1, yw.ticket.{}", base.ticket(&base.bob).await);
    let mut bob = Line {
        socket: asked(base.address, &protocols, None).await.unwrap(),
        texts: BTreeMap::new(),
    };
    assert_eq!(
        bob.told_until_it_ends().await,
        [json!({"kind": "closed", "code": "too_many_connections"})]
    );
}

#[tokio::test]
async fn only_the_first_thing_that_a_program_brings_may_be_as_long_as_a_whole_text() {
    let base = Base::new(LiveOptions::default()).await;
    let long = |brings: fn(Vec<u8>) -> Message, text: &JointText| {
        let put = Put {
            at: 0..0,
            text: "a".repeat(2 * 1024 * 1024 + 1),
        };
        brings(text.replace(&[put]).unwrap().unwrap())
    };
    let mut alice = base.connect(&base.alice).await;
    let open = json!({"kind": "open", "channel": 1, "document": base.document, "writer": 101});
    alice.say(&open).await;
    alice.asked(1).await;
    let own = JointText::begun("", Writer::of(101)).unwrap();
    alice.send(1, &long(Message::Missing, &own)).await;
    assert_eq!(alice.told_closed(1).await, "document_too_large");

    let mut bob = base.opens(&base.bob, 202).await;
    let message = long(Message::Missing, &bob.texts[&1]);
    bob.send(1, &message).await;
    let told = bob.told_until_it_ends().await;
    assert_eq!(told.last().unwrap()["code"], "malformed");
}

#[tokio::test]
async fn whoever_takes_too_little_of_what_is_sent_is_closed() {
    let small = LiveOptions {
        most_waiting: 4096,
        ..LiveOptions::default()
    };
    let base = Base::new(small).await;
    let mut alice = base.opens(&base.alice, 101).await;
    let mut bob = base.opens(&base.bob, 202).await;
    alice.types(1, 0, &"a".repeat(5000)).await;
    let told = bob.told_until_it_ends().await;
    assert_eq!(told.last().unwrap()["code"], "too_slow");
    assert_eq!(alice.told("kept").await["count"], 2);
}

#[tokio::test]
async fn a_server_stops_in_time_though_somebody_takes_nothing() {
    let base = Base::new(LiveOptions::default()).await;
    let mut alice = base.opens(&base.alice, 101).await;
    let _silent = base.opens(&base.bob, 202).await;
    for _ in 0..8 {
        alice.types(1, 0, &"a".repeat(600_000)).await;
        alice.told("kept").await;
        let all = Put {
            at: 0..600_000,
            text: String::new(),
        };
        let cut = alice.texts[&1].replace(&[all]).unwrap().unwrap();
        alice.send(1, &Message::Change(cut)).await;
        alice.told("kept").await;
    }
    base.world.shutdown.stop();
    let ended = tokio::time::timeout(SHUTDOWN_GRACE, base.live.ended()).await;
    assert!(ended.is_ok(), "the server would be cut off");
}

#[tokio::test]
async fn whoever_signs_out_hears_no_more_though_they_write_nothing() {
    let base = Base::new(LiveOptions {
        look_again: Duration::from_millis(100),
        ..LiveOptions::default()
    })
    .await;
    let browser = sign_in(&base.world, &base.bob).await;
    let path = "/ui/api/live/ticket";
    let answer = browser.script(&base.world, Method::POST, path, None).await;
    let ticket = answer.body["ticket"].as_str().unwrap();
    let protocols = format!("yw.live.1, yw.ticket.{ticket}");
    let own = format!("http://{}", base.address);
    let mut line = Line {
        socket: asked(base.address, &protocols, Some(&own)).await.unwrap(),
        texts: BTreeMap::new(),
    };
    line.told("welcome").await;
    line.say(&json!({"kind": "open", "channel": 1, "document": base.document, "writer": 202}))
        .await;
    line.told("opened").await;
    line.take_text(1, 202).await;
    browser
        .post(&base.world, "/ui/logout", &[("csrf", &browser.token)])
        .await;
    let told = line.told_until_it_ends().await;
    assert_eq!(told.last().unwrap()["code"], "signed_out");
}

#[tokio::test]
async fn whoever_has_a_document_open_hears_that_it_was_removed() {
    let base = Base::new(LiveOptions::default()).await;
    let mut bob = base.opens(&base.bob, 202).await;
    let known = base
        .world
        .get(&base.alice, "/v1/knowledge/document?path=Plan.md")
        .await;
    let body = json!({"path": "Plan.md", "from": known.body["document"]["version"]});
    let removed = base
        .world
        .post(&base.alice, "/v1/knowledge/document/remove", body)
        .await;
    assert_eq!(removed.status, StatusCode::OK, "{}", removed.body);
    assert_eq!(bob.told_closed(1).await, "document_removed");
}

#[tokio::test]
async fn a_connection_that_says_what_is_no_message_is_closed() {
    let base = Base::new(LiveOptions::default()).await;
    let open = |channel: u32, writer: u64| json!({"kind": "open", "channel": channel, "document": base.document, "writer": writer});
    let too_high = open(1, 1 << 60);
    for frame in [
        Frame::text("no words of this protocol"),
        Frame::binary(vec![1, 9, 9]),
        Frame::text(too_high.to_string()),
    ] {
        let mut line = base.connect(&base.alice).await;
        line.socket.send(frame).await.unwrap();
        let told = line.told_until_it_ends().await;
        assert_eq!(told, [json!({"kind": "closed", "code": "malformed"})]);
    }
    let mut line = base.opens(&base.bob, 202).await;
    line.say(&json!({"kind": "close", "channel": 1})).await;
    line.say(&open(1, 202)).await;
    let told = line.told_until_it_ends().await;
    assert_eq!(
        told.last().unwrap()["code"],
        "malformed",
        "a channel is used once"
    );
}

#[tokio::test]
async fn a_connection_of_which_nothing_is_heard_is_closed() {
    let base = Base::new(LiveOptions {
        ping: Duration::from_millis(50),
        silence: Duration::from_millis(200),
        ..LiveOptions::default()
    })
    .await;
    // It reads nothing, so it answers no question whether it is there.
    let mut silent = base.connect(&base.bob).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let ended = tokio::time::timeout(SOON, silent.told_until_it_ends()).await;
    assert!(ended.is_ok(), "the connection should have ended");
}
