use std::cell::RefCell;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use super::*;

const LONG: u64 = 600;
const AT_ONCE: Duration = Duration::from_secs(60);

#[test]
fn a_version_has_its_time_from_the_moment_the_request_was_accepted_and_the_last_look_is_at_its_end()
{
    let stop = AtomicBool::new(false);
    let only = RefCell::new(None);
    let time = Duration::from_millis(200);
    let mut waiting = Waiting::new(&stop, &only, time);
    waiting.wait(1);
    let accepted = Instant::now();
    assert!(!waiting.is_time_up());
    waiting.wait(LONG);
    assert!(waiting.is_time_up());
    let waited = accepted.elapsed();
    assert!(waited >= time && waited < AT_ONCE, "{waited:?}");
    // What is left to be told after that is not told without a pause.
    let over = Instant::now();
    waiting.wait(1);
    assert!(over.elapsed() >= Duration::from_secs(1));
}

#[test]
fn whoever_asks_to_stop_does_not_wait_for_the_next_look() {
    let stop = AtomicBool::new(true);
    let only = RefCell::new(None);
    let begun = Instant::now();
    Waiting::new(&stop, &only, AT_ONCE).wait(LONG);
    assert!(begun.elapsed() < AT_ONCE);
}
