//! The labels a run adds, and the programs that verify what two of them say: the `[run.labels]` table.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use time::Duration;

use yw_domain::item::EvidenceDigest;
use yw_domain::settings::parse_duration;
use yw_domain::tracker::IssueLabel;

use super::SettingsError;

/// The labels of the work of a run. Each has to be there already. The run adds `pr`, and `yw run reconcile`
/// adds `delivered` and `closed` once their verifier proves them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RunLabels {
    /// The label of the pull request that a run opened.
    pub pr: Option<String>,
    /// The label of an issue whose work is proven to be in a release. It needs `delivered_verifier`.
    pub delivered: Option<IssueLabel>,
    /// The label of an issue that the factory is proven to have closed. It needs `closed_verifier`.
    pub closed: Option<IssueLabel>,
    /// The program that proves that a release holds the work.
    pub delivered_verifier: Option<LabelVerifier>,
    /// The program that proves that the factory closed the issue.
    pub closed_verifier: Option<LabelVerifier>,
}

/// A program that proves what a label says, held to its path and the digest of its file.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LabelVerifier {
    /// The absolute path of the program, outside the checkouts.
    pub program: PathBuf,
    /// The SHA-256 digest of the program's file, in 64 lowercase hexadecimal digits.
    pub sha256: EvidenceDigest,
    /// How long one issue may take, like `10s`. A minute at most.
    pub timeout: String,
}

impl LabelVerifier {
    /// The verifier's positive deadline, capped at one minute.
    ///
    /// # Errors
    /// [`SettingsError::LabelVerifier`] if the path or deadline cannot be used.
    pub fn deadline(&self) -> Result<std::time::Duration, SettingsError> {
        parse_duration(&self.timeout)
            .ok()
            .filter(|time| {
                self.program.is_absolute() && *time > Duration::ZERO && *time <= Duration::MINUTE
            })
            .and_then(|time| std::time::Duration::try_from(time).ok())
            .ok_or(SettingsError::LabelVerifier)
    }
}
