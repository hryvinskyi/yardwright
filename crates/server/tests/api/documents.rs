//! The documents of a project through the router: written, read in every version, changed by their paragraphs,
//! moved, removed and brought back; who may do that, and what a request has to say.

use axum::body::Body;
use axum::http::{HeaderMap, Method, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};

use yw_domain::member::Role;
use yw_server::http::HttpOptions;

use crate::support::{Answer, PEER, Person, World, assert_error, request};

const DOCUMENT: &str = "/v1/knowledge/document";

/// alice (admin) and bob (member) in a project that keeps its documents.
struct Base {
    world: World,
    alice: Person,
    bob: Person,
}

impl Base {
    async fn new() -> Self {
        let options = HttpOptions {
            trial_knowledge: true,
            ..HttpOptions::default()
        };
        let world = World::with_options(options).await;
        let alice = world.project("acme", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        world.settings(&alice, switched(true)).await;
        Self { world, alice, bob }
    }

    async fn put(&self, who: &Person, query: &str, content: &str) -> Answer {
        let path = format!("{DOCUMENT}?{query}");
        self.world.put_text(who, &path, content).await
    }

    /// Writes a new document as alice, and answers its version.
    async fn begin(&self, path: &str, content: &str) -> u64 {
        let query = format!(
            "path={path}&key={}",
            path.to_lowercase().replace(['/', '.'], "-")
        );
        let made = self.put(&self.alice, &query, content).await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
        number(&made.body["version"])
    }

    async fn act(&self, who: &Person, what: &str, body: Value) -> Value {
        let path = format!("/v1/knowledge/{what}");
        done(self.world.post(who, &path, body).await)
    }

    async fn read(&self, who: &Person, what: &str) -> Value {
        done(self.world.get(who, &format!("/v1/knowledge/{what}")).await)
    }

    /// What `GET` of a content answers, as it came.
    async fn content(&self, who: &Person, what: &str) -> (HeaderMap, String) {
        let path = format!("/v1/knowledge/{what}");
        let asked = request(Method::GET, &path, Some(&who.token), None);
        let answer = self.world.open(asked).await;
        assert_eq!(answer.status(), StatusCode::OK);
        let (parts, body) = answer.into_parts();
        let body = body.collect().await.unwrap().to_bytes();
        (parts.headers, String::from_utf8(body.to_vec()).unwrap())
    }
}

fn switched(is_on: bool) -> Value {
    json!({"knowledge": {"enabled": is_on}})
}

#[track_caller]
fn done(answer: Answer) -> Value {
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    answer.body
}

fn number(value: &Value) -> u64 {
    value.as_u64().unwrap()
}

#[tokio::test]
async fn a_document_is_written_read_moved_removed_and_brought_back_with_all_its_versions() {
    let base = Base::new().await;
    let first = base.begin("Notes/Plan.md", "One\n\nTwo\n").await;
    let other = base.begin("Plan.md", "Other\n").await;
    base.begin("Index.md", "[[Notes/Plan]]\n").await;

    let (headers, text) = base
        .content(&base.bob, "document/content?path=Notes/Plan.md")
        .await;
    assert_eq!(text, "One\n\nTwo\n");
    assert_eq!(headers["yw-version"], first.to_string().as_str());
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    let saved = headers[header::CONTENT_DISPOSITION].to_str().unwrap();
    assert!(
        saved.starts_with("attachment; filename=\"Plan.md\""),
        "{saved}"
    );

    let found = base
        .read(&base.bob, "document/paragraphs?path=Notes/Plan.md&skip=1")
        .await;
    assert_eq!(found["left_out"], 0);
    let two = &found["paragraphs"][0];
    assert_eq!(two["text"], "Two");
    let edit = json!({
        "path": "Notes/Plan.md",
        "key": "edit",
        "edits": [
            {"do": "replace", "fingerprint": two["fingerprint"], "text": "Two, his"},
            {"do": "under", "headings": [], "text": "Three"},
        ],
    });
    let edited = base.act(&base.bob, "document/edit", edit).await;
    assert_eq!(edited["outcome"], "written");

    let second = &edited["version"];
    let moved = json!({"path": "Notes/Plan.md", "to": "Ideas.md", "from": second});
    let moved = base.act(&base.alice, "document/move", moved).await;
    assert_eq!(moved["document"]["path"], "Ideas.md");
    assert_eq!(moved["left_name"]["others"][0]["path"], "Plan.md");

    let id = &moved["document"]["id"];
    let removed = json!({"id": id, "from": moved["version"]});
    let removed = base.act(&base.bob, "document/remove", removed).await;
    assert!(removed["document"]["removed_at"].is_string());
    let gone = base
        .read(&base.bob, "documents?removed=true&folder=Notes")
        .await;
    assert_eq!(gone, json!({"documents": []}));
    let gone = base.read(&base.bob, "documents?removed=true").await;
    assert_eq!(gone["documents"][0]["document"]["id"], *id);

    let back = json!({
        "id": id,
        "from": removed["version"],
        "version": first,
        "to": "Notes/Back.md",
    });
    let back = base.act(&base.bob, "document/restore", back).await;
    assert_eq!(back["document"]["path"], "Notes/Back.md");
    assert_eq!(back["led_elsewhere"], json!([]));

    let history = format!("document/history?id={id}&limit=3");
    let history = base.read(&base.alice, &history).await;
    let earlier = format!("document/history?id={id}&before={}", history["next"]);
    let earlier = base.read(&base.alice, &earlier).await;
    let versions = [&history["versions"], &earlier["versions"]];
    let told: Vec<_> = versions
        .iter()
        .flat_map(|versions| versions.as_array().unwrap())
        .map(|version| {
            let cause = version["cause"]["kind"].as_str().unwrap();
            (cause, version["authors"][0]["member"].as_str().unwrap())
        })
        .collect();
    let expected = [
        ("went_back", "bob"),
        ("removed", "bob"),
        ("moved", "alice"),
        ("edited", "bob"),
        ("written", "alice"),
    ];
    assert_eq!(told, expected);

    let erase = json!({"id": id, "versions": [second]});
    let erased = base.act(&base.alice, "document/erase", erase).await;
    // The move and the removal hold the same.
    let expected = json!({"erased": [second], "held_elsewhere": 2, "conflicts": []});
    assert_eq!(erased, expected);
    let facts = format!("document?id={id}&version={second}");
    let facts = base.read(&base.bob, &facts).await;
    assert_eq!(facts["shown"].get("sha256"), None);
    assert_eq!(facts["role"], "living");
    let content = format!("{DOCUMENT}/content?id={id}&version={second}");
    let content = base.world.get(&base.bob, &content).await;
    assert_error(&content, StatusCode::GONE, "text_erased");
    let elsewhere = format!("{DOCUMENT}?id={id}&version={other}");
    let elsewhere = base.world.get(&base.bob, &elsewhere).await;
    assert_error(
        &elsewhere,
        StatusCode::UNPROCESSABLE_ENTITY,
        "version_elsewhere",
    );
}

#[tokio::test]
async fn an_edition_that_stands_against_another_one_is_read_and_taken() {
    let base = Base::new().await;
    let from = base.begin("a.txt", "One\n").await;
    let hers = format!("path=a.txt&key=hers&from={from}");
    done(base.put(&base.alice, &hers, "Hers\n").await);
    let his = format!("path=a.txt&key=his&from={from}");
    let sent = done(base.put(&base.bob, &his, "His\n").await);
    assert_eq!(sent["outcome"], "unchanged");

    let listed = base.read(&base.alice, "conflicts?path=a.txt").await;
    let conflict = &listed["conflicts"][0];
    assert_eq!(conflict["id"], sent["conflicts"][0]["id"]);
    assert_eq!(conflict["authors"], json!([{"member": "bob"}]));
    assert_eq!(conflict["editions"]["kind"], "file");
    let id = &conflict["id"];
    let (headers, text) = base
        .content(&base.alice, &format!("conflicts/{id}/content"))
        .await;
    assert_eq!(text, "His\n");
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");

    let settle = format!("conflicts/{id}/settle");
    let taken = base.act(&base.alice, &settle, json!({"end": "taken"}));
    assert_eq!(taken.await["outcome"], "written");
    let (_, text) = base.content(&base.bob, "document/content?path=a.txt").await;
    assert_eq!(text, "His\n");
    let open = base.read(&base.bob, "conflicts").await;
    assert_eq!(open, json!({"conflicts": []}));
    let all = base.read(&base.bob, "conflicts?settled=true").await;
    assert_eq!(all["conflicts"][0]["settled_by"], "alice");
}

/// Every route, with a request that names the document `a.md`, its first version and a conflict.
fn requests(version: u64) -> Vec<(Method, String, Option<Value>)> {
    let get = |path: &str| (Method::GET, format!("/v1/knowledge/{path}"), None);
    let post = |path: &str, body: Value| {
        let path = format!("/v1/knowledge/{path}");
        (Method::POST, path, Some(body))
    };
    let edits = json!([{"do": "under", "headings": [], "text": "More"}]);
    vec![
        get("documents"),
        get("document?path=a.md"),
        get("document/content?path=a.md"),
        get("document/paragraphs?path=a.md"),
        get("document/history?path=a.md"),
        get("conflicts?path=a.md"),
        get("conflicts/7/content"),
        (
            Method::PUT,
            format!("{DOCUMENT}?path=a.md&key=k&from={version}"),
            Some(json!("text")),
        ),
        post(
            "document/edit",
            json!({"path": "a.md", "key": "e", "edits": edits}),
        ),
        post(
            "document/move",
            json!({"path": "a.md", "to": "b.md", "from": version}),
        ),
        post("document/remove", json!({"path": "a.md", "from": version})),
        post("document/restore", json!({"path": "a.md", "from": version})),
        post(
            "document/erase",
            json!({"path": "a.md", "versions": [version]}),
        ),
        post("conflicts/7/settle", json!({"end": "dropped"})),
    ]
}

impl Base {
    async fn call(&self, who: &Person, of: &(Method, String, Option<Value>)) -> Answer {
        let (method, path, body) = of.clone();
        let body = body.map(|body| body.to_string());
        let asked = request(method, &path, Some(&who.token), body);
        self.world.send(asked, PEER).await
    }
}

#[tokio::test]
async fn the_documents_are_for_the_people_of_their_project_alone() {
    let base = Base::new().await;
    let version = base.begin("a.md", "One\n").await;
    let importer = base.world.member(&base.alice, "sync", Role::Importer).await;
    let erin = base.world.project("globex", "erin").await;
    base.world.settings(&erin, switched(true)).await;
    let gone = base.world.member(&base.alice, "carol", Role::Member).await;
    let removed = base
        .world
        .delete(&base.alice, "/v1/admin/members/carol")
        .await;
    assert_eq!(removed.status, StatusCode::OK, "{}", removed.body);

    for of in &requests(version) {
        let refused = base.call(&importer, of).await;
        assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");
        let elsewhere = base.call(&erin, of).await;
        if of.1.ends_with("/documents") {
            assert_eq!(elsewhere.body, json!({"documents": []}));
        } else {
            assert_error(&elsewhere, StatusCode::NOT_FOUND, "not_found");
        }
    }
    // Writing takes a caller in another way than the other routes do.
    let write = format!("{DOCUMENT}?path=a.md&key=k&from={version}");
    let refused = [
        base.world
            .get(&gone, &format!("{DOCUMENT}?path=a.md"))
            .await,
        base.world.put_text(&gone, &write, "text").await,
    ];
    for refused in &refused {
        assert_error(refused, StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let erase = json!({"path": "a.md", "versions": [version]});
    let path = format!("{DOCUMENT}/erase");
    let erase = base.world.post(&base.bob, &path, erase).await;
    assert_error(&erase, StatusCode::FORBIDDEN, "forbidden");

    for (who, sees) in [(&base.bob, true), (&importer, false)] {
        let events = base.world.get(who, "/v1/events").await;
        let events = events.body["events"].as_array().unwrap();
        let is_told = events.iter().any(|one| one["kind"] == "document_changed");
        assert_eq!(is_told, sees);
    }
}

#[tokio::test]
async fn nothing_of_the_documents_is_served_while_the_knowledge_base_is_off_and_all_is_there_after()
{
    let base = Base::new().await;
    let version = base.begin("a.md", "One\n").await;
    base.world.settings(&base.alice, switched(false)).await;
    for of in &requests(version) {
        let refused = base.call(&base.alice, of).await;
        assert_error(&refused, StatusCode::CONFLICT, "knowledge_off");
    }
    base.world.settings(&base.alice, switched(true)).await;
    let (_, text) = base.content(&base.bob, "document/content?path=a.md").await;
    assert_eq!(text, "One\n");
}

#[tokio::test]
async fn a_request_that_says_too_little_or_something_else_is_refused_by_the_name_of_the_field() {
    let base = Base::new().await;
    let version = base.begin("a.md", "One\n").await;
    let too_high = u64::MAX;
    for (path, field) in [
        ("documents?limit=1001", "limit"),
        ("documents?limit=0", "limit"),
        ("documents?after=0", "after"),
        ("documents?folder=../a", "folder"),
        ("document", "path"),
        ("document?path=a/../b.md", "path"),
        ("document?path=a.md&id=1", "id"),
        (&format!("document?id={too_high}"), "id"),
        ("document?path=a.md&version=0", "version"),
        ("document/history?path=a.md&limit=101", "limit"),
        ("conflicts?limit=101", "limit"),
    ] {
        let path = format!("/v1/knowledge/{path}");
        let refused = base.world.get(&base.bob, &path).await;
        assert_error(
            &refused,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
        );
        assert_eq!(refused.body["error"]["details"]["field"], field, "{path}");
    }
    let edit = |edits: Value| json!({"path": "a.md", "key": "e", "edits": edits});
    for (path, body, field) in [
        ("document/edit", edit(json!([])), "edits"),
        (
            "document/edit",
            edit(json!([{"do": "remove", "fingerprint": "abc"}])),
            "fingerprint",
        ),
        (
            "document/move",
            json!({"path": "a.md", "to": "b.md"}),
            "from",
        ),
        (
            "document/move",
            json!({"path": "a.md", "from": version}),
            "to",
        ),
        ("document/remove", json!({"path": "a.md"}), "from"),
        (
            "document/remove",
            json!({"path": "a.md", "from": version, "run": "mine"}),
            "run",
        ),
        ("document/restore", json!({"path": "a.md"}), "from"),
        (
            "document/erase",
            json!({"path": "a.md", "versions": []}),
            "versions",
        ),
        ("conflicts/7/settle", json!({}), "end"),
    ] {
        let path = format!("/v1/knowledge/{path}");
        let refused = base.world.post(&base.alice, &path, body).await;
        assert_error(
            &refused,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
        );
        assert_eq!(refused.body["error"]["details"]["field"], field, "{path}");
    }
    let refused = base.put(&base.bob, "path=b.md", "One\n").await;
    assert_eq!(refused.body["error"]["details"]["field"], "key");
}

#[tokio::test]
async fn a_document_that_is_too_large_is_refused_with_the_limit_of_its_kind() {
    let base = Base::new().await;
    let (note, file) = (1024 * 1024, 10 * 1024 * 1024);
    for (name, size, most) in [
        ("a.md", note, None),
        ("b.md", note + 1, Some(note)),
        ("c.txt", note + 1, None),
        ("d.txt", file + 1, Some(file)),
    ] {
        let path = format!("{DOCUMENT}?path={name}&key={}", name.replace('.', "-"));
        // The sender does not say how long it is.
        let chunks =
            futures_util::stream::iter(vec!["x".repeat(size / 2), "x".repeat(size - size / 2)]);
        let chunks = futures_util::StreamExt::map(chunks, Ok::<_, std::convert::Infallible>);
        let mut asked = request(Method::PUT, &path, Some(&base.bob.token), None);
        *asked.body_mut() = Body::from_stream(chunks);
        let answer = base.world.send(asked, PEER).await;
        match most {
            None => assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.body),
            Some(most) => {
                assert_error(&answer, StatusCode::PAYLOAD_TOO_LARGE, "document_too_large");
                assert_eq!(answer.body["error"]["details"]["most"], most);
            }
        }
    }
}

#[tokio::test]
async fn a_text_written_while_away_comes_back_beside_what_others_wrote() {
    let base = Base::new().await;
    let first = base.begin("Plan.md", "One\n\nTwo\n").await;
    let query = format!("path=Plan.md&key=others&from={first}");
    let others = done(base.put(&base.alice, &query, "One of alice\n\nTwo\n").await);
    let returns = |key: &str| json!({"path": "Plan.md", "key": key, "text": "One\n\nTwo of bob\n", "base": "One\n\nTwo\n"});
    let back = base
        .act(&base.bob, "document/rejoin", returns("back"))
        .await;
    assert!(
        number(&back["version"]) > number(&others["version"]),
        "{back}"
    );
    let (_, text) = base
        .content(&base.bob, "document/content?path=Plan.md")
        .await;
    assert_eq!(text, "One of alice\n\nTwo of bob\n");

    let mut two = returns("two");
    two["from"] = json!(first);
    let path = format!("{DOCUMENT}/rejoin");
    let refused = base.world.post(&base.bob, &path, two).await;
    assert_error(
        &refused,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_request",
    );
    assert_eq!(refused.body["error"]["details"]["field"], "base");
}
