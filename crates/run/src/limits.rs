//! What a run may take, and what it took.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::Duration;

/// An amount of US dollars, in millionths.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Money(u64);

impl Money {
    /// An amount of `micros` millionths of a dollar.
    pub const fn from_micros(micros: u64) -> Self {
        Self(micros)
    }

    /// An amount of dollars, rounded up to a millionth, so that a cost is never taken for less than
    /// it is; nothing for an amount below zero.
    pub fn from_dollars(dollars: f64) -> Self {
        let micros = (dollars * 1_000_000.0).ceil();
        if micros > 0.0 {
            // Written out and read, as a number with a fraction has no checked way to a whole one.
            Self(format!("{micros:.0}").parse().unwrap_or(u64::MAX))
        } else {
            Self(0)
        }
    }

    /// This less `other`, and nothing when `other` is more.
    #[must_use]
    pub const fn less(self, other: Self) -> Self {
        Self(self.0.saturating_sub(other.0))
    }

    /// The amount in millionths of a dollar.
    pub const fn micros(self) -> u64 {
        self.0
    }
}

/// What a run may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "LimitsRecord", into = "LimitsRecord")]
pub struct Limits {
    time: Duration,
    fix_rounds: u32,
    budget: Option<Money>,
    tokens: Option<u64>,
}

/// Why limits cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum LimitsError {
    /// The time is zero or less.
    #[error("a run needs a time limit longer than zero")]
    NoTime,
    /// The budget is zero.
    #[error("a run needs a budget above zero, or none")]
    NoBudget,
    /// The token allowance is zero.
    #[error("a run needs a token budget above zero, or none")]
    NoTokens,
}

impl Limits {
    /// At most `time` of work and `fix_rounds` rounds of fixing after the first result, and at most
    /// `budget` where the agents report what they cost; no limit on money without one.
    ///
    /// # Errors
    /// [`LimitsError`] for a time or a budget under which no run could start.
    pub fn new(
        time: Duration,
        fix_rounds: u32,
        budget: Option<Money>,
    ) -> Result<Self, LimitsError> {
        if time <= Duration::ZERO {
            return Err(LimitsError::NoTime);
        }
        if budget == Some(Money::default()) {
            return Err(LimitsError::NoBudget);
        }
        Ok(Self {
            time,
            fix_rounds,
            budget,
            tokens: None,
        })
    }

    /// Bounds the total number of tokens the run's agents may use.
    ///
    /// # Errors
    /// The token allowance is zero.
    pub fn with_tokens(mut self, tokens: Option<u64>) -> Result<Self, LimitsError> {
        if tokens == Some(0) {
            return Err(LimitsError::NoTokens);
        }
        self.tokens = tokens;
        Ok(self)
    }

    /// The allowance for input and output tokens across all agents, if configured.
    pub const fn tokens(self) -> Option<u64> {
        self.tokens
    }

    /// Whether a token allowance has been reached or cannot be checked.
    pub(crate) fn token_limit(self, spent: Spent) -> Option<Limit> {
        let tokens = self.tokens?;
        if spent.known_tokens >= tokens {
            Some(Limit::Tokens)
        } else if spent.tokens_unknown {
            Some(Limit::UnknownTokens)
        } else {
            None
        }
    }

    /// How long the work may take.
    pub const fn time(self) -> Duration {
        self.time
    }

    /// What the agents may cost, if that is bounded.
    pub const fn budget(self) -> Option<Money> {
        self.budget
    }

    /// How many times the work may go back to the agent.
    pub const fn fix_rounds(self) -> u32 {
        self.fix_rounds
    }

    /// Whether `spent` is all the time there is.
    pub fn out_of_time(self, spent: Spent) -> bool {
        spent.time >= self.time
    }

    /// Whether `spent` is all the money there is, as far as its cost is known.
    pub fn out_of_budget(self, spent: Spent) -> bool {
        self.budget.is_some_and(|budget| spent.known >= budget)
    }

    /// The time left after `spent`, never less than zero.
    pub fn time_left(self, spent: Spent) -> Duration {
        (self.time - spent.time).max(Duration::ZERO)
    }

    /// The money left after `spent`, as far as its cost is known; none without a budget.
    pub fn budget_left(self, spent: Spent) -> Option<Money> {
        self.budget.map(|budget| budget.less(spent.known))
    }
}

/// A limit that ends a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Limit {
    /// The time is used up.
    Time,
    /// The current agent exceeded its role's time allowance.
    RoleTime,
    /// The money is used up.
    Budget,
    /// The token allowance is used up.
    Tokens,
    /// There is a token allowance and part of the usage is unknown.
    UnknownTokens,
}

/// What a run took so far. The time is the time its work took, so a run picked up again after its
/// machine was off has the same time left as before.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spent {
    time: Duration,
    known: Money,
    unpriced: bool,
    #[serde(default)]
    known_tokens: u64,
    #[serde(default)]
    tokens_unknown: bool,
}

impl Spent {
    /// One piece of work that took `time` and cost nothing: a check, a push.
    pub const fn time(time: Duration) -> Self {
        Self {
            time,
            known: Money(0),
            unpriced: false,
            known_tokens: 0,
            tokens_unknown: false,
        }
    }

    /// One piece of an agent's work that took `time` and cost `cost`, or a cost its program did not
    /// report. Its command usage can also be known independently of its cost.
    pub fn agent(time: Duration, cost: Option<Money>, tokens: Option<u64>) -> Self {
        Self {
            time,
            known: cost.unwrap_or_default(),
            unpriced: cost.is_none(),
            known_tokens: tokens.unwrap_or_default(),
            tokens_unknown: tokens.is_none(),
        }
    }

    /// This and `more` together.
    #[must_use]
    pub fn plus(self, more: Self) -> Self {
        Self {
            time: self.time.saturating_add(more.time),
            known: Money(self.known.0.saturating_add(more.known.0)),
            unpriced: self.unpriced || more.unpriced,
            known_tokens: self.known_tokens.saturating_add(more.known_tokens),
            tokens_unknown: self.tokens_unknown || more.tokens_unknown,
        }
    }

    /// The time the work took.
    pub const fn worked(self) -> Duration {
        self.time
    }

    /// The known subtotal of input and output tokens.
    pub const fn known_tokens(self) -> u64 {
        self.known_tokens
    }

    /// Whether any command's input or output usage is unknown.
    pub const fn tokens_unknown(self) -> bool {
        self.tokens_unknown
    }

    /// The known subtotal of what the work cost.
    pub const fn known_cost(self) -> Money {
        self.known
    }

    /// What the work cost; none when any part of it has a cost nobody reported, since the sum of
    /// the rest would read as the whole.
    pub const fn cost(self) -> Option<Money> {
        if self.unpriced {
            None
        } else {
            Some(self.known)
        }
    }
}

/// Limits as they are stored, read back through [`Limits::new`].
#[derive(Serialize, Deserialize)]
struct LimitsRecord {
    time: Duration,
    fix_rounds: u32,
    budget: Option<Money>,
    #[serde(default)]
    tokens: Option<u64>,
}

impl From<Limits> for LimitsRecord {
    fn from(limits: Limits) -> Self {
        Self {
            time: limits.time,
            fix_rounds: limits.fix_rounds,
            budget: limits.budget,
            tokens: limits.tokens,
        }
    }
}

impl TryFrom<LimitsRecord> for Limits {
    type Error = LimitsError;

    fn try_from(record: LimitsRecord) -> Result<Self, Self::Error> {
        Self::new(record.time, record.fix_rounds, record.budget)?.with_tokens(record.tokens)
    }
}
