//! What the routes answer: the results of the use cases written as JSON. Members are named by the
//! handle the use case read beside each id, ids are numbers, times are RFC 3339 in UTC, areas are
//! `repo:area`.

use std::collections::{BTreeMap, BTreeSet};

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use time::OffsetDateTime;

use yw_app::named::{
    ItemName, NamedClaim, NamedEvent, NamedGrant, NamedItem, NamedMessage, NamedSummary,
    NamedThread, NamedToken, NamedVerdict,
};
use yw_app::records::{MemberRecord, SessionRecord};
use yw_app::use_cases::{
    Acknowledged, DeliverableMessage, ExcludedEntry, FollowedEvent, HeldItem, NamedNotReady,
    NamedOverlap, NoSessionAtWork, PendingGrantAsk, ReadyEntry, ReadyView as ReadyList,
    RecipientAck, RecipientStatus, UnackedMessage, UnreadConversations,
};
use yw_domain::area::QualifiedArea;
use yw_domain::delivery::Delivery;
use yw_domain::edit::{HeldReason, Verdict};
use yw_domain::event::EventKind;
use yw_domain::grant::GrantDecision;
use yw_domain::handle::Handle;
use yw_domain::hot_rule::{HotRuleKind, Note, Recipe};
use yw_domain::ids::{EventId, GrantId, ItemId, MemberId, MessageId, SessionId, ThreadId};
use yw_domain::item::{
    ExternalRef, FieldChange, ItemRepository, ItemState, ItemStatus, Priority, SourceId,
    SourceStatus, Title,
};
use yw_domain::member::{DisplayName, ExternalLogin, Role};
use yw_domain::message::{Body, Importance, Recipients, SessionLabel, Subject};
use yw_domain::paths::RepoPath;
use yw_domain::radar::{BranchName, BranchSourceKind, OrderRule, OverlapKind, OverlapOrder};
use yw_domain::repo::{RemoteUrl, RepoId};
use yw_domain::review::{PrRef, Review};
use yw_domain::session::{AgentLabel, HostName};

use crate::error::ApiError;

pub mod files;
pub mod items;
pub mod labels;
pub mod notify;
pub mod proposals;
pub mod slots;
pub mod tracker;
pub mod worktrees;

/// The answer to a change that leaves nothing to tell: an empty object.
#[derive(Serialize)]
pub struct Done {}

/// `value` as JSON, for an answer or for a page to hold.
///
/// # Errors
/// The internal error for a value that cannot be written.
pub fn json<T: Serialize>(value: &T) -> Result<String, ApiError> {
    serde_json::to_string(value).map_err(|error| {
        tracing::error!(error = %error, "an answer could not be written");
        ApiError::internal()
    })
}

/// A JSON answer of this status. A value that cannot be written answers the internal error.
pub fn reply<T: Serialize>(status: StatusCode, value: &T) -> Response {
    match json(value) {
        Ok(body) => (
            status,
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            )],
            body,
        )
            .into_response(),
        Err(error) => error.into_response(),
    }
}

/// A member.
#[derive(Debug, Serialize)]
pub struct MemberView {
    /// The handle.
    pub handle: Handle,
    /// The name shown.
    pub display_name: DisplayName,
    /// The login elsewhere.
    pub external_login: Option<ExternalLogin>,
    /// The role.
    pub role: Role,
}

impl MemberView {
    /// The view of a member.
    pub fn of(member: &MemberRecord) -> Self {
        Self {
            handle: member.handle.clone(),
            display_name: member.display_name.clone(),
            external_login: member.external_login.clone(),
            role: member.role,
        }
    }
}

/// A session.
#[derive(Debug, Serialize)]
pub struct SessionView {
    /// Its id.
    pub session_id: SessionId,
    /// Its machine.
    pub host: HostName,
    /// Its label.
    pub label: SessionLabel,
    /// The kind of agent it runs.
    pub agent: AgentLabel,
    /// Whether it can be woken while idle.
    pub push: bool,
    /// When it was last seen.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub last_seen: OffsetDateTime,
}

impl SessionView {
    /// The view of a session.
    pub fn of(session: SessionRecord) -> Self {
        Self {
            session_id: session.id,
            host: session.host,
            label: session.label,
            agent: session.agent,
            push: session.push,
            last_seen: session.last_seen,
        }
    }
}

/// A work item.
#[derive(Debug, Serialize)]
pub struct ItemView {
    /// Its local id.
    pub id: ItemId,
    /// Its reference in an outside tracker.
    #[serde(rename = "ref")]
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// Where it stands.
    pub status: ItemStatus,
    /// The project's repository it belongs to, when its reference names a listed one.
    pub repo: Option<RepoId>,
    /// The repository its reference names when the project does not list it.
    pub unlisted_remote: Option<RemoteUrl>,
    /// How soon it should be done: 0 to 4, lower is sooner.
    pub priority: Priority,
    /// The areas the work will probably touch.
    pub areas_hint: BTreeSet<QualifiedArea>,
    /// The outside tracker's own state of it.
    pub source_status: Option<SourceStatus>,
    /// Whether the outside tracker closed it.
    pub closed: bool,
    /// The importer's source that lists it.
    pub source: Option<SourceId>,
    /// Who created it.
    pub created_by: Handle,
    /// The tracker login its issue was opened under, when it was made from an issue someone who
    /// is no member opened; its creator is then the project's tracker reader. Left out otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tracker_author: Option<ExternalLogin>,
    /// When.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub created_at: OffsetDateTime,
}

impl ItemView {
    /// The view of an item.
    pub fn of(named: NamedItem) -> Self {
        let item = named.item;
        let (repo, unlisted_remote) = match item.repository {
            ItemRepository::Listed(repo) => (Some(repo), None),
            ItemRepository::Unlisted(remote) => (None, Some(remote)),
            ItemRepository::Unnamed => (None, None),
        };
        Self {
            id: item.id,
            external_ref: item.external_ref,
            title: item.title,
            status: item.status,
            repo,
            unlisted_remote,
            priority: item.priority,
            areas_hint: item.areas_hint,
            source_status: item.source_status,
            closed: item.closed,
            source: item.source,
            created_by: named.created_by,
            tracker_author: item.tracker_author,
            created_at: item.created_at,
        }
    }

