//! Claims: a member holding a work item, and every decision that creates, renews or ends one.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;
use time::{Duration, OffsetDateTime};

use crate::area::QualifiedArea;
use crate::handover::{ClaimKind, PendingArea, WithdrawReason, pending_elsewhere};
use crate::ids::{ItemId, MemberId, SessionId, ThreadId};
use crate::member::Role;
use crate::radar::{BranchName, BranchSource, RecordedBranch};
use crate::repo::RepoId;
use crate::review::ClaimState;
use crate::session::HostName;
use crate::settings::ProjectSettings;
use crate::wide::{WideScope, live_wide_naming};

mod areas;
mod idle;
mod passing;
mod release;

pub use areas::{AreaOrigin, ClaimAreas, ClaimAreasError};
pub use idle::{FootprintPaths, IdleAreas, idle_areas};
pub use passing::{AskingRun, Passed, TakeOn, TakeOnRefused, decide_pass_back, decide_take_on};
pub use release::due_for_release;

/// A member holding a work item. The claim is the member's: `session` and `host` record where it
/// was taken, and any session of the member acts on it. It stays live while its own work shows (an
/// edit made under it, whether the server checked it or the hooks reported it with the next
/// heartbeat; a push of its branch; claiming it again; a pull request it waits for) and goes stale
/// `stale_after` after the last of those.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claim {
    /// The item held. A claim has no id of its own; the item keys it.
    pub item: ItemId,
    /// The member holding it.
    pub member: MemberId,
    /// The session that took or last renewed it.
    pub session: SessionId,
    /// The run that owns this claim, when it is tied to a managed worktree.
    pub run: Option<String>,
    /// The host of that session.
    pub host: HostName,
    /// The areas the claim holds while it is live, each declared or gained by an edit, each with
    /// the clock of when its work last showed there.
    pub areas: ClaimAreas,
    /// The areas a wide claim names and why; `None` for an ordinary claim. A wide claim holds none
    /// of them: they are disjoint from `areas`.
    pub wide: Option<WideScope>,
    /// When the member first claimed the item.
    pub claimed_at: OffsetDateTime,
    /// When the member last claimed it again; equal to `claimed_at` until then.
    pub renewed_at: OffsetDateTime,
    /// The last sign of its own work: an edit made under it, whether the server checked it or the
    /// hooks reported it with a heartbeat; a push of its branch; claiming it again.
    pub last_seen: OffsetDateTime,
    /// Whether its holder works on it or its work waits in pull requests.
    pub state: ClaimState,
    /// The branch its work is on in each repository, with where that branch was learned from.
    pub branches: BTreeMap<RepoId, RecordedBranch>,
    /// Whether its work is a feature or debt work; fixed when the claim is made.
    pub kind: ClaimKind,
    /// The areas it declared that another member's debt claim holds, each waiting to be handed
    /// over from that claim. Disjoint from `areas`, and only a feature claim has any.
    pub pending: BTreeMap<QualifiedArea, PendingArea>,
}

impl Claim {
    /// Whether this claim can collide with another claim in the branch radar.
    pub(crate) fn can_overlap(&self, other: &Self) -> bool {
        self.item != other.item
            && (self.member != other.member || self.run.is_some() || other.run.is_some())
    }

    /// Whether the claim is live: in review, or seen within `stale_after` of `now`. A claim in
    /// review never goes stale, since its open pull requests are its sign of life; a claim seen in
    /// the future (another machine's clock running ahead) is live.
    pub fn is_live(&self, now: OffsetDateTime, stale_after: Duration) -> bool {
        self.state.is_in_review() || now - self.last_seen <= stale_after
    }

    /// Whether its holder works on it, rather than waiting for its pull requests.
    pub fn is_working(&self) -> bool {
        !self.state.is_in_review()
    }

    /// Whether the claim holds the area, declared or gained. The areas a wide claim names are not
    /// held.
    pub fn holds(&self, area: &QualifiedArea) -> bool {
        self.areas.contains(area)
    }

    /// Takes an edit of its own work at `now`, made in `areas`: the claim is seen now, and each of
    /// those areas it holds, declared or gained, starts its clock again at `now`. An area it does
    /// not hold changes nothing. Every edit attributed to the claim comes here, whether the server
    /// checked it or the hooks reported it with a heartbeat.
    pub fn saw_work<'a>(
        &mut self,
        areas: impl IntoIterator<Item = &'a QualifiedArea>,
        now: OffsetDateTime,
    ) {
        self.last_seen = now;
        for area in areas {
            self.areas.note_edit(area, now);
        }
    }

    /// Whether the claim waits for the area to be handed over to it.
    pub fn waits_for(&self, area: &QualifiedArea) -> bool {
        self.pending.contains_key(area)
    }

    /// The conversation that asks the debt claim on `from` for the areas this claim waits for from
    /// it, when one was started.
    pub fn request_from(&self, from: ItemId) -> Option<ThreadId> {
        self.pending
            .values()
            .filter(|pending| pending.from == from)
            .find_map(|pending| pending.request)
    }

    /// Records `thread` as the conversation asking the debt claim on `from` for every area this
    /// claim waits for from it.
    pub fn note_request(&mut self, from: ItemId, thread: ThreadId) {
        for pending in self
            .pending
            .values_mut()
            .filter(|pending| pending.from == from)
        {
            pending.request = Some(thread);
        }
    }

    /// Whether the claim is wide and its scope names the area.
    pub fn names_wide(&self, area: &QualifiedArea) -> bool {
        self.wide.as_ref().is_some_and(|scope| scope.names(area))
    }

    /// The branch its work is on in the repository, when one was recorded.
    pub fn branch(&self, repo: &RepoId) -> Option<&BranchName> {
        self.branches.get(repo).map(|recorded| &recorded.branch)
    }

    /// Where the branch its work is on in the repository was learned from, when one was recorded.
    pub fn branch_source(&self, repo: &RepoId) -> Option<&BranchSource> {
        self.branches.get(repo).map(|recorded| &recorded.source)
    }

    /// The branch its work is on in each repository, in repository order.
    pub fn branch_names(&self) -> impl Iterator<Item = (&RepoId, &BranchName)> {
        self.branches
            .iter()
            .map(|(repo, recorded)| (repo, &recorded.branch))
    }

    /// The claim's member and item.
    pub fn holder(&self) -> Holder {
        Holder {
            member: self.member,
            item: self.item,
        }
    }

    /// Which claim this is among every claim ever made on its item: its item, its member and when
    /// that member took it. A renewal keeps it; a take-over, or a new claim after this one ended,
    /// is another.
    pub fn instance(&self) -> ClaimInstance {
        ClaimInstance {
            item: self.item,
            member: self.member,
            claimed_at: self.claimed_at,
        }
    }
}

/// One claim as a member took it, told apart from every other claim on the same item, before or
/// after it: the item, the member, and when the member first claimed it. Renewing the claim keeps
/// all three; taking it over changes the member and the time, and claiming the item again after
/// the claim ended changes the time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClaimInstance {
    /// The item claimed.
    pub item: ItemId,
    /// The member who took the claim.
    pub member: MemberId,
    /// When they took it.
    pub claimed_at: OffsetDateTime,
}

/// Who holds something: a member, through their claim on an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Holder {
    /// The member.
    pub member: MemberId,
    /// The item of the claim.
    pub item: ItemId,
}

