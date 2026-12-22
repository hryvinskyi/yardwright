//! Identity and recovery for the needs-person hold of a run question.

use yw_domain::ids::ItemId;
use yw_domain::item::{Hold, HoldKind, HoldText};

use crate::actor::Actor;
use crate::error::AppError;
use crate::ports::StoreError;
use crate::records::SourceKey;
use crate::use_cases::{InvalidRunNote, RunNote, RunNoteKind};
use crate::work::Work;

use super::{HoldAsk, HoldItemInput};

/// Identifies a run's question turn.
pub struct RunQuestionHold {
    pub(in crate::use_cases) run: String,
    pub(in crate::use_cases) turn: u32,
}

impl RunQuestionHold {
    /// Parses the run key and requires a positive turn.
    ///
    /// # Errors
    /// [`InvalidRunNote`] when the run or turn is invalid.
    pub fn parse(run: &str, turn: u32) -> Result<Self, InvalidRunNote> {
        RunNote::parse(run, turn, RunNoteKind::Question)?;
        Ok(Self {
            run: run.to_owned(),
            turn,
        })
    }

    pub(in crate::use_cases) fn from_source_key(
        scope: &str,
        item: ItemId,
        key: &str,
    ) -> Option<Self> {
        let (stored_item, rest) = key.strip_prefix(scope)?.split_once(':')?;
        let (run, turn) = rest.split_once(':')?;
        if stored_item.parse::<u64>().ok()? != item.get() {
            return None;
        }
        Self::parse(run, turn.parse().ok()?).ok()
    }

    pub(in crate::use_cases) fn key(&self, actor: &Actor, item: ItemId) -> SourceKey {
        SourceKey::for_run_question(actor.member, item, &self.run, self.turn)
    }

    pub(super) fn input(&self, actor: &Actor, item: ItemId) -> Result<HoldItemInput, AppError> {
        Ok(HoldItemInput {
            item,
            wait: HoldAsk::NeedsPerson,
            text: HoldText::parse(&self.text())?,
            source_key: Some(self.key(actor, item)),
        })
    }

    fn legacy_text(&self) -> String {
        format!(
            "Run {} waits for the answers to its questions in a note",
            self.run
        )
    }

    fn text(&self) -> String {
        format!("{} (turn {})", self.legacy_text(), self.turn)
    }

    /// Finds the current hold and whether it still needs its key saved.
    pub(super) async fn find(
        &self,
        work: &mut Work,
        actor: &Actor,
        item: ItemId,
        key: &SourceKey,
    ) -> Result<Option<(Hold, bool)>, AppError> {
        if let Some((stored_item, hold)) = work.hold_by_source_key(actor.project, key).await? {
            if stored_item != item
                || hold.set_by != actor.member
                || !matches!(hold.kind, HoldKind::NeedsPerson(_))
            {
                return Err(AppError::Forbidden);
            }
            return Ok(Some((hold, false)));
        }
        let text = self.text();
        let legacy = self.legacy_text();
        let candidates = work
            .unkeyed_holds_by_member(actor.project, item, actor.member)
            .await?;
        let mut matching = candidates.into_iter().filter(|hold| {
            matches!(hold.kind, HoldKind::NeedsPerson(_))
                && (hold.text.as_str() == text || (self.turn == 1 && hold.text.as_str() == legacy))
        });
        let found = matching.next();
        if matching.next().is_some() {
            return Err(StoreError::Corrupt {
                what: "the run question has multiple legacy holds".to_owned(),
            }
            .into());
        }
        Ok(found.map(|hold| (hold, true)))
    }
}
