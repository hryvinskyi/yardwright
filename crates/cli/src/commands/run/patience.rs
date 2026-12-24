//! How a command that asks the server again and again waits: how often it asks, and which failures
//! it waits out.

use std::time::Duration;

use crate::failure::{Failure, Kind};

/// The pause between two questions the server answered.
pub(super) const POLL: Duration = Duration::from_secs(2);

/// The pause after one it gave no decision on.
pub(super) const RETRY: Duration = Duration::from_secs(5);

/// Lets a failure pass that the same request may not meet a moment later: the server gave no
/// decision, or takes no more requests from this address for now.
///
/// # Errors
/// The failure itself, when asking again would not mend it.
pub(super) fn passing(failure: Failure) -> Result<(), Failure> {
    let passes = match failure.code.as_str() {
        "client_too_old" | "server_too_old" => false,
        "too_many_attempts" => true,
        _ => failure.kind == Kind::Unreachable,
    };
    if !passes {
        return Err(failure);
    }
    tracing::debug!(
        code = failure.code,
        "the server gave no decision; trying again"
    );
    Ok(())
}

#[cfg(test)]
#[path = "patience_tests.rs"]
mod tests;
