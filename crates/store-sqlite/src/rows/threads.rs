//! Threads, their messages, and what each member has read.

use std::collections::BTreeSet;

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;
use time::OffsetDateTime;

use yw_app::ports::{AckRows, StoreResult, ThreadRows};
use yw_app::records::{
    MessageRecord, ReadMark, SourceKey, ThreadActivity, ThreadRecord, ThreadSummary, WrittenBy,
};
use yw_domain::ids::{ItemId, MemberId, MessageId, ProjectId, ThreadId};
use yw_domain::message::{Ack, Author, Body, Importance, Recipients, SessionLabel, Subject};

use crate::SqliteTx;
use crate::codec::{Fields, int, json, name, nanos};

/// The columns of `messages m` a message is read from by [`message`].
macro_rules! message_columns {
    () => {
        "m.id, m.thread_id, m.author_id, m.label, m.body, m.importance, m.ack_required, \
         m.created_at"
    };
}
pub(super) use message_columns;

/// The statement that reads the threads of the project `?1` that `$which` holds of.
macro_rules! threads_where {
    ($which:literal) => {
        concat!(
            "SELECT t.id, t.subject, t.item_id, t.author_id, t.to_project, t.created_at, \
             (SELECT json_group_array(r.member_id) FROM thread_recipients r \
              WHERE r.project_id = t.project_id AND r.thread_id = t.id) AS recipients \
             FROM threads t WHERE t.project_id = ?1 AND ",
            $which
        )
    };
}

/// The statement that removes the rows of `$table` that refer to a message of the thread `?2` of
/// the project `?1`.
macro_rules! of_thread_messages {
    ($table:literal) => {
        concat!(
            "DELETE FROM ",
            $table,
            " WHERE project_id = ?1 AND message_id IN \
             (SELECT id FROM messages WHERE project_id = ?1 AND thread_id = ?2)"
        )
    };
}

/// The recipients as the thread row's flag and the members listed beside it.
fn recipient_rows(recipients: &Recipients) -> (bool, Vec<MemberId>) {
    match recipients {
        Recipients::Project => (true, Vec::new()),
        Recipients::Members(members) => (false, members.iter().copied().collect()),
    }
}

fn recipients(f: &Fields<'_>) -> StoreResult<Recipients> {
    let to_project = f.flag("to_project")?;
    let members: BTreeSet<MemberId> = f
        .json::<Vec<u64>>("recipients")?
        .into_iter()
        .map(MemberId)
        .collect();
    if to_project {
        return if members.is_empty() {
            Ok(Recipients::Project)
        } else {
            Err(f.bad("recipients", "members listed beside the whole project"))
        };
    }
    Recipients::members(members).map_err(|error| f.bad("recipients", error))
}

/// The author an `author_id` column holds: a member, or NULL for yw.
fn author(f: &Fields<'_>) -> StoreResult<Author> {
    Ok(f.opt_number("author_id")?
        .map_or(Author::System, |id| Author::Member(MemberId(id))))
}

/// The author as an `author_id` column holds it.
fn author_id(author: Author) -> StoreResult<Option<i64>> {
    author.member().map(|member| int(member.get())).transpose()
}

fn thread(row: &SqliteRow) -> StoreResult<ThreadRecord> {
    thread_fields(&Fields::of(row, "threads"))
}

/// A thread from the columns `thread` reads, with the members it is addressed to as a JSON array
/// in `recipients`.
pub(super) fn thread_fields(f: &Fields<'_>) -> StoreResult<ThreadRecord> {
    Ok(ThreadRecord {
        id: ThreadId(f.number("id")?),
        subject: f.parse("subject", Subject::parse)?,
        item: f.opt_number("item_id")?.map(ItemId),
        author: author(f)?,
        recipients: recipients(f)?,
        created_at: f.time("created_at")?,
    })
}

/// A message from the columns [`message_columns`] names.
pub(super) fn message(row: &SqliteRow) -> StoreResult<MessageRecord> {
    let f = Fields::of(row, "messages");
    Ok(MessageRecord {
        id: MessageId(f.number("id")?),
        thread: ThreadId(f.number("thread_id")?),
        author: author(&f)?,
        label: f.parse("label", SessionLabel::parse)?,
        body: f.parse("body", Body::parse)?,
        importance: f.named("importance")?,
        ack_required: f.flag("ack_required")?,
        created_at: f.time("created_at")?,
    })
}

