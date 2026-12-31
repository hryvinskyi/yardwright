//! How several ranked lists become one, and which vectors lie close to another.

use std::collections::BTreeMap;

use crate::ports::Vector;

/// The constant of reciprocal rank fusion: an entry scores `1 / (RRF_K + rank)` in each list it is
/// in, its rank counted from 1, and its score is the sum. A large constant keeps the first places
/// of one list from outweighing an entry that several lists hold.
pub const RRF_K: f64 = 60.0;

/// The least cosine between the vectors of two texts at which one matches the other by meaning.
pub const MIN_COSINE: f64 = 0.55;

/// The entries of every list, best first, each with the sum of its reciprocal ranks; entries of
/// equal score in the order of their ids.
pub fn fuse<I: Ord + Copy>(lists: &[&[I]]) -> Vec<(I, f64)> {
    let mut scores: BTreeMap<I, f64> = BTreeMap::new();
    for list in lists {
        for (rank, id) in (1_u32..).zip(*list) {
            *scores.entry(*id).or_default() += 1.0 / (RRF_K + f64::from(rank));
        }
    }
    let mut fused: Vec<(I, f64)> = scores.into_iter().collect();
    fused.sort_by(|left, right| right.1.total_cmp(&left.1).then(left.0.cmp(&right.0)));
    fused
}

/// The vectors that lie close to one, found by looking at them one after another.
#[derive(Debug)]
pub struct Close<'a, I> {
    to: &'a Vector,
    found: Vec<(I, f64)>,
}

impl<'a, I: Ord + Copy> Close<'a, I> {
    /// Nothing yet that lies close to this vector.
    pub const fn to(vector: &'a Vector) -> Self {
        Self {
            to: vector,
            found: Vec::new(),
        }
    }

    /// Keeps what has these numbers as its vector when that lies at least [`MIN_COSINE`] from the
    /// one that is compared with. Numbers of another length are no match.
    pub fn compare(&mut self, id: I, numbers: &[f32]) {
        if let Some(cosine) = cosine(self.to.values(), numbers)
            && cosine >= MIN_COSINE
        {
            self.found.push((id, cosine));
        }
    }

    /// What was kept, the closest first; those as close in the order of their ids.
    pub fn ranked(mut self) -> Vec<I> {
        self.found
            .sort_by(|left, right| right.1.total_cmp(&left.1).then(left.0.cmp(&right.0)));
        self.found.into_iter().map(|(id, _)| id).collect()
    }
}

/// The cosine of the angle between two vectors of one length, `None` for vectors of two lengths or
/// a vector of length zero.
fn cosine(left: &[f32], right: &[f32]) -> Option<f64> {
    if left.len() != right.len() {
        return None;
    }
    let (mut dot, mut left_norm, mut right_norm) = (0.0_f64, 0.0_f64, 0.0_f64);
    for (a, b) in left.iter().zip(right) {
        let (a, b) = (f64::from(*a), f64::from(*b));
        dot += a * b;
        left_norm += a * a;
        right_norm += b * b;
    }
    let norms = left_norm.sqrt() * right_norm.sqrt();
    (norms > 0.0).then_some(dot / norms)
}
