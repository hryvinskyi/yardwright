//! The process of an order: it holds the order for as long as it lives, and says once how it went.

use std::cell::{Cell, RefCell};
use std::path::Path;

use yw_domain::run::order::ItemDigest;
use yw_domain::run::start_point::StartsFrom;
use yw_run::RunKey;

use super::dir::{Hold, OrderDir, WORD};
use super::said::{Refusal, places};
use super::{Wanted, Word};
use crate::context::Context;
use crate::failure::Failure;

/// An order this process carries out, for as long as it lives.
#[derive(Debug)]
pub(in crate::commands::run) struct Carrying {
    dir: OrderDir,
    wanted: Wanted,
    /// Kept here too: the order is cleared away once its word was read.
    said: Cell<bool>,
    /// Why the work is about to end, in words better than those it ends with.
    because: RefCell<Option<Refusal>>,
    _hold: Hold,
}

impl Carrying {
    /// Takes the order at `path` on; none when another process has it, or its word is said.
    ///
    /// # Errors
    /// A [`Failure`] when there is no order there.
    pub(in crate::commands::run) fn begin(path: &Path) -> Result<Option<Self>, Failure> {
        let dir = OrderDir::at(path.to_owned());
        let unreadable = || {
            Failure::config(
                "no_run_order",
                "There is no order here to carry out; yw run listen starts this command itself.",
            )
        };
        let hold = dir.hold().map_err(|error| {
            tracing::debug!(%error, "the order could not be held");
            unreadable()
        })?;
        let Some(hold) = hold else {
            return Ok(None);
        };
        // In this order: an order that was answered for is cleared away before its word is.
        if dir.path().join(WORD).exists() {
            return Ok(None);
        }
        let wanted = dir.kept().ok_or_else(unreadable)?.wanted;
        Ok(Some(Self {
            dir,
            wanted,
            said: Cell::new(false),
            because: RefCell::default(),
            _hold: hold,
        }))
    }

    /// The run it is about.
    pub(in crate::commands::run) fn run(&self) -> &RunKey {
        self.wanted.run()
    }

    /// Whether it is to begin a run, and not about one there is.
    pub(in crate::commands::run) fn begins(&self) -> bool {
        match self.wanted {
            Wanted::Start { .. } => true,
            Wanted::Stop { .. }
            | Wanted::Resume { .. }
            | Wanted::BringInBase { .. }
            | Wanted::Publish { .. }
            | Wanted::Retarget { .. }
            | Wanted::GoOnFrom { .. } => false,
        }
    }

    /// Where the run it begins is to begin; none for its base.
    pub(in crate::commands::run) fn begins_from(&self) -> Option<&StartsFrom> {
        match &self.wanted {
            Wanted::Start { from, .. } => from.as_deref(),
            Wanted::Stop { .. }
            | Wanted::Resume { .. }
            | Wanted::BringInBase { .. }
            | Wanted::Publish { .. }
            | Wanted::Retarget { .. }
            | Wanted::GoOnFrom { .. } => None,
        }
    }

    /// Checks that an item which now `says` this says what it said to the member who asked for a run
    /// of it: the agent works by that text.
    ///
    /// # Errors
    /// The [`Failure`] the server refuses such a run with.
    pub(in crate::commands::run) fn unchanged(
        &self,
        says: Option<&ItemDigest>,
    ) -> Result<(), Failure> {
        match &self.wanted {
            Wanted::Start { seen, .. } if says != Some(seen) => Err(Failure::refused(
                "run_item_changed",
                "The item changed after you read it for this run, so the run was not started; look at the item and ask again.",
            )),
            Wanted::Start { .. }
            | Wanted::Stop { .. }
            | Wanted::Resume { .. }
            | Wanted::BringInBase { .. }
            | Wanted::Publish { .. }
            | Wanted::Retarget { .. }
            | Wanted::GoOnFrom { .. } => Ok(()),
        }
    }

    /// Says that the order was carried out.
    pub(in crate::commands::run) fn begun(&self) {
        self.say(&Word::Begun);
    }

    /// Says how an order to stop its run went: the process at the run may need longer to end it than
    /// it was waited for.
    pub(in crate::commands::run) fn stopped(&self, is_stopped: bool) {
        if is_stopped {
            self.begun();
        } else {
            self.refused(format!(
                "Run {} was asked to stop and is not stopped yet; yw run status on that machine shows how it stands.",
                self.run()
            ));
        }
    }

    /// Says that it was not, and why. A word that was said stands.
    pub(in crate::commands::run) fn refused(&self, refusal: impl Into<Refusal>) {
        self.say(&Word::refused(refusal));
    }

    /// Whether how it went is said.
    pub(in crate::commands::run) fn is_said(&self) -> bool {
        self.said.get()
    }

    /// Notes why the work ends, for [`Self::why`].
    pub(in crate::commands::run) fn because(&self, refusal: Refusal) {
        self.because.replace(Some(refusal));
    }

    /// Why the work ends, when that was noted.
    pub(in crate::commands::run) fn why(&self) -> Option<Refusal> {
        self.because.borrow().clone()
    }

    fn say(&self, word: &Word) {
        if !self.said.replace(true)
            && let Err(error) = self.dir.say(word)
        {
            // Whoever listens finds the process gone and says what the run shows.
            tracing::debug!(%error, "how an order went could not be written");
        }
    }
}

/// Carries out the order at `path`: `work` does what it asks, and may say how that went. Otherwise
/// its end says it: a failure in one sentence, and an end without one that the order was carried
/// out. Does nothing when the order has a process or a word already.
///
/// # Errors
/// The failure of `work`; a [`Failure`] when there is no order there.
pub(in crate::commands::run) async fn carry_out(
    path: &Path,
    ctx: &Context,
    work: impl AsyncFnOnce(&Carrying) -> Result<(), Failure>,
) -> Result<(), Failure> {
    let Some(carrying) = Carrying::begin(path)? else {
        return Ok(());
    };
    let done = work(&carrying).await;
    match &done {
        Ok(()) => carrying.begun(),
        Err(failure) => carrying.refused(Refusal::of(failure, &places(ctx))),
    }
    done
}
