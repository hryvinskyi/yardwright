//! How the text list and the meaning list become one ranking.

use std::collections::BTreeMap;

use yw_app::ports::Vector;
use yw_domain::ids::ItemId;

/// The constant of reciprocal rank fusion: an item scores `1 / (RRF_K + rank)` in each list it is
/// in, its rank counted from 1, and its score is the sum. A large constant keeps the first places
/// of one list from outweighing an item both lists hold.
pub const RRF_K: f64 = 60.0;

/// The least cosine between a phrase's vector and an item's at which the item matches by meaning.
pub const MIN_COSINE: f64 = 0.55;

/// The items of every list, best first, each with the sum of its reciprocal ranks; items of equal
/// score in the order of their ids.
pub(crate) fn fuse(lists: &[&[ItemId]]) -> Vec<(ItemId, f64)> {
    let mut scores: BTreeMap<ItemId, f64> = BTreeMap::new();
    for list in lists {
        for (place, item) in list.iter().enumerate() {
            let rank = (place + 1) as f64;
            *scores.entry(*item).or_default() += 1.0 / (RRF_K + rank);
        }
    }
    let mut fused: Vec<(ItemId, f64)> = scores.into_iter().collect();
    fused.sort_by(|left, right| right.1.total_cmp(&left.1).then(left.0.cmp(&right.0)));
    fused
}

/// The items whose vectors lie at least [`MIN_COSINE`] from `query`, closest first; items as close
/// in the order of their ids. A vector of another length than the query's is no match.
pub(crate) fn meaning_list(query: &Vector, rows: &[(ItemId, Vector)]) -> Vec<ItemId> {
    let mut close: Vec<(ItemId, f64)> = rows
        .iter()
        .filter_map(|(item, vector)| {
            cosine(query, vector)
                .filter(|cosine| *cosine >= MIN_COSINE)
                .map(|cosine| (*item, cosine))
        })
        .collect();
    close.sort_by(|left, right| right.1.total_cmp(&left.1).then(left.0.cmp(&right.0)));
    close.into_iter().map(|(item, _)| item).collect()
}

/// The cosine of the angle between two vectors of one length, `None` for vectors of two lengths or
/// a vector of length zero.
fn cosine(left: &Vector, right: &Vector) -> Option<f64> {
    let (left, right) = (left.values(), right.values());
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
