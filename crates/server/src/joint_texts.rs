//! The joint texts of documents, put together by the rules of Yjs.

use rand::Rng;

use yw_app::ports::{
    JointLook, JointText as Gathered, JointTexts, JointTurn, StoreError, StoreResult,
};
use yw_joint_text::{Damaged, JointText, Known, Writer};

/// Puts them together with [`JointText`].
#[derive(Debug, Default, Clone, Copy)]
pub struct YjsTexts;

impl YjsTexts {
    fn writer(self) -> Writer {
        Writer::of(self.number())
    }
}

impl JointTexts for YjsTexts {
    fn number(&self) -> u64 {
        Writer::of(rand::rng().next_u64()).number()
    }

    fn begin(&self, text: &str, writer: u64) -> StoreResult<Vec<u8>> {
        let begun = JointText::begun(text, Writer::of(writer)).map_err(corrupt)?;
        begun.state().map_err(corrupt)
    }

    fn turn_into(&self, state: &[u8], text: &str, writer: u64) -> StoreResult<Option<JointTurn>> {
        let joint = JointText::kept(state, [], Writer::of(writer)).map_err(corrupt)?;
        if joint.turn_into(text).map_err(corrupt)?.is_none() {
            return Ok(None);
        }
        Ok(Some(JointTurn {
            state: joint.state().map_err(corrupt)?,
            has_written: joint.known().map_err(corrupt)?.has(Writer::of(writer)),
        }))
    }

    fn gather(&self, state: &[u8], edits: &[&[u8]]) -> StoreResult<Gathered> {
        let edits = edits.iter().copied();
        let joint = JointText::kept(state, edits, self.writer()).map_err(corrupt)?;
        Ok(Gathered {
            text: joint.text().map_err(corrupt)?,
            state: joint.state().map_err(corrupt)?,
        })
    }

    fn look(
        &self,
        state: &[u8],
        edits: &[&[u8]],
        known: &[u8],
        writer: u64,
    ) -> StoreResult<JointLook> {
        let edits = edits.iter().copied();
        let joint = JointText::kept(state, edits, self.writer()).map_err(corrupt)?;
        let has = joint.known().map_err(corrupt)?;
        Ok(JointLook {
            text: joint.text().map_err(corrupt)?,
            has_writer: has.has(Writer::of(writer)),
            has_all: Known::read(known).is_ok_and(|known| has.covers(&known)),
        })
    }
}

fn corrupt(damaged: Damaged) -> StoreError {
    StoreError::Corrupt {
        what: format!("a document that is written live: {damaged}"),
    }
}
