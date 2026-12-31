//! Changes that go out together, on the machine that checks them.

mod placing;
mod scenario;
mod source;
mod trials;

pub use placing::{
    FoundBase, Misplaced, PlacedChanges, PlacingError, named_changes, place_changes, title_of,
};
pub use scenario::{
    CandidateFault, ChangesCommand, ReleaseBase, ReleaseError, ReleaseFile, ReleaseScenario,
};
pub use source::{ListedChange, SourceError};
pub use trials::{Bounds, Follows, GaveUp, TreeTrials};
