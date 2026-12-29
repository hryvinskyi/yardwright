//! The agents that a process has at the work of a run.

use std::cell::RefCell;

use yw_run_local::{AgentEnvironments, Programs, RunSettings};

use super::super::agents::{Proofs, environments};
use super::super::journal::record::Record;
use super::super::settings::run_file;
use super::super::takeover::Looker;
use super::layout::checkout_of;
use super::policy::is_reviewed;
use crate::context::Context;
use crate::failure::Failure;

/// The programs the agents work in, and what their variables hold.
pub(super) struct Crew<'a> {
    pub(super) programs: Programs<'a>,
    pub(super) environments: AgentEnvironments,
}

/// Who a process has at the work of a run, and by which settings.
pub(super) struct Team {
    pub(super) settings: RunSettings,
    /// The agents; `None` where the run has no work for them.
    pub(super) crew: Option<Crew<'static>>,
    /// What was found of the programs that others could go on in.
    pub(super) proofs: RefCell<Proofs>,
}

impl Team {
    pub(super) fn new(settings: RunSettings, crew: Option<Crew<'static>>) -> Self {
        Self {
            settings,
            crew,
            proofs: RefCell::default(),
        }
    }

    /// The same team with the reviewer that `looks` in the place of its own.
    pub(super) fn with_reviewer(mut self, looks: Looker) -> Self {
        self.settings.reviewer_profile = looks.profile;
        if let Some(crew) = &mut self.crew {
            crew.programs.reviewer = looks.program;
            if let Some(isolation) = looks.isolation {
                let command = looks.program.command();
                crew.programs.isolations.insert(command, isolation);
            }
            crew.environments.reviewer = looks.environment;
        }
        self
    }
}

impl<'a> Crew<'a> {
    /// The agents of the run in `record`, which works by `settings`, with what the run file says now that
    /// their variables hold.
    ///
    /// # Errors
    /// A [`Failure`] when the file does not say it of one of them any more.
    pub(super) fn now(
        programs: Programs<'a>,
        record: &Record,
        settings: &RunSettings,
        ctx: &Context,
    ) -> Result<Self, Failure> {
        let file = run_file(&checkout_of(record)?)?;
        let environments = environments(&file, settings, is_reviewed(record), ctx);
        let environments = environments.map_err(|why| {
            let mut failure = Failure::from(why);
            let key = record.progress.run.key();
            let or_stop = format!(" To give the run up, stop it with yw run stop {key}.");
            failure.message.push_str(&or_stop);
            failure
        })?;
        Ok(Self {
            programs,
            environments,
        })
    }
}
