//! The rankings a search and the similar items make: the text list and the meaning list of one
//! project, read in one transaction and fused.

use std::collections::BTreeSet;

use yw_app::ports::{ItemScope, Meaning, ModelId, StoreResult, TextRole, Tx, Vector};
use yw_app::ranking::{Close, fuse};
use yw_domain::ids::{ItemId, ProjectId};

use crate::text::{meaning_text, shares_enough_words};

/// How many items each list holds at most before the two are fused.
const CANDIDATES: usize = 50;

/// What a ranking compares the items with: the words of a phrase, and the vector of it a model
/// made, when matching by meaning is on.
pub(crate) struct Probe<'a> {
    /// The phrase.
    pub(crate) phrase: &'a str,
    /// The vector, with the model that made it.
    pub(crate) vector: Option<(&'a ModelId, &'a Vector)>,
}

/// The items of the project in `scope`, other than those `excluded`, ranked by the fused text and
/// meaning lists, best first, each with its score.
pub(crate) async fn rank(
    tx: &mut dyn Tx,
    project: ProjectId,
    probe: &Probe<'_>,
    scope: ItemScope,
    excluded: &BTreeSet<ItemId>,
) -> StoreResult<Vec<(ItemId, f64)>> {
    let keep = |item: &ItemId| !excluded.contains(item);
    let text: Vec<ItemId> = tx
        .text_hits(project, probe.phrase, scope, CANDIDATES + excluded.len())
        .await?
        .into_iter()
        .filter(keep)
        .take(CANDIDATES)
        .collect();
    let meaning: Vec<ItemId> = match probe.vector {
        Some((model, vector)) => {
            let rows = tx.item_vectors(project, model, scope).await?;
            meaning_list(vector, &rows)
                .into_iter()
                .filter(keep)
                .take(CANDIDATES)
                .collect()
        }
        None => Vec::new(),
    };
    Ok(fuse(&[&text, &meaning]))
}

/// The items of the project in `scope`, other than those `excluded`, that are similar to the probe,
/// best first, each with its score. Sharing a word is not enough. With the probe's vector, an item
/// is similar only when its vector is close ([`MIN_COSINE`](yw_app::ranking::MIN_COSINE)); the text
/// list then only orders those items, and adds none. Without one, an item is similar when its title
/// and the start of its summary hold half the probe's words ([`shares_enough_words`]).
pub(crate) async fn rank_similar(
    tx: &mut dyn Tx,
    project: ProjectId,
    probe: &Probe<'_>,
    scope: ItemScope,
    excluded: &BTreeSet<ItemId>,
) -> StoreResult<Vec<(ItemId, f64)>> {
    let keep = |item: &ItemId| !excluded.contains(item);
    let text_hits: Vec<ItemId> = tx
        .text_hits(project, probe.phrase, scope, CANDIDATES + excluded.len())
        .await?
        .into_iter()
        .filter(keep)
        .collect();
    if let Some((model, vector)) = probe.vector {
        let rows = tx.item_vectors(project, model, scope).await?;
        let meaning: Vec<ItemId> = meaning_list(vector, &rows)
            .into_iter()
            .filter(keep)
            .take(CANDIDATES)
            .collect();
        let close: BTreeSet<ItemId> = meaning.iter().copied().collect();
        let text: Vec<ItemId> = text_hits
            .into_iter()
            .filter(|item| close.contains(item))
            .collect();
        return Ok(fuse(&[&text, &meaning]));
    }
    let mut text = Vec::new();
    for item in text_hits {
        if text.len() == CANDIDATES {
            break;
        }
        let Some(indexed) = tx.indexed_text(project, item).await? else {
            continue;
        };
        if shares_enough_words(probe.phrase, &meaning_text(&indexed)) {
            text.push(item);
        }
    }
    Ok(fuse(&[&text]))
}

/// The items whose vectors lie close to `query`, closest first.
fn meaning_list(query: &Vector, rows: &[(ItemId, Vector)]) -> Vec<ItemId> {
    let mut close = Close::to(query);
    for (item, vector) in rows {
        close.compare(*item, vector.values());
    }
    close.ranked()
}

/// The vector `meaning`'s model makes of `text`, with the model, before any transaction opens;
/// `None` when matching by meaning is off, when the text is blank, or when the model fails, which is
/// logged: the ranking then goes by the words alone.
pub(crate) async fn embed_probe(
    meaning: &Meaning,
    text: &str,
    role: TextRole,
) -> Option<(ModelId, Vector)> {
    let embedder = meaning.embedder()?;
    if text.trim().is_empty() {
        return None;
    }
    let model = embedder.model();
    match embedder.embed(&[text.to_owned()], role).await {
        Ok(vectors) => vectors.into_iter().next().map(|vector| (model, vector)),
        Err(error) => {
            tracing::warn!(model = %model, error = %error, cause = ?error, "a text could not be embedded; it is matched by its words alone");
            None
        }
    }
}
