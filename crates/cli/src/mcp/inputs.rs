//! What each tool takes. The structs are the tools' input schemas; the checks turn their plain
//! values into the domain types the client sends, naming the field at fault in a sentence the agent
//! can act on. Nothing here talks to the server.

use std::path::PathBuf;

use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;

use yw_client::api::{
    ClaimKind, GrantAskRequest, GrantRequest, ItemsQuery, NewItem, PageRequest, Recipients,
    WideRequest,
};
use yw_domain::escalation::EscalationReason;
use yw_domain::handle::Handle;
use yw_domain::ids::{GrantId, ItemId, MessageId, ThreadId};
use yw_domain::item::{ExternalRef, ItemKey, ItemStatus, Priority, Severity, SimilarAnswer, Title};
use yw_domain::label::LabelFilter;
use yw_domain::message::{Body, Importance, Subject};
use yw_domain::radar::BranchName;
use yw_domain::report::{FeedbackReason, RefusalId};
use yw_domain::review::PrRef;
use yw_domain::slot::{Purpose, SlotName};
use yw_domain::wide::WideReason;
use yw_domain::worktree::{AgentKey, WorktreeName};

use crate::commands::feedback::FeedbackOn;
use crate::commands::work::branch::NamedBranch;
use crate::failure::{Failure, sentence};

mod code;
pub mod kb;
mod notify;
mod tracker;
mod work_items;

pub use code::{CodeQuestion, ExploreInput, ImpactInput};
pub use notify::{NotifyInput, NotifyRequest};
pub use tracker::{TrackerInput, TrackerRequest, TrackerTokenInput, TrackerTokenRequest};
pub use work_items::{
    DoneInput, DropInput, EditInput, HistoryInput, HoldInput, LiftInput, LinkInput, MoveInput,
    NoteInput, PageInput, Place, QaInput, StageInput, UnlinkInput, Wait,
};

/// A work item: its local id or its reference.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ItemKeyInput {
    /// The local id, as a number.
    Id(u64),
    /// The local id as text (`12`) or the reference in the outside tracker (`gh:acme/api#42`).
    Text(String),
}

impl ItemKeyInput {
    /// The key it names.
    ///
    /// # Errors
    /// A [`Failure`] naming `field` when it is neither a local id nor a reference.
    pub fn key(&self, field: &str) -> Result<ItemKey, Failure> {
        let text = match self {
            Self::Id(id) => id.to_string(),
            Self::Text(text) => text.trim().to_owned(),
        };
        ItemKey::parse(&text).map_err(|error| {
            invalid(
                field,
                &format!(
                    "'{text}' is not a work item ({error}); name it by its local id (12) or its reference (gh:acme/api#42)"
                ),
            )
        })
    }
}

/// A state of a work item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StatusInput {
    /// Nobody holds it.
    Open,
    /// A member holds it.
    Claimed,
    /// Completed.
    Done,
    /// Given up.
    Dropped,
}

impl From<StatusInput> for ItemStatus {
    fn from(value: StatusInput) -> Self {
        match value {
            StatusInput::Open => Self::Open,
            StatusInput::Claimed => Self::Claimed,
            StatusInput::Done => Self::Done,
            StatusInput::Dropped => Self::Dropped,
        }
    }
}

/// `yw_items`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ItemsInput {
    /// Only the items in this state.
    pub status: Option<StatusInput>,
    /// Only the items at one of these stages: open, claimed, in_review, ready_for_qa, closed.
    pub stage: Option<Vec<String>>,
    /// Only the items you hold.
    pub mine: Option<bool>,
    /// Only the items this member holds, by handle.
    pub holder: Option<String>,
    /// true: only the items whose issue is published in the project's tracker; false: only the
    /// others.
    pub published: Option<bool>,
    /// Only the items that are part of this one: its local id or its reference.
    pub parent: Option<ItemKeyInput>,
    /// Only the items with one of these labels, by name; `none` for the items with no label.
    pub label: Option<Vec<String>>,
    /// How many items the page holds, 1 to 100; 20 unless given.
    pub limit: Option<usize>,
    /// The `next` cursor the page before answered; leave it out for the first page.
    pub cursor: Option<String>,
}

impl ItemsInput {
    /// The query without the item asked by `parent`, which a key names, `me` being the caller's
    /// handle.
    ///
    /// # Errors
    /// A [`Failure`] naming the field at fault.
    pub fn query(self, me: &Handle) -> Result<ItemsQuery, Failure> {
        let holder = if self.mine.unwrap_or(false) {
            Some(me.clone())
        } else {
            self.holder
                .as_deref()
                .map(|text| {
                    Handle::parse(text).map_err(|error| invalid("holder", &error.to_string()))
                })
                .transpose()?
        };
        let stage = self
            .stage
            .as_deref()
            .map(|names| work_items::stages("stage", names))
            .transpose()?
            .filter(|stages| !stages.is_empty())
            .map(|stages| {
                stages
                    .iter()
                    .map(|stage| stage.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            });
        let labels = (self.label.filter(|names| !names.is_empty()))
            .map(|names| LabelFilter::parse(&names.join(",")))
            .transpose()
            .map_err(|error| invalid("label", &error.to_string()))?;
        Ok(ItemsQuery {
            status: self.status.map(Into::into),
            stage,
            holder,
            published: self.published,
            parent: None,
            labels,
            page: PageRequest {
                limit: self.limit,
                cursor: self.cursor,
            },
        })
    }
}

/// `yw_new`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewInput {
    /// The reference in the outside tracker, `scheme:value` (`gh:acme/api#42`); leave it out for
    /// a local item.
    #[serde(rename = "ref", default)]
    pub reference: Option<String>,
    /// The title, up to 200 characters.
    pub title: String,
    /// What the item is about, in Markdown (up to 8000 characters).
    #[serde(default)]
    pub summary: Option<String>,
    /// The severity, S1 to S4.
    #[serde(default)]
    pub severity: Option<String>,
    /// The module, one the project's settings list.
    #[serde(default)]
    pub module: Option<String>,
    /// The environment, one the project's settings list.
    #[serde(default)]
    pub environment: Option<String>,
    /// The work type, one the project's settings list.
    #[serde(default)]
    pub work_type: Option<String>,
    /// The priority: 0 to 4, lower is sooner.
    #[serde(default)]
    pub priority: Option<u8>,
    /// The repository it belongs to, one the project lists: its id (`api`) or its remote's path
    /// (`acme/api`).
    #[serde(default)]
    pub repo: Option<String>,
    /// The item it is part of: its local id or its reference.
    #[serde(default)]
    pub parent: Option<ItemKeyInput>,
    /// The project's labels it has from the start, by name.
    #[serde(default)]
    pub labels: Vec<String>,
    /// Publish it in the tracker at once.
    #[serde(default)]
    pub publish: bool,
    /// How the new work relates to each open item a first call listed as similar.
    #[serde(default)]
    pub answers: Vec<SimilarAnswerInput>,
}

