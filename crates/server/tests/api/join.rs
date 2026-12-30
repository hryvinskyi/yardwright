//! Joining a project with the link of an invitation, from a page that needs no session: what the page
//! shows before, who may ask, what every link that lets nobody join answers, and the session after.

use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use time::Duration;

use yw_server::http::HttpOptions;
use yw_server::rate_limit::LimitPolicy;
use yw_server::ui::{JOIN_COOKIE, SESSION_COOKIE};

use crate::captured::Captured;
use crate::support::{Answer, Person, World, assert_error};
use crate::ui_support::{Browser, fetch, sign_in};

/// A secret no invitation has.
const UNKNOWN: &str = "yw_zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz";

/// The page that joins, opened in a browser that has these cookies besides.
async fn opened(world: &World, held: Option<&str>) -> Browser {
    let shown = fetch(world, Method::GET, "/ui/join", held, None).await;
    assert_eq!(shown.status, StatusCode::OK, "{}", shown.text);
    assert_eq!(shown.headers[header::REFERRER_POLICY], "no-referrer");
    assert_eq!(shown.headers[header::CACHE_CONTROL], "no-store");
    let given = shown.set_cookie(JOIN_COOKIE).unwrap();
    let (_, token) = shown.text.split_once(r#" data-form-token=""#).unwrap();
    let (token, _) = token.split_once('"').unwrap();
    assert_eq!(token, given);
    let own = format!("{JOIN_COOKIE}={given}");
    Browser {
        cookie: held.map_or_else(|| own.clone(), |held| format!("{held}; {own}")),
        token: token.to_owned(),
    }
}

/// The secret of an invitation of a member that `admin` makes.
async fn invited(world: &World, admin: &Person) -> String {
    let body = json!({"role": "member"});
    let made = world.post(admin, "/v1/admin/invitations", body).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    made.body["secret"].as_str().unwrap().to_owned()
}

async fn looks(world: &World, page: &Browser, secret: &str) -> Answer {
    let body = json!({"secret": secret});
    page.script(world, Method::POST, "/ui/api/join/look", Some(body))
        .await
}

/// What the page sends to join as `handle`; `key` is the last character of its key.
fn joining(secret: &str, handle: &str, key: char) -> Value {
    json!({
        "secret": secret, "handle": handle, "display_name": "Carol of the shop",
        "key": format!("yw_{}", key.to_string().repeat(43)),
    })
}

async fn joins(world: &World, page: &Browser, body: Value) -> Answer {
    page.script(world, Method::POST, "/ui/api/join", Some(body))
        .await
}

/// The handles of the project of `who`.
async fn handles(world: &World, who: &Person) -> Vec<String> {
    let members = world.app.list_members.execute(&who.actor).await.unwrap();
    members.iter().map(|one| one.handle.to_string()).collect()
}

/// The session cookie an answer sets, as a browser sends it back.
fn session_of(answer: &Answer) -> String {
    let set = answer.headers.get_all(header::SET_COOKIE).iter();
    let session = set
        .filter_map(|line| line.to_str().ok()?.split(';').next())
        .find(|pair| pair.starts_with(&format!("{SESSION_COOKIE}=")));
    session.unwrap().to_owned()
}

#[tokio::test]
async fn whoever_has_the_link_joins_with_it_and_is_signed_in() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let secret = invited(&world, &alice).await;
    let page = opened(&world, None).await;
    let shown = looks(&world, &page, &secret).await;
    assert_eq!(shown.status, StatusCode::OK, "{}", shown.body);
    assert_eq!(
        shown.body,
        json!({
            "project": {"slug": "acme", "name": null, "colour": "gray"},
            "by": {"handle": "alice", "name": "alice"},
            "role": "member",
            "expires_at": "2026-03-09T09:00:00Z",
            "signed_in": null,
        })
    );

    let taken = joins(&world, &page, joining(&secret, "alice", 'a')).await;
    assert_error(&taken, StatusCode::CONFLICT, "handle_taken");
    let joined = joins(&world, &page, joining(&secret, "carol", 'a')).await;
    assert_eq!(joined.status, StatusCode::CREATED, "{}", joined.body);
    assert_eq!(joined.body["member"]["handle"], "carol");
    assert_eq!(joined.body["member"]["role"], "member");
    assert_eq!(joined.body["is_signed_in"], true);
    assert_eq!(handles(&world, &alice).await, ["alice", "carol"]);
    world.sign_in(joined.body["token"].as_str().unwrap()).await;
    let session = session_of(&joined);
    let board = fetch(&world, Method::GET, "/ui/kanban", Some(&session), None).await;
    assert_eq!(board.status, StatusCode::OK, "{}", board.text);
}