fn ack(row: &SqliteRow) -> StoreResult<Ack> {
    let f = Fields::of(row, "acks");
    Ok(Ack {
        message: MessageId(f.number("message_id")?),
        member: MemberId(f.number("member_id")?),
        at: f.time("at")?,
    })
}

fn summary(row: &SqliteRow) -> StoreResult<ThreadSummary> {
    let f = Fields::of(row, "threads");
    let messages: u64 = f.number("messages")?;
    let from_people: u64 = f.number("from_people")?;
    let unread_from_people: u64 = f.number("unread_from_people")?;
    let unread_from_dibs: u64 = f.number("unread_from_dibs")?;
    Ok(ThreadSummary {
        thread: thread(row)?,
        messages,
        unread: unread_from_people.saturating_add(unread_from_dibs),
        unread_from_people,
        unread_from_dibs,
        from_people,
        from_dibs: messages.saturating_sub(from_people),
        last_from: f.opt_number("last_from")?.map(MemberId),
        last_unread_from: f.opt_number("last_unread_from")?.map(MemberId),
        last_message_at: f.opt_time("last_message_at")?,
        last_message: f.opt_number("last_message")?.map(MessageId),
        importance: highest(&f, "importances")?,
        unread_importance: highest(&f, "unread_importances")?,
    })
}

/// The highest of the importances in the JSON array of this column: normal when it is empty.
fn highest(f: &Fields<'_>, column: &str) -> StoreResult<Importance> {
    Ok(f.json::<Vec<Importance>>(column)?
        .into_iter()
        .max()
        .unwrap_or_default())
}

