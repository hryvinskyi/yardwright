//! The labels a run adds, and the programs that verify what two of them say: the `[run.labels]` table.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use time::Duration;

use yw_domain::item::EvidenceDigest;
use yw_domain::settings::parse_duration;
use yw_domain::tracker::IssueLabel;

use super::SettingsError;

/// Labels a repository opts in to adding.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RunLabels {
    /// The name of an existing pull request label.
    pub pr: Option<String>,
    /// The existing issue label added on verified release inclusion.
    pub delivered: Option<IssueLabel>,
    /// The existing issue label added on verified factory closure.
    pub closed: Option<IssueLabel>,
    /// The trusted program that verifies release inclusion.
    pub delivered_verifier: Option<LabelVerifier>,
    /// The trusted program that verifies factory closure.
    pub closed_verifier: Option<LabelVerifier>,
}

/// A verifier whose absolute path and file digest are pinned in the run's policy.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LabelVerifier {
    /// The verifier executable outside the checkouts.
    pub program: PathBuf,
    /// The verifier file's SHA-256 digest.
    pub sha256: EvidenceDigest,
    /// The time allowed to verify one issue.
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