/// A member's request to claim (or take over) a work item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimRequest {
    /// The item.
    pub item: ItemId,
    /// The member claiming.
    pub by: MemberId,
    /// The session asking.
    pub session: SessionId,
    /// The managed run asking, or none for an ordinary claim.
    pub run: Option<String>,
    /// That session's host.
    pub host: HostName,
    /// The areas to declare.
    pub areas: BTreeSet<QualifiedArea>,
    /// The scope to announce the claim over, for a wide claim. A renewal adds these areas to the
    /// scope the claim had and takes this reason; without one, the claim keeps the scope it had.
    pub wide: Option<WideScope>,
    /// The kind of a new claim; `None` for a feature. A claim keeps the kind it was made with: a
    /// renewal naming another kind is refused, and a takeover without one carries on the previous
    /// claim's kind.
    pub kind: Option<ClaimKind>,
}

/// What a successful claim did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimOutcome {
    /// Nobody held the item; this is the new claim.
    New {
        /// The claim to store.
        claim: Claim,
    },
    /// The member already held the item (a stale claim of theirs included). The claim moves to the
    /// asking session and host, keeps `claimed_at` and adds the requested areas to the ones it had.
    /// Each requested area starts its clock again now; an area it keeps without naming it keeps
    /// its clock.
    Renewed {
        /// The claim to store.
        claim: Claim,
        /// Areas the old claim had that it no longer gets: another member's live claim holds them
        /// now, another live wide claim names them now, or the settings no longer declare them.
        dropped_areas: BTreeSet<QualifiedArea>,
    },
}

impl ClaimOutcome {
    /// The claim to store.
    pub fn claim(&self) -> &Claim {
        match self {
            Self::New { claim } | Self::Renewed { claim, .. } => claim,
        }
    }

    /// The same outcome for the claim as it was stored in the end.
    #[must_use]
    pub fn with_claim(self, claim: Claim) -> Self {
        match self {
            Self::New { .. } => Self::New { claim },
            Self::Renewed { dropped_areas, .. } => Self::Renewed {
                claim,
                dropped_areas,
            },
        }
    }
}

/// Why a claim is refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ClaimRefused {
    /// The claim cannot change its run identity or its run's session through renewal.
    #[error("the claim belongs to a different session or run")]
    RunConflict,
    /// Another member's live claim holds the item.
    #[error("another member holds this item")]
    HeldBy {
        /// The holder.
        member: MemberId,
        /// When they claimed it.
        since: OffsetDateTime,
        /// When they were last seen.
        last_seen: OffsetDateTime,
    },
    /// Another member's claim on the item is stale; only an explicit takeover may take it.
    #[error("another member's claim on this item is stale; take it over explicitly")]
    Stale {
        /// The previous holder.
        member: MemberId,
        /// When they were last seen.
        last_seen: OffsetDateTime,
    },
    /// A declared area is held by another member's live claim.
    #[error("the area {area} is held by another member")]
    AreaHeld {
        /// The area.
        area: QualifiedArea,
        /// Its holder.
        member: MemberId,
        /// The item of the holder's claim.
        item: ItemId,
    },
    /// A declared area is not declared by the settings.
    #[error("the project declares no area {area}")]
    UnknownArea {
        /// The area.
        area: QualifiedArea,
    },
    /// An area of the wide scope is named by another live wide claim.
    #[error("the area {area} is already in another member's wide claim")]
    WideOverlap {
        /// The area.
        area: QualifiedArea,
        /// The member of the other wide claim.
        member: MemberId,
        /// Its item.
        item: ItemId,
    },
    /// An area would be both held by the claim and named by its wide scope.
    #[error("the claim cannot both hold {area} and name it in its wide scope")]
    WideAndHeld {
        /// The area.
        area: QualifiedArea,
    },
    /// A declared area waits already to be handed over to another claim: the requester's own, or
    /// another member's.
    #[error("{}", waited_text(area, *item, *own))]
    AreaWaited {
        /// The area.
        area: QualifiedArea,
        /// The member of the claim that waits for it.
        member: MemberId,
        /// That claim's item.
        item: ItemId,
        /// Whether that claim is the requester's own.
        own: bool,
    },
    /// The request names another kind than the claim was made with.
    #[error(
        "the claim was made as {}; release it and claim again to change it",
        kind.code()
    )]
    KindFixed {
        /// The kind the claim has.
        kind: ClaimKind,
    },
}

/// How a refusal says that another claim already waits for an area.
fn waited_text(area: &QualifiedArea, item: ItemId, own: bool) -> String {
    if own {
        format!("your claim #{item} already waits for {area} to be handed over")
    } else {
        format!("the area {area} is waited for by another member's claim #{item}")
    }
}

/// Decides a claim on an item.
///
/// `current` is the item's stored claim, `others` the project's other claims (stale ones are
/// ignored). An area belongs to one member at a time: a requested area another member's live claim
/// holds refuses the whole claim — unless this is a feature claim and that holder's is debt work:
/// then the area is pending on the new claim, waiting to be handed over. An area is pending for one
/// claim at a time, so a requested area another claim already waits for refuses the whole claim
/// too. The same member may hold an area under several claims. A wide claim holds none of the areas
/// its scope names, so another member's wide claim never refuses an area; but one area is named by
/// one live wide claim at a time, and a claim never both holds (or waits for) and names one area.
///
/// # Errors
/// [`ClaimRefused`] naming the first conflict: the item first, then the areas in order.
pub fn decide_claim(
    current: Option<&Claim>,
    others: &[Claim],
    request: &ClaimRequest,
    now: OffsetDateTime,
    settings: &ProjectSettings,
) -> Result<ClaimOutcome, ClaimRefused> {
    let stale_after = settings.stale_after();
    match current {
        Some(existing) if existing.member == request.by => {
            if (existing.run.is_some() || request.run.is_some())
                && (existing.session != request.session || existing.run != request.run)
            {
                return Err(ClaimRefused::RunConflict);
            }
            if request.kind.is_some_and(|kind| kind != existing.kind) {
                return Err(ClaimRefused::KindFixed {
                    kind: existing.kind,
                });
            }
            let live = existing.is_live(now, stale_after);
            let own_held = if live {
                existing.areas.iter().cloned().collect()
            } else {
                BTreeSet::new()
            };
            let takes = check_areas(
                &request.areas,
                others,
                request,
                existing.kind,
                &own_held,
                now,
                settings,
            )?;
            let (kept, mut dropped_areas) =
                keep_free_areas(&existing.areas, others, request, !live, now, settings);
            let (areas, pending) =
                declare(kept, existing.pending.clone(), &request.areas, &takes, now);
            let (wide, dropped_wide) = settle_wide(
                existing.wide.as_ref(),
                others,
                request,
                &held_or_waited(&areas, &pending),
                now,
                settings,
            )?;
            dropped_areas.extend(dropped_wide);
            let claim = Claim {
                session: request.session,
                host: request.host.clone(),
                areas,
                pending,
                wide,
                renewed_at: now,
                last_seen: now,
                ..existing.clone()
            };
            Ok(ClaimOutcome::Renewed {
                claim,
                dropped_areas,
            })
        }
        Some(existing) if existing.is_live(now, stale_after) => Err(ClaimRefused::HeldBy {
            member: existing.member,
            since: existing.claimed_at,
            last_seen: existing.last_seen,
        }),
        Some(existing) => Err(ClaimRefused::Stale {
            member: existing.member,
            last_seen: existing.last_seen,
        }),
        None => {
            let kind = request.kind.unwrap_or_default();
            let takes = check_areas(
                &request.areas,
                others,
                request,
                kind,
                &BTreeSet::new(),
                now,
                settings,
            )?;
            let (areas, pending) = declare(
                ClaimAreas::default(),
                BTreeMap::new(),
                &request.areas,
                &takes,
                now,
            );
            let (wide, _) = settle_wide(
                None,
                others,
                request,
                &held_or_waited(&areas, &pending),
                now,
                settings,
            )?;
            Ok(ClaimOutcome::New {
                claim: new_claim(request, kind, areas, pending, wide, now),
            })
        }
    }
}

