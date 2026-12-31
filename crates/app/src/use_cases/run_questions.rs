//! The questions a member's runs are currently waiting on.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_domain::ids::{HoldId, ItemId, MemberId};
use yw_domain::item::{HoldKind, ItemError, Note, NoteFiles, NoteText};
use yw_domain::run::questions::Questions;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing};
use crate::ports::{Clock, Store};
use crate::records::{SourceKey, StoredNote};
use crate::run_note_text::answer_header;
use crate::use_cases::{AddNote, AddNoteInput, RunNote, RunNoteKind, RunQuestionHold};
use crate::work::Work;

mod channels;
mod replies;
mod sending;

pub use channels::QuestionChannel;
pub(crate) use replies::TelegramReply;

/// A question whose run still holds its item for the member's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunQuestion {
    pub(crate) hold: HoldId,
    /// The work item being held.
    pub item: ItemId,
    /// The run asking the question.
    pub run: String,
    /// The question's turn in that run.
    pub turn: u32,
    /// What the run asked.
    pub question: String,
    /// The response already recorded for the runner, if any.
    pub answer: Option<String>,
}

impl RunQuestion {
    /// What the agent asked, while it waits for an answer and offers some to choose from.
    pub fn to_choose_from(&self) -> Option<Questions> {
        if self.answer.is_some() {
            return None;
        }
        Questions::read(&self.question).filter(Questions::offer)
    }
}

/// What a member answers their run.
#[derive(Debug, Clone, Default)]
pub struct RunAnswer {
    /// The answers they took of those the agent offers, by the number of the question and of the
    /// answer, both counted from one.
    pub taken: BTreeMap<usize, usize>,
    /// Their own words.
    pub words: String,
}

impl From<String> for RunAnswer {
    fn from(words: String) -> Self {
        Self {
            words,
            ..Self::default()
        }
    }
}

impl RunAnswer {
    /// What it says to the questions that `asked` holds.
    fn said_to(self, asked: &str) -> Result<String, AppError> {
        match Questions::read(asked).filter(Questions::offer) {
            Some(asked) => asked
                .answered(&self.taken, &self.words)
                .ok_or(AppError::RunAnswerIncomplete),
            None if self.taken.is_empty() => Ok(self.words),
            None => Err(AppError::RunAnswerIncomplete),
        }
    }
}

/// Reads and answers the current questions of one member.
pub struct RunQuestions {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notes: AddNote,
    channels: channels::Channels,
}

