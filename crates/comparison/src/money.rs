//! What attempts cost, as far as anybody knows it.

use serde::{Deserialize, Serialize};

/// An amount of money, in millionths of its unit.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Money(u64);

impl Money {
    /// An amount of `micros` millionths.
    pub const fn from_micros(micros: u64) -> Self {
        Self(micros)
    }

    /// The amount in millionths.
    pub const fn micros(self) -> u64 {
        self.0
    }

    /// This and `other` together.
    #[must_use]
    pub const fn and(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }

    /// This less `other`, and nothing when `other` is more.
    #[must_use]
    pub const fn less(self, other: Self) -> Self {
        Self(self.0.saturating_sub(other.0))
    }

    /// One of `parts` equal parts, rounded up, so that a part is never taken for less than it is;
    /// nothing for no parts.
    pub fn shared_by(self, parts: usize) -> Option<Self> {
        let parts = u64::try_from(parts).ok().filter(|parts| *parts > 0)?;
        Some(Self(self.0.div_ceil(parts)))
    }
}

/// What an attempt cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Price {
    /// All of it is known.
    Known(Money),
    /// This much is known, and something of it has no price.
    AtLeast(Money),
}

impl Price {
    /// The part that is known.
    pub const fn known(self) -> Money {
        match self {
            Self::Known(known) | Self::AtLeast(known) => known,
        }
    }
}
