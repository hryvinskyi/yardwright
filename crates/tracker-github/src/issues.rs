//! Issues and comments through GitHub's REST interface: an issue opened within the caller's
//! deadline; the issue carrying an item's marker found among those its creator opened since a
//! time, newest first, never through the search interface, whose index lags; a comment posted
//! with its marker at its end and found again by it among the comments its author wrote; and an
//! issue closed once, read first so a
//! closed issue is left alone and a pull request's number is refused.

use async_trait::async_trait;
use reqwest::Method;
use serde_json::json;
use time::{Duration, OffsetDateTime};

use yw_app::ports::{IssueAt, NewIssue, Read, Tracker, TrackerError};
use yw_app::tracker_token::TrackerToken;
use yw_domain::member::ExternalLogin;
use yw_domain::settings::Board;
use yw_domain::tracker::{
    CloseReason, CommentMarker, IssueLabel, IssueNumber, RowProjection, TrackerRepo,
};

use crate::GitHubTracker;
use crate::transport::{Call, Flow, decode, unexpected};
use crate::wire::{WireBody, WireIssue, WireNumber, WireState, time};

/// The most entries a page of a listing holds.
pub(crate) const PAGE: &str = "100";

/// How GitHub names the way a closed issue ended.
const fn state_reason(reason: CloseReason) -> &'static str {
    match reason {
        CloseReason::Completed => "completed",
        CloseReason::NotPlanned => "not_planned",
    }
}

/// The path of issue `issue`.
pub(crate) fn issue_path(issue: &IssueAt) -> String {
    format!("/repos/{}/issues/{}", issue.repo, issue.number)
}

impl GitHubTracker {
    /// Posts `body` on issue or pull request `issue`, ending with `marker` on a line of its own.
    pub(crate) async fn post_comment(
        &self,
        token: &TrackerToken,
        issue: &IssueAt,
        body: &str,
        marker: &CommentMarker,
    ) -> Result<Read<()>, TrackerError> {
        let url = self
            .transport
            .url(&format!("{}/comments", issue_path(issue)), &[]);
        let text = format!("{body}\n\n{}", marker.as_str());
        let answer = self
            .transport
            .rest(
                token,
                Call::write(Method::POST, url, json!({ "body": text })),
            )
            .await?;
        Ok(Read {
            value: (),
            allowance: answer.allowance,
        })
    }

    /// Whether a comment `author` wrote on issue or pull request `issue` carries `marker`.
    pub(crate) async fn has_marked_comment(
        &self,
        token: &TrackerToken,
        issue: &IssueAt,
        marker: &CommentMarker,
        author: &ExternalLogin,
    ) -> Result<bool, TrackerError> {
        let url = self.transport.url(
            &format!("{}/comments", issue_path(issue)),
            &[("per_page", PAGE.to_owned())],
        );
        let mut found = false;
        self.transport
            .listing(token, Call::read(url), |body| {
                let comments: Vec<WireBody> = decode(body, "an issue's comments")?;
                found = comments.iter().any(|comment| {
                    comment
                        .user
                        .as_ref()
                        .is_some_and(|user| user.login.eq_ignore_ascii_case(author.as_str()))
                        && comment
                            .body
                            .as_deref()
                            .is_some_and(|text| text.contains(marker.as_str()))
                });
                Ok(if found { Flow::Stop } else { Flow::More })
            })
            .await?;
        Ok(found)
    }
}

#[async_trait]
impl Tracker for GitHubTracker {
    async fn create_issue(
        &self,
        token: &TrackerToken,
        issue: &NewIssue,
        deadline: Duration,
    ) -> Result<Read<IssueNumber>, TrackerError> {
        let url = self
            .transport
            .url(&format!("/repos/{}/issues", issue.repo), &[]);
        let assignees: Vec<&str> = issue.assignee.iter().map(ExternalLogin::as_str).collect();
        let mut call = Call::write(
            Method::POST,
            url,
            json!({ "title": issue.title.as_str(), "body": issue.body, "assignees": assignees }),
        );
        call.deadline = Some(std::time::Duration::try_from(deadline).unwrap_or_default());
        let answer = self.transport.rest(token, call).await?;
        let created: WireNumber = decode(&answer.body, "an issue just opened")?;
        let number =
            IssueNumber::new(created.number).map_err(|_| unexpected("an issue's number"))?;
        Ok(Read {
            value: number,
            allowance: answer.allowance,
        })
    }

