//! What a member asks of their own machine from the browser: to start a run, to stop one, to have
//! one go on, or to have one work at its pull request. An order that was carried out is deleted, so one
//! that is kept waits for its machine, is being carried out there, or was refused.

use std::collections::BTreeSet;
use std::mem::discriminant;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::{Duration, OffsetDateTime};

use super::agents::ProfileName;
use super::listener::{RunListener, RunMachine};
use super::pipeline::PipelineName;
use super::start_point::{NewBranchName, OpensAs, PullWay, StartsFrom};
use super::{KeptRun, RunKey, RunReason};
use crate::area::QualifiedArea;
use crate::claim::Claim;
use crate::commit::CommitSha;
use crate::ids::{ItemId, MemberId, RunOrderId};
use crate::radar::BranchName;
use crate::review::PrRef;
use crate::session::{CheckoutToken, HostName};
use crate::text::{is_sha256, string_value};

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
        if is_sha256(text) {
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
        /// Where the run is to begin; `None` for its base. What goes together with it
        /// [has a rule](super::start_point::go_together).
        from: Option<StartsFrom>,
        /// What the branch of the run is to be called; `None` for the name its machine makes.
        branch: Option<NewBranchName>,
        /// How the run is to open its pull request; `None` for the way its machine's settings name.
        opens: Option<OpensAs>,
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
    /// The work that a run kept and showed in no pull request is checked, reviewed and shown in one.
    Publish {
        /// The run.
        run: RunKey,
    },
    /// The pull request of a run that waits for its member gets another base.
    Retarget {
        /// The run.
        run: RunKey,
        /// The branch it is to go into.
        base: BranchName,
        /// Whether it goes there already, as somebody changed it on the forge.
        moved: bool,
    },
    /// A run whose pull request waits for its member goes on from commits that others pushed to it.
    GoOnFrom {
        /// The run.
        run: RunKey,
        /// The last of them, by its full name: the member agreed to go on from that one.
        head: CommitSha,
    },
}

/// What an order does to the run it is about, as far as another order cares.
#[derive(Debug, Clone, Copy)]
enum Done {
    /// It ends.
    Ended,
    /// It goes on where it was.
    Resumed,
    /// It goes on to work at its pull request, or at the branch that is to have one.
    Changed,
}

impl Wanted {
    /// The run it is about; `None` for a start, whose run there is not yet.
    pub const fn run(&self) -> Option<&RunKey> {
        match self {
            Self::Start { .. } => None,
            Self::Stop { run }
            | Self::Resume { run }
            | Self::BringInBase { run }
            | Self::Publish { run }
            | Self::Retarget { run, .. }
            | Self::GoOnFrom { run, .. } => Some(run),
        }
    }

    /// Whether only a listener that [`begins_from`](RunListener::begins_from) can carry it out: an
    /// older one does not know it, or would begin a run other than the one that was asked for.
    pub const fn needs_begins_from(&self) -> bool {
        match self {
            Self::Start {
                from,
                branch,
                opens,
                ..
            } => from.is_some() || branch.is_some() || opens.is_some(),
            Self::Stop { .. } | Self::Resume { .. } | Self::BringInBase { .. } => false,
            Self::Publish { .. } | Self::Retarget { .. } | Self::GoOnFrom { .. } => true,
        }
    }

