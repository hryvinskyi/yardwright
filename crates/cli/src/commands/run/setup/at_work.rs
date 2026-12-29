//! The runs that a change of how runs work here would stop.

use std::collections::{BTreeMap, BTreeSet};

use yw_domain::run::commands::UnfinishedRuns;
use yw_domain::run::setup::{RunSetup, SetupRefusal, WorkInTheWay};
use yw_run::RunKey;
use yw_run_local::{CommandsFile, RunSettings, WorktreeMode};

/// The runs of the repository that a change of its setup concerns.
#[derive(Default)]
pub(in super::super) struct AtWork {
    /// Those that a process is at which compares the agents of the file with the run's own.
    pub(in super::super) led_by_an_older_yw: BTreeSet<RunKey>,
    /// Those that began with a description of the work and are to publish it still: they have no pull
    /// request yet, or a process works on for the one they have.
    pub(in super::super) to_be_described: BTreeSet<RunKey>,
    /// Those that wait with an open pull request that has one.
    pub(in super::super) described: BTreeSet<RunKey>,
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
}

/// The runs of the repository that are not over.
#[derive(Default)]
pub(in super::super) struct OpenRuns {
    /// What each began with; `None` where nothing written of it says that.
    pub(in super::super) began_with: BTreeMap<RunKey, Option<RunSettings>>,
    /// Those that a process is at which knows neither `copy` nor `clean_up`.
    pub(in super::super) led_by_an_older_yw: BTreeSet<RunKey>,
}

impl OpenRuns {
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
