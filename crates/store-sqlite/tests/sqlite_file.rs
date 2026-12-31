//! What the SQLite store does with its file: the schema it creates and keeps across opens, the
//! journal mode and foreign keys it runs with, connections handed back clean after a transaction
//! that never committed, and rows it cannot read reported as corrupt.

#[cfg(test)]
mod sqlite_file {
    use std::path::{Path, PathBuf};

    use sqlx::sqlite::SqliteConnectOptions;
    use sqlx::{Connection, SqliteConnection};
    use tempfile::TempDir;
    use time::OffsetDateTime;

    use yw_app::ports::{Store, StoreError};
    use yw_app::records::{MemberRecord, ProjectRecord};
    use yw_domain::handle::Handle;
    use yw_domain::ids::{MemberId, ProjectId};
    use yw_domain::member::{DisplayName, Role};
    use yw_domain::project::ProjectSlug;
    use yw_store_sqlite::{OpenError, POOL_SIZE, SqliteStore};

    fn file() -> (TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yw.db");
        (dir, path)
    }

    fn project(id: u64, slug: &str) -> ProjectRecord {
        ProjectRecord::new(
            ProjectId(id),
            ProjectSlug::parse(slug).unwrap(),
            OffsetDateTime::UNIX_EPOCH,
        )
    }

    fn member(id: u64, handle: &str) -> MemberRecord {
        MemberRecord {
            id: MemberId(id),
            handle: Handle::parse(handle).unwrap(),
            display_name: DisplayName::parse(handle).unwrap(),
            external_login: None,
            role: Role::Member,
            created_at: OffsetDateTime::UNIX_EPOCH,
            removed_at: None,
        }
    }

