use std::collections::BTreeSet;

use yw_app::ports::StoreError;
use yw_domain::run::RunKey;
use yw_domain::run::marks::SessionNames;

use super::*;

#[tokio::test]
async fn words_and_marks_from_before_the_upgrade_have_no_wish_and_no_names_and_a_broken_one_is_told()
 {
    let rows = format!(
        "{}\n\
         INSERT INTO runs (project_id,run,member_id,seq,state,held_up,round,started_at,reported_at) \
             VALUES (1,'r-000000000001',11,9,'implementing',0,1,10,20);\n\
         INSERT INTO run_words (project_id,run,key,text,said_at) \
             VALUES (1,'r-000000000001','w-1','Keep the old button.',20);\n\
         INSERT INTO run_marks (project_id,run,name) VALUES (1,'r-000000000001','The first try');",
        items_at_first_schema(&[])
    );
    let (_dir, path) = database_at(59, &rows).await;
    let project = ProjectId(1);
    let run = RunKey::parse("r-000000000001").unwrap();
    let runs = BTreeSet::from([run.clone()]);

    let store = open(&path).await.unwrap();
    let mut tx = store.read().await.unwrap();
    let words = tx.run_words(project, &run).await.unwrap().unwrap();
    assert_eq!((words.said.key.as_str(), words.said.wish), ("w-1", None));
    let marks = tx.run_marks(project, &runs).await.unwrap();
    assert!(marks[&run].name.is_some());
    assert_eq!(marks[&run].session_names, SessionNames::default());
    drop(tx);
    drop(store);

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(&path))
        .await
        .unwrap();
    for broken in [
        "UPDATE run_words SET wish = '{}'",
        "UPDATE run_marks SET session_names = '{\"0\":\"The rounding\"}'",
    ] {
        sqlx::query(broken).execute(&pool).await.unwrap();
    }
    pool.close().await;
    let store = open(&path).await.unwrap();
    let mut tx = store.read().await.unwrap();
    assert!(matches!(
        tx.run_words(project, &run).await,
        Err(StoreError::Corrupt { what }) if what.starts_with("run_words.wish")
    ));
    assert!(matches!(
        tx.run_marks(project, &runs).await,
        Err(StoreError::Corrupt { what }) if what.starts_with("run_marks.session_names")
    ));
}
