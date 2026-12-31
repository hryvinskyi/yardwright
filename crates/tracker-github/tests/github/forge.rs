//! The forge's reads of pull requests: a repository's listing by update back to a floor, one pull
//! request read alone with whether it merges cleanly, and the files a merged one changed; what a
//! branch changes against its base, the commit a branch stands at, and the full name of a commit a
//! hold names.

use serde_json::{Value, json};
use time::macros::datetime;

use yw_app::ports::{Conditional, ListedState, TrackerError, TrackerForge};
use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_domain::run::foreign_line::ForeignLine;
use yw_domain::tracker::{PullEnd, TrackerRepo};
use yw_fake_endpoints::HttpAnswer;

use crate::support::{ALICE, GitHub, REPO, at, login, repo, token};

fn changed<T: std::fmt::Debug>(read: Conditional<T>) -> T {
    match read {
        Conditional::Changed { value, .. } => value,
        Conditional::Unchanged => panic!("an unchanged answer"),
    }
}

/// A pull request as GitHub's REST interface shows it.
fn wire(number: u64, state: &str, merged_at: Option<&str>, updated_at: &str, head: Value) -> Value {
    json!({
        "number": number,
        "title": format!("Round\nrefunds (#{number})"),
        "state": state,
        "merged_at": merged_at,
        "updated_at": updated_at,
        "user": { "login": "bob-gh" },
        "head": head,
        "base": { "ref": "main" },
    })
}

fn own_branch(name: &str) -> Value {
    json!({ "ref": name, "sha": HEAD, "repo": { "full_name": "Acme/Widgets" } })
}

const HEAD: &str = "9999999999999999999999999999999999999999";

#[tokio::test]
async fn the_listing_reads_newest_first_and_stops_at_the_first_pull_request_older_than_its_floor() {
    let github = GitHub::new();
    let mut page = json!([
        wire(
            9,
            "closed",
            Some("2026-12-14T09:58:00Z"),
            "2026-12-14T09:58:00Z",
            own_branch("bob/9")
        ),
        wire(
            8,
            "closed",
            None,
            "2026-12-14T09:55:00Z",
            json!({ "ref": "x", "sha": HEAD, "repo": null })
        ),
        wire(7, "open", None, "2026-12-14T09:40:00Z", own_branch("bob/7")),
        wire(6, "open", None, "2026-12-14T09:30:00Z", own_branch("bob/6")),
    ]);
    page[1]["draft"] = json!(true);
    github
        .fake
        .then_answer(HttpAnswer::new(200, &page.to_string()));

    let listed = changed(
        github
            .tracker
            .pull_requests(
                &token(ALICE),
                &repo(),
                ListedState::All,
                Some(datetime!(2026-12-14 09:50:00 UTC)),
                None,
            )
            .await
            .unwrap()
            .value,
    );

    let numbers: Vec<u64> = listed.iter().map(|pull| pull.number.get()).collect();
    assert_eq!(numbers, [9, 8]);
    let merged = &listed[0];
    assert_eq!(merged.end, Some(PullEnd::Merged));
    assert_eq!((merged.draft, listed[1].draft), (false, true));
    assert_eq!(merged.merged_at, Some(datetime!(2026-12-14 09:58:00 UTC)));
    assert_eq!(
        merged.title.as_ref().map(ForeignLine::as_str),
        Some("Round refunds (#9)"),
        "on one line"
    );
    assert_eq!(merged.head_ref, "bob/9");
    assert_eq!(merged.head_repo, Some(repo()));
    assert_eq!(merged.base_ref, "main");
    assert_eq!(merged.author, Some(login("bob-gh")));
    assert_eq!(listed[1].end, Some(PullEnd::Closed));
    assert_eq!(listed[1].head_repo, None, "a fork that is gone names none");
    let [listing] = github
        .sent("GET", "/repos/acme/widgets/pulls?")
        .try_into()
        .unwrap();
    for part in ["state=all", "sort=updated", "direction=desc"] {
        assert!(listing.path.contains(part), "{}", listing.path);
    }
}

