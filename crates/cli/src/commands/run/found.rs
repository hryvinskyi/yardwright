//! A run that a command names by its key, wherever on this machine it is written down.

use yw_client::private_file::Principal;
use yw_run::RunKey;
use yw_run::output::OutputStage;
use yw_run_local::Outputs;

use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::no_run;
use crate::context::Context;
use crate::failure::Failure;

/// A run whose journal is on this machine.
pub(super) struct Found {
    pub journal: Journal,
    pub record: Record,
    /// Whether a process works on it.
    is_driven: bool,
}

impl Found {
    pub fn of(key: &RunKey, ctx: &Context) -> Result<Self, Failure> {
        let locations = ctx.locations()?;
        let principal = Principal::from_env(&|name| ctx.var(name));
        Journal::all_under(locations.state_dir(), key, principal)
            .into_iter()
            .find_map(|journal| {
                let mut record = journal.read().ok()?;
                let is_driven = journal.driver().is_some();
                if !is_driven {
                    record.interrupt_stage();
                }
                Some(Self {
                    journal,
                    record,
                    is_driven,
                })
            })
            .ok_or_else(|| no_run(key))
    }

    /// What its programs printed.
    pub fn outputs(&self) -> Outputs {
        Outputs::of(&self.journal.records())
    }

    /// Whether a process is still at what was started at `stage`.
    pub fn is_at_work(&self, stage: OutputStage) -> bool {
        self.journal.is_at_work(stage, self.is_driven)
    }
}
