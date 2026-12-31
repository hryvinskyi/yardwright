//! Files in the browser: sent through its door, read at their own address under its session, and
//! named where the item is shown.

use std::convert::Infallible;
use std::time::Duration as StdDuration;

use axum::body::{Body, Bytes};
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use time::Duration;

use yw_server::file_answer::FILE_SECURITY_POLICY;
use yw_server::file_traffic::FileTrafficOptions;
use yw_server::http::HttpOptions;
use yw_server::ui::{FORM_TOKEN_HEADER, LANGUAGE_HEADER};

use crate::support::{Answer, PEER, Person, World, assert_error};
use crate::ui_support::{Browser, Page, fetch, sign_in, team};

/// alice (admin) and bob, each in a browser, and an item of alice's.
struct Desk {
    world: World,
    bob: Person,
    at_alice: Browser,
    at_bob: Browser,
    item: u64,
}

impl Desk {
    async fn new() -> Self {
        let (world, alice, bob) = team().await;
        let item = world.item(&alice, None, "Refund rounding").await;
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

    /// Sends a file as a script of `browser`'s page does, with `token` as its form token.
    async fn send(&self, browser: &Browser, token: Option<&str>, query: &str) -> Answer {
        let mut request = Request::builder()
            .method(Method::POST)
            .uri(format!("/ui/api/items/{}/files?{query}", self.item))
            .header(header::COOKIE, &browser.cookie);
        if let Some(token) = token {
            request = request.header(FORM_TOKEN_HEADER, token);
        }
        let request = request.body(Body::from("late")).unwrap();
        self.world.send(request, PEER).await
    }

    async fn attached(&self, browser: &Browser, query: &str) -> u64 {
        let made = self.send(browser, Some(&browser.token), query).await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
        made.body["file"]["id"].as_u64().unwrap()
    }

    fn address(&self, file: u64) -> String {
        format!("/ui/files/{}/{file}", self.item)
    }

    async fn read(&self, cookie: Option<&str>, file: u64) -> Page {
        fetch(&self.world, Method::GET, &self.address(file), cookie, None).await
    }
}

#[tokio::test]
async fn a_file_goes_through_the_door_with_the_pages_form_token_alone() {
    let desk = Desk::new().await;
    let query = "name=log.txt&key=a-1";
    let bare = desk.send(&desk.at_bob, None, query).await;
    assert_error(&bare, StatusCode::FORBIDDEN, "form_expired");
    let nobody = Browser {
        cookie: "other=1".to_owned(),
        token: String::new(),
    };
    let nobody = desk.send(&nobody, Some(&desk.at_bob.token), query).await;
    assert_error(&nobody, StatusCode::UNAUTHORIZED, "unauthorized");

    let file = desk.attached(&desk.at_bob, query).await;
    let removal = format!("/ui/api/items/{}/files/{file}", desk.item);
    let removed = desk
        .at_bob
        .script(&desk.world, Method::DELETE, &removal, None)
        .await;
    assert_eq!(removed.body, json!({"removed": true}));
}

#[tokio::test]
async fn a_file_that_takes_too_long_is_refused_in_the_language_of_the_page() {
    let world = World::with_options(HttpOptions {
        files: FileTrafficOptions {
            timeout: StdDuration::from_millis(500),
            ..FileTrafficOptions::default()
        },
        ..HttpOptions::default()
    })
    .await;
    let alice = world.project("acme", "alice").await;
    let item = world.item(&alice, None, "Refund rounding").await;
    let page = sign_in(&world, &alice).await;
    let never = futures_util::stream::pending::<Result<Bytes, Infallible>>();
    let sent = Request::builder()
        .method(Method::POST)
        .uri(format!("/ui/api/items/{item}/files?name=log.txt&key=a-1"))
        .header(header::COOKIE, &page.cookie)
        .header(FORM_TOKEN_HEADER, &page.token)
        .header(LANGUAGE_HEADER, "uk")
        .body(Body::from_stream(never))
        .unwrap();
    let refused = world.send(sent, PEER).await;
    assert_error(&refused, StatusCode::SERVICE_UNAVAILABLE, "timeout");
    assert_eq!(
        refused.body["error"]["message"],
        "Сервіс не встиг відповісти; спробуйте ще раз."
    );
}

#[tokio::test]
async fn a_file_is_read_under_the_browsers_session_and_never_as_a_page() {
    let desk = Desk::new().await;
    let file = desk.attached(&desk.at_bob, "name=page.html&key=a-1").await;
    let cookie = Some(desk.at_alice.cookie.as_str());
    let read = desk.read(cookie, file).await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.text);
    assert_eq!(read.text, "late");
    let policy = &read.headers[header::CONTENT_SECURITY_POLICY];
    assert_eq!(policy, FILE_SECURITY_POLICY);
    let shown = &read.headers[header::CONTENT_DISPOSITION];
    assert!(shown.to_str().unwrap().starts_with("attachment"));