    async fn find_marked_issue(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        marker: &str,
        creator: &ExternalLogin,
        since: OffsetDateTime,
    ) -> Result<Option<IssueNumber>, TrackerError> {
        let url = self.transport.url(
            &format!("/repos/{repo}/issues"),
            &[
                ("creator", creator.as_str().to_owned()),
                ("state", "all".to_owned()),
                ("sort", "created".to_owned()),
                ("direction", "desc".to_owned()),
                ("per_page", PAGE.to_owned()),
            ],
        );
        let mut found = None;
        self.transport
            .listing(token, Call::read(url), |body| {
                let issues: Vec<WireIssue> = decode(body, "a repository's issues")?;
                for issue in issues {
                    if time(&issue.created_at)? < since {
                        return Ok(Flow::Stop);
                    }
                    let marked = issue.pull_request.is_none()
                        && issue
                            .body
                            .as_deref()
                            .is_some_and(|text| text.contains(marker));
                    if marked {
                        found = IssueNumber::new(issue.number).ok();
                        return Ok(Flow::Stop);
                    }
                }
                Ok(Flow::More)
            })
            .await?;
        Ok(found)
    }

    async fn set_fields(
        &self,
        token: &TrackerToken,
        board: &Board,
        issue: &IssueAt,
        row: &RowProjection,
    ) -> Result<Read<()>, TrackerError> {
        self.write_row(token, board, issue, row).await
    }

    async fn comment(
        &self,
        token: &TrackerToken,
        issue: &IssueAt,
        body: &str,
        marker: &CommentMarker,
    ) -> Result<Read<()>, TrackerError> {
        self.post_comment(token, issue, body, marker).await
    }

    async fn find_marked_comment(
        &self,
        token: &TrackerToken,
        issue: &IssueAt,
        marker: &CommentMarker,
        author: &ExternalLogin,
    ) -> Result<bool, TrackerError> {
        self.has_marked_comment(token, issue, marker, author).await
    }

    async fn add_issue_label(
        &self,
        token: &TrackerToken,
        issue: &IssueAt,
        label: &IssueLabel,
    ) -> Result<Read<bool>, TrackerError> {
        self.apply_issue_label(token, issue, label).await
    }

    async fn close(
        &self,
        token: &TrackerToken,
        issue: &IssueAt,
        reason: CloseReason,
    ) -> Result<Read<()>, TrackerError> {
        let url = self.transport.url(&issue_path(issue), &[]);
        let answer = self.transport.rest(token, Call::read(url.clone())).await?;
        let now: WireState = decode(&answer.body, "an issue")?;
        if now.pull_request.is_some() {
            return Err(TrackerError::Refused {
                reason: format!(
                    "{}#{} is a pull request, not an issue",
                    issue.repo, issue.number
                ),
            });
        }
        if now.state == "closed" {
            return Ok(Read {
                value: (),
                allowance: answer.allowance,
            });
        }
        let answer = self
            .transport
            .rest(
                token,
                Call::write(
                    Method::PATCH,
                    url,
                    json!({ "state": "closed", "state_reason": state_reason(reason) }),
                ),
            )
            .await?;
        let after: WireState = decode(&answer.body, "an issue just closed")?;
        if after.state == "closed" {
            Ok(Read {
                value: (),
                allowance: answer.allowance,
            })
        } else {
            Err(TrackerError::Transient {
                reason: "GitHub answered the close with an issue still open".to_owned(),
            })
        }
    }
}
