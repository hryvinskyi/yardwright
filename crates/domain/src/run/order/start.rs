//! Whether a run may begin on an item, and what is in the way when it may not.

use time::OffsetDateTime;

use super::ItemDigest;
use crate::claim::Claim;
use crate::ids::MemberId;
use crate::review::PrRef;
use crate::run::listener::RunMachine;
use crate::run::start_point::PullWay;
use crate::run::{KeptRun, RunKey};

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
