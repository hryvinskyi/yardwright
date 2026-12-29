//! The runs of the project on this machine, by what is written of each and by what the listener saw.

use std::collections::BTreeSet;

use yw_client::git_dirs::GitDirs;
use yw_domain::run::tools::HeldByRun;
use yw_run::RunKey;

use super::super::super::journal::record::Record;
use super::super::super::setup::{AtWork, OpenRuns};
use super::super::super::work::is_reviewed;
use super::super::decide::{Here, Standing};
use super::super::runs::{Runs, standing, written};

/// The runs of the project on this machine. They are read when they are looked for; what is said beside
/// them is as it was when the listener last looked at the machine.
pub(super) struct ProjectRuns {
    runs: Runs,
    over: BTreeSet<RunKey>,
    /// Those that were not over.
    known: BTreeSet<RunKey>,
    /// Those that a process is at or on its way to.
    driven: BTreeSet<RunKey>,
}

impl ProjectRuns {
    /// Those of these `runs` that are not `over`, as the listener saw them when it looked `here` last.
    pub(super) fn seen(runs: &Runs, over: &BTreeSet<RunKey>, here: &Here) -> Self {
        let driven = here.runs.keys().filter(|run| here.is_driven(run));
        Self {
            runs: runs.clone(),
            over: over.clone(),
            known: here.runs.keys().cloned().collect(),
            driven: driven.cloned().collect(),
        }
    }

    /// Each run of the repository of `dirs` that is not over, with what is written of it.
    fn open(&self, dirs: &GitDirs) -> impl Iterator<Item = (RunKey, Record)> {
        let journals = self.runs.all().into_iter();
        journals
            .filter(|journal| !self.over.contains(journal.key()))
            .filter_map(|journal| Some((journal.key().clone(), written(&journal)?)))
            .filter(|(_, record)| {
                let here = GitDirs::at(&record.checkout);
                let is_here = here.is_some_and(|here| here.same_repository(dirs));
                is_here && standing(Some(record)) != Standing::Over
            })
    }

    /// Whether a process is at `run` or on its way to it. One that began since the listener looked has
    /// the process that began it.
    fn is_driven(&self, run: &RunKey) -> bool {
        self.driven.contains(run) || !self.known.contains(run)
    }

    /// Those that a change of how runs work concerns.
    pub(super) fn at_work(&self, dirs: &GitDirs) -> AtWork {
        let mut found = AtWork::default();
        for (run, record) in self.open(dirs) {
            let is_driven = self.is_driven(&run);
            if is_driven && !record.keeps_its_own {
                found.led_by_an_older_yw.insert(run.clone());
            }
            if let Some(held) = held(&record) {
                found.holding.insert(run.clone(), held);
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

    /// Those that a change of what runs execute, or of what their agents are given, concerns.
    pub(super) fn unfinished(&self, dirs: &GitDirs) -> OpenRuns {
        let mut found = OpenRuns::default();
        for (run, record) in self.open(dirs) {
            let is_driven = self.is_driven(&run);
            if is_driven && !record.knows_copy_and_clean_up {
                found.led_by_an_older_yw.insert(run.clone());
            }
            if is_driven && !record.knows_environment_and_tool_servers {
                found.agents.led_by_an_older_yw.insert(run.clone());
            }
            if let Some(held) = held(&record) {
                found.agents.holding.insert(run.clone(), held);
            }
            let settings = record.policy.map(|policy| policy.settings);
            found.began_with.insert(run, settings);
        }
        found
    }
}

/// What the agents of a run began with; `None` where nothing written of it says that.
fn held(record: &Record) -> Option<HeldByRun> {
    let policy = record.policy.as_ref()?;
    Some(policy.settings.held(is_reviewed(record)))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use yw_client::private_file::Principal;

    use super::super::super::super::sample::record;
    use super::*;

    #[test]
    fn a_run_that_began_since_the_machine_was_looked_at_counts_as_one_at_work() {
        let dir = tempfile::tempdir().unwrap();
        let checkout = dir.path().join("widgets");
        fs::create_dir_all(checkout.join(".git")).unwrap();
        let dirs = GitDirs::at(&checkout).unwrap();
        let principal = Principal::from_env(&|_| None);
        let runs = Runs::new(dir.path().join("runs"), principal, PathBuf::from("yw"));
        // An older yw wrote it down, which marks nothing.
        let mut written = record(Vec::new(), true);
        written.checkout = checkout;
        let run = written.progress.run.key().clone();
        runs.journal(&run).write(&written).unwrap();
        let led_by_an_older_yw = |known: BTreeSet<RunKey>| {
            let project = ProjectRuns {
                runs: runs.clone(),
                over: BTreeSet::new(),
                known,
                driven: BTreeSet::new(),
            };
            let open = project.unfinished(&dirs);
            [
                project.at_work(&dirs).led_by_an_older_yw,
                open.led_by_an_older_yw,
                open.agents.led_by_an_older_yw,
            ]
        };
        let new = BTreeSet::from([run]);
        let in_every_way = [new.clone(), new.clone(), new.clone()];
        assert_eq!(led_by_an_older_yw(BTreeSet::new()), in_every_way);
        assert_eq!(led_by_an_older_yw(new), <[BTreeSet<_>; 3]>::default());
    }
}
