//! A member's token for the outside tracker as the routes answer it: where it stands, whom it signs
//! in as and its scopes, never the token; an item's issue there; and where the project's writes
//! to the tracker stand.

use std::collections::BTreeMap;

use serde::Serialize;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use yw_app::use_cases::{
    ActionLine, IssueState, TokenLine, TokenState, TokenStatus, TrackerStatusReport,
};
use yw_domain::handle::Handle;
use yw_domain::item::ExternalRef;
use yw_domain::member::ExternalLogin;
use yw_domain::tracker::{ActionOn, ActionState, TrackerRepo, issue_number};

/// An item's issue in the tracker: `{ "ref": "gh:acme/widgets#12", "number": 12 }`, or
/// `"pending"` while its opening is under way.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum IssueView {
    /// The issue.
    Opened {
        /// Its reference, which the item now carries.
        #[serde(rename = "ref")]
        reference: ExternalRef,
        /// Its number.
        number: Option<u64>,
    },
    /// Its opening is under way; the issue follows.
    Pending(PendingWord),
}

/// The word an issue under way is answered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PendingWord {
    /// `pending`.
    Pending,
}

impl IssueView {
    /// The view of the issue `reference` names.
    pub fn opened(reference: &ExternalRef) -> Self {
        Self::Opened {
            reference: reference.clone(),
            number: issue_number(reference).map(|number| number.get()),
        }
    }

    /// The view of where an item's issue stands.
    pub fn of(state: &IssueState) -> Self {
        match state {
            IssueState::Opened(reference) => Self::opened(reference),
            IssueState::Pending => Self::Pending(PendingWord::Pending),
        }
    }
}

/// The caller's token.
#[derive(Debug, Serialize)]
pub struct TokenStatusView {
    /// `none`, `usable`, `refused` or `set_again`.
    pub state: &'static str,
    /// The GitHub login it signs in as.
    pub login: Option<ExternalLogin>,
    /// Its scopes as GitHub reported them; null when it reports none.
    pub scopes: Option<Vec<String>>,
    /// When it was set.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    pub set_at: Option<OffsetDateTime>,
    /// When it was last used, at most a minute late.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    pub last_used_at: Option<OffsetDateTime>,
    /// When it was found not usable.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    pub refused_at: Option<OffsetDateTime>,
    /// Why: `refused`, `missing_permission` or `unreadable`.
    pub refused_reason: Option<&'static str>,
}

impl TokenStatusView {
    /// The view of a status.
    pub fn of(status: TokenStatus) -> Self {
        Self {
            state: status.state.key(),
            login: status.login,
            scopes: status.scopes,
            set_at: status.set_at,
            last_used_at: status.last_used_at,
            refused_at: status.refused.map(|refusal| refusal.at),
            refused_reason: status.refused.map(|refusal| refusal.reason.key()),
        }
    }
}

/// One member's token, as an admin sees it.
#[derive(Debug, Serialize)]
pub struct TokenLineView {
    /// The member.
    pub handle: Handle,
    /// The GitHub login their token signs in as.
    pub login: Option<ExternalLogin>,
    /// `none`, `usable`, `refused` or `set_again`.
    pub state: &'static str,
    /// Whether yw can act with it now.
    pub usable: bool,
}

impl TokenLineView {
    /// The view of a line.
    pub fn of(line: TokenLine) -> Self {
        Self {
            handle: line.handle,
            login: line.login,
            state: line.state.key(),
            usable: line.state == TokenState::Usable,
        }
    }
}

/// A write to the tracker: its id, its kind and state, its item or the issue or pull request it
/// writes on, its author, the attempts it spent, and why it stopped when it did.
#[derive(Debug, Serialize)]
pub struct ActionView {
    /// Its id.
    pub id: u64,
    /// `create_issue`, `set_fields`, `comment`, `close` or `add_issue_label`.
    pub kind: &'static str,
    /// Its state, as `GET /v1/tracker/status` counts it.
    pub state: &'static str,
    /// Its item; null when it writes on an issue or a pull request no item names.
    pub item: Option<ActionItemView>,
    /// The issue or pull request it writes on when no item names it; null for an item's write.
    pub target: Option<ActionTargetView>,
    /// The handle of the member whose token writes it; null when the reader's does.
    pub author: Option<Handle>,
    /// The attempts it spent.
    pub attempts: u32,
    /// Why it stopped: the tracker's refusal or its last failure; null when nothing stopped it.
    pub reason: Option<String>,
    /// When it last changed.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub updated_at: OffsetDateTime,
}

/// The item of a write.
#[derive(Debug, Serialize)]
pub struct ActionItemView {
    /// Its id.
    pub id: u64,
    /// Its reference; null when it has none.
    #[serde(rename = "ref")]
    pub reference: Option<ExternalRef>,
}

/// An issue or a pull request of a repository the tracker lists.
#[derive(Debug, Serialize)]
pub struct ActionTargetView {
    /// The repository, `owner/name`.
    pub repo: TrackerRepo,
    /// Its number.
    pub number: u64,
}

