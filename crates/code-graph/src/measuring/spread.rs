//! How far many values of one thing lie apart.

#[cfg(test)]
#[path = "spread_tests.rs"]
mod tests;

use serde::Serialize;

/// The middle and the upper end of many values. Each of the three is one of the values and no mean.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Spread<T> {
    /// Half of the values are no larger than this one.
    pub p50: T,
    /// Of a hundred values 95 are no larger than this one.
    pub p95: T,
    /// The largest one.
    pub largest: T,
    /// How many values there are.
    pub values: usize,
}

impl<T: Copy + Ord> Spread<T> {
    /// The spread of values in any order; none when there is none.
    pub fn of(mut values: Vec<T>) -> Option<Self> {
        values.sort_unstable();
        let nearest = |percent: usize| {
            let rank = values.len().saturating_mul(percent).div_ceil(100);
            values.get(rank.checked_sub(1)?).copied()
        };
        Some(Self {
            p50: nearest(50)?,
            p95: nearest(95)?,
            largest: nearest(100)?,
            values: values.len(),
        })
    }
}

impl<T> Spread<T> {
    /// The same in another unit, which has to keep the order.
    pub fn map<U>(self, change: impl Fn(T) -> U) -> Spread<U> {
        Spread {
            p50: change(self.p50),
            p95: change(self.p95),
            largest: change(self.largest),
            values: self.values,
        }
    }
}
