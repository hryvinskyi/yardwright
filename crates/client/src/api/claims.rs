//! The claims: how one is taken, narrowed, taken over, reviewed and ended, and the areas it holds,
//! waits for or announces.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::area::QualifiedArea;
use yw_domain::grant::GrantDecision;
use yw_domain::handle::Handle;
use yw_domain::ids::{ItemId, MessageId, SessionId, ThreadId};
use yw_domain::message::Body;
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;
use yw_domain::review::PrRef;
use yw_domain::run::RunKey;
use yw_domain::session::HostName;

use super::{Issue, Item, ItemName, SimilarClosed, decided_by};

/// A claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    /// The item held.
    pub item: ItemId,
    /// The member holding it.
    pub holder: Handle,
    /// The session that took or last renewed it.
    pub session_id: SessionId,
    /// The run that owns the claim, if it uses a managed worktree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    /// That session's machine.
    pub host: HostName,
    /// The areas it declared.
    pub areas: BTreeSet<QualifiedArea>,
    /// For a wide claim, the areas it names and holds none of, and why.
    #[serde(default)]
    pub wide: Option<WideScope>,
    /// When it was first claimed.
    #[serde(with = "time::serde::rfc3339")]
    pub claimed_at: OffsetDateTime,
    /// When it was last claimed again.
    #[serde(with = "time::serde::rfc3339")]
    pub renewed_at: OffsetDateTime,
    /// The last sign of life.
    #[serde(with = "time::serde::rfc3339")]
    pub last_seen: OffsetDateTime,
    /// Whether its holder works on it or it waits in review.
    #[serde(default)]
    pub state: WorkState,
    /// While it is in review, the pull requests it recorded.
    #[serde(default)]
    pub review: Option<ReviewInfo>,
    /// The branch its work is on in each repository, by repository id.
    #[serde(default)]
    pub branches: BTreeMap<RepoId, BranchName>,
    /// Where each of those branches was learned from, by repository id; a server that does not
    /// say gives none.
    #[serde(default)]
    pub branch_sources: BTreeMap<RepoId, BranchSource>,
    /// Whether its work is a feature or debt work.
    #[serde(default)]
    pub kind: ClaimKind,
    /// The areas it waits for another member's debt claim to hand over.
    #[serde(default)]
    pub pending: BTreeMap<QualifiedArea, PendingArea>,
}

impl Claim {
    /// Whether the claim waits in review.
    pub fn in_review(&self) -> bool {
        self.state == WorkState::InReview
    }
}

/// Identity required when releasing work owned by one exact session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnedClaim {
    /// The session that last took the claim.
    pub session_id: SessionId,
    /// When the claim began.
    #[serde(with = "time::serde::rfc3339")]
    pub claimed_at: OffsetDateTime,
}

/// `POST /v1/items/{id}/claim/take-on`: a run that goes on in the pull request of its member's claim
/// asks for that claim, named as the member saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TakeOnRequest {
    /// The run's session, which its label names.
    pub session_id: SessionId,
    /// The run.
    pub run: RunKey,
    /// Whether the run works in a tree of a pool, which its session then holds for the item. Only
    /// such a run owns the claim.
    pub in_pool: bool,
    /// When the claim began.
    #[serde(with = "time::serde::rfc3339")]
    pub claimed_at: OffsetDateTime,
    /// When it was last claimed again.
    #[serde(with = "time::serde::rfc3339")]
    pub renewed_at: OffsetDateTime,
    /// The pull request the claim recorded and the run goes on in.
    pub pr: PrRef,
}

/// `POST /v1/items/{id}/claim/pass-back`: a run that ended gives its member's claim back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PassBackRequest {
    /// The run.
    pub run: RunKey,
    /// When the claim began.
    #[serde(with = "time::serde::rfc3339")]
    pub claimed_at: OffsetDateTime,
}

/// A claim that was to pass to a run or back from it, as it stands now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassedClaim {
    /// The claim.
    pub claim: Claim,
    /// The item.
    pub item: ItemName,
}

/// What a claim's work is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimKind {
    /// A feature: it may take an area from debt work.
    #[default]
    Feature,
    /// Debt work only: it gives its areas up to a feature that needs them.
    Debt,
    /// A kind this client does not know yet.
    #[serde(other)]
    Other,
}

/// Where a claim's branch in a repository was learned from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BranchSource {
    /// The head branch of a pull request the claim recorded.
    PullRequest,
    /// The branch of a pool worktree held for the claim's item.
    Worktree,
    /// A branch the claim named when it was taken or renewed.
    Named,
    /// The branch of the checkout the claim's session works in.
    Checkout,
    /// A source this client does not know yet.
    #[serde(other)]
    Other,
}

