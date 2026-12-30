//! What only the machine of a run knows or can do, asked by the run's member in the browser: what its
//! programs printed, where its work can be looked at, and which files that is in. The member asks here,
//! a checkout that listens on that machine is given the ask and answers it. To everybody else, an admin
//! included, none of it exists.

use std::sync::Arc;

use yw_domain::ids::RunAskId;
use yw_domain::run::RunKey;
use yw_domain::run::ask::{MachineAnswer, RunAsk, RunWant};

use crate::actor::Actor;
use crate::asks::{Asker, RunAsks};
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing};
use crate::ports::{Clock, IdGen, Store};
use crate::use_cases::run_orders::Addressee;
use crate::use_cases::run_steps::own_run;
use crate::work::Work;

/// Passes on what a member asks of the machine of a run, and what it answers.
pub struct RunAsking {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    asks: Arc<RunAsks>,
}

impl RunAsking {
    /// Builds the use case. `asks` are those the listening checkouts are given.
    pub fn new(deps: &Dependencies, asks: Arc<RunAsks>) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            asks,
        }
    }

    /// Asks the machine of the caller's run for what `want` says. The answer is there for
    /// [`Self::read`] once the machine gave it.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a run nobody reported
    /// and for another member's, in the same words; [`AppError::RunOrder`] when no checkout listens
    /// on the run's machine, and when none of those that do can name files that are asked for;
    /// [`AppError::Store`] when the store fails.
    pub async fn ask(
        &self,
        actor: &Actor,
        run: RunKey,
        want: RunWant,
    ) -> Result<RunAskId, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let kept = own_run(&mut work, actor, run).await?;
        let heard = work.run_listeners_of(actor.project, actor.member).await?;
        drop(work);
        let there = Addressee::Machine(kept.report.machine);
        let listener = match &want {
            RunWant::Files { .. } => there.naming_files(&heard, now)?,
            RunWant::Outputs { .. }
            | RunWant::Trees
            | RunWant::OpenTree
            | RunWant::CloseTree
            | RunWant::Conflicts
            | RunWant::DeleteWork { .. } => there.listening(&heard, now)?,
        };
        let listener = listener.checkout.clone();
        let id = RunAskId(self.ids.next());
        let ask = RunAsk {
            id,
            run: kept.run,
            want,
        };
        self.asks.place(asker(actor), listener, ask, now);
        Ok(id)
    }

    /// Takes what the machine of the caller's run answers. Said again, it changes nothing.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] when nobody waits for the
    /// answer: the ask is gone, is another member's or was never there, or it asks for something
    /// else.
    pub fn answer(
        &self,
        actor: &Actor,
        run: &RunKey,
        id: RunAskId,
        answer: MachineAnswer,
    ) -> Result<(), AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        if self.asks.answer(asker(actor), run, id, answer, now) {
            Ok(())
        } else {
            Err(AppError::NotFound(Missing::RunAsk(id)))
        }
    }

    /// What the machine answered to an ask of the caller's; `None` while it did not.
    ///
    /// # Errors
    /// [`AppError::NotFound`] as for [`Self::answer`].
    pub fn read(
        &self,
        actor: &Actor,
        run: &RunKey,
        id: RunAskId,
    ) -> Result<Option<MachineAnswer>, AppError> {
        let now = self.clock.now();
        self.asks
            .read(asker(actor), run, id, now)
            .ok_or(AppError::NotFound(Missing::RunAsk(id)))
    }

    /// Forgets the asks that are gone, and with them what the machines answered. How many those were.
    pub fn forget(&self) -> usize {
        self.asks.forget(self.clock.now())
    }
}

/// Whose asks the caller's are.
pub(super) fn asker(actor: &Actor) -> Asker {
    Asker {
        project: actor.project,
        member: actor.member,
    }
}