    /// A connection of its own to the file, beside the store's pool.
    async fn raw(path: &Path) -> SqliteConnection {
        SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(path))
            .await
            .unwrap()
    }

    async fn scalar(path: &Path, sql: &'static str) -> String {
        let mut connection = raw(path).await;
        let row: (String,) = sqlx::query_as(sql)
            .fetch_one(&mut connection)
            .await
            .unwrap();
        row.0
    }

    #[tokio::test]
    async fn a_writer_that_waits_too_long_for_another_is_told_the_store_is_busy() {
        let (_dir, path) = file();
        let store = SqliteStore::open(&path).await.unwrap();
        let writer = store.begin().await.unwrap();
        let refused = store.begin().await.err();
        assert!(matches!(refused, Some(StoreError::Busy)), "{refused:?}");
        drop(writer);
        assert!(store.begin().await.is_ok(), "the lock is free again");
        store.close().await;
    }

    #[tokio::test]
    async fn the_schema_is_created_in_an_empty_file_and_kept_on_the_next_open() {
        let (_dir, path) = file();
        let store = SqliteStore::open(&path).await.unwrap();
        let mut tx = store.begin().await.unwrap();
        tx.insert_project(&project(1, "widgets")).await.unwrap();
        tx.commit().await.unwrap();
        store.close().await;

        let store = SqliteStore::open(&path).await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.project(ProjectId(1)).await.unwrap(),
            Some(project(1, "widgets"))
        );
        tx.insert_project(&project(2, "gadgets")).await.unwrap();
        tx.commit().await.unwrap();
        store.close().await;

        let applied = scalar(
            &path,
            "SELECT group_concat(version || ':' || success) FROM _sqlx_migrations",
        )
        .await;
        assert_eq!(
            applied,
            "1:1,2:1,3:1,4:1,5:1,6:1,7:1,8:1,9:1,10:1,11:1,12:1,13:1,14:1,15:1,16:1,17:1,18:1,19:1,20:1,21:1,22:1,23:1,24:1,25:1,26:1,27:1,28:1,29:1,30:1,31:1,32:1,33:1,34:1,35:1,36:1,37:1,38:1,39:1,40:1,41:1,42:1,43:1,44:1,45:1,46:1,47:1,48:1,49:1,50:1,51:1,52:1,53:1,54:1,55:1,56:1,57:1,58:1,59:1,60:1,61:1,62:1,63:1,64:1,65:1,66:1,67:1,68:1,69:1,70:1,71:1,72:1,73:1,74:1"
        );
        assert_eq!(scalar(&path, "PRAGMA journal_mode").await, "wal");
    }

    #[tokio::test]
    async fn the_messages_that_ask_for_an_ack_are_read_through_their_index() {
        let (_dir, path) = file();
        SqliteStore::open(&path).await.unwrap().close().await;
        let mut connection = raw(&path).await;
        let steps: Vec<(i64, i64, i64, String)> = sqlx::query_as(
            "EXPLAIN QUERY PLAN SELECT m.id FROM messages m \
             JOIN threads t ON t.project_id = m.project_id AND t.id = m.thread_id \
             WHERE m.project_id = 1 AND m.ack_required = 1 \
             AND COALESCE(m.author_id, t.author_id) IS NOT 2 \
             ORDER BY m.created_at DESC, m.id DESC",
        )
        .fetch_all(&mut connection)
        .await
        .unwrap();
        let plan = steps
            .into_iter()
            .map(|(_, _, _, detail)| detail)
            .collect::<Vec<_>>()
            .join(" | ");
        assert!(plan.contains("messages_asking_ack"), "{plan}");
    }

    #[tokio::test]
    async fn the_checkouts_a_members_sessions_reported_are_read_through_their_index() {
        let (_dir, path) = file();
        SqliteStore::open(&path).await.unwrap().close().await;
        let mut connection = raw(&path).await;
        let steps: Vec<(i64, i64, i64, String)> = sqlx::query_as(
            "EXPLAIN QUERY PLAN SELECT session_id, member_id, checkout, reported_at \
             FROM session_checkouts WHERE project_id = 1 AND member_id = 2 \
             AND reported_at >= 1000 ORDER BY checkout, session_id",
        )
        .fetch_all(&mut connection)
        .await
        .unwrap();
        let plan = steps
            .into_iter()
            .map(|(_, _, _, detail)| detail)
            .collect::<Vec<_>>()
            .join(" | ");
        assert!(plan.contains("session_checkouts_by_checkout"), "{plan}");
    }

    #[tokio::test]
    async fn the_footprints_holding_a_path_and_the_overlaps_of_an_item_are_found_through_indexes() {
        let (_dir, path) = file();
        SqliteStore::open(&path).await.unwrap().close().await;
        let mut connection = raw(&path).await;
        for (sql, index) in [
            (
                "EXPLAIN QUERY PLAN SELECT fp.item_id, fp.path FROM json_each('[\"a\"]') AS asked \
                 CROSS JOIN footprint_paths AS fp \
                 WHERE fp.project_id = 1 AND fp.repo = 'api' AND fp.path = asked.value \
                 ORDER BY fp.item_id, fp.path",
                "footprint_paths_by_path",
            ),
            (
                "EXPLAIN QUERY PLAN DELETE FROM overlaps WHERE project_id = 1 AND overlap_key IN \
                 (SELECT overlap_key FROM overlap_items WHERE project_id = 1 AND item_id = 5)",
                "overlap_items_by_item",
            ),
        ] {
            let steps: Vec<(i64, i64, i64, String)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
                .fetch_all(&mut connection)
                .await
                .unwrap();
            let plan = steps
                .into_iter()
                .map(|(_, _, _, detail)| detail)
                .collect::<Vec<_>>()
                .join(" | ");
            assert!(plan.contains(index), "{plan}");
        }
    }

    #[tokio::test]
    async fn the_raised_messages_the_due_sends_and_the_waiting_links_are_found_through_indexes() {
        let (_dir, path) = file();
        SqliteStore::open(&path).await.unwrap().close().await;
        let mut connection = raw(&path).await;
        for (sql, index) in [
            (
                "EXPLAIN QUERY PLAN SELECT m.id FROM messages m \
                 WHERE m.project_id = 1 AND m.importance IN ('high', 'urgent') \
                 AND m.created_at >= 10 AND m.created_at < 20 ORDER BY m.created_at, m.id",
                "messages_raised (project_id=? AND created_at>? AND created_at<?)",
            ),
            (
                "EXPLAIN QUERY PLAN SELECT s.project_id, n.member_id, s.kind, \
                 MIN(s.next_attempt_at) AS due_at FROM notification_sends s \
                 JOIN notifications n ON n.project_id = s.project_id AND n.id = s.notification_id \
                 WHERE s.state = 'pending' AND s.next_attempt_at <= 10 AND n.state = 'pending' \
                 AND s.project_id NOT IN (SELECT id FROM projects \
                 WHERE moved_at IS NOT NULL OR ends_at IS NOT NULL) \
                 GROUP BY s.project_id, n.member_id, s.kind \
                 ORDER BY due_at, s.project_id, n.member_id, s.kind LIMIT 10",
                "notification_sends_due (next_attempt_at<?)",
            ),
            (
                "EXPLAIN QUERY PLAN SELECT EXISTS (SELECT 1 FROM notify_channels \
                 WHERE state = 'pending' AND kind = 'telegram' AND expires_at > 10 \
                 AND project_id NOT IN (SELECT id FROM projects \
                 WHERE moved_at IS NOT NULL OR ends_at IS NOT NULL))",
                "notify_links_pending (expires_at>?)",
            ),
        ] {
            let steps: Vec<(i64, i64, i64, String)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
                .fetch_all(&mut connection)
                .await
                .unwrap();
            let plan = steps
                .into_iter()
                .map(|(_, _, _, detail)| detail)
                .collect::<Vec<_>>()
                .join(" | ");
            assert!(plan.contains(index), "{plan}");
        }
    }

    #[tokio::test]
    async fn what_every_page_tells_of_the_proposals_is_read_from_indexes_alone() {
        let (_dir, path) = file();
        SqliteStore::open(&path).await.unwrap().close().await;
        let mut connection = raw(&path).await;
        for (sql, index) in [
            (
                "EXPLAIN QUERY PLAN SELECT id, candidate, recipient, made_by, made_at, state, \
                 approved_by, approved_at FROM candidate_proposals \
                 WHERE project_id = 1 AND closed_at IS NULL ORDER BY id",
                "COVERING INDEX candidate_proposals_open_in_brief (project_id=?)",
            ),
            (
                "EXPLAIN QUERY PLAN SELECT recipient, MAX(closed_at) AS closed_at \
                 FROM candidate_proposals WHERE project_id = 1 AND closed_at IS NOT NULL \
                 AND state IN ('published', 'failed') GROUP BY recipient",
                "COVERING INDEX candidate_proposals_closed (project_id=?)",
            ),
        ] {
            let steps: Vec<(i64, i64, i64, String)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
                .fetch_all(&mut connection)
                .await
                .unwrap();
            let plan: Vec<String> = steps.into_iter().map(|step| step.3).collect();
            assert_eq!(plan, [format!("SEARCH candidate_proposals USING {index}")]);
        }
    }

    #[tokio::test]
    async fn the_events_past_their_date_are_found_through_their_index() {
        let (_dir, path) = file();
        SqliteStore::open(&path).await.unwrap().close().await;
        let mut connection = raw(&path).await;
        let steps: Vec<(i64, i64, i64, String)> = sqlx::query_as(
            "EXPLAIN QUERY PLAN DELETE FROM events WHERE project_id = 1 AND at < 1000",
        )
        .fetch_all(&mut connection)
        .await
        .unwrap();
        let plan = steps
            .into_iter()
            .map(|(_, _, _, detail)| detail)
            .collect::<Vec<_>>()
            .join(" | ");
        assert!(plan.contains("events_by_time"), "{plan}");
    }

    #[tokio::test]
    async fn the_deliveries_of_a_deleted_threads_messages_are_found_through_their_index() {
        let (_dir, path) = file();
        SqliteStore::open(&path).await.unwrap().close().await;
        let mut connection = raw(&path).await;
        let steps: Vec<(i64, i64, i64, String)> = sqlx::query_as(
            "EXPLAIN QUERY PLAN DELETE FROM message_deliveries WHERE project_id = 1 AND subject IN \
             (SELECT CAST(id AS TEXT) FROM messages WHERE project_id = 1 AND thread_id = 7)",
        )
        .fetch_all(&mut connection)
        .await
        .unwrap();
        let plan = steps
            .into_iter()
            .map(|(_, _, _, detail)| detail)
            .collect::<Vec<_>>()
            .join(" | ");
        assert!(plan.contains("message_deliveries_by_subject"), "{plan}");
    }

    #[tokio::test]
    async fn what_an_item_unblocks_is_read_through_its_index() {
        let (_dir, path) = file();
        SqliteStore::open(&path).await.unwrap().close().await;
        let mut connection = raw(&path).await;
        let steps: Vec<(i64, i64, i64, String)> = sqlx::query_as(
            "EXPLAIN QUERY PLAN SELECT item_id, source FROM dependencies \
             WHERE project_id = 1 AND blocked_by_id = 7",
        )
        .fetch_all(&mut connection)
        .await
        .unwrap();
        let plan = steps
            .into_iter()
            .map(|(_, _, _, detail)| detail)
            .collect::<Vec<_>>()
            .join(" | ");
        assert!(plan.contains("dependencies_by_blocker"), "{plan}");
    }

    /// The day's completions are read with one branch per kind that completes a claim — by its
    /// holder, by a merge, by the tracker closing its item — joined with `UNION ALL`, each branch
    /// an equality on the kind and a range on the time, so every branch searches the index on kind
    /// and time and none scans the log.
    #[tokio::test]
    async fn completions_since_a_time_are_read_through_their_index() {
        let (_dir, path) = file();
        SqliteStore::open(&path).await.unwrap().close().await;
        let mut connection = raw(&path).await;
        let steps: Vec<(i64, i64, i64, String)> = sqlx::query_as(
            "EXPLAIN QUERY PLAN SELECT id, at FROM events \
             WHERE project_id = 1 AND kind = 'completed' AND at >= 0 \
             UNION ALL SELECT id, at FROM events \
             WHERE project_id = 1 AND kind = 'completed_by_merge' AND at >= 0 \
             UNION ALL SELECT id, at FROM events \
             WHERE project_id = 1 AND kind = 'completed_by_close' AND at >= 0 \
             ORDER BY at DESC, id DESC LIMIT 10",
        )
        .fetch_all(&mut connection)
        .await
        .unwrap();
        let plan = steps
            .into_iter()
            .map(|(_, _, _, detail)| detail)
            .collect::<Vec<_>>()
            .join(" | ");
        assert!(plan.contains("events_by_kind_and_time"), "{plan}");
        assert!(!plan.contains("SCAN events"), "{plan}");
    }

    #[tokio::test]
    async fn two_stores_open_one_file_in_turn_and_share_its_rows() {
        let (_dir, path) = file();
        let first = SqliteStore::open(&path).await.unwrap();
        let second = SqliteStore::open(&path).await.unwrap();
        let mut tx = first.begin().await.unwrap();
        tx.insert_project(&project(1, "widgets")).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = second.begin().await.unwrap();
        assert!(tx.project(ProjectId(1)).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn a_file_that_is_not_a_database_is_refused() {
        let (_dir, path) = file();
        std::fs::write(
            &path,
            b"these bytes are not a database, however long they go on",
        )
        .unwrap();
        assert!(matches!(
            SqliteStore::open(&path).await,
            Err(OpenError::Connect(_) | OpenError::Migrate(_))
        ));
    }

    #[tokio::test]
    async fn a_row_pointing_at_a_record_that_does_not_exist_fails_the_commit() {
        let (_dir, path) = file();
        let store = SqliteStore::open(&path).await.unwrap();
        let mut tx = store.begin().await.unwrap();
        tx.insert_member(ProjectId(1), &member(11, "alice"))
            .await
            .unwrap();
        assert!(matches!(tx.commit().await, Err(StoreError::Backend(_))));

        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.members(ProjectId(1)).await.unwrap(), Vec::new());
        tx.insert_project(&project(1, "widgets")).await.unwrap();
        tx.insert_member(ProjectId(1), &member(11, "alice"))
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn every_connection_comes_back_clean_after_a_dropped_transaction() {
        let (_dir, path) = file();
        let store = SqliteStore::open(&path).await.unwrap();
        for n in 1..=u64::from(POOL_SIZE) * 2 {
            let mut tx = store.begin().await.unwrap();
            tx.insert_project(&project(n, &format!("dropped-{n}")))
                .await
                .unwrap();
            drop(tx);
        }
        let mut tx = store.begin().await.unwrap();
        for n in 1..=u64::from(POOL_SIZE) * 2 {
            assert_eq!(tx.project(ProjectId(n)).await.unwrap(), None);
        }
        tx.insert_project(&project(100, "kept")).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert!(tx.project(ProjectId(100)).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn an_id_above_the_largest_stored_integer_is_refused() {
        let (_dir, path) = file();
        let store = SqliteStore::open(&path).await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert!(matches!(
            tx.insert_project(&project(u64::MAX, "widgets")).await,
            Err(StoreError::Backend(_))
        ));
        tx.insert_project(&project(1, "widgets")).await.unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn a_row_that_does_not_parse_is_reported_as_corrupt() {
        let (_dir, path) = file();
        let store = SqliteStore::open(&path).await.unwrap();
        let mut tx = store.begin().await.unwrap();
        tx.insert_project(&project(1, "widgets")).await.unwrap();
        tx.insert_member(ProjectId(1), &member(11, "alice"))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut connection = raw(&path).await;
        sqlx::query("UPDATE members SET role = 'owner' WHERE id = 11")
            .execute(&mut connection)
            .await
            .unwrap();
        sqlx::query("UPDATE projects SET slug = 'Not A Slug' WHERE id = 1")
            .execute(&mut connection)
            .await
            .unwrap();
        connection.close().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert!(matches!(
            tx.member(ProjectId(1), MemberId(11)).await,
            Err(StoreError::Corrupt { what }) if what.starts_with("members.role")
        ));
        assert!(matches!(
            tx.project(ProjectId(1)).await,
            Err(StoreError::Corrupt { what }) if what.starts_with("projects.slug")
        ));
    }
}
