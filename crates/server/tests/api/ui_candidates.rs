//! Candidates (`/ui/candidates`) through the real router: the proposals in their groups, one of them with
//! all that somebody who decides on it looks at, what became of it, what it lacks of the version before it,
//! an address of no proposal, when the rail leads here, and the escaping of what others wrote.

use axum::http::StatusCode;
use serde_json::{Value, json};
use time::Duration;

use crate::proposals::{candidate, done, leads, proposes};
use crate::support::{Person, World};
use crate::ui_support::{Browser, Page, sign_in, team};

const PATH: &str = "/ui/candidates";

/// Proposes this candidate and gives the number of the proposal.
async fn number(world: &World, who: &Person, proposed: Value) -> u64 {
    let made = proposes(world, who, proposed).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    made.body["proposal"]["id"].as_u64().unwrap()
}

/// The page with the proposal of this number.
async fn beside(world: &World, browser: &Browser, id: u64) -> Page {
    let page = browser.get(world, &format!("{PATH}/{id}")).await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.text);
    page
}

/// Has bob publish what alice approves, until the program tells this `fact`.
async fn publishes(world: &World, alice: &Person, bob: &Person, id: u64, fact: Value) {
    done(world, alice, id, "approve", json!({})).await;
    done(world, bob, id, "publication/begin", leads("one")).await;
    done(world, bob, id, "publication/ask", leads("one")).await;
    let body = json!({"hand": "one", "fact": fact});
    done(world, bob, id, "publication/record", body).await;
}

fn live(version: &str) -> Value {
    json!({"kind": "live", "version": version, "names_commit": true})
}

/// A text of the page without its tags and with single spaces, from its inspector on.
fn inspector(page: &Page) -> String {
    let (_, inspector) = page.text.split_once(r#"<aside class="insp""#).unwrap();
    let (inspector, _) = inspector.split_once("</aside>").unwrap();
    let mut text = String::new();
    let mut is_tag = false;
    for one in inspector.chars() {
        match one {
            '<' => is_tag = true,
            '>' => {
                is_tag = false;
                text.push(' ');
            }
            _ if !is_tag => text.push(one),
            _ => {}
        }
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ")
}

#[track_caller]
fn holds(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "no {part:?} in {text}");
    }
}

#[tokio::test]
async fn a_member_reads_all_that_somebody_who_decides_looks_at() {
    let (world, _alice, bob) = team().await;
    let id = number(&world, &bob, candidate('1', 2)).await;
    let page = beside(&world, &sign_in(&world, &bob).await, id).await;
    let title = "Invoices ".repeat(20);
    let changes = format!("0 adds 1 commit · 111111111111 {}", title.trim());
    holds(
        &inspector(&page),
        &[
            "waits for approval",
            "release for production",
            "Proposed by BO bob 09:00",
            "Joined onto main bbbbbbbbbbbb",
            "Joined commit cccccccccccc",
            "Checked bob-mac 08:50",
            "tests",
            &format!("Key 111111111111-{id}"),
            "Changes · 2",
            &changes,
            "deploy 1.0.0",
            r#"service &#34;shop&#34;"#,
            "takes SHOP_TOKEN",
            "yw knows of no version that worked there before.",
            "Deploy the version before it.",
            "Restore the snapshot. migrations/7.sql 0",
            "It was compared with candidate eeeeeeeeeeee , which is not the last version there.",
            "Not all that candidate eeeeeeeeeeee brought is in it:",
            "v1 aaaaaaaaaaaa which that version was joined onto not known whether it is here",
            "7 222222222222 Taxes not here, or not all of it",
            "Who may approve it AL alice",
        ],
    );
    assert!(page.text.contains("gh:acme/widgets#1"), "{}", page.text);
    assert!(!page.text.contains("yw candidate publish"), "{}", page.text);
}

