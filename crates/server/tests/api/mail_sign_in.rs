//! Signing a browser in with a link sent by mail: what the sign-in page says to whoever asks for one, which
//! letter goes, whom its link lets in, and what a member settles about their address in the browser.

use std::net::TcpListener;
use std::time::Duration as Wait;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use time::Duration;

use yw_app::ports::{Clock, Store};
use yw_app::records::{ChannelRecord, ChannelState};
use yw_domain::member::Role;
use yw_domain::notify::{ChannelAddress, ChannelKind, MailAddress};
use yw_fake_endpoints::{Mail, unreachable};
use yw_notify::SmtpSettings;
use yw_server::config::NotifyConfig;
use yw_server::ui::{ENTER_COOKIE, LOGIN_COOKIE};

use crate::captured::Captured;
use crate::support::{Answer, Endpoints, PUBLIC_URL, Person, World, assert_error, code_in};
use crate::ui_support::{Browser, Page, fetch, form, opened_entrance, session_of, sign_in};

/// The address of a member in the tests that need one alone.
const BOBS: &str = "bob@example.com";

/// Types `mail` into the page to sign in at `address` and asks for a link.
async fn asks_at(world: &World, address: &str, mail: &str) -> Page {
    let shown = fetch(world, Method::GET, address, None, None).await;
    let nonce = shown.set_cookie(LOGIN_COOKIE).unwrap();
    let cookie = format!("{LOGIN_COOKIE}={nonce}");
    let filled = form(&[("csrf", &nonce), ("mail", mail)]);
    fetch(world, Method::POST, address, Some(&cookie), Some(filled)).await
}

async fn asks(world: &World, mail: &str) -> Page {
    asks_at(world, "/ui/login", mail).await
}

/// The page without what differs by the browser it was drawn for and the address typed.
fn words_of(page: &Page, mail: &str) -> String {
    page.text.replace(&page.form_token(), "").replace(mail, "")
}

/// The mails the server received, once there are as many as `count`.
async fn mails(endpoints: &Endpoints, count: usize) -> Vec<Mail> {
    for _ in 0..500 {
        let mails = endpoints.smtp.mails();
        if mails.len() >= count {
            assert_eq!(mails.len(), count, "{mails:?}");
            return mails;
        }
        tokio::time::sleep(Wait::from_millis(10)).await;
    }
    panic!("{:?} are not {count}", endpoints.smtp.mails());
}

/// The link of a mail, which stands on a line of its own.
fn link_in(mail: &Mail) -> String {
    let text = mail.data.replace("=\r\n", "").replace("=3D", "=");
    let link = text.lines().find(|line| line.starts_with("https://"));
    link.unwrap_or_else(|| panic!("no link in {text}"))
        .to_owned()
}

/// Has a link to `address` sign `who` in.
async fn lets_in(world: &World, who: &Person, address: &str) {
    let now = world.fakes.clock.now();
    let state = ChannelState::Confirmed {
        address: ChannelAddress::parse(ChannelKind::Email, address).unwrap(),
        at: now,
        signs_in: true,
    };
    let record = ChannelRecord {
        member: who.actor.member,
        kind: ChannelKind::Email,
        state,
        created_at: now,
    };
    let mut tx = world.store.begin().await.unwrap();
    tx.put_channel(who.actor.project, &record).await.unwrap();
    tx.commit().await.unwrap();
}

/// A world whose mail server is at this port of this computer.
async fn with_mail_server_at(port: u16) -> World {
    let config = Endpoints::start().config();
    let config = NotifyConfig {
        email: config.email.map(|email| SmtpSettings {
            host: "127.0.0.1".to_owned(),
            port,
            ..email
        }),
        ..config
    };
    World::with_notify(&config).await
}

/// What the browser reads or changes about the address of whoever is signed in in it.
async fn mail_of(world: &World, browser: &Browser, method: Method, body: Option<Value>) -> Answer {
    browser.script(world, method, "/ui/api/me/mail", body).await
}

