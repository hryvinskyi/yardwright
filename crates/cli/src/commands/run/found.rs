//! A run that a command names by its key, wherever on this machine it is written down.

use yw_client::private_file::Principal;
use yw_run::RunKey;
use yw_run::output::OutputStage;
use yw_run_local::Outputs;

use super::super::journal::Journal;
use super::super::journal::envelope::Unread;
use super::super::journal::record::Record;
use super::refusals::no_run;
use super::telling::standing_line;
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
    /// The run `key`.
    ///
    /// # Errors
    /// A [`Failure`] when no run of that key can be read here, or a newer yw wrote it down.
    pub fn of(key: &RunKey, ctx: &Context) -> Result<Self, Failure> {
        let locations = ctx.locations()?;
        let principal = Principal::from_env(&|name| ctx.var(name));
        for journal in Journal::all_under(locations.state_dir(), key, principal) {
            // Asked first, so that the record holds all that a process did before it ended.
            let is_driven = journal.driver().is_some();
            let mut record = match journal.read() {
                Ok(record) => record,
                Err(Unread::Newer(newer)) => return Err(newer.refusal()),
                Err(Unread::Broken(_)) => continue,
            };
            if !is_driven {
                record.interrupt_stage();
            }
            return Ok(Self {
                journal,
                record,
                is_driven,
            });
        }
        Err(no_run(key))
    }

    /// What its programs printed.
    pub fn outputs(&self) -> Outputs {
        Outputs::of(&self.journal.records())
    }

    /// The line that says where it stands.
    pub fn line(&self) -> String {
        standing_line(&self.record, self.is_driven)
    }

    /// Whether a process is still at what was started at `stage`.
    pub fn is_at_work(&self, stage: OutputStage) -> bool {
        self.journal.is_at_work(stage, self.is_driven)
    }
}