    /// The view of an item as its aggregate holds it, with its creator's handle.
    pub fn of_state(state: ItemState, created_by: Handle) -> Self {
        let (repo, unlisted_remote) = match state.repository {
            ItemRepository::Listed(repo) => (Some(repo), None),
            ItemRepository::Unlisted(remote) => (None, Some(remote)),
            ItemRepository::Unnamed => (None, None),
        };
        Self {
            id: state.id,
            external_ref: state.external_ref,
            title: state.title,
            status: state.status,
            repo,
            unlisted_remote,
            priority: state.priority,
            areas_hint: state.areas_hint,
            source_status: state.source_status,
            closed: state.closed,
            source: state.source,
            created_by,
            tracker_author: state.tracker_author,
            created_at: state.created_at,
        }
    }
}

/// An item another answer mentions: its id, reference, title and tracker page.
#[derive(Debug, Serialize)]
pub struct ItemNameView {
    /// Its local id.
    pub id: ItemId,
    /// Its reference in an outside tracker.
    #[serde(rename = "ref")]
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// The tracker's page for it.
    pub link: Option<String>,
}

impl ItemNameView {
    /// The view of a mentioned item.
    pub fn of(name: ItemName) -> Self {
        Self {
            id: name.id,
            external_ref: name.external_ref,
            title: name.title,
            link: name.link,
        }
    }
}

/// An item of the ready list.
#[derive(Debug, Serialize)]
pub struct ReadyItemView {
    /// The item.
    pub item: ItemView,
    /// The tracker's page for it.
    pub link: Option<String>,
    /// The member whose claim on it went stale, when one did.
    pub stale_holder: Option<Handle>,
}

/// Why an open item is not ready, tagged by `reason`.
#[derive(Debug, Serialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum NotReadyView {
    /// A member's live claim holds it.
    Claimed {
        /// The holder.
        holder: Handle,
    },
    /// It is held until something happens or someone decides.
    Held {
        /// What each hold says, in the order they were set.
        holds: Vec<String>,
    },
    /// Items it waits for are neither done nor closed.
    BlockedBy {
        /// Those items.
        items: Vec<ItemNameView>,
    },
    /// An area of its hint is held by another member's live claim.
    AreaHeld {
        /// The area.
        area: QualifiedArea,
        /// The holder.
        holder: Handle,
        /// The holder's item.
        item: ItemNameView,
    },
}

impl NotReadyView {
    /// The view of a reason.
    pub fn of(reason: NamedNotReady) -> Self {
        match reason {
            NamedNotReady::Claimed { holder } => Self::Claimed { holder },
            NamedNotReady::Held { holds } => Self::Held {
                holds: holds
                    .into_iter()
                    .map(|hold| hold.text.as_str().to_owned())
                    .collect(),
            },
            NamedNotReady::BlockedBy { items } => Self::BlockedBy {
                items: items.into_iter().map(ItemNameView::of).collect(),
            },
            NamedNotReady::AreaHeld { area, holder, item } => Self::AreaHeld {
                area,
                holder,
                item: ItemNameView::of(item),
            },
        }
    }
}

/// An open item left out of the ready list.
#[derive(Debug, Serialize)]
pub struct ExcludedItemView {
    /// The item.
    pub item: ItemView,
    /// The tracker's page for it.
    pub link: Option<String>,
    /// Every reason why it is not ready.
    pub reasons: Vec<NotReadyView>,
}

/// The ready list and the open items left out of it.
#[derive(Debug, Serialize)]
pub struct ReadyView {
    /// The items the caller can pick up, soonest first.
    pub ready: Vec<ReadyItemView>,
    /// The open items that are not ready, in the same order.
    pub excluded: Vec<ExcludedItemView>,
}

impl ReadyView {
    /// The view of a ready list.
    pub fn of(list: ReadyList) -> Self {
        Self {
            ready: list
                .ready
                .into_iter()
                .map(|entry: ReadyEntry| ReadyItemView {
                    item: ItemView::of(entry.item),
                    link: entry.link,
                    stale_holder: entry.stale_holder,
                })
                .collect(),
            excluded: list
                .excluded
                .into_iter()
                .map(|entry: ExcludedEntry| ExcludedItemView {
                    item: ItemView::of(entry.item),
                    link: entry.link,
                    reasons: entry.reasons.into_iter().map(NotReadyView::of).collect(),
                })
                .collect(),
        }
    }
}

/// A claim.
#[derive(Debug, Serialize)]
pub struct ClaimView {
    /// The item held.
    pub item: ItemId,
    /// The member holding it.
    pub holder: Handle,
    /// The session that took or last renewed it.
    pub session_id: SessionId,
    /// The run that owns the claim, if it uses a managed worktree.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    /// That session's machine.
    pub host: HostName,
    /// The areas it holds: those it declared and those an edit added to it.
    pub areas: BTreeSet<QualifiedArea>,
    /// For a wide claim, the areas it names and holds none of, and why; `null` otherwise.
    pub wide: Option<WideScopeView>,
    /// When it was first claimed.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub claimed_at: OffsetDateTime,
    /// When it was last claimed again.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub renewed_at: OffsetDateTime,
    /// The last sign of life.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub last_seen: OffsetDateTime,
    /// `working` while its holder works on it, `in_review` while its work waits in pull requests.
    pub state: &'static str,
    /// While it is in review, the pull requests it recorded; `null` otherwise.
    pub review: Option<ReviewView>,
    /// The branch its work is on in each repository, by repository id.
    pub branches: BTreeMap<RepoId, BranchName>,
    /// Where each of those branches was learned from, by repository id: `pull_request`,
    /// `worktree`, `named` or `checkout`.
    pub branch_sources: BTreeMap<RepoId, BranchSourceKind>,
    /// `feature` or `debt`.
    pub kind: &'static str,
    /// The areas it waits for another member's debt claim to hand over, by area.
    pub pending: BTreeMap<QualifiedArea, PendingView>,
}