/// A takeover of another member's stale claim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Takeover {
    /// The stale claim that ends.
    pub previous: Claim,
    /// The claim to store. It holds the requested areas, declared, and those of the previous claim
    /// that nobody else holds or waits for now, each with the origin it had there and its clock
    /// started at the takeover, since the claim is a new one; it carries on the
    /// previous claim's kind unless the request names one, the areas the previous claim waited for
    /// when it is a feature claim, and the previous claim's wide scope as far as no other live wide
    /// claim names it now.
    pub claim: Claim,
    /// Areas of the previous claim it does not get: another member's live claim holds them,
    /// another claim waits for them to be handed over, another live wide claim names them, or the
    /// settings no longer declare them.
    pub dropped_areas: BTreeSet<QualifiedArea>,
}

/// Why a takeover is refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TakeoverRefused {
    /// Nobody holds the item; claim it instead.
    #[error("nobody holds this item; claim it instead")]
    NothingToTake,
    /// The member's own claim; claim it again instead.
    #[error("this claim is yours; claim the item again to renew it")]
    OwnClaim,
    /// The holder's claim is live.
    #[error("the holder's claim is live; message them instead")]
    NotStale {
        /// The holder.
        member: MemberId,
        /// When they were last seen.
        last_seen: OffsetDateTime,
    },
    /// A requested area is held by another member's live claim.
    #[error("the area {area} is held by another member")]
    AreaHeld {
        /// The area.
        area: QualifiedArea,
        /// Its holder.
        member: MemberId,
        /// The item of the holder's claim.
        item: ItemId,
    },
    /// A requested area is not declared by the settings.
    #[error("the project declares no area {area}")]
    UnknownArea {
        /// The area.
        area: QualifiedArea,
    },
    /// An area of the requested wide scope is named by another live wide claim.
    #[error("the area {area} is already in another member's wide claim")]
    WideOverlap {
        /// The area.
        area: QualifiedArea,
        /// The member of the other wide claim.
        member: MemberId,
        /// Its item.
        item: ItemId,
    },
    /// An area would be both held by the claim and named by its wide scope.
    #[error("the claim cannot both hold {area} and name it in its wide scope")]
    WideAndHeld {
        /// The area.
        area: QualifiedArea,
    },
    /// A requested area waits already to be handed over to another claim.
    #[error("{}", waited_text(area, *item, *own))]
    AreaWaited {
        /// The area.
        area: QualifiedArea,
        /// The member of the claim that waits for it.
        member: MemberId,
        /// That claim's item.
        item: ItemId,
        /// Whether that claim is the requester's own.
        own: bool,
    },
}

/// Decides an explicit takeover of the item's claim. Only another member's stale claim can be taken.
///
/// # Errors
/// [`TakeoverRefused`] naming why not.
pub fn decide_takeover(
    current: Option<&Claim>,
    others: &[Claim],
    request: &ClaimRequest,
    now: OffsetDateTime,
    settings: &ProjectSettings,
) -> Result<Takeover, TakeoverRefused> {
    let previous = current.ok_or(TakeoverRefused::NothingToTake)?;
    if previous.member == request.by {
        return Err(TakeoverRefused::OwnClaim);
    }
    if previous.is_live(now, settings.stale_after()) {
        return Err(TakeoverRefused::NotStale {
            member: previous.member,
            last_seen: previous.last_seen,
        });
    }
    let kind = request.kind.unwrap_or(previous.kind);
    let takes = check_areas(
        &request.areas,
        others,
        request,
        kind,
        &BTreeSet::new(),
        now,
        settings,
    )?;
    let (kept, mut dropped_areas) =
        keep_free_areas(&previous.areas, others, request, true, now, settings);
    let inherited = if kind.takes_from(ClaimKind::Debt) {
        previous.pending.clone()
    } else {
        BTreeMap::new()
    };
    let (mut areas, pending) = declare(kept, inherited, &request.areas, &takes, now);
    areas.restart_clocks(now);
    let (wide, dropped_wide) = settle_wide(
        previous.wide.as_ref(),
        others,
        request,
        &held_or_waited(&areas, &pending),
        now,
        settings,
    )?;
    dropped_areas.extend(dropped_wide);
    Ok(Takeover {
        previous: previous.clone(),
        claim: new_claim(request, kind, areas, pending, wide, now),
        dropped_areas,
    })
}

/// A claim the holder released.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Released {
    /// The claim that ends.
    pub claim: Claim,
}

/// A claim the holder completed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completed {
    /// The claim that ends.
    pub claim: Claim,
}

/// Why a release or completion is refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum HolderOnly {
    /// Nobody holds the item.
    #[error("nobody holds this item")]
    NoClaim,
    /// Someone else holds it.
    #[error("only the member holding this item may do that")]
    NotHolder {
        /// The holder.
        member: MemberId,
    },
}

fn holder_only(current: Option<&Claim>, by: MemberId) -> Result<&Claim, HolderOnly> {
    let claim = current.ok_or(HolderOnly::NoClaim)?;
    if claim.member == by {
        Ok(claim)
    } else {
        Err(HolderOnly::NotHolder {
            member: claim.member,
        })
    }
}

/// Decides a release. Only the holder releases, whether their claim is live or stale.
///
/// # Errors
/// [`HolderOnly`] when nobody or somebody else holds the item.
pub fn decide_release(current: Option<&Claim>, by: MemberId) -> Result<Released, HolderOnly> {
    holder_only(current, by).map(|claim| Released {
        claim: claim.clone(),
    })
}

/// Decides a completion. Only the holder completes.
///
/// # Errors
/// [`HolderOnly`] when nobody or somebody else holds the item.
pub fn decide_complete(current: Option<&Claim>, by: MemberId) -> Result<Completed, HolderOnly> {
    holder_only(current, by).map(|claim| Completed {
        claim: claim.clone(),
    })
}

/// A claim that gave areas up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Narrowed {
    /// The claim to store: it neither holds nor waits for the areas any more. A narrowing by its
    /// holder also saw it now; areas given back without its holder leave when it was last seen.
    pub claim: Claim,
    /// The areas it gave up: those asked for that it held or waited for, in order.
    pub areas: BTreeSet<QualifiedArea>,
    /// The waits it gave up, by area, as they stood.
    pub withdrawn: BTreeMap<QualifiedArea, PendingArea>,
    /// Why those waits ended, as the debt holders they asked are told: the holder gave the areas
    /// up, or the server did on its own and says why.
    pub reason: WithdrawReason,
}

/// Decides a narrowing: the holder gives areas of their claim up, live or stale, and stops waiting
/// for any of them that are pending. An area the claim neither holds nor waits for is no part of
/// it, so asking for it changes nothing.
///
/// # Errors
/// [`HolderOnly`] when nobody or somebody else holds the item.
pub fn decide_narrow(
    current: Option<&Claim>,
    by: MemberId,
    areas: &BTreeSet<QualifiedArea>,
    now: OffsetDateTime,
) -> Result<Narrowed, HolderOnly> {
    let mut narrowed = give_up(holder_only(current, by)?, areas, WithdrawReason::Narrowed);
    narrowed.claim.last_seen = now;
    Ok(narrowed)
}

