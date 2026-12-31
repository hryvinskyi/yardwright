//! How long a project's records are kept: conversations a while after their last message, the
//! event log for less, a token's writes to the tracker for the hour they are counted over, a
//! commit status the forge wrote while its commit heads an open pull request, a file sent ahead of a
//! note for a day, and what one pass of the daily job removed.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use crate::commit::CommitSha;
use crate::run::order::RunOrder;
use crate::tracker::{LEDGER_WINDOW, TrackerRepo};

/// How long a conversation is kept after its last message (or its start, when it has none).
pub const THREADS_KEPT: Duration = Duration::days(180);

/// How long an event of the log is kept.
pub const EVENTS_KEPT: Duration = Duration::days(90);

/// How long the steps of a run are kept after its end.
pub const RUN_STEPS_KEPT: Duration = Duration::days(30);

/// How long the steps of a run nobody reported over are kept after its latest report.
pub const SILENT_RUN_STEPS_KEPT: Duration = Duration::days(90);

/// The moments before which a run's steps are past their date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepsPast {
    /// Those of a run that ended before this.
    pub ended: OffsetDateTime,
    /// Those of a run that never ended and was last reported before this.
    pub silent: OffsetDateTime,
}

/// How long an order a member placed for their machine is kept once it is no longer open, and a
/// listener once it was last heard.
pub const RUN_ORDERS_KEPT: Duration = Duration::days(7);

/// How long a file a member sent ahead waits for the note it is for, and a picture for the words to
/// a run it goes with.
pub const DRAFTS_KEPT: Duration = Duration::days(1);

/// How long a proposal of a candidate is kept after it closed. The last one that was published to a
/// recipient stays longer: it tells what works there.
pub const PROPOSALS_KEPT: Duration = Duration::days(180);

/// The moments before which the orders for members' machines, and their listeners, are past their
/// date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunOrdersPast {
    /// One that waited and was placed before this: no machine took it in time.
    pub placed: OffsetDateTime,
    /// One taken before this: no machine said how it went.
    pub taken: OffsetDateTime,
    /// One refused before this.
    pub refused: OffsetDateTime,
    /// A listener last heard before this.
    pub heard: OffsetDateTime,
}

/// The moments before which records are past their date, for a pass at one time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cutoffs {
    /// A conversation quiet since before this is past its date.
    pub threads: OffsetDateTime,
    /// An event appended before this is past its date.
    pub events: OffsetDateTime,
    /// A write to the tracker made before this no longer counts against its token's hour.
    pub tracker_writes: OffsetDateTime,
    /// The steps of the managed runs.
    pub run_steps: StepsPast,
    /// The orders for members' machines, and their listeners.
    pub run_orders: RunOrdersPast,
    /// A file sent ahead of its note, or a picture sent ahead of the words to a run, before this is
    /// past its date: what it was for was never sent.
    pub drafts: OffsetDateTime,
    /// A proposal closed before this is past its date.
    pub proposals: OffsetDateTime,
}

impl Cutoffs {
    /// The cutoffs of a pass at `now`.
    pub fn at(now: OffsetDateTime) -> Self {
        Self {
            threads: now - THREADS_KEPT,
            events: now - EVENTS_KEPT,
            tracker_writes: now - LEDGER_WINDOW,
            run_steps: StepsPast {
                ended: now - RUN_STEPS_KEPT,
                silent: now - SILENT_RUN_STEPS_KEPT,
            },
            run_orders: RunOrdersPast {
                placed: now - RUN_ORDERS_KEPT - RunOrder::WAITS,
                taken: now - RUN_ORDERS_KEPT - RunOrder::ANSWERS,
                refused: now - RUN_ORDERS_KEPT,
                heard: now - RUN_ORDERS_KEPT,
            },
            drafts: now - DRAFTS_KEPT,
            proposals: now - PROPOSALS_KEPT,
        }
    }
}

/// What keeps a conversation past its date.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Keeps {
    /// It is about a work item that is still open: kept as long as the item is.
    pub open_item: bool,
    /// It carries an escalation no arbiter has settled: kept until one does.
    pub open_escalation: bool,
}

/// Whether a conversation is past its date: quiet since before the cutoff, and nothing keeps it.
pub fn thread_expired(last_activity: OffsetDateTime, keeps: Keeps, cutoffs: &Cutoffs) -> bool {
    !(keeps.open_item || keeps.open_escalation) && last_activity < cutoffs.threads
}

/// Whether a commit status the forge wrote on commit `sha` of `repo` has outlived its use: no
/// open pull request of the repository, among `open_heads`, has that commit as its head. Nothing
/// writes on such a commit again, and a closed pull request needs no status taken back.
pub fn status_outlived(
    repo: &TrackerRepo,
    sha: &CommitSha,
    open_heads: &BTreeSet<(TrackerRepo, CommitSha)>,
) -> bool {
    !open_heads.contains(&(repo.clone(), sha.clone()))
}

/// What one pass removed from a project.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PruneCounts {
    /// Conversations.
    pub threads: u64,
    /// Messages, those of the conversations removed.
    pub messages: u64,
    /// Events of the log.
    pub events: u64,
    /// Writes to the tracker past the hour they are counted over; none in a count logged before
    /// they were counted.
    #[serde(default)]
    pub tracker_writes: u64,
    /// Commit statuses the forge wrote on commits no open pull request has as its head; none in a
    /// count logged before they were counted.
    #[serde(default)]
    pub forge_statuses: u64,
    /// Proposals of candidates; none in a count logged before they were counted.
    #[serde(default)]
    pub proposals: u64,
}

impl PruneCounts {
    /// Whether the pass removed nothing.
    pub fn is_empty(&self) -> bool {
        self.threads == 0
            && self.messages == 0
            && self.events == 0
            && self.tracker_writes == 0
            && self.forge_statuses == 0
            && self.proposals == 0
    }
}
