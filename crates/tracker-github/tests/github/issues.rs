//! Issues and comments: an issue opened with its item's marker and found again by it when the
//! answer was lost, also by a listing under another member's token; a comment found by its marker
//! so a retry posts nothing twice; a close that leaves a closed issue alone and refuses a pull
//! request.

use std::time::Duration;

use yw_app::ports::{NewIssue, Tracker, TrackerError};
use yw_domain::ids::ItemId;
use yw_domain::item::Title;
use yw_domain::tracker::{
    AllowanceLeft, CloseReason, CommentMarker, IssueBody, IssueNumber, issue_marker,
};

use crate::support::{ALICE, BOB, GitHub, NOW, REPO, at, login, repo, token};

fn new_issue(item: u64) -> NewIssue {
    NewIssue {
        repo: repo(),
        title: Title::parse("Fix the login page").unwrap(),
        body: IssueBody::parse("The form does not submit.")
            .unwrap()
            .marked(ItemId(item)),
        assignee: None,
    }
}

#[tokio::test]
async fn an_issue_whose_answer_was_lost_is_found_by_its_marker_and_not_opened_twice() {
    let github = GitHub::new();
    github.fake.stall_next_write(Duration::from_secs(2));
    let lost = github
        .tracker
        .create_issue(
            &token(ALICE),
            &new_issue(12),
            time::Duration::milliseconds(300),
        )
        .await;
    assert_eq!(lost, Err(TrackerError::TimedOut));
    let found = github
        .tracker
        .find_marked_issue(
            &token(ALICE),
            &repo(),
            &issue_marker(ItemId(12)),
            &login("alice"),
            NOW - time::Duration::minutes(5),
        )
        .await
        .unwrap();
    assert_eq!(found, Some(IssueNumber::new(1).unwrap()));
    let issues = github.fake.issues(REPO);
    assert_eq!(issues.len(), 1);
    assert!(
        issues[0].body.ends_with("<!-- yw item 12 -->"),
        "{issues:?}"
    );
}

#[tokio::test]
async fn an_opened_issue_answers_its_number() {
    let github = GitHub::new();
    github.fake.open_issue(REPO, "bob", "Older", "");
    let opened = github
        .tracker
        .create_issue(&token(ALICE), &new_issue(3), time::Duration::seconds(3))
        .await
        .map(|opened| opened.value);
    assert_eq!(opened, Ok(IssueNumber::new(2).unwrap()));
}

#[tokio::test]
async fn the_marked_issue_is_looked_for_among_the_creators_issues_not_the_tokens() {
    let github = GitHub::new();
    let marker = issue_marker(ItemId(12));
    github
        .fake
        .open_issue(REPO, "bob", "Bob's copy", &format!("Text\n\n{marker}"));
    github
        .fake
        .open_issue(REPO, "alice", "Alice's", &format!("Text\n\n{marker}"));
    let found = github
        .tracker
        .find_marked_issue(
            &token(BOB),
            &repo(),
            &marker,
            &login("alice"),
            NOW - time::Duration::minutes(5),
        )
        .await
        .unwrap();
    assert_eq!(found, Some(IssueNumber::new(2).unwrap()));
    let [listing] = github
        .sent("GET", "/repos/acme/widgets/issues?")
        .try_into()
        .unwrap();
    assert!(listing.path.contains("creator=alice"), "{}", listing.path);
    assert!(listing.path.contains("state=all"), "{}", listing.path);
}

#[tokio::test]
async fn the_marked_issue_is_found_past_the_first_page_of_newer_issues() {
    let github = GitHub::new();
    let marker = issue_marker(ItemId(12));
    github.fake.set_now("2026-12-14T09:58:00Z");
    github
        .fake
        .open_issue(REPO, "alice", "The one", &format!("Text\n\n{marker}"));
    github.fake.set_now("2026-12-14T09:59:00Z");
    for n in 0..100 {
        github
            .fake
            .open_issue(REPO, "alice", &format!("Other {n}"), "");
    }
    let found = github
        .tracker
        .find_marked_issue(
            &token(ALICE),
            &repo(),
            &marker,
            &login("alice"),
            NOW - time::Duration::minutes(5),
        )
        .await
        .unwrap();
    assert_eq!(found, Some(IssueNumber::new(1).unwrap()));
}

#[tokio::test]
async fn an_issue_older_than_the_time_is_neither_taken_nor_paged_past() {
    let github = GitHub::new();
    let marker = issue_marker(ItemId(12));
    github.fake.set_now("2026-12-14T09:00:00Z");
    github
        .fake
        .open_issue(REPO, "alice", "Too old", &format!("Text\n\n{marker}"));
    for n in 0..100 {
        github
            .fake
            .open_issue(REPO, "alice", &format!("Old {n}"), "");
    }
    github.fake.set_now("2026-12-14T09:59:00Z");
    github.fake.open_issue(REPO, "alice", "Newer", "");
    let found = github
        .tracker
        .find_marked_issue(
            &token(ALICE),
            &repo(),
            &marker,
            &login("alice"),
            NOW - time::Duration::minutes(5),
        )
        .await
        .unwrap();
    assert_eq!(found, None);
    assert_eq!(
        github.sent("GET", "/repos/acme/widgets/issues?").len(),
        1,
        "the first page already reached an issue older than the time"
    );
}

