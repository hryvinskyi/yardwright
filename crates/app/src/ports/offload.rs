//! Running what takes the processor for long.

use std::sync::mpsc;

use async_trait::async_trait;
use thiserror::Error;

use super::store::{StoreError, StoreResult};

/// Runs what takes the processor for long where it holds up nobody who waits for another answer.
#[async_trait]
pub trait Offload: Send + Sync {
    /// Runs `work` and returns once it is done. When it panics, so does this.
    async fn run(&self, work: Box<dyn FnOnce() + Send>);
}

/// The work was dropped before it was done, which happens only while the service stops.
#[derive(Debug, Error)]
#[error("the service stopped before the work was done")]
struct Stopped;

/// What `work` comes to, run by `offload`.
///
/// # Errors
/// [`StoreError::Backend`] when the work was never done.
pub(crate) async fn aside<T: Send + 'static>(
    offload: &dyn Offload,
    work: impl FnOnce() -> T + Send + 'static,
) -> StoreResult<T> {
    let (tell, told) = mpsc::channel();
    let work = move || {
        // Nobody listens any more once whoever asked is gone.
        let _ = tell.send(work());
    };
    offload.run(Box::new(work)).await;
    let done = told.try_recv();
    done.map_err(|_| StoreError::Backend(Box::new(Stopped)))
}
