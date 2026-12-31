//! The ids of files, which stand in the order of their paths.
//!
//! So rows come in one order from a view that was built at once and from one that went through many
//! changes, and a page that ends early ends at the same row in both.

/// How far the ids of neighbours lie apart when nothing presses them together.
pub(crate) const STEP: u64 = 1 << 20;

/// The ids of files in the order of their paths, where some have one already and keep it. None when no
/// ids are left between two of those.
pub(crate) fn between(known: &[Option<u64>]) -> Option<Vec<u64>> {
    let mut ids = Vec::with_capacity(known.len());
    let mut last = 0_u64;
    for run in known.chunk_by(|one, _| one.is_none()) {
        // Only the end of a run can have an id.
        let (next, new) = match run.split_last() {
            Some((Some(next), new)) => (Some(*next), new),
            Some((None, _)) | None => (None, run),
        };
        let parts = u64::try_from(new.len()).ok()?.checked_add(1)?;
        let step = match next {
            Some(next) => next.checked_sub(last)? / parts,
            None => STEP,
        };
        if step == 0 {
            return None;
        }
        for _ in new {
            last = last.checked_add(step)?;
            ids.push(last);
        }
        if let Some(next) = next {
            ids.push(next);
            last = next;
        }
    }
    Some(ids)
}