#[tokio::test]
async fn a_member_who_confirmed_their_address_and_allowed_it_signs_in_with_a_link_sent_there() {
    let (world, endpoints) = World::with_channels().await;
    let alice = world.project("acme", "alice").await;
    let bob = world.member(&alice, "bob", Role::Member).await;
    let settings = sign_in(&world, &bob).await;
    let stands = |state: &str, signs_in: bool| {
        json!({
            "kind": "email", "offered": true, "address": BOBS, "state": state,
            "signs_in": signs_in, "may_change": true,
        })
    };
    let set = mail_of(
        &world,
        &settings,
        Method::PUT,
        Some(json!({"address": BOBS})),
    )
    .await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);
    let mut pending = stands("pending", false);
    pending["expires_at"] = json!("2026-03-02T09:15:00Z");
    assert_eq!(set.body, pending);
    let sent = mails(&endpoints, 1).await;
    let code = code_in(sent[0].data.split("\r\n\r\n").nth(1).unwrap());
    let steps = [
        (Method::POST, "/confirm", json!({"code": code}), false),
        (
            Method::PUT,
            "/signs-in",
            json!({"signs_in": true, "address": BOBS}),
            true,
        ),
    ];
    for (method, path, body, signs_in) in steps {
        let path = format!("/ui/api/me/mail{path}");
        let done = settings.script(&world, method, &path, Some(body)).await;
        assert_eq!(done.status, StatusCode::OK, "{path}: {}", done.body);
        assert_eq!(done.body, stands("confirmed", signs_in), "{path}");
    }

    let leading = "/ui/login?next=%2Fui%2Fkanban%2Fitems%2F7";
    let asked = asks_at(&world, leading, " Bob@Example.com ").await;
    assert_eq!(asked.status, StatusCode::OK);
    assert!(
        asked.text.contains("a link is on its way"),
        "{}",
        asked.text
    );
    let sent = mails(&endpoints, 2).await;
    assert_eq!(sent[1].to, [BOBS]);
    let link = link_in(&sent[1]);
    let path = link.strip_prefix(PUBLIC_URL).unwrap();
    let (path, ticket) = path.split_once('#').unwrap();
    let (page, shown) = opened_entrance(&world, path, ENTER_COOKIE, None).await;
    for said in [r#"data-by="mail""#, r#"data-next="/ui/kanban/items/7""#] {
        assert!(shown.text.contains(said), "{said}: {}", shown.text);
    }
    let looked = json!({"ticket": ticket});
    let looked = page
        .script(&world, Method::POST, "/ui/api/enter/look", Some(looked))
        .await;
    assert_eq!(looked.status, StatusCode::OK, "{}", looked.body);
    assert_eq!(looked.body["by"], "mail");
    let chosen = json!({"ticket": ticket, "member": bob.actor.member, "project": "acme"});
    let entered = page
        .script(&world, Method::POST, "/ui/api/enter", Some(chosen))
        .await;
    assert_eq!(entered.status, StatusCode::OK, "{}", entered.body);
    let now = fetch(
        &world,
        Method::GET,
        "/ui/",
        Some(&session_of(&entered)),
        None,
    )
    .await;
    assert_eq!(now.member(), bob.actor.member.to_string());
}

#[tokio::test]
async fn an_address_that_signs_nobody_in_is_answered_as_one_that_does_and_gets_no_letter() {
    let (world, endpoints) = World::with_channels().await;
    let alice = world.project("acme", "alice").await;
    lets_in(&world, &alice, "alice@example.com").await;
    let strangers = asks(&world, "erin@example.com").await;
    let members = asks(&world, "alice@example.com").await;
    assert_eq!(strangers.status, members.status);
    assert_eq!(
        words_of(&strangers, "erin@example.com"),
        words_of(&members, "alice@example.com")
    );
    let sent = mails(&endpoints, 1).await;
    assert_eq!(sent[0].to, ["alice@example.com"]);
}

