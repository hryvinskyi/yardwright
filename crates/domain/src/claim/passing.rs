//! A claim in review passes to a run that goes on in its pull request, and back to its member.

use thiserror::Error;
use time::OffsetDateTime;

use super::{Claim, HolderOnly, holder_only};
use crate::ids::{MemberId, SessionId};
use crate::review::PrRef;
use crate::run::listener::RunMachine;
use crate::run::{KeptRun, RunKey};
use crate::session::HostName;

/// The claim as its member saw it when they gave its pull request to a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakeOn {
    /// When it was first claimed.
    pub claimed_at: OffsetDateTime,
    /// When it was last claimed again, which tells a claim nobody touched since from one that was
    /// renewed: a renewal keeps `claimed_at`.
    pub renewed_at: OffsetDateTime,
    /// The pull request the run goes on in.
    pub pull: PrRef,
}

/// A run that asks for its member's claim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskingRun {
    /// The run.
    pub run: RunKey,
    /// The member who runs it.
    pub member: MemberId,
    /// Its session.
    pub session: SessionId,
    /// That session's host.
    pub host: HostName,
    /// Whether it works in a tree of a pool. Only such a run owns its claim; one without a pool
    /// renews it for the member.
    pub in_pool: bool,
}

/// A claim that was to pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passed {
    /// The claim as it stands now.
    pub claim: Claim,
    /// Whether it passed now. A request that is sent again finds it passed and changes nothing.
    pub changed: bool,
}

/// Why a claim does not pass to a run.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TakeOnRefused {
    /// Nobody, or another member, holds the item.
    #[error(transparent)]
    HolderOnly(#[from] HolderOnly),
    /// Another run owns the claim.
    #[error("the claim belongs to another run")]
    OwnedByRun,
    /// The claim is not in review with the pull request.
    #[error("the claim did not record the pull request {pull}")]
    NotRecorded {
        /// The pull request.
        pull: PrRef,
    },
    /// The item was claimed anew, or the claim renewed, after the member saw it.
    #[error("the claim is not the one the member saw")]
    Changed,
    /// Another run of the member is at work on the item.
    #[error("the run {run} is at work on this item")]
    AtWork {
        /// That run.
        run: RunKey,
        /// The machine it works on, when its reports name one.
        machine: Option<RunMachine>,
    },
    /// Another run of the member waits for them with the pull request: two would push to its branch, and
    /// the work of one would not reach it.
    #[error("the run {run} waits with the pull request {pull}")]
    WaitsThere {
        /// The pull request.
        pull: PrRef,
        /// That run.
        run: RunKey,
        /// The machine it is on, when its reports name one.
        machine: Option<RunMachine>,
    },
}

/// Decides whether a claim passes to `asking`, given the runs of its member that work on the item.
/// It does when it is the member's own, in review with the pull request the member saw, untouched
/// since and owned by no run, and no other run of theirs is [at work](KeptRun::is_at_work) on the item or
/// [waits with](KeptRun::waits_with) that pull request. Its areas, its
/// branches, its pull requests and when it began stay as they are; the claim is renewed at `now` by
/// the session of the run, which owns it when it works in a pool. A run that asks again for the claim
/// it took on finds it passed.
///
/// # Errors
/// [`TakeOnRefused`] naming the first thing in the way; the claim stays as it was.
pub fn decide_take_on(
    current: Option<&Claim>,
    runs: &[KeptRun],
    asking: &AskingRun,
    seen: &TakeOn,
    now: OffsetDateTime,
) -> Result<Passed, TakeOnRefused> {
    let claim = holder_only(current, asking.member)?;
    let owner = asking.in_pool.then(|| asking.run.as_str().to_owned());
    let recorded = claim.state.records(&seen.pull);
    let is_the_one_seen = claim.claimed_at == seen.claimed_at;
    // The session is the run's own, so a claim it holds already is one this run took on.
    if is_the_one_seen && recorded && claim.session == asking.session && claim.run == owner {
        return Ok(Passed {
            claim: claim.clone(),
            changed: false,
        });
    }
    if claim.run.is_some() {
        return Err(TakeOnRefused::OwnedByRun);
    }
    if !recorded {
        return Err(TakeOnRefused::NotRecorded {
            pull: seen.pull.clone(),
        });
    }
    if !is_the_one_seen || claim.renewed_at != seen.renewed_at {
        return Err(TakeOnRefused::Changed);
    }
    let others = || {
        runs.iter()
            .filter(|run| run.member == asking.member && run.run != asking.run)
    };
    if let Some(run) = others().find(|run| run.is_at_work(Some(claim), now)) {
        return Err(TakeOnRefused::AtWork {
            run: run.run.clone(),
            machine: run.report.machine.clone(),
        });
    }
    if let Some(run) = others().find(|run| run.waits_with(&seen.pull)) {
        return Err(TakeOnRefused::WaitsThere {
            pull: seen.pull.clone(),
            run: run.run.clone(),
            machine: run.report.machine.clone(),
        });
    }
    Ok(Passed {
        claim: Claim {
            session: asking.session,
            host: asking.host.clone(),
            run: owner,
            renewed_at: now,
            last_seen: now,
            ..claim.clone()
        },
        changed: true,
    })
}

/// Decides a claim's way back from `run` to its member: the run owns it no more, and everything else
/// stays as it was, when it was last renewed included. `claimed_at` names the claim among all ever
/// made on the item. A claim the run does not own, another run's included, stays as it is.
///
/// # Errors
/// [`HolderOnly`] when another member holds the item, or nobody holds it under that claim any more.
pub fn decide_pass_back(
    current: Option<&Claim>,
    by: MemberId,
    run: &RunKey,
    claimed_at: OffsetDateTime,
) -> Result<Passed, HolderOnly> {
    let claim = holder_only(current, by)?;
    if claim.claimed_at != claimed_at {
        return Err(HolderOnly::NoClaim);
    }
    let changed = claim.run.as_deref() == Some(run.as_str());
    let mut claim = claim.clone();
    if changed {
        claim.run = None;
    }
    Ok(Passed { claim, changed })
}

#[cfg(test)]
#[path = "passing_tests.rs"]
mod tests;