/// An area a claim waits for.
#[derive(Debug, Serialize)]
pub struct PendingView {
    /// The item of the debt claim it waits for.
    pub from: ItemId,
    /// When that claim's holder was asked to hand it over; `null` while they have not been.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    pub asked_at: Option<OffsetDateTime>,
    /// When the unanswered request went to the arbiters; `null` until it did.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    pub escalated_at: Option<OffsetDateTime>,
}

/// The review of a claim in review.
#[derive(Debug, Serialize)]
pub struct ReviewView {
    /// The pull requests it recorded, in order.
    pub prs: BTreeSet<PrRef>,
    /// Since when it is in review.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub since: OffsetDateTime,
    /// Whether more pull requests of the item follow these.
    pub more: bool,
}

impl ReviewView {
    /// The view of a review.
    pub fn of(review: &Review) -> Self {
        Self {
            prs: review.prs().clone(),
            since: review.since(),
            more: review.more(),
        }
    }
}

impl ClaimView {
    /// The view of a claim.
    pub fn of(named: NamedClaim) -> Self {
        let claim = named.claim;
        Self {
            item: claim.item,
            holder: named.holder,
            session_id: claim.session,
            run: claim.run,
            host: claim.host,
            areas: claim.areas.iter().cloned().collect(),
            wide: claim.wide.map(|scope| WideScopeView {
                areas: scope.areas().clone(),
                reason: scope.reason().as_str().to_owned(),
            }),
            claimed_at: claim.claimed_at,
            renewed_at: claim.renewed_at,
            last_seen: claim.last_seen,
            state: claim.state.code(),
            review: claim.state.review().map(ReviewView::of),
            branches: claim
                .branches
                .iter()
                .map(|(repo, recorded)| (repo.clone(), recorded.branch.clone()))
                .collect(),
            branch_sources: claim
                .branches
                .iter()
                .map(|(repo, recorded)| (repo.clone(), recorded.source.kind()))
                .collect(),
            kind: claim.kind.code(),
            pending: claim
                .pending
                .into_iter()
                .map(|(area, pending)| {
                    (
                        area,
                        PendingView {
                            from: pending.from,
                            asked_at: pending.asked_at,
                            escalated_at: pending.escalated_at,
                        },
                    )
                })
                .collect(),
        }
    }
}

/// An overlap between live claims, or a moved base under one.
#[derive(Debug, Serialize)]
pub struct OverlapView {
    /// `same_file`, `contract` or `main_moved`.
    pub kind: OverlapKind,
    /// The items it names, each with its holder.
    pub items: Vec<OverlapItemView>,
    /// The merged pull request of a moved base; `null` otherwise.
    pub pr: Option<PrRef>,
    /// The paths it is on, `repo:path`, in order.
    pub paths: BTreeSet<RepoPath>,
    /// Which of its two claims lands first: `{"first": <item id>, "because": "in_review" |
    /// "priority" | "older"}`, or `{"tied": true}` when the order rule cannot decide; `null` for a
    /// moved base and while the order is not worked out.
    pub order: Option<OverlapOrderView>,
}

/// The order of a collision between two claims.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum OverlapOrderView {
    /// The claim on `first` lands first.
    First {
        /// The item that lands first.
        first: ItemId,
        /// The step of the order rule that told the claims apart.
        because: OrderRule,
    },
    /// The order rule cannot decide.
    Tied {
        /// Always `true`.
        tied: bool,
    },
}

impl OverlapOrderView {
    /// The view of an order.
    pub fn of(order: &OverlapOrder) -> Self {
        match *order {
            OverlapOrder::First { item, because } => Self::First {
                first: item,
                because,
            },
            OverlapOrder::Tied => Self::Tied { tied: true },
        }
    }
}

/// One item an overlap names.
#[derive(Debug, Serialize)]
pub struct OverlapItemView {
    /// The item.
    #[serde(flatten)]
    pub item: ItemNameView,
    /// The holder of its claim.
    pub holder: Handle,
}

impl OverlapView {
    /// The view of an overlap.
    pub fn of(named: NamedOverlap) -> Self {
        Self {
            kind: named.overlap.kind(),
            pr: named.overlap.pr().cloned(),
            paths: named.overlap.paths().clone(),
            order: named.overlap.order().map(OverlapOrderView::of),
            items: named
                .items
                .into_iter()
                .map(|(item, holder)| OverlapItemView {
                    item: ItemNameView::of(item),
                    holder,
                })
                .collect(),
        }
    }
}

/// The scope of a wide claim.
#[derive(Debug, Serialize)]
pub struct WideScopeView {
    /// The areas it names.
    pub areas: BTreeSet<QualifiedArea>,
    /// Why.
    pub reason: String,
}

/// An item with its claim.
#[derive(Debug, Serialize)]
pub struct HeldItemView {
    /// The item.
    pub item: ItemView,
    /// Its claim.
    pub claim: ClaimView,
}

impl HeldItemView {
    /// The view of a held item.
    pub fn of(held: HeldItem) -> Self {
        Self {
            item: ItemView::of(held.item),
            claim: ClaimView::of(held.claim),
        }
    }
}

/// A grant.
#[derive(Debug, Serialize)]
pub struct GrantView {
    /// Its id.
    pub id: GrantId,
    /// The grantee's work item.
    pub item: ItemId,
    /// The area.
    pub area: QualifiedArea,
    /// The holder who granted.
    pub from: Handle,
    /// The member who may edit.
    pub to: Handle,
    /// When.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub created_at: OffsetDateTime,
    /// Who decided it: `holder`, or why yw gave it on the holder's behalf (`untouched`,
    /// `in_review`, `idle`, `waited`).
    pub decided: GrantDecision,
}

