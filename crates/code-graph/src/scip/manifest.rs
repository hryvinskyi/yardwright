//! What a build says of the index that it hands over.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;
use yw_code_model::digest::Digest;
use yw_code_model::names::{BuildId, RelativePath};

use super::wire::Metadata;
use crate::error::Result;
use crate::git::Repo;
use crate::handed;
use crate::mismatch::Mismatch;
use crate::source::Files;

/// The build, the index and the texts that it was made of.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    /// The full name of the commit.
    pub(super) revision: String,
    /// The host and the path of the repository, when the build knows them.
    #[serde(default)]
    repository: Option<String>,
    project_root: String,
    build: BuildId,
    /// What the build was told apart from its sources, such as features or a platform.
    #[serde(default)]
    configuration: Option<String>,
    /// The digest of each manifest and each lock file that the build read.
    #[serde(default)]
    inputs: BTreeMap<String, Digest>,
    pub(super) indexer: String,
    pub(super) version: String,
    /// The digest of the index.
    pub(super) sha256: Digest,
    /// The digest of the text of each file that the index is of.
    pub(super) files: BTreeMap<String, Digest>,
}

impl Manifest {
    pub(super) fn read(path: &Path) -> Result<Self> {
        let manifest: Self = handed::manifest(path)?;
        handed::check_names(&[
            ("the program", &manifest.indexer),
            ("its version", &manifest.version),
            ("the root", &manifest.project_root),
        ])?;
        if manifest.files.is_empty() {
            return Err(Mismatch::NoFiles.into());
        }
        Ok(manifest)
    }

    /// The name of the build together with its configuration, so that two configurations of one build
    /// stand beside each other.
    pub(super) fn build(&self) -> Result<BuildId> {
        let Some(configuration) = &self.configuration else {
            return Ok(self.build.clone());
        };
        let name = format!("{} ({configuration})", self.build);
        let build = BuildId::parse(&name);
        Ok(build.map_err(|_| Mismatch::Name("the build with its configuration"))?)
    }

    /// Whether the build was made of this repository. When the build or the checkout does not know its
    /// name, nothing is compared.
    pub(super) fn check_repository(&self, repo: &Repo) -> Result<()> {
        let Some(said) = &self.repository else {
            return Ok(());
        };
        let here = repo.remotes();
        if here.is_empty() || here.iter().any(|one| one.eq_ignore_ascii_case(said)) {
            return Ok(());
        }
        let here: Vec<_> = here.into_iter().collect();
        Err(Mismatch::Repository {
            said: said.clone(),
            here: here.join(", "),
        }
        .into())
    }

    /// Whether the manifests and the lock files of the build are those of the commit.
    pub(super) fn check_inputs(&self, files: &Files<'_>) -> Result<()> {
        for (path, digest) in &self.inputs {
            let named = RelativePath::parse(path).map_err(|_| Mismatch::Path(path.clone()))?;
            if !files.selection().files.contains_key(&named)
                || Digest::of(&files.text(&named)?) != *digest
            {
                return Err(Mismatch::Input(path.clone()).into());
            }
        }
        Ok(())
    }

    /// Whether an index says the same of its origin.
    pub(super) fn check_origin(&self, metadata: &Metadata) -> Result<()> {
        let tool = metadata.tool.as_ref().ok_or(Mismatch::Undescribed)?;
        if (&tool.name, &tool.version) != (&self.indexer, &self.version) {
            return Err(Mismatch::Program {
                said: format!("{} {}", self.indexer, self.version),
                found: format!("{} {}", tool.name, tool.version),
            }
            .into());
        }
        if metadata.root != self.project_root {
            return Err(Mismatch::Root {
                said: self.project_root.clone(),
                found: metadata.root.clone(),
            }
            .into());
        }
        Ok(())
    }
}
