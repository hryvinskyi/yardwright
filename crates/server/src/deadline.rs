//! Until when a request may wait for something that its answer can do without.

use std::time::{Duration, Instant};

use tokio::time::timeout_at;

/// What is left of the time of a request for writing its answer.
const TO_ANSWER: Duration = Duration::from_millis(500);

/// Until when a request may wait for something it can be answered without. A request that takes longer
/// than it may is given up with all it was to answer, so one that changed something and waits past this
/// would lose what only its answer says.
#[derive(Debug, Clone, Copy)]
pub struct Deadline(Instant);

impl Deadline {
    /// That of a request that begins now and may take as long as `limit`.
    pub fn of(limit: Duration) -> Self {
        Self(Instant::now() + limit.saturating_sub(TO_ANSWER))
    }

    /// What `work` comes to; `None`, dropping it, when it is not done in time.
    pub async fn wait<T>(self, work: impl Future<Output = T>) -> Option<T> {
        timeout_at(self.0.into(), work).await.ok()
    }
}
