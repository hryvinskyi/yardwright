//! Changes that go out together, on the machine that checks them.

mod scenario;
mod source;
mod trials;

pub use scenario::{
    CandidateFault, ChangesCommand, ReleaseBase, ReleaseError, ReleaseFile, ReleaseScenario,
};
pub use source::{ListedChange, SourceError};
pub use trials::{Bounds, Follows, GaveUp, TreeTrials};