/// Decides giving areas of a claim back without its holder, as the server does on its own when
/// nothing of the claim's work showed in them: the claim neither holds nor waits for those of
/// `areas` it held or waited for, and nothing else changes. It is no sign of the claim's work, so
/// when the claim was last seen stays as it was. A wait it ends is withdrawn as `returned`.
pub fn decide_return(claim: &Claim, areas: &BTreeSet<QualifiedArea>) -> Narrowed {
    give_up(claim, areas, WithdrawReason::Returned)
}

/// Decides handing a claim's work on without its holder, as the server does when the item's
/// tracker moves it into a state at which areas are freed: the claim gives up every area it holds
/// and every area it waits for, and keeps its item. As with [`decide_return`], nothing else
/// changes and when the claim was last seen stays as it was. A claim that neither holds nor waits
/// for an area gives nothing up. A wait it ends is withdrawn as `handed_on`.
pub fn decide_hand_on(claim: &Claim) -> Narrowed {
    give_up(
        claim,
        &held_or_waited(&claim.areas, &claim.pending),
        WithdrawReason::HandedOn,
    )
}

/// The claim without those of `areas` it holds or waits for, what it gave up, and `reason` as why
/// the waits it gave up ended.
fn give_up(claim: &Claim, areas: &BTreeSet<QualifiedArea>, reason: WithdrawReason) -> Narrowed {
    let mut claim = claim.clone();
    let given: BTreeSet<QualifiedArea> = areas
        .iter()
        .filter(|area| claim.holds(area) || claim.waits_for(area))
        .cloned()
        .collect();
    let mut withdrawn = BTreeMap::new();
    for area in &given {
        claim.areas.remove(area);
        if let Some(pending) = claim.pending.remove(area) {
            withdrawn.insert(area.clone(), pending);
        }
    }
    Narrowed {
        claim,
        areas: given,
        withdrawn,
        reason,
    }
}

/// A claim an admin ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForceReleased {
    /// The claim that ends.
    pub claim: Claim,
}

/// Why a forced release is refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ForceReleaseRefused {
    /// The caller is not an admin.
    #[error("only an admin may force a release")]
    NotAdmin,
    /// Nobody holds the item.
    #[error("nobody holds this item")]
    NoClaim,
}

/// Decides a forced release, which only an admin may do.
///
/// # Errors
/// [`ForceReleaseRefused`] when the caller is no admin or nobody holds the item.
pub fn decide_force_release(
    current: Option<&Claim>,
    by: Role,
) -> Result<ForceReleased, ForceReleaseRefused> {
    if !by.is_admin() {
        return Err(ForceReleaseRefused::NotAdmin);
    }
    let claim = current.ok_or(ForceReleaseRefused::NoClaim)?;
    Ok(ForceReleased {
        claim: claim.clone(),
    })
}

/// The live claim of another member than `me` that holds the area; the lowest item when, against
/// the rules, several do.
pub fn held_by_other<'a, I>(
    area: &QualifiedArea,
    me: MemberId,
    claims: I,
    now: OffsetDateTime,
    stale_after: Duration,
) -> Option<&'a Claim>
where
    I: IntoIterator<Item = &'a Claim>,
{
    claims
        .into_iter()
        .filter(|claim| claim.member != me && claim.is_live(now, stale_after) && claim.holds(area))
        .min_by_key(|claim| claim.item)
}

/// The claim a member's edits are attributed to when nothing else decides: of their live claims,
/// the one most recently claimed or renewed, the lowest item on a tie.
pub fn target_claim<'a, I>(claims: I) -> Option<&'a Claim>
where
    I: IntoIterator<Item = &'a Claim>,
{
    claims
        .into_iter()
        .max_by_key(|claim| (claim.renewed_at, Reverse(claim.item)))
}

fn new_claim(
    request: &ClaimRequest,
    kind: ClaimKind,
    areas: ClaimAreas,
    pending: BTreeMap<QualifiedArea, PendingArea>,
    wide: Option<WideScope>,
    now: OffsetDateTime,
) -> Claim {
    Claim {
        item: request.item,
        member: request.by,
        session: request.session,
        run: request.run.clone(),
        host: request.host.clone(),
        areas,
        wide,
        claimed_at: now,
        renewed_at: now,
        last_seen: now,
        state: ClaimState::Working,
        branches: BTreeMap::new(),
        kind,
        pending,
    }
}

/// Checks each requested area for a claim of `kind`, answering, for those other members hold only
/// under debt claims this claim may wait for, the item of the lowest of those claims. One live
/// claim of another member that a claim of `kind` does not take from refuses the area, whatever
/// else holds it. `own_held` are the areas the
/// requester's own live claim on the item already holds: another claim waiting for one of those
/// waits for this claim, which keeps it.
fn check_areas(
    areas: &BTreeSet<QualifiedArea>,
    others: &[Claim],
    request: &ClaimRequest,
    kind: ClaimKind,
    own_held: &BTreeSet<QualifiedArea>,
    now: OffsetDateTime,
    settings: &ProjectSettings,
) -> Result<BTreeMap<QualifiedArea, ItemId>, AreaConflict> {
    let mut takes = BTreeMap::new();
    for area in areas {
        if settings.area(area).is_none() {
            return Err(AreaConflict::Unknown { area: area.clone() });
        }
        let other_items = || others.iter().filter(|claim| claim.item != request.item);
        if !own_held.contains(area)
            && let Some(waiting) = pending_elsewhere(area, request.item, other_items())
        {
            return Err(AreaConflict::Waited {
                area: area.clone(),
                member: waiting.member,
                item: waiting.item,
                own: waiting.member == request.by,
            });
        }
        let mut holders: Vec<&Claim> = other_items()
            .filter(|claim| {
                claim.member != request.by
                    && claim.is_live(now, settings.stale_after())
                    && claim.holds(area)
            })
            .collect();
        holders.sort_by_key(|claim| claim.item);
        if let Some(blocking) = holders.iter().find(|holder| !kind.takes_from(holder.kind)) {
            return Err(AreaConflict::Held {
                area: area.clone(),
                member: blocking.member,
                item: blocking.item,
            });
        }
        if let Some(holder) = holders.first() {
            takes.insert(area.clone(), holder.item);
        }
    }
    Ok(takes)
}

/// The areas a claim holds and waits for once the requested areas are declared at `now` on top of
/// `held` and `pending`: a requested area another claim holds and this one may take waits for it —
/// a wait for that same claim keeps when it was asked for — and every other one is held as
/// declared, a gained one too, its clock started at `now`, and waits no more. The areas of `held`
/// not requested keep their origin and their clock.
fn declare(
    mut held: ClaimAreas,
    mut pending: BTreeMap<QualifiedArea, PendingArea>,
    requested: &BTreeSet<QualifiedArea>,
    takes: &BTreeMap<QualifiedArea, ItemId>,
    now: OffsetDateTime,
) -> (ClaimAreas, BTreeMap<QualifiedArea, PendingArea>) {
    for area in requested {
        match takes.get(area) {
            Some(from) => {
                if pending.get(area).is_none_or(|entry| entry.from != *from) {
                    pending.insert(area.clone(), PendingArea::waiting_for(*from));
                }
            }
            None => {
                pending.remove(area);
                held.declare(area.clone(), now);
            }
        }
    }
    (held, pending)
}

