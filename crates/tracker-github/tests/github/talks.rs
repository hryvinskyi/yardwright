//! What reviewers say at the lines of a pull request, read through the graph interface.

use serde_json::{Value, json};
use time::Duration;
use time::macros::datetime;

use yw_app::ports::{
    LineSide, MOST_TALK_CHARS, ReviewReader, ReviewTalk, ReviewTalks, TalkComment, TrackerError,
};

use crate::support::{ALICE, GitHub, at, graph, login, token};

fn page(threads: &Value, earlier: bool) -> Value {
    json!({ "repository": { "pullRequest": { "reviewThreads": {
        "pageInfo": { "hasPreviousPage": earlier },
        "nodes": threads,
    } } } })
}

fn comment(author: &Value, body: &str, hunk: &str) -> Value {
    json!({
        "body": body, "url": "https://github.com/acme/widgets/pull/5#discussion_r1",
        "createdAt": "2026-12-14T09:30:00Z", "diffHunk": hunk, "author": author,
    })
}

fn thread(of: &Value, comments: &[Value], others: bool) -> Value {
    let mut thread = json!({
        "isResolved": false, "path": "src/bill.rs", "line": 4, "originalLine": 3,
        "diffSide": "RIGHT",
        "comments": { "pageInfo": { "hasNextPage": others }, "nodes": comments },
    });
    for (name, value) in of.as_object().unwrap() {
        thread[name] = value.clone();
    }
    thread
}

fn said(author: Option<&str>, body: &str) -> TalkComment {
    TalkComment {
        author: author.map(login),
        body: body.to_owned(),
        cut: false,
        at: datetime!(2026-12-14 09:30:00 UTC),
        url: "https://github.com/acme/widgets/pull/5#discussion_r1".to_owned(),
    }
}

async fn read(github: &GitHub) -> Result<ReviewTalks, TrackerError> {
    read_within(github, Duration::seconds(5)).await
}

async fn read_within(github: &GitHub, deadline: Duration) -> Result<ReviewTalks, TrackerError> {
    let token = token(ALICE);
    let read = github.tracker.review_talks(&token, &at(5), deadline).await;
    read.map(|read| read.value)
}

#[tokio::test]
async fn a_conversation_is_read_with_its_line_as_it_stood_when_it_began() {
    let github = GitHub::new();
    let hunk = "@@ -1,2 +1,3 @@\n fn bill() {\n+    round(total)";
    let old = "@@ -7 +6,0 @@\n-    total";
    let bob = json!({ "login": "bob" });
    let threads = json!([
        thread(
            &json!({}),
            &[
                comment(&bob, "Up or down?", hunk),
                comment(&Value::Null, "Up.", hunk)
            ],
            false
        ),
        thread(
            &json!({ "isResolved": true, "line": null, "originalLine": 7, "diffSide": "LEFT" }),
            &[comment(&bob, "Keep it.", old)],
            false,
        ),
        thread(
            &json!({ "line": null, "originalLine": null }),
            &[comment(&bob, "Split this file.", hunk)],
            false,
        ),
    ]);
    github.fake.then_graphql(graph(&page(&threads, false)));

    let talk = |side, line, quote: &str, settled, comments| ReviewTalk {
        path: "src/bill.rs".to_owned(),
        side,
        line,
        quote: quote.to_owned(),
        settled,
        comments,
    };
    assert_eq!(
        read(&github).await.unwrap(),
        ReviewTalks {
            talks: vec![
                talk(
                    LineSide::Now,
                    Some(4),
                    "    round(total)",
                    false,
                    vec![said(Some("bob"), "Up or down?"), said(None, "Up.")],
                ),
                talk(
                    LineSide::Old,
                    Some(7),
                    "    total",
                    true,
                    vec![said(Some("bob"), "Keep it.")]
                ),
                talk(
                    LineSide::Now,
                    None,
                    "",
                    false,
                    vec![said(Some("bob"), "Split this file.")]
                ),
            ],
            more: false,
        }
    );
    let asked = &github.graph_requests()[0]["variables"];
    assert_eq!(
        (&asked["owner"], &asked["name"], &asked["number"]),
        (&json!("acme"), &json!("widgets"), &json!(5))
    );
}

#[tokio::test]
async fn what_is_left_out_of_the_conversations_is_told() {
    let github = GitHub::new();
    let bob = json!({ "login": "bob" });
    let one = |body: &str, others| json!([thread(&json!({}), &[comment(&bob, body, "")], others)]);
    let whole = "é".repeat(MOST_TALK_CHARS);
    let long = format!("{whole}!");
    for (threads, earlier, more, cut) in [
        (one(&whole, false), false, false, false),
        (one(&long, false), false, false, true),
        (one("Why?", true), false, true, false),
        (one("Why?", false), true, true, false),
    ] {
        github.fake.then_graphql(graph(&page(&threads, earlier)));
        let read = read(&github).await.unwrap();
        let first = &read.talks[0].comments[0];
        assert_eq!((read.more, first.cut), (more, cut));
        assert!(first.body.chars().count() <= MOST_TALK_CHARS);
    }
}

#[tokio::test]
async fn a_comment_has_plain_line_ends_and_a_quoted_line_keeps_the_end_its_file_gives_it() {
    let github = GitHub::new();
    let bob = json!({ "login": "bob" });
    let hunk = "@@ -1 +1,2 @@\r\n fn bill() {\r\n+    round(total)\r";
    let threads = json!([thread(
        &json!({}),
        &[comment(&bob, "Up?\r\nOr down?", hunk)],
        false
    )]);
    github.fake.then_graphql(graph(&page(&threads, false)));
    let read = read(&github).await.unwrap();
    assert_eq!(read.talks[0].comments[0].body, "Up?\nOr down?");
    assert_eq!(read.talks[0].quote, "    round(total)\r");
}

#[tokio::test]
async fn an_answer_is_waited_for_no_longer_than_the_deadline() {
    let github = GitHub::new();
    let late = graph(&page(&json!([]), false)).delayed(std::time::Duration::from_secs(2));
    github.fake.then_graphql(late);
    assert!(matches!(
        read_within(&github, Duration::milliseconds(100)).await,
        Err(TrackerError::Transient { .. })
    ));
}

#[tokio::test]
async fn a_number_that_is_no_pull_request_is_refused() {
    let github = GitHub::new();
    let none = json!({ "repository": { "pullRequest": null } });
    github.fake.then_graphql(graph(&none));
    assert!(matches!(
        read(&github).await,
        Err(TrackerError::Refused { .. })
    ));
}
