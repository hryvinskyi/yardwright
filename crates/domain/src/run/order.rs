//! What a member asks of their own machine from the browser: to start a run, to stop one, to have
//! one go on, or to bring its base into its branch. An order that was carried out is deleted, so one
//! that is kept waits for its machine, is being carried out there, or was refused.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::{Duration, OffsetDateTime};

use super::agents::ProfileName;
use super::listener::{RunListener, RunMachine};
use super::pipeline::PipelineName;
use super::{KeptRun, RunKey, RunReason, RunState};
use crate::area::QualifiedArea;
use crate::claim::Claim;
use crate::ids::{ItemId, MemberId, RunOrderId};
use crate::radar::BranchName;
use crate::session::{CheckoutToken, HostName};
use crate::text::string_value;

/// What an item says to do: the SHA-256 of its title, its summary, the areas it will probably touch
/// and which files it has of its own, in 64 lowercase hexadecimal digits. An agent acts on them, so
/// a run begins only while the item says what it said to the person who asked for the run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ItemDigest(String);

/// Why a text is no digest of an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a digest of an item is 64 lowercase hexadecimal digits")]
pub struct ItemDigestError;

impl ItemDigest {
    /// Parses a digest as stored.
    ///
    /// # Errors
    /// [`ItemDigestError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, ItemDigestError> {
        let hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
        if text.len() == 64 && text.bytes().all(hex) {
            Ok(Self(text.to_owned()))
        } else {
            Err(ItemDigestError)
        }
    }
}

string_value!(ItemDigest, ItemDigestError);

/// What is asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    /// A run of an item begins.
    Start {
        /// The item.
        item: ItemId,
        /// The areas the run is to claim.
        areas: BTreeSet<QualifiedArea>,
        /// What the item said to the member who asked.
        seen: ItemDigest,
        /// The branch the run is to work from; `None` for the one its machine's settings name.
        base: Option<BranchName>,
        /// The profile whose agents are to do the work; `None` for those its machine gives a run
        /// that names none.
        profile: Option<ProfileName>,
        /// The pipeline the run is to follow; `None` for the one its machine chooses.
        pipeline: Option<PipelineName>,
    },
    /// A run stops.
    Stop {
        /// The run.
        run: RunKey,
    },
    /// A run that rests goes on.
    Resume {
        /// The run.
        run: RunKey,
    },
    /// A run whose pull request waits for its member brings into its branch what the base got
    /// meanwhile.
    BringInBase {
        /// The run.
        run: RunKey,
    },
}

impl Wanted {
    /// The run it is about; `None` for a start, whose run there is not yet.
    pub const fn run(&self) -> Option<&RunKey> {
        match self {
            Self::Start { .. } => None,
            Self::Stop { run } | Self::Resume { run } | Self::BringInBase { run } => Some(run),
        }
    }
}

/// What has become of an order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrderState {
    /// Its machine has not taken it.
    Waiting,
    /// Its machine took it, and has not said how it went.
    Taken {
        /// When.
        at: OffsetDateTime,
        /// The key of the run it begins; `None` for an order about a run there is.
        run: Option<RunKey>,
    },
    /// It was not carried out.
    Refused {
        /// Since when.
        at: OffsetDateTime,
        /// Why, for its member to read.
        why: RunReason,
    },
}

/// One thing a member asked of one of their checkouts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOrder {
    /// Its id, never given to another order: a machine knows by it what it carried out already.
    pub id: RunOrderId,
    /// The member: the only one who sees it, and on whose machine it is carried out.
    pub member: MemberId,
    /// The checkout it is for.
    pub listener: CheckoutToken,
    /// The name of the machine that checkout is on.
    pub host: HostName,
    /// What is asked.
    pub wanted: Wanted,
    /// When.
    pub placed_at: OffsetDateTime,
    /// What has become of it.
    pub state: OrderState,
}

/// Where an order stands at one moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OrderStanding {
    /// It waits for its machine.
    Waiting,
    /// Its machine did not take it in time, and nobody will.
    Lapsed,
    /// Its machine is carrying it out.
    Taken,
    /// Its machine took it and did not say in time how it went.
    Unheard,
    /// It was not carried out.
    Refused,
}

impl OrderStanding {
    /// The stable name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Lapsed => "lapsed",
            Self::Taken => "taken",
            Self::Unheard => "unheard",
            Self::Refused => "refused",
        }
    }
}

/// Why nothing was done to an order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderRefusal {
    /// It is not this checkout's to take or to answer, or no longer.
    Gone,
    /// Taking it needs the key of the run it begins, or has no use for one.
    Key,
    /// One that asks the same, or the opposite, is still open.
    Open,
    /// Its machine is carrying it out.
    Taken,
}