/// The areas a claim holds or waits for, which its wide scope may not name.
fn held_or_waited(
    held: &BTreeSet<QualifiedArea>,
    pending: &BTreeMap<QualifiedArea, PendingArea>,
) -> BTreeSet<QualifiedArea> {
    held.iter().chain(pending.keys()).cloned().collect()
}

/// A requested area that cannot be declared.
enum AreaConflict {
    Held {
        area: QualifiedArea,
        member: MemberId,
        item: ItemId,
    },
    Waited {
        area: QualifiedArea,
        member: MemberId,
        item: ItemId,
        own: bool,
    },
    Unknown {
        area: QualifiedArea,
    },
    WideOverlap {
        area: QualifiedArea,
        member: MemberId,
        item: ItemId,
    },
    WideAndHeld {
        area: QualifiedArea,
    },
}

impl From<AreaConflict> for ClaimRefused {
    fn from(conflict: AreaConflict) -> Self {
        match conflict {
            AreaConflict::Held { area, member, item } => Self::AreaHeld { area, member, item },
            AreaConflict::Waited {
                area,
                member,
                item,
                own,
            } => Self::AreaWaited {
                area,
                member,
                item,
                own,
            },
            AreaConflict::Unknown { area } => Self::UnknownArea { area },
            AreaConflict::WideOverlap { area, member, item } => {
                Self::WideOverlap { area, member, item }
            }
            AreaConflict::WideAndHeld { area } => Self::WideAndHeld { area },
        }
    }
}

impl From<AreaConflict> for TakeoverRefused {
    fn from(conflict: AreaConflict) -> Self {
        match conflict {
            AreaConflict::Held { area, member, item } => Self::AreaHeld { area, member, item },
            AreaConflict::Waited {
                area,
                member,
                item,
                own,
            } => Self::AreaWaited {
                area,
                member,
                item,
                own,
            },
            AreaConflict::Unknown { area } => Self::UnknownArea { area },
            AreaConflict::WideOverlap { area, member, item } => {
                Self::WideOverlap { area, member, item }
            }
            AreaConflict::WideAndHeld { area } => Self::WideAndHeld { area },
        }
    }
}

/// The wide scope a claim ends up with, and the inherited areas it loses.
///
/// The requested scope must name declared areas no other live wide claim names; an inherited
/// scope keeps the areas that still pass and drops the rest. The two are merged, the requested
/// reason winning. The result names no area of `held`.
fn settle_wide(
    inherited: Option<&WideScope>,
    others: &[Claim],
    request: &ClaimRequest,
    held: &BTreeSet<QualifiedArea>,
    now: OffsetDateTime,
    settings: &ProjectSettings,
) -> Result<(Option<WideScope>, BTreeSet<QualifiedArea>), AreaConflict> {
    let stale_after = settings.stale_after();
    let named_elsewhere = |area: &QualifiedArea| {
        live_wide_naming(
            area,
            others.iter().filter(|claim| claim.item != request.item),
            now,
            stale_after,
        )
    };
    if let Some(requested) = &request.wide {
        for area in requested.areas() {
            if settings.area(area).is_none() {
                return Err(AreaConflict::Unknown { area: area.clone() });
            }
            if let Some(other) = named_elsewhere(area) {
                return Err(AreaConflict::WideOverlap {
                    area: area.clone(),
                    member: other.member,
                    item: other.item,
                });
            }
        }
    }
    let (kept, dropped): (BTreeSet<QualifiedArea>, BTreeSet<QualifiedArea>) =
        inherited
            .map(|scope| {
                scope.areas().iter().cloned().partition(|area| {
                    settings.area(area).is_some() && named_elsewhere(area).is_none()
                })
            })
            .unwrap_or_default();
    let mut names = kept;
    let reason = match (&request.wide, inherited) {
        (Some(requested), _) => {
            names.extend(requested.areas().iter().cloned());
            requested.reason().clone()
        }
        (None, Some(scope)) => scope.reason().clone(),
        (None, None) => return Ok((None, dropped)),
    };
    if let Some(area) = names.intersection(held).next() {
        return Err(AreaConflict::WideAndHeld { area: area.clone() });
    }
    Ok((WideScope::new(names, reason).ok(), dropped))
}