/// How a new item relates to one open item found similar to it.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SimilarAnswerInput {
    /// The open item: its local id or its reference.
    pub item: ItemKeyInput,
    /// `same` (nothing is created; the answer is that item), `follow_up`, `sibling`, `twin` or
    /// `differs` (other work; it is not asked about again).
    pub kind: String,
}

impl NewInput {
    /// The item to create, without the answers and the item it is part of, which keys name.
    ///
    /// # Errors
    /// A [`Failure`] naming the field at fault.
    pub fn item(&self) -> Result<NewItem, Failure> {
        let reference = self
            .reference
            .as_deref()
            .map(|text| {
                ExternalRef::parse(text.trim()).map_err(|error| {
                    invalid(
                        "ref",
                        &format!("'{text}' is not a reference ({error}); write it as scheme:value, such as gh:acme/api#42"),
                    )
                })
            })
            .transpose()?;
        let title = Title::parse(&self.title)
            .map_err(|error| invalid("title", &format!("the title is not valid ({error})")))?;
        let severity = self
            .severity
            .as_deref()
            .map(|text| {
                Severity::parse(text.trim())
                    .map_err(|error| invalid("severity", &error.to_string()))
            })
            .transpose()?;
        let priority = self
            .priority
            .map(|number| {
                Priority::new(number).map_err(|error| invalid("priority", &error.to_string()))
            })
            .transpose()?;
        Ok(NewItem {
            summary: self.summary.clone(),
            severity,
            module: self.module.clone(),
            environment: self.environment.clone(),
            work_type: self.work_type.clone(),
            priority,
            repo: self.repo.clone(),
            labels: work_items::labels("labels", &self.labels)?,
            publish: self.publish,
            ..NewItem::new(reference, title)
        })
    }

    /// The answers, each with the key of the open item it is about.
    ///
    /// # Errors
    /// A [`Failure`] naming `answers` for an item that is not a key or a kind that is not an
    /// answer.
    pub fn answers(&self) -> Result<Vec<(SimilarAnswer, ItemKey)>, Failure> {
        self.answers
            .iter()
            .map(|answer| {
                let kind = SimilarAnswer::parse(answer.kind.trim())
                    .map_err(|error| invalid("answers.kind", &error.to_string()))?;
                Ok((kind, answer.item.key("answers.item")?))
            })
            .collect()
    }
}

/// `yw_search`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchInput {
    /// The words to look for.
    pub q: String,
    /// How many items to answer, 1 to 10 (5 unless given).
    #[serde(default)]
    pub limit: Option<usize>,
}

/// `yw_claim`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClaimInput {
    /// The item: its local id or its reference.
    pub key: ItemKeyInput,
    /// The areas you will change: `repo:area`, or a name one repository declares. Leave it out to
    /// claim the item without areas.
    #[serde(default)]
    pub areas: Vec<String>,
    /// Make the claim wide, for a change that cuts across many areas: it holds none of them, and
    /// each member holding one is asked to acknowledge, which lets you edit there.
    #[serde(default)]
    pub wide: Option<WideClaimInput>,
    /// Set it when the work is debt only — refactoring, clean-up — and no feature: a feature
    /// claim that needs one of its areas takes it, once you hand it over. Applies to a new claim;
    /// a renewal keeps the kind the claim has.
    #[serde(default)]
    pub debt: bool,
    /// The branch your work is on, `[<repo>:]<branch>` (`bob/42-refunds`, `web:bob/42-refunds`):
    /// the repository by its id or its remote's path, the checkout's own when left out.
    #[serde(default)]
    pub branch: Option<String>,
}

/// `yw_narrow`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NarrowInput {
    /// The item of your claim: its local id or its reference.
    pub key: ItemKeyInput,
    /// The areas to give up, named like `yw_claim`'s areas.
    pub areas: Vec<String>,
}

/// The `wide` part of `yw_claim`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WideClaimInput {
    /// The areas the change touches, named like `areas`.
    pub areas: Vec<String>,
    /// Why the change is made, in one or two sentences the holders read: up to 300 characters.
    pub reason: String,
}

impl ClaimInput {
    /// The branch the claim names, when it names one.
    ///
    /// # Errors
    /// A [`Failure`] naming `branch` when a side of it is empty or it is no branch git accepts.
    pub fn branch(&self) -> Result<Option<NamedBranch>, Failure> {
        self.branch
            .as_deref()
            .map(|text| NamedBranch::parse(text).map_err(|problem| invalid("branch", &problem)))
            .transpose()
    }

    /// The kind of a new claim, as the client sends it: debt work, or the server's default.
    pub fn kind(&self) -> Option<ClaimKind> {
        self.debt.then_some(ClaimKind::Debt)
    }

    /// The wide part of the claim as the client sends it.
    ///
    /// # Errors
    /// A [`Failure`] when the reason is empty, too long or has control characters.
    pub fn wide(&self) -> Result<Option<WideRequest>, Failure> {
        self.wide
            .as_ref()
            .map(|wide| {
                WideReason::parse(&wide.reason).map_err(|error| {
                    invalid("wide.reason", &format!("the reason is not valid ({error})"))
                })?;
                Ok(WideRequest {
                    areas: wide.areas.clone(),
                    reason: wide.reason.clone(),
                })
            })
            .transpose()
    }
}

/// `yw_takeover`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TakeoverInput {
    /// The item whose stale claim you take over: its local id or its reference.
    pub key: ItemKeyInput,
    /// Why you take it over; the member who held it is sent this. Leave it out, with a yw server
    /// from 0.1.11 on, and yw tells them how long their claim showed no sign of work.
    #[serde(default)]
    pub reason: Option<String>,
    /// The areas you will change, as for `yw_claim`.
    #[serde(default)]
    pub areas: Vec<String>,
    /// The kind of the new claim: `feature` or `debt`. Leave it out to keep the kind the stale
    /// claim had.
    #[serde(default)]
    pub kind: Option<KindInput>,
}

/// The kind a claim is made as.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum KindInput {
    /// A feature.
    Feature,
    /// Debt work.
    Debt,
}

impl TakeoverInput {
    /// The kind of the new claim, as the client sends it.
    pub fn kind(&self) -> Option<ClaimKind> {
        self.kind.map(|kind| match kind {
            KindInput::Feature => ClaimKind::Feature,
            KindInput::Debt => ClaimKind::Debt,
        })
    }

    /// The reason, as the message the previous holder receives; none when it is left out, empty
    /// or only whitespace.
    ///
    /// # Errors
    /// A [`Failure`] when it is not a valid message.
    pub fn reason(&self) -> Result<Option<Body>, Failure> {
        self.reason
            .as_deref()
            .filter(|text| !text.trim().is_empty())
            .map(|text| body("reason", text))
            .transpose()
    }
}

