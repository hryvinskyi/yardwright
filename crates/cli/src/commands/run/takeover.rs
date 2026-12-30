//! The agents a person has go on with a run that is under way, and the reviewer they ask to look at its
//! work: whether this machine can have them do it, and with what they do it.

use std::cell::RefCell;
use std::path::PathBuf;

use yw_client::git_dirs::GitDirs;
use yw_domain::item::SendingKey;
use yw_domain::run::RunKey;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::sessions::{PutOff, RunSessions, WhyPutOff};
use yw_domain::run::wishes::{ChosenAgents, WordsWish};
use yw_domain::run::words::SaidToRun;
use yw_run::{AgentIsolation, AgentProfile, AgentProgram, GoesOnIn, ReviewRequest};
use yw_run_local::{
    AgentEnvironment, AgentEnvironments, Programs, RunFile, RunSettings, goes_on_in,
};

use super::agents::{Proofs, environments, reviewer_environment};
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

/// The reviewer that looks at the work of a run because its person asked for that.
pub(super) struct Looker {
    pub program: &'static dyn AgentProgram,
    /// How the program is kept apart from the person's own setup, where it has to be.
    pub isolation: Option<AgentIsolation>,
    pub profile: AgentProfile,
    pub environment: AgentEnvironment,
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

    /// That what was asked for takes a new session and the run can have no more.
    pub(super) fn too_many_sessions() -> Self {
        let most =
            "The run has as many sessions as a run can have, and what you ask for takes a new one.";
        Self {
            why: WhyPutOff::TooManySessions,
            failure: Failure::refused("too_many_sessions", most),
        }
    }

    /// That this yw has no run go back. The words wait: heard without that, they would be worked on where
    /// the run stands.
    fn cannot_go_back() -> Self {
        let cannot = "This yw cannot have a run go back to an earlier turn. Update it, or say it without going back.";
        Self {
            why: WhyPutOff::Other,
            failure: Failure::refused("run_cannot_go_back", cannot),
        }
    }

    /// That the work here and what the pull request shows went apart.
    pub(super) fn branches_apart() -> Self {
        let apart = "The work the run left here and what its pull request shows went apart, so there is no one state of it to review. Tell the run something to work on first: that brings them together.";
        Self {
            why: WhyPutOff::BranchesApart,
            failure: Failure::refused("run_branches_apart", apart),
        }
    }

