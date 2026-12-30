//! The people of a project through the router: an admin changes a role, reads what a member holds, and
//! invites, by a link alone or by mail as well; and what of it goes through a signed-in page.

use std::net::TcpListener;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use time::Duration;

use yw_fake_endpoints::unreachable;
use yw_notify::SmtpSettings;
use yw_server::config::NotifyConfig;
use yw_server::http::HttpOptions;
use yw_server::stream::StreamOptions;

use crate::support::{Answer, Endpoints, PUBLIC_URL, Person, World, assert_error};
use crate::ui_support::{claim, sign_in, team};

/// Asks for an invitation as `who`.
async fn invite(world: &World, who: &Person, body: Value) -> Answer {
    world.post(who, "/v1/admin/invitations", body).await
}

/// The invitations of the project of `admin`, as they are listed.
async fn listed(world: &World, admin: &Person) -> Answer {
    let listed = world.get(admin, "/v1/admin/invitations").await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.body);
    listed
}

#[tokio::test]
async fn a_member_made_an_admin_is_one_with_their_next_request() {
    let (world, alice, bob) = team().await;
    let refused = world.get(&bob, "/v1/admin/invitations").await;
    assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");

    let patch = async |body: Value| {
        let path = "/v1/admin/members/bob";
        world
            .call(Method::PATCH, path, Some(&alice.token), Some(body))
            .await
    };
    let promoted = patch(json!({"role": "admin", "was": "member"})).await;
    assert_eq!(promoted.status, StatusCode::OK, "{}", promoted.body);
    assert_eq!(
        promoted.body,
        json!({"member": {
            "handle": "bob", "display_name": "bob", "external_login": null, "role": "admin",
        }, "invitations_withdrawn": 0})
    );
    listed(&world, &bob).await;

    let late = patch(json!({"role": "member", "was": "member"})).await;
    assert_error(&late, StatusCode::CONFLICT, "role_changed_meanwhile");
    assert_eq!(late.body["error"]["details"], json!({"now": "admin"}));
    let no_role_of_a_person = patch(json!({"role": "importer", "was": "admin"})).await;
    assert_error(
        &no_role_of_a_person,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_request",
    );
}

#[tokio::test]
async fn an_admin_reads_what_goes_with_a_member_before_they_remove_them() {
    let (world, alice, bob) = team().await;
    let session = world.session(&bob, "desk").await;
    let item = world.item(&bob, None, "Invoices").await;
    claim(&world, &bob, session, item, json!(["api:billing"])).await;

    let held = world.get(&alice, "/v1/admin/members/bob/holdings").await;
    assert_eq!(held.status, StatusCode::OK, "{}", held.body);
    assert_eq!(
        held.body,
        json!({
            "items": 1, "slots": [], "worktrees": 0, "runs_at_work": 0, "saved_texts": 0,
            "invitations": 0,
        })
    );
    let nobody = world.get(&alice, "/v1/admin/members/dave/holdings").await;
    assert_error(&nobody, StatusCode::NOT_FOUND, "not_found");
}

