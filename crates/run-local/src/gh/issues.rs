use serde::Deserialize;
use yw_domain::tracker::{IssueNumber, TrackerRepo};
use yw_run::ForgeError;

use super::GhForge;

/// What GitHub says of an issue.
#[derive(Deserialize)]
struct Issue {
    number: u64,
    /// As they came: whoever asks for something else of the issue does not depend on them.
    labels: Option<serde_json::Value>,
    /// There when the number is a pull request's.
    pull_request: Option<serde_json::Value>,
}

impl Issue {
    /// The issue's labels; none when they cannot be read.
    fn labels(&self) -> Option<Vec<Label>> {
        Vec::deserialize(self.labels.as_ref()?).ok()
    }
}

#[derive(Deserialize)]
struct Label {
    name: String,
}

impl GhForge {
    /// The labels of issue `number` of `repo`, which may be another repository than the one this forge
    /// publishes to. An issue without any has an empty list.
    ///
    /// # Errors
    /// A forge error when GitHub did not say which labels the issue has, also when it knows no such issue
    /// or shows it to nobody signed in here.
    pub fn issue_labels(
        &self,
        repo: &TrackerRepo,
        number: IssueNumber,
    ) -> Result<Vec<String>, ForgeError> {
        let endpoint = format!("repos/{repo}/issues/{number}");
        let (issue, _): (Issue, _) = self.get(self.budget(), &endpoint)?;
        let labels = issue
            .labels()
            .ok_or_else(|| self.unreadable("invalid GitHub response JSON"))?;
        if issue.number != number.get() {
            return Err(self.unreadable("it is about another issue"));
        }
        Ok(labels.into_iter().map(|label| label.name).collect())
    }

    /// Confirms that the number belongs to an issue in the selected repository.
    ///
    /// # Errors
    /// A forge error if the number cannot be verified or names a pull request.
    pub fn confirm_issue(&self, issue_number: u64) -> Result<(), ForgeError> {
        let (repo, _) = self.target()?;
        let endpoint = format!("repos/{repo}/issues/{issue_number}");
        let (issue, _): (Issue, _) = self.get(self.budget(), &endpoint)?;
        if issue.number != issue_number || issue.pull_request.is_some() {
            return Err(self.refused("a commit reference does not identify a verified issue"));
        }
        Ok(())
    }
}
