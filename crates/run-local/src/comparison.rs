//! How configurations do tasks whose outcome is known, compared on the machine that has them done.

mod configured;
mod file;
mod git;
mod judge;
mod laid;
mod overlay;
mod repository;
mod sums;

pub use configured::{ConfigurationFault, ConfiguredRun, Difference};
pub use file::{Acceptance, Compared, ComparisonError, ComparisonFile, KnownTask};
pub use judge::{CleansUp, Judge, Judged, Looked, Room, ToJudge};
pub use laid::NotLaid;
pub use repository::{Beginning, ProjectFile, RepositoryError, TaskSource, write_patch};
pub use sums::Sum;
