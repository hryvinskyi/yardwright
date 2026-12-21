use time::OffsetDateTime;
use yw_app::ports::Store;
use yw_app::use_cases::{LabelFiling, queue_issue_label};
use yw_domain::commit::CommitSha;
use yw_domain::ids::{ItemId, MemberId, ProjectId};
use yw_domain::review::PrRef;
use yw_domain::tracker::{
    ActionTarget, AddIssueLabel, IssueLabel, IssueNumber, LabelEvent, LabelEventRef, LabelRun,
    TrackerRepo,
};
use yw_store_sqlite::SqliteStore;

#[tokio::test]
async fn replay_keeps_the_action_and_refuses_a_different_target_author_or_proof() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("yw.db");
    let store = SqliteStore::open(&path).await.unwrap();
    let pool =
        sqlx::SqlitePool::connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(&path))
            .await
            .unwrap();
    sqlx::raw_sql(
        "INSERT INTO projects (id,slug,created_at) VALUES (1,'widgets',0);\
         INSERT INTO members (project_id,id,handle,display_name,role,created_at) VALUES \
            (1,11,'alice','Alice','admin',0), (1,12,'bob','Bob','member',0);\
         INSERT INTO items (project_id,id,title,status,created_by,created_at,external_ref) VALUES \
            (1,51,'Work','open',11,0,'gh:acme/widgets#7');",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
    let project = ProjectId(1);
    let item = ItemId(51);
    let alice = MemberId(11);
    let at = OffsetDateTime::UNIX_EPOCH;
    let label = AddIssueLabel {
        target: ActionTarget {
            repo: TrackerRepo::parse("acme/widgets").unwrap(),
            number: IssueNumber::new(7).unwrap(),
        },
        label: IssueLabel::parse("factory: delivered").unwrap(),
        run: LabelRun::parse("run-a").unwrap(),
        event: LabelEvent::Delivered,
        event_ref: LabelEventRef::parse("release-1").unwrap(),
        pr: PrRef::parse("acme/widgets#10").unwrap(),
        checked_sha: CommitSha::parse(&"a".repeat(40)).unwrap(),
    };
    let mut tx = store.begin().await.unwrap();
    let LabelFiling::Inserted(action) =
        queue_issue_label(&mut *tx, project, item, alice, label.clone(), at)
            .await
            .unwrap()
    else {
        panic!("first filing was not inserted");
    };
    tx.commit().await.unwrap();
    let mut tx = store.begin().await.unwrap();
    assert!(matches!(
        queue_issue_label(&mut *tx, project, item, alice, label.clone(), at).await.unwrap(),
        LabelFiling::Replayed(same) if same == action
    ));
    let mut wrong_issue = label.clone();
    wrong_issue.target.number = IssueNumber::new(8).unwrap();
    let mut wrong_proof = label.clone();
    wrong_proof.event_ref = LabelEventRef::parse("release-2").unwrap();
    for (author, input) in [
        (alice, wrong_issue),
        (MemberId(12), label.clone()),
        (alice, wrong_proof),
    ] {
        assert!(matches!(
            queue_issue_label(&mut *tx, project, item, author, input, at)
                .await
                .unwrap(),
            LabelFiling::Conflict
        ));
    }
    let closing = AddIssueLabel {
        event: LabelEvent::Closed,
        ..label
    };
    assert!(matches!(
        queue_issue_label(&mut *tx, project, item, alice, closing, at).await.unwrap(),
        LabelFiling::Inserted(other) if other.id != action.id
    ));
    assert_eq!(tx.tracker_actions_of(project, item).await.unwrap().len(), 2);
}
