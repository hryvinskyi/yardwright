//! What members ask of the machines of their runs while they look at a run, and what those answer. Both
//! are kept in memory and for a moment: an answer holds whatever a program printed, or a path of that
//! machine, so none of it reaches the database or a copy of it, and a page whose ask is gone asks
//! again.

use std::sync::{Mutex, MutexGuard, PoisonError};

use time::{Duration, OffsetDateTime};

use yw_domain::ids::{MemberId, ProjectId, RunAskId};
use yw_domain::run::RunKey;
use yw_domain::run::ask::{MachineAnswer, RunAsk};
use yw_domain::session::CheckoutToken;

/// The member an ask belongs to: the only one who reads the answer, and whose machine gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Asker {
    /// The project.
    pub project: ProjectId,
    /// The member.
    pub member: MemberId,
}

/// The asks of every member that are not gone.
#[derive(Debug, Default)]
pub struct RunAsks {
    kept: Mutex<Vec<Kept>>,
}

/// An ask, and its answer once there is one.
#[derive(Debug)]
struct Kept {
    asker: Asker,
    listener: CheckoutToken,
    ask: RunAsk,
    asked_at: OffsetDateTime,
    answer: Option<MachineAnswer>,
}

impl Kept {
    fn is(&self, asker: Asker, run: &RunKey, id: RunAskId) -> bool {
        self.asker == asker && self.ask.id == id && self.ask.run == *run
    }
}

fn forget(kept: &mut Vec<Kept>, now: OffsetDateTime) -> usize {
    let before = kept.len();
    kept.retain(|one| now - one.asked_at < RunAsks::KEPT);
    before - kept.len()
}

impl RunAsks {
    /// How long an ask is kept, with its answer or without.
    pub const KEPT: Duration = Duration::minutes(1);

    /// The most asks of one member that are kept. The one placed first gives way to another.
    pub const MAX_OF_MEMBER: usize = 16;

    /// Every ask that is not gone at `now`.
    fn at(&self, now: OffsetDateTime) -> MutexGuard<'_, Vec<Kept>> {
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
    pub(crate) fn place(
        &self,
        asker: Asker,
        listener: CheckoutToken,
        ask: RunAsk,
        now: OffsetDateTime,
    ) {
        let mut kept = self.at(now);
        let theirs = kept.iter().filter(|one| one.asker == asker).count();
        let mut too_many = (theirs + 1).saturating_sub(Self::MAX_OF_MEMBER);
        kept.retain(|one| {
            let gives_way = too_many > 0 && one.asker == asker;
            too_many -= usize::from(gives_way);
            !gives_way
        });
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
    ) -> Vec<RunAsk> {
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
        run: &RunKey,
        id: RunAskId,
        answer: MachineAnswer,
        now: OffsetDateTime,
    ) -> bool {
        let mut kept = self.at(now);
        let mut asked = kept.iter_mut().filter(|one| one.is(asker, run, id));
        let Some(asked) = asked.find(|one| one.ask.want.is_answered_by(&answer)) else {
            return false;
        };
        asked.answer.get_or_insert(answer);
        true
    }

    /// The answer of an ask, `None` while it waits for one; `None` for an ask there is not.
    pub(crate) fn read(
        &self,
        asker: Asker,
        run: &RunKey,
        id: RunAskId,
        now: OffsetDateTime,
    ) -> Option<Option<MachineAnswer>> {
        self.at(now)
            .iter()
            .find(|one| one.is(asker, run, id))
            .map(|one| one.answer.clone())
    }
}
