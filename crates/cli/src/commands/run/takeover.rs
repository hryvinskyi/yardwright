//! The agents a person has go on with a run that is under way: whether this machine can have them do the
//! work, and with what they do it.

use std::cell::RefCell;
use std::path::PathBuf;

use yw_client::git_dirs::GitDirs;
use yw_domain::run::RunKey;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::sessions::{PutOff, RunSessions, WhyPutOff};
use yw_domain::run::wishes::ChosenAgents;
use yw_domain::run::words::SaidToRun;
use yw_run::{AgentProgram, GoesOnIn};
use yw_run_local::{AgentEnvironments, Programs, RunFile, RunSettings, goes_on_in};

use super::agents::{Proofs, environments};
use super::journal::record::{Policy, Record};
use super::settings::{run_file, unknown_profile};
use crate::context::Context;
use crate::failure::Failure;
use crate::hosts;

/// Finds who can take over the work of one run.
pub(super) struct Takeovers<'a> {
    pub ctx: &'a Context,
    /// The checkout the run works for, whose run file names the agents.
    pub checkout: PathBuf,
    /// Who works on the run now; `None` in a run that was not written down with it.
    pub policy: Option<Policy>,
    /// Whether another agent judges the work of the run.
    pub reviewed: bool,
    /// What was found of the programs so far.
    pub proofs: &'a RefCell<Proofs>,
}

/// Why this machine does not do what was asked for with words.
pub(super) struct Refused {
    /// The reason that others are told.
    pub why: WhyPutOff,
    /// It for the person at this machine.
    pub failure: Failure,
}

/// The agents that go on with a run.
pub(super) struct Next {
    pub settings: RunSettings,
    pub programs: Programs<'static>,
    pub environments: AgentEnvironments,
}

impl Refused {
    /// That the agents cannot work here now, for the reason `failure` gives.
    pub(super) fn not_ready(failure: impl Into<Failure>) -> Self {
        Self {
            why: WhyPutOff::NotReady,
            failure: failure.into(),
        }
    }

    /// That a reviewer was to hear the words, and not the agent that goes on with the work.
    fn for_a_reviewer() -> Self {
        let whose =
            "What you said asks for a review, and the agent of a run does none of its own work.";
        Self {
            why: WhyPutOff::Other,
            failure: Failure::refused("not_for_the_agent", whose),
        }
    }

    /// That what was asked for takes a new session and the run can have no more.
    pub(super) fn too_many_sessions() -> Self {
        let most =
            "The run has as many sessions as a run can have, and what you ask for takes a new one.";
        Self {
            why: WhyPutOff::TooManySessions,
            failure: Failure::refused("too_many_sessions", most),
        }
    }
}

/// Words that wait on, as this machine cannot do what is asked for with them.
pub(super) struct LeftWaiting {
    /// What others are told of them.
    pub put_off: PutOff,
    failure: Failure,
}

impl LeftWaiting {
    /// The failure of a command that was to have run `key` go on with them.
    pub(super) fn into_failure(self, key: &RunKey) -> Failure {
        let mut failure = self.failure;
        let waiting = still_waiting(key);
        failure.message = format!("{} {waiting}", failure.message);
        failure.told = failure.told.map(|told| format!("{told} {waiting}"));
        failure
    }
}

/// What a person can do with words that run `key` does not take.
fn still_waiting(key: &RunKey) -> String {
    format!(
        "What you said waits on. Change it with yw run tell {key} \"<words>\" --instead, or take it back with yw run tell {key} --take-back."
    )
}

/// That words of its person wait as run `key` cannot do what they ask for, and why.
pub(super) fn left_waiting(key: &RunKey, put_off: &PutOff) -> String {
    let why = match put_off.why {
        WhyPutOff::NoAgents => "the run settings here name no such profile",
        WhyPutOff::NotReady => {
            "the agent you chose cannot work here now; yw run preflight may say what it lacks"
        }
        WhyPutOff::TooManySessions => "the run has as many sessions as a run can have",
        WhyPutOff::BranchesApart => {
            "its work here and what its pull request shows went apart, and the run has to go on before a review"
        }
        WhyPutOff::Other => "this machine cannot do what you ask for",
    };
    format!(
        "The run did not take what you said last: {why}. {}",
        still_waiting(key)
    )
}

impl<'a> Takeovers<'a> {
    /// Those of the run in `record`.
    pub(super) fn of(record: &Record, proofs: &'a RefCell<Proofs>, ctx: &'a Context) -> Self {
        Self {
            ctx,
            checkout: record.checkout.clone(),
            policy: record.policy.clone(),
            reviewed: record.progress.run.pipeline().has_review(),
            proofs,
        }
    }

