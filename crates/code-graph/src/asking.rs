//! How much of an answer is wanted, and for how long it is worked on.

use std::time::Duration;

use yw_code_engine::Limits as EngineLimits;
use yw_code_model::answer::Continuation;
use yw_code_model::gaps::StopReason;
use yw_code_model::reader::Budget;

use crate::error::Result;

/// How long one part of an answer is, unless it is said otherwise.
const USUAL_BYTES: usize = 1024 * 1024;

/// How long programs may answer about one state of the code, unless it is said otherwise.
const ANSWERS_WITHIN: Duration = Duration::from_secs(60);

/// The size of one part of an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// How many steps away from the start links are followed, 0 to 8.
    pub depth: u32,
    /// How many definitions the part holds, 1 to 200.
    pub limit: usize,
    /// How long the part is, in bytes of JSON. One thing it holds always, however long that is. The
    /// beginnings of definitions and the words of programs come on top.
    pub bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            depth: 2,
            limit: 40,
            bytes: USUAL_BYTES,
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
    /// Whether the programs that are allowed on this machine are asked about what the answer leaves
    /// open, and then what ends the work on the answer that follows. Waiting for them is no part of
    /// either budget. A part after the first asks none: what they said of the first is kept.
    pub verify: Option<&'a dyn Budget>,
    /// How long programs may answer about one state of the code, all their answers together. The time
    /// that a program takes to begin is not counted, and an answer that is awaited ends by the limit of
    /// its program.
    pub answers_within: Duration,
    /// What ends the asking of programs before that. It is looked at before each place that they would
    /// be asked about.
    pub asks_until: &'a dyn Budget,
}

impl Default for Asking<'_> {
    fn default() -> Self {
        Self {
            limits: Limits::default(),
            budget: &Unlimited,
            more: None,
            texts: false,
            verify: None,
            answers_within: ANSWERS_WITHIN,
            asks_until: &Unlimited,
        }
    }
}

impl Asking<'_> {
    pub(crate) fn limits(&self) -> Result<EngineLimits> {
        let Limits {
            depth,
            limit,
            bytes,
        } = self.limits;
        Ok(EngineLimits::new(depth, limit, bytes)?)
    }

    /// The budget of the answer after programs were asked; none when they are not.
    pub(crate) const fn verifying(&self) -> Option<&dyn Budget> {
        match self.more {
            Some(_) => None,
            None => self.verify,
        }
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