#[tokio::test]
async fn an_address_in_two_projects_lets_the_person_choose_and_nobody_in_before_they_do() {
    let (world, endpoints) = World::with_channels().await;
    let bob = world.project("acme", "bob").await;
    let robert = world.project("globex", "robert").await;
    for who in [&bob, &robert] {
        lets_in(&world, who, BOBS).await;
    }
    asks(&world, BOBS).await;
    let link = link_in(&mails(&endpoints, 1).await[0]);
    let (_, ticket) = link.split_once('#').unwrap();
    let (page, _) = opened_entrance(&world, "/ui/enter?by=mail", ENTER_COOKIE, None).await;
    let looked = json!({"ticket": ticket});
    let looked = page
        .script(&world, Method::POST, "/ui/api/enter/look", Some(looked))
        .await;
    let members = looked.body["members"].as_array().unwrap();
    let named: Vec<_> = members
        .iter()
        .map(|one| (&one["handle"], &one["project"]["slug"]))
        .collect();
    assert_eq!(
        named,
        [
            (&json!("bob"), &json!("acme")),
            (&json!("robert"), &json!("globex"))
        ]
    );

    let enters = async |body: Value| {
        page.script(&world, Method::POST, "/ui/api/enter", Some(body))
            .await
    };
    let unchosen = enters(json!({"ticket": ticket})).await;
    assert_error(
        &unchosen,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_request",
    );
    let chosen = json!({"ticket": ticket, "member": robert.actor.member, "project": "globex"});
    let entered = enters(chosen).await;
    assert_eq!(entered.status, StatusCode::OK, "{}", entered.body);
    assert_eq!(entered.body, json!({"member": robert.actor.member}));
}

#[tokio::test]
async fn too_many_requests_from_one_place_wait_and_a_text_that_is_no_address_counts_for_none() {
    let (world, endpoints) = World::with_channels().await;
    let alice = world.project("acme", "alice").await;
    lets_in(&world, &alice, "alice@example.com").await;
    let typo = asks(&world, "alice@example").await;
    assert_eq!(typo.status, StatusCode::OK);
    for said in ["That is no mail address", r#"value="alice@example""#] {
        assert!(typo.text.contains(said), "{said}: {}", typo.text);
    }
    for who in ["bob", "carol", "dave", "erin", "mallory"] {
        let asked = asks(&world, &format!("{who}@example.com")).await;
        assert_eq!(asked.status, StatusCode::OK, "{who}");
    }
    for mail in ["alice@example.com", "nobody@example.com"] {
        let late = asks(&world, mail).await;
        assert_eq!(late.status, StatusCode::TOO_MANY_REQUESTS, "{mail}");
        assert!(late.text.contains("try again in 2 min."), "{}", late.text);
    }
    // The next letter that goes is the first one.
    let bob = world.member(&alice, "bob", Role::Member).await;
    lets_in(&world, &bob, BOBS).await;
    let bobs = MailAddress::parse(BOBS).unwrap();
    let asking = world.app.sign_in_by_mail.ask(&bobs, "/ui/enter");
    asking.await.unwrap();
    assert_eq!(mails(&endpoints, 1).await[0].to, [BOBS]);
}

