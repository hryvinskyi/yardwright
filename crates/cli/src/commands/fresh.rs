//! How long what this machine heard from the server holds.

use std::time::{Duration, SystemTime};

/// How old a word of the server may be for something to begin on it.
const FRESH: Duration = Duration::from_secs(60);

/// Whether something may begin `now` on the word of the server that was asked for at `asked_at`. The times
/// are those of the clock on the wall, as the other one may stand still while the machine sleeps: a machine
/// that slept in between may have been given up, and the same may have been begun elsewhere.
pub(super) fn is_fresh(asked_at: SystemTime, now: SystemTime) -> bool {
    now.duration_since(asked_at).is_ok_and(|age| age <= FRESH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_begins_on_an_answer_that_the_machine_may_have_slept_through() {
        let asked = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        let after = |seconds| is_fresh(asked, asked + Duration::from_secs(seconds));
        assert!(after(60));
        assert!(!after(61));
        // The clock was set back: nobody knows how long it took.
        assert!(!is_fresh(asked, SystemTime::UNIX_EPOCH));
    }
}
