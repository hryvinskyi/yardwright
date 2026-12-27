//! The stand-in for the tracker: it creates issues numbered in order, records every call, answers
//! what the test scripts, and can lose its answer after the issue was made.

use time::{Duration, OffsetDateTime};

use yw_domain::item::Title;
use yw_domain::member::ExternalLogin;
use yw_domain::tracker::{IssueNumber, TrackerRepo};

use super::{FakeTracker, Scripted, TrackerCall};
use crate::ports::{NewIssue, Tracker, TrackerError};
use crate::tracker_token::TrackerToken;

fn token(text: &str) -> TrackerToken {
    TrackerToken::parse(text).unwrap()
}

fn issue(body: &str) -> NewIssue {
    NewIssue {
        repo: TrackerRepo::parse("acme/widgets").unwrap(),
        title: Title::parse("Rounding in invoices").unwrap(),
        body: body.to_owned(),
        assignee: None,
    }
}

#[tokio::test]
async fn an_issue_made_before_the_answer_was_lost_is_found_by_its_marker_and_its_creator() {
    let tracker = FakeTracker::default();
    tracker.signs_in("alice-token", "alice-gh");
    tracker.answer_next(Scripted::TimeOutAfterCreating);
    let deadline = Duration::seconds(3);
    let lost = tracker
        .create_issue(
            &token("alice-token"),
            &issue("<!-- yw item 7 -->"),
            deadline,
        )
        .await;
    assert!(matches!(lost, Err(TrackerError::TimedOut)), "{lost:?}");
    let made = tracker
        .create_issue(
            &token("alice-token"),
            &issue("<!-- yw item 8 -->"),
            deadline,
        )
        .await
        .unwrap();
    assert_eq!(made.value, IssueNumber::new(2).unwrap());

    let repo = TrackerRepo::parse("acme/widgets").unwrap();
    let alice = ExternalLogin::parse("alice-gh").unwrap();
    let bob = ExternalLogin::parse("bob-gh").unwrap();
    let since = OffsetDateTime::UNIX_EPOCH;
    let alice_token = token("alice-token");
    let marker = "<!-- yw item 7 -->";
    let found = |creator| tracker.find_marked_issue(&alice_token, &repo, marker, creator, since);
    assert_eq!(found(&alice).await.unwrap(), IssueNumber::new(1).ok());
    assert_eq!(found(&bob).await.unwrap(), None);

    let calls = tracker.calls();
    assert!(matches!(
        &calls[0],
        TrackerCall::CreateIssue { token, deadline: asked, .. }
            if token == "alice-token" && *asked == deadline
    ));
}
