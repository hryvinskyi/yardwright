//! How what an agent's program prints while it works becomes the steps of its run.

use yw_domain::run::step::{RunStepBody, StepId};

/// A step one line of a program's output told of. Whoever writes it down gives it its number and
/// its time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToldStep {
    /// The helper that did it; `None` for the agent the program was started for.
    pub agent: Option<StepId>,
    /// What happened.
    pub body: RunStepBody,
}

/// Reads what one start of a program prints, a whole line at a time and in order. A line it does not
/// understand tells of nothing: another version of the program may print what this one does not know,
/// and the work goes on all the same.
pub trait StepReader: Send {
    /// The steps `line` tells of.
    fn read(&mut self, line: &str) -> Vec<ToldStep>;
}

/// Hears the steps of the agents at work, each as soon as it is told.
pub trait StepSink: Sync {
    /// Takes the next step.
    fn told(&self, step: ToldStep);
}

/// The reader of a program that tells of no step.
pub struct Silent;

impl StepReader for Silent {
    fn read(&mut self, _line: &str) -> Vec<ToldStep> {
        Vec::new()
    }
}
