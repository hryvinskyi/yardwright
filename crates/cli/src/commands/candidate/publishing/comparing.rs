//! Whether an approved candidate is still what the project would let out, by its file, its list, its
//! remotes and its work items as they are at that moment.

use std::cell::RefCell;
use std::ffi::OsString;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use tokio::runtime::Runtime;

use yw_candidate::{ChangeName, Revision, Same, Sameness, Verdict};
use yw_client::git_dirs::GitDirs;
use yw_run_local::{
    CheckedCandidate, Environment, ListedChange, Listing, PlacingError, ReleaseScenario, SaidNow,
    Trees, named_changes, still_same,
};

use super::super::composing::PATIENCE;
use super::super::items::needs_of_items;
use super::super::journal::{Journal, Journals};
use super::super::release_file::scenario_called;
use crate::commands::kept::Alone;
use crate::commands::trees_root::runs_root;
use crate::context::Context;

/// Compares a candidate that was checked here with what the project says.
pub(super) struct Comparing<'a> {
    /// What this machine keeps of the candidates of the repository.
    pub(super) journals: &'a Journals,
    /// What it keeps of this one.
    pub(super) journal: &'a Journal,
    /// The checkout.
    pub(super) dirs: &'a GitDirs,
    /// What the server is asked with.
    pub(super) runtime: &'a Runtime,
    /// The command's own surroundings.
    pub(super) ctx: &'a Context,
    /// Raised when a person asks to stop.
    pub(super) stop: &'a Arc<AtomicBool>,
    /// Where it is held from a comparison on that nobody else checks a candidate here.
    pub(super) only: &'a RefCell<Option<Alone>>,
}

impl Same for Comparing<'_> {
    fn compare(&mut self) -> Sameness {
        self.compared()
            .unwrap_or_else(|why| Sameness::Unknown { why })
    }
}

impl Comparing<'_> {
    /// What the comparison came to, or why it could not be made.
    fn compared(&self) -> Result<Sameness, String> {
        drop(self.only.take());
        let only = self.journals.only_check();
        self.only
            .replace(Some(only.map_err(|failure| failure.message)?));
        let record = self.journal.record().map_err(|failure| failure.message)?;
        let candidate = &record.candidate;
        let passed = record
            .whole()
            .filter(|_| matches!(record.verdict, Some(Verdict::Passed)));
        let Some(commit) = passed else {
            return Ok(changed("it did not pass its last check on this machine"));
        };
        let scenario = scenario_called(&candidate.name, self.dirs);
        let scenario = scenario.map_err(|failure| failure.message)?;
        let checkout = self.dirs.work_tree();
        let trees = Trees::new(checkout, &runs_root(checkout))
            .with_budget(Instant::now() + PATIENCE, Arc::clone(self.stop));
        let listing = match self.listing(&scenario, &record.named, &trees)? {
            Ok(listing) => listing,
            Err(is_different) => return Ok(is_different),
        };
        let changes = candidate.changes.iter();
        let changes: Vec<(ChangeName, Revision)> = changes
            .map(|change| (change.name.clone(), change.revision.clone()))
            .collect();
        let is_ours = |entry: &ListedChange| changes.iter().any(|(name, _)| *name == entry.name);
        let (ours, beside): (Vec<_>, Vec<_>) = listing.usable().cloned().partition(is_ours);
        let needs = needs_of_items(&ours, &beside, self.stop, self.ctx);
        let needs = self.runtime.block_on(needs);
        let checked = CheckedCandidate {
            id: &candidate.id,
            base: &candidate.base.revision,
            changes: &changes,
            recipient: &candidate.recipient,
            commit,
        };
        let now = SaidNow {
            scenario: &scenario,
            listing: &listing,
            needs: &needs.map_err(|failure| failure.message)?.of,
        };
        Ok(still_same(&trees, &checked, &now))
    }

    /// The changes that go out by the `scenario`, or those that the person `named` for the check; the other
    /// way round, what is different when there are none any more.
    fn listing(
        &self,
        scenario: &ReleaseScenario,
        named: &[ChangeName],
        trees: &Trees,
    ) -> Result<Result<Listing, Sameness>, String> {
        if !named.is_empty() {
            return match named_changes(trees, named.to_vec()) {
                Ok(listed) => Ok(Ok(Listing::from(listed))),
                Err(PlacingError::Misplaced(wrong)) => Ok(Err(Sameness::Changed {
                    what: wrong.iter().map(ToString::to_string).collect(),
                })),
                Err(PlacingError::Git(error)) => Err(error.to_string()),
            };
        }
        let Some(changes) = &scenario.changes else {
            return Ok(Err(changed("no command lists its changes any more")));
        };
        let own = |name: &str| self.ctx.var(name).map(OsString::from);
        let environment = Environment::new(&own, &changes.variables);
        let listing = changes.list(self.dirs.work_tree(), &environment, self.stop);
        listing.map(Ok).map_err(|error| error.to_string())
    }
}

fn changed(what: &str) -> Sameness {
    Sameness::Changed {
        what: vec![what.to_owned()],
    }
}
