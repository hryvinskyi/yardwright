//! What a run took of what it may take, as its machine counts it.

use serde::{Deserialize, Serialize};

/// An amount that every reader holds exactly, a browser too. One too large for that is the largest
/// there is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "u64", into = "u64")]
pub struct Amount(u64);

impl Amount {
    /// The largest: up to it a double holds every whole number.
    pub const MAX: u64 = (1 << 53) - 1;
}

impl From<u64> for Amount {
    fn from(amount: u64) -> Self {
        Self(amount.min(Self::MAX))
    }
}

impl From<Amount> for u64 {
    fn from(amount: Amount) -> Self {
        amount.0
    }
}

/// How much of one thing a run took, and how much it may take.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Measure {
    /// How much it took, as far as that is known.
    pub taken: Amount,
    /// Whether part of it is not known, so that the run took this much at least.
    #[serde(default)]
    pub partial: bool,
    /// The most it may take; `None` when nothing limits it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<Amount>,
}

/// What a run took so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSpending {
    /// How long its work took, in milliseconds.
    pub time_ms: Measure,
    /// What its agents cost, in millionths of a US dollar.
    pub cost_micros: Measure,
    /// The tokens its agents read and wrote.
    pub tokens: Measure,
    /// How many times the work went back to the agent.
    pub fixes: Measure,
}
