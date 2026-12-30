//! The frame of the pages through the real router: every screen's address, the kinds of event
//! every screen reads itself again on, the rail's counts, its people, slots with where they stand
//! and worktrees held with their hosts until they are let go, the references in a member's text as
//! links, the sign-out form, an inspector address that does not read, a request without a
//! session, and what the settings say of the member.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use time::Duration;

use yw_server::http::HttpOptions;
use yw_server::ui::{LANGUAGE_COOKIE, RAIL_COOKIE, SESSION_COOKIE, THEME_COOKIE};

use crate::support::{Person, World, two_repositories};
use crate::ui_support::{Page, claim, fetch, sign_in, team};

/// The markup of the rail's section headed `heading`.
fn section<'a>(page: &'a Page, heading: &str) -> &'a str {
    let start = page
        .text
        .find(&format!(">{heading}</h3>"))
        .unwrap_or_else(|| panic!("no {heading} in {}", page.text));
    let end = page.text[start..].find("</section>").unwrap() + start;
    &page.text[start..end]
}

#[tokio::test]
async fn every_screen_answers_in_the_frame_with_its_own_entry_current() {
    let (world, alice, _) = team().await;
    let browser = sign_in(&world, &alice).await;
    let screens = [
        ("/ui/", "now", false),
        ("/ui/claims", "claims", true),
        ("/ui/queue", "queue", true),
        ("/ui/areas", "areas", true),
        ("/ui/inbox", "inbox", true),
        ("/ui/search", "search", false),
        ("/ui/new", "releases", false),
        ("/ui/help", "help", false),
    ];
    for (path, name, split) in screens {
        let page = browser.get(&world, path).await;
        assert_eq!(page.status, StatusCode::OK, "{path}: {}", page.text);
        assert!(
            page.text.contains(&format!(r#"<div class="app" data-screen="{name}" data-stream-url="/ui/events/stream" data-session-url="/ui/session" data-login-url="/ui/login" data-api="/ui/api" data-form-token="{}" data-member="{}" data-after=""#, browser.token, page.member())),
            "{path}: {}",
            page.text
        );
        assert!(
            page.text.contains(
                r#"<aside id="rail" class="rail" data-region="rail" aria-label="Project">"#
            )
        );
        let stands_still = ["releases", "help"].contains(&name);
        let list = if stands_still {
            r#"data-region="list" data-live="own">"#
        } else {
            r#"data-region="list">"#
        };
        assert!(page.text.contains(list), "{path}");
        let main = if split {
            r#"<main id="main" class="main split">"#
        } else {
            r#"<main id="main" class="main">"#
        };
        assert!(page.text.contains(main), "{path}: {}", page.text);
        assert_eq!(
            page.text
                .contains(r#"data-region="inspector" data-selected="false""#),
            split,
            "{path}"
        );
        let current = page.text.matches(r#"aria-current="page""#).count();
        if ["search", "releases"].contains(&name) {
            assert_eq!(current, 0, "{path} is no entry of the navigation");
        } else {
            assert_eq!(current, 1, "{path}");
            let is_named = if name == "help" {
                page.text
                    .contains(r#"data-go-name="Help" aria-current="page">Help</a>"#)
            } else {
                page.is_at(path)
            };
            assert!(is_named, "{path}: {}", page.text);
        }
        assert!(
            page.text.contains(r#"<div data-palette-failed hidden><p class="pal__hint" role="status">The search did not answer.</p>"#),
            "the palette has words for a search that fails, hidden until it does"
        );
        assert!(page.text.contains(r#"<div class="notices">"#));
        assert!(
            page.text
                .contains(r#"<div class="banner banner--warn" role="status" data-changed hidden>"#)
        );
        assert!(
            page.text.contains(&format!(
                r#"<a class="banner__action" href="{path}">Reload</a>"#
            )),
            "the reload link asks for the page's own address"
        );
        assert!(page.text.contains(
            r#"<div class="banner banner--danger" role="alert" data-session-ended hidden>"#
        ));
        assert!(page.text.contains(r#"<div class="toast-region" data-toast role="status" aria-live="polite" data-copied="Copied" data-copy-failed="Copy failed"></div>"#));
    }
}

#[tokio::test]
async fn an_address_of_no_help_page_answers_404_with_what_the_help_tells_of() {
    let (world, alice, _) = team().await;
    let browser = sign_in(&world, &alice).await;
    let page = browser.get(&world, "/ui/help/runs").await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.text);
    assert!(
        page.text
            .contains(r#"<a href="/ui/help/runs" aria-current="page">Start and stop a run</a>"#),
        "{}",
        page.text
    );
    for path in ["/ui/help/runs.md", "/ui/help/%FF"] {
        let missing = browser.get(&world, path).await;
        assert_eq!(missing.status, StatusCode::NOT_FOUND, "{path}");
        assert!(
            missing
                .text
                .contains("The help has no page at this address."),
            "{path}: {}",
            missing.text
        );
        assert!(
            missing.text.contains(r#"<a href="/ui/help/runs">"#),
            "{path}"
        );
    }
}

/// The kinds of event a page reads itself again on.
fn changed_kinds(page: &Page) -> Vec<&str> {
    let marker = r#"data-changed-kinds=""#;
    let start = page
        .text
        .find(marker)
        .unwrap_or_else(|| panic!("no changed kinds in {}", page.text))
        + marker.len();
    let end = page.text[start..].find('"').unwrap() + start;
    page.text[start..end].split_whitespace().collect()
}

#[tokio::test]
async fn every_screen_reads_itself_again_on_every_event_that_changes_it_or_the_rail() {
    let (world, alice, _) = team().await;
    let browser = sign_in(&world, &alice).await;
    for path in [
        "/ui/",
        "/ui/claims",
        "/ui/queue",
        "/ui/areas",
        "/ui/inbox",
        "/ui/search",
    ] {
        let page = browser.get(&world, path).await;
        assert_eq!(page.status, StatusCode::OK, "{path}: {}", page.text);
        let kinds = changed_kinds(&page);
        for kind in [
            "branch_recorded",
            "pr_dropped",
            "granted",
            "thread_deleted",
            "pruned",
            "thread_started",
            "message_posted",
            "acked",
            "claimed",
            "slot_stalled",
            "worktree_taken",
        ] {
            assert!(kinds.contains(&kind), "{path} misses {kind}: {kinds:?}");
        }
        for kind in [
            "yield_unescalated",
            "hook_reported",
            "feedback_given",
            "pr_state_reported",
            "pr_head_changed",
        ] {
            assert!(
                !kinds.contains(&kind),
                "{path}: {kind} changes nothing shown"
            );
        }
    }
}

/// Posts a message to a thread as `who`.
async fn reply(world: &World, who: &Person, thread: u64, body: &str) {
    let answer = world
        .post(
            who,
            &format!("/v1/threads/{thread}/messages"),
            json!({"label": "desk/mcp", "body": body}),
        )
        .await;
    assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.body);
}

/// Takes a slot for `who`'s session, or joins its queue.
async fn take_slot(world: &World, who: &Person, session: u64, slot: &str) {
    let answer = world
        .post(
            who,
            &format!("/v1/slots/{slot}/take"),
            json!({"session_id": session, "purpose": "ship it", "mode": "session"}),
        )
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
}

/// Two repositories and two slots, one of them in a group.
fn with_slots() -> Value {
    let mut settings = two_repositories();
    settings["slots"] = json!([
        {"name": "deploy:prod", "max_hold": "30m", "note": "say it in api:billing first"},
        {"name": "db:staging", "max_hold": "1h", "group": "staging"}
    ]);
    settings
}

#[tokio::test]
async fn the_rail_counts_the_claims_the_queue_the_held_areas_and_the_unread_conversations() {
    let (world, alice, bob) = team().await;
    world.settings(&alice, with_slots()).await;
    let laptop = world.session(&bob, "laptop").await;
    let silent = world.item(&bob, Some("gh:acme/api#1"), "Silent item").await;
    claim(&world, &bob, laptop, silent, json!(["api:billing"])).await;
    let alices_laptop = world.session(&alice, "laptop").await;
    take_slot(&world, &alice, alices_laptop, "deploy:prod").await;
    world.fakes.clock.advance(Duration::hours(2));
    let desk = world.session(&bob, "desk").await;
    let checkout = world.item(&bob, Some("gh:acme/web#2"), "Checkout").await;
    claim(&world, &bob, desk, checkout, json!(["web:checkout"])).await;
    let tower = world.session(&alice, "tower").await;
    let search = world.item(&alice, Some("gh:acme/api#3"), "Search").await;
    claim(&world, &alice, tower, search, json!(["api:search"])).await;
    world.item(&alice, None, "First to pick up").await;
    world.item(&alice, None, "Second to pick up").await;

    world
        .thread(&bob, json!(["alice"]), "From bob", "hello")
        .await;
    let asked = world
        .thread(&alice, json!(["bob"]), "From alice", "a question")
        .await;
    reply(&world, &bob, asked, "an answer").await;
    world.get(&alice, "/v1/slots").await;
    let inbox = world.get(&alice, "/v1/inbox?unread=true").await;
    let threads = inbox.body["threads"].as_array().unwrap();
    assert_eq!(
        threads.len(),
        3,
        "yw told alice her hold expired: {}",
        inbox.body
    );
    assert!(
        threads
            .iter()
            .any(|thread| thread["thread"]["system"] == true),
        "{}",
        inbox.body
    );

    let browser = sign_in(&world, &alice).await;
    let page = browser.get(&world, "/ui/").await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.text);
    for (path, says) in [
        (
            "/ui/",
            r#"Now<span class="k k--hot">2</span><span class="visually-hidden">waiting</span>"#,
        ),
        ("/ui/claims", r#"Claims<span class="k">3</span>"#),
        ("/ui/queue", r#"Queue<span class="k">3</span>"#),
        ("/ui/areas", r#"Areas<span class="k">2 held</span>"#),
        (
            "/ui/inbox",
            r#"Inbox<span class="k k--hot">2</span><span class="visually-hidden">unread</span>"#,
        ),
    ] {
        assert_eq!(page.entry(path), says);
    }

    let people = section(&page, "People");
    let alices = people
        .find(r#"<span>alice<small>tower</small></span><span class="k">1</span>"#)
        .unwrap_or_else(|| panic!("{people}"));
    let bobs = people
        .find(r#"<span>bob<small>desk</small></span><span class="k">2 · 1 silent</span>"#)
        .unwrap_or_else(|| panic!("{people}"));
    assert!(alices < bobs, "the viewer first: {people}");
    assert!(people.contains(r#"<a href="/ui/claims?who=bob"><span class="av pc-"#));
}

/// How a page says it is drawn: the opening tag, and the colours the browser paints with first.
fn drawn(page: &Page) -> (&str, &str) {
    let between = |from: &str, to: &str| {
        let (_, rest) = page.text.split_once(from).unwrap();
        rest.split_once(to).unwrap().0
    };
    (
        between(r#"<html lang="en""#, ">"),
        between(r#"<meta name="color-scheme" content=""#, "\""),
    )
}

#[tokio::test]
async fn a_page_comes_in_the_colours_and_with_the_rail_its_browser_chose_also_to_sign_in() {
    let (world, alice, _) = team().await;
    let browser = sign_in(&world, &alice).await;
    let as_the_system = ("", "light dark");
    for (chosen, look) in [
        (String::new(), as_the_system),
        (
            format!("{THEME_COOKIE}=dark"),
            (r#" data-theme="dark""#, "dark"),
        ),
        (
            format!("{THEME_COOKIE}=light; {RAIL_COOKIE}=folded"),
            (r#" data-theme="light" data-rail="folded""#, "light"),
        ),
        (
            format!("{THEME_COOKIE}=\"><b>; {RAIL_COOKIE}=1"),
            as_the_system,
        ),
    ] {
        let signed_in = format!("{}; {chosen}", browser.cookie);
        let ended = format!("{SESSION_COOKIE}=gone; {chosen}");
        for (path, cookie, status) in [
            ("/ui/", &signed_in, StatusCode::OK),
            ("/ui/login", &chosen, StatusCode::OK),
            ("/ui/", &ended, StatusCode::UNAUTHORIZED),
        ] {
            let page = fetch(&world, Method::GET, path, Some(cookie), None).await;
            assert_eq!(page.status, status, "{path}: {}", page.text);
            assert_eq!(drawn(&page), look, "{path} with {chosen}");
        }
    }
}

#[tokio::test]
async fn a_page_and_its_scripts_come_in_the_language_its_browser_chose_and_in_english_for_any_other()
 {
    let (world, _, _) = team().await;
    for (chosen, tag, words) in [
        ("uk", "uk", "Вставте свій токен"),
        ("de", "en", "Paste your token"),
    ] {
        let cookie = format!("{LANGUAGE_COOKIE}={chosen}");
        let page = fetch(&world, Method::GET, "/ui/login", Some(&cookie), None).await;
        assert!(
            page.text.contains(&format!(r#"<html lang="{tag}">"#)),
            "{}",
            page.text
        );
        assert!(page.text.contains(words), "{}", page.text);
        assert_eq!(
            page.text.contains("/texts-uk.js"),
            tag == "uk",
            "{}",
            page.text
        );
    }
}

#[tokio::test]
async fn a_page_names_ahead_every_module_that_the_texts_of_its_language_come_from() {
    let (world, _, _) = team().await;
    let cookie = format!("{LANGUAGE_COOKIE}=uk");
    let page = fetch(&world, Method::GET, "/ui/login", Some(&cookie), None).await;
    let ahead: Vec<&str> = page
        .text
        .split(r#"<link rel="modulepreload" href=""#)
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect();
    let texts = ahead
        .iter()
        .find(|path| path.ends_with("/texts-uk.js"))
        .expect("the texts are named");
    let module = fetch(&world, Method::GET, texts, None, None).await;
    let parts: Vec<&str> = module
        .text
        .split("from './")
        .skip(1)
        .filter_map(|rest| rest.split('\'').next())
        .collect();
    assert!(!parts.is_empty(), "{}", module.text);
    for part in parts {
        let path = texts.replace("texts-uk.js", part);
        assert!(ahead.contains(&path.as_str()), "{path} is not in {ahead:?}");
    }
}

#[tokio::test]
async fn a_grant_request_waiting_for_the_viewer_does_not_raise_the_rails_inbox_count() {
    let (world, alice, bob) = team().await;
    let laptop = world.session(&alice, "laptop").await;
    let desk = world.session(&bob, "desk").await;
    let billing = world.item(&alice, Some("gh:acme/api#1"), "Billing").await;
    let search = world.item(&bob, Some("gh:acme/api#2"), "Search").await;
    claim(&world, &alice, laptop, billing, json!(["api:billing"])).await;
    claim(&world, &bob, desk, search, json!([])).await;
    let asked = world
        .post(
            &bob,
            "/v1/grant-requests",
            json!({"item": search, "area": "api:billing"}),
        )
        .await;
    assert_eq!(asked.status, StatusCode::CREATED, "{}", asked.body);
    let browser = sign_in(&world, &alice).await;
    let entry = |n: usize| {
        let hot = if n > 0 { " k--hot" } else { "" };
        format!(
            r#"Inbox<span class="k{hot}">{n}</span><span class="visually-hidden">unread</span>"#
        )
    };
    let waiting = browser.get(&world, "/ui/").await;
    assert_eq!(waiting.entry("/ui/inbox"), entry(0));
    let given = world
        .post(
            &alice,
            "/v1/grants",
            json!({"item": search, "area": "api:billing", "to": "bob"}),
        )
        .await;
    assert_eq!(given.status, StatusCode::CREATED, "{}", given.body);
    let decided = browser.get(&world, "/ui/").await;
    assert_eq!(
        decided.entry("/ui/inbox"),
        entry(1),
        "once decided it is a message from a person"
    );
}

#[tokio::test]
async fn the_rail_counts_no_unread_conversation_as_none_and_lists_the_viewer_without_claims() {
    let (world, alice, _) = team().await;
    let browser = sign_in(&world, &alice).await;
    let page = browser.get(&world, "/ui/inbox").await;
    assert_eq!(
        page.entry("/ui/inbox"),
        r#"Inbox<span class="k">0</span><span class="visually-hidden">unread</span>"#
    );
    let people = section(&page, "People");
    assert!(
        people.contains(r#"<span>alice</span><span class="k">0</span>"#),
        "{people}"
    );
    assert!(!page.text.contains(">Slots</h3>"), "no slot is declared");
    assert!(section(&page, "Worktrees held").contains(r#"<li class="faint">None right now</li>"#));
}

#[tokio::test]
async fn a_held_slot_shows_its_holder_and_the_query_opens_it() {
    let (world, alice, bob) = team().await;
    world.settings(&alice, with_slots()).await;
    let desk = world.session(&bob, "desk").await;
    take_slot(&world, &bob, desk, "deploy:prod").await;
    let browser = sign_in(&world, &alice).await;

    world.fakes.clock.advance(Duration::minutes(5));
    let closed = browser.get(&world, "/ui/claims").await;
    let slots = section(&closed, "Slots");
    assert!(
        slots.contains(r#"<li class="slot--held held"><details id="slot-deploy:prod"><summary><span>deploy:prod</span><span>bob <b class="st">held</b></span></summary><p>ship it<br><span class="seen">last seen <time datetime=""#),
        "{slots}"
    );
    assert!(
        slots
            .contains(r#"<span class="faint">· 5 min ago</span></span><br>until <time datetime=""#),
        "{slots}"
    );
    assert!(
        slots.contains(r#"<br>say it in <a class="lnk" href="/ui/areas/api:billing">api:billing</a> first<br><span class="faint">Held for at most 30 min</span></p></details></li>"#),
        "{slots}"
    );
    assert!(!slots.contains("waiting:"), "nobody waits: {slots}");
    assert!(
        slots.contains(r#"<li class="slot--free"><details id="slot-db:staging"><summary><span>db:staging</span><span><b class="st">free</b></span></summary><p><span class="faint">Held for at most 1 h · group staging</span></p></details></li>"#),
        "{slots}"
    );

    let open = browser.get(&world, "/ui/claims?slot=deploy:prod").await;
    assert_eq!(open.status, StatusCode::OK);
    let slots = section(&open, "Slots");
    assert!(
        slots.contains(r#"<details id="slot-deploy:prod" open>"#),
        "{slots}"
    );
    assert!(
        slots.contains(r#"<details id="slot-db:staging">"#),
        "{slots}"
    );
    assert!(
        open.text
            .contains(r#"href="/ui/claims?slot=deploy:prod">Reload</a>"#),
        "{}",
        open.text
    );
}

#[tokio::test]
async fn a_stalled_slot_with_a_member_waiting_shows_its_state_its_queue_and_its_holders_last_sign_of_life()
 {
    let (world, alice, bob) = team().await;
    world.settings(&alice, with_slots()).await;
    let laptop = world.session(&alice, "laptop").await;
    let run = world
        .post(
            &alice,
            "/v1/slots/deploy:prod/take",
            json!({"session_id": laptop, "purpose": "deploy the release", "mode": "run"}),
        )
        .await;
    assert_eq!(run.status, StatusCode::OK, "{}", run.body);
    let desk = world.session(&bob, "desk").await;
    let queued = world
        .post(
            &bob,
            "/v1/slots/deploy:prod/take",
            json!({"session_id": desk, "purpose": "deploy the fix"}),
        )
        .await;
    assert_eq!(queued.status, StatusCode::OK, "{}", queued.body);
    assert_eq!(queued.body["outcome"], "queued", "{}", queued.body);
    let browser = sign_in(&world, &alice).await;

    let waiting = browser.get(&world, "/ui/queue").await;
    let slots = section(&waiting, "Slots");
    assert!(
        slots.contains(r#"<li class="slot--queued held"><details id="slot-deploy:prod"><summary><span>deploy:prod</span><span>alice <b class="st">queued</b></span></summary>"#),
        "{slots}"
    );
    assert!(slots.contains("<br>1 waiting: bob<br>"), "{slots}");

    world.fakes.clock.advance(Duration::minutes(3));
    let stalled = browser.get(&world, "/ui/queue").await;
    let slots = section(&stalled, "Slots");
    assert!(
        slots.contains(r#"<li class="slot--stalled held"><details id="slot-deploy:prod"><summary><span>deploy:prod</span><span>alice <b class="st">stalled</b></span></summary><p>deploy the release<br><span class="seen">last seen <time datetime=""#),
        "{slots}"
    );
    assert!(
        slots.contains(r#"<span class="faint">· 3 min ago</span></span>"#),
        "{slots}"
    );
    assert!(slots.contains("<br>1 waiting: bob<br>"), "{slots}");
}

#[tokio::test]
async fn two_holds_of_one_worktree_on_two_hosts_show_each_host() {
    let (world, alice, bob) = team().await;
    for (host, machine, pool) in [
        ("laptop", "0123456789abcdef0123456789abcdef", "c0ffee42"),
        ("desktop", "fedcba9876543210fedcba9876543210", "decaf123"),
    ] {
        let session = world.session(&alice, host).await;
        let taken = world
            .post(
                &alice,
                "/v1/worktrees/take",
                json!({
                    "session_id": session, "machine": machine, "pool": pool,
                    "names": ["worktree1"], "purpose": "review the fix",
                }),
            )
            .await;
        assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    }
    let browser = sign_in(&world, &bob).await;
    let page = browser.get(&world, "/ui/").await;
    let held = section(&page, "Worktrees held");
    assert_eq!(held.matches("<b>worktree1</b>").count(), 2, "{held}");
    for host in ["laptop", "desktop"] {
        assert!(
            held.contains(&format!(
                r#"<b>alice</b></a> on <span class="mono">{host}</span> · just now</span>"#
            )),
            "{host}: {held}"
        );
    }
}

#[tokio::test]
async fn a_worktree_holds_purpose_links_its_references_and_escapes_the_rest() {
    let (world, alice, bob) = team().await;
    let laptop = world.session(&alice, "laptop").await;
    let item = world
        .item(&alice, Some("gh:acme/api#5"), "Invoice totals")
        .await;
    claim(&world, &alice, laptop, item, json!(["api:billing"])).await;
    let taken = world
        .post(
            &alice,
            "/v1/worktrees/take",
            json!({
                "session_id": laptop, "machine": "0123456789abcdef0123456789abcdef",
                "pool": "c0ffee42", "names": ["worktree1"], "agent": "agent-1", "item": item,
                "purpose": "fixing gh:acme/widgets#42 in api:billing, see https://example.com/a <b>x</b>",
            }),
        )
        .await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    world.fakes.clock.advance(Duration::minutes(5));

    let browser = sign_in(&world, &bob).await;
    let page = browser.get(&world, "/ui/queue").await;
    let held = section(&page, "Worktrees held");
    assert!(
        held.contains(r#"<li><span><b>worktree1</b> · <a class="who" href="/ui/claims?who=alice"><span class="av av--s pc-"#),
        "{held}"
    );
    assert!(
        held.contains(
            r#"<b>alice</b></a>&#39;s agent on <span class="mono">laptop</span> · 5 min</span>"#
        ),
        "{held}"
    );
    assert!(
        held.contains(&format!(
            "<span>fixing \
             <a class=\"lnk\" href=\"https://github.com/acme/widgets/issues/42\" target=\"_blank\" rel=\"noopener noreferrer\">gh:acme/widgets#42</a> \
             in <a class=\"lnk\" href=\"/ui/areas/api:billing\">api:billing</a>, \
             see <a class=\"lnk\" href=\"https://example.com/a\" target=\"_blank\" rel=\"noopener noreferrer\">https://example.com/a</a> \
             &#60;b&#62;x&#60;/b&#62; · for \
             <span class=\"ref\"><a href=\"/ui/claims/{item}\" title=\"gh:acme/api#5\">api#5</a>\
             <a class=\"ext\" href=\"https://github.com/acme/api/issues/5\" target=\"_blank\" rel=\"noopener noreferrer\" \
             title=\"gh:acme/api#5 on the tracker\" aria-label=\"gh:acme/api#5 on the tracker\">↗</a></span></span>"
        )),
        "{held}"
    );
    assert!(!page.text.contains("<b>x</b>"));
    for hidden in ["0123456789abcdef0123456789abcdef", "c0ffee42", "agent-1"] {
        assert!(!page.text.contains(hidden), "{hidden}");
    }
}

#[tokio::test]
async fn the_sign_out_form_carries_the_sessions_form_token_and_ends_the_session() {
    let (world, alice, _) = team().await;
    let browser = sign_in(&world, &alice).await;
    let claims = browser.get(&world, "/ui/claims").await;
    let page = browser.get(&world, "/ui/").await;
    let token = claims.form_token();
    let member = claims.member();
    assert!(
        page.text.contains(&format!(
            r#"<form class="rail__foot" method="post" action="/ui/logout" data-sign-out="{member}"><input type="hidden" name="csrf" value="{token}"><span>Signed in as alice</span><button class="btn btn--small" type="submit">Sign out</button></form>"#
        )),
        "{}",
        page.text
    );
    let out = browser
        .post(&world, "/ui/logout", &[("csrf", &page.form_token())])
        .await;
    assert_eq!(out.status, StatusCode::SEE_OTHER);
    assert_eq!(
        browser.get(&world, "/ui/").await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn an_inspector_address_that_does_not_read_answers_404_with_the_whole_page() {
    let (world, alice, _) = team().await;
    let browser = sign_in(&world, &alice).await;
    for path in [
        "/ui/claims/abc",
        "/ui/claims/0",
        "/ui/queue/-1",
        "/ui/areas/billing",
        "/ui/areas/api:bad%20name",
        "/ui/inbox/x",
    ] {
        let page = browser.get(&world, path).await;
        assert_eq!(page.status, StatusCode::NOT_FOUND, "{path}");
        assert!(
            page.text.contains(r#"data-region="rail""#)
                && page.text.contains(r#"data-region="list""#)
                && page.text.contains(r#"data-region="inspector""#),
            "{path}: {}",
            page.text
        );
    }
}

#[tokio::test]
async fn now_without_a_session_sends_the_browser_to_the_sign_in_page() {
    let (world, _, _) = team().await;
    let page = fetch(&world, Method::GET, "/ui/", None, None).await;
    assert_eq!(page.status, StatusCode::SEE_OTHER);
    assert_eq!(page.location(), "/ui/login");
}

#[tokio::test]
async fn the_settings_lead_to_where_the_operator_takes_reports_when_they_do() {
    let address = "https://support.example.com/new?about=yw&in=web";
    let shown = async |support_url: Option<&str>| {
        let world = World::with_options(HttpOptions {
            support_url: support_url.map(str::to_owned),
            ..HttpOptions::default()
        })
        .await;
        let alice = world.project("acme", "alice").await;
        let browser = sign_in(&world, &alice).await;
        browser.get(&world, "/ui/settings").await.text
    };
    let named = r#" data-support="https://support.example.com/new?about=yw&#38;in=web""#;
    assert!(shown(Some(address)).await.contains(named));
    assert!(!shown(None).await.contains("data-support"));
}

#[tokio::test]
async fn the_settings_say_who_the_member_is_for_the_project() {
    let (world, alice, _) = team().await;
    let added = world
        .post(
            &alice,
            "/v1/admin/members",
            json!({"handle": "carol", "display_name": "Carol <C>", "external_login": "carol-gh"}),
        )
        .await;
    let carol = Person {
        token: added.body["token"].as_str().unwrap().to_owned(),
        ..alice.clone()
    };
    let browser = sign_in(&world, &carol).await;
    let settings = browser.get(&world, "/ui/settings").await;
    let said = r#"data-name="Carol &#60;C&#62;" data-handle="carol" data-role="member" data-project="acme" data-github="carol-gh" data-since="2026-03-02T09:00:00Z" data-settings"#;
    assert!(settings.text.contains(said), "{}", settings.text);
    let without_login = sign_in(&world, &alice).await;
    let settings = without_login.get(&world, "/ui/settings").await;
    let said =
        r#"data-role="admin" data-project="acme" data-since="2026-03-02T09:00:00Z" data-settings"#;
    assert!(settings.text.contains(said), "{}", settings.text);
}

#[tokio::test]
async fn a_held_worktree_leaves_the_rail_when_its_session_ends() {
    let (world, alice, bob) = team().await;
    let laptop = world.session(&alice, "laptop").await;
    let taken = world
        .post(
            &alice,
            "/v1/worktrees/take",
            json!({
                "session_id": laptop, "machine": "0123456789abcdef0123456789abcdef",
                "pool": "c0ffee42", "names": ["worktree1"], "purpose": "review the fix",
            }),
        )
        .await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    let browser = sign_in(&world, &bob).await;
    let page = browser.get(&world, "/ui/").await;
    let held = section(&page, "Worktrees held");
    assert!(
        held.contains("<b>worktree1</b>") && held.contains("review the fix"),
        "{held}"
    );
    assert!(!held.contains("'s agent"), "a session holds it: {held}");

    let ended = world
        .post(&alice, &format!("/v1/sessions/{laptop}/end"), json!({}))
        .await;
    assert_eq!(ended.status, StatusCode::OK, "{}", ended.body);
    let after = browser.get(&world, "/ui/").await;
    let held = section(&after, "Worktrees held");
    assert!(!held.contains("worktree1"), "{held}");
    assert!(
        held.contains(r#"<li class="faint">None right now</li>"#),
        "{held}"
    );
}
