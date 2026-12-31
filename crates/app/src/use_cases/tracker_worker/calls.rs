//! What each kind of action asks the tracker, one entry per kind: the call runs outside any
//! transaction, under the token the pass chose, and answers what landed. A write that may already
//! have landed is looked for before it is made again.

use async_trait::async_trait;
use time::Duration;

use yw_domain::ids::ItemId;
use yw_domain::item::{ExternalRef, ItemState};
use yw_domain::member::ExternalLogin;
use yw_domain::settings::TrackerSettings;
use yw_domain::tracker::{
    Action, ActionKind, ActionOn, ActionPayload, ActionState, CommentMarker, IssueNumber,
    PublishCase, PublishDecision, RowProjection, TrackerRepo, decide_publish, issue_marker,
    issue_number,
};

use crate::ports::{Allowance, IssueAt, NewIssue, Read, Tracker, TrackerError};
use crate::tracker_token::TrackerToken;

/// How long the worker waits for the tracker to open an issue.
const OPENING_DEADLINE: Duration = Duration::seconds(10);

/// How long before its intent an issue may have been opened and still be the intent's.
const OPENED_BEFORE_INTENT: Duration = Duration::minutes(5);

/// Why an opening is withdrawn whose asking request was refused and that never landed.
const NOT_LANDED: &str = "the request that asked for it was refused and it never landed";

/// Why an opening is withdrawn whose item has a reference by now, or is closed.
const NOT_NEEDED: &str = "the item has a reference by now, or is closed";

/// One action's call, and what it needs.
pub(super) struct CallFor<'a> {
    /// The tracker.
    pub tracker: &'a dyn Tracker,
    /// The token that writes; `None` when only a look for an earlier write may run, under the
    /// reader's token, its author having no token yw can use.
    pub writer: Option<&'a TrackerToken>,
    /// The token that looks for an earlier write.
    pub finder: &'a TrackerToken,
    /// The login the action is written under now, if it is known.
    pub login: Option<&'a ExternalLogin>,
    /// The action, running.
    pub action: &'a Action,
    /// The state it was started from.
    pub from: ActionState,
    /// Its item as it is now, when it writes on an item's issue.
    pub item: Option<&'a ItemState>,
    /// The project's tracker table.
    pub settings: &'a TrackerSettings,
}

