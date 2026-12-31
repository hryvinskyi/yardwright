//! A run as the server keeps it: how a report goes into what was kept, what each member may read of it,
//! when it counts as at work, and which run works under a claim.

use time::{Duration, OffsetDateTime};

use super::changes::ChangedSoFar;
use super::start_point::{BeganFrom, PullWay};
use super::{KeptSteps, RunKey, RunReport, RunState};
use crate::claim::{Claim, ClaimInstance};
use crate::ids::MemberId;
use crate::review::PrRef;

/// A run as the server keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptRun {
    /// Its key.
    pub run: RunKey,
    /// The member who runs it: the only one who reports it and reads why it stopped.
    pub member: MemberId,
    /// Its latest report.
    pub report: RunReport,
    /// When it was first reported.
    pub started_at: OffsetDateTime,
    /// When its latest report came.
    pub reported_at: OffsetDateTime,
    /// When it was first reported over; `None` while it goes on.
    pub ended_at: Option<OffsetDateTime>,
    /// How far its steps were taken: for its own member alone, like the steps.
    pub steps: KeptSteps,
    /// How much it changed; `None` while its machine told nothing of it, and once that is no longer
    /// kept.
    pub changed: Option<ChangedSoFar>,
    /// The number of the report with which it last began to wait for the member who runs it, or was
    /// over: for them alone. 0 for one that did not since the server keeps the number.
    pub turned_seq: u64,
}

impl KeptRun {
    /// Whether the run took `claim`.
    pub fn took(&self, claim: &ClaimInstance) -> bool {
        self.member == claim.member
            && self
                .report
                .items
                .all()
                .iter()
                .any(|item| item.item == claim.item && item.claimed_at == Some(claim.claimed_at))
    }

    /// The run of `member` once `report` of it came at `now`, given what was kept of it before.
    pub fn reported(
        before: Option<&Self>,
        run: RunKey,
        member: MemberId,
        report: RunReport,
        now: OffsetDateTime,
    ) -> Self {
        let ended_before = before.and_then(|kept| kept.ended_at);
        Self {
            run,
            member,
            started_at: before.map_or(now, |kept| kept.started_at),
            reported_at: now,
            turned_seq: Self::turned_by(before, &report),
            ended_at: report
                .standing
                .state
                .is_over()
                .then(|| ended_before.unwrap_or(now)),
            report,
            steps: before.map_or_else(KeptSteps::default, |kept| kept.steps),
            changed: before.and_then(|kept| kept.changed),
        }
    }

    /// Whether its latest report calls the member who runs it, given what was kept `before` that came.
    pub fn calls_since(&self, before: Option<&Self>) -> bool {
        self.turned_seq != before.map_or(0, |kept| kept.turned_seq)
    }

    /// Whether its latest report tells the member who runs it something of its sessions that what was
    /// kept `before` that came does not.
    pub fn tells_of_sessions_since(&self, before: Option<&Self>) -> bool {
        let told = before.and_then(|kept| kept.report.sessions.as_ref());
        match (told, &self.report.sessions) {
            (Some(before), Some(now)) => now.are_news_after(before),
            (None, None) => false,
            (Some(_), None) | (None, Some(_)) => true,
        }
    }

    /// Whether its latest report tells the member who runs it something else of how its pull request went
    /// apart from it than what was kept `before` that came.
    pub fn tells_of_drift_since(&self, before: Option<&Self>) -> bool {
        let told = before.and_then(|kept| kept.report.drift.as_ref());
        told != self.report.drift.as_ref()
    }

    /// The run as `viewer` may read it: why it stopped, which machine it works on, what it took, its
    /// sessions, what it was started with, how its pull request went apart from it, how far its steps go,
    /// since when it waits and a story that is not shared are for the member who runs it alone.
    #[must_use]
    pub fn as_read_by(mut self, viewer: MemberId) -> Self {
        if viewer != self.member {
            self.report.reason = None;
            self.report.machine = None;
            self.report.spending = None;
            self.report.sessions = None;
            self.report.began = None;
            self.report.drift = None;
            self.report.story = self.report.shared_story().cloned();
            self.steps = KeptSteps::default();
            self.turned_seq = 0;
        }
        self
    }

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

    /// The pull request the run works in: the one that shows its work, or, before it published any, the
    /// one it went on in. `None` for a run that has none yet.
    pub fn pull(&self) -> Option<&PrRef> {
        if let Some(story) = &self.report.story {
            return Some(&story.pull);
        }
        match self.report.began.as_ref()?.from.as_ref()? {
            BeganFrom::Pull {
                pr,
                way: PullWay::GoOn,
            } => Some(pr),
            BeganFrom::Pull {
                way: PullWay::Beside,
                ..
            }
            | BeganFrom::Run(_) => None,
        }
    }
}

/// The run that works under `claim`, among `runs`: one that goes on before one that is over, and
/// then the one started last.
pub fn run_of_claim<'a>(
    claim: &ClaimInstance,
    runs: impl IntoIterator<Item = &'a KeptRun>,
) -> Option<&'a KeptRun> {
    runs.into_iter()
        .filter(|run| run.took(claim))
        .max_by_key(|run| (run.ended_at.is_none(), run.started_at))
}
