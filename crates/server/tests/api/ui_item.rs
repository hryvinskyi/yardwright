//! The item page (`/ui/items/{id}`) through the real router: an item's fields with its stage apart
//! from whether it is published, the claim that holds it, a hold of each kind and a link of each
//! kind, the pull requests, branches, evidence and notes it carries, what members wrote escaped, its
//! history newest first with the author, the reason and each changed field, paged by the API's
//! cursor, an address of no item, and the links to the page from the queue, the claims and the
//! search.

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use yw_app::fakes::ScriptedVerifier;
use yw_app::ports::Store;
use yw_app::tracker_token::TrackerToken;
use yw_domain::member::Role;

use crate::support::{Person, World, checkout_of, tracker};
use crate::ui_support::{Browser, Page, claim, sign_in};

const ALICE_TOKEN: &str = "ghp_madeUpAliceToken0000000000000000006";
const FULL: &[&str] = &["repo", "project"];

/// A project whose repository `api` is `acme/widgets` on GitHub, with the area `billing` and the
/// names an item's fields take.
fn settings() -> Value {
    json!({
        "stale_after": "9d",
        "repos": [{
            "id": "api",
            "remote": "https://github.com/acme/widgets",
            "areas": [{"name": "billing", "paths": ["src/billing/**"]}]
        }],
        "lists": {
            "modules": ["billing", "search"],
            "environments": ["production", "staging"],
            "work_types": ["code"]
        }
    })
}

/// alice (admin, the viewer) and bob (member) of a project with [`settings`].
struct Desk {
    world: World,
    alice: Person,
    bob: Person,
    browser: Browser,
}