impl GrantView {
    /// The view of a grant.
    pub fn of(named: NamedGrant) -> Self {
        Self {
            id: named.record.id,
            item: named.record.grant.item,
            area: named.record.grant.area,
            from: named.from,
            to: named.to,
            created_at: named.record.created_at,
            decided: named.record.decided,
        }
    }
}

/// A member's live claim on an item.
#[derive(Debug, Serialize)]
pub struct HolderView {
    /// The member.
    pub holder: Handle,
    /// The item.
    pub item: ItemId,
    /// The item's reference, when it has one.
    pub item_ref: Option<ExternalRef>,
}

/// The verdict on one path.
#[derive(Debug, Serialize)]
pub struct PathVerdictView {
    /// The path's repository.
    pub repo: RepoId,
    /// The path inside it.
    pub path: String,
    /// The verdict.
    #[serde(flatten)]
    pub verdict: VerdictView,
}

/// A verdict, tagged by `verdict`.
#[derive(Debug, Serialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum VerdictView {
    /// The member may edit.
    Allowed,
    /// The member may edit; a hot-file rule has something to say.
    AllowedWithNote {
        /// The rule's kind.
        rule: HotRuleKind,
        /// The rule's note.
        note: Option<Note>,
        /// The command that regenerates the file, for a rule that names one.
        #[serde(skip_serializing_if = "Option::is_none")]
        recipe: Option<Recipe>,
        /// Other members' live claims that edited the same file.
        touched_by: Vec<HolderView>,
    },
    /// The path needs a live claim first.
    NeedsClaim,
    /// Another member holds the path's area.
    HeldBy {
        /// The holder.
        holder: Option<Handle>,
        /// The holder's item.
        item: ItemId,
        /// The holder's item's reference, when it has one.
        item_ref: Option<ExternalRef>,
        /// The area.
        area: QualifiedArea,
        /// The way on: `in_review`, the holder's claim is in review and the area is free once its
        /// pull requests merge; `ask_holder`, message the holder or ask for a grant;
        /// `awaiting_ack`, the caller's wide claim names the area and the holder has not
        /// acknowledged its announcement; `awaiting_handover`, the caller's claim waits for the
        /// holder's debt claim to hand the area over; `ask_handover`, the holder's claim is debt
        /// work, and declaring the area on the caller's feature claim `claim` asks for it.
        reason: &'static str,
        /// For `in_review`, the pull requests the holder's claim recorded; empty otherwise.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        prs: Vec<PrRef>,
        /// For `ask_handover`, the item of the caller's feature claim to declare the area on.
        #[serde(skip_serializing_if = "Option::is_none")]
        claim: Option<ItemId>,
        /// For `ask_holder`, the claim of another member that already waits for the holder to
        /// hand the area over, when one does.
        #[serde(skip_serializing_if = "Option::is_none")]
        waiting: Option<Box<HolderView>>,
        /// For `awaiting_handover`, when the request goes to the arbiters if the area is not
        /// handed over by then; absent before the holder was asked and once it was escalated.
        #[serde(
            skip_serializing_if = "Option::is_none",
            serialize_with = "time::serde::rfc3339::option::serialize"
        )]
        escalates_at: Option<OffsetDateTime>,
    },
    /// The holder granted the member edits in the area.
    Granted {
        /// The holder who granted.
        by: Option<Handle>,
        /// The area.
        area: QualifiedArea,
    },
}

impl PathVerdictView {
    /// The view of one path's verdict.
    pub fn of(named: NamedVerdict) -> Self {
        let path = named.verdict.path;
        let view = match named.verdict.verdict {
            Verdict::Allowed => VerdictView::Allowed,
            Verdict::AllowedWithNote {
                rule,
                note,
                recipe,
                touched_by,
            } => VerdictView::AllowedWithNote {
                rule,
                note,
                recipe,
                touched_by: touched_by
                    .into_iter()
                    .zip(named.touched_by)
                    .zip(
                        named
                            .touched_refs
                            .into_iter()
                            .chain(std::iter::repeat(None)),
                    )
                    .map(|((holder, handle), item_ref)| HolderView {
                        holder: handle,
                        item: holder.item,
                        item_ref,
                    })
                    .collect(),
            },
            Verdict::NeedsClaim => VerdictView::NeedsClaim,
            Verdict::HeldBy {
                item, area, reason, ..
            } => VerdictView::HeldBy {
                holder: named.member,
                item,
                item_ref: named.item_ref,
                area,
                reason: reason.code(),
                claim: match &reason {
                    HeldReason::AskHandover { claim } => Some(*claim),
                    HeldReason::InReview { .. }
                    | HeldReason::AskHolder { .. }
                    | HeldReason::AwaitingAck
                    | HeldReason::AwaitingHandover { .. } => None,
                },
                waiting: match &reason {
                    HeldReason::AskHolder { waiting } => {
                        let waiting = waiting.as_ref().zip(named.waiting);
                        waiting.map(|(waiting, (holder, item_ref))| {
                            Box::new(HolderView {
                                holder,
                                item: waiting.item,
                                item_ref,
                            })
                        })
                    }
                    HeldReason::InReview { .. }
                    | HeldReason::AwaitingAck
                    | HeldReason::AwaitingHandover { .. }
                    | HeldReason::AskHandover { .. } => None,
                },
                escalates_at: match &reason {
                    HeldReason::AwaitingHandover { escalates_at } => *escalates_at,
                    HeldReason::InReview { .. }
                    | HeldReason::AskHolder { .. }
                    | HeldReason::AwaitingAck
                    | HeldReason::AskHandover { .. } => None,
                },
                prs: match reason {
                    HeldReason::InReview { prs } => prs,
                    HeldReason::AskHolder { .. }
                    | HeldReason::AwaitingAck
                    | HeldReason::AwaitingHandover { .. }
                    | HeldReason::AskHandover { .. } => Vec::new(),
                },
            },
            Verdict::Granted { area, .. } => VerdictView::Granted {
                by: named.member,
                area,
            },
        };
        Self {
            repo: path.repo,
            path: path.path.as_str().to_owned(),
            verdict: view,
        }
    }
}