#[tokio::test]
async fn a_pull_request_read_alone_says_whether_it_merges_cleanly_or_that_github_is_still_working_it_out()
 {
    let github = GitHub::new();
    for mergeable in [json!(false), Value::Null] {
        let mut shown = wire(
            5,
            "open",
            None,
            "2026-12-14T09:58:00Z",
            json!({ "ref": "bob/5", "sha": HEAD, "repo": { "full_name": "dave/widgets" } }),
        );
        shown["mergeable"] = mergeable.clone();
        github
            .fake
            .then_answer(HttpAnswer::new(200, &shown.to_string()));

        let read = changed(
            github
                .tracker
                .pull_request(&token(ALICE), &at(5), None)
                .await
                .unwrap()
                .value,
        );

        assert_eq!(read.mergeable, mergeable.as_bool(), "{mergeable}");
        assert_eq!(read.pull.end, None);
        assert_eq!(
            read.pull.head_repo,
            Some(TrackerRepo::parse("dave/widgets").unwrap())
        );
    }
}

#[tokio::test]
async fn a_pull_requests_files_name_a_rename_by_both_its_paths_and_stop_at_three_thousand() {
    let github = GitHub::new();
    let number = github
        .fake
        .open_pull_request(REPO, "bob-gh", "Round refunds");
    github.fake.pull_files(
        REPO,
        number,
        &[
            ("src/refunds.rs", None),
            ("src/money.rs", Some("src/cents.rs")),
        ],
    );

    let files = github
        .tracker
        .pull_files(&token(ALICE), &at(number))
        .await
        .unwrap()
        .value;

    assert_eq!(files, ["src/refunds.rs", "src/money.rs", "src/cents.rs"]);

    let many: Vec<String> = (0..3001).map(|n| format!("src/f{n}.rs")).collect();
    let listed: Vec<(&str, Option<&str>)> = many.iter().map(|path| (path.as_str(), None)).collect();
    github.fake.pull_files(REPO, number, &listed);
    let files = github
        .tracker
        .pull_files(&token(ALICE), &at(number))
        .await
        .unwrap()
        .value;
    assert_eq!(files.len(), 3000);
}

fn branch(name: &str) -> BranchName {
    BranchName::parse(name).unwrap()
}

/// A comparison as GitHub answers it: the merge base and its committer's time, and `files`.
fn comparison(files: Option<Value>) -> String {
    let mut shown = json!({
        "status": "diverged",
        "ahead_by": 2,
        "behind_by": 5,
        "merge_base_commit": {
            "sha": "4F2A91C000000000000000000000000000000000",
            "commit": { "committer": { "date": "2026-12-14T08:00:00Z" } },
        },
    });
    if let Some(files) = files {
        shown["files"] = files;
    }
    shown.to_string()
}

#[tokio::test]
async fn a_branch_is_measured_from_its_merge_base_a_rename_by_both_paths_and_three_hundred_files_are_a_cut_list()
 {
    let github = GitHub::new();
    let files = json!([
        { "filename": "src/refunds.rs", "status": "modified" },
        { "filename": "src/money.rs", "status": "renamed", "previous_filename": "src/cents.rs" },
    ]);
    github
        .fake
        .then_answer(HttpAnswer::new(200, &comparison(Some(files))));

    let measured = changed(
        github
            .tracker
            .compare(
                &token(ALICE),
                &repo(),
                &branch("main"),
                &branch("bob/1-refunds"),
                None,
            )
            .await
            .unwrap()
            .value,
    )
    .unwrap();

    assert_eq!(
        measured.base_sha,
        CommitSha::parse("4f2a91c000000000000000000000000000000000").unwrap()
    );
    assert_eq!(measured.base_at, datetime!(2026-12-14 08:00:00 UTC));
    let distance = measured.distance;
    assert_eq!((distance.ahead, distance.behind), (2, 5));
    let paths: Vec<&str> = measured.paths.iter().map(|path| path.as_str()).collect();
    assert_eq!(paths, ["src/cents.rs", "src/money.rs", "src/refunds.rs"]);
    assert!(!measured.truncated);
    assert_eq!(
        github
            .sent("GET", "/repos/acme/widgets/compare/main...bob/1-refunds")
            .len(),
        1
    );

    let many: Vec<Value> = (0..300)
        .map(|n| json!({ "filename": format!("src/f{n}.rs"), "status": "added" }))
        .collect();
    github
        .fake
        .then_answer(HttpAnswer::new(200, &comparison(Some(json!(many)))));
    let cut = changed(
        github
            .tracker
            .compare(
                &token(ALICE),
                &repo(),
                &branch("main"),
                &branch("bob/1-refunds"),
                None,
            )
            .await
            .unwrap()
            .value,
    )
    .unwrap();
    assert!(
        cut.truncated,
        "GitHub lists 300 files of a comparison at most"
    );
}

