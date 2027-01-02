//! Candidates (`/ui/candidates`) through the real router: the proposals in their groups, one of them with
//! all that somebody who decides on it looks at, what became of it, what it lacks of the version before it,
//! an address of no proposal, when the rail leads here, and the escaping of what others wrote.

use axum::http::StatusCode;
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};

use yw_app::ports::Store;
use yw_app::records::Moved;
use yw_server::ui::LANGUAGE_COOKIE;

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

/// Moves the project of this member away, so that here it is only read.
async fn is_only_read(world: &World, who: &Person) {
    let moved = Moved {
        at: OffsetDateTime::UNIX_EPOCH,
        to: None,
    };
    let mut tx = Store::begin(&*world.store).await.unwrap();
    let project = who.actor.project;
    tx.set_project_moved(project, Some(&moved)).await.unwrap();
    tx.commit().await.unwrap();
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
    let changes = format!(
        "0 adds 1 commit · 111111111111 {} gh:acme/widgets#1",
        title.trim()
    );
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
            "Not all that candidate eeeeeeeeeeee brought is in it:",
            "v1 aaaaaaaaaaaa which that version was joined onto not known whether it is here",
            "7 222222222222 Taxes not here, or not all of it",
            "Who may approve it AL alice",
        ],
    );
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
    let unclear = json!([
        {"name": "0", "revision": "1".repeat(40), "title": "", "how": "unclear"},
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
            '6',
            Some(('1', unclear)),
            "It is not known whether all that candidate 111111111111 brought is in it:",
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
    let path = format!("{PATH}/{old}");
    let sent = all.hidden_fields(&format!("{path}/withdraw"));
    let back = browser
        .post(&world, &format!("{path}/withdraw"), &sent)
        .await;
    assert_eq!(back.location(), format!("{path}?all=1"));
}

#[tokio::test]
async fn the_page_tells_its_scripts_which_candidates_are_open_published_or_closed() {
    let (world, alice, bob) = team().await;
    let browser = sign_in(&world, &bob).await;
    let empty = browser.get(&world, PATH).await;
    let desk = r#"<div class="candidate-desk" data-candidate-desk data-writable hidden></div>"#;
    holds(&empty.text, &[desk, "No candidate was proposed yet."]);

    let shipped = number(&world, &bob, candidate('1', 1)).await;
    publishes(&world, &alice, &bob, shipped, live("1.4.0")).await;
    let declined = number(&world, &bob, candidate('2', 1)).await;
    done(&world, &alice, declined, "decline", json!({"why": "No"})).await;
    number(&world, &bob, candidate('3', 1)).await;
    let page = browser.get(&world, PATH).await;
    for (digit, place) in [('1', "published"), ('2', "closed"), ('3', "open")] {
        let whole = digit.to_string().repeat(64);
        let row = format!(r#"data-candidate="{whole}" data-place="{place}""#);
        holds(&page.text, &[&row]);
    }

    let among = async |ids: Vec<String>| {
        let path = format!("/ui/api/candidates/published?among={}", ids.join(","));
        let answer = browser.get(&world, &path).await;
        let body: Value = serde_json::from_str(&answer.text).unwrap();
        (answer.status, body)
    };
    let all = ["1", "2", "3", "4"].map(|digit| digit.repeat(64)).to_vec();
    let published = json!({"published": ["1".repeat(64)]});
    assert_eq!(among(all).await, (StatusCode::OK, published));
    let too_many = (0..22).map(|number| format!("{number:064}")).collect();
    for unfit in [vec!["1".repeat(63)], too_many] {
        let (status, body) = among(unfit).await;
        assert_eq!(
            (status, &body["error"]["code"]),
            (StatusCode::UNPROCESSABLE_ENTITY, &json!("invalid_request"))
        );
    }
}

#[tokio::test]
async fn a_publisher_gets_a_place_for_the_button_and_everybody_the_command() {
    let (world, alice, bob) = team().await;
    let production = json!({"name": "production", "approvers": ["alice"], "publishers": ["bob"]});
    world
        .settings(&alice, json!({"recipients": [production]}))
        .await;
    let id = number(&world, &bob, candidate('1', 1)).await;
    done(&world, &alice, id, "approve", json!({})).await;
    let (of_alice, of_bob) = (sign_in(&world, &alice).await, sign_in(&world, &bob).await);
    let command = "yw candidate publish 111111111111";
    let place = |goes_on: bool| {
        format!(
            r#"data-publish-here data-proposal="{id}" data-candidate="{}" data-goes-on="{goes_on}""#,
            "1".repeat(64)
        )
    };
    let no_publisher = beside(&world, &of_alice, id).await;
    holds(&no_publisher.text, &[command]);
    assert!(!no_publisher.text.contains("data-publish-here"));
    let publisher = beside(&world, &of_bob, id).await;
    holds(&publisher.text, &[command, &place(false)]);

    done(&world, &bob, id, "publication/begin", leads("one")).await;
    done(&world, &bob, id, "publication/ask", leads("one")).await;
    world.fakes.clock.advance(Duration::minutes(7));
    let silent = beside(&world, &of_bob, id).await;
    holds(&silent.text, &[command, &place(true)]);

    is_only_read(&world, &alice).await;
    let closed = beside(&world, &of_bob, id).await;
    holds(&closed.text, &[command]);
    assert!(!closed.text.contains("data-publish-here"));
}

#[tokio::test]
async fn whoever_looks_learns_that_older_open_ones_are_not_shown() {
    let (world, _alice, bob) = team().await;
    let browser = sign_in(&world, &bob).await;
    let note = "Older open ones are not shown.";
    for at in 0..200 {
        let mut proposed = candidate('1', 1);
        proposed["candidate"] = json!(format!("{at:064x}"));
        number(&world, &bob, proposed).await;
    }
    assert!(!browser.get(&world, PATH).await.text.contains(note));
    number(&world, &bob, candidate('f', 1)).await;
    holds(&browser.get(&world, PATH).await.text, &[note]);
}

#[tokio::test]
async fn a_candidate_that_another_publication_overtook_is_to_be_proposed_anew() {
    let (world, alice, bob) = team().await;
    let browser = sign_in(&world, &alice).await;
    let failed = json!({"kind": "failed", "why": "The gateway is down"});
    let cases = [
        (
            ('1', '2'),
            live("1.5.0"),
            "After this was proposed, 1.5.0 was published there, 09:01",
        ),
        (
            ('3', '4'),
            failed,
            "After this was proposed, the publication of another candidate failed there, 09:02",
        ),
    ];
    for ((earlier, later), fact, told) in cases {
        let id = number(&world, &bob, candidate(earlier, 1)).await;
        world.fakes.clock.advance(Duration::minutes(1));
        let next = number(&world, &bob, candidate(later, 1)).await;
        publishes(&world, &alice, &bob, next, fact).await;
        let page = beside(&world, &browser, id).await;
        let text = inspector(&page);
        holds(&text, &["needs to be proposed anew", told]);
        assert!(!text.contains("Who may approve it"), "{text}");
        assert!(!page.entry(PATH).contains("waiting for you"));
        assert_eq!(offered(&world, &browser, id).await, ["decline", "withdraw"]);
    }
}

#[tokio::test]
async fn a_publication_that_waits_is_marked_when_its_approval_counts_no_more() {
    let (world, alice, bob) = team().await;
    let browser = sign_in(&world, &alice).await;
    let id = number(&world, &bob, candidate('1', 1)).await;
    let taken = json!({"kind": "taken", "reference": "run 7"});
    publishes(&world, &alice, &bob, id, taken).await;
    let approver = json!({"recipients": [{"name": "production", "approvers": ["bob"]}]});
    world.settings(&alice, approver).await;
    let page = beside(&world, &browser, id).await;
    assert_eq!(page.text.matches("needs another approval").count(), 2);
}

#[tokio::test]
async fn an_address_of_no_proposal_shows_the_list_and_says_so() {
    let (world, alice, bob) = team().await;
    let dave = world.project("globex", "dave").await;
    let foreign = number(&world, &dave, candidate('3', 1)).await;
    number(&world, &bob, candidate('1', 1)).await;
    let browser = sign_in(&world, &alice).await;
    let too_large = (i64::MAX as u64 + 1).to_string();
    for segment in [foreign.to_string(), "111111111111".to_owned(), too_large] {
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
async fn now_shows_the_candidates_that_wait_for_the_approval_of_whoever_looks() {
    let (world, alice, bob) = team().await;
    let (of_alice, of_bob) = (sign_in(&world, &alice).await, sign_in(&world, &bob).await);
    let shown = async |browser: &Browser, id: u64| {
        let page = browser.get(&world, "/ui/").await;
        page.text.contains(&format!(r#"href="{PATH}/{id}""#))
    };
    let id = number(&world, &bob, candidate('1', 1)).await;
    assert!(shown(&of_alice, id).await);
    assert!(!shown(&of_bob, id).await);
    done(&world, &alice, id, "approve", json!({})).await;
    assert!(!shown(&of_alice, id).await);

    let approver = json!({"recipients": [{"name": "production", "approvers": ["bob"]}]});
    world.settings(&alice, approver).await;
    assert!(shown(&of_bob, id).await, "the approval lost its force");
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

/// Sends the form of the page that decides in this way on the proposal, with these words.
async fn sends(world: &World, browser: &Browser, id: u64, step: &str, why: &str) -> Page {
    let fields = [("csrf", browser.token.as_str()), ("why", why)];
    let path = format!("{PATH}/{id}/{step}");
    browser.post(world, &path, &fields).await
}

/// Sends the form of `page` that gives the publication of the proposal up, with these words.
async fn gives_up(world: &World, browser: &Browser, page: &Page, id: u64, why: &str) -> Page {
    let path = format!("{PATH}/{id}/give-up");
    let hidden = page.hidden_fields(&path);
    let written = hidden
        .iter()
        .map(|(name, value)| (*name, value.replace("&#34;", "\"")));
    let mut fields: Vec<(&str, String)> = written.collect();
    fields.push(("why", why.to_owned()));
    let fields: Vec<(&str, &str)> = fields
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    browser.post(world, &path, &fields).await
}

/// As [`sends`], and it is done.
async fn decides(world: &World, browser: &Browser, id: u64, step: &str, why: &str) -> String {
    let answer = sends(world, browser, id, step, why).await;
    is_done(world, browser, id, &answer).await
}

/// What the inspector shows after `answer`, which sends the browser back to the proposal.
async fn is_done(world: &World, browser: &Browser, id: u64, answer: &Page) -> String {
    assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.text);
    assert_eq!(answer.location(), format!("{PATH}/{id}"));
    inspector(&beside(world, browser, id).await)
}

/// The steps that the page of the proposal has a form for.
async fn offered(world: &World, browser: &Browser, id: u64) -> Vec<&'static str> {
    let page = beside(world, browser, id).await;
    let action = |step: &&str| format!(r#"action="{PATH}/{id}/{step}""#);
    let steps = ["approve", "decline", "withdraw", "give-up"].into_iter();
    steps
        .filter(|step| page.text.contains(&action(step)))
        .collect()
}

#[tokio::test]
async fn whoever_may_decide_does_so_beside_the_proposal() {
    let (world, alice, bob) = team().await;
    let browser = sign_in(&world, &alice).await;
    let id = number(&world, &bob, candidate('1', 1)).await;
    assert_eq!(
        offered(&world, &browser, id).await,
        ["approve", "decline", "withdraw"]
    );
    let approved = decides(&world, &browser, id, "approve", "").await;
    holds(&approved, &["Approved by AL alice"]);
    assert_eq!(offered(&world, &browser, id).await, ["withdraw"]);
    let back = decides(&world, &browser, id, "withdraw", " ").await;
    holds(&back, &["taken back"]);
    assert_eq!(offered(&world, &browser, id).await, [""; 0]);

    let id = number(&world, &bob, candidate('2', 1)).await;
    let why = "Not on a Friday.\r\nAsk again on Monday.";
    let declined = decides(&world, &browser, id, "decline", why).await;
    holds(&declined, &["Not on a Friday. Ask again on Monday."]);
}

#[tokio::test]
async fn a_form_that_may_not_decide_changes_nothing() {
    let (world, alice, bob) = team().await;
    let (of_alice, of_bob) = (sign_in(&world, &alice).await, sign_in(&world, &bob).await);
    let id = number(&world, &bob, candidate('1', 1)).await;
    assert_eq!(offered(&world, &of_bob, id).await, ["withdraw"]);
    let path = format!("{PATH}/{id}/approve");
    let forged: [&[(&str, &str)]; 2] = [&[], &[("csrf", &of_bob.token)]];
    for fields in forged {
        let answer = of_alice.post(&world, &path, fields).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.text);
    }
    let refused = sends(&world, &of_bob, id, "approve", "").await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    let words =
        "You are not among those who may approve what goes to this recipient; who may: alice";
    let back = format!(r#"href="{PATH}/{id}""#);
    holds(&refused.text, &[words, &back]);
    let wordless = sends(&world, &of_alice, id, "decline", "  ").await;
    assert_eq!(wordless.status, StatusCode::UNPROCESSABLE_ENTITY);
    let cookie = format!("{}; {LANGUAGE_COOKIE}=uk", of_alice.cookie);
    let ukrainian = Browser {
        cookie,
        token: of_alice.token.clone(),
    };
    let wordless = sends(&world, &ukrainian, id, "decline", "").await;
    holds(
        &wordless.text,
        &["лова до пропозиції — від 1 до 2000 символів"],
    );
    let untouched = inspector(&beside(&world, &of_bob, id).await);
    holds(&untouched, &["waits for approval"]);
}

#[tokio::test]
async fn a_publication_that_began_is_given_up_by_a_form_of_its_own() {
    let (world, alice, bob) = team().await;
    let browser = sign_in(&world, &alice).await;
    let id = number(&world, &bob, candidate('1', 1)).await;
    done(&world, &alice, id, "approve", json!({})).await;
    done(&world, &bob, id, "publication/begin", leads("one")).await;
    done(&world, &bob, id, "publication/ask", leads("one")).await;
    let page = beside(&world, &browser, id).await;
    holds(
        &inspector(&page),
        &["You can take it back at 09:06 at the earliest"],
    );
    assert_eq!(offered(&world, &browser, id).await, [""; 0]);

    world.fakes.clock.advance(Duration::minutes(7));
    let late = sends(&world, &browser, id, "withdraw", "The accountants object").await;
    assert_eq!(late.status, StatusCode::CONFLICT);
    holds(&late.text, &["Its publication began in the meantime"]);
    assert_eq!(offered(&world, &browser, id).await, ["give-up"]);
    let silent = inspector(&beside(&world, &browser, id).await);
    holds(
        &silent,
        &["nothing was heard of it since", "yw candidate publish"],
    );
    let page = beside(&world, &browser, id).await;
    let wordless = gives_up(&world, &browser, &page, id, "").await;
    assert_eq!(wordless.status, StatusCode::UNPROCESSABLE_ENTITY);
    let why = "The server is gone";
    let unread = [
        ("csrf", browser.token.as_str()),
        ("why", why),
        ("outside", "{"),
    ];
    let path = format!("{PATH}/{id}/give-up");
    let unread = browser.post(&world, &path, &unread).await;
    assert_eq!(unread.status, StatusCode::UNPROCESSABLE_ENTITY);

    done(&world, &bob, id, "publication/begin", leads("one")).await;
    done(&world, &bob, id, "publication/ask", leads("one")).await;
    let taken = json!({"hand": "one", "fact": {"kind": "taken", "reference": "run 7"}});
    done(&world, &bob, id, "publication/record", taken).await;
    let hand = json!({"hand": "one"});
    done(&world, &bob, id, "publication/let-go", hand).await;
    world.fakes.clock.advance(Duration::minutes(7));
    let stale = gives_up(&world, &browser, &page, id, why).await;
    assert_eq!(stale.status, StatusCode::CONFLICT);
    holds(&stale.text, &["Its publication went on in the meantime"]);
    let page = beside(&world, &browser, id).await;
    holds(&inspector(&page), &["accepted, not live yet"]);
    let given_up = gives_up(&world, &browser, &page, id, why).await;
    let given_up = is_done(&world, &browser, id, &given_up).await;
    holds(
        &given_up,
        &["whether it was published is not known. The server is gone"],
    );
}

#[tokio::test]
async fn a_project_that_is_only_read_shows_its_candidates_without_forms() {
    let (world, alice, bob) = team().await;
    let id = number(&world, &bob, candidate('1', 1)).await;
    let browser = sign_in(&world, &alice).await;
    is_only_read(&world, &alice).await;
    assert_eq!(offered(&world, &browser, id).await, [""; 0]);
    let refused = sends(&world, &browser, id, "approve", "").await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.text);
    let page = beside(&world, &browser, id).await;
    holds(&inspector(&page), &["waits for approval"]);
    holds(&page.text, &["data-candidate-desk hidden>"]);
}