/// A conversation.
#[derive(Debug, Serialize)]
pub struct ThreadView {
    /// Its id.
    pub id: ThreadId,
    /// Its subject.
    pub subject: Subject,
    /// The work item it is about.
    pub item: Option<ItemId>,
    /// Who started it: a member's handle, or `dibs`.
    pub author: String,
    /// Whether yw started it, in the project's name.
    pub system: bool,
    /// Whether it is addressed to every person in the project.
    pub to_project: bool,
    /// The members it is addressed to; empty when it is addressed to the project.
    pub to: Vec<Handle>,
    /// When it started.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub created_at: OffsetDateTime,
}

impl ThreadView {
    /// The view of a thread.
    pub fn of(named: NamedThread) -> Self {
        let thread = named.record;
        Self {
            id: thread.id,
            subject: thread.subject,
            item: thread.item,
            system: named.author.is_dibs(),
            author: named.author.to_string(),
            to_project: matches!(thread.recipients, Recipients::Project),
            to: named.recipients,
            created_at: thread.created_at,
        }
    }
}

/// A message.
#[derive(Debug, Serialize)]
pub struct MessageView {
    /// Its id.
    pub id: MessageId,
    /// Its thread.
    pub thread: ThreadId,
    /// Who wrote it: a member's handle, or `dibs`.
    pub author: String,
    /// Whether yw wrote it, in the project's name: it counts toward no limit and is shown as
    /// from yw.
    pub system: bool,
    /// The label of the session it was written from.
    pub label: SessionLabel,
    /// Its text.
    pub body: Body,
    /// How much it asks for its recipients' attention.
    pub importance: Importance,
    /// Whether each recipient is asked to acknowledge it.
    pub ack_required: bool,
    /// When it was written.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub created_at: OffsetDateTime,
    /// In a thread read, for a message that asks to be acknowledged: each recipient and when they
    /// acknowledged it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub acks: Option<Vec<RecipientAckView>>,
}

impl MessageView {
    /// The view of a message.
    pub fn of(named: NamedMessage) -> Self {
        let message = named.record;
        Self {
            id: message.id,
            thread: message.thread,
            system: named.author.is_dibs(),
            author: named.author.to_string(),
            label: message.label,
            body: message.body,
            importance: message.importance,
            ack_required: message.ack_required,
            created_at: message.created_at,
            acks: None,
        }
    }

    /// The view of a message of a thread read, with its recipients' acknowledgements when it asks
    /// for them.
    pub fn in_thread(named: NamedMessage, acks: Option<Vec<RecipientAck>>) -> Self {
        Self {
            acks: acks.map(|acks| acks.into_iter().map(RecipientAckView::of).collect()),
            ..Self::of(named)
        }
    }
}

/// One recipient of a message that asks to be acknowledged.
#[derive(Debug, Serialize)]
pub struct RecipientAckView {
    /// The recipient.
    pub member: Handle,
    /// When they acknowledged it; `null` while they have not.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    pub acked_at: Option<OffsetDateTime>,
}

impl RecipientAckView {
    /// The view of one recipient's acknowledgement.
    pub fn of(ack: RecipientAck) -> Self {
        Self {
            member: ack.handle,
            acked_at: ack.acked_at,
        }
    }
}

/// An acknowledgement recorded.
#[derive(Debug, Serialize)]
pub struct AckView {
    /// The message.
    pub message: MessageId,
    /// Its thread.
    pub thread: ThreadId,
    /// The recipient who acknowledged it.
    pub member: Handle,
    /// When.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub at: OffsetDateTime,
}

impl AckView {
    /// The view of an acknowledgement.
    pub fn of(acknowledged: Acknowledged) -> Self {
        Self {
            message: acknowledged.ack.message,
            thread: acknowledged.thread,
            member: acknowledged.member,
            at: acknowledged.ack.at,
        }
    }
}

/// One recipient of a message its author sent: when they read it and acknowledged it.
#[derive(Debug, Serialize)]
pub struct RecipientStatusView {
    /// The recipient.
    pub member: Handle,
    /// When they read it.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    pub read_at: Option<OffsetDateTime>,
    /// When they acknowledged it.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    pub acked_at: Option<OffsetDateTime>,
}

impl RecipientStatusView {
    /// The view of one recipient's standing.
    pub fn of(status: RecipientStatus) -> Self {
        Self {
            member: status.member,
            read_at: status.read_at,
            acked_at: status.acked_at,
        }
    }
}

/// A message awaiting the caller's acknowledgement, with its thread.
#[derive(Debug, Serialize)]
pub struct UnackedView {
    /// The thread.
    pub thread: ThreadView,
    /// The message.
    pub message: MessageView,
}

impl UnackedView {
    /// The view of an unacknowledged message.
    pub fn of(unacked: UnackedMessage) -> Self {
        Self {
            thread: ThreadView::of(unacked.thread),
            message: MessageView::of(unacked.message),
        }
    }
}

/// A message still to be delivered to the caller's agent, with its thread.
#[derive(Debug, Serialize)]
pub struct DeliverableView {
    /// The thread.
    pub thread: ThreadView,
    /// The message.
    pub message: MessageView,
    /// Whether it awaits the caller's acknowledgement.
    pub awaiting_ack: bool,
    /// Whether acknowledging it grants something, as a wide claim's announcement grants edits.
    pub ack_grants: bool,
}

impl DeliverableView {
    /// The view of a deliverable message.
    pub fn of(entry: DeliverableMessage) -> Self {
        Self {
            thread: ThreadView::of(entry.thread),
            message: MessageView::of(entry.message),
            awaiting_ack: entry.awaiting_ack,
            ack_grants: entry.ack_grants,
        }
    }
}

