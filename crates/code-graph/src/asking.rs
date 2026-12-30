//! How much of an answer is wanted, and for how long it is worked on.

use yw_code_engine::Limits as EngineLimits;
use yw_code_model::answer::Continuation;
use yw_code_model::gaps::StopReason;
use yw_code_model::reader::Budget;

use crate::error::Result;

/// The longest part of an answer, in bytes of JSON.
const MOST_ANSWER_BYTES: usize = 1024 * 1024;

/// The size of one part of an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// How many steps away from the start links are followed, 0 to 8.
    pub depth: u32,
    /// How many definitions the part holds, 1 to 200.
    pub limit: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            depth: 2,
            limit: 40,
        }
    }
}

/// How a question is asked.
#[derive(Clone, Copy)]
pub struct Asking<'a> {
    /// The size of the part.
    pub limits: Limits,
    /// What ends the work on the answer. Bringing the graph up to date is no part of that.
    pub budget: &'a dyn Budget,
    /// Where to go on, as the part before this one said.
    pub more: Option<&'a Continuation>,
    /// Whether the beginnings of the first definitions are given with the answer: of those that the
    /// question names, or of those that changed.
    pub texts: bool,
}

impl Default for Asking<'_> {
    fn default() -> Self {
        Self {
            limits: Limits::default(),
            budget: &Unlimited,
            more: None,
            texts: false,
        }
    }
}

impl Asking<'_> {
    pub(crate) fn limits(&self) -> Result<EngineLimits> {
        let Limits { depth, limit } = self.limits;
        Ok(EngineLimits::new(depth, limit, MOST_ANSWER_BYTES)?)
    }
}

/// A budget that never ends.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Unlimited;

impl Budget for Unlimited {
    fn stop(&self) -> Option<StopReason> {
        None
    }
}