#[tokio::test]
async fn a_comment_that_landed_without_an_answer_is_found_so_the_retry_posts_nothing() {
    let github = GitHub::with_total(Duration::from_millis(300));
    github.fake.open_issue(REPO, "alice", "Fix it", "");
    let marker = CommentMarker::close(ItemId(12));
    let before = github
        .tracker
        .find_marked_comment(&token(ALICE), &at(1), &marker, &login("alice"))
        .await;
    assert_eq!(before, Ok(false));
    github.fake.stall_next_write(Duration::from_secs(2));
    let first = github
        .tracker
        .comment(&token(ALICE), &at(1), "Fixed on staging.", &marker)
        .await;
    assert_eq!(first, Err(TrackerError::TimedOut));
    let landed = github
        .tracker
        .find_marked_comment(&token(ALICE), &at(1), &marker, &login("alice"))
        .await
        .unwrap();
    if !landed {
        github
            .tracker
            .comment(&token(ALICE), &at(1), "Fixed on staging.", &marker)
            .await
            .unwrap();
    }
    let comments = github.fake.comments(REPO, 1);
    assert_eq!(comments.len(), 1, "{comments:?}");
    assert_eq!(
        comments[0].body,
        "Fixed on staging.\n\n<!-- yw item 12 close -->"
    );
}

#[tokio::test]
async fn a_marked_comment_counts_only_when_the_login_looked_for_wrote_it() {
    let github = GitHub::new();
    github.fake.open_issue(REPO, "alice", "Fix it", "");
    let marker = CommentMarker::close(ItemId(12));
    github.fake.comment_as(
        REPO,
        1,
        "mallory",
        &format!("Moved elsewhere.\n\n{}", marker.as_str()),
    );
    let as_alice = github
        .tracker
        .find_marked_comment(&token(ALICE), &at(1), &marker, &login("alice"))
        .await;
    let as_mallory = github
        .tracker
        .find_marked_comment(&token(ALICE), &at(1), &marker, &login("mallory"))
        .await;
    assert_eq!(
        as_alice,
        Ok(false),
        "another login's comment is not alice's"
    );
    assert_eq!(as_mallory, Ok(true));
}

#[tokio::test]
async fn a_closed_issue_is_left_alone() {
    let github = GitHub::new();
    github.fake.open_issue(REPO, "alice", "Fix it", "");
    github.fake.close_issue(REPO, 1);
    let closed = github
        .tracker
        .close(&token(ALICE), &at(1), CloseReason::NotPlanned)
        .await
        .map(|closed| closed.value);
    assert_eq!(closed, Ok(()));
    assert!(github.sent("PATCH", "/").is_empty());
    assert_eq!(
        github.fake.issues(REPO)[0].state_reason.as_deref(),
        Some("completed")
    );
}

#[tokio::test]
async fn an_open_issue_is_closed_with_the_reason_github_names() {
    for (reason, named) in [
        (CloseReason::Completed, "completed"),
        (CloseReason::NotPlanned, "not_planned"),
    ] {
        let github = GitHub::new();
        github.fake.open_issue(REPO, "alice", "Fix it", "");
        github
            .tracker
            .close(&token(ALICE), &at(1), reason)
            .await
            .unwrap();
        let [issue] = github.fake.issues(REPO).try_into().unwrap();
        assert_eq!(issue.state, "closed");
        assert_eq!(issue.state_reason.as_deref(), Some(named));
    }
}

#[tokio::test]
async fn a_number_that_names_a_pull_request_is_not_closed() {
    let github = GitHub::new();
    github.fake.open_pull_request(REPO, "alice", "Fix it");
    let refused = github
        .tracker
        .close(&token(ALICE), &at(1), CloseReason::Completed)
        .await;
    assert!(
        matches!(&refused, Err(TrackerError::Refused { reason }) if reason.contains("pull request")),
        "{refused:?}"
    );
    assert!(github.sent("PATCH", "/").is_empty());
}

#[tokio::test]
async fn a_posted_comment_answers_what_github_said_is_left_of_the_tokens_allowance() {
    let github = GitHub::new();
    github.fake.open_issue(REPO, "alice", "Fix it", "");
    let posted = github
        .tracker
        .comment(
            &token(ALICE),
            &at(1),
            "Fixed.",
            &CommentMarker::close(ItemId(12)),
        )
        .await
        .unwrap();
    assert_eq!(posted.allowance.rest.remaining, Some(4999));
    assert_eq!(posted.allowance.graphql, AllowanceLeft::UNSAID);
}
