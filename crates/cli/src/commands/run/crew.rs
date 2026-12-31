//! The agents that a process has at the work of a run, and the programs that judge it.

use std::cell::RefCell;
use std::path::Path;

use yw_run::Pipeline;
use yw_run_local::{AgentEnvironments, Extensions, Programs, RunSettings};

use super::super::agents::{Proofs, environments, programs};
use super::super::journal::record::Record;
use super::super::plugged_in::plugged_in;
use super::super::settings::run_file;
use super::super::takeover::Looker;
use super::layout::checkout_of;
use super::policy::is_reviewed;
use crate::context::Context;
use crate::failure::Failure;

/// The programs that a run works with.
pub(super) struct RunPrograms<'a> {
    /// Those that its agents work in.
    pub(super) agents: Programs<'a>,
    /// Those plugged in that judge the work.
    pub(super) extensions: Extensions,
}

impl RunPrograms<'static> {
    /// Those of a run by the `pipeline` and these `settings` in this `checkout`. A run that makes no change has
    /// nothing judged, so what would judge it may be missing.
    ///
    /// # Errors
    /// A [`Failure`] when one of them cannot be used here.
    pub(super) fn of(
        pipeline: &Pipeline,
        settings: &RunSettings,
        checkout: &Path,
        ctx: &Context,
    ) -> Result<Self, Failure> {
        let agents = programs(settings, pipeline.has_review(), ctx)?;
        let extensions = if pipeline.has_work() {
            plugged_in(settings, checkout, &|name| ctx.var(name))?
        } else {
            Extensions::default()
        };
        Ok(Self { agents, extensions })
    }
}

/// The programs the agents work in and what their variables hold, and the programs that judge the work.
pub(super) struct Crew<'a> {
    pub(super) programs: Programs<'a>,
    pub(super) environments: AgentEnvironments,
    pub(super) extensions: Extensions,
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
        programs: RunPrograms<'a>,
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
            programs: programs.agents,
            environments,
            extensions: programs.extensions,
        })
    }
}
