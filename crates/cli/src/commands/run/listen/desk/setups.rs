//! What members ask of how the runs of this repository work here.

use std::collections::BTreeSet;

use yw_client::git_dirs::GitDirs;
use yw_domain::run::setup::{SetupAnswer, SetupClosed, SetupWant};
use yw_run::RunKey;

use super::super::super::setup::{AtWork, Setups, Told};
use super::super::decide::{Here, Standing};
use super::super::runs::{Runs, standing, written};
use super::Desk;
use crate::context::Context;

impl Desk {
    /// Tells how runs work here, or has them work in another way from now on; `None` when nothing can
    /// be said now.
    pub async fn setup(&self, want: SetupWant, here: &Here, ctx: &Context) -> Option<Told> {
        let Some(setups) = Setups::here(ctx) else {
            return Some(SetupAnswer::Closed(SetupClosed::NoFile).into());
        };
        let runs = self.runs.clone();
        let over = self.over.clone();
        let driven = here.runs.keys().filter(|run| here.is_driven(run));
        let driven: BTreeSet<RunKey> = driven.cloned().collect();
        // It reads and writes files, and waits for Git and for another process that does the same.
        let done = tokio::task::spawn_blocking(move || {
            let at_work = at_work(&runs, &over, &driven, setups.dirs());
            match want {
                SetupWant::Read => setups.read(&at_work).into(),
                SetupWant::Change { key, seen, wanted } => {
                    setups.change(&key, &seen, &wanted, &at_work)
                }
            }
        });
        done.await
            .inspect_err(|error| tracing::debug!(%error, "how runs work here was not told"))
            .ok()
    }
}

/// The runs of the repository of `dirs` that a change of how they work concerns. Those that are `over`
/// are none of them, and a process is at the `driven` ones or on its way to them.
fn at_work(
    runs: &Runs,
    over: &BTreeSet<RunKey>,
    driven: &BTreeSet<RunKey>,
    dirs: &GitDirs,
) -> AtWork {
    let mut found = AtWork::default();
    let journals = runs.all().into_iter();
    for journal in journals.filter(|journal| !over.contains(journal.key())) {
        let Some(record) = written(&journal) else {
            continue;
        };
        let here = GitDirs::at(&record.checkout);
        let is_here = here.is_some_and(|here| here.same_repository(dirs));
        if standing(Some(&record)) == Standing::Over || !is_here {
            continue;
        }
        let run = journal.key().clone();
        let is_driven = driven.contains(&run);
        if is_driven && !record.keeps_its_own {
            found.led_by_an_older_yw.insert(run.clone());
        }
        if !record.is_described() {
            continue;
        }
        if record.is_published() && !is_driven {
            found.described.insert(run);
        } else {
            found.to_be_described.insert(run);
        }
    }
    found
}
