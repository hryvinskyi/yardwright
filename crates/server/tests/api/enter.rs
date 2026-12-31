//! Signing a browser in with a ticket that a terminal asked for: whom the page shows before, who may ask,
//! what every ticket that signs nobody in answers, and the session after.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use time::Duration;

use yw_domain::member::Role;
use yw_server::ui::{ENTER_COOKIE, JOIN_COOKIE};

use crate::captured::Captured;
use crate::support::{Answer, Person, World, assert_error};
use crate::ui_support::{Browser, fetch, is_live, opened_entrance, session_of, sign_in};

/// A ticket nobody was given.
const UNKNOWN: &str = "yw_zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz";

/// The page of a ticket, opened in a browser that has these cookies besides.
async fn opened(world: &World, held: Option<&str>) -> Browser {
    opened_entrance(world, "/ui/enter", ENTER_COOKIE, held)
        .await
        .0
}

/// The ticket that `who` asks for in their terminal.
async fn ticket(world: &World, who: &Person) -> String {
    let issued = world.post(who, "/v1/sign-in-tickets", json!({})).await;
    assert_eq!(issued.status, StatusCode::CREATED, "{}", issued.body);
    issued.body["ticket"].as_str().unwrap().to_owned()
}

async fn looks(world: &World, page: &Browser, ticket: &str) -> Answer {
    let body = json!({"ticket": ticket});
    page.script(world, Method::POST, "/ui/api/enter/look", Some(body))
        .await
}

/// Has the page sign in as `who`, a member of `acme`.
async fn enters(
    world: &World,
    page: &Browser,
    ticket: &str,
    who: &Person,
    signs_out: Value,
) -> Answer {
    let member = who.actor.member;
    let body =
        json!({"ticket": ticket, "member": member, "project": "acme", "signs_out": signs_out});
    page.script(world, Method::POST, "/ui/api/enter", Some(body))
        .await
}

#[tokio::test]
async fn a_ticket_of_a_terminal_signs_a_browser_in_as_the_same_member() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let bob = world.member(&alice, "bob", Role::Member).await;
    let issued = world.post(&bob, "/v1/sign-in-tickets", json!({})).await;
    assert_eq!(issued.status, StatusCode::CREATED, "{}", issued.body);
    assert_eq!(issued.body["expires_at"], "2026-03-02T09:01:00Z");
    let ticket = issued.body["ticket"].as_str().unwrap();
    let page = opened(&world, None).await;
    let shown = looks(&world, &page, ticket).await;
    assert_eq!(shown.status, StatusCode::OK, "{}", shown.body);
    assert_eq!(
        shown.body,
        json!({
            "by": "terminal",
            "members": [{
                "member": bob.actor.member, "handle": "bob", "name": "bob",
                "project": {"slug": "acme", "name": null, "colour": "gray"},
            }],
            "signed_in": null,
        })
    );
    let entered = enters(&world, &page, ticket, &bob, Value::Null).await;
    assert_eq!(entered.status, StatusCode::OK, "{}", entered.body);
    assert_eq!(entered.body, json!({"member": bob.actor.member}));
    let session = session_of(&entered);
    let now = fetch(&world, Method::GET, "/ui/", Some(&session), None).await;
    assert_eq!(now.member(), bob.actor.member.to_string());
}

