//! What a build says of the report that its tests left.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;
use yw_code_model::digest::Digest;
use yw_code_model::evidence::TestResult;
use yw_code_model::names::BuildId;

use crate::error::Result;
use crate::handed;

/// The build, the report and how the tests ended.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    /// The full name of the commit.
    pub(super) revision: String,
    pub(super) build: BuildId,
    /// The program that made the report.
    pub(super) tool: String,
    pub(super) version: String,
    /// The digest of the report.
    pub(super) sha256: Digest,
    /// The directory that the repository had where the tests ran, when the report names whole paths of
    /// another machine.
    #[serde(default)]
    pub(super) project_root: Option<String>,
    /// How the whole run ended.
    #[serde(default)]
    result: Option<Ending>,
    /// How each test ended, by its name in the report.
    #[serde(default)]
    tests: BTreeMap<String, Ending>,
    /// The digest of the text of files that ran, when the build knows it.
    #[serde(default)]
    pub(super) files: BTreeMap<String, Digest>,
}

/// How a test ended. A word that is none of these is refused.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Ending {
    Passed,
    Failed,
}

impl From<Ending> for TestResult {
    fn from(ending: Ending) -> Self {
        match ending {
            Ending::Passed => Self::Passed,
            Ending::Failed => Self::Failed,
        }
    }
}

impl Manifest {
    pub(super) fn read(path: &Path) -> Result<Self> {
        let manifest: Self = handed::manifest(path)?;
        handed::check_names(&[
            ("the program", &manifest.tool),
            ("its version", &manifest.version),
        ])?;
        Ok(manifest)
    }

    /// How a test ended. In a run that passed every test did. In one that failed it is not known which,
    /// so that a test with a name that nothing else is said of has no result.
    pub(super) fn result(&self, test: Option<&str>) -> TestResult {
        let ending = match test {
            None => self.result,
            Some(test) => self.tests.get(test).copied().or(match self.result {
                Some(Ending::Passed) => Some(Ending::Passed),
                Some(Ending::Failed) | None => None,
            }),
        };
        ending.map_or(TestResult::Unknown, TestResult::from)
    }
}
