//! How the branch of a run stands at the remote its pull request is opened from, and putting work there.

use std::path::{Path, PathBuf};

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_run::{PublicationTarget, Workplace};

use super::{TreeError, Trees, git};

impl Trees {
    pub(crate) fn push_urls(&self, base: &str) -> Result<String, TreeError> {
        let remote = self.remote_of(base)?;
        git(
            &self.checkout,
            ["remote", "get-url", "--push", "--all", "--", &remote],
        )
    }

    /// Reads the exact remote ref from the effective push URL.
    ///
    /// # Errors
    /// A git error if the destination or its answer cannot be read.
    pub fn remote_head(
        &self,
        base: &str,
        branch: &BranchName,
    ) -> Result<Option<CommitSha>, TreeError> {
        self.remote_ref(&self.push_destination(base)?, branch)
    }

    /// Reads the proposed branch only at the destination of this publication.
    ///
    /// # Errors
    /// The selected repository or base changed, or Git could not read the branch.
    pub fn publication_head(
        &self,
        base: &str,
        target: &PublicationTarget,
    ) -> Result<Option<CommitSha>, TreeError> {
        self.remote_ref(&self.checked_destination(base, target)?, &target.branch)
    }

    // Git may expand an already resolved push URL again when used as a read
    // URL. Ask Git locally in the directory that will run the read.
    pub(super) fn require_read_destination(
        dir: &Path,
        url: &str,
        target: &PublicationTarget,
    ) -> Result<(), TreeError> {
        let read = git(dir, ["ls-remote", "--get-url", "--", url])?;
        if !crate::gh::GhForge::push_repository(&read)
            .is_some_and(|repo| repo.path() == target.repository)
        {
            return Err(TreeError::WorkChanged(
                "the publication read destination changed",
            ));
        }
        Ok(())
    }

    pub(super) fn checked_destination(
        &self,
        base: &str,
        target: &PublicationTarget,
    ) -> Result<String, TreeError> {
        let url = self.push_destination(base)?;
        if self.forge_branch(base)? != target.base.as_str()
            || !crate::gh::GhForge::push_repository(&url)
                .is_some_and(|repo| repo.path() == target.repository)
        {
            return Err(TreeError::WorkChanged(
                "the publication destination changed",
            ));
        }
        Self::require_read_destination(&self.checkout, &url, target)?;
        Ok(url)
    }

    /// Reads the base and proposed head from the same advertisement at the push destination.
    ///
    /// # Errors
    /// The destination is ambiguous, Git failed, or its reply contains duplicate or unexpected refs.
    pub fn publication_heads(
        &self,
        base: &str,
        target: &PublicationTarget,
    ) -> Result<(Option<CommitSha>, Option<CommitSha>), TreeError> {
        let destination = self.checked_destination(base, target)?;
        let base_ref = format!("refs/heads/{}", target.base);
        let head_ref = format!("refs/heads/{}", target.branch);
        let invalid =
            || TreeError::WorkChanged("the remote did not return the exact publication refs");
        if base_ref == head_ref {
            return Err(invalid());
        }
        let output = self.git_remote(
            &self.checkout,
            "ls-remote",
            [
                "ls-remote",
                "--refs",
                "--",
                &destination,
                &base_ref,
                &head_ref,
            ],
        )?;
        let (mut current_base, mut current_head) = (None, None);
        for line in output.lines() {
            let (sha, reference) = line.split_once('\t').ok_or_else(invalid)?;
            let slot = if reference == base_ref {
                &mut current_base
            } else if reference == head_ref {
                &mut current_head
            } else {
                return Err(invalid());
            };
            if slot.is_some() || !matches!(sha.len(), 40 | 64) {
                return Err(invalid());
            }
            *slot = Some(CommitSha::parse(sha)?);
        }
        Ok((current_base, current_head))
    }

