//! Who had a run worked on, and what they hear while its work goes on.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use super::super::order::{Carrying, Refusal, places};
use crate::context::Context;
use crate::failure::Failure;

/// Who had a run worked on, as far as its work heeds them.
pub(super) struct Caller<'a> {
    /// Set when somebody asks for the work to stop.
    pub(super) stop: Arc<AtomicBool>,
    /// The order the work carries out, when it does.
    pub(super) order: Option<&'a Carrying>,
}

impl Caller<'_> {
    /// Says that the run is at its work, to whoever ordered that.
    pub(super) fn begun(&self) {
        if let Some(order) = self.order {
            order.begun();
        }
    }

    /// Says that what was asked for is not done, whatever else the process goes on with.
    pub(super) fn refused(&self, failure: &Failure, ctx: &Context) {
        if let Some(order) = self.order {
            order.refused(Refusal::of(failure, &places(ctx)));
        }
    }
}
