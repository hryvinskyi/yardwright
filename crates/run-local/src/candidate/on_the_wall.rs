//! Work that has to end by the clock on the wall. The time that a program is given stands still while the
//! computer sleeps, and other computers go on.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, SystemTime};

/// The time between two looks at the clock.
const LOOK: Duration = Duration::from_millis(200);

/// The clock on the wall.
pub type WallClock<'a> = &'a (dyn Fn() -> SystemTime + Sync);

/// What the work came to, and whether it was stopped because its time was over.
pub(super) struct Ended<T> {
    pub(super) answer: T,
    pub(super) is_late: bool,
}

/// Does the `work` with a flag that is raised once `stop` is, and once the `clock` is past `until`.
///
/// # Errors
/// The system gives no thread to look at the clock.
pub(super) fn ended_by<T>(
    until: SystemTime,
    clock: WallClock<'_>,
    stop: &AtomicBool,
    work: impl FnOnce(&AtomicBool) -> T,
) -> io::Result<Ended<T>> {
    let (is_over, is_late) = (AtomicBool::new(false), AtomicBool::new(false));
    let answer = thread::scope(|scope| {
        let (working, is_done) = mpsc::channel::<()>();
        let (is_over, is_late) = (&is_over, &is_late);
        let watch = move || {
            while is_done.recv_timeout(LOOK) == Err(RecvTimeoutError::Timeout) {
                let is_stopped = stop.load(Ordering::Relaxed);
                if is_stopped || clock() > until {
                    is_late.store(!is_stopped, Ordering::Relaxed);
                    is_over.store(true, Ordering::Relaxed);
                    return;
                }
            }
        };
        thread::Builder::new()
            .name("yw-clock-on-the-wall".to_owned())
            .spawn_scoped(scope, watch)?;
        let answer = work(is_over);
        drop(working);
        io::Result::Ok(answer)
    })?;
    let is_late = is_late.into_inner();
    Ok(Ended { answer, is_late })
}
