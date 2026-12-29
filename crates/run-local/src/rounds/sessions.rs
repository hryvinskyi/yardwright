//! The sessions of a run: where one begins, and what an agent in a new one is told of the work before
//! it.

use time::OffsetDateTime;

use yw_domain::run::wishes::{WishKind, WishKinds};
use yw_run::sessions::RunSessions;
use yw_run::{GoesOnIn, HandingOver, LastAccount, Run, State, Workplace};

use super::{Progress, Rounds};

/// What a person may ask for together with their words that [`Rounds`] do.
pub fn wishes_done() -> WishKinds {
    std::iter::once(WishKind::NewSession).collect()
}

impl Rounds<'_> {
    /// Notes the session that the agent which is about to work or to answer does it in: the first one,
    /// also of a run whose agents an older yw started, and the next one where its person asked for
    /// that. Nothing begins at any other work, or in a run that can have no more sessions, and what they
    /// asked for waits.
    pub(super) fn begin_session(&self, progress: &mut Progress) {
        if !matches!(progress.run.state(), State::Implementing(_)) {
            return;
        }
        let nobody_worked = progress.sessions.is_none() && progress.session.is_none();
        if progress.sessions.is_none() {
            progress.sessions = self.first_session();
        }
        let wish = progress.run.wish();
        if !wish.is_some_and(|wish| wishes_done().cover(wish)) {
            return;
        }
        if nobody_worked {
            progress.run.wish_is_done(GoesOnIn::SameSession);
        } else if self.note_next(&mut progress.sessions) {
            progress.session = None;
            progress.run.wish_is_done(GoesOnIn::NewSession);
        } else {
            tracing::debug!(
                "the run has as many sessions as it can have, and goes on in the last one"
            );
        }
    }

    /// The sessions of a run whose agent begins now; `None` for one whose names cannot be told, of
    /// which others hear nothing.
    fn first_session(&self) -> Option<RunSessions> {
        let profile = &self.settings.implementer_profile;
        let agent = profile.agent_in(self.implementer.program)?;
        let agents = self.settings.profile.clone();
        Some(RunSessions::begun(agents, agent, OffsetDateTime::now_utc()))
    }

    /// Notes the next of `sessions`. Whether it may begin: a run whose sessions nobody is told of has
    /// none to count.
    fn note_next(&self, sessions: &mut Option<RunSessions>) -> bool {
        let profile = &self.settings.implementer_profile;
        let (Some(sessions), Some(agent)) = (sessions, profile.agent_in(self.implementer.program))
        else {
            return true;
        };
        let agents = self.settings.profile.clone();
        sessions
            .begin_next(agents, agent, OffsetDateTime::now_utc())
            .is_ok()
    }

    /// The files that the work of `run` at `place` changed so far, for an agent whose session was told
    /// nothing of it yet; `None` for any other, and where git does not say.
    pub(super) fn files_to_hand_over(&self, run: &Run, place: &Workplace) -> Option<Vec<String>> {
        run.given().handing_over?;
        // What comes into the branch stands in the tree by then, and is not the work of the run.
        let until = run.bringing().and(run.agent_head());
        match self.trees.changed_files(place, until) {
            Ok(files) => Some(files),
            Err(error) => {
                let why = error.diagnostic();
                tracing::debug!(%why, "what the run changed so far could not be read");
                None
            }
        }
    }
}

impl Progress {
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