impl CallFor<'_> {
    /// Whether the write may have landed before.
    fn may_have_landed(&self) -> bool {
        self.action.may_have_landed(self.from)
    }

    /// The logins an earlier attempt can have written under. What anybody else wrote is not the
    /// action's, whatever marker it carries.
    fn logins(&self) -> impl Iterator<Item = &ExternalLogin> {
        let earlier = self.action.login.as_ref();
        let now = self
            .login
            .filter(|login| earlier.is_none_or(|earlier| !earlier.is_same_as(login)));
        earlier.into_iter().chain(now)
    }

    /// Whether an earlier attempt posted the comment carrying `marker` on `issue`.
    ///
    /// # Errors
    /// The tracker's failure.
    async fn posted_before(
        &self,
        issue: &IssueAt,
        marker: &CommentMarker,
    ) -> Result<bool, TrackerError> {
        for author in self.logins() {
            let posted = self
                .tracker
                .find_marked_comment(self.finder, issue, marker, author)
                .await?;
            if posted {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The issue in `repo` that an earlier attempt opened for `item`.
    ///
    /// # Errors
    /// The tracker's failure.
    async fn opened_before(
        &self,
        repo: &TrackerRepo,
        item: ItemId,
    ) -> Result<Option<IssueNumber>, TrackerError> {
        let marker = issue_marker(item);
        let since = self.action.created_at - OPENED_BEFORE_INTENT;
        for creator in self.logins() {
            let found = self
                .tracker
                .find_marked_issue(self.finder, repo, &marker, creator, since)
                .await?;
            if found.is_some() {
                return Ok(found);
            }
        }
        Ok(None)
    }

    /// Its item.
    ///
    /// # Errors
    /// [`TrackerError::Refused`] for an action on an issue or pull request no item stands for:
    /// only an item's issue is opened, has a board row or is closed.
    fn item(&self) -> Result<&ItemState, TrackerError> {
        self.item.ok_or_else(|| TrackerError::Refused {
            reason: "the action names no item, and only an item's issue takes it".to_owned(),
        })
    }

    /// The issue or pull request it writes on: the one it names outright, or its item's issue,
    /// as the item's reference names it.
    ///
    /// # Errors
    /// [`TrackerError::Refused`] when that is no issue of a repository the tracker settings list.
    fn issue(&self) -> Result<IssueAt, TrackerError> {
        let refused = || TrackerError::Refused {
            reason: "the action names no issue of a repository the tracker settings list"
                .to_owned(),
        };
        if let ActionOn::Target(target) = &self.action.on {
            let listed = self
                .settings
                .repos()
                .iter()
                .any(|tracked| tracked.repo == target.repo);
            return if listed {
                Ok(IssueAt {
                    repo: target.repo.clone(),
                    number: target.number,
                })
            } else {
                Err(refused())
            };
        }
        let reference = self.item()?.external_ref.as_ref().ok_or_else(refused)?;
        let repo = self
            .settings
            .repos()
            .iter()
            .find(|tracked| tracked.repo.names(reference))
            .ok_or_else(refused)?
            .repo
            .clone();
        let number = issue_number(reference).ok_or_else(refused)?;
        Ok(IssueAt { repo, number })
    }
}

/// What a call left in the tracker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Landed {
    /// It opened the item's issue.
    Opened(ExternalRef),
    /// It found the issue an earlier attempt opened.
    Adopted(ExternalRef),
    /// It wrote the item's board row.
    Row(RowProjection),
    /// It posted the comment.
    Posted,
    /// It found the comment an earlier attempt posted.
    Found,
    /// It closed the issue, or found it closed.
    Closed,
    /// It added the requested label.
    Labeled,
    /// The issue already carries the requested label.
    LabelPresent,
    /// Nothing is left to write, for this reason.
    Withdrawn(&'static str),
    /// Nothing landed, and only its author's token can write it.
    NeedsToken,
}

impl Landed {
    /// Whether the call wrote to the tracker, rather than only reading it.
    pub(super) const fn wrote(&self) -> bool {
        match self {
            Self::Opened(_) | Self::Row(_) | Self::Posted | Self::Closed | Self::Labeled => true,
            Self::Adopted(_)
            | Self::Found
            | Self::LabelPresent
            | Self::Withdrawn(_)
            | Self::NeedsToken => false,
        }
    }

    /// What the action leaves behind once done.
    pub(super) fn result(&self) -> String {
        match self {
            Self::Opened(reference) | Self::Adopted(reference) => reference.to_string(),
            Self::Row(_) => "written".to_owned(),
            Self::Posted => "posted".to_owned(),
            Self::Found => "found".to_owned(),
            Self::Closed => "closed".to_owned(),
            Self::Labeled => "labeled".to_owned(),
            Self::LabelPresent => "label already present".to_owned(),
            Self::Withdrawn(reason) => (*reason).to_owned(),
            Self::NeedsToken => "waiting for a token".to_owned(),
        }
    }
}

/// The answer of a call that only read, which says nothing of the allowance.
const fn read_only(value: Landed) -> Read<Landed> {
    Read {
        value,
        allowance: Allowance::UNSAID,
    }
}

/// A payload of another kind than the entry's.
fn foreign() -> TrackerError {
    TrackerError::Refused {
        reason: "the action's payload is of another kind".to_owned(),
    }
}

/// What one kind of action asks the tracker.
#[async_trait]
pub(super) trait KindCall: Send + Sync {
    /// Makes the action's write, or finds that an earlier attempt made it.
    ///
    /// # Errors
    /// The tracker's failure.
    async fn make(&self, call: &CallFor<'_>) -> Result<Read<Landed>, TrackerError>;
}

/// The entry of `kind`.
pub(super) fn call_of(kind: ActionKind) -> &'static dyn KindCall {
    match kind {
        ActionKind::CreateIssue => &OpenIssue,
        ActionKind::SetFields => &WriteRow,
        ActionKind::Comment => &PostComment,
        ActionKind::Close => &CloseIssue,
        ActionKind::AddIssueLabel => &LabelIssue,
    }
}

/// Opens the item's issue: an opening that may have landed is first looked for among the issues
/// its logins opened since shortly before it was filed, and adopted when found. One whose asking
/// request was refused is withdrawn when it never landed; any other is made unless the item has a
/// reference by now or is closed.
struct OpenIssue;

#[async_trait]
impl KindCall for OpenIssue {
    async fn make(&self, call: &CallFor<'_>) -> Result<Read<Landed>, TrackerError> {
        let ActionPayload::CreateIssue(issue) = &call.action.payload else {
            return Err(foreign());
        };
        let current = call.item()?;
        let item = current.id;
        if call.may_have_landed() {
            if let Some(number) = call.opened_before(&issue.repo, item).await? {
                return Ok(read_only(Landed::Adopted(issue.repo.issue(number))));
            }
            if call.action.was_unasked() {
                return Ok(read_only(Landed::Withdrawn(NOT_LANDED)));
            }
        }
        let publication = call.settings.publication(current.external_ref.as_ref());
        let case = PublishCase {
            publication: &publication,
            stage: current.stage,
            claiming: false,
            severity: current.severity,
            asked: true,
            repository: &current.repository,
        };
        if decide_publish(&case, call.settings) == PublishDecision::Never {
            return Ok(read_only(Landed::Withdrawn(NOT_NEEDED)));
        }
        let Some(writer) = call.writer else {
            return Ok(read_only(Landed::NeedsToken));
        };
        let opening = NewIssue {
            repo: issue.repo.clone(),
            title: issue.title.clone(),
            body: issue.body.marked(item),
            assignee: call.login.cloned(),
        };
        let opened = call
            .tracker
            .create_issue(writer, &opening, OPENING_DEADLINE)
            .await?;
        Ok(Read {
            value: Landed::Opened(issue.repo.issue(opened.value)),
            allowance: opened.allowance,
        })
    }
}

/// Writes the item's board row as the item is now.
struct WriteRow;

#[async_trait]
impl KindCall for WriteRow {
    async fn make(&self, call: &CallFor<'_>) -> Result<Read<Landed>, TrackerError> {
        let issue = call.issue()?;
        let Some(writer) = call.writer else {
            return Ok(read_only(Landed::NeedsToken));
        };
        let row = RowProjection::of(call.item()?, call.settings);
        let written = call
            .tracker
            .set_fields(writer, call.settings.board(), &issue, &row)
            .await?;
        Ok(Read {
            value: Landed::Row(row),
            allowance: written.allowance,
        })
    }
}

/// Posts the comment, unless an earlier attempt did.
struct PostComment;

#[async_trait]
impl KindCall for PostComment {
    async fn make(&self, call: &CallFor<'_>) -> Result<Read<Landed>, TrackerError> {
        let ActionPayload::Comment(comment) = &call.action.payload else {
            return Err(foreign());
        };
        let issue = call.issue()?;
        if call.may_have_landed() && call.posted_before(&issue, &comment.marker).await? {
            return Ok(read_only(Landed::Found));
        }
        let Some(writer) = call.writer else {
            return Ok(read_only(Landed::NeedsToken));
        };
        let posted = call
            .tracker
            .comment(writer, &issue, comment.body.as_str(), &comment.marker)
            .await?;
        Ok(Read {
            value: Landed::Posted,
            allowance: posted.allowance,
        })
    }
}

/// Closes the issue, first posting the comment that says where the item went, when it has one
/// and no earlier attempt posted it.
struct CloseIssue;

#[async_trait]
impl KindCall for CloseIssue {
    async fn make(&self, call: &CallFor<'_>) -> Result<Read<Landed>, TrackerError> {
        let ActionPayload::Close(close) = &call.action.payload else {
            return Err(foreign());
        };
        let issue = call.issue()?;
        let Some(writer) = call.writer else {
            return Ok(read_only(Landed::NeedsToken));
        };
        if let Some(comment) = &close.comment {
            // It lands before the close does, so a close that was only put off has it already.
            let marker = CommentMarker::close(call.item()?.id);
            if !call.posted_before(&issue, &marker).await? {
                call.tracker
                    .comment(writer, &issue, comment.as_str(), &marker)
                    .await?;
            }
        }
        let closed = call.tracker.close(writer, &issue, close.reason).await?;
        Ok(Read {
            value: Landed::Closed,
            allowance: closed.allowance,
        })
    }
}

/// Adds a label to the issue established when the action was filed.
struct LabelIssue;

#[async_trait]
impl KindCall for LabelIssue {
    async fn make(&self, call: &CallFor<'_>) -> Result<Read<Landed>, TrackerError> {
        let ActionPayload::AddIssueLabel(label) = &call.action.payload else {
            return Err(foreign());
        };
        call.item()?;
        let issue = call.issue()?;
        if issue.repo != label.target.repo || issue.number != label.target.number {
            return Err(TrackerError::Refused {
                reason: "the item no longer names the issue this label was filed for".to_owned(),
            });
        }
        let Some(writer) = call.writer else {
            return Ok(read_only(Landed::NeedsToken));
        };
        let added = call
            .tracker
            .add_issue_label(writer, &issue, &label.label)
            .await?;
        Ok(Read {
            value: if added.value {
                Landed::Labeled
            } else {
                Landed::LabelPresent
            },
            allowance: added.allowance,
        })
    }
}