/// A grant asked of the caller that waits for their decision.
#[derive(Debug, Serialize)]
pub struct GrantAskView {
    /// The conversation that asks.
    pub thread_id: ThreadId,
    /// The message that asked.
    pub message_id: MessageId,
    /// Who asks, and would be the grantee.
    pub asker: Handle,
    /// The asker's item, the grant's item.
    pub item: ItemNameView,
    /// The area.
    pub area: QualifiedArea,
    /// The item of the caller's claim that holds the area.
    pub holder_item: ItemNameView,
    /// When it was asked.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub asked_at: OffsetDateTime,
    /// Whether yw left it to the caller for good and no longer decides it on their behalf.
    pub left_to_holder: bool,
}

impl GrantAskView {
    /// The view of a grant request waiting for the caller.
    pub fn of(ask: PendingGrantAsk) -> Self {
        Self {
            thread_id: ask.thread,
            message_id: ask.message,
            asker: ask.asker,
            item: ItemNameView::of(ask.item),
            area: ask.area,
            holder_item: ItemNameView::of(ask.holder_item),
            asked_at: ask.asked_at,
            left_to_holder: ask.left_to_holder,
        }
    }
}

/// One delivery claimed: what, by which session, and when.
#[derive(Debug, Serialize)]
pub struct DeliveryView {
    /// The subject's key: a message id, or `offer:<slot>:<deadline>`.
    pub subject: String,
    /// The session that delivers it.
    pub session_id: SessionId,
    /// When it was claimed.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub at: OffsetDateTime,
}

impl DeliveryView {
    /// The view of a delivery.
    pub fn of(delivery: &Delivery) -> Self {
        Self {
            subject: delivery.subject.key(),
            session_id: delivery.session,
            at: delivery.at,
        }
    }
}

/// A conversation with its counts as the caller sees them.
#[derive(Debug, Serialize)]
pub struct ThreadSummaryView {
    /// The thread.
    pub thread: ThreadView,
    /// How many messages it has.
    pub messages: u64,
    /// How many of them the caller has not read and did not write: `unread_from_people` and
    /// `unread_from_dibs` together.
    pub unread: u64,
    /// How many of the unread ones a member wrote.
    pub unread_from_people: u64,
    /// How many of the unread ones yw wrote, in whoever's name the conversation was started.
    pub unread_from_dibs: u64,
    /// The member who wrote the newest unread message from people, when there is one.
    pub last_unread_from: Option<Handle>,
    /// When its newest message was written.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    pub last_message_at: Option<OffsetDateTime>,
    /// The highest importance among its messages.
    pub importance: Importance,
    /// How many of its messages ask the caller for an acknowledgement they have not given.
    pub awaiting_ack: u64,
}

impl ThreadSummaryView {
    /// The view of a summary.
    pub fn of(named: NamedSummary) -> Self {
        Self {
            thread: ThreadView::of(named.thread),
            messages: named.messages,
            unread: named.unread,
            unread_from_people: named.unread_from_people,
            unread_from_dibs: named.unread_from_dibs,
            last_unread_from: named.last_unread_from,
            last_message_at: named.last_message_at,
            importance: named.importance,
            awaiting_ack: named.awaiting_ack,
        }
    }
}

/// How many conversations have messages the caller has not read, by who wrote them; a
/// conversation with unread messages of both is counted in both.
#[derive(Debug, Serialize)]
pub struct UnreadConversationsView {
    /// The conversations with unread messages a member wrote.
    pub from_people: u64,
    /// The conversations with unread messages yw wrote.
    pub from_dibs: u64,
}

impl UnreadConversationsView {
    /// The view of the counts.
    pub fn of(counts: UnreadConversations) -> Self {
        Self {
            from_people: counts.from_people,
            from_dibs: counts.from_dibs,
        }
    }
}

/// A recipient of what the caller sent none of whose sessions was seen within the last hour: the
/// message waits for their next session.
#[derive(Debug, Serialize)]
pub struct NoSessionAtWorkView {
    /// The recipient's handle.
    pub member: Handle,
    /// Whether they hold a live claim, whose areas may be asked of them with a grant request.
    pub holds_live_claim: bool,
}

impl NoSessionAtWorkView {
    /// The views of the recipients, in the order given.
    pub fn all(recipients: Vec<NoSessionAtWork>) -> Vec<Self> {
        recipients
            .into_iter()
            .map(|recipient| Self {
                member: recipient.member,
                holds_live_claim: recipient.holds_live_claim,
            })
            .collect()
    }
}

/// An event of the log: its id, time, kind and payload, in which a changed summary is given by the
/// start of each text, the handles of the members the payload
/// names, and for a follower who may read it the message a `message_posted` event announces.
#[derive(Debug, Serialize)]
pub struct EventView {
    /// Its position in the log.
    pub id: EventId,
    /// When it happened.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub at: OffsetDateTime,
    /// `kind` and `payload`.
    #[serde(flatten)]
    pub kind: EventKind,
    /// The handle of every member the payload names, keyed by id.
    pub members: BTreeMap<MemberId, Handle>,
    /// The message announced, on the event stream only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<MessageView>,
}

impl EventView {
    /// The view of an event of the log.
    pub fn of(named: NamedEvent) -> Self {
        let mut kind = named.event.kind;
        if let EventKind::ItemChanged(changed) = &mut kind {
            let changes = std::mem::take(&mut changed.changes);
            changed.changes = changes.into_iter().map(FieldChange::shown).collect();
        }
        Self {
            id: named.event.id,
            at: named.event.at,
            kind,
            members: named.members,
            message: None,
        }
    }

    /// The view of an event as a follower receives it.
    pub fn followed(followed: FollowedEvent) -> Self {
        Self {
            message: followed.message.map(MessageView::of),
            ..Self::of(followed.event)
        }
    }
}

