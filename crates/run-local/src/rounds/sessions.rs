//! The sessions of a run: where one begins, and what an agent in a new one is told of the work before
//! it.

use time::OffsetDateTime;

use yw_domain::run::agents::{ProfileName, RunAgent};
use yw_domain::run::setup::RunRole;
use yw_domain::run::wishes::{WishKind, WishKinds};
use yw_run::sessions::{RunSessions, SessionNumber, SessionNumberError};
use yw_run::{AgentKind, GoesOnIn, HandingOver, LastAccount, Run, State, Workplace};

use super::{Progress, Rounds};
use crate::settings::RunSettings;

/// What a person may ask for together with their words that is done here.
pub fn wishes_done() -> WishKinds {
    WishKind::all()
        .filter(|kind| match kind {
            WishKind::NewSession | WishKind::Agents | WishKind::Review | WishKind::Back => true,
        })
        .collect()
}

/// The agent that does the work of a run.
#[derive(Clone, Copy)]
pub struct Worker<'a> {
    /// The program it runs in.
    pub program: &'a dyn AgentKind,
    /// The settings that name it and hold its options.
    pub settings: &'a RunSettings,
}

impl Worker<'_> {
    /// It as others are told of it, with its profile; `None` when its names cannot be told.
    pub(super) fn named(&self) -> Option<(Option<ProfileName>, RunAgent)> {
        let agent = self.settings.implementer_profile.agent_in(self.program)?;
        let agents = self.settings.profile_of(RunRole::Implementer);
        Some((agents.cloned(), agent))
    }

    /// The sessions of a run whose first one it leads; `None` where its names cannot be told: others hear
    /// nothing of such a run's sessions.
    fn first_session(&self) -> Option<RunSessions> {
        let (agents, agent) = self.named()?;
        Some(RunSessions::begun(agents, agent, OffsetDateTime::now_utc()))
    }
}

/// The session in which an agent in the program `next` goes on after one in `before`, for a person who
/// asked for a new one or did not. No program goes on with the conversation of another.
pub fn goes_on_in(before: &dyn AgentKind, next: &dyn AgentKind, new_session: bool) -> GoesOnIn {
    if new_session || before.command() != next.command() {
        GoesOnIn::NewSession
    } else {
        GoesOnIn::SameSession
    }
}

impl Rounds<'_> {
    /// The agent that does the work of its runs.
    pub(super) fn worker(&self) -> Worker<'_> {
        Worker {
            program: self.implementer.program,
            settings: self.settings,
        }
    }

    /// Notes the session that the agent which is about to work or to answer does it in: the first one,
    /// also of a run whose agents an older yw started, and the next one where its person asked for
    /// that. Nothing begins at any other work, or in a run that can have no more sessions, and what they
    /// asked for waits.
    pub(super) fn begin_session(&self, progress: &mut Progress) {
        if !matches!(progress.run.state(), State::Implementing(_)) {
            return;
        }
        let worker = self.worker();
        if progress.hand_over(worker, worker).is_err() {
            tracing::debug!(
                "the run has as many sessions as it can have, and goes on in the last one"
            );
        }
        if progress.sessions.is_none() {
            progress.sessions = worker.first_session();
        }
        let session = progress.session_now();
        progress.run.agent_begins_in(session);
    }

    /// The files that the work of `run` at `place` changed so far, for an agent whose session was told
    /// nothing of it yet; `None` for any other, and where git does not say.
    pub(super) fn files_to_hand_over(&self, run: &Run, place: &Workplace) -> Option<Vec<String>> {
        run.given().handing_over?;
        // What comes into the branch stands in the tree by then, and is not the work of the run.
        let until = run.bringing().and(run.agent_head());
        match self.trees.changed_files(place, run.began_from(), until) {
            Ok(files) => Some(files),
            Err(error) => {
                let why = error.diagnostic();
                tracing::debug!(%why, "what the run changed so far could not be read");
                None
            }
        }
    }
}

#[cfg(test)]
#[path = "sessions_tests.rs"]
mod tests;

impl Progress {
    /// Does what the person of the run asked for with their words: the work that `before` did is `next`'s
    /// from here on, in a new session or in the one there is, and whoever is told of the run hears who
    /// leads it. A run that nobody worked on yet only has its first session still before it, and one that
    /// is asked for nothing stays as it is.
    ///
    /// # Errors
    /// [`SessionNumberError`] when that takes a new session and the run can have no more of them. It stays
    /// as it was.
    pub fn hand_over(
        &mut self,
        before: Worker<'_>,
        next: Worker<'_>,
    ) -> Result<(), SessionNumberError> {
        let Some(wish) = self.run.wish() else {
            return Ok(());
        };
        if self.sessions.is_none() && self.session.is_none() {
            self.run.wish_is_done(GoesOnIn::SameSession);
            return Ok(());
        }
        let goes_on = goes_on_in(before.program, next.program, wish.new_session());
        let mut sessions = self.sessions.clone().or_else(|| before.first_session());
        if let (Some(sessions), Some((agents, agent))) = (&mut sessions, next.named()) {
            match goes_on {
                GoesOnIn::SameSession => sessions.led_by(agents, agent),
                GoesOnIn::NewSession => {
                    sessions.begin_next(agents, agent, OffsetDateTime::now_utc())?;
                }
            }
        }
        match goes_on {
            GoesOnIn::SameSession => {}
            GoesOnIn::NewSession => self.leave_the_session(),
        }
        self.sessions = sessions;
        self.run.wish_is_done(goes_on);
        Ok(())
    }

    /// Puts what the agent's program told of the session by that one's number, for a run that may come back
    /// to it. The run is in none from here on.
    pub(super) fn leave_the_session(&mut self) {
        if let Some(session) = self.session.take() {
            self.left.insert(self.session_now(), session);
        }
    }

    /// The session that the run is in. That of a run whose sessions nobody can be told of is the first one.
    pub(super) fn session_now(&self) -> SessionNumber {
        let sessions = self.sessions.as_ref();
        sessions.map_or(SessionNumber::FIRST, RunSessions::current)
    }

    /// The work before a session that was told nothing of it yet, with the files it `changed` and what
    /// was last said of it; `None` for a session that knows it.
    pub(super) fn handing_over<'a>(
        &'a self,
        changed: Option<&'a [String]>,
    ) -> Option<HandingOver<'a>> {
        self.run.given().handing_over.map(|before| HandingOver {
            changed,
            account: LastAccount {
                title: &self.title,
                why: &self.why,
                changes: &self.changes,
                summary: &self.summary,
                assumptions: &self.assumptions,
                reply: &self.reply,
            },
            ..before
        })
    }
}
