//! The member's token for the outside tracker, as sent and as its status is read. The token itself
//! is sent once, as plain text, and never read back. Where the project's writes to the tracker
//! stand, with an admin's say over one of them; and a comment a member files on an issue or a
//! pull request under a key or a label for a verified event on a tracked issue.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use zeroize::Zeroizing;

use yw_domain::handle::Handle;
use yw_domain::member::ExternalLogin;
use yw_domain::tracker::LabelEvent;

/// The token `PUT /v1/tracker/token` sends: the text given, without the blanks around it. It never
/// prints — `Debug` shows `***` — and its memory is wiped when it is dropped.
pub struct TrackerSecret(Zeroizing<String>);

impl TrackerSecret {
    /// The token `text` holds, once the blanks around it are taken off; `None` when nothing is
    /// left.
    pub fn parse(text: &str) -> Option<Self> {
        let token = text.trim();
        (!token.is_empty()).then(|| Self(Zeroizing::new(token.to_owned())))
    }

    /// The token's text, for the body of the request that sends it.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for TrackerSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TrackerSecret(***)")
    }
}

/// Where the member's token stands: never the token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerTokenStatus {
    /// `none`, `usable`, `refused` or `set_again`.
    pub state: String,
    /// The GitHub login it signs in as.
    pub login: Option<ExternalLogin>,
    /// Its scopes as GitHub reported them; `None` when it reports none.
    pub scopes: Option<Vec<String>>,
    /// When it was set.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub set_at: Option<OffsetDateTime>,
    /// When it was last used.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub last_used_at: Option<OffsetDateTime>,
    /// When it was found not usable.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub refused_at: Option<OffsetDateTime>,
    /// Why: `refused`, `missing_permission` or `unreadable`.
    pub refused_reason: Option<String>,
}

/// The answer of `PUT` and `GET /v1/tracker/token`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerTokenAnswer {
    /// Where the token stands.
    pub token: TrackerTokenStatus,
}

/// The answer of `DELETE /v1/tracker/token`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerTokenCleared {
    /// Whether there was a token.
    pub removed: bool,
}

/// One member's token, as an admin sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerTokenLine {
    /// The member.
    pub handle: Handle,
    /// The GitHub login their token signs in as.
    pub login: Option<ExternalLogin>,
    /// `none`, `usable`, `refused` or `set_again`.
    pub state: String,
    /// Whether yw can act with it now.
    pub usable: bool,
}

/// The answer of `GET /v1/tracker/tokens`: every person of the project, by handle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerTokens {
    /// One line for each.
    pub members: Vec<TrackerTokenLine>,
}

/// The answer of `GET /v1/tracker/status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerStatusAnswer {
    /// Where the writes stand.
    pub tracker: TrackerStatus,
}

/// Where the project's writes to the tracker stand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerStatus {
    /// How many writes are in each state, by state.
    pub actions: BTreeMap<String, u64>,
    /// The tokens GitHub asked yw to slow down for.
    pub paused: Vec<PausedToken>,
    /// The last pass of the worker, the ingest and the forge, by name.
    pub passes: BTreeMap<String, TrackerPass>,
    /// The blocked and failed writes, in the order filed.
    pub needs_attention: Vec<TrackerAction>,
    /// Each member whose token wrote to GitHub in the last hour, with how many writes.
    #[serde(default)]
    pub writes: Vec<TokenWrites>,
    /// The commit statuses written in the last hour, oldest first.
    #[serde(default)]
    pub statuses: Vec<WrittenStatus>,
}

/// How many writes a member's token made to GitHub in the last hour, whatever made them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenWrites {
    /// The member whose token it is.
    pub member: Handle,
    /// How many writes.
    pub last_hour: u64,
}

/// A commit status yw wrote on GitHub.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrittenStatus {
    /// The repository, `owner/name`.
    pub repo: String,
    /// The commit it is on.
    pub sha: String,
    /// The name it is filed under.
    pub context: String,
    /// `success` or `failure`.
    pub state: String,
    /// What it says.
    pub description: String,
    /// When it was written.
    #[serde(with = "time::serde::rfc3339")]
    pub written_at: OffsetDateTime,
}

/// A token GitHub asked yw to slow down for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PausedToken {
    /// The member whose token it is.
    pub member: Handle,
    /// When yw writes under it again.
    #[serde(with = "time::serde::rfc3339")]
    pub until: OffsetDateTime,
}

/// When a scheduled pass last ended, and how it stopped when it stopped before its end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerPass {
    /// When it last ended; `None` before it first did.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub last_ended_at: Option<OffsetDateTime>,
    /// How its last run stopped before its end; `None` when it ran to its end.
    #[serde(default)]
    pub stopped: Option<TrackerPassStop>,
    /// What its last run could not read from the tracker, each named as its step is.
    #[serde(default)]
    pub unread: Vec<String>,
    /// For the forge, where each repository's listing of pull requests left off, by repository.
    #[serde(default)]
    pub cursors: BTreeMap<String, String>,
}

/// How a pass that reads the tracker stopped before its end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerPassStop {
    /// `no_reader_token` or `reader_allowance`.
    pub reason: String,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// The step the next pass starts from; `None` for its first.
    #[serde(default)]
    pub resumes_at: Option<String>,
}

/// One write to the tracker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerAction {
    /// Its id.
    pub id: u64,
    /// `create_issue`, `set_fields`, `comment`, `close` or `add_issue_label`.
    pub kind: String,
    /// Its state.
    pub state: String,
    /// Its item; `None` when it writes on an issue or a pull request no item names.
    #[serde(default)]
    pub item: Option<TrackerActionItem>,
    /// The issue or pull request it writes on when no item names it.
    #[serde(default)]
    pub target: Option<TrackerActionTarget>,
    /// The member whose token writes it; `None` when the reader's does.
    pub author: Option<Handle>,
    /// The attempts it spent.
    pub attempts: u32,
    /// Why it stopped, when something stopped it.
    pub reason: Option<String>,
    /// When it last changed.
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// The item of a write.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerActionItem {
    /// Its id.
    pub id: u64,
    /// Its reference, when it has one.
    #[serde(rename = "ref")]
    pub reference: Option<String>,
}

/// An issue or a pull request a write names when no item does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerActionTarget {
    /// Its repository, `owner/name`.
    pub repo: String,
    /// Its number.
    pub number: u64,
}

/// The body of `POST /v1/tracker/comments`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerCommentRequest {
    /// The repository, `owner/name`.
    pub repo: String,
    /// The issue's or pull request's number.
    pub number: u64,
    /// The key it is filed under: the same key posts it once, however often it is filed.
    pub key: String,
    /// What it says.
    pub body: String,
}

/// The answer of `POST /v1/admin/tracker/actions/{id}/retry`, `…/cancel` and
/// The body of `POST /v1/tracker/labels`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerLabelRequest {
    /// The work item carrying the issue reference.
    pub item: u64,
    /// The issue's repository, `owner/name`.
    pub repo: String,
    /// The issue's number in its repository.
    pub number: u64,
    /// The recorded pull request.
    pub pr: String,
    /// The full source commit that passed the checks.
    pub checked_sha: String,
    /// The run the proof covers.
    pub run: String,
    /// The verified event the label records.
    pub event: LabelEvent,
    /// The authoritative event's reference.
    pub event_ref: String,
    /// The name of an existing label.
    pub label: String,
}

/// The action filed or updated by a tracker request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerActionAnswer {
    /// The write, as it stands now.
    pub action: TrackerAction,
}

#[cfg(test)]
mod tests;
