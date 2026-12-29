//! Local code navigation over a checkout and its Git revisions.

#![cfg_attr(
    not(test),
    deny(
        clippy::string_slice,
        clippy::wildcard_enum_match_arm,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss
    )
)]

mod anchors;
mod git;
mod query;
mod scip;
mod store;
mod syntax;

pub use anchors::{Anchor, AnchorCheck, AnchorReport, Evidence, Part, Verdict};
pub use git::Census;
use git::Repo;
pub use query::{Change, Edge, Exploration, Impact, Limits, Neighborhood, Symbol};
pub use scip::Artifact;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
pub use store::{Index, Status};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("Open a readable Git checkout and try again.")]
    Git,
    #[error("Choose a commit that exists in this checkout.")]
    Revision,
    #[error("Resolve unmerged files before reading the staging area.")]
    Unmerged,
    #[error("The files or the selected revision changed during indexing. Retry the request.")]
    Moved,
    #[error("Could not read the selected files or write the local cache.")]
    Io(#[from] std::io::Error),
    #[error(
        "The local code index is busy or unavailable. Check the state directory and try again."
    )]
    Database(#[from] rusqlite::Error),
    #[error("The code parser could not finish this file.")]
    Parser,
    #[error("Use a symbol name, a qualified name or a question containing a symbol.")]
    Query,
    #[error("The semantic index does not match the requested revision, sources or encoding.")]
    Artifact,
    #[error("Supply a JSON list of up to 4096 code references with an id, path, symbol and part.")]
    Anchors,
}
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    #[default]
    Working,
    Staged,
    Revision(String),
}
impl View {
    fn slot(&self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Staged => "staged",
            Self::Revision(_) => "revision",
        }
    }
}

/// One private cache per Git worktree. No state in the checkout or the service database.
#[derive(Clone, Debug)]
pub struct Graph {
    repo: Repo,
    path: PathBuf,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hash(bytes: &[u8]) -> [u8; 16] {
    let mut out = [0; 16];
    out.copy_from_slice(&Sha256::digest(bytes)[..16]);
    out
}

impl Graph {
    pub fn open(cwd: &Path, state: &Path) -> Result<Self> {
        let repo = Repo::discover(cwd)?;
        let mut digest = Sha256::new();
        digest.update(repo.root.as_os_str().as_encoded_bytes());
        digest.update([0]);
        digest.update(repo.directory.as_os_str().as_encoded_bytes());
        let path = state
            .join("code")
            .join(hex(&digest.finalize()))
            .join("graph-v3.sqlite3");
        Ok(Self { repo, path })
    }

    pub fn census(&self, view: &View) -> Result<Census> {
        self.repo.census(view)
    }
}