#[tokio::test]
async fn the_page_leads_only_to_a_page_of_this_service() {
    let world = World::new().await;
    for (asked, leads) in [
        ("?next=%2Fui%2Fkanban%2Fitems%2F7", "/ui/kanban/items/7"),
        ("?next=%2F%2Fexample.com%2Fui%2F", "/ui/"),
        ("", "/ui/"),
    ] {
        let path = format!("/ui/enter{asked}");
        let (_, shown) = opened_entrance(&world, &path, ENTER_COOKIE, None).await;
        let next = format!(r#" data-next="{leads}""#);
        assert!(shown.text.contains(&next), "{asked}: {}", shown.text);
    }
}

#[tokio::test]
async fn every_ticket_that_signs_nobody_in_answers_alike_and_spends_from_the_allowance() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let bob = world.member(&alice, "bob", Role::Member).await;
    let carol = world.member(&alice, "carol", Role::Member).await;
    let expired = ticket(&world, &bob).await;
    world.fakes.clock.advance(Duration::minutes(1));
    let used = ticket(&world, &bob).await;
    let of_an_old_token = ticket(&world, &carol).await;
    let replaced = ticket(&world, &alice).await;
    let live = ticket(&world, &alice).await;
    let page = opened(&world, None).await;
    let entered = enters(&world, &page, &used, &bob, Value::Null).await;
    assert_eq!(entered.status, StatusCode::OK, "{}", entered.body);
    let path = "/v1/admin/members/carol/tokens";
    let rotated = world.post(&alice, path, json!({})).await;
    assert!(rotated.status.is_success(), "{}", rotated.body);
    for _ in 0..11 {
        let shown = looks(&world, &page, &live).await;
        assert_eq!(shown.status, StatusCode::OK, "{}", shown.body);
    }

    let mut answers = Vec::new();
    for (dead, who) in [
        (UNKNOWN, &bob),
        (&expired, &bob),
        (&used, &bob),
        (&replaced, &alice),
        (&of_an_old_token, &carol),
    ] {
        answers.push(looks(&world, &page, dead).await);
        answers.push(enters(&world, &page, dead, who, Value::Null).await);
    }
    for answer in &answers {
        assert_error(answer, StatusCode::NOT_FOUND, "ticket_gone");
        assert_eq!(answer.body, answers[0].body);
        assert_eq!(answer.headers, answers[0].headers);
    }
    for locked in [
        looks(&world, &page, &live).await,
        enters(&world, &page, &live, &alice, Value::Null).await,
    ] {
        assert_error(&locked, StatusCode::TOO_MANY_REQUESTS, "too_many_attempts");
    }
}

#[tokio::test]
async fn a_browser_goes_over_to_another_member_only_when_the_person_agrees() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let erin = world.project("globex", "erin").await;
    let elsewhere = sign_in(&world, &erin).await;
    let page = opened(&world, Some(&elsewhere.cookie)).await;
    let ticket = ticket(&world, &alice).await;
    let shown = looks(&world, &page, &ticket).await;
    let signed_in = json!({"member": erin.actor.member, "handle": "erin", "project": "globex"});
    assert_eq!(shown.body["signed_in"], signed_in);
    for named in [Value::Null, json!({"handle": "erin", "project": "acme"})] {
        let asked = enters(&world, &page, &ticket, &alice, named).await;
        assert_error(&asked, StatusCode::CONFLICT, "signed_in_already");
        assert_eq!(asked.body["error"]["details"]["signed_in"], signed_in);
    }
    assert!(is_live(&world, &elsewhere.cookie).await);

    let agreed = json!({"handle": "erin", "project": "globex"});
    let entered = enters(&world, &page, &ticket, &alice, agreed).await;
    assert_eq!(entered.status, StatusCode::OK, "{}", entered.body);
    assert!(is_live(&world, &session_of(&entered)).await);
    assert!(!is_live(&world, &elsewhere.cookie).await);
}

#[tokio::test]
async fn a_request_no_page_of_a_ticket_sent_neither_shows_nor_signs_in() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let ticket = ticket(&world, &alice).await;
    let (of_another_page, _) = opened_entrance(&world, "/ui/join", JOIN_COOKIE, None).await;
    for refused in [
        looks(&world, &of_another_page, &ticket).await,
        enters(&world, &of_another_page, &ticket, &alice, Value::Null).await,
    ] {
        assert_error(&refused, StatusCode::FORBIDDEN, "form_expired");
    }
}

#[tokio::test]
async fn the_log_holds_no_ticket_nor_a_body_that_does_not_read() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let captured = Captured::default();
    let log = captured.listen();
    let ticket = ticket(&world, &alice).await;
    let page = opened(&world, None).await;
    for path in ["/ui/api/enter/look", "/ui/api/enter"] {
        let unread = page
            .script(&world, Method::POST, path, Some(json!(ticket)))
            .await;
        assert_error(&unread, StatusCode::BAD_REQUEST, "invalid_json");
    }
    looks(&world, &page, &ticket).await;
    let entered = enters(&world, &page, &ticket, &alice, Value::Null).await;
    assert_eq!(entered.status, StatusCode::OK, "{}", entered.body);
    drop(log);

    let text = captured.text();
    assert!(text.contains("finished processing request"), "{text}");
    let (_, session) = session_of(&entered)
        .split_once('=')
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .unwrap();
    for secret in [&ticket, &session] {
        assert!(!text.contains(secret), "{secret} is in {text}");
    }
}