impl RunQuestions {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notes: AddNote::new(deps),
            channels: channels::Channels::new(deps),
        }
    }

    /// Lists the member's active questions, most recent hold first.
    ///
    /// # Errors
    /// The caller is an integration or no longer a member, or the store failed.
    pub async fn list(&self, actor: &Actor) -> Result<Vec<RunQuestion>, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        Self::questions(&mut work, actor.member).await
    }

    /// The holds with which the runs of `members` wait for an answer, whoever reads them. An answered
    /// one stays among them until its run has read the answer and lifts it.
    ///
    /// # Errors
    /// The caller is no longer a member, or the store failed.
    pub async fn holds(
        &self,
        actor: &Actor,
        members: &BTreeSet<MemberId>,
    ) -> Result<BTreeSet<HoldId>, AppError> {
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let project = work.project_id();
        let mut found = BTreeSet::new();
        for member in members {
            let scope = SourceKey::run_question_member_scope(*member);
            let holds = work.keyed_holds_by_member(project, *member, &scope).await?;
            found.extend(holds.into_iter().map(|(_, hold, _)| hold.id));
        }
        Ok(found)
    }

    /// The questions the runs of `member` wait on, read inside `work`: an answered one stays among
    /// them until its run has read the answer.
    pub(super) async fn questions(
        work: &mut Work,
        member: MemberId,
    ) -> Result<Vec<RunQuestion>, AppError> {
        let project = work.project_id();
        let scope = SourceKey::run_question_member_scope(member);
        let holds = work.keyed_holds_by_member(project, member, &scope).await?;
        let mut notes = BTreeMap::new();
        let mut questions = Vec::new();
        for (item, hold, key) in holds {
            if !matches!(hold.kind, HoldKind::NeedsPerson(_)) {
                continue;
            }
            let Some(turn) = RunQuestionHold::from_source_key(&scope, item, &key) else {
                continue;
            };
            let stored = match notes.entry(item) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(work.private_notes_by_member(project, item, member).await?)
                }
            };
            if let Some(current) = current_question(&turn, member, item, stored)? {
                questions.push(RunQuestion {
                    hold: hold.id,
                    item,
                    question: question_text(&turn, current.question.text.as_str()).to_owned(),
                    answer: current
                        .answer
                        .map(|note| answer_text(&turn, note.text.as_str()).to_owned()),
                    run: turn.run,
                    turn: turn.turn,
                });
            }
        }
        Ok(questions)
    }

    /// Records a response in the same journaled note format the runner uses.
    ///
    /// # Errors
    /// The caller is an integration or no longer a member, the question is missing or stale, the
    /// response is invalid, leaves a question without an answer or differs from a response already
    /// accepted, or the store failed.
    pub async fn answer(
        &self,
        actor: &Actor,
        item: ItemId,
        turn: &RunQuestionHold,
        answer: RunAnswer,
    ) -> Result<(), AppError> {
        actor.require_person()?;
        let work = Work::begin_for(&*self.store, actor).await?;
        self.record(work, actor.member, item, turn, answer).await
    }

    async fn record(
        &self,
        mut work: Work,
        member: MemberId,
        item: ItemId,
        turn: &RunQuestionHold,
        answer: RunAnswer,
    ) -> Result<(), AppError> {
        let now = self.clock.now();
        let project = work.project_id();
        let key = SourceKey::for_run_question(member, item, &turn.run, turn.turn);
        if !matches!(work.hold_by_source_key(project, &key).await?,
            Some((stored, hold)) if stored == item && hold.set_by == member
                && matches!(hold.kind, HoldKind::NeedsPerson(_)))
        {
            return Err(AppError::NotFound(Missing::RunQuestion));
        }
        let stored = work.private_notes_by_member(project, item, member).await?;
        let current = current_question(turn, member, item, &stored)?
            .ok_or(AppError::NotFound(Missing::RunQuestion))?;
        let answer = answer.said_to(question_text(turn, current.question.text.as_str()))?;
        let normalized = answer.replace("\r\n", "\n");
        let typed = normalized.trim();
        if typed.is_empty() {
            return Err(ItemError::Note.into());
        }
        let text = NoteText::parse(&format!("{}{typed}", answer_header(&turn.run)))?;
        if let Some(saved) = current.answer {
            return if saved.text == text {
                Ok(())
            } else {
                Err(AppError::RunNoteChanged)
            };
        }
        let key = note(turn, RunNoteKind::Answer)?
            .source_key(member, item)
            .map_err(|_| AppError::Forbidden)?;
        let aggregate = work.aggregate(item).await?;
        self.notes
            .insert(
                member,
                work,
                &aggregate,
                AddNoteInput {
                    item,
                    text,
                    publish: false,
                    source_key: Some(key),
                    files: NoteFiles::default(),
                },
                now,
            )
            .await?;
        Ok(())
    }
}

struct CurrentQuestion<'a> {
    question: &'a Note,
    answer: Option<&'a Note>,
}

fn note(turn: &RunQuestionHold, kind: RunNoteKind) -> Result<RunNote, AppError> {
    RunNote::parse(&turn.run, turn.turn, kind).map_err(|_| AppError::Forbidden)
}

fn current_question<'a>(
    turn: &RunQuestionHold,
    member: MemberId,
    item: ItemId,
    notes: &'a [StoredNote],
) -> Result<Option<CurrentQuestion<'a>>, AppError> {
    let identity = note(turn, RunNoteKind::Question)?;
    let scope = identity.source_scope(member, item);
    let mut question = None;
    let mut answer = None;
    for entry in notes {
        let Some((number, kind)) = entry
            .source_key
            .as_ref()
            .and_then(|key| key.as_str().strip_prefix(&scope))
            .and_then(super::add_note::key_turn)
        else {
            continue;
        };
        if number > turn.turn && kind == "question" {
            return Ok(None);
        }
        if number == turn.turn {
            match kind {
                "question" => question = Some(&entry.note),
                "answer" => answer = Some(&entry.note),
                _ => {}
            }
        }
    }
    Ok(question.map(|question| CurrentQuestion { question, answer }))
}

fn question_text<'a>(turn: &RunQuestionHold, text: &'a str) -> &'a str {
    match Questions::asked(&turn.run, text) {
        Some((asked, number)) if number.is_none_or(|number| number == turn.turn) => {
            asked.trim_end()
        }
        _ => text,
    }
}

fn answer_text<'a>(turn: &RunQuestionHold, text: &'a str) -> &'a str {
    text.strip_prefix(&answer_header(&turn.run)).unwrap_or(text)
}
