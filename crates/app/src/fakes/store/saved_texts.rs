//! The texts members saved for themselves, of the in-memory store.

use std::collections::BTreeMap;

use async_trait::async_trait;

use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::saved_text::{SavedText, SavedWords, TextName};

use super::MemoryTx;
use crate::ports::{SavedTextRows, StoreResult};

/// The words of each text, by whose it is and its name.
pub(super) type SavedTextState = BTreeMap<(ProjectId, MemberId, TextName), SavedWords>;

#[async_trait]
impl SavedTextRows for MemoryTx {
    async fn saved_texts(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<SavedText>> {
        let texts = self.work.saved_texts.iter();
        Ok(texts
            .filter(|((of, by, _), _)| (*of, *by) == (project, member))
            .map(|((_, _, name), words)| SavedText {
                name: name.clone(),
                words: words.clone(),
            })
            .collect())
    }

    async fn save_text(
        &mut self,
        project: ProjectId,
        member: MemberId,
        text: &SavedText,
    ) -> StoreResult<()> {
        let key = (project, member, text.name.clone());
        self.work.saved_texts.insert(key, text.words.clone());
        Ok(())
    }

    async fn delete_saved_text(
        &mut self,
        project: ProjectId,
        member: MemberId,
        name: &TextName,
    ) -> StoreResult<()> {
        let key = (project, member, name.clone());
        self.work.saved_texts.remove(&key);
        Ok(())
    }

    async fn delete_saved_texts_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<()> {
        let texts = &mut self.work.saved_texts;
        texts.retain(|(of, by, _), _| (*of, *by) != (project, member));
        Ok(())
    }
}
