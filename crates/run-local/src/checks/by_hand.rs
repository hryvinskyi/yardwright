//! Checks that a person has run in a folder as it is, to learn whether they work there.

use std::env;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use yw_run::output::OutputStage;

use super::{CheckedOutcome, Checker};
use crate::empty_place::EmptyPlace;
use crate::environment::{Environment, Owner};
use crate::launch::{Agents, Place};
use crate::outputs::{Outputs, StageRecords};
use crate::settings::CheckCommand;

/// Runs checks in a folder, each as a run would, but once: none is asked again, and what it changes there
/// stays.
pub struct ChecksByHand<'a> {
    checker: Checker<'a>,
    folder: &'a Path,
    time: Duration,
    /// Where what they print lies.
    kept: EmptyPlace,
    records: StageRecords,
}

/// What a check came to.
#[derive(Debug)]
pub struct CheckByHand {
    pub took: Duration,
    pub came: CameByHand,
    /// The file with what it printed.
    pub printed: Option<PathBuf>,
}

/// How a check ended.
#[derive(Debug, PartialEq, Eq)]
pub enum CameByHand {
    Passed,
    /// With the last lines that it printed.
    Failed(String),
    OutOfTime,
    Stopped,
    /// It said nothing of the work; why.
    Nothing(String),
}

impl<'a> ChecksByHand<'a> {
    /// Runs checks in the `folder` with this `environment`, each for `time` at most, until `stop` is raised.
    ///
    /// # Errors
    /// No place can be made for what they print.
    pub fn new(
        folder: &'a Path,
        environment: Environment<'a>,
        time: Duration,
        stop: Arc<AtomicBool>,
    ) -> io::Result<Self> {
        let kept = EmptyPlace::make(&env::temp_dir(), "yw-checks")?;
        let records =
            StageRecords::make(kept.path(), "checks".to_owned(), OutputStage::Checking, 1)?;
        let checker = Checker::new(environment, Agents::GRACE, stop);
        Ok(Self {
            checker: checker.trying_again_after(Vec::new()),
            folder,
            time,
            kept,
            records,
        })
    }

    /// Runs the `check`.
    pub fn run(&self, check: &CheckCommand) -> CheckByHand {
        let place = Place {
            owner: Owner::NOBODY,
            tree: self.folder,
            records: &self.records,
        };
        let commands = std::slice::from_ref(check);
        let checked = self.checker.run(commands, place, self.time);
        let came = match checked.outcome {
            CheckedOutcome::Ran(checks) => {
                let failed = checks.all().iter().find(|check| !check.passed);
                failed.map_or(CameByHand::Passed, |check| {
                    CameByHand::Failed(check.output.clone())
                })
            }
            CheckedOutcome::OutOfTime => CameByHand::OutOfTime,
            CheckedOutcome::Stopped => CameByHand::Stopped,
            CheckedOutcome::NotRun(why)
            | CheckedOutcome::HeldUp(why)
            | CheckedOutcome::WorkChanged(why)
            | CheckedOutcome::NotIgnored(why) => CameByHand::Nothing(why),
        };
        CheckByHand {
            took: checked.took,
            came,
            printed: Outputs::of(self.kept.path()).last_file().ok().flatten(),
        }
    }

    /// Leaves what the checks printed where it is. Without this it is gone with the runner.
    pub fn keep(self) {
        self.kept.keep();
    }
}