#[tokio::test]
async fn an_address_typed_into_a_page_that_stood_open_too_long_stays_in_its_field() {
    let (world, _endpoints) = World::with_channels().await;
    let filled = form(&[("csrf", "another"), ("mail", BOBS)]);
    let late = fetch(&world, Method::POST, "/ui/login", None, Some(filled)).await;
    assert_eq!(late.status, StatusCode::FORBIDDEN);
    for said in ["This sign-in form expired", &format!(r#"value="{BOBS}""#)] {
        assert!(late.text.contains(said), "{said}: {}", late.text);
    }
    assert!(!late.text.contains("aria-invalid"), "{}", late.text);
}

#[tokio::test]
async fn a_server_without_mail_says_nothing_of_it_and_takes_no_address() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let shown = fetch(&world, Method::GET, "/ui/login", None, None).await;
    let asked = asks(&world, "alice@example.com").await;
    for page in [&shown, &asked] {
        assert_eq!(page.status, StatusCode::OK);
        assert!(page.text.contains(r#"name="token""#), "{}", page.text);
        assert!(!page.text.contains(r#"name="mail""#), "{}", page.text);
        assert!(!page.text.contains("on its way"), "{}", page.text);
    }
    let settings = sign_in(&world, &alice).await;
    let read = mail_of(&world, &settings, Method::GET, None).await;
    assert_eq!(read.body["offered"], false, "{}", read.body);
    let body = json!({"address": "alice@example.com"});
    let refused = mail_of(&world, &settings, Method::PUT, Some(body)).await;
    assert_error(&refused, StatusCode::CONFLICT, "channel_unavailable");
}

#[tokio::test]
async fn whoever_signed_in_long_ago_takes_the_sign_in_back_but_does_not_allow_it() {
    let (world, _endpoints) = World::with_channels().await;
    let alice = world.project("acme", "alice").await;
    lets_in(&world, &alice, "alice@example.com").await;
    let settings = sign_in(&world, &alice).await;
    world.fakes.clock.advance(Duration::minutes(15));
    let signs_in = async |body: Value| {
        settings
            .script(&world, Method::PUT, "/ui/api/me/mail/signs-in", Some(body))
            .await
    };
    let taken_back = signs_in(json!({"signs_in": false})).await;
    assert_eq!(taken_back.status, StatusCode::OK, "{}", taken_back.body);
    assert_eq!(taken_back.body["signs_in"], false);
    assert_eq!(taken_back.body["may_change"], false);
    let allows = json!({"signs_in": true, "address": "alice@example.com"});
    let refused = signs_in(allows).await;
    assert_error(&refused, StatusCode::FORBIDDEN, "sign_in_again");
    // Whoever allows it says for which address.
    let unnamed = signs_in(json!({"signs_in": true})).await;
    assert_error(
        &unnamed,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_request",
    );
    let removed = mail_of(&world, &settings, Method::DELETE, None).await;
    assert_eq!(removed.status, StatusCode::OK, "{}", removed.body);
    assert_eq!(removed.body["state"], "none");
}

#[tokio::test]
async fn nobody_waits_for_a_mail_server_that_does_not_answer() {
    // It takes the connection and says nothing.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let world = with_mail_server_at(silent.local_addr().unwrap().port()).await;
    let alice = world.project("acme", "alice").await;
    lets_in(&world, &alice, "alice@example.com").await;
    let asking = asks(&world, "alice@example.com");
    let asked = tokio::time::timeout(Wait::from_secs(2), asking).await;
    let asked = asked.unwrap();
    assert!(asked.text.contains("on its way"), "{}", asked.text);
}

#[tokio::test]
async fn the_log_says_why_a_letter_did_not_go_and_to_nobody_s_address() {
    let world = with_mail_server_at(unreachable().unwrap().port()).await;
    let alice = world.project("acme", "alice").await;
    lets_in(&world, &alice, "alice@example.com").await;
    let captured = Captured::default();
    let log = captured.listen();
    asks(&world, "alice@example.com").await;
    let not_sent = "a link to sign in was not sent";
    for _ in 0..500 {
        if captured.text().contains(not_sent) {
            break;
        }
        tokio::time::sleep(Wait::from_millis(10)).await;
    }
    drop(log);
    let text = captured.text();
    let line = text.lines().find(|line| line.contains(not_sent)).unwrap();
    assert!(line.contains(r#""reason":"refused""#), "{line}");
    assert!(!text.contains("alice@example.com"), "{text}");
}
