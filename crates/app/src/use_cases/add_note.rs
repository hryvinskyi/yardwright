//! A member writing a note on an item.

use std::sync::Arc;

use thiserror::Error;
use yw_domain::ids::{ItemId, MemberId, NoteId};
use yw_domain::item::{Item, Note, NoteText};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, EventNotifier, IdGen, Store};
use crate::records::{SourceKey, StoredNote};
use crate::source_key::SourceKeyError;
use crate::work::Work;

#[cfg(test)]
#[path = "run_note_tests.rs"]
mod run_note_tests;

const RUN_NOTE_PREFIX: &str = "run-note:";

/// The role of a note in one question turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunNoteKind {
    /// What the run asked.
    Question,
    /// The member's response.
    Answer,
}

/// Identifies one note in a run's question turn.
pub struct RunNote {
    run: String,
    turn: u32,
    kind: RunNoteKind,
}

/// The run or turn does not identify a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a run note requires a run key and a positive turn number")]
pub struct InvalidRunNote;

impl RunNote {
    /// Parses the run key and requires a positive turn.
    ///
    /// # Errors
    /// An invalid run key or a turn of zero.
    pub fn parse(run: &str, turn: u32, kind: RunNoteKind) -> Result<Self, InvalidRunNote> {
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
        if turn == 0
            || run.len() > 32
            || !run.starts_with(plain)
            || !run.chars().all(|c| plain(c) || c == '-')
        {
            return Err(InvalidRunNote);
        }
        Ok(Self {
            run: run.to_owned(),
            turn,
            kind,
        })
    }

    pub(super) fn source_key(
        &self,
        member: MemberId,
        item: ItemId,
    ) -> Result<SourceKey, SourceKeyError> {
        let kind = match self.kind {
            RunNoteKind::Question => "question",
            RunNoteKind::Answer => "answer",
        };
        let scope = self.source_scope(member, item);
        SourceKey::parse(&format!("{scope}{}:{kind}", self.turn))
    }

    pub(super) fn source_scope(&self, member: MemberId, item: ItemId) -> String {
        format!("{RUN_NOTE_PREFIX}{member}:{item}:{}:", self.run)
    }

    /// Accepts the same text and a question's earlier spelling without its turn number.
    pub fn matches_text(&self, requested: &str, recorded: &str) -> bool {
        requested == recorded
            || (self.kind == RunNoteKind::Question
                && requested
                    .strip_prefix(recorded)
                    .is_some_and(|suffix| suffix == format!("\n\nQuestion turn {}.", self.turn))
                && self.matches_legacy_question(recorded))
    }

    fn matches_legacy_question(&self, text: &str) -> bool {
        text.strip_prefix("Run ")
            .and_then(|text| text.strip_prefix(&self.run))
            .and_then(|text| text.strip_prefix(" asks:\n"))
            .and_then(|body| body.rsplit_once("\nAnswer with: yw run answer "))
            .and_then(|(_, instruction)| instruction.strip_prefix(&self.run))
            == Some(" \"<your answer>\"")
    }

    fn legacy_note<'a>(
        &self,
        notes: &'a [StoredNote],
        member: MemberId,
        item: ItemId,
    ) -> Option<&'a Note> {
        let scope = self.source_scope(member, item);
        let answer_header = format!("Answer to run {}:\n", self.run);
        let mut current = 0_u32;
        let mut answered = false;
        let mut candidate = None;
        for StoredNote { note, source_key } in notes {
            let text = note.text.as_str();
            if let Some(key) = source_key {
                let Some((turn, kind)) = key.as_str().strip_prefix(&scope).and_then(key_turn)
                else {
                    continue;
                };
                if kind == "question" && turn > current {
                    current = turn;
                    answered = false;
                } else if kind == "answer" && turn == current {
                    answered = true;
                }
            } else if self.matches_legacy_question(text) {
                // Older clients left the turn out of the text. Repeated questions before an
                // answer belong to the same turn.
                if current == 0 || answered {
                    current = current.saturating_add(1);
                    answered = false;
                }
                if current == self.turn && self.kind == RunNoteKind::Question {
                    candidate = Some(note);
                }
            } else if current > 0 && text.starts_with(&answer_header) {
                answered = true;
                if current == self.turn && self.kind == RunNoteKind::Answer {
                    candidate = Some(note);
                }
            }
            if current > self.turn {
                break;
            }
        }
        candidate
    }
}