#[tokio::test]
async fn a_branch_github_no_longer_has_measures_nothing_and_a_comparison_without_its_files_is_not_an_answer()
 {
    let github = GitHub::new();
    github
        .fake
        .then_answer(HttpAnswer::new(404, r#"{"message":"Not Found"}"#));
    let gone = github
        .tracker
        .compare(
            &token(ALICE),
            &repo(),
            &branch("main"),
            &branch("bob/1-refunds"),
            None,
        )
        .await
        .unwrap()
        .value;
    assert_eq!(changed(gone), None);

    github
        .fake
        .then_answer(HttpAnswer::new(200, &comparison(None)));
    let unlisted = github
        .tracker
        .compare(
            &token(ALICE),
            &repo(),
            &branch("main"),
            &branch("bob/1-refunds"),
            None,
        )
        .await;
    assert!(
        matches!(unlisted, Err(TrackerError::Transient { .. })),
        "{unlisted:?}"
    );
}

#[tokio::test]
async fn a_branch_stands_at_the_commit_github_names_and_one_it_no_longer_has_stands_nowhere() {
    let github = GitHub::new();
    let mut heads = Vec::new();
    for (status, body) in [
        (
            200,
            json!({ "name": "bob/fix#1", "commit": { "sha": HEAD } }),
        ),
        (404, json!({ "message": "Branch not found" })),
    ] {
        github
            .fake
            .then_answer(HttpAnswer::new(status, &body.to_string()));
        let head = github
            .tracker
            .branch_head(&token(ALICE), &repo(), &branch("bob/fix#1"))
            .await
            .unwrap()
            .value;
        heads.push(head);
    }

    assert_eq!(heads, [Some(CommitSha::parse(HEAD).unwrap()), None]);
    assert_eq!(
        github
            .sent("GET", "/repos/acme/widgets/branches/bob/fix%231")
            .len(),
        2
    );
}

#[tokio::test]
async fn a_commit_a_hold_names_short_is_resolved_to_its_full_name_or_to_none_the_repository_holds()
{
    let github = GitHub::new();
    let short = CommitSha::parse("abc1234").unwrap();
    let full = "abc1234000000000000000000000000000000000";
    github
        .fake
        .then_answer(HttpAnswer::new(200, &json!({ "sha": full }).to_string()));
    let resolved = github
        .tracker
        .resolve_commit(&token(ALICE), &repo(), &short)
        .await
        .unwrap()
        .value;
    assert_eq!(resolved, Some(CommitSha::parse(full).unwrap()));
    assert_eq!(
        github
            .sent("GET", "/repos/acme/widgets/commits/abc1234")
            .len(),
        1
    );

    for status in [404, 422] {
        github.fake.then_answer(HttpAnswer::new(
            status,
            r#"{"message":"No commit found for SHA: abc1234"}"#,
        ));
        let none = github
            .tracker
            .resolve_commit(&token(ALICE), &repo(), &short)
            .await
            .unwrap()
            .value;
        assert_eq!(none, None, "{status}");
    }
}
