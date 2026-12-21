use super::*;

#[tokio::test]
async fn upgrading_a_database_keeps_plain_claims_and_allows_run_ownership() {
    let rows = format!(
        "{}\n\
         INSERT INTO sessions (project_id,id,member_id,host,label,agent,push,last_seen) VALUES \
             (1,31,11,'laptop','laptop/cli','cli',0,5);\n\
         INSERT INTO claims (project_id,item_id,member_id,session_id,host,areas,claimed_at,\
             renewed_at,last_seen) VALUES (1,51,11,31,'laptop','[]',10,11,12);",
        items_at_first_schema(&["gh:acme/widgets#7"])
    );
    let (_dir, path) = database_at(30, &rows).await;
    let store = open(&path).await.unwrap();
    let pool = SqlitePoolOptions::new()
        .connect_with(SqliteConnectOptions::new().filename(&path))
        .await
        .unwrap();
    let old: (i64, Option<String>) =
        sqlx::query_as("SELECT last_seen, run FROM claims WHERE item_id = 51")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(old, (12, None));
    sqlx::query("UPDATE claims SET run = 'r-000000000001' WHERE item_id = 51")
        .execute(&pool)
        .await
        .unwrap();
    let mut tx = store.begin().await.unwrap();
    let read = tx.claim(ProjectId(1), ItemId(51)).await.unwrap().unwrap();
    assert_eq!(read.last_seen.unix_timestamp_nanos(), 12);
}
