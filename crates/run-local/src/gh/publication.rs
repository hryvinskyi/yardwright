use yw_run::PublicationTarget;

use super::*;

/// A checked pull request's state, with the forge's timestamp if it merged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckedPrStatus {
    /// Still open.
    Open,
    /// Closed without merge.
    Closed,
    /// Merged at this time.
    Merged(OffsetDateTime),
}

impl CheckedPrStatus {
    pub(super) const fn state(self) -> PrState {
        match self {
            Self::Open => PrState::Open,
            Self::Closed => PrState::Closed,
            Self::Merged(_) => PrState::Merged,
        }
    }
}

impl GhForge {
    /// Confirms that the number belongs to an issue in the selected repository.
    ///
    /// # Errors
    /// A forge error if the number cannot be verified or names a pull request.
    pub fn confirm_issue(&self, issue_number: u64) -> Result<(), ForgeError> {
        #[derive(Deserialize)]
        struct Issue {
            number: u64,
            pull_request: Option<serde_json::Value>,
        }
        let (repo, _) = self.target()?;
        let endpoint = format!("repos/{repo}/issues/{issue_number}");
        let (issue, _): (Issue, _) = self.get(self.budget(), &endpoint)?;
        if issue.number != issue_number || issue.pull_request.is_some() {
            return Err(self.refused("a commit reference does not identify a verified issue"));
        }
        Ok(())
    }

    fn require_target(&self, target: &PublicationTarget) -> Result<(), ForgeError> {
        let (repo, base) = self.target()?;
        if repo == target.repository && base == target.base.as_str() {
            Ok(())
        } else {
            Err(self.refused("the publication repository or base changed"))
        }
    }

    /// Finds exactly one matching pull request across all states.
    ///
    /// # Errors
    /// A forge error when the search is incomplete or conflicts with the expected identity.
    pub fn find_checked(&self, target: &PublicationTarget) -> Result<Option<PrRef>, ForgeError> {
        self.require_target(target)?;
        let (repo, base) = self.target()?;
        let (owner, _) = repo.split_once('/').ok_or_else(|| self.target_error())?;
        let head = query_value(&format!("{owner}:{}", target.branch));
        let base_filter = query_value(base);
        let budget = self.budget();
        let mut found = None;
        for page in 1..=MAX_PAGES {
            let endpoint = format!(
                "repos/{repo}/pulls?state=all&head={head}&base={base_filter}&per_page=100&page={page}"
            );
            let (pulls, more): (Vec<Pull>, _) = self.get(budget, &endpoint)?;
            for pull in pulls {
                if !pull.matches(repo, base, target.branch.as_str()) {
                    continue;
                }
                if pull.head.sha.as_ref() != Some(&target.head)
                    && matches!(pull.state(), Some(PrState::Closed | PrState::Merged))
                {
                    continue;
                }
                self.require_checked(&pull, target)?;
                let reference = self.reference(repo, pull.number)?;
                if found.as_ref().is_some_and(|seen| seen != &reference) {
                    return Err(self.refused("multiple pull requests match the publication"));
                }
                found = Some(reference);
            }
            if !more {
                return Ok(found);
            }
        }
        Err(self.unreadable("pull request search exceeded its page limit"))
    }

    fn require_checked(&self, pull: &Pull, target: &PublicationTarget) -> Result<(), ForgeError> {
        if !pull.matches(
            &target.repository,
            target.base.as_str(),
            target.branch.as_str(),
        ) {
            return Err(self.refused("the pull request does not match the publication branches"));
        }
        if pull.head.sha.as_ref() != Some(&target.head) || pull.state().is_none() {
            return Err(self.refused("the pull request does not match the checked commit or state"));
        }
        Ok(())
    }

    /// Creates a pull request and verifies the returned identity and exact checked source.
    ///
    /// # Errors
    /// A forge error when creation cannot be confirmed.
    pub fn open_checked(&self, target: &PublicationTarget) -> Result<PrRef, ForgeError> {
        self.require_target(target)?;
        let (title, body) = target.text();
        let pull = self.create(&NewPullRequest {
            head: &target.branch,
            base: target.base.as_str(),
            title: &title,
            body: &body,
        })?;
        self.require_checked(&pull, target)?;
        self.reference(&target.repository, pull.number)
    }

    /// Reads a recorded pull request only if its identity still matches the publication.
    ///
    /// # Errors
    /// A forge error when the recorded PR or checked commit cannot be confirmed.
    pub fn checked_state(
        &self,
        target: &PublicationTarget,
        reference: &PrRef,
    ) -> Result<PrState, ForgeError> {
        self.checked_status(target, reference)
            .map(CheckedPrStatus::state)
    }

    /// Reads the exact checked pull request, including the latest reported time of merge.
    ///
    /// # Errors
    /// A forge error when the recorded PR or checked commit cannot be confirmed.
    pub fn checked_status(
        &self,
        target: &PublicationTarget,
        reference: &PrRef,
    ) -> Result<CheckedPrStatus, ForgeError> {
        if reference.repo_path() != target.repository {
            return Err(self.target_error());
        }
        let pull = self.pull(reference)?;
        self.require_checked(&pull, target)?;
        pull.checked_status()
            .ok_or_else(|| self.unreadable("unrecognized pull request state"))
    }

    /// Adds an existing label to the pull request while preserving every other label.
    ///
    /// # Errors
    /// A forge error when the label does not exist or cannot be added.
    pub fn add_pr_label(&self, reference: &PrRef, label: &str) -> Result<(), ForgeError> {
        #[derive(Deserialize)]
        struct Label {
            name: String,
        }
        let budget = self.budget();
        let repo = reference.repo_path();
        let number = reference.number();
        let endpoint = format!("repos/{repo}/labels/{}", query_value(label));
        let (found, _): (Label, _) = self.get(budget, &endpoint)?;
        if found.name != label {
            return Err(self.refused("the pull request label could not be verified"));
        }
        let endpoint = format!("repos/{repo}/issues/{number}/labels");
        let body = serde_json::json!({"labels": [label]}).to_string();
        let output = self.answer(budget, "POST", &endpoint, &[], Some(body.as_bytes()))?;
        let reply = Response::parse(&output.stdout);
        let Some(reply) = reply.as_ref().filter(|r| output.success && r.status == 200) else {
            return Err(self.failed(reply.as_ref()));
        };
        let labels: Vec<Label> = self.decode(reply)?;
        if !labels.iter().any(|entry| entry.name == label) {
            return Err(self.refused("the pull request label addition could not be confirmed"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_checked_merge_keeps_the_forges_instant() {
        let pull: Pull = serde_json::from_value(serde_json::json!({
            "number": 7,
            "state": "closed",
            "merged_at": "2025-01-02T03:04:05+02:00",
            "base": {"ref": "main", "repo": {"full_name": "acme/widgets"}},
            "head": {"ref": "work", "repo": {"full_name": "acme/widgets"}}
        }))
        .unwrap();
        let at = OffsetDateTime::parse("2025-01-02T01:04:05Z", &Rfc3339).unwrap();
        assert_eq!(pull.checked_status(), Some(CheckedPrStatus::Merged(at)));
    }
}