#[tokio::test]
async fn a_join_sent_again_with_its_key_makes_no_second_member_and_answers_a_token_that_works() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let secret = invited(&world, &alice).await;
    let page = opened(&world, None).await;
    let lost = joins(&world, &page, joining(&secret, "carol", 'a')).await;
    let again = joins(&world, &page, joining(&secret, "carol", 'a')).await;
    assert_eq!(again.status, StatusCode::CREATED, "{}", again.body);
    assert_ne!(again.body["token"], lost.body["token"]);
    assert_eq!(handles(&world, &alice).await, ["alice", "carol"]);
    world.sign_in(again.body["token"].as_str().unwrap()).await;

    // The browser may have kept the session of an answer its page never read.
    let session = session_of(&again);
    let signed_in = Browser {
        cookie: format!("{session}; {}", page.cookie),
        token: page.token.clone(),
    };
    let third = joins(&world, &signed_in, joining(&secret, "carol", 'a')).await;
    assert_eq!(third.status, StatusCode::CREATED, "{}", third.body);
}

#[tokio::test]
async fn a_tracker_login_that_somebody_types_as_they_join_is_not_theirs() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let secret = invited(&world, &alice).await;
    let page = opened(&world, None).await;
    let mut body = joining(&secret, "carol", 'a');
    body["external_login"] = json!("octo-bob");
    let joined = joins(&world, &page, body).await;
    assert_eq!(joined.status, StatusCode::CREATED, "{}", joined.body);
    assert_eq!(joined.body["member"]["external_login"], Value::Null);
}

#[tokio::test]
async fn every_link_that_lets_nobody_join_answers_alike_and_spends_from_the_allowance() {
    let world = World::with_options(HttpOptions {
        limits: LimitPolicy {
            capacity: 8,
            refill: std::time::Duration::from_secs(3600),
            ..LimitPolicy::default()
        },
        ..HttpOptions::default()
    })
    .await;
    let alice = world.project("acme", "alice").await;
    let expired = invited(&world, &alice).await;
    world.fakes.clock.advance(Duration::days(7));
    let used = invited(&world, &alice).await;
    let withdrawn = invited(&world, &alice).await;
    let live = invited(&world, &alice).await;
    let page = opened(&world, None).await;
    let joined = joins(&world, &page, joining(&used, "carol", 'a')).await;
    assert_eq!(joined.status, StatusCode::CREATED, "{}", joined.body);
    let all = world.get(&alice, "/v1/admin/invitations").await;
    let newest_two = &all.body["invitations"].as_array().unwrap()[..2];
    let id = &newest_two[1]["id"];
    let path = format!("/v1/admin/invitations/{id}");
    assert_eq!(world.delete(&alice, &path).await.status, StatusCode::OK);
    for _ in 0..9 {
        let shown = looks(&world, &page, &live).await;
        assert_eq!(shown.status, StatusCode::OK, "{}", shown.body);
    }

    let mut answers = Vec::new();
    for dead in [UNKNOWN, &expired, &used, &withdrawn] {
        answers.push(looks(&world, &page, dead).await);
        answers.push(joins(&world, &page, joining(dead, "dave", 'b')).await);
    }
    for answer in &answers {
        assert_error(answer, StatusCode::NOT_FOUND, "invitation_gone");
        assert_eq!(answer.body, answers[0].body);
        assert_eq!(answer.headers, answers[0].headers);
    }
    let locked = [
        looks(&world, &page, &live).await,
        joins(&world, &page, joining(&live, "dave", 'b')).await,
    ];
    for locked in locked {
        assert_error(&locked, StatusCode::TOO_MANY_REQUESTS, "too_many_attempts");
    }
    assert_eq!(handles(&world, &alice).await, ["alice", "carol"]);
}