impl RunOrder {
    /// How long an order waits for its machine to take it.
    pub const WAITS: Duration = Duration::hours(12);

    /// How long the machine that took an order has to say how it went. A repeated request to take
    /// it goes through for as long.
    pub const ANSWERS: Duration = Duration::minutes(10);

    /// Where it stands at `now`.
    pub fn standing(&self, now: OffsetDateTime) -> OrderStanding {
        match &self.state {
            OrderState::Waiting if now - self.placed_at < Self::WAITS => OrderStanding::Waiting,
            OrderState::Waiting => OrderStanding::Lapsed,
            OrderState::Taken { at, .. } if now - *at < Self::ANSWERS => OrderStanding::Taken,
            OrderState::Taken { .. } => OrderStanding::Unheard,
            OrderState::Refused { .. } => OrderStanding::Refused,
        }
    }

    /// Whether it waits to be carried out or is being.
    pub fn is_open(&self, now: OffsetDateTime) -> bool {
        match self.standing(now) {
            OrderStanding::Waiting | OrderStanding::Taken => true,
            OrderStanding::Lapsed | OrderStanding::Unheard | OrderStanding::Refused => false,
        }
    }

    /// Gives the order to `by`, which begins `run` for it when it is a start. The same request made
    /// again goes through and changes nothing, since its first answer may have been lost.
    ///
    /// # Errors
    /// [`OrderRefusal::Key`] when a start comes without a key yw made or another order with one;
    /// [`OrderRefusal::Gone`] when it is another checkout's, nobody may take it any more, or it was
    /// taken with another key.
    pub fn take(
        &mut self,
        by: &CheckoutToken,
        run: Option<RunKey>,
        now: OffsetDateTime,
    ) -> Result<(), OrderRefusal> {
        self.is_for(by)?;
        let fits = match self.wanted.run() {
            None => run.as_ref().is_some_and(RunKey::is_made),
            Some(_) => run.is_none(),
        };
        if !fits {
            return Err(OrderRefusal::Key);
        }
        match (self.standing(now), &self.state) {
            (OrderStanding::Waiting, _) => {
                self.state = OrderState::Taken { at: now, run };
                Ok(())
            }
            (OrderStanding::Taken, OrderState::Taken { run: with, .. }) if *with == run => Ok(()),
            (
                OrderStanding::Taken
                | OrderStanding::Lapsed
                | OrderStanding::Unheard
                | OrderStanding::Refused,
                _,
            ) => Err(OrderRefusal::Gone),
        }
    }

    /// Keeps why the order was not carried out. The first reason stays: a repeated answer changes
    /// nothing.
    ///
    /// # Errors
    /// [`OrderRefusal::Gone`] when the order is another checkout's.
    pub fn refuse(
        &mut self,
        by: &CheckoutToken,
        why: RunReason,
        now: OffsetDateTime,
    ) -> Result<(), OrderRefusal> {
        self.is_for(by)?;
        match &self.state {
            OrderState::Waiting | OrderState::Taken { .. } => {
                self.state = OrderState::Refused { at: now, why };
            }
            OrderState::Refused { .. } => {}
        }
        Ok(())
    }

    /// Whether `by` may say the order was carried out, however late: it is its own.
    ///
    /// # Errors
    /// [`OrderRefusal::Gone`] when the order is another checkout's.
    pub fn finish(&self, by: &CheckoutToken) -> Result<(), OrderRefusal> {
        self.is_for(by)
    }

    /// Passes the order on to `to` once the checkout it waits for, `chosen` as it was last heard,
    /// listens no more. Any checkout on the machine a run is `on` can stop it and have it go on; a
    /// run that is to begin waits for the checkout its member chose. Whether it was passed on.
    pub fn pass_on(
        &mut self,
        chosen: Option<&RunListener>,
        on: &RunMachine,
        to: &RunListener,
        now: OffsetDateTime,
    ) -> bool {
        let passes = self.wanted.run().is_some()
            && self.standing(now) == OrderStanding::Waiting
            && self.listener != to.checkout
            && on.id == to.machine.id
            && !chosen.is_some_and(|chosen| chosen.is_listening(now));
        if passes {
            self.listener.clone_from(&to.checkout);
            self.host.clone_from(&to.machine.host);
        }
        passes
    }

    /// Whether its member may take it back.
    ///
    /// # Errors
    /// [`OrderRefusal::Taken`] while its machine is carrying it out: it would be done all the same.
    pub fn withdraw(&self, now: OffsetDateTime) -> Result<(), OrderRefusal> {
        match self.standing(now) {
            OrderStanding::Taken => Err(OrderRefusal::Taken),
            OrderStanding::Waiting
            | OrderStanding::Lapsed
            | OrderStanding::Unheard
            | OrderStanding::Refused => Ok(()),
        }
    }

