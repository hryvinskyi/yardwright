//! What became of a claim that a run works by and that is not there for it any more, and what its person can
//! do then: put the claim right, or have another run take the work up.

use yw_client::api::{Claim, Status};
use yw_domain::handle::Handle;
use yw_domain::ids::{ItemId, SessionId};
use yw_domain::review::PrRef;

use super::super::journal::record::{LinkedClaim, Record};
use super::super::wording::{a_run_beside, a_run_from_its_work, by_hand};
use super::claims::managed_owner;
use super::resume::Aim;
use crate::failure::Failure;

/// The claims that the server has, as the member `me` sees them.
#[derive(Clone, Copy)]
pub(super) struct Claims<'a> {
    pub status: &'a Status,
    pub me: &'a Handle,
}

/// How a claim has to stand for a run to go on.
#[derive(Clone, Copy)]
pub(super) enum Needs<'a> {
    /// Live.
    Live,
    /// Held, also when it went stale.
    Held,
    /// Free for the run to claim its item anew: nobody holds it, or the run does, also by a claim
    /// that it made in this session and did not hear of.
    Free(Option<SessionId>),
    /// In review with this pull request.
    InReview(&'a PrRef),
}

/// What became of a claim.
pub(super) enum Lost {
    /// The run never wrote it down.
    Unwritten,
    /// Nobody holds the item.
    Gone,
    /// Another member holds the item.
    Theirs(Handle),
    /// Another run of its member has the item.
    AnotherRuns(String),
    /// Its member claimed the item anew.
    Newer,
    /// It went stale.
    Stale,
    /// It does not wait in review with this pull request.
    OutOfReview(PrRef),
}