#[tokio::test]
async fn the_page_tells_what_becomes_of_a_proposal() {
    let (world, alice, bob) = team().await;
    let browser = sign_in(&world, &bob).await;
    let id = number(&world, &bob, candidate('1', 1)).await;
    done(&world, &alice, id, "approve", json!({})).await;
    let approved = inspector(&beside(&world, &browser, id).await);
    holds(
        &approved,
        &[
            "Approved by AL alice",
            "In a terminal on bob-mac , where it was checked: yw candidate publish 111111111111",
        ],
    );
    done(&world, &bob, id, "publication/begin", leads("one")).await;
    done(&world, &bob, id, "publication/ask", leads("one")).await;
    let asked = inspector(&beside(&world, &browser, id).await);
    holds(
        &asked,
        &[
            "being published",
            "may work until 09:06",
            "Being published by BO bob bob-mac",
        ],
    );
    assert!(!asked.contains("yw candidate publish"), "{asked}");
    let taken = json!({"hand": "one", "fact": {"kind": "taken", "reference": "run 7"}});
    done(&world, &bob, id, "publication/record", taken).await;
    let taken = inspector(&beside(&world, &browser, id).await);
    holds(&taken, &["accepted, not live yet", "accepted as run 7 ."]);
    let fact = json!({"hand": "one", "fact": live("1.4.0")});
    done(&world, &bob, id, "publication/record", fact).await;
    let published = beside(&world, &browser, id).await;
    holds(
        &inspector(&published),
        &["Published as 1.4.0 .", "Closed by BO bob"],
    );
    assert!(!published.text.contains("Who may approve it"));
    assert!(!published.text.contains("yw candidate publish"));

    let why = json!({"why": "The gateway is down"});
    let failed = json!({"kind": "failed", "why": "The gateway is down"});
    let other = json!({"kind": "other_commit", "version": "1.3.9", "commit": "f".repeat(40)});
    let ends = [
        (
            '2',
            Some(failed),
            "Its publication failed. The gateway is down",
        ),
        (
            '3',
            Some(other),
            "1.3.9 works there, and that is another commit, ffffffffffff .",
        ),
        ('4', None, "It was declined. The gateway is down"),
    ];
    for (digit, fact, told) in ends {
        world.fakes.clock.advance(Duration::minutes(1));
        let id = number(&world, &bob, candidate(digit, 1)).await;
        match fact {
            Some(fact) => publishes(&world, &alice, &bob, id, fact).await,
            None => {
                done(&world, &alice, id, "decline", why.clone()).await;
            }
        }
        holds(&inspector(&beside(&world, &browser, id).await), &[told]);
    }
    world.fakes.clock.advance(Duration::minutes(1));
    let id = number(&world, &bob, candidate('5', 1)).await;
    done(&world, &bob, id, "withdraw", json!({})).await;
    let taken_back = inspector(&beside(&world, &browser, id).await);
    holds(
        &taken_back,
        &[
            "It was taken back before anything was published.",
            "is 1.4.0 : candidate 111111111111 at cccccccccccc",
            "after that came candidate 333333333333",
        ],
    );
}

#[tokio::test]
async fn whoever_decides_learns_how_the_candidate_stands_to_the_last_version() {
    let (world, alice, bob) = team().await;
    let browser = sign_in(&world, &alice).await;
    let of = |digit: char, since: Option<(char, Value)>| {
        let mut proposed = candidate(digit, 1);
        proposed["leaves_out"] = since.map_or(Value::Null, |(since, changes)| {
            json!({"since": since.to_string().repeat(64), "base": null, "changes": changes})
        });
        proposed
    };
    let first = number(&world, &bob, of('1', None)).await;
    let page = beside(&world, &browser, first).await;
    assert!(!inspector(&page).contains("compared"), "{}", page.text);
    publishes(&world, &alice, &bob, first, live("1.0.0")).await;

    let moved = json!([
        {"name": "0", "revision": "9".repeat(40), "title": "", "how": "other_revision"},
    ]);
    let other = "It was compared with candidate";
    let cases = [
        (
            '2',
            None,
            "Nobody compared it with the last version.",
            false,
        ),
        (
            '3',
            Some(('1', json!([]))),
            "It holds all that candidate 111111111111 brought.",
            false,
        ),
        (
            '4',
            Some(('1', moved)),
            "0 999999999999 here at another commit, 111111111111",
            false,
        ),
        (
            '5',
            Some(('e', json!([]))),
            "It holds all that candidate eeeeeeeeeeee brought.",
            true,
        ),
    ];
    for (digit, since, told, is_with_other) in cases {
        let id = number(&world, &bob, of(digit, since)).await;
        let text = inspector(&beside(&world, &browser, id).await);
        holds(&text, &[told]);
        assert_eq!(text.contains(other), is_with_other, "{text}");
    }
}