    let bearer = Request::builder()
        .uri(desk.address(file))
        .header(header::AUTHORIZATION, format!("Bearer {}", desk.bob.token))
        .header(header::IF_NONE_MATCH, "*")
        .body(Body::empty())
        .unwrap();
    let bearer = desk.world.send(bearer, PEER).await;
    assert_error(&bearer, StatusCode::UNAUTHORIZED, "unauthorized");
    let carol = desk.world.project("globex", "carol").await;
    let at_carol = sign_in(&desk.world, &carol).await;
    let stranger = desk.read(Some(&at_carol.cookie), file).await;
    assert_eq!(stranger.status, StatusCode::NOT_FOUND, "{}", stranger.text);
}

#[tokio::test]
async fn reading_a_file_does_not_keep_a_session_alive() {
    let desk = Desk::new().await;
    let file = desk.attached(&desk.at_bob, "name=log.txt&key=a-1").await;
    let cookie = Some(desk.at_bob.cookie.as_str());
    desk.world.fakes.clock.advance(Duration::hours(11));
    let read = desk.read(cookie, file).await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.text);
    assert_eq!(read.set_cookie_line("dibs_ui"), None);
    desk.world.fakes.clock.advance(Duration::hours(2));
    let late = desk.read(cookie, file).await;
    assert_eq!(late.status, StatusCode::UNAUTHORIZED, "{}", late.text);
}

#[tokio::test]
async fn the_window_and_the_page_of_an_item_name_its_files_and_those_of_its_notes() {
    let desk = Desk::new().await;
    let file = desk.attached(&desk.at_alice, "name=plan.txt&key=a-1").await;
    let draft = "name=log.txt&key=b-1&draft=true";
    let sent = desk.attached(&desk.at_bob, draft).await;
    let notes = format!("/ui/api/items/{}/notes", desk.item);
    let note = json!({"text": "See the log.", "files": [sent]});
    let made = desk
        .at_bob
        .script(&desk.world, Method::POST, &notes, Some(note))
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);

    let window = format!("/ui/api/kanban/items/{}", desk.item);
    for (browser, own, notes) in [(&desk.at_alice, true, true), (&desk.at_bob, false, true)] {
        let window = browser
            .script(&desk.world, Method::GET, &window, None)
            .await;
        let page = &window.body["page"];
        let row = &page["files"][0];
        assert_eq!(row["name"], "plan.txt");
        assert_eq!(row["href"], desk.address(file));
        assert_eq!(row["size_words"], "4 bytes");
        assert_eq!(row["may_remove"], own);
        assert_eq!(page["files"].as_array().map(Vec::len), Some(1));
        let row: &Value = &page["notes"][0]["files"][0];
        assert_eq!(row["name"], "log.txt");
        assert_eq!(row["may_remove"], notes);
    }
    let page = format!("/ui/items/{}", desk.item);
    let page = desk.at_bob.get(&desk.world, &page).await;
    for (file, name) in [(file, "plan.txt"), (sent, "log.txt")] {
        let link = format!("href=\"{}\">{name}</a>", desk.address(file));
        assert!(page.text.contains(&link), "{name}: {}", page.text);
    }
}
