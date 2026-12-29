//! Adding a repository label to an issue without replacing its other labels.

use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use yw_app::ports::{IssueAt, Read, RefusedReason, TrackerError};
use yw_app::tracker_token::TrackerToken;
use yw_domain::tracker::IssueLabel;

use crate::GitHubTracker;
use crate::issues::{PAGE, issue_path};
use crate::transport::{Call, Flow, decode};

#[derive(Deserialize)]
struct Label {
    name: String,
}

#[derive(Deserialize)]
struct IssueWithLabels {
    labels: Vec<Label>,
    pull_request: Option<Value>,
}

fn contains(labels: &[Label], wanted: &str) -> bool {
    labels
        .iter()
        .any(|label| label.name.eq_ignore_ascii_case(wanted))
}

fn label_error(error: TrackerError) -> TrackerError {
    match error {
        TrackerError::TokenRefused(RefusedReason::MissingPermission) => TrackerError::Refused {
            reason: "the member's token lacks permission for this issue label".to_owned(),
        },
        other @ (TrackerError::Refused { .. }
        | TrackerError::TokenRefused(_)
        | TrackerError::RateLimited { .. }
        | TrackerError::Transient { .. }
        | TrackerError::TimedOut) => other,
    }
}

impl GitHubTracker {
    pub(crate) async fn apply_issue_label(
        &self,
        token: &TrackerToken,
        issue: &IssueAt,
        label: &IssueLabel,
    ) -> Result<Read<bool>, TrackerError> {
        let wanted = label.as_str();
        let path = issue_path(issue);
        let url = self.transport.url(&path, &[]);
        let answer = self
            .transport
            .rest(token, Call::read(url))
            .await
            .map_err(label_error)?;
        let current: IssueWithLabels = decode(&answer.body, "an issue with labels")?;
        if current.pull_request.is_some() {
            return Err(TrackerError::Refused {
                reason: "the label target is a pull request".to_owned(),
            });
        }
        if contains(&current.labels, wanted) {
            return Ok(Read {
                value: false,
                allowance: answer.allowance,
            });
        }

        let repository = self.transport.url(
            &format!("/repos/{}/labels", issue.repo),
            &[("per_page", PAGE.to_owned())],
        );
        let mut existing = None;
        self.transport
            .listing(token, Call::read(repository), |body| {
                let labels: Vec<Label> = decode(body, "a repository's labels")?;
                existing = labels
                    .into_iter()
                    .find(|label| label.name.eq_ignore_ascii_case(wanted));
                Ok(if existing.is_some() {
                    Flow::Stop
                } else {
                    Flow::More
                })
            })
            .await
            .map_err(label_error)?;
        let existing = existing.ok_or_else(|| TrackerError::Refused {
            reason: "the issue label does not exist in the repository".to_owned(),
        })?;

        let url = self.transport.url(&format!("{path}/labels"), &[]);
        let reply = self
            .transport
            .rest(
                token,
                Call::write(Method::POST, url, json!({"labels": [&existing.name]})),
            )
            .await
            .map_err(label_error)?;
        let after: Vec<Label> = decode(&reply.body, "an issue's labels after adding one")?;
        if !contains(&after, &existing.name) {
            return Err(TrackerError::Refused {
                reason: "the tracker did not confirm the requested issue label".to_owned(),
            });
        }
        Ok(Read {
            value: true,
            allowance: reply.allowance,
        })
    }
}