    /// The run it is about, and what it does to it.
    const fn done_to_a_run(&self) -> Option<(&RunKey, Done)> {
        match self {
            Self::Start { .. } => None,
            Self::Stop { run } => Some((run, Done::Ended)),
            Self::Resume { run } => Some((run, Done::Resumed)),
            Self::BringInBase { run }
            | Self::Publish { run }
            | Self::Retarget { run, .. }
            | Self::GoOnFrom { run, .. } => Some((run, Done::Changed)),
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
    /// listens no more or its `yw` is too old for the order. Any checkout on the machine a run is `on`
    /// that [can do it](RunListener::can_do) can stop the run and have it go on; a run that is to begin
    /// waits for the checkout its member chose. Whether it was passed on.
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
            && to.can_do(&self.wanted)
            && !chosen
                .is_some_and(|chosen| chosen.is_listening(now) && chosen.can_do(&self.wanted));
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
    /// goes on as well when it is to work at its pull request, so a resume that waits goes for that too.
    ///
    /// # Errors
    /// [`OrderRefusal::Open`] when it stands against `new`: it is open and asks the same, or is a stop of
    /// the run that is to go on, or both have the run work at its pull request, which it does for one
    /// order at a time.
    pub fn gives_way_to(&self, new: &Wanted, now: OffsetDateTime) -> Result<bool, OrderRefusal> {
        let unless_open = |goes: bool| {
            if self.is_open(now) {
                Err(OrderRefusal::Open)
            } else {
                Ok(goes)
            }
        };
        let (kept, asked) = match (&self.wanted, new) {
            (Wanted::Start { item: kept, .. }, Wanted::Start { item: new, .. }) if kept == new => {
                return unless_open(true);
            }
            (kept, new) => match (kept.done_to_a_run(), new.done_to_a_run()) {
                (Some((kept_run, kept)), Some((run, asked))) if kept_run == run => (kept, asked),
                (Some(_) | None, Some(_) | None) => return Ok(false),
            },
        };
        match (kept, asked) {
            (Done::Ended, Done::Ended) | (Done::Resumed, Done::Resumed) => unless_open(true),
            (Done::Changed, Done::Changed) => {
                unless_open(discriminant(&self.wanted) == discriminant(new))
            }
            (Done::Ended, Done::Resumed | Done::Changed) => unless_open(false),
            (Done::Resumed, Done::Ended | Done::Changed) | (Done::Changed, Done::Ended) => {
                Ok(self.state == OrderState::Waiting)
            }
            (Done::Changed, Done::Resumed) => Ok(false),
        }
    }

    fn is_for(&self, by: &CheckoutToken) -> Result<(), OrderRefusal> {
        if self.listener == *by {
            Ok(())
        } else {
            Err(OrderRefusal::Gone)
        }
    }
}

/// A start as its member asks for it, as far as the item has a say in it.
#[derive(Debug, Clone, Copy)]
pub struct AskedStart<'a> {
    /// The member who asks.
    pub by: MemberId,
    /// What the item said to them.
    pub seen: &'a ItemDigest,
    /// The pull request the run is to begin from, and whose branch it is to work on; `None` for a run
    /// that begins elsewhere, and when neither the claim on the item nor a run of the member on it has
    /// that pull request.
    pub from: Option<(&'a PrRef, PullWay)>,
}

impl AskedStart<'_> {
    /// Whether `claim`, which is on the item, is one the run may take over.
    fn gets_past(&self, claim: &Claim) -> Result<(), StartRefused> {
        let in_review = self.from.filter(|(pull, _)| {
            claim.member == self.by && claim.run.is_none() && claim.state.records(pull)
        });
        match in_review {
            Some((_, PullWay::GoOn)) => Ok(()),
            Some((pull, PullWay::Beside)) => Err(StartRefused::InReview { pull: pull.clone() }),
            None => Err(StartRefused::Held { by: claim.member }),
        }
    }

    /// Whether none of `own_runs`, the member's on the item, is in the way of the run: none is at work,
    /// and none waits with the pull request the run is to go on in.
    fn gets_past_runs(
        &self,
        claim: Option<&Claim>,
        own_runs: &[KeptRun],
        now: OffsetDateTime,
    ) -> Result<(), StartRefused> {
        if let Some(run) = own_runs.iter().find(|run| run.is_at_work(claim, now)) {
            return Err(StartRefused::AtWork {
                run: run.run.clone(),
                machine: run.report.machine.clone(),
            });
        }
        let Some((pull, PullWay::GoOn)) = self.from else {
            return Ok(());
        };
        match own_runs.iter().find(|run| run.waits_with(pull)) {
            Some(run) => Err(StartRefused::WaitsThere {
                pull: pull.clone(),
                run: run.run.clone(),
                machine: run.report.machine.clone(),
            }),
            None => Ok(()),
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
    /// The member who asks holds it, and the run could go on in the pull request their claim has in
    /// review, but was to work beside that.
    InReview {
        /// The pull request.
        pull: PrRef,
    },
    /// A run of the member who asks is at work on it.
    AtWork {
        /// The run.
        run: RunKey,
        /// The machine it works on, when its reports name one.
        machine: Option<RunMachine>,
    },
    /// The run was to go on in a pull request with which another run of the member waits for them: two
    /// would push to its branch, and the work of one would not reach it.
    WaitsThere {
        /// The pull request.
        pull: PrRef,
        /// The run that waits.
        run: RunKey,
        /// The machine it is on, when its reports name one.
        machine: Option<RunMachine>,
    },
    /// It no longer says what it said when the run was asked for.
    Changed,
}

/// Whether a run may begin on an item, given the claim on it, the runs of the member who asks that
/// work on it, and what it says now. A claim stands in the way however silent its holder is, their own
/// included, but for a run that goes on in the pull request which their own claim has in review and no
/// run owns: that run takes the claim over. When the claim is not another member's and a run of theirs
/// is [at work](KeptRun::is_at_work) on the item, or [waits with](KeptRun::waits_with) the pull request
/// the new one is to go on in, that run is what they are told of. The areas are not looked at: the run
/// claims them when it begins, and is refused there.
///
/// # Errors
/// [`StartRefused`] with what is in the way.
pub fn decide_start(
    asked: &AskedStart<'_>,
    claim: Option<&Claim>,
    own_runs: &[KeptRun],
    is: &ItemDigest,
    now: OffsetDateTime,
) -> Result<(), StartRefused> {
    if claim.is_none_or(|claim| claim.member == asked.by) {
        asked.gets_past_runs(claim, own_runs, now)?;
    }
    if let Some(claim) = claim {
        asked.gets_past(claim)?;
    }
    if asked.seen == is {
        Ok(())
    } else {
        Err(StartRefused::Changed)
    }
}