#[async_trait]
impl ThreadRows for SqliteTx {
    async fn insert_thread(
        &mut self,
        project: ProjectId,
        record: &ThreadRecord,
    ) -> StoreResult<()> {
        let (to_project, members) = recipient_rows(&record.recipients);
        let statement = sqlx::query(
            "INSERT INTO threads (project_id, id, subject, item_id, author_id, to_project, \
             created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .bind(int(project.get())?)
        .bind(int(record.id.get())?)
        .bind(record.subject.as_str().to_owned())
        .bind(record.item.map(|item| int(item.get())).transpose()?)
        .bind(author_id(record.author)?)
        .bind(to_project)
        .bind(nanos(record.created_at)?);
        self.run(statement).await?;
        for member in members {
            let statement = sqlx::query(
                "INSERT INTO thread_recipients (project_id, thread_id, member_id) \
                 VALUES (?1, ?2, ?3)",
            )
            .bind(int(project.get())?)
            .bind(int(record.id.get())?)
            .bind(int(member.get())?);
            self.run(statement).await?;
        }
        Ok(())
    }

    async fn thread(
        &mut self,
        project: ProjectId,
        id: ThreadId,
    ) -> StoreResult<Option<ThreadRecord>> {
        let statement = sqlx::query(threads_where!("t.id = ?2"))
            .bind(int(project.get())?)
            .bind(int(id.get())?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(thread)
            .transpose()
    }

    async fn thread_by_source_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<ThreadRecord>> {
        let statement = sqlx::query(threads_where!("t.source_key = ?2"))
            .bind(int(project.get())?)
            .bind(key.as_str().to_owned());
        self.optional(statement)
            .await?
            .as_ref()
            .map(thread)
            .transpose()
    }

    async fn set_thread_source_key(
        &mut self,
        project: ProjectId,
        thread: ThreadId,
        key: &SourceKey,
    ) -> StoreResult<()> {
        let statement =
            sqlx::query("UPDATE threads SET source_key = ?3 WHERE project_id = ?1 AND id = ?2")
                .bind(int(project.get())?)
                .bind(int(thread.get())?)
                .bind(key.as_str().to_owned());
        self.run(statement).await?;
        Ok(())
    }

    async fn insert_message(
        &mut self,
        project: ProjectId,
        record: &MessageRecord,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO messages (project_id, id, thread_id, author_id, label, body, importance, \
             ack_required, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )
        .bind(int(project.get())?)
        .bind(int(record.id.get())?)
        .bind(int(record.thread.get())?)
        .bind(author_id(record.author)?)
        .bind(record.label.as_str().to_owned())
        .bind(record.body.as_str().to_owned())
        .bind(name(&record.importance)?)
        .bind(record.ack_required)
        .bind(nanos(record.created_at)?);
        self.run(statement).await?;
        Ok(())
    }

    async fn message_by_source_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<MessageRecord>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            message_columns!(),
            " FROM messages m WHERE m.project_id = ?1 AND m.source_key = ?2"
        ))
        .bind(int(project.get())?)
        .bind(key.as_str().to_owned());
        self.optional(statement)
            .await?
            .as_ref()
            .map(message)
            .transpose()
    }

    async fn set_message_source_key(
        &mut self,
        project: ProjectId,
        message: MessageId,
        key: &SourceKey,
    ) -> StoreResult<()> {
        let statement =
            sqlx::query("UPDATE messages SET source_key = ?3 WHERE project_id = ?1 AND id = ?2")
                .bind(int(project.get())?)
                .bind(int(message.get())?)
                .bind(key.as_str().to_owned());
        self.run(statement).await?;
        Ok(())
    }

    async fn message(
        &mut self,
        project: ProjectId,
        id: MessageId,
    ) -> StoreResult<Option<MessageRecord>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            message_columns!(),
            " FROM messages m WHERE m.project_id = ?1 AND m.id = ?2"
        ))
        .bind(int(project.get())?)
        .bind(int(id.get())?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(message)
            .transpose()
    }

    async fn messages(
        &mut self,
        project: ProjectId,
        thread: ThreadId,
    ) -> StoreResult<Vec<MessageRecord>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            message_columns!(),
            " FROM messages m WHERE m.project_id = ?1 AND m.thread_id = ?2 \
             ORDER BY m.created_at, m.id"
        ))
        .bind(int(project.get())?)
        .bind(int(thread.get())?);
        self.all(statement).await?.iter().map(message).collect()
    }

    async fn thread_summaries(
        &mut self,
        project: ProjectId,
        reader: MemberId,
        item: Option<ItemId>,
    ) -> StoreResult<Vec<ThreadSummary>> {
        let statement = sqlx::query(
            "SELECT t.id, t.subject, t.item_id, t.author_id, t.to_project, t.created_at, \
             (SELECT json_group_array(r.member_id) FROM thread_recipients r \
              WHERE r.project_id = t.project_id AND r.thread_id = t.id) AS recipients, \
             (SELECT COUNT(*) FROM messages m \
              WHERE m.project_id = t.project_id AND m.thread_id = t.id) AS messages, \
             (SELECT COUNT(*) FROM messages m \
              WHERE m.project_id = t.project_id AND m.thread_id = t.id \
              AND m.author_id IS NOT NULL AND m.author_id IS NOT ?2 \
              AND NOT EXISTS (SELECT 1 FROM reads d WHERE d.project_id = m.project_id \
                  AND d.member_id = ?2 AND d.message_id = m.id)) AS unread_from_people, \
             (SELECT COUNT(*) FROM messages m \
              WHERE m.project_id = t.project_id AND m.thread_id = t.id \
              AND m.author_id IS NULL AND t.author_id IS NOT ?2 \
              AND NOT EXISTS (SELECT 1 FROM reads d WHERE d.project_id = m.project_id \
                  AND d.member_id = ?2 AND d.message_id = m.id)) AS unread_from_dibs, \
             (SELECT COUNT(*) FROM messages m \
              WHERE m.project_id = t.project_id AND m.thread_id = t.id \
              AND m.author_id IS NOT NULL) AS from_people, \
             (SELECT m.author_id FROM messages m \
              WHERE m.project_id = t.project_id AND m.thread_id = t.id \
              AND m.author_id IS NOT NULL \
              ORDER BY m.created_at DESC, m.id DESC LIMIT 1) AS last_from, \
             (SELECT m.author_id FROM messages m \
              WHERE m.project_id = t.project_id AND m.thread_id = t.id \
              AND m.author_id IS NOT NULL AND m.author_id IS NOT ?2 \
              AND NOT EXISTS (SELECT 1 FROM reads d WHERE d.project_id = m.project_id \
                  AND d.member_id = ?2 AND d.message_id = m.id) \
              ORDER BY m.created_at DESC, m.id DESC LIMIT 1) AS last_unread_from, \
             (SELECT MAX(m.created_at) FROM messages m \
              WHERE m.project_id = t.project_id AND m.thread_id = t.id) AS last_message_at, \
             (SELECT MAX(m.id) FROM messages m \
              WHERE m.project_id = t.project_id AND m.thread_id = t.id) AS last_message, \
             (SELECT json_group_array(DISTINCT m.importance) FROM messages m \
              WHERE m.project_id = t.project_id AND m.thread_id = t.id) AS importances, \
             (SELECT json_group_array(DISTINCT m.importance) FROM messages m \
              WHERE m.project_id = t.project_id AND m.thread_id = t.id \
              AND ((m.author_id IS NOT NULL AND m.author_id IS NOT ?2) \
                  OR (m.author_id IS NULL AND t.author_id IS NOT ?2)) \
              AND NOT EXISTS (SELECT 1 FROM reads d WHERE d.project_id = m.project_id \
                  AND d.member_id = ?2 AND d.message_id = m.id)) AS unread_importances \
             FROM threads t WHERE t.project_id = ?1 AND (?3 IS NULL OR t.item_id = ?3) \
             ORDER BY COALESCE(last_message_at, t.created_at) DESC, t.id DESC",
        )
        .bind(int(project.get())?)
        .bind(int(reader.get())?)
        .bind(item.map(|item| int(item.get())).transpose()?);
        self.all(statement).await?.iter().map(summary).collect()
    }

    async fn quiet_threads(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<Vec<ThreadActivity>> {
        let statement = sqlx::query(
            "SELECT id, item_id, last_activity FROM (\
               SELECT t.id, t.item_id, COALESCE((SELECT MAX(m.created_at) FROM messages m \
                 WHERE m.project_id = t.project_id AND m.thread_id = t.id), t.created_at) \
                 AS last_activity \
               FROM threads t WHERE t.project_id = ?1) \
             WHERE last_activity < ?2 ORDER BY id",
        )
        .bind(int(project.get())?)
        .bind(nanos(before)?);
        self.all(statement)
            .await?
            .iter()
            .map(|row| {
                let f = Fields::of(row, "threads");
                Ok(ThreadActivity {
                    thread: ThreadId(f.number("id")?),
                    item: f.opt_number("item_id")?.map(ItemId),
                    last_activity: f.time("last_activity")?,
                })
            })
            .collect()
    }

    async fn delete_thread(&mut self, project: ProjectId, thread: ThreadId) -> StoreResult<u64> {
        let project = int(project.get())?;
        let thread = int(thread.get())?;
        for statement in [
            of_thread_messages!("reads"),
            of_thread_messages!("acks"),
            of_thread_messages!("wide_asks"),
            of_thread_messages!("grant_asks"),
            of_thread_messages!("raised_messages"),
            of_thread_messages!("escalations"),
        ] {
            self.run(sqlx::query(statement).bind(project).bind(thread))
                .await?;
        }
        self.run(
            sqlx::query(
                "DELETE FROM message_deliveries WHERE project_id = ?1 AND subject IN \
                 (SELECT CAST(id AS TEXT) FROM messages WHERE project_id = ?1 AND thread_id = ?2)",
            )
            .bind(project)
            .bind(thread),
        )
        .await?;
        for statement in [
            "DELETE FROM notification_sends WHERE project_id = ?1 AND notification_id IN \
             (SELECT id FROM notifications WHERE project_id = ?1 AND thread_id = ?2)",
            "DELETE FROM notifications WHERE project_id = ?1 AND thread_id = ?2",
        ] {
            self.run(sqlx::query(statement).bind(project).bind(thread))
                .await?;
        }
        let messages = self
            .run(
                sqlx::query("DELETE FROM messages WHERE project_id = ?1 AND thread_id = ?2")
                    .bind(project)
                    .bind(thread),
            )
            .await?;
        self.run(
            sqlx::query("DELETE FROM claim_threads WHERE project_id = ?1 AND thread_id = ?2")
                .bind(project)
                .bind(thread),
        )
        .await?;
        self.run(
            sqlx::query("DELETE FROM thread_recipients WHERE project_id = ?1 AND thread_id = ?2")
                .bind(project)
                .bind(thread),
        )
        .await?;
        self.run(
            sqlx::query("DELETE FROM threads WHERE project_id = ?1 AND id = ?2")
                .bind(project)
                .bind(thread),
        )
        .await?;
        Ok(messages)
    }

    async fn mark_read(
        &mut self,
        project: ProjectId,
        reader: MemberId,
        thread: ThreadId,
        at: OffsetDateTime,
    ) -> StoreResult<u64> {
        let statement = sqlx::query(
            "INSERT INTO reads (project_id, member_id, message_id, read_at) \
             SELECT m.project_id, ?2, m.id, ?4 FROM messages m \
             JOIN threads t ON t.project_id = m.project_id AND t.id = m.thread_id \
             WHERE m.project_id = ?1 AND m.thread_id = ?3 \
             AND COALESCE(m.author_id, t.author_id) IS NOT ?2 \
             ON CONFLICT (project_id, member_id, message_id) DO NOTHING",
        )
        .bind(int(project.get())?)
        .bind(int(reader.get())?)
        .bind(int(thread.get())?)
        .bind(nanos(at)?);
        self.run(statement).await
    }

    async fn mark_read_in(
        &mut self,
        project: ProjectId,
        reader: MemberId,
        threads: &BTreeSet<ThreadId>,
        written_by: WrittenBy,
        through: Option<MessageId>,
        at: OffsetDateTime,
    ) -> StoreResult<u64> {
        if threads.is_empty() {
            return Ok(0);
        }
        let wanted = threads
            .iter()
            .map(|thread| int(thread.get()))
            .collect::<StoreResult<Vec<i64>>>()?;
        let statement = sqlx::query(
            "INSERT INTO reads (project_id, member_id, message_id, read_at) \
             SELECT m.project_id, ?2, m.id, ?4 FROM messages m \
             JOIN threads t ON t.project_id = m.project_id AND t.id = m.thread_id \
             WHERE m.project_id = ?1 AND m.thread_id IN (SELECT value FROM json_each(?3)) \
             AND COALESCE(m.author_id, t.author_id) IS NOT ?2 \
             AND (?5 = 0 OR m.author_id IS NULL) \
             AND (?6 IS NULL OR m.id <= ?6) \
             ON CONFLICT (project_id, member_id, message_id) DO NOTHING",
        )
        .bind(int(project.get())?)
        .bind(int(reader.get())?)
        .bind(json(&wanted)?)
        .bind(nanos(at)?)
        .bind(written_by.dibs_only())
        .bind(through.map(|message| int(message.get())).transpose()?);
        self.run(statement).await
    }
}