/// `yw_review`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewInput {
    /// The item of your claim: its local id or its reference.
    pub key: ItemKeyInput,
    /// The pull request, `<owner>/<repo>#<number>` (`acme/api#12`).
    pub pr: String,
    /// Whether more pull requests of the item follow this one, so that its merge returns the
    /// claim to you rather than completing it.
    #[serde(default)]
    pub more: bool,
    /// Remove this pull request from your claim instead, when you recorded it by mistake; with
    /// none left, the claim is worked on again. Your other claims that record it keep it.
    #[serde(default)]
    pub drop: bool,
    /// The pull request's head branch (`bob/42-refunds`), which becomes your claim's branch in
    /// its repository. Without it, the claim takes the head another claim of yours learned from
    /// the pull request, or else the one yw read from the tracker while the pull request is open,
    /// if any.
    #[serde(default)]
    pub head: Option<String>,
}

impl ReviewInput {
    /// The pull request.
    ///
    /// # Errors
    /// A [`Failure`] when it is not `<owner>/<repo>#<number>`.
    pub fn pr(&self) -> Result<PrRef, Failure> {
        PrRef::parse(&self.pr)
            .map_err(|error| invalid("pr", &format!("the pull request is not valid ({error})")))
    }

    /// The pull request's head branch, when it is given; a branch or its full ref
    /// (`refs/heads/bob/42-refunds`).
    ///
    /// # Errors
    /// A [`Failure`] naming `head` when it is no branch git accepts, or comes with `drop`.
    pub fn head(&self) -> Result<Option<BranchName>, Failure> {
        let Some(text) = self.head.as_deref() else {
            return Ok(None);
        };
        if self.drop {
            return Err(invalid(
                "head",
                "a pull request removed from your claim records no head; leave head out with drop",
            ));
        }
        BranchName::parse_ref(text.trim())
            .map(Some)
            .map_err(|error| invalid("head", &format!("the head is not valid ({error})")))
    }
}

/// `yw_release`, `yw_item` and `yw_publish`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeyInput {
    /// The item: its local id or its reference.
    pub key: ItemKeyInput,
}

/// `yw_check`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckInput {
    /// The files you are about to change, relative to the working directory or absolute.
    pub paths: Vec<String>,
}

impl CheckInput {
    /// The paths as file-system paths.
    ///
    /// # Errors
    /// A [`Failure`] when there are none, or one is empty.
    pub fn paths(&self) -> Result<Vec<PathBuf>, Failure> {
        if self.paths.is_empty() {
            return Err(invalid("paths", "name at least one path"));
        }
        if self.paths.iter().any(|path| path.trim().is_empty()) {
            return Err(invalid("paths", "a path is empty"));
        }
        Ok(self.paths.iter().map(PathBuf::from).collect())
    }
}

/// `yw_grant`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GrantInput {
    /// The work item the grantee edits for: its local id or its reference.
    pub key: ItemKeyInput,
    /// The area you hold in which they may edit.
    pub area: String,
    /// The handle of the member who may edit.
    pub to: String,
}

impl GrantInput {
    /// The grant, for the item `key` resolved to.
    ///
    /// # Errors
    /// A [`Failure`] when the handle is not valid.
    pub fn request(&self, item: ItemId) -> Result<GrantRequest, Failure> {
        Ok(GrantRequest {
            item,
            area: self.area.clone(),
            to: handle("to", &self.to)?,
        })
    }
}

/// `yw_revoke_grant`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevokeGrantInput {
    /// The id of the grant to revoke.
    pub grant: u64,
}

impl RevokeGrantInput {
    /// The grant it names.
    ///
    /// # Errors
    /// A [`Failure`] when the id is zero.
    pub fn id(&self) -> Result<GrantId, Failure> {
        if self.grant == 0 {
            return Err(invalid(
                "grant",
                "grant ids are whole numbers starting at 1",
            ));
        }
        Ok(GrantId(self.grant))
    }
}

/// `yw_ask_grant`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AskGrantInput {
    /// Your work item, the one that needs the edit: its local id or its reference.
    pub key: ItemKeyInput,
    /// The area you need to edit in: repo:area, or its name when one repository declares it.
    pub area: String,
}

impl AskGrantInput {
    /// The request, for the item `key` resolved to.
    pub fn request(&self, item: ItemId) -> GrantAskRequest {
        GrantAskRequest {
            item,
            area: self.area.clone(),
        }
    }
}

/// How much a message asks for its recipients' attention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ImportanceInput {
    /// An ordinary message: read when convenient.
    Normal,
    /// Read soon.
    High,
    /// Read now.
    Urgent,
}

impl From<ImportanceInput> for Importance {
    fn from(value: ImportanceInput) -> Self {
        match value {
            ImportanceInput::Normal => Self::Normal,
            ImportanceInput::High => Self::High,
            ImportanceInput::Urgent => Self::Urgent,
        }
    }
}

/// `yw_send`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SendInput {
    /// The handles of the members to start a conversation with; or use `project`.
    pub to: Option<Vec<String>>,
    /// Start the conversation with every person in the project.
    pub project: Option<bool>,
    /// The subject of a new conversation.
    pub subject: Option<String>,
    /// The message.
    pub body: String,
    /// The work item a new conversation is about: its local id or its reference.
    pub item: Option<ItemKeyInput>,
    /// The id of an existing conversation to reply to; then give only this, the body and, if
    /// needed, importance and ack_required.
    pub thread: Option<u64>,
    /// How much the message asks for its recipients' attention: normal (the default), high or
    /// urgent.
    pub importance: Option<ImportanceInput>,
    /// Ask each recipient to acknowledge the message; false by default.
    pub ack_required: Option<bool>,
}

/// What a `yw_send` does.
#[derive(Debug)]
pub enum Sending {
    /// A reply in an existing conversation.
    Reply {
        /// The conversation.
        thread: ThreadId,
        /// The message.
        body: Body,
        /// How much it asks for its recipients' attention.
        importance: Importance,
        /// Whether each recipient is asked to acknowledge it.
        ack_required: bool,
    },
    /// A new conversation.
    Start {
        /// Whom it goes to.
        to: Recipients,
        /// Its subject.
        subject: Subject,
        /// The work item it is about.
        item: Option<ItemKey>,
        /// The first message.
        body: Body,
        /// How much the first message asks for its recipients' attention.
        importance: Importance,
        /// Whether each recipient is asked to acknowledge the first message.
        ack_required: bool,
    },
}

impl SendInput {
    /// The conversation a reply is in, when the input names a valid one.
    pub fn reply_thread(&self) -> Option<ThreadId> {
        self.thread
            .and_then(|thread| thread_id("thread", thread).ok())
    }