pub(super) fn key_turn(suffix: &str) -> Option<(u32, &str)> {
    let (turn, kind) = suffix.split_once(':')?;
    Some((turn.parse().ok()?, kind))
}

/// The note a member writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddNoteInput {
    /// The item.
    pub item: ItemId,
    /// What it says.
    pub text: NoteText,
    /// Whether it is also posted on the item's issue in the tracker.
    pub publish: bool,
    /// The key of a scripted note, so that sending it again answers the note it made; admins
    /// only.
    pub source_key: Option<SourceKey>,
}

/// The note stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteMade {
    /// The note.
    pub note: Note,
    /// Whether the note was already stored.
    pub existing: bool,
}

/// Writes a note on an item. A note sent with a key the project already stores answers that
/// note and changes nothing.
pub struct AddNote {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
}

impl AddNote {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Writes the note.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration, or for a key given by a member who is not an
    /// admin or uses the reserved run-note prefix. [`AppError::NotFound`] for an unknown item.
    /// [`AppError::Store`] when the store fails.
    pub async fn execute(&self, actor: &Actor, input: AddNoteInput) -> Result<NoteMade, AppError> {
        actor.require_person()?;
        if let Some(key) = &input.source_key {
            actor.require_admin()?;
            if key.as_str().starts_with(RUN_NOTE_PREFIX) {
                return Err(AppError::Forbidden);
            }
        }
        self.write(actor, input, None).await
    }

    /// Adds an unpublished run note or finds its prior write in the same transaction.
    ///
    /// # Errors
    /// A role, item, or store error, or incompatible publication or source-key options.
    pub async fn execute_run_turn(
        &self,
        actor: &Actor,
        mut input: AddNoteInput,
        turn: &RunNote,
    ) -> Result<NoteMade, AppError> {
        actor.require_person()?;
        if input.publish || input.source_key.is_some() {
            return Err(AppError::Forbidden);
        }
        input.source_key = Some(
            turn.source_key(actor.member, input.item)
                .map_err(|_| AppError::Forbidden)?,
        );
        self.write(actor, input, Some(turn)).await
    }

    async fn write(
        &self,
        actor: &Actor,
        input: AddNoteInput,
        turn: Option<&RunNote>,
    ) -> Result<NoteMade, AppError> {
        let now = self.clock.now();
        let project = actor.project;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        if let Some(key) = &input.source_key
            && let Some(note) = work.note_by_source_key(project, key).await?
        {
            if turn.is_some()
                && (note.by != actor.member || note.item != input.item || note.publish)
            {
                return Err(AppError::Forbidden);
            }
            return Ok(NoteMade {
                note,
                existing: true,
            });
        }
        let item = work.aggregate(input.item).await?;
        if let Some(turn) = turn
            && let Some(key) = &input.source_key
        {
            let notes = work
                .private_notes_by_member(project, input.item, actor.member)
                .await?;
            if let Some(note) = turn.legacy_note(&notes, actor.member, input.item) {
                work.bind_note_source_key(project, note.id, key).await?;
                work.commit_quietly().await?;
                return Ok(NoteMade {
                    note: note.clone(),
                    existing: true,
                });
            }
        }
        self.insert(actor.member, work, &item, input, now).await
    }

    pub(super) async fn insert(
        &self,
        member: MemberId,
        mut work: Work,
        item: &Item,
        input: AddNoteInput,
        now: time::OffsetDateTime,
    ) -> Result<NoteMade, AppError> {
        let project = work.project_id();
        let id = NoteId(self.ids.next());
        let (note, events) = item.add_note(id, input.text, input.publish, member, now);
        work.insert_note(project, &note, input.source_key.as_ref())
            .await?;
        for event in events {
            work.record(now, event).await?;
        }
        work.commit(&*self.notifier).await?;
        Ok(NoteMade {
            note,
            existing: false,
        })
    }
}
