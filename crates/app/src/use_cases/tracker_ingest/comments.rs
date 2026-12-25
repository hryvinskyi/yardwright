//! The comments of one repository written since the last pass: each one on a known issue
//! becomes one note, by the member whose tracker login wrote it, or else by the reader, naming
//! the login. A comment on a pull request, and one yw posted itself, make none.

use async_trait::async_trait;

use yw_domain::ids::NoteId;
use yw_domain::tracker::{TrackerRepo, comment_note, written_by_yw};

use super::Ingest;
use super::cursor::{self, Cursor};
use crate::error::AppError;
use crate::ports::{Conditional, TrackedComment};
use crate::records::SourceKey;
use crate::use_cases::reader_pass::logins::Logins;
use crate::use_cases::reader_pass::{PassRun, PassStep, StepResult};
use crate::work::Work;

/// Reads one repository's comments.
pub(super) struct CommentsStep<'a> {
    ingest: &'a Ingest,
    repo: TrackerRepo,
}

impl<'a> CommentsStep<'a> {
    pub(super) const fn new(ingest: &'a Ingest, repo: TrackerRepo) -> Self {
        Self { ingest, repo }
    }

    /// Makes the note of `comment`, in its own transaction, unless one was made of it before.
    async fn apply(
        &self,
        run: &PassRun<'_>,
        logins: &Logins,
        comment: &TrackedComment,
    ) -> Result<(), AppError> {
        if comment.on_pull_request || written_by_yw(&comment.body) {
            return Ok(());
        }
        let Some(text) = comment_note(&comment.body) else {
            return Ok(());
        };
        let key = SourceKey::of_tracker_comment(comment.id);
        let ingest = self.ingest;
        let now = ingest.clock.now();
        let mut work = Work::begin_unattended(&*ingest.store, run.project).await?;
        if work.note_by_source_key(run.project, &key).await?.is_some() {
            return work.commit_quietly().await;
        }
        let reference = self.repo.issue(comment.number);
        let Some(record) = work.item_by_ref(run.project, &reference).await? else {
            return work.commit_quietly().await;
        };
        let writer = comment
            .author
            .as_ref()
            .and_then(|login| logins.member(login));
        let item = work.aggregate(record.id).await?;
        let id = NoteId(ingest.ids.next());
        let at = comment.created_at;
        let (note, events) = match writer {
            Some(member) => item.add_note(id, text, false, member, at),
            None => item.record_tracker_note(id, text, comment.author.clone(), run.reader.id, at),
        };
        work.insert_note(run.project, &note, Some(&key)).await?;
        for event in events {
            work.record(now, event).await?;
        }
        work.commit(&*ingest.notifier).await
    }
}

#[async_trait]
impl PassStep for CommentsStep<'_> {
    fn name(&self) -> String {
        format!("comments {}", self.repo)
    }

    /// The repository's issues: a comment on an issue that step has not read yet makes no note,
    /// so the comments are read only once the issues were.
    fn relies_on(&self) -> Option<String> {
        Some(super::issues::IssuesStep::new(self.ingest, self.repo.clone()).name())
    }

    async fn run(&self, run: &mut PassRun<'_>) -> StepResult {
        let name = self.name();
        let store = &*self.ingest.store;
        let last = match cursor::load(store, run.project, &name).await? {
            Some(last) => last,
            None => Cursor {
                since: cursor::first_pass(store, run).await? + cursor::OVERLAP,
                etag: None,
            },
        };
        let read = self
            .ingest
            .reads
            .comments(
                &run.token,
                &self.repo,
                last.read_from(cursor::OVERLAP),
                last.etag.as_ref(),
            )
            .await?;
        run.spent(read.allowance);
        let Conditional::Changed { value, etag } = read.value else {
            return Ok(());
        };
        let mut oldest_first: Vec<&TrackedComment> = value.iter().collect();
        oldest_first.sort_by_key(|comment| (comment.created_at, comment.id));
        let logins = {
            let mut look = self.ingest.store.read().await?;
            Logins::of(&look.members(run.project).await?)
        };
        for comment in oldest_first {
            self.apply(run, &logins, comment).await?;
        }
        let since = cursor::newest(value.iter().map(|comment| comment.updated_at), last.since);
        let mut work = Work::begin_unattended(store, run.project).await?;
        cursor::keep(
            &mut work,
            &name,
            &Cursor { since, etag },
            self.ingest.clock.now(),
        )
        .await?;
        work.commit_quietly().await?;
        Ok(())
    }
}
