//! What a member says to the agent of a run of theirs while the run is under way. It waits here until
//! the process at the run's work asks for it between two pieces of work and has written it down. To
//! everybody else, an admin included, none of it exists.

use std::sync::Arc;

use yw_domain::item::SendingKey;
use yw_domain::run::words::{KeptWords, SaidToRun, WordsStand, decide_taking_back, decide_words};
use yw_domain::run::{KeptRun, RunKey};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing, RunWordsRefused};
use crate::ports::{Clock, EventNotifier, Store};
use crate::work::Work;

/// Keeps what is said to runs until they have it.
pub struct RunWordsKept {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl RunWordsKept {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Keeps `said` for the caller's run, in place of the words `instead_of` names. The same sending
    /// repeated after a lost answer changes nothing.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a run nobody reported
    /// and for another member's, in the same words; [`AppError::RunWords`] when the run is over,
    /// waits for an answer, has not heard what was said before, or has heard what was to be
    /// replaced; [`AppError::ProjectMoved`] when the project moved to another server;
    /// [`AppError::Store`] when the store fails.
    pub async fn say(
        &self,
        actor: &Actor,
        run: RunKey,
        said: SaidToRun,
        instead_of: Option<&SendingKey>,
    ) -> Result<(), AppError> {
        let (mut work, kept) = self.own_run(actor, run).await?;
        let last = work.run_words(actor.project, &kept.run).await?;
        let state = kept.report.standing.state;
        let now = self.clock.now();
        let is_new = decide_words(state, last.as_ref(), &said, instead_of, now)
            .map_err(|refused| RunWordsRefused::of(refused, kept.run.clone()))?;
        if is_new {
            let words = KeptWords {
                said,
                said_at: now,
                stand: WordsStand::Waiting,
            };
            work.save_run_words(actor.project, &kept.run, &words)
                .await?;
            work.commit(&*self.notifier).await?;
        }
        Ok(())
    }

    /// Takes back what the caller said under `key`, unless the run has it. Taken back again, it
    /// changes nothing.
    ///
    /// # Errors
    /// Those of [`Self::say`]; [`RunWordsRefused::Taken`] when the run has it.
    pub async fn take_back(
        &self,
        actor: &Actor,
        run: RunKey,
        key: &SendingKey,
    ) -> Result<(), AppError> {
        let (mut work, kept) = self.own_run(actor, run).await?;
        let last = work.run_words(actor.project, &kept.run).await?;
        let state = kept.report.standing.state;
        let is_there = decide_taking_back(state, last.as_ref(), key, self.clock.now())
            .map_err(|refused| RunWordsRefused::of(refused, kept.run.clone()))?;
        if is_there {
            work.delete_run_words(actor.project, &kept.run).await?;
            work.commit(&*self.notifier).await?;
        }
        Ok(())
    }

    /// What waits to be heard by the caller's run. Reading it changes nothing: it stays the caller's
    /// to change and to take back.
    ///
    /// # Errors
    /// Those of [`Self::hand_over`].
    pub async fn waiting(&self, actor: &Actor, run: RunKey) -> Result<Option<SaidToRun>, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let kept = own(&mut work, actor, run).await?;
        let last = work.run_words(actor.project, &kept.run).await?;
        Ok(last.filter(KeptWords::wait).map(|words| words.said))
    }

    /// Gives what waits to the process at the work of the caller's run, which alone asks for it.
    /// Until that says it has the words, it is given the same again.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a run nobody reported
    /// and for another member's, in the same words; [`AppError::Store`] when the store fails.
    pub async fn hand_over(
        &self,
        actor: &Actor,
        run: RunKey,
    ) -> Result<Option<SaidToRun>, AppError> {
        let (mut work, kept) = self.own_run(actor, run).await?;
        let last = work.run_words(actor.project, &kept.run).await?;
        let Some(mut words) = last.filter(KeptWords::wait) else {
            return Ok(None);
        };
        words.stand = WordsStand::Asked(self.clock.now());
        work.save_run_words(actor.project, &kept.run, &words)
            .await?;
        work.commit(&*self.notifier).await?;
        Ok(Some(words.said))
    }

    /// Notes that the run has written down the words under `key`. Said again, it changes nothing.
    ///
    /// # Errors
    /// Those of [`Self::hand_over`].
    pub async fn heard(
        &self,
        actor: &Actor,
        run: RunKey,
        key: &SendingKey,
    ) -> Result<(), AppError> {
        let (mut work, kept) = self.own_run(actor, run).await?;
        let last = work.run_words(actor.project, &kept.run).await?;
        if let Some(mut words) = last.filter(|words| words.wait() && words.said.key == *key) {
            words.stand = WordsStand::Heard(self.clock.now());
            work.save_run_words(actor.project, &kept.run, &words)
                .await?;
            work.commit(&*self.notifier).await?;
        }
        Ok(())
    }

    /// The run of that key, when it is the caller's, in a transaction that can change what is said
    /// to it.
    async fn own_run(&self, actor: &Actor, run: RunKey) -> Result<(Work, KeptRun), AppError> {
        actor.require_person()?;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let kept = own(&mut work, actor, run).await?;
        Ok((work, kept))
    }
}

/// The run of that key, when it is the caller's.
async fn own(work: &mut Work, actor: &Actor, run: RunKey) -> Result<KeptRun, AppError> {
    work.reported_run(actor.project, &run)
        .await?
        .filter(|kept| kept.member == actor.member)
        .ok_or(AppError::NotFound(Missing::Run(run)))
}
