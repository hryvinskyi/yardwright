//! What only the machine of a run knows or can do, asked by the run's member in the browser: what its
//! programs printed, where its work can be looked at, which files that is in and which conflict with its
//! base, and the end of the work it left. The member asks here, a checkout that listens on that machine
//! is given the ask and answers it. To everybody else, an admin included, none of it exists.

use std::sync::Arc;

use yw_domain::ids::RunAskId;
use yw_domain::run::ask::{MachineAnswer, RunAsk, RunWant};
use yw_domain::run::{KeptRun, RunKey};

use crate::actor::Actor;
use crate::asks::{Asker, RunAsked, RunAsks};
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing, RunOrderRefused};
use crate::ports::{Clock, IdGen, Store};
use crate::use_cases::common::tracked_pull;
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
    /// on the run's machine, when the `yw` of all that do is too old for what is asked, and when the
    /// work of a run is to be deleted that is not over or whose pull request is open;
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
        match &want {
            RunWant::DeleteWork { .. } => its_work_may_go(&mut work, &kept).await?,
            RunWant::Outputs { .. }
            | RunWant::Trees
            | RunWant::OpenTree
            | RunWant::CloseTree
            | RunWant::Files { .. }
            | RunWant::Conflicts => {}
        }
        let heard = work.run_listeners_of(actor.project, actor.member).await?;
        drop(work);
        let there = Addressee::Machine(kept.report.machine);
        let listener = match &want {
            RunWant::Files { .. } => there.able(
                &heard,
                now,
                |one| one.names_files,
                |host| RunOrderRefused::FilesUnsupported { host },
            )?,
            RunWant::Conflicts | RunWant::DeleteWork { .. } => there.able(
                &heard,
                now,
                |one| one.begins_from,
                |host| RunOrderRefused::StartsUnsupported { host },
            )?,
            RunWant::Outputs { .. } | RunWant::Trees | RunWant::OpenTree | RunWant::CloseTree => {
                there.listening(&heard, now)?
            }
        };
        let listener = listener.checkout.clone();
        let id = RunAskId(self.ids.next());
        let asked = RunAsked {
            ask: RunAsk {
                id,
                run: kept.run,
                want,
            },
            token: actor.token.clone(),
        };
        self.asks.place(asker(actor), listener, asked, now);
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

/// That nothing still needs the work the run left on its machine, as far as the server knows. The
/// machine looks at the pull request itself before it deletes anything.
async fn its_work_may_go(work: &mut Work, run: &KeptRun) -> Result<(), AppError> {
    let project = work.project_id();
    let mut claims = Vec::new();
    for named in run.report.items.all() {
        claims.extend(work.claim(project, named.item).await?);
    }
    let shown = run.report.story.as_ref();
    let read = match shown.and_then(|story| tracked_pull(&story.pull)) {
        Some((repo, number)) => work.forge_pull(project, &repo, number).await?,
        None => None,
    };
    let read_open = read
        .filter(|seen| seen.pull.end.is_none())
        .map(|seen| seen.pull.updated_at);
    run.may_lose_its_work(&claims, read_open)
        .map_err(|stays| RunOrderRefused::of_work(stays, run.run.clone()).into())
}

/// Whose asks the caller's are.
pub(super) fn asker(actor: &Actor) -> Asker {
    Asker {
        project: actor.project,
        member: actor.member,
    }
}