#[tokio::test]
async fn a_browser_that_is_signed_in_changes_its_member_only_when_the_person_agrees() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let erin = world.project("globex", "erin").await;
    let secret = invited(&world, &alice).await;
    let elsewhere = sign_in(&world, &erin).await;
    let page = opened(&world, Some(&elsewhere.cookie)).await;
    let shown = looks(&world, &page, &secret).await;
    let signed_in = json!({"member": erin.actor.member, "handle": "erin", "project": "globex"});
    assert_eq!(shown.body["signed_in"], signed_in);
    let mut body = joining(&secret, "carol", 'a');
    for named in [
        Value::Null,
        json!({"handle": "bob", "project": "globex"}),
        json!({"handle": "erin", "project": "acme"}),
    ] {
        body["signs_out"] = named;
        let asked = joins(&world, &page, body.clone()).await;
        assert_error(&asked, StatusCode::CONFLICT, "signed_in_already");
        assert_eq!(asked.body["error"]["details"]["signed_in"], signed_in);
    }
    assert_eq!(handles(&world, &alice).await, ["alice"]);

    body["signs_out"] = json!({"handle": "erin", "project": "globex"});
    let joined = joins(&world, &page, body).await;
    assert_eq!(joined.status, StatusCode::CREATED, "{}", joined.body);
    let is_live = async |cookie: &str| {
        let path = "/ui/session";
        fetch(&world, Method::GET, path, Some(cookie), None)
            .await
            .status
            .is_success()
    };
    assert!(is_live(&session_of(&joined)).await);
    assert!(!is_live(&elsewhere.cookie).await);
}

#[tokio::test]
async fn a_request_no_page_of_this_browser_sent_neither_shows_nor_joins() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let secret = invited(&world, &alice).await;
    let page = opened(&world, None).await;
    let without_a_cookie = Browser {
        cookie: "theme=dark".to_owned(),
        token: page.token.clone(),
    };
    let of_another_page = Browser {
        cookie: page.cookie.clone(),
        token: opened(&world, None).await.token,
    };
    for page in [without_a_cookie, of_another_page] {
        let refused = [
            looks(&world, &page, &secret).await,
            joins(&world, &page, joining(&secret, "carol", 'a')).await,
        ];
        for refused in refused {
            assert_error(&refused, StatusCode::FORBIDDEN, "form_expired");
        }
    }
    assert_eq!(handles(&world, &alice).await, ["alice"]);
}

#[tokio::test]
async fn the_log_holds_no_secret_of_a_join_nor_of_a_body_that_does_not_read() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let secret = invited(&world, &alice).await;
    let page = opened(&world, None).await;
    let captured = Captured::default();
    let log = captured.listen();
    for path in ["/ui/api/join/look", "/ui/api/join"] {
        let unread = page
            .script(&world, Method::POST, path, Some(json!(secret)))
            .await;
        assert_error(&unread, StatusCode::BAD_REQUEST, "invalid_json");
    }
    looks(&world, &page, &secret).await;
    let joined = joins(&world, &page, joining(&secret, "carol", 'k')).await;
    assert_eq!(joined.status, StatusCode::CREATED, "{}", joined.body);
    drop(log);

    let text = captured.text();
    assert!(text.contains("finished processing request"), "{text}");
    let token = joined.body["token"].as_str().unwrap();
    for secret in [&*secret, token, &"k".repeat(43)] {
        assert!(!text.contains(secret), "{secret} is in {text}");
    }
}