#[tokio::test]
async fn an_open_proposal_stays_in_the_list_however_many_closed_after_it() {
    let (world, alice, bob) = team().await;
    let old = number(&world, &bob, candidate('1', 1)).await;
    for _ in 0..26 {
        let id = number(&world, &bob, candidate('2', 1)).await;
        done(&world, &bob, id, "withdraw", json!({})).await;
    }
    let row = |id: u64, query: &str| {
        format!(r#"<a class="row__t" data-inspect href="{PATH}/{id}{query}">"#)
    };
    let rows = |page: &Page| page.text.matches(r#"<a class="row__t""#).count();
    let page = sign_in(&world, &alice).await.get(&world, PATH).await;
    assert_eq!(rows(&page), 26);
    let (waiting, closed) = page.text.split_once("<b>Closed</b>").unwrap();
    assert!(waiting.contains("<b>Waiting for your approval</b>"));
    assert!(waiting.contains(&row(old, "")), "{waiting}");
    assert!(
        closed.contains(r#"href="/ui/candidates?all=1""#),
        "{closed}"
    );

    let browser = sign_in(&world, &bob).await;
    let all = browser.get(&world, &format!("{PATH}/{old}?all=1")).await;
    assert_eq!(rows(&all), 27);
    assert!(all.text.contains("<b>Open</b>"));
    assert!(all.text.contains(&row(old, "?all=1")), "{}", all.text);
    assert!(!all.text.contains("Show more"));
}

#[tokio::test]
async fn an_address_of_no_proposal_shows_the_list_and_says_so() {
    let (world, alice, bob) = team().await;
    let dave = world.project("globex", "dave").await;
    let foreign = number(&world, &dave, candidate('3', 1)).await;
    number(&world, &bob, candidate('1', 1)).await;
    let browser = sign_in(&world, &alice).await;
    for segment in [foreign.to_string(), "111111111111".to_owned()] {
        let page = browser.get(&world, &format!("{PATH}/{segment}")).await;
        assert_eq!(page.status, StatusCode::NOT_FOUND, "{segment}");
        holds(
            &page.text,
            &["There is no such candidate.", "111111111111</span>"],
        );
        assert!(!page.text.contains("333333333333"), "{}", page.text);
    }
}

#[tokio::test]
async fn the_rail_leads_here_once_a_project_publishes_candidates() {
    let (world, alice, bob) = team().await;
    let browser = sign_in(&world, &alice).await;
    let link = r#"<a href="/ui/candidates""#;
    let queue = async || browser.get(&world, "/ui/queue").await;
    assert!(!queue().await.text.contains(link));
    let page = browser.get(&world, PATH).await;
    assert!(page.is_at(PATH));
    holds(
        &page.text,
        &["No candidate was proposed yet.", "yw candidate propose"],
    );

    let recipients = json!({"recipients": [{"name": "production", "approvers": ["alice"]}]});
    world.settings(&alice, recipients).await;
    let waiting = r#"1<span class="sr"> waiting for you</span>"#;
    assert!(!queue().await.entry(PATH).contains(waiting));
    number(&world, &bob, candidate('1', 1)).await;
    world.settings(&alice, json!({"recipients": []})).await;
    let entry = queue().await;
    assert!(entry.entry(PATH).contains('1'), "{}", entry.entry(PATH));
    let of_bob = sign_in(&world, &bob).await.get(&world, "/ui/queue").await;
    assert!(!of_bob.entry(PATH).contains('1'), "{}", of_bob.entry(PATH));
}

#[tokio::test]
async fn what_others_wrote_is_printed_as_text() {
    let (world, alice, bob) = team().await;
    let mut proposed = candidate('1', 1);
    let markup = "<img src=x onerror=alert(1)>";
    proposed["name"] = json!(markup);
    proposed["changes"][0]["name"] = json!(markup);
    proposed["changes"][0]["title"] = json!(markup);
    proposed["check"]["by"] = json!([markup]);
    proposed["way"]["program"] = json!(markup);
    proposed["way"]["settings"] = json!({"service": format!("\"{markup}\"")});
    proposed["way_back"] = json!(format!("{markup}\u{202e}"));
    proposed["by_hand"][0]["what"] = json!(markup);
    proposed["leaves_out"]["changes"][0]["title"] = json!(markup);
    let id = number(&world, &bob, proposed).await;
    let page = beside(&world, &sign_in(&world, &alice).await, id).await;
    assert!(!page.text.contains("<img"), "{}", page.text);
    assert!(!page.text.contains('\u{202e}'), "{}", page.text);
    assert!(
        page.text.matches("&#60;img src=x").count() >= 9,
        "{}",
        page.text
    );
}