    /// Decides what the input asks for.
    ///
    /// # Errors
    /// A [`Failure`] when the input mixes a reply with a new conversation, names no recipient or
    /// both kinds, or has a value that is not valid.
    pub fn sending(&self) -> Result<Sending, Failure> {
        let body = body("body", &self.body)?;
        let importance = self.importance.map_or(Importance::Normal, Importance::from);
        let ack_required = self.ack_required.unwrap_or(false);
        let project = self.project.unwrap_or(false);
        if let Some(thread) = self.thread {
            if self.to.is_some() || project || self.subject.is_some() || self.item.is_some() {
                return Err(invalid(
                    "thread",
                    "a reply takes only the thread, the body, importance and ack_required; leave out to, project, subject and item, or leave out thread to start a new conversation",
                ));
            }
            return Ok(Sending::Reply {
                thread: thread_id("thread", thread)?,
                body,
                importance,
                ack_required,
            });
        }
        let to = match (&self.to, project) {
            (Some(handles), false) if !handles.is_empty() => Recipients::Members(
                handles
                    .iter()
                    .map(|text| handle("to", text))
                    .collect::<Result<_, _>>()?,
            ),
            (None, true) => Recipients::Project,
            (Some(_), true) => {
                return Err(invalid(
                    "to",
                    "give the members in to, or set project, but not both",
                ));
            }
            _ => {
                return Err(invalid(
                    "to",
                    "say who it goes to: the handles in to, or project",
                ));
            }
        };
        let Some(subject) = &self.subject else {
            return Err(invalid("subject", "a new conversation needs a subject"));
        };
        let subject = Subject::parse(subject)
            .map_err(|error| invalid("subject", &format!("the subject is not valid ({error})")))?;
        let item = self.item.as_ref().map(|key| key.key("item")).transpose()?;
        Ok(Sending::Start {
            to,
            subject,
            item,
            body,
            importance,
            ack_required,
        })
    }
}

/// `yw_inbox`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InboxInput {
    /// Only the conversations with messages you have not read.
    pub unread: Option<bool>,
    /// List, under unacked, the messages that ask you for an acknowledgement you have not given.
    pub unacked: Option<bool>,
}

/// `yw_ack`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AckInput {
    /// The id of the message to acknowledge.
    pub message: u64,
}

impl AckInput {
    /// The message it names.
    ///
    /// # Errors
    /// A [`Failure`] when the id is zero.
    pub fn id(&self) -> Result<MessageId, Failure> {
        if self.message == 0 {
            return Err(invalid(
                "message",
                "message ids are whole numbers starting at 1",
            ));
        }
        Ok(MessageId(self.message))
    }
}

/// `yw_feedback`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FeedbackInput {
    /// `false_refusal` for a refusal of yw that was wrong, `conflict` for a rebase conflict you
    /// resolved by hand.
    pub kind: String,
    /// For `false_refusal`: the refusal's id, as its reason ends with it (`r-7f3a`).
    pub refusal: Option<String>,
    /// For `conflict`: the file, relative to the working directory or absolute. Only the area it
    /// lies in is kept.
    pub path: Option<String>,
    /// Why, one line of at most 280 characters. It is kept as written for 90 days and read by your
    /// member and the project's admins: never quote a path, a command line, a credential or a
    /// customer's data in it.
    pub reason: String,
}

impl FeedbackInput {
    /// What it is about.
    ///
    /// # Errors
    /// A [`Failure`] for an unknown kind, or a missing or invalid field of it.
    pub fn on(&self) -> Result<FeedbackOn, Failure> {
        match self.kind.trim() {
            "false_refusal" => {
                let text = self
                    .refusal
                    .as_deref()
                    .ok_or_else(|| invalid("refusal", "name the refusal, such as r-7f3a"))?;
                RefusalId::parse(text)
                    .map(FeedbackOn::FalseRefusal)
                    .map_err(|error| invalid("refusal", &error.to_string()))
            }
            "conflict" => match self.path.as_deref().map(str::trim) {
                Some(path) if !path.is_empty() => Ok(FeedbackOn::Conflict(PathBuf::from(path))),
                _ => Err(invalid("path", "name the file that conflicted")),
            },
            _ => Err(invalid(
                "kind",
                "a kind of feedback is false_refusal or conflict",
            )),
        }
    }

    /// The reason.
    ///
    /// # Errors
    /// A [`Failure`] when it is empty or longer than a reason may be.
    pub fn reason(&self) -> Result<FeedbackReason, Failure> {
        FeedbackReason::parse(&self.reason)
            .map_err(|error| invalid("reason", &format!("the reason is not valid ({error})")))
    }
}

/// `yw_escalate`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EscalateInput {
    /// The work item the dispute is about: its local id or its reference.
    pub item: Option<ItemKeyInput>,
    /// The slot instead (`deploy:prod`).
    pub slot: Option<String>,
    /// The conversation instead, by its id: one whose message asked for an acknowledgement that
    /// did not come.
    pub thread: Option<u64>,
    /// Why, for the arbiters: what each side wants and what has been tried. Never a credential or
    /// a customer's data.
    pub reason: String,
}

/// What `yw_escalate` is about, once read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EscalationTarget {
    /// A work item, still to resolve.
    Item(ItemKey),
    /// A slot.
    Slot(SlotName),
    /// A conversation.
    Thread(ThreadId),
}

impl EscalateInput {
    /// The one subject it names.
    ///
    /// # Errors
    /// A [`Failure`] when it names none or more than one, or one that is not valid.
    pub fn target(&self) -> Result<EscalationTarget, Failure> {
        match (&self.item, &self.slot, self.thread) {
            (Some(item), None, None) => Ok(EscalationTarget::Item(item.key("item")?)),
            (None, Some(slot), None) => SlotName::parse(slot.trim())
                .map(EscalationTarget::Slot)
                .map_err(|error| invalid("slot", &format!("'{slot}' is not a slot ({error})"))),
            (None, None, Some(thread)) if thread > 0 => {
                Ok(EscalationTarget::Thread(ThreadId(thread)))
            }
            (None, None, Some(_)) => Err(invalid(
                "thread",
                "conversation ids are whole numbers starting at 1",
            )),
            _ => Err(invalid("item", "name exactly one of item, slot and thread")),
        }
    }

    /// The reason, as the arbiters read it.
    ///
    /// # Errors
    /// A [`Failure`] when it is empty or longer than a reason may be.
    pub fn reason(&self) -> Result<EscalationReason, Failure> {
        EscalationReason::parse(&self.reason)
            .map_err(|error| invalid("reason", &format!("the reason is not valid ({error})")))
    }
}

/// `yw_read`: exactly one of a conversation, everything yw wrote, or everything about a work
/// item.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadInput {
    /// The id of the one conversation to mark read.
    pub thread: Option<u64>,
    /// true to mark read every message yw wrote to you, in every conversation, instead.
    #[serde(alias = "dibs")]
    pub yw: Option<bool>,
    /// The work item whose conversations to mark read, instead: its local id or its reference.
    pub item: Option<ItemKeyInput>,
}

