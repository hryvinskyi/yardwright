use yw_domain::tracker::{IssueNumber, TrackerRepo};

use super::*;

#[tokio::test]
async fn the_pull_requests_kept_without_a_title_stay_as_they_were_and_are_listed_on_from_there() {
    let rows = format!(
        "{}\n\
         INSERT INTO tracker_forge_pulls (project_id, repo, number, end_state, merged_at, \
             updated_at, author, head_ref, head_repo, head_sha, base_ref, etag, reported, \
             mergeable_told, draft, recorded) VALUES (1, 'acme/widgets', 9, NULL, NULL, 10, \
             'bob-gh', 'bob/9', 'acme/widgets', 'a1b2c3d4', 'main', NULL, NULL, NULL, 0, 1);\n\
         INSERT INTO tracker_cursors (project_id, source, cursor, updated_at) VALUES \
             (1, 'pulls acme/widgets', '10 W/\"2\"', 10);",
        items_at_first_schema(&["gh:acme/widgets#1"])
    );
    let (_dir, path) = database_at(63, &rows).await;
    let store = open(&path).await.unwrap();
    let project = ProjectId(1);
    let widgets = TrackerRepo::parse("acme/widgets").unwrap();
    let mut tx = store.read().await.unwrap();
    let kept = tx
        .forge_pull(project, &widgets, IssueNumber::new(9).unwrap())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(kept.pull.title, None);
    assert!(kept.recorded, "its holder is left alone");
    let cursor = tx
        .tracker_cursor(project, "pulls acme/widgets")
        .await
        .unwrap();
    assert_eq!(
        cursor.as_deref(),
        Some("10 W/\"2\""),
        "a listing without its place reads the open ones alone, and would miss one closed meanwhile"
    );
}
