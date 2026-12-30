//! A project as its own page shows it: who is in it, how it looks, making another one, and its end,
//! which begins only in a signed-in browser and is taken back until its time runs out.

use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};

use yw_app::use_cases::NewProjects;
use yw_domain::member::Role;
use yw_server::http::HttpOptions;

use crate::support::{Answer, Person, World, assert_error};
use crate::ui_support::{Browser, fetch, sign_in, team};

/// Where the form that keeps a project is sent.
const KEEPING: &str = "/ui/project/keep";

/// Asks `path` of the project's page, as `browser` does.
async fn asks(
    world: &World,
    browser: &Browser,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> Answer {
    let path = format!("/ui/api/project{path}");
    browser.script(world, method, &path, body).await
}

/// The project as the page of `browser` reads it.
async fn shown(world: &World, browser: &Browser) -> Value {
    let answer = asks(world, browser, Method::GET, "", None).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    answer.body
}

/// Asks for a project to be made, as `who`.
async fn makes(world: &World, who: &Person, slug: &str, key: char) -> Answer {
    let body = json!({
        "slug": slug, "name": "Gadgets shop", "colour": "teal",
        "key": format!("yw_{}", key.to_string().repeat(43)),
    });
    world.post(who, "/v1/projects", body).await
}

#[tokio::test]
async fn everybody_reads_who_is_in_the_project_and_an_admin_its_invitations_too() {
    let (world, alice, bob) = team().await;
    world.member(&alice, "board", Role::Importer).await;
    let body = json!({"role": "member"});
    world.post(&alice, "/v1/admin/invitations", body).await;

    let bob = sign_in(&world, &bob).await;
    let person = |handle: &str, role: &str| {
        json!({
            "handle": handle, "display_name": handle, "external_login": null, "role": role,
            "since": "2026-03-02T09:00:00Z",
        })
    };
    assert_eq!(
        shown(&world, &bob).await,
        json!({
            "slug": "acme", "name": null, "colour": "gray", "role": "member",
            "members": [person("alice", "admin"), person("bob", "member")],
            "integrations": [person("board", "importer")],
            "closed": null,
            "may": {"administer": false, "make_projects": false},
            "has_mail": false,
            "invitations": null,
        })
    );
    let page = bob.get(&world, "/ui/project").await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.text);
    assert!(
        page.text.contains(r#"data-screen="project""#),
        "{}",
        page.text
    );
    let alice = sign_in(&world, &alice).await;
    let seen = shown(&world, &alice).await;
    assert_eq!(
        seen["may"],
        json!({"administer": true, "make_projects": false})
    );
    assert_eq!(seen["invitations"][0]["state"], "open", "{seen}");
}

#[tokio::test]
async fn a_project_gets_a_name_and_a_colour_every_page_shows_unless_somebody_changed_them_first() {
    let (world, alice, bob) = team().await;
    let page = sign_in(&world, &bob).await;
    let before = page.get(&world, "/ui/claims").await;
    assert!(
        before
            .text
            .contains("<title>Claims · acme · Yardwright</title>")
    );

    let unnamed = json!({"name": null, "colour": "gray"});
    let look = json!({"name": "Widgets shop", "colour": "green"});
    let changes = async |to: &Value, was: &Value| {
        let mut body = to.clone();
        body["was"] = was.clone();
        let path = "/v1/admin/project";
        world
            .call(Method::PATCH, path, Some(&alice.token), Some(body))
            .await
    };
    let changed = changes(&look, &unnamed).await;
    assert_eq!(changed.status, StatusCode::OK, "{}", changed.body);
    assert_eq!(changed.body, look);
    let after = page.get(&world, "/ui/claims").await;
    for part in [
        "<title>Claims · Widgets shop · Yardwright</title>",
        r#"<a class="brand__project lc-green" href="/ui/project" data-go="p" data-go-name="Project" title="acme">Widgets shop</a>"#,
    ] {
        assert!(after.text.contains(part), "{part}: {}", after.text);
    }
    let me = world.get(&bob, "/v1/me").await;
    assert_eq!(
        me.body["project"],
        json!({"slug": "acme", "name": "Widgets shop", "colour": "green"})
    );

    let late = changes(&json!({"name": "Shop", "colour": "red"}), &unnamed).await;
    assert_error(&late, StatusCode::CONFLICT, "project_changed_meanwhile");
    assert_eq!(late.body["error"]["details"]["now"], look);
}

#[tokio::test]
async fn an_admin_makes_a_project_only_on_a_server_whose_operator_lets_admins() {
    let (world, alice, _bob) = team().await;
    let refused = makes(&world, &alice, "gadgets", 'a').await;
    assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");

    let world = World::with_options(HttpOptions {
        new_projects: NewProjects::Admins,
        ..HttpOptions::default()
    })
    .await;
    let alice = world.project("acme", "alice").await;
    let bob = world.member(&alice, "bob", Role::Member).await;
    let refused = makes(&world, &bob, "gadgets", 'a').await;
    assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");
    let made = makes(&world, &alice, "gadgets", 'a').await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    assert_eq!(made.body["slug"], "gadgets");
    let there = world.sign_in(made.body["token"].as_str().unwrap()).await;
    let me = world.get(&there, "/v1/me").await;
    assert_eq!(me.body["member"]["handle"], "alice");
    assert_eq!(me.body["member"]["role"], "admin");
    assert_eq!(
        me.body["project"],
        json!({"slug": "gadgets", "name": "Gadgets shop", "colour": "teal"})
    );

    let again = makes(&world, &alice, "gadgets", 'a').await;
    assert_eq!(again.status, StatusCode::CREATED, "{}", again.body);
    world.sign_in(again.body["token"].as_str().unwrap()).await;
    let lost = world.get(&there, "/v1/me").await;
    assert_error(&lost, StatusCode::UNAUTHORIZED, "unauthorized");
    let taken = makes(&world, &alice, "gadgets", 'b').await;
    assert_error(&taken, StatusCode::CONFLICT, "project_exists");

    let page = sign_in(&world, &alice).await;
    assert_eq!(shown(&world, &page).await["may"]["make_projects"], true);
}

/// Changes a member and an admin make in a project from its pages.
fn changes(item: u64) -> [(Method, String, Value); 5] {
    [
        (
            Method::POST,
            "/ui/api/items".to_owned(),
            json!({"title": "Refunds"}),
        ),
        (
            Method::POST,
            format!("/ui/api/items/{item}/notes"),
            json!({"text": "Half up."}),
        ),
        (
            Method::PUT,
            "/ui/api/labels".to_owned(),
            json!({"name": "bug"}),
        ),
        (
            Method::POST,
            "/ui/api/project/invitations".to_owned(),
            json!({"role": "member"}),
        ),
        (
            Method::PATCH,
            "/ui/api/project".to_owned(),
            json!({"name": "Shop", "colour": "red", "was": {"name": null, "colour": "gray"}}),
        ),
    ]
}

#[tokio::test]
async fn a_project_to_be_deleted_is_read_and_changed_by_nobody_until_an_admin_keeps_it() {
    let (world, alice, bob) = team().await;
    let item = world.item(&bob, None, "Invoices").await;
    let (admin, member) = (sign_in(&world, &alice).await, sign_in(&world, &bob).await);
    let ends = async |who: &Browser, slug: &str| {
        let body = Some(json!({"slug": slug}));
        asks(&world, who, Method::POST, "/end", body).await
    };

    let facts = asks(&world, &admin, Method::GET, "/ending", None).await;
    assert_eq!(
        facts.body,
        json!({"people": 2, "items": 1, "runs_at_work": 0, "unsent_writes": 0, "days": 7})
    );
    let refused = asks(&world, &member, Method::GET, "/ending", None).await;
    assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");
    let refused = ends(&member, "acme").await;
    assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");
    let refused = ends(&admin, "globex").await;
    assert_error(&refused, StatusCode::CONFLICT, "slug_differs");
    let slug = json!({"slug": "acme"});
    let with_a_token = world.post(&alice, "/v1/admin/project/end", slug).await;
    assert_error(&with_a_token, StatusCode::NOT_FOUND, "not_found");

    let begun = ends(&admin, "acme").await;
    assert_eq!(begun.status, StatusCode::OK, "{}", begun.body);
    let end = json!({"at": "2026-03-09T09:00:00Z", "by": "alice"});
    assert_eq!(begun.body, json!({"closed": {"ends": end}}));
    assert_eq!(shown(&world, &member).await["closed"], begun.body["closed"]);
    let me = world.get(&bob, "/v1/me").await;
    assert_eq!(me.body["project"]["ends"], end);
    for (method, path, body) in changes(item) {
        let refused = admin.script(&world, method, &path, Some(body)).await;
        assert_error(&refused, StatusCode::CONFLICT, "project_ends");
        let details = &refused.body["error"]["details"];
        assert_eq!((&details["at"], &details["by"]), (&end["at"], &end["by"]));
    }
    for list in ["/ui/api/kanban", "/ui/api/runs"] {
        let read = member.script(&world, Method::GET, list, None).await;
        assert_eq!(read.status, StatusCode::OK, "{}", read.body);
        assert_eq!(read.body["writable"], false, "{list}");
    }
    let page = member.get(&world, "/ui/kanban").await;
    let (_, standing) = page.text.split_once(r#"data-region="standing""#).unwrap();
    for part in ["alice", "2026-03-09T09:00:00Z", "only be read"] {
        assert!(standing.contains(part), "{part}: {standing}");
    }

    let keep = async |who: &Person| world.post(who, "/v1/admin/project/keep", json!({})).await;
    assert_error(&keep(&bob).await, StatusCode::FORBIDDEN, "forbidden");
    let kept = keep(&alice).await;
    assert_eq!(kept.status, StatusCode::OK, "{}", kept.body);
    assert_eq!(kept.body, json!({"closed": null}));
    for (method, path, body) in changes(item) {
        let made = admin.script(&world, method, &path, Some(body)).await;
        assert!(made.status.is_success(), "{path}: {}", made.body);
    }
}

#[tokio::test]
async fn an_admin_keeps_the_project_from_any_page_and_comes_back_to_it() {
    let (world, alice, bob) = team().await;
    let (admin, member) = (sign_in(&world, &alice).await, sign_in(&world, &bob).await);
    let slug = Some(json!({"slug": "acme"}));
    let begun = asks(&world, &admin, Method::POST, "/end", slug).await;
    assert_eq!(begun.status, StatusCode::OK, "{}", begun.body);

    let theirs = member.get(&world, "/ui/inbox").await;
    assert!(
        theirs.text.contains("an admin can keep it"),
        "{}",
        theirs.text
    );
    assert!(!theirs.text.contains(KEEPING), "{}", theirs.text);
    let forged = [("csrf", member.token.as_str()), ("back", "/ui/inbox")];
    let refused = member.post(&world, KEEPING, &forged).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.text);
    let without = admin.post(&world, KEEPING, &[("csrf", "yw_other")]).await;
    assert_eq!(without.status, StatusCode::FORBIDDEN, "{}", without.text);
    assert!(!shown(&world, &member).await["closed"].is_null());

    let page = admin.get(&world, "/ui/inbox?show=unread").await;
    let kept = admin
        .post(&world, KEEPING, &page.hidden_fields(KEEPING))
        .await;
    assert_eq!(kept.status, StatusCode::SEE_OTHER, "{}", kept.text);
    assert_eq!(kept.location(), "/ui/inbox?show=unread");
    assert!(shown(&world, &member).await["closed"].is_null());
}

#[tokio::test]
async fn a_browser_goes_on_as_the_member_of_another_token_in_place_of_its_own() {
    let (world, alice, _bob) = team().await;
    let there = world.project("gadgets", "alice").await;
    let browser = sign_in(&world, &alice).await;
    let turns = async |token: &str, page: Option<&str>| {
        let body = Some(json!({"token": token}));
        browser
            .script_as(&world, Method::POST, "/ui/api/session", body, page)
            .await
    };
    let session = async |cookie: &str| {
        let checked = fetch(&world, Method::GET, "/ui/session", Some(cookie), None).await;
        checked.status
    };

    let forged = turns(&there.token, None).await;
    assert_error(&forged, StatusCode::FORBIDDEN, "form_expired");
    let unknown = format!("yw_{}", "z".repeat(43));
    let refused = turns(&unknown, Some(&browser.token)).await;
    assert_error(
        &refused,
        StatusCode::UNPROCESSABLE_ENTITY,
        "token_signs_nobody_in",
    );
    assert_eq!(session(&browser.cookie).await, StatusCode::NO_CONTENT);

    let turned = turns(&there.token, Some(&browser.token)).await;
    assert_eq!(turned.status, StatusCode::OK, "{}", turned.body);
    let set: Vec<&str> = turned
        .headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|line| line.to_str().ok()?.split(';').next())
        .collect();
    let [cookie] = set[..] else {
        panic!("one session is set: {set:?}");
    };
    let board = fetch(&world, Method::GET, "/ui/project", Some(cookie), None).await;
    assert!(board.text.contains("gadgets"), "{}", board.text);
    let left = session(&browser.cookie).await;
    assert_eq!(left, StatusCode::UNAUTHORIZED);
}
