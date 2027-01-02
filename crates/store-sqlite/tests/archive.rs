//! A project moved between two servers through a file, over real database files: every row that
//! moves arrives as it left, under the ids the other server has free; the file is one private file
//! that stands only once it is whole; and a file that is something else is refused.

#[cfg(test)]
#[path = "archive/rows.rs"]
mod rows;

#[cfg(test)]
mod archive {
    #[path = "erasing.rs"]
    mod erasing;

    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use sqlx::sqlite::SqliteConnectOptions;
    use sqlx::{AssertSqlSafe, Connection, Row, SqliteConnection};
    use tempfile::TempDir;
    use time::OffsetDateTime;

    use yw_app::ports::{
        ArchiveError, ArrivalTx, ArrivingProject, ProjectArchives, Store, StoreError,
    };
    use yw_app::records::ProjectRecord;
    use yw_domain::colour::Colour;
    use yw_domain::event::{Completed, EventKind};
    use yw_domain::ids::{EventId, ItemId, MemberId, ProjectId};
    use yw_domain::project::{ProjectLook, ProjectName, ProjectSlug};
    use yw_store_sqlite::{BUSY_TIMEOUT, SqliteArchives, SqliteStore};

    use super::rows::of_project;

    /// The project that moves, on the server it leaves.
    const LEAVES: ProjectId = ProjectId(17);
    /// Another project, on both servers.
    const STAYS: ProjectId = ProjectId(18);
    /// The project that moves, on the server it comes to.
    const COMES: ProjectId = ProjectId(30);

    /// The tables a project's move leaves out. Every other table of the schema moves.
    const LEFT_BEHIND: [&str; 23] = [
        "_sqlx_migrations",
        "invitations",
        "item_text",
        "item_text_words",
        "item_vectors",
        "notification_sends",
        "notifications",
        "notify_channels",
        "notify_code_clock",
        "projects",
        "run_changes",
        "run_listeners",
        "run_orders",
        "run_pictures",
        "run_question_deliveries",
        "run_question_opt_ins",
        "run_question_send_times",
        "run_steps",
        "run_word_pictures",
        "run_words",
        "search_cursors",
        "store_steps",
        "ui_sessions",
    ];

    /// A server's database in a directory of its own, whose name holds every character that
    /// means something else in the address of a file.
    struct Server {
        _dir: TempDir,
        home: PathBuf,
    }

    impl Server {
        async fn new(rows: &str) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path().join("50%25 of #1?mode=rw");
            std::fs::create_dir(&home).unwrap();
            let server = Self { _dir: dir, home };
            SqliteStore::open(&server.database())
                .await
                .unwrap()
                .close()
                .await;
            run(&server.database(), rows).await;
            server
        }

        /// One that holds both projects with a row in every table.
        async fn full() -> Self {
            Self::new(&(of_project(17, 100) + &of_project(18, 200))).await
        }

        fn database(&self) -> PathBuf {
            self.home.join("yw.db")
        }

        fn archives(&self) -> SqliteArchives {
            SqliteArchives::new(&self.database())
        }

        async fn store(&self) -> SqliteStore {
            SqliteStore::open(&self.database()).await.unwrap()
        }

