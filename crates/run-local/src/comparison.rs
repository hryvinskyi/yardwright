//! How configurations do tasks whose outcome is known, compared on the machine that has them done.

mod configured;
mod file;
mod overlay;

pub use configured::{ConfigurationFault, ConfiguredRun, Difference};
pub use file::{Acceptance, Compared, ComparisonError, ComparisonFile, KnownTask};
