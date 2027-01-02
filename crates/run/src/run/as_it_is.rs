//! Work that is judged as it is, before any agent touches it.

use serde::{Deserialize, Serialize};

use yw_domain::run::pipeline::PipelineName;

use super::{Assignment, Failure, Run, State};
use crate::outcome::Checks;

/// What becomes of work that is judged as it is once a judge refuses it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AsItIs {
    /// It goes back to the agent, as any other work does.
    OrMended,
    /// It ends there: its person asked for this work and for no other.
    OrNotAtAll,
}

impl Run {
    /// Whether the work on its branch is judged now as it is, and what becomes of it when it is refused.
    pub const fn as_it_is(&self) -> Option<AsItIs> {
        self.as_it_is
    }

    /// The state of work that these steps refused, by a check or a review: back with the agent for this
    /// `assignment`, or over with that for its reason.
    pub(super) fn refused(
        &mut self,
        assignment: Assignment,
        by: &[PipelineName],
        why: impl FnOnce() -> String,
    ) -> State {
        match self.as_it_is {
            Some(AsItIs::OrNotAtAll) => State::Failed(Failure::Broken(why())),
            Some(AsItIs::OrMended) | None => self.refused_by_steps(by, assignment),
        }
    }

    /// Forgets that its work is judged as it is once an agent has it or it is over.
    pub(super) fn is_judged(&mut self) {
        if !self.state.is_working() || matches!(self.state, State::Implementing(_)) {
            self.as_it_is = None;
        }
    }
}

/// That these `checks` refused the work, by the names of those that did.
pub(super) fn refused_by(checks: &Checks) -> String {
    let refused = checks.all().iter().filter(|check| !check.passed);
    let names: Vec<_> = refused.map(|check| format!("\"{}\"", check.name)).collect();
    let checks = if names.len() == 1 { "check" } else { "checks" };
    format!(
        "the {checks} {} refused the work as it is",
        names.join(", ")
    )
}
