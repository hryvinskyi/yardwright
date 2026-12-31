//! The port through which work that blocks a thread is done.

use std::sync::mpsc;

use async_trait::async_trait;
use thiserror::Error;

use crate::error::CodeError;

/// A piece of work that blocks the thread it runs on.
pub type Job = Box<dyn FnOnce() + Send>;

/// The kinds of work on the archive, each of which has room of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lane {
    /// Reading a snapshot or the catalogue.
    Read,
    /// Taking a part of a publication, checking it, and turning a target to another generation.
    Write,
    /// Letting go of what is no longer kept.
    Sweep,
    /// Giving definitions the vectors by which they are compared.
    Describe,
}

/// Does work that blocks, away from the threads that answer requests.
#[async_trait]
pub trait Blocking: Send + Sync {
    /// Runs the job and returns when it has ended. A job that was begun is not given up when nobody
    /// waits for it any more.
    ///
    /// # Errors
    /// [`BlockingError`] when the job did not run to its end.
    async fn run(&self, lane: Lane, job: Job) -> Result<(), BlockingError>;
}

/// Why a job did not run to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum BlockingError {
    /// The lane has no room; the job was not begun.
    #[error("too much of this work is under way")]
    Full,
    /// The job ended before it was done, or the server stops.
    #[error("the work was interrupted")]
    Stopped,
}

/// Runs a job in a lane and gives what it comes to.
pub(crate) async fn done<T: Send + 'static>(
    blocking: &dyn Blocking,
    lane: Lane,
    job: impl FnOnce() -> Result<T, CodeError> + Send + 'static,
) -> Result<T, CodeError> {
    let (sender, receiver) = mpsc::channel();
    let job = Box::new(move || {
        // Nobody waits for the answer any more when it cannot be sent.
        let _ = sender.send(job());
    });
    blocking.run(lane, job).await?;
    receiver.try_recv().map_err(|_| CodeError::Interrupted)?
}
