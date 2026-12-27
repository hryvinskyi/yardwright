use serde::Deserialize;
use yw_domain::tracker::{IssueNumber, TrackerRepo};
use yw_run::ForgeError;

use super::GhForge;

/// An issue as far as its labels go.
#[derive(Deserialize)]
struct Issue {
    number: u64,
    labels: Vec<Label>,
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
        if issue.number != number.get() {
            return Err(self.unreadable("it is about another issue"));
        }
        Ok(issue.labels.into_iter().map(|label| label.name).collect())
    }
}
