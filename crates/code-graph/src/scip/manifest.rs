//! What a build says of the index that it hands over.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use serde::Deserialize;
use yw_code_model::digest::Digest;
use yw_code_model::names::BuildId;
use yw_code_model::snapshot::Revision;

use super::wire::Metadata;
use crate::error::{Error, Result};

const MOST_BYTES: u64 = 32 * 1024 * 1024;

/// The longest name of a program, of a version or of a root, in bytes.
const MOST_NAME_BYTES: usize = 512;

/// The build, the index and the texts that it was made of.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    pub(super) revision: Revision,
    project_root: String,
    pub(super) build: BuildId,
    pub(super) indexer: String,
    pub(super) version: String,
    /// The digest of the index.
    pub(super) sha256: Digest,
    /// The digest of the text of each file that the index is of.
    pub(super) files: BTreeMap<String, Digest>,
}

impl Manifest {
    pub(super) fn read(path: &Path) -> Result<Self> {
        let file = File::open(path)?;
        if file.metadata()?.len() > MOST_BYTES {
            return Err(Error::Artifact);
        }
        let manifest: Self =
            serde_json::from_reader(BufReader::new(file)).map_err(|_| Error::Artifact)?;
        let names = [&manifest.indexer, &manifest.version, &manifest.project_root];
        let is_name = |name: &String| {
            !name.is_empty() && name.len() <= MOST_NAME_BYTES && !name.chars().any(char::is_control)
        };
        if !names.into_iter().all(is_name) || manifest.files.is_empty() {
            return Err(Error::Artifact);
        }
        Ok(manifest)
    }

    /// Whether an index says the same of its origin.
    pub(super) fn fits(&self, metadata: &Metadata) -> bool {
        let tool = metadata.tool.as_ref();
        metadata.root == self.project_root
            && tool.is_some_and(|tool| tool.name == self.indexer && tool.version == self.version)
    }
}
