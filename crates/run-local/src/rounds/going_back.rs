//! A run that goes back to an earlier place: the work in its tree is saved, the return is written down,
//! the files are brought back by a commit, and only then what was done. A process that falls on the way
//! leaves enough for the next one to end the same return.

use std::io;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::run::sessions::{PutOff, RunSession, RunSessions, SessionNumber};
use yw_domain::run::turns::{FilesWentBack, GoBackTo};
use yw_run::{BackRequest, GoesOnIn, PutBack, Run, Spent, Step};

use super::ends::{apply, tree_failure};
use super::{Progress, Rounds, Worker};

use crate::trees::{GoneBack, TreeError};
use crate::way_back::{going_back, way_back};

/// Where a return left the files of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Landed {
    /// What became of them.
    pub files: FilesWentBack,
    /// The commit that holds them, where the run goes on from.
    pub commit: CommitSha,
}

/// Who goes on with a run that has its files where it goes back to, or that could not have them.
pub(super) enum WentOn {
    /// Whoever is at its work now.
    Here,
    /// The agent of the turn that it goes back to, which is not the one at its work.
    WithAnother,
}

impl Rounds<'_> {
    /// Has the run go back as its person asks with `request`, once the work in its tree is saved, and
    /// `save`s it with that, or with its failure where that work cannot be saved: it does not know the words
    /// then. Whether it did either: when it did not, nothing is changed, and what others are told of the
    /// reason is noted.
    pub(super) fn is_to_go_back(
        &self,
        progress: &mut Progress,
        request: BackRequest,
        issues: &[u64],
        save: &mut dyn FnMut(&Progress) -> io::Result<()>,
    ) -> io::Result<bool> {
        let Some(place) = progress.run.workplace().cloned() else {
            return Ok(false);
        };
        let to = match way_back(
            self.trees,
            &progress.run,
            progress.sessions.as_ref(),
            &request,
        ) {
            Ok(to) => to,
            Err(error) => {
                let key = request.said().key.clone();
                progress.puts_off(error.why().map(|why| PutOff { key, why }));
                return Ok(false);
            }
        };
        if let Some(began_at) = progress.run.agent_head() {
            // An agent that was cut off may have moved the branch by itself, which ends the run.
            if self.trees.head(&place).ok().as_ref() != Some(began_at) {
                return Ok(false);
            }
            // A process that falls once the work in the tree is committed must not take that for a commit
            // of the agent. What the agent took is counted before it is let go of.
            progress.run.mark_agent_in_flight();
            progress.run.mark_agent_returned();
            save(progress)?;
        }
        let step = match going_back(self.trees, &place, request, to, issues) {
            Ok(going) => Step::GoesBack(Box::new(going)),
            Err(error) => tree_failure(error),
        };
        progress.run = apply(&progress.run, step, Spent::default());
        save(progress)?;
        Ok(true)
    }

    /// Ends the return that the run wrote down, however far an earlier process came with it, and `save`s
    /// what was done. The agent of the turn it goes back to goes on with it, and where that is not the one
    /// at work here the return stays written down for whoever brings that agent.
    pub(super) fn goes_back(
        &self,
        progress: &mut Progress,
        save: &mut dyn FnMut(&Progress) -> io::Result<()>,
    ) -> io::Result<WentOn> {
        match self.bring_back(progress) {
            Ok(landed) => {
                progress.landed = landed;
                if progress.returns_to(self.worker()).is_some() {
                    save(progress)?;
                    return Ok(WentOn::WithAnother);
                }
                progress.went_back(self.worker(), OffsetDateTime::now_utc());
            }
            Err(error) => {
                // With something in the way nothing is changed, and its person can clear it.
                let step = if matches!(error, TreeError::InTheWay(_)) {
                    Step::HeldUp(error.diagnostic().into_owned())
                } else {
                    tree_failure(error)
                };
                progress.run = apply(&progress.run, step, Spent::default());
            }
        }
        save(progress)?;
        Ok(WentOn::Here)
    }

    /// Where the files are once they are what the return that is written down has them be.
    fn bring_back(&self, progress: &Progress) -> Result<Option<Landed>, TreeError> {
        let (Some(going), Some(place)) = (progress.run.going_back(), progress.run.workplace())
        else {
            return Ok(None);
        };
        let from = &going.from;
        let landed = |files, commit| Some(Landed { files, commit });
        let Some(PutBack { to, message }) = &going.put_back else {
            return Ok(landed(FilesWentBack::Kept, from.clone()));
        };
        Ok(match self.trees.go_back_to(place, from, to, message)? {
            GoneBack::By(commit) => landed(FilesWentBack::Brought, commit),
            GoneBack::AlreadyThere => landed(FilesWentBack::Same, from.clone()),
        })
    }
}