/// Splits inherited areas into those the request may keep, each with its origin, and those it may
/// not: an area the settings no longer declare, or another member's live claim holds, is not kept,
/// nor, when the claim they come from is stale, one another live claim waits for, which that claim
/// gets instead. A stale claim's wait takes nothing: it is withdrawn when the pending areas are
/// settled.
fn keep_free_areas(
    inherited: &ClaimAreas,
    others: &[Claim],
    request: &ClaimRequest,
    inherited_stale: bool,
    now: OffsetDateTime,
    settings: &ProjectSettings,
) -> (ClaimAreas, BTreeSet<QualifiedArea>) {
    let other_items = || others.iter().filter(|claim| claim.item != request.item);
    let mut kept = inherited.clone();
    let mut dropped = BTreeSet::new();
    kept.retain(|area| {
        let free = settings.area(area).is_some()
            && held_by_other(area, request.by, other_items(), now, settings.stale_after())
                .is_none()
            && !(inherited_stale
                && pending_elsewhere(area, request.item, other_items())
                    .is_some_and(|waiting| waiting.is_live(now, settings.stale_after())));
        if !free {
            dropped.insert(area.clone());
        }
        free
    });
    (kept, dropped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{ALICE, BOB, CAROL, area, areas, at, claim, request, two_repo_settings};

    #[test]
    fn liveness_is_measured_from_last_seen() {
        let settings = two_repo_settings();
        let stale_after = settings.stale_after();
        let c = claim(1, ALICE, &[], 0);
        assert!(c.is_live(at(0), stale_after));
        assert!(c.is_live(at(0) + stale_after, stale_after));
        assert!(!c.is_live(at(0) + stale_after + Duration::seconds(1), stale_after));
        assert!(
            c.is_live(at(-10), stale_after),
            "a clock behind the claim still sees it live"
        );
    }

    #[test]
    fn a_blocked_item_is_claimed_and_its_blockers_are_there_to_warn_about() {
        use crate::dependency::{Dependency, DependencySource, blockers};
        use crate::item::ItemStatus;

        let settings = two_repo_settings();
        let graph = [Dependency {
            item: ItemId(1),
            blocked_by: ItemId(2),
            source: DependencySource::Imported,
        }];
        let outcome = decide_claim(None, &[], &request(1, ALICE, &[]), at(5), &settings);
        assert!(
            matches!(outcome, Ok(ClaimOutcome::New { .. })),
            "{outcome:?}"
        );
        let open = |_: ItemId| Some((ItemStatus::Open, false));
        assert_eq!(blockers(ItemId(1), &graph, open), [ItemId(2)]);
    }

    #[test]
    fn a_free_item_is_claimed() {
        let settings = two_repo_settings();
        let req = request(1, ALICE, &["api:billing"]);
        let outcome = decide_claim(None, &[], &req, at(5), &settings).unwrap();
        let ClaimOutcome::New { claim } = outcome else {
            panic!("expected a new claim, got {outcome:?}");
        };
        assert_eq!(claim.member, ALICE);
        assert_eq!(claim.areas, areas(&["api:billing"]));
        assert_eq!(
            (claim.claimed_at, claim.renewed_at, claim.last_seen),
            (at(5), at(5), at(5))
        );
    }

    #[test]
    fn another_members_live_claim_refuses_with_its_holder() {
        let settings = two_repo_settings();
        let current = claim(1, BOB, &[], 0);
        let refused = decide_claim(
            Some(&current),
            &[],
            &request(1, ALICE, &[]),
            at(10),
            &settings,
        );
        assert_eq!(
            refused,
            Err(ClaimRefused::HeldBy {
                member: BOB,
                since: at(0),
                last_seen: at(0)
            })
        );
    }

    #[test]
    fn another_members_stale_claim_needs_a_takeover() {
        let settings = two_repo_settings();
        let current = claim(1, BOB, &[], 0);
        let late = at(0) + settings.stale_after() + Duration::minutes(1);
        let refused = decide_claim(
            Some(&current),
            &[],
            &request(1, ALICE, &[]),
            late,
            &settings,
        );
        assert_eq!(
            refused,
            Err(ClaimRefused::Stale {
                member: BOB,
                last_seen: at(0)
            })
        );
    }

    #[test]
    fn an_area_another_member_holds_refuses_the_claim() {
        let settings = two_repo_settings();
        let others = [claim(2, BOB, &["api:billing"], 0)];
        let refused = decide_claim(
            None,
            &others,
            &request(1, ALICE, &["api:search", "api:billing"]),
            at(1),
            &settings,
        );
        assert_eq!(
            refused,
            Err(ClaimRefused::AreaHeld {
                area: area("api:billing"),
                member: BOB,
                item: crate::ids::ItemId(2)
            })
        );
    }

    #[test]
    fn a_stale_holder_does_not_hold_its_areas() {
        let settings = two_repo_settings();
        let others = [claim(2, BOB, &["api:billing"], 0)];
        let late = at(0) + settings.stale_after() + Duration::minutes(1);
        let outcome = decide_claim(
            None,
            &others,
            &request(1, ALICE, &["api:billing"]),
            late,
            &settings,
        );
        assert!(matches!(outcome, Ok(ClaimOutcome::New { .. })));
    }

    #[test]
    fn one_member_may_hold_an_area_under_several_claims() {
        let settings = two_repo_settings();
        let others = [claim(2, ALICE, &["api:billing"], 0)];
        let outcome = decide_claim(
            None,
            &others,
            &request(1, ALICE, &["api:billing"]),
            at(1),
            &settings,
        );
        assert!(matches!(outcome, Ok(ClaimOutcome::New { .. })));
    }

    #[test]
    fn an_area_name_reused_in_two_repositories_is_two_areas() {
        let settings = two_repo_settings();
        let others = [claim(2, BOB, &["api:billing"], 0)];
        let outcome = decide_claim(
            None,
            &others,
            &request(1, ALICE, &["web:billing"]),
            at(1),
            &settings,
        );
        assert!(matches!(outcome, Ok(ClaimOutcome::New { .. })));
    }

    #[test]
    fn a_claim_may_span_repositories() {
        let settings = two_repo_settings();
        let req = request(1, ALICE, &["api:billing", "web:checkout"]);
        let outcome = decide_claim(None, &[], &req, at(1), &settings).unwrap();
        assert_eq!(
            outcome.claim().areas,
            areas(&["api:billing", "web:checkout"])
        );
    }

    #[test]
    fn an_undeclared_area_is_refused() {
        let settings = two_repo_settings();
        let refused = decide_claim(
            None,
            &[],
            &request(1, ALICE, &["web:search"]),
            at(1),
            &settings,
        );
        assert_eq!(
            refused,
            Err(ClaimRefused::UnknownArea {
                area: area("web:search")
            })
        );
    }

    #[test]
    fn a_member_renewing_their_own_stale_claim_keeps_it_and_unions_areas() {
        let settings = two_repo_settings();
        let current = claim(1, ALICE, &["api:billing"], 0);
        let late = at(0) + settings.stale_after() + Duration::hours(1);
        let mut req = request(1, ALICE, &["web:checkout"]);
        req.session = SessionId(99);
        let outcome = decide_claim(Some(&current), &[], &req, late, &settings).unwrap();
        let ClaimOutcome::Renewed {
            claim,
            dropped_areas,
        } = outcome
        else {
            panic!("expected a renewal, got {outcome:?}");
        };
        assert_eq!(claim.claimed_at, at(0));
        assert_eq!((claim.renewed_at, claim.last_seen), (late, late));
        assert_eq!(claim.session, SessionId(99));
        assert_eq!(claim.areas, areas(&["api:billing", "web:checkout"]));
        assert!(dropped_areas.is_empty());
    }

    #[test]
    fn a_renewal_declares_a_gained_area_it_names_and_keeps_the_others_gained() {
        let settings = two_repo_settings();
        let mut current = claim(1, ALICE, &["api:billing"], 0);
        current.areas.gain(area("api:search"), at(1));
        current.areas.gain(area("web:checkout"), at(2));
        let req = request(1, ALICE, &["api:search"]);
        let outcome = decide_claim(Some(&current), &[], &req, at(5), &settings).unwrap();
        let held = &outcome.claim().areas;
        assert_eq!(held, &areas(&["api:billing", "api:search", "web:checkout"]));
        assert_eq!(held.gained(), &areas(&["web:checkout"]));
        assert!(held.declares(&area("api:search")));
    }

    #[test]
    fn a_renewal_restarts_the_clock_of_each_area_it_names_and_keeps_the_others() {
        let settings = two_repo_settings();
        let mut current = claim(1, ALICE, &["api:billing", "api:search"], 0);
        current.areas.gain(area("web:checkout"), at(2));
        let named = decide_claim(
            Some(&current),
            &[],
            &request(1, ALICE, &["api:search", "web:billing"]),
            at(50),
            &settings,
        )
        .unwrap();
        let clocks: Vec<(String, OffsetDateTime)> = named
            .claim()
            .areas
            .clocks()
            .iter()
            .map(|(area, clock)| (area.to_string(), *clock))
            .collect();
        assert_eq!(
            clocks,
            [
                ("api:billing".to_owned(), at(0)),
                ("api:search".to_owned(), at(50)),
                ("web:billing".to_owned(), at(50)),
                ("web:checkout".to_owned(), at(2)),
            ]
        );
        let late = at(0) + settings.stale_after() + Duration::hours(1);
        let unnamed = decide_claim(
            Some(&current),
            &[],
            &request(1, ALICE, &[]),
            late,
            &settings,
        )
        .unwrap();
        assert_eq!(
            unnamed.claim().areas.clocks(),
            current.areas.clocks(),
            "a renewal that names no area keeps the clocks the claim had, stale or not"
        );
        assert_eq!(unnamed.claim().last_seen, late);
    }

    #[test]
    fn a_takeover_keeps_each_inherited_areas_origin_and_starts_its_clock() {
        let settings = two_repo_settings();
        let mut previous = claim(1, BOB, &["api:billing"], 0);
        previous.areas.gain(area("api:search"), at(1));
        let late = at(0) + settings.stale_after() + Duration::hours(1);
        let taken = decide_takeover(
            Some(&previous),
            &[],
            &request(1, ALICE, &["web:checkout"]),
            late,
            &settings,
        )
        .unwrap();
        assert_eq!(
            taken.claim.areas,
            areas(&["api:billing", "api:search", "web:checkout"])
        );
        assert_eq!(taken.claim.areas.gained(), &areas(&["api:search"]));
        assert!(
            taken
                .claim
                .areas
                .clocks()
                .values()
                .all(|clock| *clock == late),
            "a takeover is a new claim, so every area it keeps starts its clock then"
        );
    }

    #[test]
    fn a_renewal_keeps_the_claim_instance_and_a_takeover_or_a_new_claim_gives_another() {
        let settings = two_repo_settings();
        let first = decide_claim(None, &[], &request(1, BOB, &[]), at(0), &settings).unwrap();
        let instance = first.claim().instance();
        assert_eq!(
            instance,
            ClaimInstance {
                item: ItemId(1),
                member: BOB,
                claimed_at: at(0),
            }
        );
        let late = at(0) + settings.stale_after() + Duration::hours(1);
        let renewed = decide_claim(
            Some(first.claim()),
            &[],
            &request(1, BOB, &["api:billing"]),
            late,
            &settings,
        )
        .unwrap();
        assert_eq!(
            renewed.claim().instance(),
            instance,
            "a renewal, even of a stale claim with new areas, is the same claim"
        );
        let taken = decide_takeover(
            Some(first.claim()),
            &[],
            &request(1, ALICE, &[]),
            late,
            &settings,
        )
        .unwrap();
        assert_ne!(taken.claim.instance(), instance, "another member's claim");
        assert_eq!(taken.previous.instance(), instance);
        let again = decide_claim(None, &[], &request(1, BOB, &[]), late, &settings).unwrap();
        assert_ne!(
            again.claim().instance(),
            instance,
            "the same member claiming the item at another time"
        );
        let mut elsewhere = first.claim().clone();
        elsewhere.item = ItemId(2);
        assert_ne!(elsewhere.instance(), instance, "a claim on another item");
    }

    #[test]
    fn renewing_twice_with_the_same_areas_changes_only_the_times() {
        let settings = two_repo_settings();
        let req = request(1, ALICE, &["api:billing"]);
        let first = decide_claim(None, &[], &req, at(0), &settings).unwrap();
        let again = decide_claim(Some(first.claim()), &[], &req, at(3), &settings).unwrap();
        assert_eq!(*again.claim().areas, *first.claim().areas);
        assert_eq!(again.claim().areas.gained(), first.claim().areas.gained());
        assert_eq!(again.claim().claimed_at, first.claim().claimed_at);
        assert_eq!(again.claim().renewed_at, at(3));
        assert_eq!(again.claim().areas.clock(&area("api:billing")), Some(at(3)));
    }

    #[test]
    fn renewal_drops_an_old_area_someone_took_while_the_claim_was_stale() {
        let settings = two_repo_settings();
        let current = claim(1, ALICE, &["api:billing", "api:search"], 0);
        let late = at(0) + settings.stale_after() + Duration::hours(1);
        let others = [claim(2, BOB, &["api:billing"], 60 * 25)];
        let outcome = decide_claim(
            Some(&current),
            &others,
            &request(1, ALICE, &[]),
            late,
            &settings,
        )
        .unwrap();
        let ClaimOutcome::Renewed {
            claim,
            dropped_areas,
        } = outcome
        else {
            panic!("expected a renewal");
        };
        assert_eq!(claim.areas, areas(&["api:search"]));
        assert_eq!(dropped_areas, areas(&["api:billing"]));
    }

    #[test]
    fn renewal_refuses_a_newly_requested_area_another_member_holds() {
        let settings = two_repo_settings();
        let current = claim(1, ALICE, &[], 0);
        let others = [claim(2, BOB, &["api:search"], 0)];
        let refused = decide_claim(
            Some(&current),
            &others,
            &request(1, ALICE, &["api:search"]),
            at(1),
            &settings,
        );
        assert!(matches!(refused, Err(ClaimRefused::AreaHeld { .. })));
    }

    #[test]
    fn takeover_outcomes() {
        let settings = two_repo_settings();
        let late = at(0) + settings.stale_after() + Duration::minutes(1);
        let bob_stale = claim(1, BOB, &["api:billing", "api:search"], 0);
        let others = [claim(2, CAROL, &["api:search"], 60 * 25)];
        let taken = decide_takeover(
            Some(&bob_stale),
            &others,
            &request(1, ALICE, &["web:checkout"]),
            late,
            &settings,
        )
        .unwrap();
        assert_eq!(taken.previous, bob_stale);
        assert_eq!(taken.claim.member, ALICE);
        assert_eq!(taken.claim.claimed_at, late);
        assert_eq!(taken.claim.areas, areas(&["api:billing", "web:checkout"]));
        assert_eq!(taken.dropped_areas, areas(&["api:search"]));

        assert_eq!(
            decide_takeover(None, &[], &request(1, ALICE, &[]), late, &settings),
            Err(TakeoverRefused::NothingToTake)
        );
        let mine = claim(1, ALICE, &[], 0);
        assert_eq!(
            decide_takeover(Some(&mine), &[], &request(1, ALICE, &[]), late, &settings),
            Err(TakeoverRefused::OwnClaim)
        );
        let bob_live = claim(1, BOB, &[], 0);
        assert_eq!(
            decide_takeover(
                Some(&bob_live),
                &[],
                &request(1, ALICE, &[]),
                at(5),
                &settings
            ),
            Err(TakeoverRefused::NotStale {
                member: BOB,
                last_seen: at(0)
            })
        );
        assert!(matches!(
            decide_takeover(
                Some(&bob_stale),
                &others,
                &request(1, ALICE, &["api:search"]),
                late,
                &settings
            ),
            Err(TakeoverRefused::AreaHeld { .. })
        ));
        assert!(matches!(
            decide_takeover(
                Some(&bob_stale),
                &[],
                &request(1, ALICE, &["web:search"]),
                late,
                &settings
            ),
            Err(TakeoverRefused::UnknownArea { .. })
        ));
    }

    #[test]
    fn only_the_holder_releases_or_completes() {
        let current = claim(1, ALICE, &[], 0);
        assert_eq!(
            decide_release(Some(&current), ALICE).unwrap().claim,
            current
        );
        assert_eq!(
            decide_complete(Some(&current), ALICE).unwrap().claim,
            current
        );
        assert_eq!(
            decide_release(Some(&current), BOB),
            Err(HolderOnly::NotHolder { member: ALICE })
        );
        assert_eq!(
            decide_complete(Some(&current), BOB),
            Err(HolderOnly::NotHolder { member: ALICE })
        );
        assert_eq!(decide_release(None, ALICE), Err(HolderOnly::NoClaim));
        assert_eq!(decide_complete(None, ALICE), Err(HolderOnly::NoClaim));
    }

    #[test]
    fn only_an_admin_forces_a_release() {
        let current = claim(1, ALICE, &[], 0);
        assert_eq!(
            decide_force_release(Some(&current), Role::Admin)
                .unwrap()
                .claim,
            current
        );
        assert_eq!(
            decide_force_release(Some(&current), Role::Member),
            Err(ForceReleaseRefused::NotAdmin)
        );
        assert_eq!(
            decide_force_release(Some(&current), Role::Importer),
            Err(ForceReleaseRefused::NotAdmin)
        );
        assert_eq!(
            decide_force_release(None, Role::Admin),
            Err(ForceReleaseRefused::NoClaim)
        );
    }

    fn scope(named: &[&str], why: &str) -> WideScope {
        WideScope::new(areas(named), crate::wide::WideReason::parse(why).unwrap()).unwrap()
    }

    fn wide_request(item: u64, by: MemberId, held: &[&str], named: &[&str]) -> ClaimRequest {
        ClaimRequest {
            wide: Some(scope(named, "Upgrade the HTTP client")),
            ..request(item, by, held)
        }
    }

    fn wide_claim(item: u64, member: MemberId, named: &[&str], minutes: i64) -> Claim {
        Claim {
            wide: Some(scope(named, "Upgrade the HTTP client")),
            ..claim(item, member, &[], minutes)
        }
    }

    #[test]
    fn a_wide_claim_over_held_areas_holds_none_of_them() {
        let settings = two_repo_settings();
        let others = [claim(2, BOB, &["api:billing"], 0)];
        let outcome = decide_claim(
            None,
            &others,
            &wide_request(1, ALICE, &[], &["api:billing", "api:search"]),
            at(1),
            &settings,
        )
        .unwrap();
        let made = outcome.claim();
        assert!(made.areas.is_empty());
        assert!(made.names_wide(&area("api:billing")));
        assert!(!made.holds(&area("api:billing")));
        assert!(!made.holds(&area("api:search")));
    }

    #[test]
    fn nobody_is_refused_an_area_a_wide_claim_names() {
        let settings = two_repo_settings();
        let others = [wide_claim(1, ALICE, &["api:search"], 0)];
        let outcome = decide_claim(
            None,
            &others,
            &request(2, BOB, &["api:search"]),
            at(1),
            &settings,
        );
        assert!(
            matches!(outcome, Ok(ClaimOutcome::New { .. })),
            "{outcome:?}"
        );
    }

    #[test]
    fn two_live_wide_claims_never_name_one_area() {
        let settings = two_repo_settings();
        let others = [wide_claim(1, ALICE, &["api:billing"], 0)];
        assert_eq!(
            decide_claim(
                None,
                &others,
                &wide_request(2, BOB, &[], &["api:search", "api:billing"]),
                at(1),
                &settings,
            ),
            Err(ClaimRefused::WideOverlap {
                area: area("api:billing"),
                member: ALICE,
                item: ItemId(1),
            })
        );
        let mine = [wide_claim(1, BOB, &["api:billing"], 0)];
        assert!(
            matches!(
                decide_claim(
                    None,
                    &mine,
                    &wide_request(2, BOB, &[], &["api:billing"]),
                    at(1),
                    &settings,
                ),
                Err(ClaimRefused::WideOverlap { .. })
            ),
            "not even two of one member's"
        );
        let late = at(0) + settings.stale_after() + Duration::minutes(1);
        assert!(
            decide_claim(
                None,
                &others,
                &wide_request(2, BOB, &[], &["api:billing"]),
                late,
                &settings,
            )
            .is_ok(),
            "a stale wide claim names nothing"
        );
    }

    #[test]
    fn a_wide_scope_names_declared_areas_the_claim_does_not_hold() {
        let settings = two_repo_settings();
        assert_eq!(
            decide_claim(
                None,
                &[],
                &wide_request(1, ALICE, &[], &["web:search"]),
                at(1),
                &settings,
            ),
            Err(ClaimRefused::UnknownArea {
                area: area("web:search")
            })
        );
        assert_eq!(
            decide_claim(
                None,
                &[],
                &wide_request(1, ALICE, &["api:billing"], &["api:billing", "api:search"]),
                at(1),
                &settings,
            ),
            Err(ClaimRefused::WideAndHeld {
                area: area("api:billing")
            })
        );
        let current = claim(1, ALICE, &["api:billing"], 0);
        assert_eq!(
            decide_claim(
                Some(&current),
                &[],
                &wide_request(1, ALICE, &[], &["api:billing"]),
                at(1),
                &settings,
            ),
            Err(ClaimRefused::WideAndHeld {
                area: area("api:billing")
            }),
            "a renewal cannot name an area the claim already holds"
        );
    }

    #[test]
    fn a_renewal_widens_the_scope_takes_the_new_reason_and_keeps_it_when_asked_nothing() {
        let settings = two_repo_settings();
        let current = wide_claim(1, ALICE, &["api:billing"], 0);
        let widened = decide_claim(
            Some(&current),
            &[],
            &ClaimRequest {
                wide: Some(scope(&["api:search"], "Rename the money type")),
                ..request(1, ALICE, &[])
            },
            at(1),
            &settings,
        )
        .unwrap();
        let scope_now = widened.claim().wide.clone().unwrap();
        assert_eq!(scope_now.areas(), &areas(&["api:billing", "api:search"]));
        assert_eq!(scope_now.reason().as_str(), "Rename the money type");
        let kept = decide_claim(
            Some(widened.claim()),
            &[],
            &request(1, ALICE, &["web:checkout"]),
            at(2),
            &settings,
        )
        .unwrap();
        assert_eq!(kept.claim().wide, Some(scope_now));
        assert_eq!(kept.claim().areas, areas(&["web:checkout"]));
    }

    #[test]
    fn a_renewal_drops_a_scope_area_another_wide_claim_took_while_it_was_stale() {
        let settings = two_repo_settings();
        let current = wide_claim(1, ALICE, &["api:billing", "api:search"], 0);
        let late = at(0) + settings.stale_after() + Duration::hours(1);
        let others = [wide_claim(2, BOB, &["api:billing"], 60 * 25)];
        let outcome = decide_claim(
            Some(&current),
            &others,
            &request(1, ALICE, &[]),
            late,
            &settings,
        )
        .unwrap();
        let ClaimOutcome::Renewed {
            claim,
            dropped_areas,
        } = outcome
        else {
            panic!("expected a renewal");
        };
        assert_eq!(
            claim.wide.map(|scope| scope.areas().clone()),
            Some(areas(&["api:search"]))
        );
        assert_eq!(dropped_areas, areas(&["api:billing"]));
    }

    #[test]
    fn a_takeover_carries_the_wide_scope_on() {
        let settings = two_repo_settings();
        let late = at(0) + settings.stale_after() + Duration::minutes(1);
        let stale = wide_claim(1, BOB, &["api:billing", "web:checkout"], 0);
        let taken =
            decide_takeover(Some(&stale), &[], &request(1, ALICE, &[]), late, &settings).unwrap();
        assert_eq!(taken.claim.member, ALICE);
        assert_eq!(taken.claim.wide, stale.wide);
        let others = [wide_claim(2, CAROL, &["web:checkout"], 60 * 24)];
        let partly = decide_takeover(
            Some(&stale),
            &others,
            &request(1, ALICE, &[]),
            late,
            &settings,
        )
        .unwrap();
        assert_eq!(
            partly.claim.wide.map(|scope| scope.areas().clone()),
            Some(areas(&["api:billing"]))
        );
        assert_eq!(partly.dropped_areas, areas(&["web:checkout"]));
        assert!(matches!(
            decide_takeover(
                Some(&stale),
                &others,
                &wide_request(1, ALICE, &[], &["web:checkout"]),
                late,
                &settings
            ),
            Err(TakeoverRefused::WideOverlap { .. })
        ));
    }

    #[test]
    fn the_target_claim_is_the_latest_claimed_or_renewed_then_the_lowest_item() {
        let mut older = claim(5, ALICE, &[], 0);
        let mut newer = claim(9, ALICE, &[], 10);
        assert_eq!(
            target_claim([&older, &newer]).map(|c| c.item),
            Some(newer.item)
        );
        newer.renewed_at = at(0);
        older.renewed_at = at(0);
        assert_eq!(
            target_claim([&newer, &older]).map(|c| c.item),
            Some(older.item)
        );
        assert_eq!(target_claim(std::iter::empty::<&Claim>()), None);
    }
}
