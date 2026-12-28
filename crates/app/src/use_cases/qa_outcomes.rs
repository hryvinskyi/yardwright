//! What the last check of items' work came to, as people read it: with who told it, whether it still
//! speaks of the work as it stands, and the hold it left for a person.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_domain::handle::Handle;
use yw_domain::ids::ItemId;
use yw_domain::item::{Hold, PullHead, QaOutcome, QaStanding};
use yw_domain::tracker::{IssueNumber, TrackerRepo};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::named::Names;
use crate::ports::Store;
use crate::records::KeptQa;
use crate::use_cases::common::tracked_pull;
use crate::work::Work;

/// The outcome an item keeps, with what is known of it now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedQaOutcome {
    /// The outcome.
    pub outcome: QaOutcome,
    /// The handle of who told it.
    pub by: Handle,
    /// Whether it speaks of the work as it stands.
    pub standing: QaStanding,
    /// The hold it put on the item for a person, while it stands.
    pub waits: Option<Hold>,
}

/// Reads the outcomes of items of the caller's project, in one reading whatever their number.
pub struct QaOutcomes {
    store: Arc<dyn Store>,
}

impl QaOutcomes {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
        }
    }

    /// The outcome of each of `items` that was checked.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub async fn on_items(
        &self,
        actor: &Actor,
        items: &BTreeSet<ItemId>,
    ) -> Result<BTreeMap<ItemId, NamedQaOutcome>, AppError> {
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        outcomes_on(&mut work, items).await
    }
}

/// The outcome of each of `items` that was checked, read inside the work unit. The number of
/// readings does not grow with the number of items.
pub(super) async fn outcomes_on(
    work: &mut Work,
    items: &BTreeSet<ItemId>,
) -> Result<BTreeMap<ItemId, NamedQaOutcome>, AppError> {
    let project = work.project_id();
    let told = work.qa_outcomes_of(project, items).await?;
    if told.is_empty() {
        return Ok(BTreeMap::new());
    }
    let of_a_commit = told
        .iter()
        .filter(|(_, kept)| kept.outcome.report.commit.is_some())
        .map(|(item, _)| *item)
        .collect();
    let proposed: BTreeMap<ItemId, BTreeSet<(TrackerRepo, IssueNumber)>> = work
        .pull_requests_of(project, &of_a_commit)
        .await?
        .into_iter()
        .map(|(item, reported)| {
            let pulls = reported.iter().filter_map(|pull| tracked_pull(&pull.pr));
            (item, pulls.collect())
        })
        .collect();
    let asked = proposed.values().flatten().cloned().collect();
    let heads: BTreeMap<(TrackerRepo, IssueNumber), PullHead> = work
        .forge_heads(project, &asked)
        .await?
        .into_iter()
        .map(|(repo, number, head)| ((repo, number), head))
        .collect();
    let names = Names::load(work).await?;
    told.into_iter()
        .map(|(item, KeptQa { outcome, waits })| {
            let heads: Vec<PullHead> = (proposed.get(&item).into_iter().flatten())
                .filter_map(|pull| heads.get(pull).cloned())
                .collect();
            let named = NamedQaOutcome {
                by: names.handle(outcome.by)?,
                standing: outcome.standing(&heads),
                waits,
                outcome,
            };
            Ok((item, named))
        })
        .collect()
}