impl Desk {
    async fn new() -> Self {
        let world = World::new().await;
        let alice = world.project("acme", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        world.settings(&alice, settings()).await;
        let browser = sign_in(&world, &alice).await;
        Self {
            world,
            alice,
            bob,
            browser,
        }
    }

    async fn page(&self, item: u64) -> Page {
        let page = self
            .browser
            .get(&self.world, &format!("/ui/items/{item}"))
            .await;
        assert_eq!(page.status, StatusCode::OK, "{}", page.text);
        page
    }

    /// An item of `acme/widgets#number`, created by alice.
    async fn ticket(&self, number: u64, title: &str) -> u64 {
        self.world
            .item(
                &self.alice,
                Some(&format!("gh:acme/widgets#{number}")),
                title,
            )
            .await
    }

    /// Posts `body` to `path` as `who`; answers the answer's body.
    async fn ok(&self, who: &Person, path: &str, body: Value) -> Value {
        let answer = self.world.post(who, path, body).await;
        assert!(answer.status.is_success(), "{path}: {}", answer.body);
        answer.body
    }

    /// bob's claim on `item` from a session on `host`; answers the session.
    async fn bob_claims(&self, item: u64, host: &str) -> u64 {
        let session = self.world.session(&self.bob, host).await;
        claim(&self.world, &self.bob, session, item, json!([])).await;
        session
    }
}

/// What a reader sees of a page: every tag taken out, the escaped characters read back, white space
/// made single.
fn visible(page: &Page) -> String {
    let mut text = String::new();
    let mut inside = false;
    for c in page.text.chars() {
        match c {
            '<' => {
                inside = true;
                text.push(' ');
            }
            '>' if inside => inside = false,
            _ if inside => {}
            _ => text.push(c),
        }
    }
    let read = text
        .replace("&#60;", "<")
        .replace("&#62;", ">")
        .replace("&#34;", "\"")
        .replace("&#39;", "'")
        .replace("&#38;", "&");
    read.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Asserts that a reader of `page` sees every text in `seen`.
fn assert_sees(page: &Page, seen: &[&str]) {
    let shown = visible(page);
    for text in seen {
        assert!(shown.contains(text), "{text:?} is not in {shown}");
    }
}

#[tokio::test]
async fn the_stage_shows_in_words_at_each_step_of_the_work() {
    let desk = Desk::new().await;
    let item = desk.ticket(41, "Refund rounding").await;
    assert_sees(&desk.page(item).await, &["Refund rounding", "Stage Open"]);

    desk.bob_claims(item, "desk").await;
    assert_sees(&desk.page(item).await, &["Stage Claimed"]);

    desk.ok(
        &desk.bob,
        &format!("/v1/items/{item}/review"),
        json!({"pr": "acme/widgets#7", "more": false}),
    )
    .await;
    assert_sees(&desk.page(item).await, &["Stage In review"]);

    desk.ok(
        &desk.alice,
        &format!("/v1/items/{item}/stage"),
        json!({"stage": "ready_for_qa", "reason": "moved"}),
    )
    .await;
    assert_sees(&desk.page(item).await, &["Stage Ready for QA"]);

    desk.ok(&desk.bob, &format!("/v1/items/{item}/done"), json!({}))
        .await;
    assert_sees(&desk.page(item).await, &["Stage Closed", "Claim Done"]);
}

#[tokio::test]
async fn the_page_shows_every_field_of_the_item_and_the_claim_that_holds_it() {
    let desk = Desk::new().await;
    let item = desk.ticket(42, "Refund rounding").await;
    let edited = desk
        .world
        .call(
            axum::http::Method::PATCH,
            &format!("/v1/items/{item}"),
            Some(&desk.alice.token),
            Some(json!({
                "severity": "S2", "module": "billing", "environment": "staging",
                "work_type": "code", "priority": 1,
                "summary": "Totals round the wrong way.", "reason": "triage"
            })),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    desk.bob_claims(item, "bob-desk").await;

    let page = desk.page(item).await;
    assert_sees(
        &page,
        &[
            "Refund rounding",
            "Ticket widgets#42",
            "Priority P1",
            "Severity S2",
            "Module billing",
            "Environment staging",
            "Work type code",
            "Description Totals round the wrong way.",
            "Claim Held by bob on bob-desk",
            "Created by alice",
        ],
    );
    assert!(
        page.text.contains(&format!(r#"href="/ui/claims/{item}""#)),
        "the claim is one click away: {}",
        page.text
    );
    assert!(
        page.text
            .contains(r#"href="https://github.com/acme/widgets/issues/42""#),
        "the ticket leads to the tracker: {}",
        page.text
    );
    let bare = desk.ticket(43, "Nothing set").await;
    assert_sees(
        &desk.page(bare).await,
        &[
            "Severity not set",
            "Module not set",
            "Claim Not claimed",
            "Nobody described it yet.",
        ],
    );
}

#[tokio::test]
async fn publication_is_told_apart_from_the_stage_and_only_an_issue_of_a_tracked_repository_counts()
{
    let verifier = Arc::new(ScriptedVerifier::default());
    verifier.accepts(ALICE_TOKEN, "alice-gh", Some(FULL));
    let world = World::with_tracker(tracker(1, &verifier)).await;
    world.fakes.tracker.signs_in(ALICE_TOKEN, "alice-gh");
    let alice = world.project("acme", "alice").await;
    world
        .app
        .set_tracker_token
        .execute(&alice.actor, TrackerToken::parse(ALICE_TOKEN).unwrap())
        .await
        .unwrap();
    world
        .settings(
            &alice,
            json!({
                "repos": [
                    {"id": "widgets", "remote": "https://github.com/acme/widgets.git"},
                    {"id": "lib", "remote": "https://github.com/acme/lib.git"}
                ],
                "tracker": {
                    "kind": "github",
                    "board": {"owner": "acme", "number": 1, "owner_type": "organization"},
                    "repos": ["acme/widgets"],
                    "default_repo": "acme/widgets",
                    "reader": "alice",
                    "publish": {"when": "claimed_or_severity", "min_severity": "S3"}
                }
            }),
        )
        .await;
    let browser = sign_in(&world, &alice).await;
    let tracked = world
        .item(&alice, Some("gh:acme/widgets#42"), "In the tracker")
        .await;
    let untracked = world
        .item(
            &alice,
            Some("gh:acme/lib#9"),
            "In a repository the tracker leaves out",
        )
        .await;
    let unnumbered = world.item(&alice, None, "Only here").await;

    for (item, tracker_issue) in [
        (tracked, "Tracker issue Published widgets#42"),
        (untracked, "Tracker issue Not published"),
        (unnumbered, "Tracker issue Not published"),
    ] {
        let page = browser.get(&world, &format!("/ui/items/{item}")).await;
        assert_eq!(page.status, StatusCode::OK, "{}", page.text);
        assert_sees(&page, &["Stage Open", tracker_issue]);
    }
}

#[tokio::test]
async fn a_hold_of_each_kind_says_what_it_waits_for_and_what_its_writer_said() {
    let desk = Desk::new().await;
    let item = desk.ticket(50, "Export totals").await;
    let footer = desk.ticket(51, "Totals in the footer").await;
    let header = desk.ticket(52, "Totals in the header").await;
    let holds = format!("/v1/items/{item}/holds");
    let commit = "1111111111111111111111111111111111111111";
    for (until, text) in [
        (
            json!({"kind": "until_item", "item": footer, "reaches": "merged"}),
            "The export reads the footer",
        ),
        (
            json!({"kind": "until_item", "item": header, "reaches": "deployed:production"}),
            "The export reads the header",
        ),
        (
            json!({"kind": "until_commit", "repo": "api", "commit": commit,
                   "environment": "production"}),
            "The fix has to ship first",
        ),
        (json!({"kind": "needs_person"}), "Finance decides the rule"),
    ] {
        let made = desk
            .ok(&desk.bob, &holds, json!({"until": until, "text": text}))
            .await;
        assert_eq!(made["recorded"], "hold", "{made}");
    }

    let page = desk.page(item).await;
    assert_sees(
        &page,
        &[
            "Holds · 4",
            "Until another item is merged widgets#51",
            "The export reads the footer",
            "Until another item is deployed to production widgets#52",
            "The export reads the header",
            "Until a commit is deployed to production 1111111 of api",
            "The fix has to ship first",
            "Needs a person Only a member lifts it.",
            "Finance decides the rule",
        ],
    );
    for other in [footer, header] {
        assert!(
            page.text.contains(&format!(r#"href="/ui/items/{other}""#)),
            "the item waited for is one click away: {}",
            page.text
        );
    }
    let free = desk.ticket(53, "Free to start").await;
    assert_sees(
        &desk.page(free).await,
        &["Holds · 0", "Nothing holds it back."],
    );
}

#[tokio::test]
async fn a_link_of_each_kind_names_the_other_item_in_the_direction_it_was_recorded() {
    let desk = Desk::new().await;
    let older = desk.ticket(60, "Oldest").await;
    let hub = desk.ticket(61, "Hub").await;
    let newest = desk.ticket(62, "Newest").await;
    let mut others = Vec::new();
    for number in 63..69 {
        others.push(desk.ticket(number, &format!("Other {number}")).await);
    }
    let links = format!("/v1/items/{hub}/links");
    for (kind, to) in [
        ("follow_up", others[0]),
        ("sibling", others[1]),
        ("twin", others[2]),
        ("found_at", others[3]),
        ("differs", others[4]),
        ("same", newest),
    ] {
        desk.ok(&desk.alice, &links, json!({"to": to, "kind": kind}))
            .await;
    }
    for (kind, from) in [
        ("follow_up", others[0]),
        ("sibling", others[1]),
        ("twin", others[2]),
        ("found_at", others[3]),
        ("differs", others[5]),
        ("same", older),
    ] {
        desk.ok(
            &desk.alice,
            &format!("/v1/items/{from}/links"),
            json!({"to": hub, "kind": kind}),
        )
        .await;
    }

    let page = desk.page(hub).await;
    assert_sees(
        &page,
        &[
            "Links · 12",
            "Follows up on widgets#63",
            "Followed up by widgets#63",
            "Sibling of widgets#64",
            "Twin of widgets#65",
            "Found while working on widgets#66",
            "Found while working on this item widgets#66",
            "Looks alike, is not the same as widgets#67",
            "Looks alike, is not the same as widgets#68",
            "Same work as widgets#62",
            "Same work as widgets#60",
        ],
    );
    assert!(
        page.text.contains(&format!(r#"href="/ui/items/{older}""#)),
        "{}",
        page.text
    );
}

#[tokio::test]
async fn the_page_lists_what_the_item_is_part_of_its_subtasks_and_what_waits_on_either_side() {
    let desk = Desk::new().await;
    let refunds = desk.ticket(70, "Refunds").await;
    let rates = desk.ticket(71, "Rates table").await;
    let made = desk
        .ok(
            &desk.alice,
            "/v1/items",
            json!({"ref": "gh:acme/widgets#72", "title": "Round each line", "parent": refunds}),
        )
        .await;
    let rounding = made["item"]["id"].as_u64().unwrap();
    desk.ok(
        &desk.alice,
        &format!("/v1/items/{rounding}/dependencies"),
        json!({"blocked_by": rates}),
    )
    .await;

    let part = desk.page(rounding).await;
    assert_sees(
        &part,
        &[
            "Part of widgets#70 ↗ Refunds",
            "Waits for · 1 widgets#71 ↗ Rates table Open",
            "alice created the item as part of #",
        ],
    );
    assert_sees(
        &desk.page(refunds).await,
        &["Subtasks · 0 of 1 done widgets#72 ↗ Round each line Open"],
    );
    let blocker = desk.page(rates).await;
    assert_sees(
        &blocker,
        &["Holds back · 1 widgets#72 ↗ Round each line Open"],
    );
    let shown = visible(&blocker);
    for absent in ["Part of", "Subtasks", "Waits for"] {
        assert!(!shown.contains(absent), "{absent}: {shown}");
    }
}

#[tokio::test]
async fn what_members_wrote_is_printed_as_text_and_never_as_markup() {
    let desk = Desk::new().await;
    let item = desk.ticket(70, "Rates <b>bold</b> & more").await;
    let edited = desk
        .world
        .call(
            axum::http::Method::PATCH,
            &format!("/v1/items/{item}"),
            Some(&desk.alice.token),
            Some(json!({"summary": "<script>alert(1)</script>", "reason": "triage"})),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    desk.ok(
        &desk.bob,
        &format!("/v1/items/{item}/notes"),
        json!({"text": "<img src=x onerror=alert(2)>"}),
    )
    .await;
    desk.ok(
        &desk.bob,
        &format!("/v1/items/{item}/holds"),
        json!({"until": {"kind": "needs_person"}, "text": "<i>ask</i> finance"}),
    )
    .await;

    let page = desk.page(item).await;
    for escaped in [
        "&#60;script&#62;alert(1)&#60;/script&#62;",
        "&#60;img src=x onerror=alert(2)&#62;",
        "&#60;i&#62;ask&#60;/i&#62; finance",
        "Rates &#60;b&#62;bold&#60;/b&#62; &#38; more",
    ] {
        assert!(page.text.contains(escaped), "{escaped}: {}", page.text);
    }
    for raw in ["<script>alert", "<img src=x", "<i>ask", "<b>bold"] {
        assert!(!page.text.contains(raw), "{raw}: {}", page.text);
    }
    assert_sees(&page, &["<script>alert(1)</script>"]);
}

#[tokio::test]
async fn a_claim_in_review_shows_its_pull_request_its_branch_and_what_the_branch_changes() {
    let desk = Desk::new().await;
    let item = desk.ticket(80, "Refund rounding").await;
    let session = desk.bob_claims(item, "desk").await;
    desk.ok(
        &desk.bob,
        "/v1/heartbeat",
        json!({"session_id": session, "checkout": checkout_of(session), "repo": "api",
               "branch": "bob/80-rounding"}),
    )
    .await;
    desk.ok(
        &desk.bob,
        &format!("/v1/items/{item}/review"),
        json!({"pr": "acme/widgets#12"}),
    )
    .await;
    let stored = desk
        .world
        .put(
            &desk.alice,
            &format!("/v1/items/{item}/footprint"),
            json!({"repo": "api", "branch": "bob/80-rounding", "base": "main",
                   "base_sha": "abcd1234", "base_at": "2026-03-01T00:00:00Z",
                   "paths": ["src/billing/round.rs", "src/billing/total.rs"]}),
        )
        .await;
    assert_eq!(stored.status, StatusCode::OK, "{}", stored.body);
    desk.ok(
        &desk.alice,
        "/v1/prs/state",
        json!({"pr": "acme/widgets#12", "mergeable": false}),
    )
    .await;

    let page = desk.page(item).await;
    assert_sees(
        &page,
        &[
            "Pull requests · 1",
            "widgets#12 open conflicts with its base",
            "Branches · 1",
            "bob/80-rounding changes 2 files",
        ],
    );
    assert!(
        page.text
            .contains(r#"href="https://github.com/acme/widgets/pull/12""#),
        "{}",
        page.text
    );
}

#[tokio::test]
async fn the_branch_a_run_of_the_claim_works_on_is_told_from_the_others_of_the_item() {
    let desk = Desk::new().await;
    desk.world
        .settings(
            &desk.alice,
            json!({"repos": [
                {"id": "api", "remote": "https://github.com/acme/api"},
                {"id": "web", "remote": "https://github.com/acme/web"}
            ]}),
        )
        .await;
    let item = desk.world.item(&desk.alice, None, "Refund rounding").await;
    let session = desk.world.session(&desk.bob, "desk").await;
    let names = |branches: Value| {
        let body = json!({"session_id": session, "branches": branches});
        (format!("/v1/items/{item}/claim"), body)
    };
    let of_run = async || {
        for repo in ["api", "web"] {
            let footprint = json!({
                "repo": repo, "branch": format!("bob/80-{repo}"), "base": "main", "base_sha": "abcd1234",
                "base_at": "2026-03-01T00:00:00Z", "paths": ["src/round.rs"],
            });
            let path = format!("/v1/items/{item}/footprint");
            let told = desk.world.put(&desk.alice, &path, footprint).await;
            assert_eq!(told.status, StatusCode::OK, "{}", told.body);
        }
        let path = format!("/ui/api/kanban/items/{item}");
        let window = desk.browser.script(&desk.world, Method::GET, &path, None);
        let window = window.await.body;
        let rows = window["page"]["branches"].as_array().unwrap().clone();
        rows.iter()
            .map(|row| {
                (
                    row["branch"]["label"].as_str().unwrap().to_owned(),
                    row["of_run"].as_bool().unwrap(),
                )
            })
            .collect::<Vec<_>>()
    };
    let rows = |marked: &[(&str, bool)]| {
        marked
            .iter()
            .map(|(label, of_run)| ((*label).to_owned(), *of_run))
            .collect::<Vec<_>>()
    };

    let (claim, one) = names(json!({"web": "bob/80-web"}));
    desk.ok(&desk.bob, &claim, one).await;
    assert_eq!(of_run().await, rows(&[("bob/80-web", true)]));
    let (claim, both) = names(json!({"api": "bob/80-api", "web": "bob/80-web"}));
    desk.ok(&desk.bob, &claim, both).await;
    let neither = rows(&[("bob/80-api", false), ("bob/80-web", false)]);
    assert_eq!(of_run().await, neither, "it may be on either");
    let review = format!("/v1/items/{item}/review");
    desk.ok(&desk.bob, &review, json!({"pr": "acme/web#7"}))
        .await;
    let by_pull = rows(&[("bob/80-api", false), ("bob/80-web", true)]);
    assert_eq!(of_run().await, by_pull);
}

#[tokio::test]
async fn notes_and_evidence_name_who_wrote_them_and_say_when_older_notes_are_left_out() {
    let desk = Desk::new().await;
    let item = desk.ticket(90, "Refund rounding").await;
    desk.bob_claims(item, "desk").await;
    let notes = format!("/v1/items/{item}/notes");
    desk.ok(
        &desk.bob,
        &notes,
        json!({"text": "Seen on the export too."}),
    )
    .await;
    desk.ok(
        &desk.alice,
        &notes,
        json!({"text": "Finance wants it by Friday.", "publish": true}),
    )
    .await;
    desk.ok(
        &desk.bob,
        &format!("/v1/items/{item}/done"),
        json!({"evidence": "Verified on staging: totals match."}),
    )
    .await;

    let page = desk.page(item).await;
    assert_sees(
        &page,
        &[
            "Notes · 2",
            "bob Seen on the export too.",
            "alice Finance wants it by Friday.",
            "also posted on the issue",
            "Evidence · 1",
            "bob Verified on staging: totals match.",
        ],
    );
}

#[tokio::test]
async fn history_names_who_did_what_why_and_each_field_that_changed() {
    let desk = Desk::new().await;
    let item = desk
        .world
        .item(&desk.bob, Some("gh:acme/widgets#95"), "Refund rounding")
        .await;
    let edited = desk
        .world
        .call(
            axum::http::Method::PATCH,
            &format!("/v1/items/{item}"),
            Some(&desk.bob.token),
            Some(json!({"severity": "S2", "module": "billing", "reason": "triage"})),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    let made = desk
        .ok(
            &desk.alice,
            &format!("/v1/items/{item}/holds"),
            json!({"until": {"kind": "needs_person"}, "text": "Finance decides"}),
        )
        .await;
    let hold = made["hold"]["id"].as_u64().unwrap();
    let lifted = desk
        .world
        .delete(
            &desk.alice,
            &format!("/v1/items/{item}/holds/{hold}?reason=Finance%20answered"),
        )
        .await;
    assert_eq!(lifted.status, StatusCode::OK, "{}", lifted.body);
    desk.ok(
        &desk.bob,
        &format!("/v1/items/{item}/notes"),
        json!({"text": "Looking at it."}),
    )
    .await;

    assert_sees(
        &desk.page(item).await,
        &[
            "bob created the item",
            "bob changed its fields",
            "Reason: triage",
            "Severity: not set → S2",
            "Module: not set → billing",
            "alice put a hold on it",
            "alice lifted a hold",
            "Reason: Finance answered",
            "bob wrote a note",
        ],
    );
}

#[tokio::test]
async fn history_comes_newest_first_a_page_at_a_time_by_the_apis_cursor() {
    let desk = Desk::new().await;
    let item = desk.ticket(96, "Refund rounding").await;
    for n in 1..=22 {
        let edited = desk
            .world
            .call(
                axum::http::Method::PATCH,
                &format!("/v1/items/{item}"),
                Some(&desk.alice.token),
                Some(json!({"summary": format!("edit {n:02}"), "reason": "again"})),
            )
            .await;
        assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    }

    let first = desk.page(item).await;
    assert_sees(&first, &["→ edit 22", "→ edit 03"]);
    let shown = visible(&first);
    assert!(!shown.contains("→ edit 02"), "{shown}");
    assert!(!shown.contains("created the item"), "{shown}");
    assert!(!shown.contains("Newest changes"), "{shown}");
    let older = href_of(&first, "Older changes");
    assert!(
        older.starts_with(&format!("/ui/items/{item}?cursor=")),
        "{older}"
    );

    let second = desk.browser.get(&desk.world, &older).await;
    assert_eq!(second.status, StatusCode::OK, "{}", second.text);
    assert_sees(&second, &["→ edit 02", "→ edit 01", "created the item"]);
    let shown = visible(&second);
    assert!(!shown.contains("→ edit 22"), "{shown}");
    assert!(!shown.contains("Older changes"), "{shown}");
    assert_eq!(
        href_of(&second, "Newest changes"),
        format!("/ui/items/{item}")
    );

    let unreadable = desk
        .browser
        .get(&desk.world, &format!("/ui/items/{item}?cursor=yesterday"))
        .await;
    assert_eq!(unreadable.status, StatusCode::OK, "{}", unreadable.text);
    assert_sees(&unreadable, &["→ edit 22"]);
}

#[tokio::test]
async fn a_change_of_a_long_summary_is_shown_by_the_starts_of_both_texts_and_stored_whole() {
    let desk = Desk::new().await;
    let item = desk.ticket(97, "Refund rounding").await;
    let path = format!("/v1/items/{item}");
    let mut answered = Value::Null;
    for letter in ["b", "a"] {
        let edited = desk
            .world
            .call(
                Method::PATCH,
                &path,
                Some(&desk.alice.token),
                Some(json!({"summary": letter.repeat(8000), "reason": "rewritten"})),
            )
            .await;
        assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
        answered = edited.body;
    }
    let change =
        |before: &str, after: &str| json!([{"field": "summary", "before": before, "after": after}]);
    let start = |letter: &str| format!("{}…", letter.repeat(600));
    let starts = change(&start("b"), &start("a"));

    assert_eq!(answered["changes"], starts);
    assert_eq!(answered["item"]["summary"], "a".repeat(8000));
    let history = desk
        .world
        .get(&desk.alice, &format!("{path}/history?limit=1"))
        .await;
    assert_eq!(history.body["events"][0]["payload"]["changes"], starts);
    let feed = desk.world.get(&desk.alice, "/v1/events").await;
    let last = feed.body["events"].as_array().unwrap().last().unwrap();
    assert_eq!(last["payload"]["changes"], starts);
    let shown = format!("Description: {} → {}", start("b"), start("a"));
    assert_sees(&desk.page(item).await, &[&shown]);

    let mut tx = desk.world.store.read().await.unwrap();
    let project = desk.alice.actor.project;
    let stored = tx.events_after(project, None, 10_000).await.unwrap();
    let stored = serde_json::to_value(&stored.last().unwrap().kind).unwrap();
    assert_eq!(
        stored["payload"]["changes"],
        change(&"b".repeat(8000), &"a".repeat(8000))
    );
}

/// The address of the link whose text is `text`.
fn href_of(page: &Page, text: &str) -> String {
    let at = page
        .text
        .find(&format!(">{text}</a>"))
        .unwrap_or_else(|| panic!("no link {text} in {}", page.text));
    let before = &page.text[..at];
    let start = before.rfind(r#"href=""#).unwrap() + r#"href=""#.len();
    let end = before[start..].find('"').unwrap() + start;
    before[start..end].to_owned()
}

#[tokio::test]
async fn an_address_of_no_item_answers_404_in_the_frame_with_a_way_back() {
    let desk = Desk::new().await;
    for path in ["/ui/items/abc", "/ui/items/0", "/ui/items/999999"] {
        let page = desk.browser.get(&desk.world, path).await;
        assert_eq!(page.status, StatusCode::NOT_FOUND, "{path}");
        assert!(page.text.contains(r#"data-region="rail""#), "{path}");
        assert_sees(&page, &["That item does not exist.", "See the queue"]);
    }
}

#[tokio::test]
async fn the_queue_the_claims_and_the_search_lead_from_an_items_title_to_its_page() {
    let desk = Desk::new().await;
    let queued = desk.ticket(97, "Quiet cleanup").await;
    let claimed = desk.ticket(98, "Loud refactor").await;
    desk.bob_claims(claimed, "desk").await;
    let item_page = |id: u64| format!(r#"href="/ui/items/{id}""#);

    let queue = desk
        .browser
        .get(&desk.world, &format!("/ui/queue/{queued}"))
        .await;
    assert!(queue.text.contains(&item_page(queued)), "{}", queue.text);
    let claims = desk
        .browser
        .get(&desk.world, &format!("/ui/claims/{claimed}"))
        .await;
    assert!(claims.text.contains(&item_page(claimed)), "{}", claims.text);
    for (words, id) in [("cleanup", queued), ("refactor", claimed)] {
        let found = desk
            .browser
            .get(&desk.world, &format!("/ui/search?q={words}"))
            .await;
        assert!(
            found.text.contains(&item_page(id)),
            "{words}: {}",
            found.text
        );
    }
}
