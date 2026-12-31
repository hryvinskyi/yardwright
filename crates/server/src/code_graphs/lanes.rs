//! The threads on which the file of the graphs is read and written.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::Semaphore;
use tokio::task::spawn_blocking;
use tokio::time::timeout;

use yw_code_team::{Blocking, BlockingError, Job, Lane};

use super::GraphLimits;

/// The places of each kind of work. A sweep has one of its own, and so has the work that describes
/// definitions: each writes in many short steps, between which the others write, so nobody is
/// refused for as long as it takes. Each of the two does one thing after another and never finds
/// its place taken.
pub(super) struct Lanes {
    reads: Arc<Semaphore>,
    writes: Arc<Semaphore>,
    sweeps: Arc<Semaphore>,
    descriptions: Arc<Semaphore>,
    patience: Duration,
}

impl Lanes {
    pub fn new(limits: GraphLimits) -> Self {
        Self {
            reads: Arc::new(Semaphore::new(limits.reads)),
            writes: Arc::new(Semaphore::new(limits.writes)),
            sweeps: Arc::new(Semaphore::new(1)),
            descriptions: Arc::new(Semaphore::new(1)),
            patience: limits.patience,
        }
    }
}

#[async_trait]
impl Blocking for Lanes {
    async fn run(&self, lane: Lane, job: Job) -> Result<(), BlockingError> {
        let places = match lane {
            Lane::Read => &self.reads,
            Lane::Write => &self.writes,
            Lane::Sweep => &self.sweeps,
            Lane::Describe => &self.descriptions,
        };
        let turn = timeout(self.patience, places.clone().acquire_owned()).await;
        let place = turn
            .map_err(|_| BlockingError::Full)?
            .map_err(|_| BlockingError::Stopped)?;
        let work = spawn_blocking(move || {
            // The job keeps its place to its end, also when nobody waits for it any more.
            let _place = place;
            job();
        });
        work.await.map_err(|error| {
            tracing::error!(error = %error, "work on the graphs of code ended abnormally");
            BlockingError::Stopped
        })
    }
}
