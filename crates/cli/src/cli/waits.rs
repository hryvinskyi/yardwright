//! How long a command may wait or repeat itself after, as a person writes it.

use std::time::Duration;

use yw_domain::settings::parse_duration;

/// The longest `--wait`: under the time an agent's shell tool lets a command run.
pub const MAX_WAIT: Duration = Duration::from_secs(9 * 60);

/// The longest `yw worktree take --wait`: under the time an agent host lets a hook run.
pub const MAX_WORKTREE_WAIT: Duration = Duration::from_secs(14 * 60);

pub(super) fn worktree_wait(text: &str) -> Result<Duration, String> {
    let wait = interval(text)?;
    if wait > MAX_WORKTREE_WAIT {
        return Err("wait at most 14m, under the time a hook may run".to_owned());
    }
    Ok(wait)
}

pub(super) fn wait_duration(text: &str) -> Result<Duration, String> {
    let wait = interval(text)?;
    if wait > MAX_WAIT {
        return Err("wait at most 9m, under the time a shell tool lets a command run".to_owned());
    }
    Ok(wait)
}

pub(super) fn interval(text: &str) -> Result<Duration, String> {
    let parsed = parse_duration(text).map_err(|error| error.to_string())?;
    let seconds = u64::try_from(parsed.whole_seconds()).map_err(|_| "a duration is positive")?;
    if seconds == 0 {
        return Err("a duration is longer than 0s".to_owned());
    }
    Ok(Duration::from_secs(seconds))
}
