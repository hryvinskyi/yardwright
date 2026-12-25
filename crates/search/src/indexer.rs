//! The indexer: keeps the store's index of every item's text and vector up to date.
//!
//! A pass reads, for each project, the events appended since the last pass and indexes every item
//! they name, then every item the index holds no text of, or no vector of the model's version: the
//! items created before the index existed, those whose events the log no longer holds, and all of
//! them once the model changes. An item's vector is made again only when its title or its summary
//! changed; a note changes its text alone. Items are indexed in batches of [`EMBED_BATCH`]: the
//! batch is read, then embedded with no transaction open, then written in one short unit of work
//! that also moves the project's cursor once the batch is the last of what the events named.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_app::ports::{EmbedError, IndexedText, Meaning, ModelId, Store, TextRole, Vector};
use yw_domain::ids::{EventId, ItemId, ProjectId};

use crate::error::SearchError;
use crate::text::{indexed_text, meaning_text};

/// How many items one batch indexes, and the model embeds at once.
pub const EMBED_BATCH: usize = 32;

/// How many events one read of a project's log takes.
const EVENT_PAGE: usize = 500;

/// What a pass did.
#[derive(Debug, Default)]
pub struct IndexReport {
    /// How many projects it went through.
    pub projects: usize,
    /// How many items' texts it stored.
    pub indexed: usize,
    /// How many items' vectors it made.
    pub embedded: usize,
    /// The projects it could not finish, and why; the next pass takes them up again.
    pub failed: Vec<(ProjectId, SearchError)>,
}

/// What a batch did.
#[derive(Debug, Default, Clone, Copy)]
struct Counts {
    indexed: usize,
    embedded: usize,
}

impl std::ops::AddAssign for Counts {
    fn add_assign(&mut self, other: Self) {
        self.indexed += other.indexed;
        self.embedded += other.embedded;
    }
}

/// What a batch does to one item.
struct Plan {
    item: ItemId,
    text: IndexedText,
    write_text: bool,
    embed: bool,
    drop_vector: bool,
}

/// Keeps the index of every project served here up to date.
pub struct Indexer {
    store: Arc<dyn Store>,
    meaning: Meaning,
}

impl Indexer {
    /// The indexer over `store`, making vectors as `meaning` says.
    pub fn new(store: Arc<dyn Store>, meaning: Meaning) -> Self {
        Self { store, meaning }
    }

    /// The model it makes vectors with, `None` when matching by meaning is off.
    pub fn model(&self) -> Option<ModelId> {
        self.meaning.model()
    }

    /// Indexes what changed in every project served here since the last pass. A project that fails
    /// is reported and the others are indexed.
    ///
    /// # Errors
    /// [`SearchError::Store`] when the projects cannot be listed.
    pub async fn execute(&self) -> Result<IndexReport, SearchError> {
        let projects = {
            let mut tx = self.store.read().await?;
            tx.live_project_ids().await?
        };
        let model = self.meaning.model();
        let mut report = IndexReport {
            projects: projects.len(),
            ..IndexReport::default()
        };
        for project in projects {
            let mut counts = Counts::default();
            let done = self
                .index_project(project, model.as_ref(), &mut counts)
                .await;
            report.indexed += counts.indexed;
            report.embedded += counts.embedded;
            if let Err(error) = done {
                report.failed.push((project, error));
            }
        }
        Ok(report)
    }

    async fn index_project(
        &self,
        project: ProjectId,
        model: Option<&ModelId>,
        counts: &mut Counts,
    ) -> Result<(), SearchError> {
        loop {
            let events = {
                let mut tx = self.store.read().await?;
                let cursor = tx.index_cursor(project).await?;
                tx.events_after(project, cursor, EVENT_PAGE).await?
            };
            let Some(last) = events.last().map(|event| event.id) else {
                break;
            };
            let named: BTreeSet<ItemId> =
                events.iter().flat_map(|event| event.kind.items()).collect();
            let named: Vec<ItemId> = named.into_iter().collect();
            let batches: Vec<&[ItemId]> = named.chunks(EMBED_BATCH).collect();
            if batches.is_empty() {
                self.index_batch(project, model, &[], Some(last), counts)
                    .await?;
            }
            for (place, batch) in batches.iter().enumerate() {
                let cursor = (place + 1 == batches.len()).then_some(last);
                self.index_batch(project, model, batch, cursor, counts)
                    .await?;
            }
            if events.len() < EVENT_PAGE {
                break;
            }
        }
        let mut previous = Vec::new();
        loop {
            let unindexed = {
                let mut tx = self.store.read().await?;
                tx.unindexed_items(project, model, EMBED_BATCH).await?
            };
            if unindexed.is_empty() || unindexed == previous {
                break;
            }
            self.index_batch(project, model, &unindexed, None, counts)
                .await?;
            previous = unindexed;
        }
        Ok(())
    }

