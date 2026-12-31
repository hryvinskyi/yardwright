//! How long a piece of work may take.

use std::sync::Arc;

use time::{Duration, OffsetDateTime};

use yw_app::ports::Clock;
use yw_code_model::gaps::StopReason;
use yw_code_model::reader::Budget;

/// A budget that ends at a time.
pub(crate) struct Deadline {
    clock: Arc<dyn Clock>,
    at: OffsetDateTime,
}

impl Deadline {
    /// A budget of so much time from now.
    pub fn after(clock: Arc<dyn Clock>, time: Duration) -> Self {
        let at = clock.now() + time;
        Self { clock, at }
    }
}

impl Budget for Deadline {
    fn stop(&self) -> Option<StopReason> {
        (self.clock.now() >= self.at).then_some(StopReason::Time)
    }
}