    pub(super) fn push_destination(&self, base: &str) -> Result<String, TreeError> {
        let urls = self.push_urls(base)?;
        let mut lines = urls.lines();
        lines
            .next()
            .filter(|_| lines.next().is_none())
            .map(str::to_owned)
            .ok_or(TreeError::WorkChanged(
                "the publication requires a single push destination",
            ))
    }

    pub(super) fn remote_ref(
        &self,
        destination: &str,
        branch: &BranchName,
    ) -> Result<Option<CommitSha>, TreeError> {
        let exact = format!("refs/heads/{branch}");
        let output = self.git_remote(
            &self.checkout,
            "ls-remote",
            ["ls-remote", "--refs", "--", destination, &exact],
        )?;
        if output.is_empty() {
            return Ok(None);
        }
        let (sha, reference) = output.split_once('\t').ok_or(TreeError::WorkChanged(
            "the remote did not return the exact publication ref",
        ))?;
        if reference != exact || !matches!(sha.len(), 40 | 64) {
            return Err(TreeError::WorkChanged(
                "the remote did not return the exact publication ref",
            ));
        }
        Ok(Some(CommitSha::parse(sha)?))
    }

    /// Checks every outgoing commit message for references that act on issues or claim authors.
    ///
    /// # Errors
    /// A git error when the range cannot be read or contains a disallowed message.
    pub fn verify_messages(&self, place: &Workplace, head: &CommitSha) -> Result<(), TreeError> {
        let range = format!("{}..{head}", place.base);
        let messages = git(&place.tree, ["log", "--format=%B", &range])?;
        if yw_run::has_disallowed_commit_text(&messages) {
            return Err(TreeError::WorkChanged(
                "an outgoing commit uses a closing directive or an attribution trailer",
            ));
        }
        Ok(())
    }

    /// Pushes the branch of `tree` to the remote of `base`, `origin` when `base` is no remote's,
    /// replacing what an earlier push of it left there and nothing anybody else pushed.
    ///
    /// Only the hooks in the repository's own git directory run, where no branch can put one: a
    /// hook among the files of the tree may be the agent's, and it would run with the person's
    /// access to the remote.
    ///
    /// # Errors
    /// [`TreeError`] when git does not push.
    pub(crate) fn push(
        &self,
        place: &Workplace,
        head: &CommitSha,
        base: &str,
        expected_remote: Option<&CommitSha>,
        target: Option<&PublicationTarget>,
    ) -> Result<(), TreeError> {
        let remote = self.remote_of(base)?;
        let branch = &place.branch;
        let tree = &place.tree;
        if branch.as_str() == self.forge_branch(base)? {
            return Err(TreeError::WorkChanged(
                "the assigned branch is the base branch",
            ));
        }
        let common = PathBuf::from(git(
            tree,
            ["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?);
        let hooks = format!("core.hooksPath={}", common.join("hooks").display());
        let destination = format!("refs/heads/{branch}");
        let expected = expected_remote.map_or("", CommitSha::as_str);
        self.require_at(place, head)?;

        // Resolve the same named remote in the directory where Git will push.
        // Passing a URL here would change the remote seen by pre-push hooks
        // and let Git apply URL rewrites again to the resolved destination.
        if let Some(target) = target {
            self.checked_destination(base, target)?;
            let local = git(
                tree,
                ["remote", "get-url", "--push", "--all", "--", &remote],
            )?;
            if local.lines().count() != 1
                || !crate::gh::GhForge::push_repository(&local)
                    .is_some_and(|repo| repo.path() == target.repository)
                || target.branch != *branch
                || target.head != *head
            {
                return Err(TreeError::WorkChanged(
                    "the worktree publication destination changed",
                ));
            }
        }
        self.git_remote(
            tree,
            "push",
            [
                "-c",
                &hooks,
                "push",
                "--quiet",
                &format!("--force-with-lease={destination}:{expected}"),
                &remote,
                &format!("{head}:{destination}"),
            ],
        )?;
        Ok(())
    }
}