impl Progress {
    /// The session of the turn that the run is to go back to, when its agent is not this `worker`: that
    /// agent ends the return. `None` when the worker does, also where nobody can name the agents.
    pub fn returns_to(&self, worker: Worker<'_>) -> Option<&RunSession> {
        let to = self.run.going_back()?.request.back().to;
        led_by_another(&self.run, self.sessions.as_ref()?, to, worker)
    }

    /// Writes down the return that the run was to make, whose files are there, `at` this moment. The
    /// `worker` goes on: in the session of the turn that the run went back to while nothing came after it
    /// there, and otherwise in a new one.
    pub fn went_back(&mut self, worker: Worker<'_>, at: OffsetDateTime) {
        let Some(going) = self.run.going_back() else {
            return;
        };
        let session = self.run.session_after(going.request.back().to);
        self.run = apply(&self.run, Step::WentBack { at }, Spent::default());
        self.leave_the_session();
        match session {
            Some(number) => self.come_back_to(number, worker),
            None => self.begin_session_of(worker, at),
        }
        // A program that told nothing of the session to go on with begins another one.
        if self.session.is_none() {
            self.run.wish_is_done(GoesOnIn::NewSession);
        }
    }

    fn come_back_to(&mut self, number: SessionNumber, worker: Worker<'_>) {
        self.session = self.left.remove(&number);
        let sessions = self.sessions.take();
        self.sessions = sessions.map(|sessions| {
            let mut sessions = in_session(number, sessions);
            if let Some((agents, agent)) = worker.named() {
                sessions.led_by(agents, agent);
            }
            sessions
        });
    }

    fn begin_session_of(&mut self, worker: Worker<'_>, at: OffsetDateTime) {
        if let (Some(sessions), Some((agents, agent))) = (&mut self.sessions, worker.named())
            && let Err(error) = sessions.begin_next(agents, agent, at)
        {
            tracing::debug!(%error, "the new session has the number of the last one");
        }
    }
}

/// The session of the turn that the talk of `run` ended with at the place `to`, when its agent is not this
/// `worker`; `None` when it is, also where nobody can name the agents.
pub fn led_by_another<'a>(
    run: &Run,
    sessions: &'a RunSessions,
    to: GoBackTo,
    worker: Worker<'_>,
) -> Option<&'a RunSession> {
    let number = run.session_at(to)?;
    let mut sessions = sessions.all().iter();
    let session = sessions.find(|session| session.number == number)?;
    let (agents, agent) = worker.named()?;
    (session.agents != agents || session.agent != agent).then_some(session)
}

/// `sessions` of a run that works in the one numbered `number` again.
fn in_session(number: SessionNumber, sessions: RunSessions) -> RunSessions {
    let again = RunSessions::new(number, sessions.all().to_vec());
    match again {
        Ok(again) => again
            .taking(sessions.takes().clone())
            .putting_off(sessions.put_off().cloned())
            .with_turns(sessions.turns().clone()),
        Err(_) => sessions,
    }
}