#[async_trait]
impl AckRows for SqliteTx {
    async fn insert_ack(&mut self, project: ProjectId, record: &Ack) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO acks (project_id, message_id, member_id, at) VALUES (?1, ?2, ?3, ?4)",
        )
        .bind(int(project.get())?)
        .bind(int(record.message.get())?)
        .bind(int(record.member.get())?)
        .bind(nanos(record.at)?);
        self.run(statement).await?;
        Ok(())
    }

    async fn acks(&mut self, project: ProjectId, message: MessageId) -> StoreResult<Vec<Ack>> {
        let statement = sqlx::query(
            "SELECT message_id, member_id, at FROM acks \
             WHERE project_id = ?1 AND message_id = ?2 ORDER BY at, member_id",
        )
        .bind(int(project.get())?)
        .bind(int(message.get())?);
        self.all(statement).await?.iter().map(ack).collect()
    }

    async fn thread_acks(&mut self, project: ProjectId, thread: ThreadId) -> StoreResult<Vec<Ack>> {
        let statement = sqlx::query(
            "SELECT a.message_id, a.member_id, a.at FROM acks a \
             JOIN messages m ON m.project_id = a.project_id AND m.id = a.message_id \
             WHERE a.project_id = ?1 AND m.thread_id = ?2 \
             ORDER BY a.at, a.message_id, a.member_id",
        )
        .bind(int(project.get())?)
        .bind(int(thread.get())?);
        self.all(statement).await?.iter().map(ack).collect()
    }

    async fn ack_requests(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<MessageRecord>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            message_columns!(),
            " FROM messages m \
             JOIN threads t ON t.project_id = m.project_id AND t.id = m.thread_id \
             WHERE m.project_id = ?1 AND m.ack_required = 1 \
             AND COALESCE(m.author_id, t.author_id) IS NOT ?2 \
             AND NOT EXISTS (SELECT 1 FROM acks a WHERE a.project_id = m.project_id \
                 AND a.message_id = m.id AND a.member_id = ?2) \
             ORDER BY m.created_at DESC, m.id DESC"
        ))
        .bind(int(project.get())?)
        .bind(int(member.get())?);
        self.all(statement).await?.iter().map(message).collect()
    }

    async fn reads_of(
        &mut self,
        project: ProjectId,
        message: MessageId,
    ) -> StoreResult<Vec<ReadMark>> {
        let statement = sqlx::query(
            "SELECT member_id, read_at FROM reads \
             WHERE project_id = ?1 AND message_id = ?2 ORDER BY member_id",
        )
        .bind(int(project.get())?)
        .bind(int(message.get())?);
        self.all(statement)
            .await?
            .iter()
            .map(|row| {
                let f = Fields::of(row, "reads");
                Ok(ReadMark {
                    member: MemberId(f.number("member_id")?),
                    at: f.time("read_at")?,
                })
            })
            .collect()
    }
}
