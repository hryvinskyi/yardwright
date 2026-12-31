//! Claims: what each holds and waits for, its review, and where live claims overlap.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use time::OffsetDateTime;

use yw_app::named::NamedClaim;
use yw_app::use_cases::{HeldItem, NamedOverlap};
use yw_domain::area::QualifiedArea;
use yw_domain::handle::Handle;
use yw_domain::ids::{ItemId, SessionId};
use yw_domain::paths::RepoPath;
use yw_domain::radar::{BranchName, BranchSourceKind, OrderRule, OverlapKind, OverlapOrder};
use yw_domain::repo::RepoId;
use yw_domain::review::{PrRef, Review};
use yw_domain::session::HostName;

use crate::views::{ItemNameView, ItemView};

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

#[cfg(test)]
mod tests {
    use serde_json::json;
    use time::macros::datetime;

    use yw_domain::claim::{Claim, ClaimAreas};
    use yw_domain::ids::{MemberId, ThreadId};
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
}
