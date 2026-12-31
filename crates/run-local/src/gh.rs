//! Authenticated GitHub REST requests through the person's GitHub CLI.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use yw_domain::radar::BranchName;
use yw_domain::repo::RemoteUrl;
use yw_run::ForgeError;

use crate::trees::Trees;

mod base;
mod ci;
mod issues;
mod open_pulls;
mod publication;
mod pulls;
mod transport;

pub use ci::{CiJob, Rerun};
pub use publication::{CheckedPrStatus, ObservedPull};

#[cfg(test)]
mod tests;

const HOST: &str = "github.com";
const MAX_PAGES: u32 = 10;

/// GitHub through gh, optionally bound to a single push repository and base branch.
pub struct GhForge {
    program: PathBuf,
    checkout: PathBuf,
    target: Option<(String, BranchName)>,
    deadline: Option<Instant>,
    stop: Option<Arc<AtomicBool>>,
}

impl GhForge {
    /// Runs the program in the checkout to poll pull requests by their recorded references.
    pub fn new(program: &Path, checkout: &Path) -> Self {
        Self {
            program: program.to_path_buf(),
            checkout: checkout.to_path_buf(),
            target: None,
            deadline: None,
            stop: None,
        }
    }

    /// Resolves the repository from the effective push URL of the selected base's git remote.
    ///
    /// # Errors
    /// A forge error when the remote has no single supported GitHub push URL or valid base.
    pub fn for_base(program: &Path, trees: &Trees, base: &str) -> Result<Self, ForgeError> {
        let forge = Self::new(program, trees.checkout());
        let urls = trees.push_urls(base).map_err(|_| forge.target_error())?;
        let mut urls = urls.lines();
        let Some(url) = urls.next() else {
            return Err(forge.target_error());
        };
        if urls.next().is_some() {
            return Err(forge.target_error());
        }
        let repository = Self::push_repository(url).ok_or_else(|| forge.target_error())?;
        let base = trees.forge_branch(base).map_err(|_| forge.target_error())?;
        Self::for_repository(program, &forge.checkout, &repository, base)
    }

    pub(crate) fn push_repository(url: &str) -> Option<RemoteUrl> {
        // Git interprets unqualified paths as local files, even when they start with a host name.
        if !url
            .split_once(':')
            .is_some_and(|(host, _)| !host.contains('/'))
        {
            return None;
        }
        RemoteUrl::parse(url)
            .ok()
            .filter(|repo| repo.host() == HOST && repo.path().split('/').count() == 2)
    }

    /// Binds an explicit GitHub repository and base, for a caller with a known push destination.
    ///
    /// # Errors
    /// A forge error when the repository or base cannot name a GitHub pull request.
    pub fn for_repository(
        program: &Path,
        checkout: &Path,
        repository: &RemoteUrl,
        base: &str,
    ) -> Result<Self, ForgeError> {
        let mut forge = Self::new(program, checkout);
        if repository.host() != HOST || repository.path().split('/').count() != 2 {
            return Err(forge.target_error());
        }
        let base = BranchName::parse(base).map_err(|_| forge.target_error())?;
        forge.target = Some((repository.path().to_owned(), base));
        Ok(forge)
    }

    /// Shares a run deadline and stop flag across forge operations.
    #[must_use]
    pub fn with_budget(mut self, deadline: Instant, stop: Arc<AtomicBool>) -> Self {
        self.deadline = Some(deadline);
        self.stop = Some(stop);
        self
    }

    fn target_error(&self) -> ForgeError {
        self.refused("configure one GitHub push URL and a valid base for the selected remote")
    }

    /// The repository resolved from the selected push destination.
    ///
    /// # Errors
    /// A forge error if no destination has been selected.
    pub fn target(&self) -> Result<(&str, &str), ForgeError> {
        self.target
            .as_ref()
            .map(|(repo, base)| (repo.as_str(), base.as_str()))
            .ok_or_else(|| self.target_error())
    }
}
