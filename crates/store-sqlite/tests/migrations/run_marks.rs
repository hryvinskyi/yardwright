use super::*;

#[tokio::test]
async fn a_run_that_was_over_before_the_upgrade_is_listed_and_not_new() {
    let rows = format!(
        "{}\n\
         INSERT INTO runs (project_id,run,member_id,seq,state,held_up,round,started_at,reported_at,\
             ended_at) VALUES (1,'r-000000000001',11,9,'merged',0,1,10,20,20);\n\
         INSERT INTO run_items (project_id,run,position,item_id) VALUES (1,'r-000000000001',0,51);",
        items_at_first_schema(&["gh:acme/widgets#7"])
    );
    let (_dir, path) = database_at(53, &rows).await;
    let store = open(&path).await.unwrap();
    let mut tx = store.read().await.unwrap();
    let lines = tx.run_lines(ProjectId(1), None).await.unwrap();
    let new: Vec<bool> = lines.iter().map(|line| line.is_new()).collect();
    assert_eq!(new, [false]);
}
