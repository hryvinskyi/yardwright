//! The similar items of an item or of a text, from the store's index.

use std::collections::BTreeSet;
use std::sync::Arc;

use async_trait::async_trait;

use yw_app::ports::{
    IndexedText, ItemScope, ItemSimilarity, Meaning, SimilarItem, SimilarTo, SimilarityError,
    Store, TextRole,
};
use yw_domain::ids::{ItemId, ProjectId};
use yw_domain::item::LinkKind;

use crate::ranking::{Probe, embed_probe, rank_similar};
use crate::text::meaning_text;

/// The most similar items an answer holds.
pub const MOST_SIMILAR: usize = 5;

/// Similar items of an item's title and the start of its summary, or of a text: with a model, the
/// items close in meaning, ordered by meaning and words together; without one, or for a probe the
/// model could not place, the items holding half its words. An item that only shares a word or two
/// is not similar. An item is compared by the vector the index stores of it, so asking for its
/// similar items embeds nothing; a text is embedded first.
pub struct StoredSimilarity {
    store: Arc<dyn Store>,
    meaning: Meaning,
}

impl StoredSimilarity {
    /// The similar items over `store`, matching by meaning as `meaning` says.
    pub fn new(store: Arc<dyn Store>, meaning: Meaning) -> Self {
        Self { store, meaning }
    }

    async fn similar_to_text(
        &self,
        project: ProjectId,
        text: &str,
        scope: ItemScope,
    ) -> Result<Vec<(ItemId, f64)>, SimilarityError> {
        let vector = embed_probe(&self.meaning, text, TextRole::Document).await;
        let mut tx = self.store.read().await?;
        let probe = Probe {
            phrase: text,
            vector: vector.as_ref().map(|(model, vector)| (model, vector)),
        };
        Ok(rank_similar(&mut *tx, project, &probe, scope, &BTreeSet::new()).await?)
    }

    async fn similar_to_item(
        &self,
        project: ProjectId,
        item: ItemId,
        scope: ItemScope,
    ) -> Result<Vec<(ItemId, f64)>, SimilarityError> {
        let mut tx = self.store.read().await?;
        let Some(state) = tx.item_state(project, item).await? else {
            return Ok(Vec::new());
        };
        let phrase = meaning_text(&IndexedText {
            title: state.title.as_str().to_owned(),
            summary: state.summary.as_str().to_owned(),
            notes: String::new(),
        });
        let model = self.meaning.model();
        let vector = match &model {
            Some(model) => tx.item_vector(project, item, model).await?,
            None => None,
        };
        let mut excluded = BTreeSet::from([item]);
        for link in tx.links_of(project, item).await? {
            if link.kind == LinkKind::Differs {
                excluded.insert(if link.from == item {
                    link.to
                } else {
                    link.from
                });
            }
        }
        let probe = Probe {
            phrase: &phrase,
            vector: model.as_ref().zip(vector.as_ref()),
        };
        Ok(rank_similar(&mut *tx, project, &probe, scope, &excluded).await?)
    }
}

#[async_trait]
impl ItemSimilarity for StoredSimilarity {
    async fn similar(
        &self,
        project: ProjectId,
        to: &SimilarTo,
        scope: ItemScope,
        limit: usize,
    ) -> Result<Vec<SimilarItem>, SimilarityError> {
        let ranked = match to {
            SimilarTo::Item(item) => self.similar_to_item(project, *item, scope).await?,
            SimilarTo::Text(text) => self.similar_to_text(project, text, scope).await?,
        };
        Ok(ranked
            .into_iter()
            .take(limit.min(MOST_SIMILAR))
            .map(|(item, score)| SimilarItem { item, score })
            .collect())
    }
}
