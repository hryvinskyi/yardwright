//! What the events of members' machines tell: their hooks, worktrees and runs.

use serde::{Deserialize, Serialize};

use crate::ids::{ItemId, MemberId};
use crate::report::{DayCounts, Feedback, FeedbackReason, ReportDay};
use crate::run::{KeptRun, RunKey, RunState};
use crate::session::HostName;
use crate::slot::Purpose;
use crate::worktree::{HolderKind, WorktreeName};

/// A member's machine reported what it counted on a day: refusals and failures by kind, and how
/// long hooks took. Never a path, a command line or a work item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookReported {
    /// The member.
    pub member: MemberId,
    /// Their machine.
    pub host: HostName,
    /// The day, in UTC.
    pub day: ReportDay,
    /// What was counted.
    #[serde(flatten)]
    pub counts: DayCounts,
}

/// A member's agent gave feedback on the guard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackGiven {
    /// The member.
    pub member: MemberId,
    /// What it is about.
    pub about: Feedback,
    /// Why, as the member wrote it.
    pub reason: FeedbackReason,
}

/// A worktree of a member's pool was taken. Every member of the project sees it, as every member's
/// board shows the hold; so it carries only what the board shows of the hold — never the machine,
/// the pool, the session or the agent, which stay on the member's machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeTaken {
    /// The member whose pool it is.
    pub member: MemberId,
    /// The host of the session that took it.
    pub host: HostName,
    /// The worktree.
    pub worktree: WorktreeName,
    /// Whether a session or one of its agents holds it.
    pub holder: HolderKind,
    /// Why.
    pub purpose: Purpose,
}

/// Why a worktree hold ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeReleaseCause {
    /// Its member, or an admin, released it.
    Released,
    /// Its holder went unseen for longer than its kind of holder may.
    Silent,
    /// The session holding it, or whose agent held it, ended.
    SessionEnded,
    /// The member was removed from the project.
    MemberRemoved,
}

/// A worktree hold ended. Carries what [`WorktreeTaken`] carries, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeReleased {
    /// The member whose pool it is.
    pub member: MemberId,
    /// The host of the session that held it.
    pub host: HostName,
    /// The worktree.
    pub worktree: WorktreeName,
    /// Whether a session or one of its agents held it.
    pub holder: HolderKind,
    /// Why it was held.
    pub purpose: Purpose,
    /// Why it ended.
    pub cause: WorktreeReleaseCause,
    /// The admin who ended another member's hold or removed the member; `None` when the member
    /// released it, when it ended on its own, or when the service's operator acted from the
    /// server's command line.
    pub by: Option<MemberId>,
}

/// A managed run stands elsewhere than it was last reported, tells every member another story of
/// its change, got the pictures of its story, changed another number of files or lines, waits for
/// the member who runs it for another reason, or tells them something new of its sessions, of its
/// turns or of how its pull request went apart from it. Carries where it stands, and never why it
/// stopped. It is no part of the history of the items it names: a run moves many times, and what it
/// does to an item is told by the item's own events.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunMoved {
    /// The run.
    pub run: RunKey,
    /// The member who runs it.
    pub member: MemberId,
    /// What it works on, the item it was started for first.
    pub items: Vec<ItemId>,
    /// Its state.
    pub state: RunState,
    /// Whether something other than the work stopped it.
    pub held_up: bool,
}

impl RunMoved {
    /// Where `run` stands now.
    pub fn of(run: &KeptRun) -> Self {
        let report = &run.report;
        Self {
            run: run.run.clone(),
            member: run.member,
            items: report.items.all().iter().map(|item| item.item).collect(),
            state: report.standing.state,
            held_up: report.standing.held_up,
        }
    }
}
