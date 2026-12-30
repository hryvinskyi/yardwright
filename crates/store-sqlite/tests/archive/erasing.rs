//! A project whose time ran out, erased over a real database file: part after part, each of them
//! small, whatever interrupts it, and without a row of another project.

use yw_app::ports::{Erased, ProjectErasing};

use super::*;

/// The most rows one part erases, and the most of them that hold whole files.
const MOST_ROWS: i64 = 500;
const MOST_FILES: i64 = 10;

fn at(seconds: i64) -> OffsetDateTime {
    OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(seconds)
}

/// The SQL that gives the project `LEAVES` until `seconds` after the epoch.
fn until(seconds: i64) -> String {
    format!("UPDATE projects SET ends_at = {seconds} * 1000000000 WHERE id = 17;")
}

/// More rows of the project `LEAVES` than one part may erase, and more files.
const MANY: &str = "
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 1200)
INSERT INTO events SELECT 10000 + i, 17, 'item_created', '{}', 1071, 0 FROM n;
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 25)
INSERT INTO item_files
    SELECT 17, 20000 + i, 151, 'draft', NULL, 'later.txt', 'text', 5, 112, 1028, 'many-' || i FROM n;
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 25)
INSERT INTO file_contents SELECT 17, 20000 + i, x'6c61746572' FROM n;
";

impl Server {
    async fn erase(&self, now: OffsetDateTime) -> Result<Erased, StoreError> {
        let store = self.store().await;
        let erased = store.erase_some(LEAVES, now).await;
        store.close().await;
        erased
    }

    /// Every row of the project, by the table it is in.
    async fn rows_of(&self, project: ProjectId) -> BTreeMap<String, Vec<Stored>> {
        let mut reading = Reading::of(&self.database()).await;
        let mut rows = BTreeMap::new();
        for table in reading.tables().await {
            if !unscoped(&table) {
                let of_project = reading.rows(&table, project).await;
                rows.insert(table, of_project);
            }
        }
        rows
    }
}

fn count(rows: &BTreeMap<String, Vec<Stored>>) -> i64 {
    rows.values()
        .map(|rows| i64::try_from(rows.len()).unwrap())
        .sum()
}

#[tokio::test]
async fn a_project_whose_time_ran_out_goes_whole_in_small_parts_and_no_other_loses_a_row() {
    let server = Server::full().await;
    run(&server.database(), &(until(60) + MANY)).await;
    let others = server.rows_of(STAYS).await;
    for (table, rows) in &others {
        assert!(!rows.is_empty(), "no row of {table} would show it was lost");
    }
    let mut left = server.rows_of(LEAVES).await;
    for (table, rows) in &left {
        assert!(!rows.is_empty(), "no row of {table} would show it stayed");
    }

    let mut parts = 0;
    loop {
        parts += 1;
        assert!(parts < 100, "it comes to no end");
        let erased = server.erase(at(59 + parts)).await.unwrap();
        let after = server.rows_of(LEAVES).await;
        assert!(count(&left) - count(&after) <= MOST_ROWS);
        let files = |rows: &BTreeMap<String, Vec<Stored>>| rows["file_contents"].len();
        assert!(i64::try_from(files(&left) - files(&after)).unwrap() <= MOST_FILES);
        left = after;
        match erased {
            Erased::More => {
                let since = "SELECT erasing_since / 1000000000 FROM projects WHERE id = 17";
                assert_eq!(number(&server.database(), since).await, 60, "part {parts}");
            }
            Erased::Done => break,
            Erased::Kept => panic!("its time ran out"),
        }
    }
    assert!(parts > 3, "nothing was interrupted: {parts}");
    for (table, rows) in left {
        assert_eq!(rows, [], "{table}");
    }
    let projects = "SELECT group_concat(id) = '18' FROM projects";
    assert_eq!(number(&server.database(), projects).await, 1);
    let found = "SELECT count(*) FROM item_text_words WHERE item_text_words MATCH 'sort'";
    assert_eq!(
        number(&server.database(), found).await,
        1,
        "its words are in no search"
    );
    assert_eq!(server.rows_of(STAYS).await, others);
    assert_eq!(server.erase(at(200)).await.unwrap(), Erased::Done);
}

#[tokio::test]
async fn a_project_that_is_kept_or_has_time_left_loses_nothing() {
    let server = Server::full().await;
    let before = server.rows_of(LEAVES).await;
    for (mark, now) in [(String::new(), 60), (until(60), 59)] {
        run(&server.database(), &mark).await;
        assert_eq!(server.erase(at(now)).await.unwrap(), Erased::Kept);
        assert_eq!(server.rows_of(LEAVES).await, before);
        let erasing = "SELECT count(*) FROM projects WHERE erasing_since IS NOT NULL";
        assert_eq!(number(&server.database(), erasing).await, 0);
    }
}

#[tokio::test]
async fn a_table_nobody_decided_on_stops_the_erasing_before_its_first_row() {
    let server = Server::full().await;
    let strays = until(60) + "CREATE TABLE strays (project_id INTEGER);";
    run(&server.database(), &strays).await;
    let before = server.rows_of(LEAVES).await;
    let Err(StoreError::Backend(why)) = server.erase(at(60)).await else {
        panic!("it was erased");
    };
    assert!(why.to_string().contains("'strays'"), "{why}");
    assert_eq!(server.rows_of(LEAVES).await, before);
}

/// A part is short however much the other projects keep: what is left of a project is looked for in
/// each table, and so is every row that still names one that goes.
#[tokio::test]
async fn no_table_is_read_whole_to_find_the_rows_of_one_project() {
    let server = Server::new("").await;
    let mut reading = Reading::of(&server.database()).await;
    for table in reading.tables().await {
        if unscoped(&table) {
            continue;
        }
        let sql =
            format!("EXPLAIN QUERY PLAN SELECT count(*) FROM \"{table}\" WHERE project_id = 1");
        let plan: Vec<(i64, i64, i64, String)> = sqlx::query_as(AssertSqlSafe(sql))
            .fetch_all(&mut reading.connection)
            .await
            .unwrap();
        assert!(
            plan.iter().all(|step| step.3.starts_with("SEARCH")),
            "{plan:?}"
        );
    }
}
