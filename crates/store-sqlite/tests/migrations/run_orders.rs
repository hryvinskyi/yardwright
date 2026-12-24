use yw_domain::run::RunKey;

use super::*;

#[tokio::test]
async fn a_run_reported_before_machines_were_named_is_read_without_one() {
    let rows = format!(
        "{}\n\
         INSERT INTO runs (project_id, run, member_id, seq, state, held_up, round, started_at, \
             reported_at) VALUES (1, 'r-0123456789ab', 11, 1, 'implementing', 0, 1, 10, 11);\n\
         INSERT INTO run_items (project_id, run, position, item_id) \
             VALUES (1, 'r-0123456789ab', 0, 51);",
        items_at_first_schema(&["gh:acme/widgets#7"])
    );
    let (_dir, path) = database_at(33, &rows).await;
    let store = open(&path).await.unwrap();
    let mut tx = store.begin().await.unwrap();
    let key = RunKey::parse("r-0123456789ab").unwrap();
    let run = tx.reported_run(ProjectId(1), &key).await.unwrap().unwrap();
    assert_eq!(run.report.machine, None);
}
