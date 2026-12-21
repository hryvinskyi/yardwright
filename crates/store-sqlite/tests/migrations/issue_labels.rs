use serde_json::json;
use time::OffsetDateTime;
use yw_app::ports::{ProjectArchives, StoreError};
use yw_app::records::ProjectRecord;
use yw_domain::ids::ActionId;
use yw_domain::project::ProjectSlug;
use yw_domain::tracker::{ActionOn, ActionPayload, ActionState, CommentKey, NewAction};
use yw_store_sqlite::SqliteArchives;

use super::*;

const PROJECT: ProjectId = ProjectId(1);
const OTHER: ProjectId = ProjectId(2);
const ITEM: ItemId = ItemId(51);
const ALICE: MemberId = MemberId(11);

fn rows() -> String {
    format!(
        "{}\n\
        INSERT INTO projects (id, slug, created_at) VALUES (2,'api',0);\n\
        INSERT INTO members (project_id,id,handle,display_name,role,created_at) VALUES \
            (1,12,'bob','Bob','member',0), (2,11,'alice','Alice','admin',0);\n\
        INSERT INTO items (project_id,id,title,status,created_by,created_at,external_ref) VALUES \
            (2,51,'Work','open',11,0,'gh:acme/widgets#7');\n\
        INSERT INTO tracker_actions (id,project_id,target_repo,target_number,comment_key,author_id, \
            kind,payload,state,attempts,version,created_at,updated_at) VALUES \
            (4,1,'acme/widgets',7,'run-a/delivered',11,'comment', \
             '{{\"kind\":\"comment\",\"body\":\"Shipped.\",\"marker\":\"<!-- yw comment run-a/delivered -->\"}}', \
             'done',0,2,0,1);\n\
        UPDATE sqlite_sequence SET seq=90 WHERE name='tracker_actions';",
        items_at_first_schema(&["gh:acme/widgets#7"])
    )
}

fn label_payload() -> serde_json::Value {
    json!({
        "kind": "add_issue_label",
        "target": {"repo": "acme/widgets", "number": 7},
        "label": "factory: delivered",
        "run": "run-a",
        "event": "delivered",
        "event_ref": "release-1",
        "pr": "acme/widgets#10",
        "checked_sha": "a".repeat(40),
    })
}

#[tokio::test]
async fn upgrade_keeps_actions_and_numbering_and_an_export_keeps_the_label_action() {
    let (_dir, path) = database_at(29, &rows()).await;
    let store = open(&path).await.unwrap();
    let pool = SqlitePoolOptions::new()
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&path)
                .foreign_keys(true),
        )
        .await
        .unwrap();
    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO tracker_actions (project_id,item_id,author_id,kind,payload,state,\
            attempts,version,created_at,updated_at) VALUES \
            (1,51,11,'add_issue_label',?1,'queued',0,1,0,0) RETURNING id",
    )
    .bind(label_payload().to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(id, 91);
    let id = ActionId(u64::try_from(id).unwrap());
    pool.close().await;
    let mut tx = store.begin().await.unwrap();
    let comment = CommentKey::parse("run-a/delivered").unwrap();
    let old = tx
        .tracker_action_by_key(PROJECT, &comment)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (old.id, old.author, old.state),
        (ActionId(4), Some(ALICE), ActionState::Done)
    );
    let mut new = NewAction {
        on: ActionOn::Item(ITEM),
        key: None,
        author: Some(ALICE),
        payload: serde_json::from_value::<ActionPayload>(label_payload()).unwrap(),
        login: None,
        held: false,
        at: OffsetDateTime::UNIX_EPOCH,
    };
    assert!(matches!(
        tx.insert_tracker_action(PROJECT, &new).await,
        Err(StoreError::Duplicate)
    ));
    assert!(
        tx.insert_tracker_action(OTHER, &new).await.is_ok(),
        "another project has its own key"
    );
    let mut queued = tx.tracker_action(PROJECT, id).await.unwrap().unwrap();
    queued.start(new.at).unwrap();
    queued.succeed(new.at, "labeled").unwrap();
    tx.update_tracker_action(PROJECT, &queued, 1).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    new.on = ActionOn::Item(ItemId(999));
    tx.insert_tracker_action(PROJECT, &new).await.unwrap();
    assert!(
        tx.commit().await.is_err(),
        "an action may only reference an item of its project"
    );
    store.close().await;

    let from = SqliteArchives::new(&path);
    let moved = path.with_file_name("project.yw");
    let mut file = from.create(&moved).await.unwrap();
    file.write(PROJECT).await.unwrap();
    file.finish().await.unwrap();
    let there = path.with_file_name("there.db");
    let destination = SqliteStore::open(&there).await.unwrap();
    let archives = SqliteArchives::new(&there);
    let arriving = archives.open(&moved).await.unwrap();
    let mut tx = arriving.begin().await.unwrap();
    tx.insert_project(&ProjectRecord {
        id: ProjectId(3),
        slug: ProjectSlug::parse("moved-in").unwrap(),
        created_at: new.at,
        moved: None,
    })
    .await
    .unwrap();
    tx.copy_rows(ProjectId(3)).await.unwrap();
    tx.commit().await.unwrap();
    arriving.close().await;
    let mut tx = destination.begin().await.unwrap();
    let imported = tx.tracker_action(ProjectId(3), id).await.unwrap().unwrap();
    assert_eq!(imported, queued);
    new.on = ActionOn::Item(ITEM);
    assert!(matches!(
        tx.insert_tracker_action(ProjectId(3), &new).await,
        Err(StoreError::Duplicate)
    ));
}