impl BranchSource {
    /// How a person is told where the branch came from: `from its pull request`, `from its
    /// worktree`, `named` or `from the checkout`; nothing for a source this client does not know.
    pub const fn words(self) -> Option<&'static str> {
        match self {
            Self::PullRequest => Some("from its pull request"),
            Self::Worktree => Some("from its worktree"),
            Self::Named => Some("named"),
            Self::Checkout => Some("from the checkout"),
            Self::Other => None,
        }
    }
}

/// An area a claim waits for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingArea {
    /// The item of the debt claim it waits for.
    pub from: ItemId,
    /// When that claim's holder was asked to hand it over.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub asked_at: Option<OffsetDateTime>,
    /// When the unanswered request went to the arbiters.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub escalated_at: Option<OffsetDateTime>,
}

/// Where a claim's work stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkState {
    /// Its holder works on it.
    #[default]
    Working,
    /// Its work waits in pull requests.
    InReview,
    /// A state this client does not know yet.
    #[serde(other)]
    Other,
}

/// The scope of a wide claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WideScope {
    /// The areas it names.
    pub areas: BTreeSet<QualifiedArea>,
    /// Why.
    pub reason: String,
}

/// `POST /v1/items/{id}/claim`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ClaimRequest {
    /// The session taking it.
    pub session_id: SessionId,
    /// The areas, as a person names them: `repo:area`, or a name one repository declares.
    pub areas: Vec<String>,
    /// For a wide claim, the areas it names and why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wide: Option<WideRequest>,
    /// The kind of a new claim; the server makes it a feature when this is absent, and a renewal
    /// keeps the kind it has.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<ClaimKind>,
    /// The branch the claim's work is on, by repository as a person names it: its id (`api`) or
    /// its remote's path (`acme/api`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub branches: BTreeMap<String, BranchName>,
}

/// The `wide` part of a claim: the areas to announce a change over, holding none of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WideRequest {
    /// The areas, named like [`ClaimRequest::areas`].
    pub areas: Vec<String>,
    /// Why, as the holders read it: 1 to 300 characters.
    pub reason: String,
}

/// An announcement a wide claim sent to a holder of its areas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Announcement {
    /// The holder asked.
    pub to: Handle,
    /// The areas of theirs it asks about.
    pub areas: BTreeSet<QualifiedArea>,
    /// Its message, which the holder acknowledges.
    pub message_id: MessageId,
    /// Its thread.
    pub thread_id: ThreadId,
    /// Why yw acknowledged it on the holder's behalf as it was sent, by its code, kept as the
    /// server sends it so that a reason this client does not know yet still reads; `None` while it
    /// waits for the holder, and from a server that does not say.
    #[serde(default)]
    pub acked_by_dibs: Option<String>,
}

impl Announcement {
    /// Why yw acknowledged the announcement on the holder's behalf, when it did and this client
    /// knows the code (see [`decided_by`]).
    pub fn yw_ack(&self) -> Option<GrantDecision> {
        decided_by(self.acked_by_dibs.as_deref())
    }
}

/// An area a claim holds that another member's live wide claim names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InsideWide {
    /// The area.
    pub area: QualifiedArea,
    /// The wide claim's member.
    pub holder: Handle,
    /// The wide claim's item.
    pub item: ItemName,
    /// The announcement asking the caller about the area, when one waits for them.
    #[serde(default)]
    pub message_id: Option<MessageId>,
}

/// Whether a claim was new or renewed the caller's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimOutcome {
    /// A first claim.
    New,
    /// The caller already held the item.
    Renewed,
}

/// `POST /v1/items/{id}/claim`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claimed {
    /// New or renewed.
    pub outcome: ClaimOutcome,
    /// The claim.
    pub claim: Claim,
    /// Areas a renewal no longer holds.
    pub dropped_areas: BTreeSet<QualifiedArea>,
    /// What the claimed item waits for that is neither done nor closed.
    #[serde(default)]
    pub blocked_by: Vec<ItemName>,
    /// The item claimed.
    #[serde(default)]
    pub item: Option<ItemName>,
    /// For a wide claim, the announcements it sent.
    #[serde(default)]
    pub announced: Vec<Announcement>,
    /// The areas the claim holds that other members' live wide claims name.
    #[serde(default)]
    pub inside_wide: Vec<InsideWide>,
    /// The areas the claim waits for another member's debt claim to hand over.
    #[serde(default)]
    pub pending: Vec<PendingNote>,
    /// Done or dropped items similar to the claimed one, most similar first.
    #[serde(default)]
    pub similar_closed: Vec<SimilarClosed>,
    /// The issue the claim published the item in, or pending; absent when it published none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<Issue>,
}