/// A token, named by its prefix; never the secret itself.
#[derive(Debug, Serialize)]
pub struct TokenView {
    /// Its prefix.
    pub prefix: String,
    /// The member it authenticates.
    pub member: Handle,
    /// When it was issued.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub created_at: OffsetDateTime,
    /// When it was revoked.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    pub revoked_at: Option<OffsetDateTime>,
}

impl TokenView {
    /// The view of a token.
    pub fn of(named: NamedToken) -> Self {
        Self {
            prefix: named.record.prefix.as_str().to_owned(),
            member: named.member,
            created_at: named.record.created_at,
            revoked_at: named.record.revoked_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use time::macros::datetime;

    use yw_domain::claim::{Claim, ClaimAreas, Holder};
    use yw_domain::edit::PathVerdict;
    use yw_domain::hot_rule::HotRuleRegistry;
    use yw_domain::ids::MemberId;
    use yw_domain::paths::RepoPath;
    use yw_domain::radar::{BranchSource, RecordedBranch};

    use super::*;

    fn handle(text: &str) -> Handle {
        Handle::parse(text).unwrap()
    }

    #[test]
    fn a_claim_names_its_holder_and_writes_times_as_rfc3339() {
        let claim = Claim {
            item: ItemId(5),
            member: MemberId(1),
            session: SessionId(9),
            run: None,
            host: HostName::parse("laptop").unwrap(),
            areas: ClaimAreas::declared(
                [QualifiedArea::parse("api:billing").unwrap()],
                datetime!(2026-01-02 03:04:05 UTC),
            ),
            wide: None,
            claimed_at: datetime!(2026-01-02 03:04:05 UTC),
            renewed_at: datetime!(2026-01-02 03:04:05 UTC),
            last_seen: datetime!(2026-01-02 03:05:00 UTC),
            state: yw_domain::review::ClaimState::Working,
            branches: std::collections::BTreeMap::from([
                (
                    RepoId::parse("api").unwrap(),
                    RecordedBranch::new(
                        BranchName::parse("alice/5-rates").unwrap(),
                        BranchSource::PullRequest(PrRef::parse("acme/api#12").unwrap()),
                    ),
                ),
                (
                    RepoId::parse("web").unwrap(),
                    RecordedBranch::new(
                        BranchName::parse("alice/5-ui").unwrap(),
                        BranchSource::Checkout,
                    ),
                ),
            ]),
            kind: yw_domain::handover::ClaimKind::Feature,
            pending: std::collections::BTreeMap::new(),
        };
        let view = serde_json::to_value(ClaimView::of(NamedClaim {
            claim: claim.clone(),
            holder: handle("alice"),
        }))
        .unwrap();
        assert_eq!(
            view,
            json!({
                "item": 5, "holder": "alice", "session_id": 9, "host": "laptop",
                "areas": ["api:billing"],
                "wide": null,
                "claimed_at": "2026-01-02T03:04:05Z",
                "renewed_at": "2026-01-02T03:04:05Z",
                "last_seen": "2026-01-02T03:05:00Z",
                "state": "working",
                "review": null,
                "branches": {"api": "alice/5-rates", "web": "alice/5-ui"},
                "branch_sources": {"api": "pull_request", "web": "checkout"},
                "kind": "feature",
                "pending": {}
            })
        );
        let reviewing = Claim {
            state: yw_domain::review::ClaimState::InReview(
                Review::new(
                    BTreeSet::from([PrRef::parse("acme/api#12").unwrap()]),
                    datetime!(2026-01-03 10:00 UTC),
                    true,
                )
                .unwrap(),
            ),
            ..claim.clone()
        };
        let view = serde_json::to_value(ClaimView::of(NamedClaim {
            claim: reviewing,
            holder: handle("alice"),
        }))
        .unwrap();
        assert_eq!(view["state"], "in_review");
        assert_eq!(
            view["review"],
            json!({"prs": ["acme/api#12"], "since": "2026-01-03T10:00:00Z", "more": true})
        );
        let debt_view = serde_json::to_value(ClaimView::of(NamedClaim {
            claim: Claim {
                kind: yw_domain::handover::ClaimKind::Debt,
                ..claim.clone()
            },
            holder: handle("alice"),
        }))
        .unwrap();
        assert_eq!(debt_view["kind"], "debt");
        let mut waiting = claim;
        waiting.pending.insert(
            QualifiedArea::parse("api:search").unwrap(),
            yw_domain::handover::PendingArea {
                from: ItemId(7),
                asked_at: Some(datetime!(2026-01-02 03:06:00 UTC)),
                escalated_at: None,
                request: Some(ThreadId(40)),
            },
        );
        let view = serde_json::to_value(ClaimView::of(NamedClaim {
            claim: waiting,
            holder: handle("alice"),
        }))
        .unwrap();
        assert_eq!(view["kind"], "feature");
        assert_eq!(
            view["pending"],
            json!({"api:search": {"from": 7, "asked_at": "2026-01-02T03:06:00Z", "escalated_at": null}})
        );
    }

    #[test]
    fn an_event_shows_its_kind_payload_and_the_handles_it_names() {
        use yw_app::records::MessageRecord;
        use yw_domain::event::{Event, MessagePosted};
        use yw_domain::ids::ProjectId;

        let event = Event {
            id: EventId(12),
            project: ProjectId(1),
            at: datetime!(2026-01-02 03:04:05 UTC),
            kind: EventKind::MessagePosted(MessagePosted {
                thread: ThreadId(4),
                message: MessageId(5),
                author: Some(MemberId(7)),
            }),
        };
        let named = NamedEvent {
            event,
            members: BTreeMap::from([(MemberId(7), handle("alice"))]),
        };
        let feed = serde_json::to_value(EventView::of(named.clone())).unwrap();
        assert_eq!(
            feed,
            json!({
                "id": 12, "at": "2026-01-02T03:04:05Z", "kind": "message_posted",
                "payload": {"thread": 4, "message": 5, "author": 7},
                "members": {"7": "alice"}
            })
        );
        let message = NamedMessage {
            record: MessageRecord {
                id: MessageId(5),
                thread: ThreadId(4),
                author: yw_domain::message::Author::Member(MemberId(7)),
                label: SessionLabel::parse("web").unwrap(),
                body: Body::parse("line one\nline two").unwrap(),
                importance: Importance::High,
                ack_required: true,
                created_at: datetime!(2026-01-02 03:04:05 UTC),
            },
            author: yw_app::named::AuthorName::Member(handle("alice")),
        };
        let followed = serde_json::to_value(EventView::followed(FollowedEvent {
            event: named,
            message: Some(message.clone()),
        }))
        .unwrap();
        assert_eq!(
            followed["message"],
            json!({
                "id": 5, "thread": 4, "author": "alice", "system": false, "label": "web",
                "body": "line one\nline two", "importance": "high", "ack_required": true,
                "created_at": "2026-01-02T03:04:05Z"
            })
        );
        assert!(!serde_json::to_string(&followed).unwrap().contains('\n'));

        let from_dibs = NamedMessage {
            record: MessageRecord {
                author: yw_domain::message::Author::System,
                label: SessionLabel::parse("dibs").unwrap(),
                ..message.record
            },
            author: yw_app::named::AuthorName::Dibs,
        };
        let shown = serde_json::to_value(MessageView::of(from_dibs)).unwrap();
        assert_eq!(
            (&shown["author"], &shown["system"], &shown["label"]),
            (&json!("dibs"), &json!(true), &json!("dibs")),
            "what yw wrote is from yw and from no member"
        );
    }

    #[test]
    fn a_verdict_is_tagged_and_flattened() {
        let named = NamedVerdict {
            verdict: PathVerdict {
                path: RepoPath::parse("api:src/billing/a.rs").unwrap(),
                verdict: Verdict::HeldBy {
                    member: MemberId(2),
                    item: ItemId(3),
                    area: QualifiedArea::parse("api:billing").unwrap(),
                    reason: HeldReason::AskHolder { waiting: None },
                },
            },
            member: Some(handle("bob")),
            item_ref: Some(ExternalRef::parse("gh:acme/api#3").unwrap()),
            touched_by: Vec::new(),
            touched_refs: Vec::new(),
            waiting: None,
        };
        assert_eq!(
            serde_json::to_value(PathVerdictView::of(named)).unwrap(),
            json!({
                "repo": "api", "path": "src/billing/a.rs", "verdict": "held_by",
                "holder": "bob", "item": 3, "item_ref": "gh:acme/api#3",
                "area": "api:billing", "reason": "ask_holder"
            })
        );
        let reviewing = NamedVerdict {
            verdict: PathVerdict {
                path: RepoPath::parse("api:src/billing/a.rs").unwrap(),
                verdict: Verdict::HeldBy {
                    member: MemberId(2),
                    item: ItemId(3),
                    area: QualifiedArea::parse("api:billing").unwrap(),
                    reason: HeldReason::InReview {
                        prs: vec![PrRef::parse("acme/api#12").unwrap()],
                    },
                },
            },
            member: Some(handle("bob")),
            item_ref: None,
            touched_by: Vec::new(),
            touched_refs: Vec::new(),
            waiting: None,
        };
        let view = serde_json::to_value(PathVerdictView::of(reviewing)).unwrap();
        assert_eq!(
            (&view["reason"], &view["prs"]),
            (&json!("in_review"), &json!(["acme/api#12"]))
        );
        let held_while_waited = |reason| NamedVerdict {
            verdict: PathVerdict {
                path: RepoPath::parse("api:src/billing/a.rs").unwrap(),
                verdict: Verdict::HeldBy {
                    member: MemberId(2),
                    item: ItemId(3),
                    area: QualifiedArea::parse("api:billing").unwrap(),
                    reason,
                },
            },
            member: Some(handle("bob")),
            item_ref: None,
            touched_by: Vec::new(),
            touched_refs: Vec::new(),
            waiting: Some((handle("carol"), None)),
        };
        let view = serde_json::to_value(PathVerdictView::of(held_while_waited(
            HeldReason::AskHolder {
                waiting: Some(Holder {
                    member: MemberId(4),
                    item: ItemId(9),
                }),
            },
        )))
        .unwrap();
        assert_eq!(view["reason"], "ask_holder");
        assert_eq!(
            view["waiting"],
            json!({"holder": "carol", "item": 9, "item_ref": null})
        );
        let view = serde_json::to_value(PathVerdictView::of(held_while_waited(
            HeldReason::AwaitingHandover {
                escalates_at: Some(datetime!(2026-01-02 03:36:00 UTC)),
            },
        )))
        .unwrap();
        assert_eq!(view["escalates_at"], "2026-01-02T03:36:00Z");
        assert!(view.get("waiting").is_none());
    }

    #[test]
    fn the_editors_of_a_shared_file_are_named_in_order() {
        let kind = HotRuleRegistry::standard().kind("warn-shared").unwrap();
        let named = NamedVerdict {
            verdict: PathVerdict {
                path: RepoPath::parse("api:Cargo.lock").unwrap(),
                verdict: Verdict::AllowedWithNote {
                    rule: kind,
                    note: None,
                    recipe: None,
                    touched_by: vec![
                        Holder {
                            member: MemberId(1),
                            item: ItemId(4),
                        },
                        Holder {
                            member: MemberId(2),
                            item: ItemId(6),
                        },
                    ],
                },
            },
            member: None,
            item_ref: None,
            touched_by: vec![handle("alice"), handle("bob")],
            touched_refs: vec![Some(ExternalRef::parse("gh:acme/api#4").unwrap()), None],
            waiting: None,
        };
        assert_eq!(
            serde_json::to_value(PathVerdictView::of(named)).unwrap()["touched_by"],
            json!([
                {"holder": "alice", "item": 4, "item_ref": "gh:acme/api#4"},
                {"holder": "bob", "item": 6, "item_ref": null}
            ])
        );
    }
}
