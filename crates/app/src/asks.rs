//! What members ask of their machines while they look at a page, and what those answer. Both are kept in
//! memory and for a moment: an answer holds whatever a program printed, paths of that machine or how
//! its runs are set up, so none of it reaches the database or a copy of it, and a page whose ask is
//! gone asks again.

use std::fmt::Debug;
use std::sync::{Mutex, MutexGuard, PoisonError};

use time::{Duration, OffsetDateTime};

use yw_domain::ids::{MemberId, ProjectId, RunAskId, SetupAskId};
use yw_domain::run::RunKey;
use yw_domain::run::ask::{MachineAnswer, RunAsk};
use yw_domain::run::setup::{SetupAnswer, SetupAsk};
use yw_domain::session::CheckoutToken;

use crate::token::TokenHash;

/// The member an ask belongs to: the only one who reads the answer, and whose machine gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Asker {
    /// The project.
    pub project: ProjectId,
    /// The member.
    pub member: MemberId,
}

/// One kind of thing that is asked of a machine.
pub trait Ask: Clone {
    /// What tells one from another.
    type Id: Copy + PartialEq;
    /// What it is asked of.
    type Subject: PartialEq;
    /// What a machine answers to it.
    type Answer: Clone + Debug;

    /// Its id.
    fn id(&self) -> Self::Id;

    /// What it is asked of.
    fn subject(&self) -> &Self::Subject;

    /// Whether `answer` is one to this.
    fn is_answered_by(&self, answer: &Self::Answer) -> bool;
}

/// What is asked of a machine, and by whose word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked<A> {
    /// What is asked.
    pub ask: A,
    /// The token that the member asked with. What it asked is given to no machine once it is out of use.
    pub token: TokenHash,
}

/// What is asked of the machine of a run.
pub type RunAsked = Asked<RunAsk>;

/// What is asked of a checkout about its setup.
pub type SetupAsked = Asked<SetupAsk>;

impl Ask for RunAsked {
    type Id = RunAskId;
    type Subject = RunKey;
    type Answer = MachineAnswer;

    fn id(&self) -> RunAskId {
        self.ask.id
    }

    fn subject(&self) -> &RunKey {
        &self.ask.run
    }

    fn is_answered_by(&self, answer: &MachineAnswer) -> bool {
        self.ask.want.is_answered_by(answer)
    }
}

impl Ask for SetupAsked {
    type Id = SetupAskId;
    type Subject = CheckoutToken;
    type Answer = SetupAnswer;

    fn id(&self) -> SetupAskId {
        self.ask.id
    }

    fn subject(&self) -> &CheckoutToken {
        &self.ask.checkout
    }

    fn is_answered_by(&self, answer: &SetupAnswer) -> bool {
        self.ask.want.is_answered_by(answer)
    }
}

/// The asks of every member about their runs.
pub type RunAsks = Asks<RunAsked>;

/// The asks of every member about the setup of their machines.
pub type SetupAsks = Asks<SetupAsked>;

/// The asks of one kind that are not gone, of every member.
#[derive(Debug)]
pub struct Asks<A: Ask> {
    kept: Mutex<Vec<Kept<A>>>,
}

impl<A: Ask> Default for Asks<A> {
    fn default() -> Self {
        Self {
            kept: Mutex::default(),
        }
    }
}

/// An ask, and its answer once there is one.
#[derive(Debug)]
struct Kept<A: Ask> {
    asker: Asker,
    listener: CheckoutToken,
    ask: A,
    asked_at: OffsetDateTime,
    answer: Option<A::Answer>,
}

impl<A: Ask> Kept<A> {
    fn is(&self, asker: Asker, subject: &A::Subject, id: A::Id) -> bool {
        self.asker == asker && self.ask.id() == id && self.ask.subject() == subject
    }
}

/// How long an ask is kept, with its answer or without.
const KEPT: Duration = Duration::minutes(1);

/// The most asks of one kind and one member that are kept. The first of those that have their answer gives way
/// to another, and the first of all only where each still waits for one.
const MAX_OF_MEMBER: usize = 16;

fn forget<A: Ask>(kept: &mut Vec<Kept<A>>, now: OffsetDateTime) -> usize {
    let before = kept.len();
    kept.retain(|one| now - one.asked_at < KEPT);
    before - kept.len()
}

impl<A: Ask> Asks<A> {
    /// Every ask that is not gone at `now`.
    fn at(&self, now: OffsetDateTime) -> MutexGuard<'_, Vec<Kept<A>>> {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        forget(&mut kept, now);
        kept
    }

    /// Forgets the asks that are gone at `now`. How many those were.
    pub(crate) fn forget(&self, now: OffsetDateTime) -> usize {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        forget(&mut kept, now)
    }

    /// Keeps an ask for `listener` to answer.
    pub(crate) fn place(&self, asker: Asker, listener: CheckoutToken, ask: A, now: OffsetDateTime) {
        let mut kept = self.at(now);
        let theirs = || {
            kept.iter()
                .enumerate()
                .filter(|(_, one)| one.asker == asker)
        };
        if theirs().count() >= MAX_OF_MEMBER {
            let answered = theirs().find(|(_, one)| one.answer.is_some());
            let gives_way = answered.or_else(|| theirs().next()).map(|(place, _)| place);
            if let Some(place) = gives_way {
                kept.remove(place);
            }
        }
        kept.push(Kept {
            asker,
            listener,
            ask,
            asked_at: now,
            answer: None,
        });
    }

    /// What `listener` has not answered, the one asked first first.
    pub(crate) fn waiting_for(
        &self,
        asker: Asker,
        listener: &CheckoutToken,
        now: OffsetDateTime,
    ) -> Vec<A> {
        self.at(now)
            .iter()
            .filter(|one| one.asker == asker && one.listener == *listener && one.answer.is_none())
            .map(|one| one.ask.clone())
            .collect()
    }

    /// Keeps the answer of an ask, unless it has one. Whether there is an ask that this answers.
    pub(crate) fn answer(
        &self,
        asker: Asker,
        subject: &A::Subject,
        id: A::Id,
        answer: A::Answer,
        now: OffsetDateTime,
    ) -> bool {
        let mut kept = self.at(now);
        let mut asked = kept.iter_mut().filter(|one| one.is(asker, subject, id));
        let Some(asked) = asked.find(|one| one.ask.is_answered_by(&answer)) else {
            return false;
        };
        asked.answer.get_or_insert(answer);
        true
    }

    /// The answer of an ask, `None` while it waits for one; `None` for an ask there is not.
    pub(crate) fn read(
        &self,
        asker: Asker,
        subject: &A::Subject,
        id: A::Id,
        now: OffsetDateTime,
    ) -> Option<Option<A::Answer>> {
        self.at(now)
            .iter()
            .find(|one| one.is(asker, subject, id))
            .map(|one| one.answer.clone())
    }
}
