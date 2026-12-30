//! Waiting between the parts of a long work.

use async_trait::async_trait;
use time::Duration;

/// Waits between two parts of a work, so that whoever serves it, or shares what it holds, keeps up.
#[async_trait]
pub trait Pacer: Send + Sync {
    /// Returns once `wait` has passed.
    async fn wait(&self, wait: Duration);
}