        async fn export(&self, to: &Path) -> Result<u64, ArchiveError> {
            let mut file = self.archives().create(to).await?;
            file.write(LEAVES).await?;
            file.finish().await.map(|written| written.bytes)
        }
    }

    /// An empty directory for files on their way.
    fn out() -> (TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("widgets.yw");
        (dir, file)
    }

    async fn raw(path: &Path) -> SqliteConnection {
        SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(path))
            .await
            .unwrap()
    }

    async fn run(path: &Path, sql: &str) {
        let mut connection = raw(path).await;
        sqlx::raw_sql(AssertSqlSafe(sql.to_owned()))
            .execute(&mut connection)
            .await
            .unwrap();
        connection.close().await.unwrap();
    }

    async fn number(path: &Path, sql: &str) -> i64 {
        let mut connection = raw(path).await;
        let found = sqlx::query_scalar(AssertSqlSafe(sql.to_owned()))
            .fetch_one(&mut connection)
            .await
            .unwrap();
        connection.close().await.unwrap();
        found
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[cfg(unix)]
    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn comes_as(slug: &str) -> ProjectRecord {
        ProjectRecord::new(
            COMES,
            ProjectSlug::parse(slug).unwrap(),
            OffsetDateTime::UNIX_EPOCH,
        )
    }

    /// Stores what the export holds as a project of its own, up to the commit.
    async fn bring_in(arriving: &dyn ArrivingProject) -> Result<Box<dyn ArrivalTx>, StoreError> {
        let mut tx = arriving.begin().await?;
        tx.insert_project(&comes_as("moved-in")).await?;
        tx.copy_rows(COMES).await?;
        Ok(tx)
    }

    async fn import(server: &Server, from: &Path) {
        let arriving = server.archives().open(from).await.unwrap();
        let tx = bring_in(&*arriving).await.unwrap();
        tx.commit().await.unwrap();
        arriving.close().await;
    }

    /// A column of a table, with the value a row has that does not name it.
    struct Column {
        name: String,
        default: String,
    }

    /// A database's tables and their rows, each value written as SQL writes it.
    struct Reading {
        connection: SqliteConnection,
    }

    type Stored = BTreeMap<String, String>;

    impl Reading {
        async fn of(path: &Path) -> Self {
            Self {
                connection: raw(path).await,
            }
        }

        /// Every table a move has to decide on, apart from those a full-text index keeps itself.
        async fn tables(&mut self) -> Vec<String> {
            sqlx::query_scalar(
                "SELECT name FROM pragma_table_list WHERE schema = 'main' \
                 AND type <> 'shadow' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' ORDER BY name",
            )
            .fetch_all(&mut self.connection)
            .await
            .unwrap()
        }

        async fn columns(&mut self, table: &str) -> Vec<Column> {
            sqlx::query(
                "SELECT name, ifnull(dflt_value, 'NULL') AS value FROM pragma_table_xinfo(?1)",
            )
            .bind(table.to_owned())
            .fetch_all(&mut self.connection)
            .await
            .unwrap()
            .iter()
            .map(|row| Column {
                name: row.get("name"),
                default: row.get("value"),
            })
            .collect()
        }

        /// The project's rows in the order they were stored, or by their key when the table keeps
        /// no such order.
        async fn rows(&mut self, table: &str, project: ProjectId) -> Vec<Stored> {
            let columns = self.columns(table).await;
            let values: Vec<String> = columns
                .iter()
                .map(|column| format!("quote(\"{0}\") AS \"{0}\"", column.name))
                .collect();
            let keyed: bool =
                sqlx::query_scalar("SELECT wr FROM pragma_table_list WHERE name = ?1")
                    .bind(table.to_owned())
                    .fetch_one(&mut self.connection)
                    .await
                    .unwrap();
            let order = if keyed { "1, 2, 3" } else { "rowid" };
            let sql = format!(
                "SELECT {} FROM \"{table}\" WHERE project_id = {} ORDER BY {order}",
                values.join(", "),
                project.get(),
            );
            sqlx::query(AssertSqlSafe(sql))
                .fetch_all(&mut self.connection)
                .await
                .unwrap()
                .iter()
                .map(|row| {
                    columns
                        .iter()
                        .map(|column| (column.name.clone(), row.get(column.name.as_str())))
                        .collect()
                })
                .collect()
        }
    }

    /// What a row that left has to be where it arrives, when the events there are counted on from
    /// `events` and the tracker's actions from `actions`.
    fn arrived(table: &str, row: &Stored, events: i64, actions: i64) -> Stored {
        row.iter()
            .map(|(column, value)| {
                let counted_on = |from: i64| (value.parse::<i64>().unwrap() + from).to_string();
                let value = match (table, column.as_str()) {
                    (_, "project_id") => COMES.get().to_string(),
                    ("events", "id")
                    | ("event_items", "event_id")
                    | ("events_pruned" | "news_read", "through")
                    | ("news_opened", "event_id") => counted_on(events),
                    ("item_followers", "since") if value != "NULL" => counted_on(events),
                    ("tracker_actions", "id") => counted_on(actions),
                    // The newest merge read, kept as the text of its event's id.
                    ("tracker_cursors", "cursor") if row["source"] == "'pulls'" => {
                        let event: i64 = value.trim_matches('\'').parse().unwrap();
                        format!("'{}'", event + events)
                    }
                    ("tokens", "again_key")
                    | ("tracker_passes", "leased_until")
                    | (
                        "candidate_proposals",
                        "hand" | "hand_by" | "hand_host" | "hand_since" | "hand_seen_at",
                    )
                    | ("runs", "reason" | "spending" | "story" | "sessions" | "began" | "drift") => {
                        "NULL".to_owned()
                    }
                    _ => value.clone(),
                };
                (column.clone(), value)
            })
            .collect()
    }

    /// The rows without the ids the destination gives anew.
    fn comparable(table: &str, mut rows: Vec<Stored>) -> Vec<Stored> {
        if table == "tracker_writes" {
            for row in &mut rows {
                row.remove("id");
            }
        }
        rows
    }

    #[tokio::test]
    async fn every_row_of_a_project_arrives_as_it_left_and_no_row_of_another_does() {
        let source = Server::full().await;
        let destination = Server::new(&of_project(18, 500)).await;
        let mut here = Reading::of(&source.database()).await;
        let mut there = Reading::of(&destination.database()).await;
        let mut tables = here.tables().await;
        tables.retain(|table| !unscoped(table));
        let mut left = BTreeMap::new();
        let mut before = BTreeMap::new();
        for table in &tables {
            let rows = here.rows(table, LEAVES).await;
            assert!(!rows.is_empty(), "no row of {table} is stored to move");
            for column in here.columns(table).await {
                assert!(
                    LEFT_BEHIND.contains(&table.as_str())
                        || rows.iter().any(|row| row[&column.name] != column.default),
                    "no row of {table} would show that {} was left out",
                    column.name
                );
            }
            left.insert(table, rows);
            before.insert(table, there.rows(table, STAYS).await);
        }

        let (_dir, file) = out();
        source.export(&file).await.unwrap();
        let written = std::fs::read(&file).unwrap();
        import(&destination, &file).await;

        for table in &tables {
            let expected: Vec<Stored> = if LEFT_BEHIND.contains(&table.as_str()) {
                Vec::new()
            } else {
                let rows = left[table].iter();
                rows.map(|row| arrived(table, row, 503, 502)).collect()
            };
            assert_eq!(
                comparable(table, there.rows(table, COMES).await),
                comparable(table, expected),
                "{table}"
            );
            assert_eq!(
                there.rows(table, STAYS).await,
                before[table],
                "{table}: the project that was there keeps its rows"
            );
        }
        assert_eq!(
            std::fs::read(&file).unwrap(),
            written,
            "the file that was imported is not written to"
        );
    }

    /// Whether the table holds no rows of projects: the projects themselves, and what the
    /// database keeps about itself.
    fn unscoped(table: &str) -> bool {
        [
            "projects",
            "item_text_words",
            "store_steps",
            "_sqlx_migrations",
        ]
        .contains(&table)
    }

    #[tokio::test]
    async fn moved_events_are_counted_on_from_the_highest_id_ever_given_out() {
        let source =
            Server::new("INSERT INTO projects (id, slug, created_at) VALUES (17, 'widgets', 0)")
                .await;
        let at = |n: i64| OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(n);
        let done = |item: u64| {
            EventKind::Completed(Completed {
                item: ItemId(item),
                member: MemberId(11),
            })
        };
        let store = source.store().await;
        let mut tx = store.begin().await.unwrap();
        for n in 1..=20 {
            let item = if n % 10 == 0 { 51 } else { 52 };
            tx.append_event(LEAVES, at(n), &done(item)).await.unwrap();
        }
        tx.commit().await.unwrap();
        store.close().await;
        run(
            &source.database(),
            "INSERT INTO events_pruned VALUES (17, 30)",
        )
        .await;
        let destination = Server::new(
            "INSERT INTO projects (id, slug, created_at) VALUES (18, 'gadgets', 0); \
             INSERT INTO events VALUES (500, 18, 'member_added', '{}', 0, 0);",
        )
        .await;

        let (_dir, file) = out();
        source.export(&file).await.unwrap();
        import(&destination, &file).await;

        let store = destination.store().await;
        let mut tx = store.begin().await.unwrap();
        let found: Vec<(EventId, OffsetDateTime)> = tx
            .events_after(COMES, None, 100)
            .await
            .unwrap()
            .into_iter()
            .map(|event| (event.id, event.at))
            .collect();
        let expected: Vec<(EventId, OffsetDateTime)> =
            (1..=20).map(|n| (EventId(500 + n), at(n as i64))).collect();
        assert_eq!(found, expected);
        let history: Vec<EventId> = tx
            .item_events(COMES, ItemId(51), None, 100)
            .await
            .unwrap()
            .into_iter()
            .map(|event| event.id)
            .collect();
        assert_eq!(history, [EventId(520), EventId(510)]);
        assert_eq!(
            tx.events_pruned_through(COMES).await.unwrap(),
            Some(EventId(530))
        );
        assert_eq!(
            tx.append_event(STAYS, at(40), &done(51)).await.unwrap(),
            EventId(531),
            "an event no higher than the mark would count as removed"
        );
        drop(tx);
        store.close().await;
    }

    #[tokio::test]
    async fn the_next_event_is_above_the_mark_of_a_project_that_has_no_event_left() {
        let source = Server::new(
            "INSERT INTO projects (id, slug, created_at) VALUES (17, 'widgets', 0); \
             INSERT INTO events_pruned VALUES (17, 30);",
        )
        .await;
        let destination = Server::new("").await;
        let (_dir, file) = out();
        source.export(&file).await.unwrap();
        import(&destination, &file).await;

        let next = number(
            &destination.database(),
            "INSERT INTO events (project_id, kind, payload, at) VALUES (30, 'k', '{}', 0) RETURNING id",
        )
        .await;
        assert_eq!(next, 31);
    }

    #[tokio::test]
    async fn an_id_moved_past_the_largest_one_fails_the_import_and_stores_nothing() {
        let only_a_position = "INSERT INTO projects (id, slug, created_at) VALUES (17, 'widgets', 0); \
             INSERT INTO tracker_cursors VALUES (17, 'pulls', '60', 0);";
        for (what, source) in [
            ("an event", Server::full().await),
            ("a position", Server::new(only_a_position).await),
        ] {
            let destination = Server::new(&format!(
                "INSERT INTO sqlite_sequence (name, seq) VALUES ('events', {})",
                i64::MAX - 50
            ))
            .await;
            let (_dir, file) = out();
            source.export(&file).await.unwrap();

            let arriving = destination.archives().open(&file).await.unwrap();
            let failed = bring_in(&*arriving).await.err();
            assert!(
                matches!(failed, Some(StoreError::Backend(_))),
                "{what}: {failed:?}"
            );
            arriving.close().await;
            let projects = "SELECT count(*) FROM projects";
            assert_eq!(number(&destination.database(), projects).await, 0, "{what}");
        }
    }

    #[tokio::test]
    async fn a_position_that_names_no_event_moves_as_it_is() {
        let source = Server::new(
            "INSERT INTO projects (id, slug, created_at) VALUES (17, 'widgets', 0); \
             INSERT INTO tracker_cursors VALUES (17, 'pulls', '12 or so', 0);",
        )
        .await;
        let destination = Server::full().await;
        let (_dir, file) = out();
        source.export(&file).await.unwrap();
        import(&destination, &file).await;

        let mut there = Reading::of(&destination.database()).await;
        let positions = there.rows("tracker_cursors", COMES).await;
        assert_eq!(positions.len(), 1);
        assert_eq!(positions[0]["cursor"], "'12 or so'");
    }

    #[tokio::test]
    async fn an_export_tells_which_project_here_has_its_tokens() {
        let source = Server::full().await;
        let destination = Server::new(&of_project(18, 500)).await;
        let (_dir, file) = out();
        source.export(&file).await.unwrap();

        let arriving = destination.archives().open(&file).await.unwrap();
        assert_eq!(arriving.project().id, LEAVES);
        assert_eq!(arriving.project().slug.as_str(), "project-17");
        assert_eq!(
            arriving.project().created_at,
            OffsetDateTime::UNIX_EPOCH + Duration::from_nanos(1000)
        );
        let mut tx = arriving.begin().await.unwrap();
        assert_eq!(tx.already_here().await.unwrap(), None);
        drop(tx);
        let tx = bring_in(&*arriving).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = arriving.begin().await.unwrap();
        assert_eq!(
            tx.already_here().await.unwrap(),
            Some(ProjectSlug::parse("moved-in").unwrap())
        );
        drop(tx);
        arriving.close().await;
    }

    #[tokio::test]
    async fn a_project_takes_its_name_and_colour_along_and_no_mark() {
        let source = Server::new(
            "INSERT INTO projects (id, slug, created_at, moved_at, ends_at, name, colour) VALUES \
             (17, 'widgets', 0, 5, 6, 'The widgets shop', 'teal')",
        )
        .await;
        let destination = Server::new("").await;
        let (_dir, file) = out();
        source.export(&file).await.unwrap();
        let arriving = destination.archives().open(&file).await.unwrap();
        let expected = ProjectRecord {
            id: LEAVES,
            look: ProjectLook {
                name: Some(ProjectName::parse("The widgets shop").unwrap()),
                colour: Colour::Teal,
            },
            ..comes_as("widgets")
        };
        assert_eq!(arriving.project(), &expected);
        arriving.close().await;
    }

    #[tokio::test]
    async fn an_export_is_one_private_file_written_while_another_writes_on_the_source() {
        let source = Server::full().await;
        let store = source.store().await;
        run(
            &source.database(),
            "UPDATE projects SET moved_at = 5, moved_to = 'https://yw.example.com' WHERE id = 17",
        )
        .await;
        let mut writer = store.begin().await.unwrap();
        writer
            .insert_project(&comes_as("not-committed"))
            .await
            .unwrap();
        let (dir, file) = out();

        let mut started = source.archives().create(&file).await.unwrap();
        let [temporary] = &names(dir.path())[..] else {
            panic!("one file was started: {:?}", names(dir.path()));
        };
        assert!(temporary.starts_with('.'), "{temporary}");
        #[cfg(unix)]
        assert_eq!(mode(&dir.path().join(temporary)), 0o600);
        started.write(LEAVES).await.unwrap();
        assert!(!file.exists(), "it has no name before it is finished");
        let written = started.finish().await.unwrap();
        writer.commit().await.unwrap();
        store.close().await;

        assert_eq!(names(dir.path()), ["widgets.yw"]);
        assert_eq!(written.bytes, std::fs::metadata(&file).unwrap().len());
        #[cfg(unix)]
        assert_eq!(mode(&file), 0o600);
        let unmarked = "SELECT count(*) FROM projects WHERE moved_at IS NULL AND moved_to IS NULL";
        assert_eq!(number(&file, unmarked).await, 1);
        assert_eq!(number(&file, "SELECT count(*) FROM projects").await, 1);
        let mut reader = Reading::of(&file).await;
        assert!(!reader.rows("members", LEAVES).await.is_empty());
        assert_eq!(
            names(dir.path()),
            ["widgets.yw"],
            "reading it makes no journal either"
        );
    }

    #[tokio::test]
    async fn the_copy_made_of_an_export_is_private_and_goes_when_the_import_lets_go_of_it() {
        let source = Server::full().await;
        let destination = Server::new("").await;
        let (_dir, file) = out();
        source.export(&file).await.unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        let copies = || -> Vec<String> {
            let mut names = names(&destination.home);
            names.retain(|name| !name.starts_with("yw.db"));
            names
        };

        let closed = destination.archives().open(&file).await.unwrap();
        let dropped = destination.archives().open(&file).await.unwrap();
        assert_eq!(copies().len(), 2, "{:?}", copies());
        #[cfg(unix)]
        for copy in copies() {
            assert_eq!(mode(&destination.home.join(&copy)), 0o600, "{copy}");
        }
        closed.close().await;
        assert_eq!(copies().len(), 1, "{:?}", copies());
        drop(dropped);
        assert_eq!(copies(), Vec::<String>::new());
    }

    #[tokio::test]
    async fn a_file_that_is_no_export_of_this_version_is_refused_for_what_it_is() {
        let source = Server::full().await;
        let destination = Server::new("").await;
        let (dir, _) = out();
        let at = |name: &str| dir.path().join(name);

        let store = source.store().await;
        store.vacuum_into(&at("snapshot.db")).await.unwrap();
        store.close().await;
        std::fs::write(at("notes.txt"), "this is no database, only some text").unwrap();
        source.export(&at("two.yw")).await.unwrap();
        run(
            &at("two.yw"),
            "INSERT INTO projects (id, slug, created_at) VALUES (99, 'gadgets', 0)",
        )
        .await;
        source.export(&at("newer.yw")).await.unwrap();
        run(
            &at("newer.yw"),
            "INSERT INTO _sqlx_migrations (version, description, success, checksum, \
             execution_time) VALUES (9999, 'a later one', 1, X'00', 0)",
        )
        .await;
        source.export(&at("strays.yw")).await.unwrap();
        run(&at("strays.yw"), "CREATE TABLE strays (project_id INTEGER)").await;

        type Expected = fn(&ArchiveError) -> bool;
        let not_an_export: Expected = |error| matches!(error, ArchiveError::NotAnExport(_));
        let refusals: [(&str, Expected); 6] = [
            ("snapshot.db", not_an_export),
            ("notes.txt", not_an_export),
            ("two.yw", not_an_export),
            ("newer.yw", |error| matches!(error, ArchiveError::Newer(_))),
            (
                "strays.yw",
                |error| matches!(error, ArchiveError::Unclassified { table } if table == "strays"),
            ),
            ("absent.yw", |error| {
                matches!(error, ArchiveError::NoFile(_))
            }),
        ];
        for (name, expected) in refusals {
            let Err(refusal) = destination.archives().open(&at(name)).await else {
                panic!("{name} was opened");
            };
            assert!(expected(&refusal), "{name}: {refusal:?}");
            assert_eq!(names(&destination.home), ["yw.db"], "{name}");
        }
    }

    #[tokio::test]
    async fn an_export_of_an_older_version_is_brought_to_this_one() {
        let source = Server::full().await;
        let destination = Server::new("").await;
        let (_dir, file) = out();
        source.export(&file).await.unwrap();
        run(
            &file,
            "DROP TABLE statement_addresses; \
             DROP TABLE statement_sendings; \
             DROP TABLE statement_checks; \
             DROP TABLE document_live_edits; \
             DROP TABLE document_live; \
             DROP TABLE document_sendings; \
             DROP TABLE document_conflicts; \
             DROP TABLE document_files; \
             DROP TABLE document_texts; \
             DROP TABLE document_versions; \
             DROP TABLE document_links_left; \
             DROP TABLE document_paths; \
             DROP TABLE documents; \
             DROP TABLE candidate_proposals; \
             DROP INDEX notify_channels_signing_in; \
             ALTER TABLE notify_channels DROP COLUMN signs_in; \
             ALTER TABLE ui_sessions DROP COLUMN proved_at; \
             DROP TABLE invitations; \
             DROP INDEX ui_sessions_by_member; \
             ALTER TABLE tokens DROP COLUMN again_key; \
             ALTER TABLE projects DROP COLUMN erasing_since; \
             ALTER TABLE projects DROP COLUMN ends_by; \
             ALTER TABLE projects DROP COLUMN ends_at; \
             ALTER TABLE projects DROP COLUMN colour; \
             ALTER TABLE projects DROP COLUMN name; \
             ALTER TABLE projects DROP COLUMN moved_to; \
             ALTER TABLE projects DROP COLUMN moved_at; \
             ALTER TABLE claims DROP COLUMN run; \
             DROP INDEX items_by_parent; \
             ALTER TABLE items DROP COLUMN parent; \
             ALTER TABLE item_notes DROP COLUMN edited_at; \
             ALTER TABLE event_items DROP COLUMN news; \
             ALTER TABLE event_items DROP COLUMN done_by; \
             DROP INDEX threads_by_source_key; \
             ALTER TABLE threads DROP COLUMN source_key; \
             DROP INDEX messages_by_source_key; \
             ALTER TABLE messages DROP COLUMN source_key; \
             DROP TABLE file_contents; \
             DROP TABLE item_files; \
             DROP TABLE note_reactions; \
             DROP TABLE item_followers; \
             DROP TABLE news_read; \
             DROP TABLE news_opened; \
             DROP TABLE saved_texts; \
             DROP TABLE first_steps; \
             DROP TABLE item_qa; \
             DROP TABLE item_labels; \
             DROP TABLE labels; \
             DROP TRIGGER run_question_member_removed; \
             DROP TRIGGER run_question_channel_changed; \
             DROP TRIGGER run_question_hold_replaced; \
             DROP TABLE run_question_deliveries; \
             DROP TABLE run_question_opt_ins; \
             DROP TABLE run_question_send_times; \
             DROP TABLE run_pictures; \
             DROP TABLE run_changes; \
             DROP TABLE run_word_pictures; \
             DROP TABLE run_words; \
             DROP TABLE run_steps; \
             DROP TABLE run_orders; \
             DROP TABLE run_listeners; \
             DROP TABLE run_marks; \
             DROP TABLE run_items; \
             DROP TABLE runs; \
             ALTER TABLE footprints DROP COLUMN behind; \
             ALTER TABLE footprints DROP COLUMN ahead; \
             ALTER TABLE tracker_forge_pulls DROP COLUMN draft; \
             ALTER TABLE tracker_forge_pulls DROP COLUMN recorded; \
             ALTER TABLE tracker_forge_pulls DROP COLUMN title; \
             ALTER TABLE claims DROP COLUMN review_reckoned; \
             DELETE FROM _sqlx_migrations WHERE version >= 28;",
        )
        .await;
        import(&destination, &file).await;
        let members = "SELECT count(*) FROM members WHERE project_id = 30";
        assert_eq!(number(&destination.database(), members).await, 2);
        let legacy_claims = "SELECT count(*) FROM claims WHERE project_id = 30 AND run IS NULL";
        assert_eq!(number(&destination.database(), legacy_claims).await, 1);
    }

    #[tokio::test]
    async fn a_target_that_exists_is_refused_and_keeps_its_bytes() {
        let source = Server::full().await;
        let (dir, file) = out();
        std::fs::write(&file, "kept").unwrap();
        let refusal = source.archives().create(&file).await.err();
        assert!(
            matches!(&refusal, Some(ArchiveError::TargetExists(at)) if *at == file),
            "refused before anything is written: {refusal:?}"
        );
        assert_eq!(names(dir.path()), ["widgets.yw"]);
        assert_eq!(std::fs::read(&file).unwrap(), b"kept");

        std::fs::remove_file(&file).unwrap();
        let mut started = source.archives().create(&file).await.unwrap();
        started.write(LEAVES).await.unwrap();
        std::fs::write(&file, "came meanwhile").unwrap();
        let refusal = started.finish().await.unwrap_err();
        assert!(
            matches!(&refusal, ArchiveError::TargetExists(at) if *at == file),
            "{refusal:?}"
        );
        assert_eq!(names(dir.path()), ["widgets.yw"]);
        assert_eq!(std::fs::read(&file).unwrap(), b"came meanwhile");
    }

    #[tokio::test]
    async fn an_export_that_fails_or_is_given_up_leaves_no_file() {
        let source = Server::full().await;
        let (dir, file) = out();
        let nowhere = dir.path().join("absent").join("widgets.yw");
        let refusal = source.export(&nowhere).await.unwrap_err();
        assert!(
            matches!(&refusal, ArchiveError::Io(at, _) if *at == nowhere),
            "{refusal:?}"
        );

        let mut started = source.archives().create(&file).await.unwrap();
        started.write(LEAVES).await.unwrap();
        assert_eq!(names(dir.path()).len(), 1);
        drop(started);
        assert_eq!(names(dir.path()), Vec::<String>::new(), "given up");

        let mut started = source.archives().create(&file).await.unwrap();
        tokio::select! {
            biased;
            _ = started.write(LEAVES) => {}
            () = tokio::time::sleep(Duration::from_millis(1)) => {}
        }
        drop(started);
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while !names(dir.path()).is_empty() {
            assert!(
                std::time::Instant::now() < deadline,
                "given up while it was written: {:?}",
                names(dir.path())
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        let started = source.archives().create(&file).await.unwrap();
        let refusal = started.finish().await.unwrap_err();
        assert!(matches!(refusal, ArchiveError::Io(..)), "{refusal:?}");
        assert_eq!(names(dir.path()), Vec::<String>::new(), "nothing written");

        let nothing = SqliteArchives::new(&dir.path().join("absent.db"));
        let mut started = nothing.create(&file).await.unwrap();
        let began = std::time::Instant::now();
        let refusal = started.write(LEAVES).await.unwrap_err();
        assert!(matches!(refusal, ArchiveError::Store(..)), "{refusal:?}");
        assert!(
            began.elapsed() < BUSY_TIMEOUT,
            "a database that cannot be read is not waited for"
        );
        drop(started);
        assert_eq!(names(dir.path()), Vec::<String>::new(), "no source");

        run(
            &source.database(),
            "CREATE TABLE strays (project_id INTEGER)",
        )
        .await;
        let refusal = source.export(&file).await.unwrap_err();
        assert!(
            matches!(&refusal, ArchiveError::Unclassified { table } if table == "strays"),
            "{refusal:?}"
        );
        assert_eq!(names(dir.path()), Vec::<String>::new(), "unclassified");
    }

    /// A directory that may be written and not read lets the file have its name and then refuses
    /// to be flushed.
    #[cfg(unix)]
    #[tokio::test]
    async fn an_export_whose_last_step_fails_does_not_stand() {
        use std::os::unix::fs::PermissionsExt;
        let source = Server::full().await;
        let (dir, file) = out();
        let mut started = source.archives().create(&file).await.unwrap();
        started.write(LEAVES).await.unwrap();
        let allow = |mode| {
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(mode)).unwrap();
        };
        allow(0o300);
        let finished = started.finish().await;
        allow(0o700);
        assert!(
            matches!(finished, Err(ArchiveError::Io(..))),
            "{finished:?}"
        );
        assert_eq!(names(dir.path()), Vec::<String>::new());
    }
}
