//! The runs that a change of how runs work here would stop.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use yw_client::git_dirs::GitDirs;
use yw_client::private_file::Principal;
use yw_domain::run::commands::UnfinishedRuns;
use yw_domain::run::setup::{
    FieldRefused, ReportedModel, RunSetup, SetupPlace, SetupRefusal, WantedSetup, WorkInTheWay,
};
use yw_domain::run::tools::{AgentPlace, GivenChange, HeldByRun, UnfinishedAgents};
use yw_run::RunKey;
use yw_run_local::{CommandsFile, RunSettings, WorktreeMode};

use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::super::listen::{Standing, standing, written};
use super::super::work::is_reviewed;

/// The runs of the repository that a change of its setup concerns, and what a form that makes one offers.
#[derive(Default)]
pub(in super::super) struct AtWork {
    /// Those that a process is at which compares the agents of the file with the run's own.
    pub(in super::super) led_by_an_older_yw: BTreeSet<RunKey>,
    /// Those that began with a description of the work and are to publish it still: they have no pull
    /// request yet, or a process works on for the one they have.
    pub(in super::super) to_be_described: BTreeSet<RunKey>,
    /// Those that wait with an open pull request that has one.
    pub(in super::super) described: BTreeSet<RunKey>,
    /// What the agents of each began with. One of which nothing written says that is not here.
    pub(in super::super) holding: BTreeMap<RunKey, HeldByRun>,
    /// The models that programs said they worked with, the latest first, also in runs that are over.
    pub(in super::super) reported: Vec<ReportedModel>,
}

impl AtWork {
    /// Whether every run at work goes on once the setup is `after`.
    ///
    /// # Errors
    /// The refusal that names those that would not.
    pub(super) fn go_on(&self, before: &RunSetup, after: &RunSetup) -> Result<(), SetupRefusal> {
        let ends_description = before.pull_request.describe && !after.pull_request.describe;
        let ways = [
            (true, &self.led_by_an_older_yw, WorkInTheWay::LedByAnOlderYw),
            (
                ends_description,
                &self.to_be_described,
                WorkInTheWay::Described,
            ),
        ];
        for (counts, runs, why) in ways {
            if counts && !runs.is_empty() {
                let runs = runs.clone();
                return Err(SetupRefusal::RunsAtWork { runs, why });
            }
        }
        Ok(())
    }

    /// Whether every run still finds what its agents began with after the `change`, by which the setup
    /// becomes the `wanted` one. No such change is one of the tool servers.
    ///
    /// # Errors
    /// The refusal of the field that takes one away, which names the runs that hold it. It names no
    /// variable: the answer goes through the server.
    pub(super) fn keep_what_they_hold(
        &self,
        change: &GivenChange,
        wanted: &WantedSetup,
    ) -> Result<(), FieldRefused> {
        let mut by_field: BTreeMap<SetupPlace, BTreeSet<&AgentPlace>> = BTreeMap::new();
        for agent in change.before.variables.keys() {
            let agents = by_field.entry(field_of(agent, wanted)).or_default();
            agents.insert(agent);
        }
        for (field, agents) in by_field {
            let holding = self.held_by(&agents);
            if let Err(stopped) = change.made_despite(&holding, &BTreeSet::new()) {
                let runs: Vec<&str> = stopped.all().keys().map(RunKey::as_str).collect();
                let why = format!(
                    "an agent of {} began with a variable that this takes away: take the variable out first, in .git/yw/run.toml or in “Agent tools…”, or let the run end",
                    runs.join(", ")
                );
                return Err(FieldRefused::new(field, &why));
            }
        }
        Ok(())
    }

    /// What these `agents` of each run began with.
    fn held_by(&self, agents: &BTreeSet<&AgentPlace>) -> BTreeMap<RunKey, HeldByRun> {
        let runs = self.holding.iter().map(|(run, held)| {
            let held = held.iter().filter(|(agent, _)| agents.contains(agent));
            let held = held.map(|(agent, held)| (agent.clone(), held.clone()));
            (run.clone(), held.collect())
        });
        runs.collect()
    }
}