impl Claims<'_> {
    /// The claim on `item`, and whether it is live.
    fn on(&self, item: ItemId) -> Option<(&Claim, bool)> {
        let live = self.status.live.iter().map(|held| (held, true));
        let stale = self.status.stale.iter().map(|held| (held, false));
        let mut held = live.chain(stale);
        held.find(|(held, _)| held.item.id == item)
            .map(|(held, is_live)| (&held.claim, is_live))
    }

    /// What became of the claim of `link`, which `run` owns when one is named, for a run that `needs` it so;
    /// none when it is as it has to be.
    pub fn lost(&self, link: &LinkedClaim, run: Option<&str>, needs: Needs<'_>) -> Option<Lost> {
        let Some((claim, is_live)) = self.on(link.item) else {
            return (!matches!(needs, Needs::Free(_))).then_some(Lost::Gone);
        };
        if claim.holder != *self.me {
            return Some(Lost::Theirs(claim.holder.clone()));
        }
        if let Some(other) = claim.run.as_deref().filter(|owner| run != Some(owner)) {
            return Some(Lost::AnotherRuns(other.to_owned()));
        }
        let is_unheard_of =
            matches!(needs, Needs::Free(Some(session)) if session == claim.session_id);
        let is_the_one = claim.claimed_at == link.claimed_at || is_unheard_of;
        if !is_the_one || claim.run.as_deref() != run {
            return Some(Lost::Newer);
        }
        match needs {
            Needs::Held | Needs::Free(_) => None,
            Needs::Live => (!is_live).then_some(Lost::Stale),
            Needs::InReview(pull) => {
                let review = claim.review.as_ref().filter(|_| claim.in_review());
                let is_there = review.is_some_and(|review| review.prs.contains(pull));
                (!is_there).then(|| Lost::OutOfReview(pull.clone()))
            }
        }
    }

    /// Refuses to have the run in `record` go on, whose claim on `item` was `lost`. Once that is put right,
    /// `again` is the command that has it go on.
    pub fn does_not_go_on(
        &self,
        record: &Record,
        item: ItemId,
        lost: &Lost,
        again: &str,
    ) -> Failure {
        let key = record.progress.run.key();
        let (what, way) = match lost {
            Lost::Gone | Lost::Newer if self.is_free(record, item) => (
                format!("its claim on #{item} is gone"),
                format!(
                    "Its answer is saved: {} claims the item again and goes on with it.",
                    Aim::GoOn.command(key)
                ),
            ),
            Lost::Unwritten => (
                format!("it wrote down no claim on #{item}"),
                self.anew(record),
            ),
            Lost::Gone => (format!("nobody holds #{item} any more"), self.anew(record)),
            Lost::Theirs(holder) => (format!("{holder} holds #{item} now"), self.anew(record)),
            Lost::AnotherRuns(run) => (
                format!("run {run} has #{item} for you now"),
                self.anew(record),
            ),
            Lost::Newer => (
                format!("your claim on #{item} is a newer one than it works by"),
                self.anew(record),
            ),
            Lost::Stale => (
                format!("the claim on #{item} went stale"),
                // Its member cannot renew one that a run owns.
                if self.on(item).is_some_and(|(claim, _)| claim.run.is_some()) {
                    self.anew(record)
                } else {
                    format!("Renew it by yw claim {item}, then use {again}.")
                },
            ),
            Lost::OutOfReview(pull) => {
                let is_live = self.on(item).is_some_and(|(_, is_live)| is_live);
                let renewed = if is_live {
                    String::new()
                } else {
                    format!("Renew it by yw claim {item}. ")
                };
                (
                    format!("your claim on #{item} does not wait in review with {pull} any more"),
                    format!(
                        "{renewed}Have it wait there again by yw claim review {item} --pr {pull}, then use {again}."
                    ),
                )
            }
        };
        Failure::refused(
            "run_claim_changed",
            format!("Run {key} does not go on: {what}. {way}"),
        )
    }

    /// Whether the run in `record` has the answer it waited for, and `item` is its own and free for it to
    /// claim again.
    fn is_free(&self, record: &Record, item: ItemId) -> bool {
        let needs = Needs::Free(record.claim_session);
        let own = record.primary.as_ref().filter(|link| link.item == item);
        record.saved_answer().is_some()
            && own.is_some_and(|link| {
                self.lost(link, managed_owner(record, item), needs)
                    .is_none()
            })
    }

    /// How another run takes up the work of the one in `record`, which does not go on: beside its pull
    /// request, or from its commits once it is stopped. One that may have been pushed cannot be stopped.
    fn anew(&self, record: &Record) -> String {
        let run = &record.progress.run;
        let (key, item) = (run.key(), record.item());
        let held = self.on(item).map(|(claim, _)| claim);
        let other = held.and_then(|claim| claim.run.as_deref());
        if let Some(other) = other.filter(|owner| *owner != key.as_str()) {
            return format!(
                "Have run {other} go on instead: yw run status shows on its machine where it stands."
            );
        }
        let is_own = held.is_some_and(|claim| claim.holder == *self.me);
        let release = format!("Release the item by yw release {item}. ");
        let begin = match held.filter(|_| !is_own) {
            Some(claim) => format!("Once {} releases #{item}, begin", claim.holder),
            None => "Begin".to_owned(),
        };
        if let Some(pull) = record.shown_in() {
            let release = if is_own { release } else { String::new() };
            return format!("{release}{begin} {}.", a_run_beside(record, pull));
        }
        if let Some(attempt) = &record.publication {
            return by_hand(&attempt.target.branch);
        }
        // The stop releases the claim that the run made.
        let is_the_runs = |claim: &Claim| {
            let owned = record.primary_ownership.as_ref();
            owned.is_some_and(|owned| {
                owned.session_id == claim.session_id && owned.claimed_at == claim.claimed_at
            })
        };
        let release = match held {
            Some(claim) if is_own && !is_the_runs(claim) => release,
            Some(_) | None => String::new(),
        };
        format!(
            "End this one by yw run stop {key}. {release}{begin} {}.",
            a_run_from_its_work(record)
        )
    }
}

#[cfg(test)]
#[path = "lost_claim_tests.rs"]
mod tests;
