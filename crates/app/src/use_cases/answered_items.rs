//! The items that wait for their person with an answer: what the run started for them last ended with
//! in place of a pull request.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_domain::ids::{HoldId, ItemId};
use yw_domain::item::HoldKind;
use yw_domain::run::{KeptRun, RunKey, RunState, answered_hold_key};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::Store;
use crate::records::SourceKey;
use crate::use_cases::NamedRun;
use crate::work::Work;

/// The answer an item waits with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnsweredItem {
    /// The run that answered.
    pub run: RunKey,
    /// The hold that puts the item before its person. Lifting it says the answer is dealt with.
    pub hold: HoldId,
}

/// Tells which items wait with the answer of their last run.
pub struct AnsweredItems {
    store: Arc<dyn Store>,
}

impl AnsweredItems {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
        }
    }

    /// The items that wait with an answer, whoever reads them. An item waits while its last run is one
    /// that answered and the hold for a person that this run asked for with its answer still holds it:
    /// a run started later, answered or not, takes the place of the one before. `runs` are all that
    /// work or worked on the items asked about, as [`crate::use_cases::ReportedRuns::on_items`] reads
    /// them; one answers for the item it was started for alone.
    ///
    /// # Errors
    /// The caller is no longer a member, or the store failed.
    pub async fn among(
        &self,
        actor: &Actor,
        runs: &[NamedRun],
    ) -> Result<BTreeMap<ItemId, AnsweredItem>, AppError> {
        let answers: BTreeMap<String, (ItemId, &KeptRun)> = last_runs(runs)
            .into_iter()
            .filter(|(_, last)| last.report.standing.state == RunState::Answered)
            .map(|(item, last)| {
                let key = answered_hold_key(&last.run);
                let key = SourceKey::of_sending(last.member, item, &key);
                (key.to_string(), (item, last))
            })
            .collect();
        let members: BTreeSet<_> = answers.values().map(|(_, last)| last.member).collect();
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let project = work.project_id();
        let mut waiting = BTreeMap::new();
        for member in members {
            let scope = SourceKey::sending_member_scope(member);
            for (_, hold, key) in work.keyed_holds_by_member(project, member, &scope).await? {
                let for_a_person = matches!(hold.kind, HoldKind::NeedsPerson(_));
                if let Some((item, last)) = answers.get(&key).filter(|_| for_a_person) {
                    let run = last.run.clone();
                    waiting.insert(*item, AnsweredItem { run, hold: hold.id });
                }
            }
        }
        Ok(waiting)
    }
}

/// The run started last for each item, among `runs`.
fn last_runs(runs: &[NamedRun]) -> BTreeMap<ItemId, &KeptRun> {
    let mut last: BTreeMap<ItemId, &KeptRun> = BTreeMap::new();
    for run in runs.iter().map(|named| &named.run) {
        if let Some(main) = run.report.items.all().first() {
            let latest = last.entry(main.item).or_insert(run);
            if run.started_at > latest.started_at {
                *latest = run;
            }
        }
    }
    last
}