/// What a `yw_read` marks read, once read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reading {
    /// One conversation.
    Thread(ThreadId),
    /// Every message yw wrote.
    FromDibs,
    /// Every conversation about a work item, still to resolve.
    Item(ItemKey),
}

impl ReadInput {
    /// The conversation it names, when it names a valid one.
    pub fn thread_id(&self) -> Option<ThreadId> {
        self.thread
            .and_then(|thread| thread_id("thread", thread).ok())
    }

    /// The one choice it names.
    ///
    /// # Errors
    /// A [`Failure`] when it names none or more than one, or one that is not valid.
    pub fn reading(&self) -> Result<Reading, Failure> {
        let yw = self.yw.unwrap_or(false);
        match (self.thread, yw, &self.item) {
            (Some(thread), false, None) => thread_id("thread", thread).map(Reading::Thread),
            (None, true, None) => Ok(Reading::FromDibs),
            (None, false, Some(item)) => item.key("item").map(Reading::Item),
            _ => Err(invalid(
                "thread",
                "name exactly one of thread (one conversation), yw: true (every message yw wrote) and item (every conversation about a work item)",
            )),
        }
    }
}

/// `yw_thread`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ThreadInput {
    /// The conversation's id.
    pub thread: u64,
}

impl ThreadInput {
    /// The conversation it names.
    ///
    /// # Errors
    /// A [`Failure`] when the id is zero.
    pub fn id(&self) -> Result<ThreadId, Failure> {
        thread_id("thread", self.thread)
    }
}

fn thread_id(field: &str, number: u64) -> Result<ThreadId, Failure> {
    if number == 0 {
        return Err(invalid(
            field,
            "conversation ids are whole numbers starting at 1",
        ));
    }
    Ok(ThreadId(number))
}

/// `yw_slot_take`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SlotTakeInput {
    /// The slot (`deploy:prod`).
    pub slot: String,
    /// Why you take it, as every member reads it; never a credential, a host or a customer's data.
    pub purpose: String,
    /// The work item it is for: its local id or its reference.
    pub item: Option<ItemKeyInput>,
    /// When the slot is held, wait up to this many seconds (at most 540) for it to be offered to
    /// you.
    pub wait_seconds: Option<u64>,
}

/// The longest wait a take may ask for, in seconds.
pub const MAX_WAIT_SECONDS: u64 = 540;

impl SlotTakeInput {
    /// The slot named.
    ///
    /// # Errors
    /// A [`Failure`] when it is no slot name.
    pub fn slot(&self) -> Result<SlotName, Failure> {
        slot_name("slot", &self.slot)
    }

    /// The purpose.
    ///
    /// # Errors
    /// A [`Failure`] when it is empty or too long.
    pub fn purpose(&self) -> Result<Purpose, Failure> {
        Purpose::parse(&self.purpose).map_err(|error| invalid("purpose", &error.to_string()))
    }

    /// The wait asked for.
    ///
    /// # Errors
    /// A [`Failure`] for a wait longer than [`MAX_WAIT_SECONDS`].
    pub fn wait(&self) -> Result<Option<std::time::Duration>, Failure> {
        match self.wait_seconds {
            Some(seconds) if seconds > MAX_WAIT_SECONDS => Err(invalid(
                "wait_seconds",
                "wait at most 540 seconds, under the time a tool call may take",
            )),
            Some(0) | None => Ok(None),
            Some(seconds) => Ok(Some(std::time::Duration::from_secs(seconds))),
        }
    }
}

/// `yw_slot_release` and `yw_slot_leave`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SlotInput {
    /// The slot (`deploy:prod`).
    pub slot: String,
}

impl SlotInput {
    /// The slot named.
    ///
    /// # Errors
    /// A [`Failure`] when it is no slot name.
    pub fn slot(&self) -> Result<SlotName, Failure> {
        slot_name("slot", &self.slot)
    }
}

/// `yw_worktree_take`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorktreeTakeInput {
    /// Why you take it, as every member reads it under Worktrees held on the pages; never a
    /// credential, a host or a customer's data.
    pub purpose: String,
    /// The work item it is for: its local id or its reference.
    pub item: Option<ItemKeyInput>,
    /// When every worktree is held, wait up to this many seconds (at most 840) for one to be
    /// released.
    pub wait_seconds: Option<u64>,
}

/// The longest wait a worktree take may ask for, in seconds.
pub const MAX_WORKTREE_WAIT_SECONDS: u64 = crate::cli::MAX_WORKTREE_WAIT.as_secs();

impl WorktreeTakeInput {
    /// The purpose.
    ///
    /// # Errors
    /// A [`Failure`] when it is empty or too long.
    pub fn purpose(&self) -> Result<Purpose, Failure> {
        Purpose::parse(&self.purpose).map_err(|error| invalid("purpose", &error.to_string()))
    }

    /// The wait asked for; zero when none was.
    ///
    /// # Errors
    /// A [`Failure`] for a wait longer than [`MAX_WORKTREE_WAIT_SECONDS`].
    pub fn wait(&self) -> Result<std::time::Duration, Failure> {
        match self.wait_seconds {
            Some(seconds) if seconds > MAX_WORKTREE_WAIT_SECONDS => Err(invalid(
                "wait_seconds",
                "wait at most 840 seconds, the longest one take waits",
            )),
            Some(seconds) => Ok(std::time::Duration::from_secs(seconds)),
            None => Ok(std::time::Duration::ZERO),
        }
    }
}

/// `yw_worktree_release`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorktreeReleaseInput {
    /// The worktree to release (`worktree2`), whichever of your agents holds it.
    pub name: Option<String>,
    /// The agent key the take answered: releases the worktree that agent holds.
    pub agent: Option<String>,
}

/// Which hold a release ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Releasing {
    /// The hold of this worktree.
    Worktree(WorktreeName),
    /// The hold of this agent of the tool server's session.
    Agent(AgentKey),
}

impl WorktreeReleaseInput {
    /// What it releases.
    ///
    /// # Errors
    /// A [`Failure`] unless exactly one of `name` and `agent` is given and valid.
    pub fn releasing(&self) -> Result<Releasing, Failure> {
        match (&self.name, &self.agent) {
            (Some(name), None) => WorktreeName::parse(name.trim())
                .map(Releasing::Worktree)
                .map_err(|error| invalid("name", &format!("'{name}': {error}"))),
            (None, Some(agent)) => AgentKey::parse(agent.trim())
                .map(Releasing::Agent)
                .map_err(|error| invalid("agent", &format!("'{agent}': {error}"))),
            _ => Err(invalid("name", "give exactly one of name and agent")),
        }
    }
}

fn slot_name(field: &str, text: &str) -> Result<SlotName, Failure> {
    SlotName::parse(text.trim()).map_err(|error| invalid(field, &format!("'{text}': {error}")))
}

fn body(field: &str, text: &str) -> Result<Body, Failure> {
    Body::parse(text).map_err(|error| invalid(field, &format!("the text is not valid ({error})")))
}