    /// Whether the run, which had these `sessions`, takes what was `said`.
    ///
    /// # Errors
    /// [`LeftWaiting`] when it cannot do what is asked for with it.
    pub(super) fn takes(
        &self,
        said: &SaidToRun,
        sessions: Option<&RunSessions>,
    ) -> Result<(), LeftWaiting> {
        self.judge(said, sessions).map_err(|refused| LeftWaiting {
            put_off: PutOff {
                key: said.key.clone(),
                why: refused.why,
            },
            failure: refused.failure,
        })
    }

    /// Whether the run, which had these `sessions`, can do what is asked for with what was `said`.
    ///
    /// # Errors
    /// [`Refused`] when it cannot.
    fn judge(&self, said: &SaidToRun, sessions: Option<&RunSessions>) -> Result<(), Refused> {
        let Some(wish) = &said.wish else {
            return Ok(());
        };
        if wish.review().is_some() {
            return Err(Refused::for_a_reviewer());
        }
        let (_, now) = self.now()?;
        let next = match wish.agents() {
            Some(chosen) => {
                let (file, settings) = self.settings_of(chosen)?;
                let mut proofs = self.proofs.borrow_mut();
                let usable = proofs.usable(&file, &settings, self.reviewed, self.ctx);
                usable.map_err(Refused::not_ready)?.implementer
            }
            None => now,
        };
        match goes_on_in(now, next, wish.new_session()) {
            GoesOnIn::NewSession if sessions.is_some_and(RunSessions::are_full) => {
                Err(Refused::too_many_sessions())
            }
            GoesOnIn::NewSession | GoesOnIn::SameSession => Ok(()),
        }
    }

    /// The `chosen` agents as they can go on with the run now, beside the reviewer it has.
    ///
    /// # Errors
    /// [`Refused`] when they cannot.
    pub(super) fn next(&self, chosen: &ChosenAgents) -> Result<Next, Refused> {
        let (file, settings) = self.settings_of(chosen)?;
        let mut proofs = self.proofs.borrow_mut();
        let programs = proofs
            .ready(&file, &settings, self.reviewed, self.ctx)
            .map_err(Refused::not_ready)?;
        let environments =
            environments(&file, &settings, self.reviewed, self.ctx).map_err(Refused::not_ready)?;
        Ok(Next {
            settings,
            programs,
            environments,
        })
    }

    /// What the run works by, and the program its agent works in now.
    ///
    /// # Errors
    /// [`Refused`] when nobody wrote that down, or this yw does not have the program.
    pub(super) fn now(&self) -> Result<(&Policy, &'static dyn AgentProgram), Refused> {
        let policy = self.policy.as_ref();
        let now = policy.and_then(|policy| {
            let (_, program) = hosts::agent_program(&policy.implementer)?;
            Some((policy, program))
        });
        now.ok_or_else(|| {
            Refused::not_ready(Failure::refused(
                "run_policy_missing",
                "This yw does not know which agent works on the run, so no other can take it over.",
            ))
        })
    }

    /// The run file as it is now, and how the run works by it with the `chosen` agents. A reviewer that no
    /// setting names was found for the agent before: it is named from here on, or another could be found for
    /// the next one.
    fn settings_of(&self, chosen: &ChosenAgents) -> Result<(RunFile, RunSettings), Refused> {
        let (policy, _) = self.now()?;
        let gone = || Failure::config("no_checkout", "The checkout of the run is gone.");
        let dirs = GitDirs::at(&self.checkout).ok_or_else(|| Refused::not_ready(gone()))?;
        let file = run_file(&dirs).map_err(Refused::not_ready)?;
        let Some(mut settings) = file.handed_over(&policy.settings, chosen) else {
            let missing = |name: &ProfileName| unknown_profile(&file, name);
            let failure = chosen.profile.as_ref().map_or_else(gone, missing);
            return Err(Refused {
                why: WhyPutOff::NoAgents,
                failure,
            });
        };
        if self.reviewed && settings.reviewer.is_none() && settings != policy.settings {
            let reviewer = hosts::agent_program(&policy.reviewer);
            settings.reviewer = reviewer.map(|(name, _)| name.to_owned());
        }
        Ok((file, settings))
    }
}

#[cfg(test)]
#[path = "takeover_tests.rs"]
mod tests;