/// An area a claim waits for, with the debt claim that holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingNote {
    /// The area.
    pub area: QualifiedArea,
    /// The debt claim's holder.
    pub holder: Handle,
    /// The debt claim's item.
    pub item: ItemName,
    /// Whether the holder was asked to hand it over; not while their claim is in review.
    pub asked: bool,
}

/// `POST /v1/items/{id}/claim/narrow`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NarrowRequest {
    /// The areas to give up, as a person names them.
    pub areas: Vec<String>,
}

/// An area a narrowing handed over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandedOver {
    /// The area.
    pub area: QualifiedArea,
    /// The item of the claim that holds it now.
    pub to: ItemName,
    /// That claim's holder.
    pub holder: Handle,
}

/// `POST /v1/items/{id}/claim/narrow`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Narrowed {
    /// The claim as it stands now.
    pub claim: Claim,
    /// The item.
    pub item: ItemName,
    /// The areas it gave up.
    pub areas: BTreeSet<QualifiedArea>,
    /// The areas given up that another claim waited for, each with where it went.
    #[serde(default)]
    pub handed_over: Vec<HandedOver>,
}

/// `POST /v1/items/{id}/takeover`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TakeOverRequest {
    /// The session taking it.
    pub session_id: SessionId,
    /// Why, sent to the previous holder. Left out, a yw server from 0.1.11 on writes the standing
    /// reason, which says how long the claim showed no sign of work; an older server refuses the
    /// request with `invalid_request` naming `reason`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<Body>,
    /// The areas.
    pub areas: Vec<String>,
    /// The new claim's kind; the server carries on the previous claim's kind when this is absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<ClaimKind>,
}

/// `POST /v1/items/{id}/takeover`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakenOver {
    /// The new claim.
    pub claim: Claim,
    /// Who held it.
    pub previous_holder: Handle,
    /// Areas the new claim does not hold.
    pub dropped_areas: BTreeSet<QualifiedArea>,
    /// The thread that told the previous holder the reason.
    pub thread_id: ThreadId,
    /// The item taken over.
    #[serde(default)]
    pub item: Option<ItemName>,
    /// The announcements the carried-on wide scope sent, in the caller's name.
    #[serde(default)]
    pub announced: Vec<Announcement>,
}

/// The review of a claim in review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewInfo {
    /// The pull requests it recorded, in order.
    pub prs: BTreeSet<PrRef>,
    /// Since when it is in review.
    #[serde(with = "time::serde::rfc3339")]
    pub since: OffsetDateTime,
    /// Whether more pull requests of the item follow these.
    pub more: bool,
}

/// `POST /v1/items/{id}/review`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReviewRequest {
    /// The pull request to record.
    pub pr: PrRef,
    /// Whether more pull requests of the item follow this one.
    pub more: bool,
    /// The pull request's head branch, recorded as the claim's branch in its repository; without
    /// it, the server takes the head another claim learned from the pull request, or else the one
    /// it read from the tracker while the pull request is open, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<BranchName>,
}

/// `POST /v1/items/{id}/review/drop`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DropPrRequest {
    /// The pull request recorded by mistake.
    pub pr: PrRef,
}

/// The answer to a review request: the claim in review and its item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reviewed {
    /// The claim.
    pub claim: Claim,
    /// The item.
    pub item: ItemName,
}

/// A body carrying evidence: of `POST /v1/items/{id}/done`, which may be sent without it, and of
/// `POST /v1/items/{id}/evidence`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EvidenceRequest {
    /// The evidence.
    pub evidence: String,
}

/// What finishing an item with evidence did: completed the caller's claim, or gave the evidence
/// to the item done already. Written as the answer of the call that did it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Finished {
    /// The claim was completed.
    Completed(Box<Ended>),
    /// The item was done already and took the evidence.
    EvidenceGiven(EvidenceGiven),
}

/// The answer of giving evidence to a completed item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceGiven {
    /// The item.
    pub item: ItemId,
    /// Whether the evidence was new to it.
    pub recorded: bool,
}

/// The answer of a release, a completion or a forced release: the claim that ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ended {
    /// The claim.
    pub claim: Claim,
    /// The item it was on.
    #[serde(default)]
    pub item: Option<ItemName>,
}

/// An item with its claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldItem {
    /// The item.
    pub item: Item,
    /// Its claim.
    pub claim: Claim,
}

/// An area held by a member's live claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hold {
    /// The area.
    pub area: QualifiedArea,
    /// The member.
    pub holder: Handle,
    /// The item of the claim.
    pub item: ItemId,
}

/// A live wide claim, its item, and where each area it names stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WideClaim {
    /// The item.
    pub item: Item,
    /// The claim.
    pub claim: Claim,
    /// Its areas, in area order.
    pub areas: Vec<WideArea>,
}

