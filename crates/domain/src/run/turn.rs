//! What a run asks of the person who runs it: to come, to let it work, or nothing more; and since which
//! of its reports.

use super::{KeptRun, RunReport, RunStanding, RunState};

/// What a run asks of the person who runs it. Every run is one of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStands {
    /// It waits for a person: for an answer, for a decision on its pull request, or because something
    /// other than the work stopped it.
    Waits,
    /// It goes on by itself.
    Works,
    /// It is over.
    Over,
}

impl RunStands {
    /// What a run in `state` asks of the person who runs it. Until it is over, one that is `held_up`
    /// waits for them, whatever it was at.
    pub const fn of(state: RunState, held_up: bool) -> Self {
        match state {
            RunState::Merged
            | RunState::Rejected
            | RunState::Answered
            | RunState::Failed
            | RunState::Stopped => Self::Over,
            RunState::WaitingForAnswer | RunState::WaitingForPerson => Self::Waits,
            RunState::Preparing
            | RunState::Implementing
            | RunState::Checking
            | RunState::Rechecking
            | RunState::Reviewing
            | RunState::Publishing
            | RunState::WaitingForCi => {
                if held_up {
                    Self::Waits
                } else {
                    Self::Works
                }
            }
        }
    }
}

impl RunStanding {
    /// What the run asks of the person who runs it.
    pub const fn stands(&self) -> RunStands {
        RunStands::of(self.state, self.held_up)
    }

    /// Whether a report of a run that stands so always has a reason. That of a run whose pull request
    /// waits can have one, for further work that failed.
    const fn has_a_reason(&self) -> bool {
        self.held_up || matches!(self.state, RunState::Failed)
    }
}

impl RunReport {
    /// Whether the run waits for what it waited for as `earlier` came, or is over in the same way. How its
    /// checks go says nothing of that, and neither does an earlier report that always has a reason and has
    /// none here, as after its project moved to another server. Where a run can have one or none, nobody can
    /// tell a lost reason from none, so a pull request whose further work failed may call its person once
    /// more after such a move.
    fn stands_as(&self, earlier: &Self) -> bool {
        let (now, before) = (&self.standing, &earlier.standing);
        let is_reason_lost = before.has_a_reason() && earlier.reason.is_none();
        now.state == before.state
            && now.held_up == before.held_up
            && now.round == before.round
            && (is_reason_lost || self.reason == earlier.reason)
    }
}

/// What a run asks of the person who runs it, and since when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunTurn {
    /// What it asks.
    pub stands: RunStands,
    /// The number of the report with which it last began to wait for a person, or was over; 0 when it
    /// never was so since the server keeps the number.
    pub seq: u64,
}

impl KeptRun {
    /// What the run asks of the person who runs it, and since when.
    pub const fn turn(&self) -> RunTurn {
        RunTurn {
            stands: self.report.standing.stands(),
            seq: self.turned_seq,
        }
    }

    /// The number of the report with which the run last began to wait for a person or was over, once
    /// `report` of it came after `before`. The machine tells only how the run stands now, so one that
    /// waits for something else than before, or for another reason, began to wait anew, whatever it did in
    /// between. One that worked in between, unheard, and waits for the same again looks as if it had gone
    /// on waiting.
    pub(super) fn turned_by(before: Option<&Self>, report: &RunReport) -> u64 {
        let calls_again = report.standing.stands() != RunStands::Works
            && !before.is_some_and(|kept| report.stands_as(&kept.report));
        if calls_again {
            report.seq
        } else {
            before.map_or(0, |kept| kept.turned_seq)
        }
    }
}
