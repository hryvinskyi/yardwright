//! Where the orders of runs are kept.

use std::fs;
use std::path::Path;

use yw_domain::ids::RunOrderId;

use super::{Kept, Word};
use crate::commands::work_dir::WorkDir;
pub(super) use crate::commands::work_dir::{Hold, WORD};
pub(in super::super) use crate::commands::work_dir::{OUTPUT, clear_old, output_in};

/// The directory of one order.
pub(in super::super) type OrderDir = WorkDir<Kept, Word>;

impl OrderDir {
    /// The directory of the order `id` among those in `orders`, whether it exists or not.
    pub(in super::super) fn of(orders: &Path, id: RunOrderId) -> Self {
        Self::at(orders.join(id.to_string()))
    }

    /// Every order that is written down in `orders`.
    pub(in super::super) fn all(orders: &Path) -> Vec<(RunOrderId, Self)> {
        fs::read_dir(orders)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
            .map(|id| (RunOrderId(id), Self::of(orders, RunOrderId(id))))
            .collect()
    }
}