/// The field of the `wanted` setup that says what becomes of the variables of this `agent`.
fn field_of(agent: &AgentPlace, wanted: &WantedSetup) -> SetupPlace {
    let AgentPlace { profile, role } = agent;
    let Some(name) = profile else {
        return SetupPlace::role(None, *role);
    };
    let profiles = &wanted.profiles;
    let is_now = profiles.iter().position(|profile| profile.name == *name);
    let heir = profiles
        .iter()
        .position(|profile| profile.was.as_ref() == Some(name));
    let stays = is_now.filter(|index| {
        let profile = profiles.get(*index);
        profile.is_some_and(|profile| profile.was.as_ref() == Some(name))
    });
    match (stays, heir.or(is_now)) {
        (Some(index), _) => SetupPlace::role(Some(index), *role),
        (None, Some(index)) => SetupPlace::profile_name(index),
        (None, None) => SetupPlace::profiles(),
    }
}

/// Whether a run works for the repository of `dirs`.
pub(in super::super) fn is_of(record: &Record, dirs: &GitDirs) -> bool {
    let here = GitDirs::at(&record.checkout);
    here.is_some_and(|here| here.same_repository(dirs))
}

/// What the agents of a run began with; `None` where nothing written of it says that.
pub(in super::super) fn held(record: &Record) -> Option<HeldByRun> {
    let policy = record.policy.as_ref()?;
    Some(policy.settings.held(is_reviewed(record)))
}

/// The runs of the repository that are not over.
#[derive(Default)]
pub(in super::super) struct OpenRuns {
    /// What each began with; `None` where nothing written of it says that.
    pub(in super::super) began_with: BTreeMap<RunKey, Option<RunSettings>>,
    /// Those that a process is at which knows neither `copy` nor `clean_up`.
    pub(in super::super) led_by_an_older_yw: BTreeSet<RunKey>,
    /// How they stand to what agents are given.
    pub(in super::super) agents: UnfinishedAgents,
}

impl OpenRuns {
    /// Those of the repository of `dirs` that are written down in the state directory `state`. One that
    /// cannot be read is left out.
    pub(super) fn on_this_machine(state: &Path, dirs: &GitDirs, principal: &Principal) -> Self {
        let mut found = Self::default();
        for journal in Journal::on_this_machine(state, principal) {
            let record = written(&journal).filter(|record| is_of(record, dirs));
            let Some(record) = record.filter(|one| standing(Some(one)) != Standing::Over) else {
                continue;
            };
            found.add(journal.key().clone(), record, journal.driver().is_some());
        }
        found
    }

    /// Adds the `run` with what is written of it, which a process is at when it `is_driven`.
    pub(in super::super) fn add(&mut self, run: RunKey, record: Record, is_driven: bool) {
        if is_driven && !record.knows_copy_and_clean_up {
            self.led_by_an_older_yw.insert(run.clone());
        }
        if is_driven && !record.knows_environment_and_tool_servers {
            self.agents.led_by_an_older_yw.insert(run.clone());
        }
        if let Some(held) = held(&record) {
            self.agents.holding.insert(run.clone(), held);
        }
        let settings = record.policy.map(|policy| policy.settings);
        self.began_with.insert(run, settings);
    }

    /// Those that work in a tree of their own, and those of which nothing written says where they work.
    pub(super) fn with_own_trees(&self) -> BTreeSet<RunKey> {
        let runs = self.began_with.iter();
        let own = runs.filter(|(_, settings)| {
            settings
                .as_ref()
                .is_none_or(|settings| match settings.worktree {
                    WorktreeMode::Standalone => true,
                    WorktreeMode::Pool => false,
                })
        });
        own.map(|(run, _)| run.clone()).collect()
    }

    /// How they stand to what they execute once the file is `after`.
    pub(super) fn beside(&self, after: &CommandsFile) -> UnfinishedRuns {
        let runs = self.began_with.iter();
        UnfinishedRuns {
            all: runs
                .map(|(run, settings)| (run.clone(), after.differs_from(settings.as_ref())))
                .collect(),
            led_by_an_older_yw: self.led_by_an_older_yw.clone(),
        }
    }
}

#[cfg(test)]
#[path = "at_work_tests.rs"]
mod tests;
