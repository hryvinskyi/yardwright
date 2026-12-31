//! Which published commit a checkout lies on.

use yw_client::api::CodeTarget;
use yw_code_graph::{History, Order, Result};
use yw_code_model::publication::Generation;
use yw_code_model::snapshot::Revision;

/// The kept generation whose commit is the last one before this commit, or the commit itself; none when
/// this clone knows of none. Of several of one commit the one that is read now counts, and then the last.
pub fn nearest<'c>(
    history: History<'_>,
    target: &'c CodeTarget,
    commit: &Revision,
) -> Result<Option<&'c Generation>> {
    let mut found: Option<(u64, &Generation)> = None;
    for generation in &target.generations {
        let after = match history.order(&generation.revision, commit)? {
            Order::Same => 0,
            Order::After => history.distance(commit, &generation.revision)?.ahead,
            Order::Before | Order::Apart | Order::Unknown => continue,
        };
        let is_nearer = found.is_none_or(|(least, _)| after < least);
        let is_read = generation.number == target.pointer.generation;
        if is_nearer || is_read && found.is_some_and(|(least, _)| after == least) {
            found = Some((after, generation));
        }
    }
    Ok(found.map(|(_, generation)| generation))
}