impl ActionView {
    /// The view of a line.
    pub fn of(line: ActionLine) -> Self {
        let ActionLine {
            action,
            author,
            item_ref: reference,
        } = line;
        let (item, target) = match &action.on {
            ActionOn::Item(item) => (
                Some(ActionItemView {
                    id: item.get(),
                    reference,
                }),
                None,
            ),
            ActionOn::Target(target) => (
                None,
                Some(ActionTargetView {
                    repo: target.repo.clone(),
                    number: target.number.get(),
                }),
            ),
        };
        Self {
            id: action.id.get(),
            kind: action.payload.kind().key(),
            state: action.state.key(),
            item,
            target,
            author,
            attempts: action.attempts,
            reason: action.trouble().map(str::to_owned),
            updated_at: action.updated_at,
        }
    }
}

/// A token the tracker asked yw to slow down for.
#[derive(Debug, Serialize)]
pub struct PausedView {
    /// The member whose token it is.
    pub member: Handle,
    /// When yw writes under it again.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub until: OffsetDateTime,
}

/// When a scheduled pass last ended, and how it stopped when it stopped before its end.
#[derive(Debug, Serialize)]
pub struct PassView {
    /// When it last ended; null before it first did.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    pub last_ended_at: Option<OffsetDateTime>,
    /// How its last run stopped before its end; null when it ran to its end.
    pub stopped: Option<PassStopView>,
    /// What its last run could not read from the tracker, each named as its step is.
    pub unread: Vec<String>,
    /// For the forge, where each repository's listing of pull requests left off, by repository:
    /// the newest change it read. Empty for the other passes.
    pub cursors: BTreeMap<String, String>,
}

/// How a pass that reads the tracker stopped before its end.
#[derive(Debug, Serialize)]
pub struct PassStopView {
    /// Why: `no_reader_token` or `reader_allowance`.
    pub reason: &'static str,
    /// When.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub at: OffsetDateTime,
    /// The step the next pass starts from; null for its first.
    pub resumes_at: Option<String>,
}

/// Where a project's writes to the tracker stand.
#[derive(Debug, Serialize)]
pub struct TrackerStatusView {
    /// How many actions are in each state, every state named, zero included.
    pub actions: BTreeMap<&'static str, u64>,
    /// The tokens paused now.
    pub paused: Vec<PausedView>,
    /// The last pass of the worker, the ingest and the forge, by name.
    pub passes: BTreeMap<&'static str, PassView>,
    /// The blocked and failed actions, in the order filed.
    pub needs_attention: Vec<ActionView>,
    /// Each member whose token wrote to the tracker in the last hour, with how many writes, by
    /// handle.
    pub writes: Vec<WritesView>,
    /// The commit statuses the forge wrote in the last hour, oldest first.
    pub statuses: Vec<StatusView>,
}

/// How many writes a member's token made in the last hour, whatever made them.
#[derive(Debug, Serialize)]
pub struct WritesView {
    /// The member.
    pub member: Handle,
    /// How many writes.
    pub last_hour: u64,
}

/// A commit status the forge wrote.
#[derive(Debug, Serialize)]
pub struct StatusView {
    /// The repository, `owner/name`.
    pub repo: String,
    /// The commit it is on.
    pub sha: String,
    /// The name it is filed under.
    pub context: String,
    /// `success` or `failure`.
    pub state: &'static str,
    /// What it says.
    pub description: String,
    /// When it was written.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub written_at: OffsetDateTime,
}

/// `at` written as RFC 3339, the way every other time of the answer is.
fn rfc3339(at: OffsetDateTime) -> String {
    at.format(&Rfc3339).unwrap_or_default()
}

impl TrackerStatusView {
    /// The view of a report.
    pub fn of(report: TrackerStatusReport) -> Self {
        let mut actions: BTreeMap<&'static str, u64> = ActionState::ALL
            .iter()
            .map(|state| (state.key(), 0))
            .collect();
        for (state, count) in report.counts {
            actions.insert(state.key(), count);
        }
        Self {
            actions,
            paused: report
                .paused
                .into_iter()
                .map(|(member, until)| PausedView { member, until })
                .collect(),
            passes: report
                .passes
                .into_iter()
                .map(|ended| {
                    (
                        ended.pass.key(),
                        PassView {
                            last_ended_at: ended.at,
                            stopped: ended.stopped.map(|stop| PassStopView {
                                reason: stop.reason.key(),
                                at: stop.at,
                                resumes_at: stop.resume_at,
                            }),
                            unread: ended.unread,
                            cursors: ended
                                .cursors
                                .into_iter()
                                .map(|(repo, at)| (repo.as_str().to_owned(), rfc3339(at)))
                                .collect(),
                        },
                    )
                })
                .collect(),
            needs_attention: report
                .needs_attention
                .into_iter()
                .map(ActionView::of)
                .collect(),
            writes: report
                .writes
                .into_iter()
                .map(|(member, last_hour)| WritesView { member, last_hour })
                .collect(),
            statuses: report
                .statuses
                .into_iter()
                .map(|written| StatusView {
                    repo: written.repo.as_str().to_owned(),
                    sha: written.sha.as_str().to_owned(),
                    context: written.status.context.as_str().to_owned(),
                    state: written.status.state.key(),
                    description: written.status.description,
                    written_at: written.written_at,
                })
                .collect(),
        }
    }
}