fn handle(field: &str, text: &str) -> Result<Handle, Failure> {
    Handle::parse(text.trim()).map_err(|_| {
        invalid(
            field,
            &format!(
                "'{text}' is not a member handle; handles are lowercase letters, digits and hyphens"
            ),
        )
    })
}

/// The failure of an input value: the field at fault and what is wrong with it.
pub(super) fn invalid(field: &str, problem: &str) -> Failure {
    Failure::config("invalid_input", sentence(&format!("`{field}`: {problem}")))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn parse<T: serde::de::DeserializeOwned>(value: serde_json::Value) -> T {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_key_is_a_number_a_numeric_text_or_a_reference() {
        let key = |value| parse::<KeyInput>(json!({"key": value})).key.key("key");
        assert_eq!(key(json!(12)).unwrap().to_string(), "12");
        assert_eq!(key(json!("12")).unwrap().to_string(), "12");
        assert_eq!(
            key(json!(" gh:acme/api#42 ")).unwrap().to_string(),
            "gh:acme/api#42"
        );
        let bad = key(json!("not a key")).unwrap_err();
        assert!(
            bad.message
                .starts_with("`key`: 'not a key' is not a work item")
        );
        assert!(bad.message.ends_with('.'));
    }

    #[test]
    fn an_unknown_field_is_refused_rather_than_ignored() {
        let misspelt = serde_json::from_value::<ClaimInput>(json!({"key": 1, "area": ["billing"]}));
        assert!(misspelt.is_err());
        assert!(serde_json::from_value::<ClaimInput>(json!({"areas": []})).is_err());
        assert_eq!(
            parse::<ClaimInput>(json!({"key": 4, "debt": true})).kind(),
            Some(ClaimKind::Debt)
        );
        assert_eq!(parse::<ClaimInput>(json!({"key": 4})).kind(), None);
        assert!(
            serde_json::from_value::<NarrowInput>(json!({"key": 4})).is_err(),
            "a narrowing names the areas it gives up"
        );
        assert!(
            serde_json::from_value::<NarrowInput>(json!({"key": 4, "areas": ["billing"]})).is_ok()
        );
    }

    #[test]
    fn a_wide_claim_needs_a_reason_the_holders_can_read() {
        let wide = parse::<ClaimInput>(
            json!({"key": 4, "wide": {"areas": ["billing", "search"], "reason": "Rename money"}}),
        );
        let request = wide.wide().unwrap().unwrap();
        assert_eq!(request.areas, ["billing", "search"]);
        assert_eq!(request.reason, "Rename money");
        let blank =
            parse::<ClaimInput>(json!({"key": 4, "wide": {"areas": ["billing"], "reason": " "}}));
        assert!(blank.wide().is_err());
        assert!(
            parse::<ClaimInput>(json!({"key": 4}))
                .wide()
                .unwrap()
                .is_none()
        );
        assert!(
            serde_json::from_value::<ClaimInput>(json!({"key": 4, "wide": {"areas": []}})).is_err()
        );
    }

    #[test]
    fn a_claim_without_areas_is_a_claim_of_none() {
        assert!(
            parse::<ClaimInput>(json!({"key": "gh:acme/api#1"}))
                .areas
                .is_empty()
        );
    }

    #[test]
    fn a_claims_branch_is_read_in_the_command_lines_form_and_named_when_it_is_wrong() {
        let branch = |value| parse::<ClaimInput>(json!({"key": 1, "branch": value})).branch();
        assert_eq!(
            parse::<ClaimInput>(json!({"key": 1})).branch().unwrap(),
            None
        );
        assert_eq!(
            branch("web:bob/42-refunds").unwrap(),
            NamedBranch::parse("web:bob/42-refunds").ok()
        );
        let empty = branch(":bob/42-refunds").unwrap_err();
        assert!(empty.message.contains("`branch`"), "{}", empty.message);
    }

    #[test]
    fn a_reviews_head_is_a_branch_or_its_ref_and_never_comes_with_a_removal() {
        let review = |extra: serde_json::Value| {
            let mut input = json!({"key": 1, "pr": "acme/api#12"});
            if let (Some(input), Some(extra)) = (input.as_object_mut(), extra.as_object()) {
                input.extend(extra.clone());
            }
            parse::<ReviewInput>(input).head()
        };
        assert_eq!(review(json!({})).unwrap(), None);
        assert_eq!(
            review(json!({"head": "refs/heads/bob/42-refunds"}))
                .unwrap()
                .as_ref()
                .map(BranchName::as_str),
            Some("bob/42-refunds")
        );
        let malformed = review(json!({"head": "bob 42"})).unwrap_err();
        assert!(
            malformed.message.contains("`head`"),
            "{}",
            malformed.message
        );
        let dropped = review(json!({"head": "bob/42", "drop": true})).unwrap_err();
        assert!(dropped.message.contains("`head`"), "{}", dropped.message);
    }

    #[test]
    fn items_filter_by_state_stages_and_the_caller() {
        let me: Handle = "alice".parse().unwrap();
        let query = |input| parse::<ItemsInput>(input).query(&me);
        let all = query(json!({})).unwrap();
        assert_eq!((all.status, all.holder, all.stage), (None, None, None));
        let mine = query(json!({"status": "claimed", "mine": true})).unwrap();
        assert_eq!(mine.status, Some(ItemStatus::Claimed));
        assert_eq!(mine.holder, Some(me.clone()));
        let not_mine = query(json!({"mine": false})).unwrap();
        assert_eq!(not_mine.holder, None);
        assert!(serde_json::from_value::<ItemsInput>(json!({"status": "finished"})).is_err());
        let staged = query(json!({"stage": ["open", "ready_for_qa"]})).unwrap();
        assert_eq!(staged.stage.as_deref(), Some("open,ready_for_qa"));
        let waiting = query(json!({"stage": ["waiting"]})).unwrap_err();
        assert!(waiting.message.contains("`stage`"), "{}", waiting.message);
    }

    #[test]
    fn a_new_item_needs_a_title_and_a_reference_it_names_is_checked() {
        let item = parse::<NewInput>(json!({"ref": "gh:acme/api#7", "title": " Fix rounding "}))
            .item()
            .unwrap();
        assert_eq!(item.external_ref.unwrap().to_string(), "gh:acme/api#7");
        assert_eq!(item.title.to_string(), "Fix rounding");
        let local = parse::<NewInput>(json!({"title": "Fix rounding"}))
            .item()
            .unwrap();
        assert_eq!(local.external_ref, None);
        let bad_ref = parse::<NewInput>(json!({"ref": "nonsense", "title": "x"}))
            .item()
            .unwrap_err();
        assert!(
            bad_ref
                .message
                .starts_with("`ref`: 'nonsense' is not a reference")
        );
        let bad_title = parse::<NewInput>(json!({"ref": "gh:acme/api#7", "title": "  "}))
            .item()
            .unwrap_err();
        assert!(
            bad_title
                .message
                .starts_with("`title`: the title is not valid")
        );
    }

    #[test]
    fn a_takeover_reason_is_optional_and_a_blank_one_is_none() {
        for input in [json!({"key": 3}), json!({"key": 3, "reason": "  "})] {
            assert_eq!(parse::<TakeoverInput>(input).reason().unwrap(), None);
        }
        let input = parse::<TakeoverInput>(json!({"key": 3, "reason": "a\u{0}b"}));
        assert!(
            input
                .reason()
                .unwrap_err()
                .message
                .starts_with("`reason`: ")
        );
        let input = parse::<TakeoverInput>(json!({"key": 3, "reason": "You went quiet."}));
        assert_eq!(
            input.reason().unwrap().map(|reason| reason.to_string()),
            Some("You went quiet.".to_owned())
        );
    }

    #[test]
    fn a_check_needs_paths() {
        assert!(parse::<CheckInput>(json!({"paths": []})).paths().is_err());
        assert!(
            parse::<CheckInput>(json!({"paths": [" "]}))
                .paths()
                .is_err()
        );
        let paths = parse::<CheckInput>(json!({"paths": ["src/a.rs", "/abs/b.rs"]}))
            .paths()
            .unwrap();
        assert_eq!(
            paths,
            [PathBuf::from("src/a.rs"), PathBuf::from("/abs/b.rs")]
        );
    }

    #[test]
    fn a_revoked_grant_is_named_by_an_id_from_one() {
        let ok = parse::<RevokeGrantInput>(json!({"grant": 7}));
        assert_eq!(ok.id().unwrap(), GrantId(7));
        let zero = parse::<RevokeGrantInput>(json!({"grant": 0}));
        assert!(zero.id().unwrap_err().message.starts_with("`grant`: "));
        assert!(
            serde_json::from_value::<RevokeGrantInput>(json!({"grant": 7, "why": "x"})).is_err()
        );
    }

    #[test]
    fn a_grant_goes_to_a_valid_handle() {
        let item = ItemId(3);
        let ok = parse::<GrantInput>(json!({"key": 3, "area": "api:billing", "to": "bob"}))
            .request(item)
            .unwrap();
        assert_eq!((ok.area.as_str(), ok.to.as_str()), ("api:billing", "bob"));
        let bad = parse::<GrantInput>(json!({"key": 3, "area": "api:billing", "to": "Bob Smith"}))
            .request(item)
            .unwrap_err();
        assert!(
            bad.message
                .starts_with("`to`: 'Bob Smith' is not a member handle")
        );
    }

    #[test]
    fn a_message_starts_a_conversation_or_replies_to_one() {
        let sending = |value| parse::<SendInput>(value).sending();
        let started = sending(json!({
            "to": ["bob", "carol"], "subject": "Rates", "body": "hi", "item": "gh:acme/api#1"
        }))
        .unwrap();
        assert!(matches!(
            started,
            Sending::Start { to: Recipients::Members(ref handles), item: Some(_), .. }
                if handles.len() == 2
        ));
        let project = sending(json!({"project": true, "subject": "Freeze", "body": "hi"})).unwrap();
        assert!(matches!(
            project,
            Sending::Start {
                to: Recipients::Project,
                ..
            }
        ));
        let reply = sending(json!({"thread": 4, "body": "thanks"})).unwrap();
        assert!(matches!(
            reply,
            Sending::Reply {
                thread: ThreadId(4),
                importance: Importance::Normal,
                ack_required: false,
                ..
            }
        ));
        let urgent = sending(json!({
            "thread": 4, "body": "stop", "importance": "urgent", "ack_required": true
        }))
        .unwrap();
        assert!(matches!(
            urgent,
            Sending::Reply {
                importance: Importance::Urgent,
                ack_required: true,
                ..
            }
        ));
        let asked = sending(json!({
            "to": ["bob"], "subject": "Freeze", "body": "hi", "importance": "high", "ack_required": true
        }))
        .unwrap();
        assert!(matches!(
            asked,
            Sending::Start {
                importance: Importance::High,
                ack_required: true,
                ..
            }
        ));
        assert!(
            serde_json::from_value::<SendInput>(json!({"body": "b", "importance": "loud"}))
                .is_err()
        );
    }

    #[test]
    fn only_a_reply_in_a_valid_conversation_names_the_one_it_is_in() {
        let thread = |value| parse::<SendInput>(value).reply_thread();
        assert_eq!(
            thread(json!({"thread": 4, "body": "thanks"})),
            Some(ThreadId(4))
        );
        assert_eq!(thread(json!({"thread": 0, "body": "thanks"})), None);
        assert_eq!(
            thread(json!({"to": ["bob"], "subject": "Rates", "body": "hi"})),
            None
        );
    }

    #[test]
    fn a_message_that_is_neither_one_thing_nor_the_other_says_what_to_change() {
        let refused = |value| parse::<SendInput>(value).sending().unwrap_err().message;
        assert!(
            refused(json!({"subject": "s", "body": "b"})).starts_with("`to`: say who it goes to")
        );
        assert!(
            refused(json!({"to": [], "subject": "s", "body": "b"})).starts_with("`to`: say who")
        );
        assert!(
            refused(json!({"to": ["bob"], "project": true, "subject": "s", "body": "b"}))
                .starts_with("`to`: give the members")
        );
        assert!(refused(json!({"to": ["bob"], "body": "b"})).starts_with("`subject`: "));
        assert!(
            refused(json!({"to": ["Bob"], "subject": "s", "body": "b"})).starts_with("`to`: 'Bob'")
        );
        assert!(
            refused(json!({"to": ["bob"], "subject": "s", "body": " "})).starts_with("`body`: ")
        );
        assert!(
            refused(json!({"thread": 4, "subject": "s", "body": "b"}))
                .starts_with("`thread`: a reply takes only")
        );
        assert!(refused(json!({"thread": 0, "body": "b"})).starts_with("`thread`: "));
    }

    #[test]
    fn a_message_to_ack_is_named_by_a_positive_id() {
        assert_eq!(
            parse::<AckInput>(json!({"message": 7})).id().unwrap(),
            MessageId(7)
        );
        assert!(
            parse::<AckInput>(json!({"message": 0}))
                .id()
                .unwrap_err()
                .message
                .starts_with("`message`: ")
        );
        assert!(serde_json::from_value::<AckInput>(json!({"message": 7, "x": 1})).is_err());
    }

    #[test]
    fn an_escalation_names_one_subject_and_a_reason() {
        let input = |value: serde_json::Value| parse::<EscalateInput>(value);
        assert_eq!(
            input(json!({"item": 12, "reason": "who first?"}))
                .target()
                .unwrap(),
            EscalationTarget::Item(ItemKey::parse("12").unwrap())
        );
        assert_eq!(
            input(json!({"slot": "deploy:prod", "reason": "who first?"}))
                .target()
                .unwrap(),
            EscalationTarget::Slot(SlotName::parse("deploy:prod").unwrap())
        );
        assert_eq!(
            input(json!({"thread": 4, "reason": "no answer"}))
                .target()
                .unwrap(),
            EscalationTarget::Thread(ThreadId(4))
        );
        for bad in [
            json!({"reason": "?"}),
            json!({"item": 1, "thread": 2, "reason": "?"}),
            json!({"thread": 0, "reason": "?"}),
            json!({"slot": "Not A Slot", "reason": "?"}),
        ] {
            assert_eq!(input(bad).target().unwrap_err().code, "invalid_input");
        }
        assert!(input(json!({"item": 1, "reason": " "})).reason().is_err());
        assert!(serde_json::from_value::<EscalateInput>(json!({"item": 1})).is_err());
    }

    #[test]
    fn a_read_names_exactly_one_conversation_yw_or_an_item() {
        let reading = |value| parse::<ReadInput>(value).reading();
        assert_eq!(
            reading(json!({"thread": 9})).unwrap(),
            Reading::Thread(ThreadId(9))
        );
        assert_eq!(reading(json!({"yw": true})).unwrap(), Reading::FromDibs);
        assert_eq!(
            reading(json!({"dibs": true})).unwrap(),
            Reading::FromDibs,
            "dibs is read as yw"
        );
        let schema = serde_json::to_value(schemars::schema_for!(ReadInput)).unwrap();
        let mut published: Vec<&String> =
            schema["properties"].as_object().unwrap().keys().collect();
        published.sort();
        assert_eq!(
            published,
            ["item", "thread", "yw"],
            "the older name is not published"
        );
        assert_eq!(
            reading(json!({"item": "gh:acme/widgets#42"})).unwrap(),
            Reading::Item(ItemKey::parse("gh:acme/widgets#42").unwrap())
        );
        assert_eq!(
            reading(json!({"item": 12})).unwrap(),
            Reading::Item(ItemKey::parse("12").unwrap())
        );
        for refused in [
            json!({}),
            json!({"yw": false}),
            json!({"thread": 9, "yw": true}),
            json!({"thread": 9, "item": 12}),
            json!({"yw": true, "item": 12}),
        ] {
            let failure = reading(refused.clone()).unwrap_err();
            assert_eq!(failure.code, "invalid_input", "{refused}");
            assert!(failure.message.contains("exactly one"), "{refused}");
        }
        assert!(reading(json!({"thread": 0})).is_err());
        assert!(reading(json!({"item": "not a key!"})).is_err());
        assert!(serde_json::from_value::<ReadInput>(json!({"thread": 9, "all": true})).is_err());
        assert_eq!(
            parse::<ReadInput>(json!({"thread": 9})).thread_id(),
            Some(ThreadId(9))
        );
        assert_eq!(parse::<ReadInput>(json!({"yw": true})).thread_id(), None);
    }

    #[test]
    fn a_conversation_id_is_a_positive_whole_number() {
        assert!(parse::<ThreadInput>(json!({"thread": 0})).id().is_err());
        assert_eq!(
            parse::<ThreadInput>(json!({"thread": 9})).id().unwrap(),
            ThreadId(9)
        );
        assert!(serde_json::from_value::<ThreadInput>(json!({"thread": -1})).is_err());
        assert!(serde_json::from_value::<ThreadInput>(json!({"thread": "4"})).is_err());
    }

    #[test]
    fn feedback_names_a_refusal_or_a_file_and_nothing_else() {
        let input = |value: serde_json::Value| parse::<FeedbackInput>(value);
        assert_eq!(
            input(json!({"kind": "false_refusal", "refusal": "r-7f3a", "reason": "free"}))
                .on()
                .unwrap(),
            FeedbackOn::FalseRefusal(RefusalId::parse("r-7f3a").unwrap())
        );
        assert_eq!(
            input(json!({"kind": "conflict", "path": "src/a.rs", "reason": "by hand"}))
                .on()
                .unwrap(),
            FeedbackOn::Conflict(PathBuf::from("src/a.rs"))
        );
        for value in [
            json!({"kind": "false_refusal", "reason": "x"}),
            json!({"kind": "false_refusal", "refusal": "7f3a", "reason": "x"}),
            json!({"kind": "conflict", "path": " ", "reason": "x"}),
            json!({"kind": "praise", "reason": "x"}),
        ] {
            assert!(input(value.clone()).on().is_err(), "{value}");
        }
        assert!(
            input(json!({"kind": "conflict", "path": "a", "reason": " "}))
                .reason()
                .is_err()
        );
        assert!(
            serde_json::from_value::<FeedbackInput>(
                json!({"kind": "conflict", "reason": "x", "file": "a"})
            )
            .is_err()
        );
    }

    #[test]
    fn a_worktree_take_needs_a_purpose_and_waits_at_most_the_longest_a_take_waits() {
        let take = |value: serde_json::Value| parse::<WorktreeTakeInput>(value);
        let plain = take(json!({"purpose": "review the invoice change"}));
        assert_eq!(
            plain.purpose().unwrap().as_str(),
            "review the invoice change"
        );
        assert_eq!(plain.wait().unwrap(), std::time::Duration::ZERO);
        assert_eq!(
            take(json!({"purpose": "x", "wait_seconds": 840}))
                .wait()
                .unwrap(),
            std::time::Duration::from_secs(840)
        );
        let long = take(json!({"purpose": "x", "wait_seconds": 841}))
            .wait()
            .unwrap_err();
        assert!(
            long.message.starts_with("`wait_seconds`: "),
            "{}",
            long.message
        );
        assert!(take(json!({"purpose": " "})).purpose().is_err());
        assert!(
            serde_json::from_value::<WorktreeTakeInput>(json!({"purpose": "x", "slot": "a"}))
                .is_err()
        );
        assert!(serde_json::from_value::<WorktreeTakeInput>(json!({})).is_err());
    }

    #[test]
    fn a_worktree_release_names_a_worktree_or_an_agent_and_not_both() {
        let release = |value: serde_json::Value| parse::<WorktreeReleaseInput>(value).releasing();
        assert_eq!(
            release(json!({"name": " worktree2 "})).unwrap(),
            Releasing::Worktree(WorktreeName::parse("worktree2").unwrap())
        );
        assert_eq!(
            release(json!({"agent": "cli-0123456789ab"})).unwrap(),
            Releasing::Agent(AgentKey::parse("cli-0123456789ab").unwrap())
        );
        for value in [
            json!({}),
            json!({"name": "worktree2", "agent": "cli-0123456789ab"}),
            json!({"name": "Worktree 2"}),
            json!({"agent": "has space"}),
        ] {
            let failure = release(value.clone()).unwrap_err();
            assert_eq!(failure.code, "invalid_input", "{value}");
            assert!(failure.message.ends_with('.'), "{}", failure.message);
        }
    }
}
