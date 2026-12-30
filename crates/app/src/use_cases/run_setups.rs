//! How the runs of a member's machine work, shown to that member in the browser and changed from
//! there, which files a checkout of theirs has, and what a run can begin from in it. All of it lies on
//! the machine, so a checkout that listens there is asked, and nothing of it is stored here. To
//! everybody else, an admin included, the checkout does not exist.

use std::sync::Arc;

use yw_domain::ids::SetupAskId;
use yw_domain::run::setup::{SetupAnswer, SetupAsk, SetupWant};
use yw_domain::session::CheckoutToken;

use crate::actor::Actor;
use crate::asks::{SetupAsked, SetupAsks};
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing, RunOrderRefused};
use crate::ports::{Clock, IdGen, Store};
use crate::use_cases::authenticate::is_in_use;
use crate::use_cases::run_asking::asker;
use crate::work::Work;

/// Passes on what a member asks of the setup of their machine, and what it answers.
pub struct RunSetups {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    asks: Arc<SetupAsks>,
}

impl RunSetups {
    /// Builds the use case. `asks` are those the listening checkouts are given.
    pub fn new(deps: &Dependencies, asks: Arc<SetupAsks>) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            asks,
        }
    }

    /// Asks a checkout of the caller's that listens for what `want` says. The answer is there for
    /// [`Self::read`] once the checkout gave it.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::ProjectMoved`] when the project moved
    /// to another server, which its machines listen to; [`AppError::RunOrder`] when no such checkout
    /// of the caller's listens, and when its `yw` cannot answer; [`AppError::Store`] when the store
    /// fails.
    pub async fn ask(
        &self,
        actor: &Actor,
        checkout: CheckoutToken,
        want: SetupWant,
    ) -> Result<SetupAskId, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        work.require_here().await?;
        let heard = work.run_listeners_of(actor.project, actor.member).await?;
        drop(work);
        let listener = heard.into_iter().find(|one| one.checkout == checkout);
        let Some(listener) = listener.filter(|one| one.is_listening(now)) else {
            return Err(RunOrderRefused::NobodyListens { host: None }.into());
        };
        let host = listener.machine.host;
        let (is_able, too_old) = match &want {
            SetupWant::Files { .. } => (
                listener.names_files,
                RunOrderRefused::FilesUnsupported { host },
            ),
            SetupWant::Starts { .. } => (
                listener.begins_from,
                RunOrderRefused::StartsUnsupported { host },
            ),
            SetupWant::Read | SetupWant::Change { .. } | SetupWant::Sealed { .. } => (
                listener.shows_setup,
                RunOrderRefused::SetupUnsupported { host },
            ),
        };
        if !is_able {
            return Err(too_old.into());
        }
        let id = SetupAskId(self.ids.next());
        let asked = SetupAsked {
            ask: SetupAsk {
                id,
                checkout: checkout.clone(),
                want,
            },
            token: actor.token.clone(),
        };
        self.asks.place(asker(actor), checkout, asked, now);
        Ok(id)
    }

    /// Takes what the caller's checkout answers. Said again, it changes nothing.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] when nobody waits for the
    /// answer: the ask is gone, is another member's or was never there, or it asks for something
    /// else.
    pub fn answer(
        &self,
        actor: &Actor,
        checkout: &CheckoutToken,
        id: SetupAskId,
        answer: SetupAnswer,
    ) -> Result<(), AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        if self.asks.answer(asker(actor), checkout, id, answer, now) {
            Ok(())
        } else {
            Err(AppError::NotFound(Missing::SetupAsk(id)))
        }
    }

    /// What the checkout answered to an ask of the caller's; `None` while it did not.
    ///
    /// # Errors
    /// [`AppError::NotFound`] as for [`Self::answer`].
    pub fn read(
        &self,
        actor: &Actor,
        checkout: &CheckoutToken,
        id: SetupAskId,
    ) -> Result<Option<SetupAnswer>, AppError> {
        let now = self.clock.now();
        self.asks
            .read(asker(actor), checkout, id, now)
            .ok_or(AppError::NotFound(Missing::SetupAsk(id)))
    }

    /// Forgets the asks that are gone, and with them what the machines answered. How many those were.
    pub fn forget(&self) -> usize {
        self.asks.forget(self.clock.now())
    }
}

/// Those of `asked` whose member still has the token they asked with. A token is replaced because
/// somebody else may have it, and what they asked would stay in a file.
pub(super) async fn still_meant(
    work: &mut Work,
    actor: &Actor,
    asked: Vec<SetupAsked>,
) -> Result<Vec<SetupAsk>, AppError> {
    let mut meant = Vec::new();
    for SetupAsked { ask, token } in asked {
        if is_in_use(work, actor.member, &token).await? {
            meant.push(ask);
        }
    }
    Ok(meant)
}
