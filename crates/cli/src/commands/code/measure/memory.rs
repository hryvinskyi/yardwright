//! How much memory this process had.

#[cfg(unix)]
use nix::sys::resource::{UsageWho, getrusage};

/// The most memory that the process had at one time so far, in bytes; none where the system does
/// not say it.
#[cfg(unix)]
pub fn largest() -> Option<u64> {
    // macOS counts bytes, and every other system counts units of 1024 of them.
    const UNIT: u64 = if cfg!(target_vendor = "apple") {
        1
    } else {
        1024
    };

    let usage = getrusage(UsageWho::RUSAGE_SELF).ok()?;
    u64::try_from(usage.max_rss()).ok()?.checked_mul(UNIT)
}

/// The most memory that the process had at one time so far, in bytes; none where the system does
/// not say it.
#[cfg(not(unix))]
pub const fn largest() -> Option<u64> {
    None
}
