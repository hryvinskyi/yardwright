//! The runs of the project on this machine, by what is written of each and by what the listener saw.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use yw_client::git_dirs::GitDirs;
use yw_domain::run::agents::{AgentProgramName, AgentWord};
use yw_domain::run::setup::ReportedModel;
use yw_domain::run::tools::HeldByRun;
use yw_run::RunKey;
use yw_run_local::Stage;

use super::super::super::journal::record::{Policy, Record};
use super::super::super::setup::{AtWork, OpenRuns};
use super::super::super::work::is_reviewed;
use super::super::decide::{Here, Standing};
use super::super::runs::{Runs, standing, written};

/// How many runs are read for the models that were reported in them: those written last.
const MOST_READ: usize = 50;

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
            .filter(|(_, record)| is_of(record, dirs) && standing(Some(record)) != Standing::Over)
    }

    /// The models that programs reported in the runs of the repository of `dirs`, the latest first. A run
    /// that cannot be read is left out.
    fn reported(&self, dirs: &GitDirs) -> Vec<ReportedModel> {
        let journals = self.runs.all().into_iter();
        let mut written_at: Vec<_> = journals
            .filter_map(|journal| Some((journal.last_written()?, journal)))
            .collect();
        written_at.sort_by_key(|(at, _)| Reverse(*at));
        written_at.truncate(MOST_READ);
        let records = written_at
            .iter()
            .filter_map(|(_, journal)| written(journal));
        let records = records.filter(|record| is_of(record, dirs));
        records.flat_map(|record| reported_in(&record)).collect()
    }

    /// Whether a process is at `run` or on its way to it. One that began since the listener looked has
    /// the process that began it.
    fn is_driven(&self, run: &RunKey) -> bool {
        self.driven.contains(run) || !self.known.contains(run)
    }

    /// Those that a change of how runs work concerns.
    pub(super) fn at_work(&self, dirs: &GitDirs) -> AtWork {
        let mut found = AtWork {
            reported: self.reported(dirs),
            ..AtWork::default()
        };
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

/// Whether a run works for the repository of `dirs`.
fn is_of(record: &Record, dirs: &GitDirs) -> bool {
    let here = GitDirs::at(&record.checkout);
    here.is_some_and(|here| here.same_repository(dirs))
}

/// The models that the programs of a run reported, the latest first; none where nothing written of it says
/// which programs it works with.
fn reported_in(record: &Record) -> Vec<ReportedModel> {
    let Some(policy) = &record.policy else {
        return Vec::new();
    };
    let stages = record.stages.iter().rev();
    let models = stages.filter_map(|stage| {
        let program = program_at(stage.stage, policy)?;
        Some(ReportedModel {
            program: AgentProgramName::parse(program).ok()?,
            model: AgentWord::parse(stage.reported_model.as_deref()?).ok()?,
        })
    });
    models.collect()
}

/// The program whose agent works at `stage`; `None` where none does.
fn program_at(stage: Stage, policy: &Policy) -> Option<&str> {
    match stage {
        Stage::Implementing => Some(&policy.implementer),
        Stage::Reviewing => Some(&policy.reviewer),
        Stage::Workspace
        | Stage::Preparing
        | Stage::Checking
        | Stage::Rechecking
        | Stage::BeforePush
        | Stage::Publishing
        | Stage::Ci
        | Stage::Rescuing
        | Stage::Cleanup => None,
    }
}

/// What the agents of a run began with; `None` where nothing written of it says that.
fn held(record: &Record) -> Option<HeldByRun> {
    let policy = record.policy.as_ref()?;
    Some(policy.settings.held(is_reviewed(record)))
}

#[cfg(test)]
#[path = "project_runs_tests.rs"]
mod tests;