/// Where one area of a wide claim stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WideArea {
    /// The area.
    pub area: QualifiedArea,
    /// `free`, `granted` or `waiting`.
    pub state: WideAreaState,
    /// The other member holding it, when one does.
    #[serde(default)]
    pub holder: Option<Handle>,
    /// That member's item.
    #[serde(default)]
    pub item: Option<ItemId>,
}

/// Where an area of a wide claim stands for its member.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WideAreaState {
    /// Nobody else holds it; the wide claim's member may edit there.
    Free,
    /// Its holder acknowledged the announcement or granted the edits.
    Granted,
    /// Its holder has not acknowledged yet.
    Waiting,
    /// A state this client does not know yet.
    #[serde(other)]
    Other,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_announcement_reads_whether_yw_acknowledged_it_leniently() {
        let announcement = |acked: serde_json::Value| -> Announcement {
            let mut value = json!({
                "to": "alice", "areas": ["api:billing"], "message_id": 4, "thread_id": 3,
            });
            if !acked.is_null() {
                value["acked_by_dibs"] = acked;
            }
            serde_json::from_value(value).unwrap()
        };
        assert_eq!(
            announcement(json!("untouched")).yw_ack(),
            Some(GrantDecision::Untouched)
        );
        let waiting = announcement(serde_json::Value::Null);
        assert_eq!(waiting.acked_by_dibs, None, "an older server says nothing");
        assert_eq!(waiting.yw_ack(), None);
        assert_eq!(
            announcement(json!(null)).acked_by_dibs,
            None,
            "it waits for the holder"
        );
        let later = announcement(json!("a_reason_added_later"));
        assert_eq!(later.acked_by_dibs.as_deref(), Some("a_reason_added_later"));
        assert_eq!(later.yw_ack(), None, "an unknown reason still reads");
    }

    fn claim_with(sources: Option<serde_json::Value>) -> Claim {
        let mut claim = json!({
            "item": 4, "holder": "bob", "session_id": 2, "host": "laptop", "areas": [],
            "claimed_at": "2026-01-02T03:04:05Z", "renewed_at": "2026-01-02T03:04:05Z",
            "last_seen": "2026-01-02T03:04:05Z", "branches": {"api": "bob/42-refunds"}
        });
        if let Some(sources) = sources {
            claim["branch_sources"] = sources;
        }
        serde_json::from_value(claim).unwrap()
    }

    #[test]
    fn a_claims_branch_sources_are_read_and_an_older_server_gives_none() {
        let api = RepoId::parse("api").unwrap();
        assert!(claim_with(None).branch_sources.is_empty());
        let named = claim_with(Some(json!({"api": "named"})));
        assert_eq!(named.branch_sources[&api], BranchSource::Named);
        let unknown = claim_with(Some(json!({"api": "forge_api"})));
        assert_eq!(unknown.branch_sources[&api], BranchSource::Other);
    }

    #[test]
    fn a_branch_source_is_told_in_words_and_an_unknown_one_in_none() {
        let words: Vec<Option<&str>> = [
            BranchSource::PullRequest,
            BranchSource::Worktree,
            BranchSource::Named,
            BranchSource::Checkout,
            BranchSource::Other,
        ]
        .into_iter()
        .map(BranchSource::words)
        .collect();
        assert_eq!(
            words,
            [
                Some("from its pull request"),
                Some("from its worktree"),
                Some("named"),
                Some("from the checkout"),
                None
            ]
        );
    }

    #[test]
    fn a_claim_and_a_review_send_their_branches_only_when_they_name_some() {
        let claim = ClaimRequest {
            session_id: SessionId(2),
            areas: Vec::new(),
            wide: None,
            kind: None,
            branches: BTreeMap::new(),
        };
        assert_eq!(
            serde_json::to_value(&claim).unwrap(),
            json!({"session_id": 2, "areas": []})
        );
        let named = ClaimRequest {
            branches: BTreeMap::from([(
                "acme/api".to_owned(),
                BranchName::parse("bob/42-refunds").unwrap(),
            )]),
            ..claim
        };
        assert_eq!(
            serde_json::to_value(&named).unwrap()["branches"],
            json!({"acme/api": "bob/42-refunds"})
        );
        let review = ReviewRequest {
            pr: PrRef::parse("acme/api#12").unwrap(),
            more: false,
            head: None,
        };
        assert_eq!(
            serde_json::to_value(&review).unwrap(),
            json!({"pr": "acme/api#12", "more": false})
        );
        let headed = ReviewRequest {
            head: Some(BranchName::parse("bob/42-refunds").unwrap()),
            ..review
        };
        assert_eq!(
            serde_json::to_value(&headed).unwrap()["head"],
            "bob/42-refunds"
        );
    }
}
