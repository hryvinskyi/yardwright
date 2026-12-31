//! The clocks of a module.

use std::time::{Duration, SystemTime};

use cap_std::time::SystemTime as CapSystemTime;
use wasmi_wasi::clocks_ctx;
use wasmi_wasi::wasi_common::clocks::{WasiClocks, WasiSystemClock};

/// A calendar that stands still.
struct Standing(SystemTime);

impl WasiSystemClock for Standing {
    fn resolution(&self) -> Duration {
        Duration::from_nanos(1)
    }

    fn now(&self, _precision: Duration) -> CapSystemTime {
        CapSystemTime::from_std(self.0)
    }
}

/// The clocks of the machine; with `now`, a calendar that always says so. The other clock goes on:
/// a module waits by it, and would wait for ever.
pub(crate) fn clocks(now: Option<SystemTime>) -> WasiClocks {
    match now {
        Some(now) => clocks_ctx().with_system(Standing(now)),
        None => clocks_ctx(),
    }
}