    /// The words under `key` left to wait for this reason.
    pub(super) fn leaves(self, key: &SendingKey) -> LeftWaiting {
        LeftWaiting {
            put_off: PutOff {
                key: key.clone(),
                why: self.why,
            },
            failure: self.failure,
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

/// What a person can do with words that run `key` does not take. Words said in their place would ask for the
/// same again, unless they say that they do not.
fn still_waiting(key: &RunKey) -> String {
    format!(
        "What you said waits on. To have the agent go on as it is, use yw run tell {key} \"<words>\" --instead --as-now. To take back what you said, use yw run tell {key} --take-back."
    )
}

/// That words of its person wait as run `key` cannot do what they ask for, and why.
pub(super) fn left_waiting(key: &RunKey, put_off: &PutOff) -> String {
    let why = match put_off.why {
        WhyPutOff::NoAgents => "the run settings here name no such profile",
        WhyPutOff::NotReady => {
            "the agent it takes cannot work here now; yw run preflight may say what it lacks"
        }
        WhyPutOff::TooManySessions => "the run has as many sessions as a run can have",
        WhyPutOff::BranchesApart => {
            "its work here and what its pull request shows went apart, and the run has to go on before a review"
        }
        WhyPutOff::FileInTheWay => {
            "a file that git does not keep lies where one of the files goes that you want back"
        }
        WhyPutOff::SubmoduleMoved => {
            "a submodule was at another commit then, and git does not take its files back"
        }
        WhyPutOff::CommitGone => "the commit that held the files you want back is gone",
        WhyPutOff::OthersCameIn => {
            "work of others came into its branch since, and taking the files back would undo it"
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

    /// Whether the agent of the run, which had these `sessions`, takes what was `said`. It does not take
    /// what asks for a review: that waits for a reviewer, whatever the agent can do.
    ///
    /// # Errors
    /// [`LeftWaiting`] when it cannot do what is asked for with it.
    pub(super) fn takes(
        &self,
        said: &SaidToRun,
        sessions: Option<&RunSessions>,
    ) -> Result<bool, LeftWaiting> {
        if said.wish.as_ref().and_then(WordsWish::review).is_some() {
            return Ok(false);
        }
        let judged = self.judge(said, sessions);
        judged
            .map(|()| true)
            .map_err(|refused| refused.leaves(&said.key))
    }

    /// Whether the run, which had these `sessions`, can do what is asked for with what was `said`.
    ///
    /// # Errors
    /// [`Refused`] when it cannot.
    fn judge(&self, said: &SaidToRun, sessions: Option<&RunSessions>) -> Result<(), Refused> {
        let Some(wish) = &said.wish else {
            return Ok(());
        };
        if wish.back().is_some() {
            return Err(Refused::cannot_go_back());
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

    /// Whether this machine has the reviewer that the `request` asks for.
    ///
    /// # Errors
    /// [`LeftWaiting`] when it has not.
    pub(super) fn can_look(&self, request: &ReviewRequest) -> Result<(), LeftWaiting> {
        let judged = self
            .reviewer_settings(request)
            .and_then(|(file, settings)| {
                let mut proofs = self.proofs.borrow_mut();
                let reviewer = proofs.reviewer(&file, &settings, self.ctx);
                reviewer.map_err(Refused::not_ready)
            });
        judged.map(|_| ()).map_err(|refused| {
            let key = &request.said().key;
            refused.leaves(key)
        })
    }

    /// The reviewer that the `request` asks for, ready to look at the work.
    ///
    /// # Errors
    /// [`Refused`] when this machine does not have it.
    pub(super) fn looker(&self, request: &ReviewRequest) -> Result<Looker, Refused> {
        let (file, settings) = self.reviewer_settings(request)?;
        let mut proofs = self.proofs.borrow_mut();
        let (program, isolation) = proofs
            .ready_reviewer(&file, &settings, self.ctx)
            .map_err(Refused::not_ready)?;
        let environment =
            reviewer_environment(&file, &settings, self.ctx).map_err(Refused::not_ready)?;
        Ok(Looker {
            program,
            isolation,
            profile: settings.reviewer_profile,
            environment,
        })
    }

    /// The run file as it is now, and the settings that name the reviewer the `request` asks for: those of
    /// the chosen agents, or else the run's own. A run whose work nobody reviews has the usual one of the
    /// machine.
    fn reviewer_settings(
        &self,
        request: &ReviewRequest,
    ) -> Result<(RunFile, RunSettings), Refused> {
        let file = self.file()?;
        let settings = match request.agents() {
            Some(ChosenAgents {
                profile: Some(name),
            }) => file.with(name).ok_or_else(|| Refused {
                why: WhyPutOff::NoAgents,
                failure: unknown_profile(&file, name),
            })?,
            None if self.reviewed => {
                let (policy, _) = self.now()?;
                let mut settings = policy.settings.clone();
                let own = hosts::agent_program(&policy.reviewer);
                settings.reviewer = own.map(|(name, _)| name.to_owned()).or(settings.reviewer);
                settings
            }
            Some(ChosenAgents { profile: None }) | None => file.settings.clone(),
        };
        Ok((file, settings))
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

    /// The run file as it is now.
    fn file(&self) -> Result<RunFile, Refused> {
        let dirs = GitDirs::at(&self.checkout).ok_or_else(|| Refused::not_ready(no_checkout()))?;
        run_file(&dirs).map_err(Refused::not_ready)
    }

    /// The run file as it is now, and how the run works by it with the `chosen` agents. A reviewer that no
    /// setting names was found for the agent before: it is named from here on, or another could be found for
    /// the next one.
    fn settings_of(&self, chosen: &ChosenAgents) -> Result<(RunFile, RunSettings), Refused> {
        let (policy, _) = self.now()?;
        let file = self.file()?;
        let Some(mut settings) = file.handed_over(&policy.settings, chosen) else {
            let missing = |name: &ProfileName| unknown_profile(&file, name);
            let failure = chosen.profile.as_ref().map_or_else(no_checkout, missing);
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

fn no_checkout() -> Failure {
    Failure::config("no_checkout", "The checkout of the run is gone.")
}

#[cfg(test)]
#[path = "takeover_tests.rs"]
mod tests;