    /// Indexes one batch of items and, when given, moves the project's cursor in the same unit of
    /// work. When the model fails, the texts are still stored and the vectors of the items that
    /// wanted one are removed, so the next pass embeds them again; the failure is then answered.
    async fn index_batch(
        &self,
        project: ProjectId,
        model: Option<&ModelId>,
        items: &[ItemId],
        cursor: Option<EventId>,
        counts: &mut Counts,
    ) -> Result<(), SearchError> {
        let plans = self.plan(project, model, items).await?;
        let embedded = self.embed(&plans).await;
        let mut tx = self.store.begin().await?;
        let mut vectors = match &embedded {
            Ok(vectors) => vectors.iter(),
            Err(_) => [].iter(),
        };
        for plan in &plans {
            if plan.write_text {
                tx.put_indexed_text(project, plan.item, &plan.text).await?;
                counts.indexed += 1;
            }
            if plan.drop_vector {
                tx.delete_item_vector(project, plan.item).await?;
            }
            if plan.embed {
                match (model, vectors.next()) {
                    (Some(model), Some(vector)) => {
                        tx.put_item_vector(project, plan.item, model, vector)
                            .await?;
                        counts.embedded += 1;
                    }
                    _ => tx.delete_item_vector(project, plan.item).await?,
                }
            }
        }
        if let Some(cursor) = cursor {
            tx.set_index_cursor(project, cursor).await?;
        }
        tx.commit().await?;
        embedded.map(|_| ()).map_err(SearchError::Embed)
    }

    /// What indexing each item of the batch takes, read in one transaction.
    async fn plan(
        &self,
        project: ProjectId,
        model: Option<&ModelId>,
        items: &[ItemId],
    ) -> Result<Vec<Plan>, SearchError> {
        let mut tx = self.store.read().await?;
        let mut plans = Vec::with_capacity(items.len());
        for &item in items {
            let Some(state) = tx.item_state(project, item).await? else {
                continue;
            };
            let notes = tx.notes_of(project, item).await?;
            let text = indexed_text(
                state.title.as_str(),
                state.summary.as_str(),
                notes.iter().map(|stored| stored.note.text.as_str()),
            );
            let stored = tx.indexed_text(project, item).await?;
            let meaning_changed = stored
                .as_ref()
                .is_none_or(|stored| stored.title != text.title || stored.summary != text.summary);
            let has_vector = match model {
                Some(model) => tx.item_vector(project, item, model).await?.is_some(),
                None => false,
            };
            plans.push(Plan {
                item,
                write_text: stored.as_ref() != Some(&text),
                embed: model.is_some() && (meaning_changed || !has_vector),
                drop_vector: model.is_none() && meaning_changed,
                text,
            });
        }
        Ok(plans)
    }

    /// The vectors of the items of the batch that want one, in the batch's order.
    async fn embed(&self, plans: &[Plan]) -> Result<Vec<Vector>, EmbedError> {
        let texts: Vec<String> = plans
            .iter()
            .filter(|plan| plan.embed)
            .map(|plan| meaning_text(&plan.text))
            .collect();
        let Some(embedder) = self.meaning.embedder() else {
            return Ok(Vec::new());
        };
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let vectors = embedder.embed(&texts, TextRole::Document).await?;
        if vectors.len() == texts.len() {
            Ok(vectors)
        } else {
            Err(EmbedError::Count {
                asked: texts.len(),
                answered: vectors.len(),
            })
        }
    }
}