    /// Whether this order goes when its member asks for `new`: one that asked the same goes once it
    /// is no longer open, and one that waits to have a run go on goes for a stop of that run. A run
    /// goes on as well when its base is brought in, so a resume that waits goes for that too.
    ///
    /// # Errors
    /// [`OrderRefusal::Open`] when it stands against `new`: it asks the same and is open, or it is
    /// an open stop of the run that is to go on.
    pub fn gives_way_to(&self, new: &Wanted, now: OffsetDateTime) -> Result<bool, OrderRefusal> {
        let same = match (&self.wanted, new) {
            (Wanted::Start { item: kept, .. }, Wanted::Start { item: new, .. }) => kept == new,
            (Wanted::Stop { run: kept }, Wanted::Stop { run: new })
            | (Wanted::Resume { run: kept }, Wanted::Resume { run: new })
            | (Wanted::BringInBase { run: kept }, Wanted::BringInBase { run: new }) => kept == new,
            (
                Wanted::Resume { run: kept },
                Wanted::Stop { run: new } | Wanted::BringInBase { run: new },
            )
            | (Wanted::BringInBase { run: kept }, Wanted::Stop { run: new }) => {
                return Ok(kept == new && self.state == OrderState::Waiting);
            }
            (
                Wanted::Stop { run: kept },
                Wanted::Resume { run: new } | Wanted::BringInBase { run: new },
            ) => {
                return if kept == new && self.is_open(now) {
                    Err(OrderRefusal::Open)
                } else {
                    Ok(false)
                };
            }
            (Wanted::BringInBase { .. }, Wanted::Resume { .. })
            | (Wanted::Start { .. }, _)
            | (_, Wanted::Start { .. }) => false,
        };
        if same && self.is_open(now) {
            return Err(OrderRefusal::Open);
        }
        Ok(same)
    }

    fn is_for(&self, by: &CheckoutToken) -> Result<(), OrderRefusal> {
        if self.listener == *by {
            Ok(())
        } else {
            Err(OrderRefusal::Gone)
        }
    }
}

/// Why no run begins on an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartRefused {
    /// The item is claimed.
    Held {
        /// By whom: the member who asks, or another.
        by: MemberId,
    },
    /// A run of the member who asks is at work on it.
    AtWork {
        /// The run.
        run: RunKey,
        /// The machine it works on, when its reports name one.
        machine: Option<RunMachine>,
    },
    /// It no longer says what it said when the run was asked for.
    Changed,
}

/// Whether a run may begin on an item, given the claim on it, the runs of the member who asks that
/// work on it, and what it said then and says now. A claim stands in the way however silent its
/// holder is, their own included; when it is the member's own and a run of theirs is at work on the
/// item, that run is what they are told of. The areas are not looked at: the run claims them when it
/// begins, and is refused there.
///
/// # Errors
/// [`StartRefused`] with what is in the way.
pub fn decide_start(
    claim: Option<&Claim>,
    own_runs: &[KeptRun],
    seen: &ItemDigest,
    is: &ItemDigest,
    now: OffsetDateTime,
) -> Result<(), StartRefused> {
    let at_work = own_runs.iter().find(|run| run.is_at_work(claim, now));
    let holder = claim.map(|claim| claim.member);
    match (holder, at_work) {
        (holder, Some(run)) if holder.is_none_or(|holder| holder == run.member) => {
            Err(StartRefused::AtWork {
                run: run.run.clone(),
                machine: run.report.machine.clone(),
            })
        }
        (Some(by), _) => Err(StartRefused::Held { by }),
        (None, _) if seen != is => Err(StartRefused::Changed),
        (None, _) => Ok(()),
    }
}

impl KeptRun {
    /// How long after its last report a run counts as at work though nobody holds its item. One
    /// whose process died says nothing more.
    pub const HEARD: Duration = Duration::minutes(30);

    /// Whether another run must not begin on its item at `now`, given the `claim` on the item: it
    /// goes on, and a person's decision on its pull request is not all it waits for. A run holds its
    /// item from the end of its preparation until it is over, so while the item is held a silent one
    /// counts too.
    pub fn is_at_work(&self, claim: Option<&Claim>, now: OffsetDateTime) -> bool {
        let is_heard = now - self.reported_at <= Self::HEARD;
        match self.report.standing.state {
            RunState::Preparing => is_heard,
            RunState::Implementing
            | RunState::Checking
            | RunState::Rechecking
            | RunState::Reviewing
            | RunState::Publishing
            | RunState::WaitingForCi
            | RunState::WaitingForAnswer => claim.is_some() || is_heard,
            RunState::WaitingForPerson
            | RunState::Merged
            | RunState::Rejected
            | RunState::Answered
            | RunState::Failed
            | RunState::Stopped => false,
        }
    }
}
