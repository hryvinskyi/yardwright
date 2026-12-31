//! Putting a run's work where a person can take it: on top of the base, pushed, with one pull
//! request.

use thiserror::Error;

use yw_domain::commit::CommitSha;
use yw_domain::review::PrRef;
use yw_run::{Forge, ForgeError, NewPullRequest, PublicationTarget, Workplace};

use crate::trees::{TreeError, Trees};

/// What publishing came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Publication {
    /// The work was moved onto this commit of the base, so its checks say nothing about it any
    /// more: they run again before it is published.
    Rebased(CommitSha),
    /// The pull request is open.
    Opened(PrRef),
}

/// Why the work was not published.
#[derive(Debug, Error)]
pub enum PublishError {
    /// Git did not do its part.
    #[error(transparent)]
    Tree(#[from] TreeError),
    /// The forge did not.
    #[error(transparent)]
    Forge(#[from] ForgeError),
    /// The local policy no longer authorizes publishing.
    #[error("{0}")]
    Policy(String),
}

/// Publishes runs' work.
pub struct Publisher<'a> {
    trees: &'a Trees,
    forge: &'a dyn Forge,
    verify_policy: Option<&'a dyn Fn() -> Result<(), String>>,
}

/// The object approved for publication and the previously recorded push, if any.
pub struct PushEvidence<'a> {
    /// The full object ID that passed checks and review.
    pub head: &'a CommitSha,
    /// The known prior object on the destination branch. Otherwise it must be absent.
    pub expected_remote: Option<&'a CommitSha>,
}

impl<'a> Publisher<'a> {
    /// Publishes with git through `trees` and pull requests on `forge`.
    pub fn new(trees: &'a Trees, forge: &'a dyn Forge) -> Self {
        Self {
            trees,
            forge,
            verify_policy: None,
        }
    }

    /// Verifies the pinned local policy again at the time of publication.
    #[must_use]
    pub fn with_policy_check(mut self, check: &'a dyn Fn() -> Result<(), String>) -> Self {
        self.verify_policy = Some(check);
        self
    }

    fn check_policy(&self) -> Result<(), PublishError> {
        if let Some(check) = self.verify_policy {
            check().map_err(PublishError::Policy)?;
        }
        Ok(())
    }

    /// Checks the outgoing commits and updates the base before publication intent is saved.
    ///
    /// # Errors
    /// Git or local policy refused to prepare the approved commit.
    pub fn prepare(
        &self,
        place: &Workplace,
        base: &str,
        head: &CommitSha,
    ) -> Result<Option<CommitSha>, PublishError> {
        self.prepare_for(place, base, head, None, &[])
    }

    /// Rechecks the recorded repository before reading a base that could move the branch. A commit
    /// made for that refers to `issues`.
    ///
    /// # Errors
    /// The repository, checked commit or policy changed, or Git could not prepare the branch.
    pub fn prepare_checked(
        &self,
        place: &Workplace,
        base: &str,
        target: &PublicationTarget,
        issues: &[u64],
    ) -> Result<Option<CommitSha>, PublishError> {
        self.prepare_for(place, base, &target.head, Some(target), issues)
    }

    fn prepare_for(
        &self,
        place: &Workplace,
        base: &str,
        head: &CommitSha,
        target: Option<&PublicationTarget>,
        issues: &[u64],
    ) -> Result<Option<CommitSha>, PublishError> {
        self.check_policy()?;
        self.trees.require_at(place, head)?;
        self.trees.verify_messages(place, head)?;
        let onto = self
            .trees
            .rebase_for_push(place, head, base, target, issues)?;
        // Work that was moved is new commits, which are prepared again before any push.
        if onto.is_none() {
            self.trees.verify_nothing_copied(place, head)?;
        }
        Ok(onto)
    }

    /// Pushes the recorded object onto a branch that does not exist, or that is still at `replaces`,
    /// the commit an earlier push of the run left there; or returns its updated base, which a commit
    /// that refers to `issues` may have brought in.
    ///
    /// # Errors
    /// Git or local policy refused to push the approved commit.
    pub fn push_checked(
        &self,
        place: &Workplace,
        base: &str,
        target: &PublicationTarget,
        replaces: Option<&CommitSha>,
        issues: &[u64],
    ) -> Result<Option<CommitSha>, PublishError> {
        if let Some(base) = self.prepare_checked(place, base, target, issues)? {
            return Ok(Some(base));
        }
        self.check_policy()?;
        self.trees
            .push(place, &target.head, base, replaces, Some(target))?;
        Ok(None)
    }

    /// Validates the pinned policy and checked tree immediately before opening a pull request.
    ///
    /// # Errors
    /// The current local policy or tree differs from the recorded publication.
    pub fn require_current(&self, place: &Workplace, head: &CommitSha) -> Result<(), PublishError> {
        self.check_policy()?;
        Ok(self.trees.require_at(place, head)?)
    }

    /// Makes sure the approved work still stands on `base`, then pushes that object and opens its
    /// pull request. Moved work goes back for checks and review. An already open request is reused.
    ///
    /// # Errors
    /// [`PublishError`] when git or the forge does not do its part.
    pub fn publish(
        &self,
        place: &Workplace,
        base: &str,
        evidence: PushEvidence<'_>,
        title: &str,
        body: &str,
    ) -> Result<Publication, PublishError> {
        self.check_policy()?;
        if let Some(onto) = self.trees.rebase(place, evidence.head, base)? {
            return Ok(Publication::Rebased(onto));
        }
        self.trees.verify_nothing_copied(place, evidence.head)?;
        self.check_policy()?;
        self.trees
            .push(place, evidence.head, base, evidence.expected_remote, None)?;
        if let Some(open) = self.forge.open_pull_request(&place.branch)? {
            return Ok(Publication::Opened(open));
        }
        let request = NewPullRequest {
            head: &place.branch,
            base: self.trees.forge_branch(base)?,
            title,
            body,
            draft: false,
        };
        match self.forge.open(&request) {
            Ok(opened) => Ok(Publication::Opened(opened)),
            Err(error) => match self.forge.open_pull_request(&place.branch)? {
                Some(opened) => Ok(Publication::Opened(opened)),
                None => Err(error.into()),
            },
        }
    }
}