#[tokio::test]
async fn an_invitation_shows_its_secret_once_and_is_listed_until_it_is_withdrawn_and_after() {
    let (world, alice, _bob) = team().await;
    let made = invite(&world, &alice, json!({"role": "admin"})).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    assert_eq!(made.body["mail"], Value::Null);
    let secret = made.body["secret"].as_str().unwrap();
    let open = json!({
        "id": made.body["invitation"]["id"], "role": "admin", "by": "alice", "state": "open",
        "made_at": "2026-03-02T09:00:00Z", "expires_at": "2026-03-09T09:00:00Z",
        "ended_at": null, "used_by": null, "mailed_to": null,
    });
    assert_eq!(made.body["invitation"], open);

    let list = listed(&world, &alice).await;
    assert_eq!(list.body, json!({"invitations": [open]}));
    assert!(!list.body.to_string().contains(secret), "{}", list.body);

    let path = format!("/v1/admin/invitations/{}", open["id"]);
    let withdrawn = world.delete(&alice, &path).await;
    assert_eq!(withdrawn.status, StatusCode::OK, "{}", withdrawn.body);
    assert_eq!(withdrawn.body["invitation"]["state"], "withdrawn");
    assert_eq!(
        withdrawn.body["invitation"]["ended_at"],
        "2026-03-02T09:00:00Z"
    );

    invite(&world, &alice, json!({"role": "member"})).await;
    world.fakes.clock.advance(Duration::days(7));
    let list = listed(&world, &alice).await;
    let states: Vec<&Value> = list.body["invitations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| &one["state"])
        .collect();
    assert_eq!(states, ["expired", "withdrawn"]);
}

#[tokio::test]
async fn an_invitation_by_mail_says_who_invites_where_as_what_until_when_and_how() {
    let (world, endpoints) = World::with_channels().await;
    let alice = world.project("acme", "alice").await;
    let body = json!({"role": "member", "email": "carol@example.com"});
    let made = invite(&world, &alice, body).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    assert_eq!(made.body["mail"], "sent");
    assert_eq!(made.body["invitation"]["mailed_to"], "carol@example.com");

    let [mail] = endpoints.smtp.mails().try_into().unwrap();
    assert_eq!(mail.to, ["carol@example.com"]);
    let secret = made.body["secret"].as_str().unwrap();
    let text = mail.data.replace("=\r\n", "");
    for said in [
        "Subject: alice invites you to acme on yw",
        "as a member",
        "until 2026-03-09 09:00 UTC",
        &format!("{PUBLIC_URL}/ui/join#{secret}"),
    ] {
        assert!(text.contains(said), "{said}: {text}");
    }
}

#[tokio::test]
async fn an_invitation_stands_when_its_mail_cannot_go_out_and_the_answer_says_so() {
    let nowhere = unreachable().unwrap();
    let endpoints = Endpoints::start();
    let config = endpoints.config();
    let config = NotifyConfig {
        email: config.email.map(|email| SmtpSettings {
            host: nowhere.ip().to_string(),
            port: nowhere.port(),
            ..email
        }),
        ..config
    };
    let world = World::with_notify(&config).await;
    let alice = world.project("acme", "alice").await;
    let body = json!({"role": "member", "email": "carol@example.com"});
    let made = invite(&world, &alice, body.clone()).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    assert_eq!(made.body["mail"], json!({"not_sent": "unavailable"}));
    assert!(made.body["secret"].is_string(), "{}", made.body);

    let without_mail = World::new().await;
    let alice = without_mail.project("acme", "alice").await;
    let refused = invite(&without_mail, &alice, body).await;
    assert_error(&refused, StatusCode::CONFLICT, "mail_off");
    let none = listed(&without_mail, &alice).await;
    assert_eq!(none.body, json!({"invitations": []}));
}

/// The time a request may take where the mail server never answers.
const SHORT: std::time::Duration = std::time::Duration::from_secs(1);

#[tokio::test]
async fn a_mail_server_that_never_answers_costs_the_admin_no_link() {
    // It takes the connection and says nothing.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoints = Endpoints::start();
    let config = endpoints.config();
    let config = NotifyConfig {
        email: config.email.map(|email| SmtpSettings {
            host: "127.0.0.1".to_owned(),
            port: silent.local_addr().unwrap().port(),
            ..email
        }),
        ..config
    };
    let options = HttpOptions {
        timeout: SHORT,
        ..HttpOptions::default()
    };
    let world = World::composed(options, StreamOptions::default(), Some(&config)).await;
    let alice = world.project("acme", "alice").await;
    let body = json!({"role": "member", "email": "carol@example.com"});
    let made = invite(&world, &alice, body).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    assert_eq!(made.body["mail"], json!({"not_sent": "unavailable"}));
    assert!(made.body["secret"].is_string(), "{}", made.body);
}

#[tokio::test]
async fn an_admin_manages_the_people_of_their_project_from_its_page() {
    let (world, alice, bob) = team().await;
    let browser = sign_in(&world, &alice).await;
    let asks = async |method: Method, path: &str, body: Option<Value>| {
        let path = format!("/ui/api/project{path}");
        let answer = browser.script(&world, method, &path, body).await;
        assert!(answer.status.is_success(), "{path}: {}", answer.body);
        answer.body
    };
    let role = json!({"role": "admin", "was": "member"});
    let changed = asks(Method::PATCH, "/members/bob", Some(role)).await;
    assert_eq!(changed["member"]["role"], "admin");
    let held = asks(Method::GET, "/members/bob/holdings", None).await;
    assert_eq!(held["items"], 0);
    let added = json!({"handle": "board", "display_name": "The board", "role": "importer"});
    let added = asks(Method::POST, "/members", Some(added)).await;
    assert_eq!(added["member"]["role"], "importer");
    let rotated = asks(Method::POST, "/members/bob/tokens", None).await;
    let token = rotated["token"].as_str().unwrap();
    assert_ne!(token, bob.token);
    world.sign_in(token).await;

    let made = asks(
        Method::POST,
        "/invitations",
        Some(json!({"role": "member"})),
    )
    .await;
    let id = &made["invitation"]["id"];
    let withdrawn = asks(Method::DELETE, &format!("/invitations/{id}"), None).await;
    assert_eq!(withdrawn["invitation"]["state"], "withdrawn");
    let all = asks(Method::GET, "/invitations", None).await;
    assert_eq!(all["invitations"], json!([withdrawn["invitation"]]));
    let removed = asks(Method::DELETE, "/members/bob", None).await;
    assert_eq!(removed["member"]["handle"], "bob");
}

/// What manages the people of a project from its page, each with a body that would be refused for its
/// content.
fn routes() -> [(Method, &'static str, Option<Value>); 8] {
    [
        (Method::POST, "/members", Some(json!({}))),
        (Method::PATCH, "/members/alice", Some(json!({}))),
        (Method::DELETE, "/members/alice", None),
        (Method::GET, "/members/alice/holdings", None),
        (Method::POST, "/members/alice/tokens", None),
        (Method::GET, "/invitations", None),
        (Method::POST, "/invitations", Some(json!({}))),
        (Method::DELETE, "/invitations/abc", None),
    ]
}

#[tokio::test]
async fn the_page_of_somebody_who_is_no_admin_manages_nobody() {
    let (world, _alice, bob) = team().await;
    let page = sign_in(&world, &bob).await;
    for (method, path, body) in routes() {
        let path = format!("/ui/api/project{path}");
        let answer = page.script(&world, method, &path, body).await;
        assert_error(&answer, StatusCode::FORBIDDEN, "forbidden");
    }
}
