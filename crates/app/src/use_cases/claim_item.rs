//! Claiming a work item.

use std::collections::BTreeMap;
use std::sync::Arc;

use yw_domain::area::QualifiedArea;
use yw_domain::claim::{Claim, ClaimOutcome, ClaimRefused, ClaimRequest, decide_claim};
use yw_domain::dependency::blockers;
use yw_domain::event::{Claimed, EventKind, ItemReopened, Renewed, WideClaimed};
use yw_domain::handle::Handle;
use yw_domain::handover::ClaimKind;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{ItemId, MessageId, SessionId};
use yw_domain::item::{ClaimOpening, ItemStatus};
use yw_domain::radar::{BranchName, BranchSource};
use yw_domain::ref_scheme::RefSchemeRegistry;
use yw_domain::repo::RepoId;
use yw_domain::settings::ProjectSettings;
use yw_domain::wide::{WideReason, WideScope, inside_wide};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::item_facts::ReportedPr;
use crate::named::{ItemName, Names, refuse};
use crate::ports::{Clock, EventNotifier, IdGen, ItemScope, ItemSimilarity, SimilarTo, Store};
use crate::publishing::{Held, Hold, IssueState, OnTokenRefused, Opened, Plan, Publisher};
use crate::records::{FollowedBy, ItemRecord};
use crate::use_cases::common::{existing_item, own_session, resolve_areas};
use crate::use_cases::grant_endings::end_orphaned_grants;
use crate::use_cases::handover::{Handovers, save_claimed};
use crate::use_cases::radar::Radar;
use crate::use_cases::run_claim::{holds_item, session_run};
use crate::use_cases::wide_asks::{Announced, Announcer};
use crate::work::Work;

/// The claim to make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimItemInput {
    /// The item, by local id.
    pub item: ItemId,
    /// The caller's session asking.
    pub session: SessionId,
    /// The areas to declare, as a person names them: `repo:area`, or a bare name exactly one
    /// repository declares.
    pub areas: Vec<String>,
    /// The scope to announce, for a wide claim.
    pub wide: Option<WideInput>,
    /// The kind of a new claim; `None` for a feature. A renewal keeps the claim's kind, and one
    /// that names another is refused.
    pub kind: Option<ClaimKind>,
    /// The branch the claim's work is on in each repository it names, the repository by its id
    /// (`api`) or its remote's path (`acme/api`).
    pub branches: BTreeMap<String, BranchName>,
}

/// The scope of a wide claim, as a person names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WideInput {
    /// The areas the wide claim names, written like [`ClaimItemInput::areas`].
    pub areas: Vec<String>,
    /// Why, as the holders it asks read it.
    pub reason: WideReason,
}

/// An area the new claim holds that another member's live wide claim names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WideNote {
    /// The area.
    pub area: QualifiedArea,
    /// The handle of the wide claim's member.
    pub holder: Handle,
    /// The wide claim's item.
    pub item: ItemName,
    /// The announcement that asks the caller about the area, when one waits for them; never one
    /// yw acknowledged on their behalf.
    pub message: Option<MessageId>,
}

/// An area the claim declared that another member's debt claim holds: the claim waits for it to be
/// handed over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingNote {
    /// The area.
    pub area: QualifiedArea,
    /// The handle of the debt claim's holder.
    pub holder: Handle,
    /// The debt claim's item.
    pub item: ItemName,
    /// Whether the holder has been asked to hand it over; not while their claim is in review.
    pub asked: bool,
}

/// The most closed items similar to the claimed one a claim names.
pub const MOST_SIMILAR_CLOSED: usize = 5;

/// A closed item similar to the claimed one, with the pull requests its work was reported in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimilarClosed {
    /// The item.
    pub item: ItemName,
    /// Its pull requests, in the order each was first recorded.
    pub pull_requests: Vec<ReportedPr>,
}

/// What a claim did, with the claiming member's handle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimMade {
    /// The new or renewed claim.
    pub outcome: ClaimOutcome,
    /// The handle of the claim's member, the caller.
    pub holder: yw_domain::handle::Handle,
    /// The items the claimed item waits for that are neither done nor closed. A claim on a blocked
    /// item is made all the same — dependent work is often started in parallel — and the caller
    /// shows these as a warning.
    pub blocked_by: Vec<ItemName>,
    /// The item claimed.
    pub item: ItemName,
    /// The announcements this claim's wide scope sent to the holders of its areas.
    pub announced: Vec<Announced>,
    /// The areas the claim holds that other members' live wide claims name. The claim is made; the
    /// caller is told that those members will ask for the edits there.
    pub inside_wide: Vec<WideNote>,
    /// The areas the claim waits for, each with the debt claim that holds it.
    pub pending: Vec<PendingNote>,
    /// Up to [`MOST_SIMILAR_CLOSED`] done or dropped items similar to the claimed one, most
    /// similar first: earlier work the claimant may learn from.
    pub similar_closed: Vec<SimilarClosed>,
    /// The item's issue, when the claim published it or its opening is under way; `None` when
    /// the claim does not publish it.
    pub issue: Option<IssueState>,
}

/// What a claim decided before it changed anything.
struct Decided {
    item: ItemRecord,
    opening: ClaimOpening,
    settings: ProjectSettings,
    named: BTreeMap<RepoId, BranchName>,
    current: Option<Claim>,
    outcome: ClaimOutcome,
}

/// What publishing the item did before the claim's transaction opened.
enum Published {
    /// Nothing.
    Nothing,
    /// Its opening is under way elsewhere.
    Pending,
    /// The tracker opened this issue for the held opening.
    Opened(Box<(Held, Opened)>),
}

/// Claims a work item for the caller, or renews the caller's own claim on it.
///
/// The item's claim and the project's other claims are loaded and decided on inside one exclusive
/// transaction, so of two members racing for one item, or for one area, exactly one wins and the
/// other learns who holds it. A dropped item cannot be claimed, nor a completed one unless the
/// tracker it is imported from still has it open: then the claim brings it back, and the log says
/// so. A renewal that loses areas to another
/// member ends the grants the caller gave in them. A blocked item is claimed, and the answer names
/// what blocks it.
///
/// A wide claim is announced in the same transaction: every holder of an area its scope names is
/// sent the announcement that asks for their acknowledgement. A claim that comes to hold an area
/// another member's live wide claim names is not refused; its member is sent that wide claim's
/// announcement in the same transaction, and the answer says so.
///
/// A feature claim that declares an area another member's debt claim holds waits for that area
/// instead of being refused, and in the same transaction the debt claim's holder is asked to hand
/// it over — unless their claim is in review, when they are asked once it is worked on again.
///
/// The branches the claim names are recorded on it in the same transaction, each learned as named:
/// one replaces a branch learned from a checkout or named before, and waits behind a pull
/// request's head or a pool worktree's branch while that source still holds. A change of branch
/// appends `BranchRecorded` and drops the claim's footprint of that repository. Every repository
/// they name is resolved before anything is written.
///
/// The answer names the closed items similar to the claimed one, with their pull requests. They are
/// found by the vector the index stores of the item, so the claim embeds nothing, and read before
/// the claim's transaction opens.
///
/// In a project that writes to a tracker, a claim of an item its rule publishes at a claim opens
/// the item's issue first, under the claimant's own token, while they wait. The claim is decided
/// once before, without the write lock, so a claim that would be refused opens nothing; the issue
/// is opened outside any transaction, and its reference stored in a transaction of its own; then
/// the claim is decided and made in another. A claim refused or failing at that point keeps the
/// issue's reference and writes nothing else, and says so. A claimant with no usable token, or
/// whose token is paused, changes nothing; a call that fails leaves only its filed opening behind,
/// and refuses the claim.
pub struct ClaimItem {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
    hot_rules: Arc<HotRuleRegistry>,
    ref_schemes: Arc<RefSchemeRegistry>,
    similarity: Arc<dyn ItemSimilarity>,
    publisher: Publisher,
}

impl ClaimItem {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
            hot_rules: deps.hot_rules.clone(),
            ref_schemes: deps.ref_schemes.clone(),
            similarity: deps.similarity.clone(),
            publisher: Publisher::new(deps),
        }
    }

    /// The closed items similar to `item`, with their pull requests, most similar first.
    async fn similar_closed(
        &self,
        actor: &Actor,
        item: ItemId,
    ) -> Result<Vec<SimilarClosed>, AppError> {
        let project = actor.project;
        let found = self
            .similarity
            .similar(
                project,
                &SimilarTo::Item(item),
                ItemScope::Closed,
                MOST_SIMILAR_CLOSED,
            )
            .await?;
        if found.is_empty() {
            return Ok(Vec::new());
        }
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let mut similar = Vec::with_capacity(found.len());
        for closed in found {
            let Some(record) = work.item(project, closed.item).await? else {
                continue;
            };
            similar.push(SimilarClosed {
                item: ItemName::of(&record, &self.ref_schemes),
                pull_requests: work
                    .computed_links(project, closed.item)
                    .await?
                    .pull_requests,
            });
        }
        Ok(similar)
    }

    /// Makes the claim.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an unknown item or a
    /// session not the caller's; [`AppError::ItemClosed`] for a dropped item, or a done one no
    /// tracker has open;
    /// [`AppError::Area`] for an area that does not resolve; [`AppError::Wide`] for a wide scope
    /// naming no area; [`AppError::Claim`] when another member holds the item or a declared area,
    /// or another wide claim names an area of the scope, naming that member;
    /// [`AppError::UnlistedRepository`] for a branch named in a repository the project does not
    /// list; [`AppError::BranchNamedTwice`] when two names of one repository name two branches;
    /// [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: ClaimItemInput,
    ) -> Result<ClaimMade, AppError> {
        self.execute_with_run(actor, input, None).await
    }

    /// Makes a claim owned by the session of a managed run with a live hold for the item.
    /// # Errors
    /// As [`Self::execute`], or the session or hold cannot prove the run's identity.
    pub async fn execute_for_run(
        &self,
        actor: &Actor,
        input: ClaimItemInput,
        run: &str,
    ) -> Result<ClaimMade, AppError> {
        self.execute_with_run(actor, input, Some(run)).await
    }

    async fn execute_with_run(
        &self,
        actor: &Actor,
        input: ClaimItemInput,
        run: Option<&str>,
    ) -> Result<ClaimMade, AppError> {
        actor.require_person()?;
        let similar_closed = self.similar_closed(actor, input.item).await?;
        let (issue, opened) = match self.publish_first(actor, &input, run).await? {
            Published::Nothing => (None, None),
            Published::Pending => (Some(IssueState::Pending), None),
            Published::Opened(both) => {
                let (held, opened) = *both;
                let mut work = Work::begin_for(&*self.store, actor).await?;
                self.publisher
                    .record_opened(&mut work, &held, &opened)
                    .await?;
                work.commit(&*self.notifier).await?;
                self.publisher.mark_used(actor).await;
                let reference = opened.into_reference();
                (Some(IssueState::Opened(reference.clone())), Some(reference))
            }
        };
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let made = match self.claim_in(&mut work, actor, &input, run).await {
            Ok(made) => work.commit(&*self.notifier).await.map(|()| made),
            Err(refusal) => Err(refusal),
        };
        match (made, opened) {
            (Ok(made), _) => Ok(ClaimMade {
                similar_closed,
                issue,
                ..made
            }),
            (Err(refusal), Some(reference)) => Err(AppError::PublishedThenRefused {
                issue: reference,
                refusal: Box::new(refusal),
            }),
            (Err(refusal), None) => Err(refusal),
        }
    }

    /// Opens the item's issue before the claim's transaction, when the project's rule publishes
    /// it at a claim and the claim, decided as things stand, would be made.
    ///
    /// # Errors
    /// The claim's refusal as things stand; [`crate::TrackerRefused`] when the claimant has no
    /// usable token, their token is paused, or the call failed; [`AppError::Store`] when the
    /// store fails.
    async fn publish_first(
        &self,
        actor: &Actor,
        input: &ClaimItemInput,
        run: Option<&str>,
    ) -> Result<Published, AppError> {
        let mut read = Work::begin_reading_for(&*self.store, actor).await?;
        let settings = self.publisher.settings(&mut read).await?;
        if settings.tracker().is_none() {
            return Ok(Published::Nothing);
        }
        self.decide(&mut read, actor, input, run, self.clock.now())
            .await?;
        let Some(state) = read.item_state(actor.project, input.item).await? else {
            return Ok(Published::Nothing);
        };
        let plan = self
            .publisher
            .plan(&mut read, actor, &settings, &state, true, false)
            .await?;
        drop(read);
        let due = match plan {
            Plan::Nothing => return Ok(Published::Nothing),
            Plan::Pending => return Ok(Published::Pending),
            Plan::Due(due) => due,
        };
        let token = self.publisher.usable_token(actor, due.handle()).await?;
        let held = match self.publisher.hold(actor, due, token).await? {
            Hold::Held(held) => held,
            Hold::Pending => return Ok(Published::Pending),
            Hold::Published(_) => return Ok(Published::Nothing),
        };
        match self.publisher.call(&held).await {
            Ok(opened) => Ok(Published::Opened(Box::new((held, opened)))),
            Err(error) => Err(self
                .publisher
                .record_failed(actor, &held, &error, OnTokenRefused::Block)
                .await?),
        }
    }

    /// Decides the claim in `work` as things stand there at `now`, changing nothing.
    ///
    /// # Errors
    /// As [`execute`](Self::execute), for every refusal decided before anything is written.
    async fn decide(
        &self,
        work: &mut Work,
        actor: &Actor,
        input: &ClaimItemInput,
        run: Option<&str>,
        now: time::OffsetDateTime,
    ) -> Result<Decided, AppError> {
        let project = actor.project;
        let session = own_session(work, actor, input.session).await?;
        let item = existing_item(work, input.item).await?;
        if let Some(run) = run {
            if session_run(&session).is_none_or(|own| own.as_str() != run) {
                return Err(AppError::RunSessionMismatch);
            }
            if !holds_item(work, &session, item.id, now).await? {
                return Err(AppError::RunWorktreeRequired);
            }
        }
        let settings = work.project_settings(&self.hot_rules).await?;
        let opening =
            item.claim_opening(settings.tracker())
                .map_err(|shut| AppError::ItemClosed {
                    status: shut.status,
                })?;
        let named = named_branches(&settings, &input.branches)?;
        let request = ClaimRequest {
            item: item.id,
            by: actor.member,
            session: session.id,
            run: run.map(str::to_owned),
            host: session.host,
            areas: resolve_areas(&settings, &input.areas)?,
            wide: wide_scope(&settings, input.wide.clone())?,
            kind: input.kind,
        };
        let current = work.claim(project, item.id).await?;
        let others = work.claims(project).await?;
        if run.is_some()
            && others.iter().any(|claim| {
                claim.item != item.id
                    && claim.member == actor.member
                    && claim.session == session.id
                    && claim.run.as_deref() == run
            })
        {
            return Err(refuse(work, ClaimRefused::RunConflict).await);
        }
        let outcome = match decide_claim(current.as_ref(), &others, &request, now, &settings) {
            Ok(outcome) => outcome,
            Err(reason) => return Err(refuse(work, reason).await),
        };
        Ok(Decided {
            item,
            opening,
            settings,
            named,
            current,
            outcome,
        })
    }

    /// Decides and makes the claim in `work`, which the caller commits. The claim and its events
    /// carry one instant, by which a run later recognises the claim it made.
    ///
    /// # Errors
    /// As [`execute`](Self::execute).
    async fn claim_in(
        &self,
        work: &mut Work,
        actor: &Actor,
        input: &ClaimItemInput,
        run: Option<&str>,
    ) -> Result<ClaimMade, AppError> {
        let now = self.clock.now();
        let project = actor.project;
        let Decided {
            item,
            opening,
            settings,
            named,
            current,
            outcome,
        } = self.decide(work, actor, input, run, now).await?;
        let claim = outcome.claim();
        save_claimed(work, claim).await?;
        let event = match &outcome {
            ClaimOutcome::New { claim } => {
                work.set_item_status(project, item.id, ItemStatus::Claimed)
                    .await?;
                if opening == ClaimOpening::Reopens {
                    work.record(
                        now,
                        EventKind::ItemReopened(ItemReopened {
                            item: item.id,
                            by: claim.member,
                        }),
                    )
                    .await?;
                }
                EventKind::Claimed(Claimed {
                    item: claim.item,
                    member: claim.member,
                    session: claim.session,
                    host: claim.host.clone(),
                    areas: claim.areas.iter().cloned().collect(),
                })
            }
            ClaimOutcome::Renewed { claim, .. } => EventKind::Renewed(Renewed {
                item: claim.item,
                member: claim.member,
                session: claim.session,
                host: claim.host.clone(),
                areas: claim.areas.iter().cloned().collect(),
            }),
        };
        work.record(now, event).await?;
        if matches!(outcome, ClaimOutcome::New { .. }) {
            work.follow(project, item.id, claim.member, FollowedBy::Deed)
                .await?;
        }
        if let Some(widened) = widened(current.as_ref(), claim) {
            work.record(now, widened).await?;
        }
        let radar = Radar {
            ids: &*self.ids,
            schemes: &self.ref_schemes,
            settings: &settings,
            now,
        };
        let mut recorded = claim.clone();
        for (repo, branch) in &named {
            recorded = radar
                .record_branch(work, &recorded, repo, branch, BranchSource::Named)
                .await?;
        }
        end_orphaned_grants(work, now).await?;
        let sent = Announcer {
            ids: &*self.ids,
            schemes: &self.ref_schemes,
            settings: &settings,
            now,
        }
        .announce_due(work)
        .await?;
        Handovers {
            ids: &*self.ids,
            schemes: &self.ref_schemes,
            settings: &settings,
            now,
        }
        .settle(work)
        .await?;
        let outcome = match work.claim(project, item.id).await? {
            Some(stored) => outcome.with_claim(stored),
            None => outcome,
        };
        let claim = outcome.claim();
        let names = Names::load(work).await?;
        let holder = names.handle(actor.member)?;
        let inside_wide = self
            .wide_notes(work, &names, claim, &sent, &settings, now)
            .await?;
        let pending = self.pending_notes(work, &names, claim).await?;
        let blocked_by = self.blockers_of(work, item.id).await?;
        let announced = sent
            .into_iter()
            .filter(|announced| announced.ask.from == actor.member)
            .collect();
        Ok(ClaimMade {
            outcome,
            holder,
            blocked_by,
            item: ItemName::of(&item, &self.ref_schemes),
            announced,
            inside_wide,
            pending,
            similar_closed: Vec::new(),
            issue: None,
        })
    }

    /// The areas `claim` waits for, each with the debt claim that holds it.
    async fn pending_notes(
        &self,
        work: &mut Work,
        names: &Names,
        claim: &Claim,
    ) -> Result<Vec<PendingNote>, AppError> {
        let project = work.project_id();
        let mut notes = Vec::with_capacity(claim.pending.len());
        for (area, pending) in &claim.pending {
            let Some(holding) = work.claim(project, pending.from).await? else {
                continue;
            };
            notes.push(PendingNote {
                area: area.clone(),
                holder: names.handle(holding.member)?,
                item: ItemName::of(&existing_item(work, pending.from).await?, &self.ref_schemes),
                asked: pending.asked_at.is_some(),
            });
        }
        Ok(notes)
    }

    /// The areas `claim` holds that other members' live wide claims name, each with the
    /// announcement waiting for the caller about it: one yw acknowledged on the caller's behalf
    /// waits for nothing.
    async fn wide_notes(
        &self,
        work: &mut Work,
        names: &Names,
        claim: &Claim,
        sent: &[Announced],
        settings: &ProjectSettings,
        now: time::OffsetDateTime,
    ) -> Result<Vec<WideNote>, AppError> {
        let project = work.project_id();
        let claims = work.claims(project).await?;
        let open = work.open_wide_asks(project).await?;
        let mut notes = Vec::new();
        for inside in inside_wide(claim, &claims, now, settings.stale_after()) {
            let message = sent
                .iter()
                .map(|announced| &announced.ask)
                .filter(|ask| ask.acked_by_dibs.is_none())
                .chain(&open)
                .find(|ask| {
                    ask.item == inside.wide.item
                        && ask.to == claim.member
                        && ask.areas.contains(&inside.area)
                })
                .map(|ask| ask.message);
            notes.push(WideNote {
                area: inside.area,
                holder: names.handle(inside.wide.member)?,
                item: ItemName::of(
                    &existing_item(work, inside.wide.item).await?,
                    &self.ref_schemes,
                ),
                message,
            });
        }
        Ok(notes)
    }

    /// The items `item` waits for that still block it, named.
    async fn blockers_of(&self, work: &mut Work, item: ItemId) -> Result<Vec<ItemName>, AppError> {
        let project = work.project_id();
        let graph = work.dependencies(project).await?;
        let mut waited_for = BTreeMap::new();
        for edge in graph.iter().filter(|edge| edge.item == item) {
            if let Some(record) = work.item(project, edge.blocked_by).await? {
                waited_for.insert(record.id, record);
            }
        }
        let state = |id| {
            waited_for
                .get(&id)
                .map(|record: &ItemRecord| (record.status, record.closed))
        };
        Ok(blockers(item, &graph, state)
            .into_iter()
            .filter_map(|id| waited_for.get(&id))
            .map(|record| ItemName::of(record, &self.ref_schemes))
            .collect())
    }
}

/// The branches a claim names, each repository resolved from its id or its remote's path. Two
/// names of one repository may name it only with one branch.
///
/// # Errors
/// [`AppError::UnlistedRepository`] for a repository the settings do not list, naming it as
/// given; [`AppError::BranchNamedTwice`] for two names of one repository with two branches.
fn named_branches(
    settings: &ProjectSettings,
    named: &BTreeMap<String, BranchName>,
) -> Result<BTreeMap<RepoId, BranchName>, AppError> {
    let mut resolved: BTreeMap<RepoId, BranchName> = BTreeMap::new();
    for (text, branch) in named {
        let repo = settings
            .repo_named(text)
            .map(|repo| repo.id.clone())
            .ok_or_else(|| AppError::UnlistedRepository { repo: text.clone() })?;
        if resolved.get(&repo).is_some_and(|other| other != branch) {
            return Err(AppError::BranchNamedTwice { repo });
        }
        resolved.insert(repo, branch.clone());
    }
    Ok(resolved)
}

/// The wide scope a person asked for, its areas resolved.
pub(crate) fn wide_scope(
    settings: &ProjectSettings,
    input: Option<WideInput>,
) -> Result<Option<WideScope>, AppError> {
    input
        .map(|wide| {
            let areas = resolve_areas(settings, &wide.areas)?;
            WideScope::new(areas, wide.reason).map_err(AppError::from)
        })
        .transpose()
}

/// The event that records a claim becoming wide or its scope growing, when it did.
pub(crate) fn widened(before: Option<&Claim>, after: &Claim) -> Option<EventKind> {
    let scope = after.wide.as_ref()?;
    let had = before
        .filter(|claim| claim.member == after.member)
        .and_then(|claim| claim.wide.as_ref());
    let grew = had.is_none_or(|old| !old.areas().is_superset(scope.areas()));
    grew.then(|| {
        EventKind::WideClaimed(WideClaimed {
            item: after.item,
            member: after.member,
            areas: scope.areas().clone(),
        })
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use time::Duration;

    use yw_domain::area::QualifiedArea;
    use yw_domain::claim::ClaimRefused;
    use yw_domain::event::{GrantEnd, GrantRevoked};
    use yw_domain::handle::Handle;

    use yw_domain::import::{ImportBatch, Listing, ReportedItem};
    use yw_domain::item::{ExternalRef, Priority, SourceId, Title};

    use yw_domain::radar::BranchSourceKind;

    use super::*;
    use crate::named::Refusal;
    use crate::use_cases::testing::Env;
    use crate::use_cases::{
        Complete, CreateItem, CreateItemInput, Grant, GrantInput, InitProject, InitProjectInput,
        UpsertItems,
    };

    /// Reports the item to the project as the board's importer lists it, open or closed there.
    async fn import(env: &Env, reference: &str, closed: bool) -> ItemId {
        let reported = ReportedItem {
            reference: ExternalRef::parse(reference).unwrap(),
            title: Title::parse("Refund rounding").unwrap(),
            closed,
            listing: Some(Listing {
                areas_hint: Vec::new(),
                priority: Priority::default(),
                source_status: None,
                blocked_by: Vec::new(),
            }),
        };
        let batch = ImportBatch::new(
            Some(SourceId::parse("board").unwrap()),
            false,
            vec![reported],
        )
        .unwrap();
        UpsertItems::new(&env.deps)
            .execute(&env.importer, batch)
            .await
            .unwrap();
        env.item(reference).await
    }

    fn area(text: &str) -> QualifiedArea {
        QualifiedArea::parse(text).unwrap()
    }

    fn input(item: ItemId, session: SessionId, areas: &[&str]) -> ClaimItemInput {
        ClaimItemInput {
            branches: Default::default(),
            item,
            session,
            areas: areas.iter().map(|a| (*a).to_owned()).collect(),
            wide: None,
            kind: None,
        }
    }

    #[tokio::test]
    async fn a_free_item_is_claimed_with_its_areas_qualified() {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#1").await;
        let before = env.events().await.len();
        let outcome = ClaimItem::new(&env.deps)
            .execute(&env.bob.actor, input(item, env.bob.session, &["billing"]))
            .await
            .unwrap();
        assert_eq!(outcome.holder.as_str(), "bob");
        let ClaimOutcome::New { claim } = &outcome.outcome else {
            panic!("expected a new claim, got {outcome:?}");
        };
        assert_eq!(claim.member, env.bob.actor.member);
        assert_eq!(claim.host.as_str(), "desktop");
        assert!(claim.holds(&area("default:billing")));
        let kinds = env.kinds_after(before).await;
        assert_eq!(kinds.len(), 1);
        let EventKind::Claimed(claimed) = &kinds[0] else {
            panic!("expected claimed, got {kinds:?}");
        };
        assert_eq!(claimed.item, item);
        let json = serde_json::to_string(&kinds[0]).unwrap();
        assert!(json.contains("\"default:billing\""), "{json}");
        let mut tx = env.deps.store.begin().await.unwrap();
        let stored = tx.item(env.project, item).await.unwrap().unwrap();
        assert_eq!(stored.status, ItemStatus::Claimed);
        assert_eq!(
            tx.claim(env.project, item).await.unwrap().as_ref(),
            Some(claim)
        );
        drop(tx);
        let last = env.events().await.last().unwrap().id;
        assert_eq!(
            env.fakes.notifier.calls().last(),
            Some(&(env.project, last))
        );
    }

    #[tokio::test]
    async fn claiming_again_renews_and_unions_the_areas() {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#1").await;
        let claim = ClaimItem::new(&env.deps);
        claim
            .execute(&env.bob.actor, input(item, env.bob.session, &["billing"]))
            .await
            .unwrap();
        env.advance(Duration::hours(30));
        let before = env.events().await.len();
        let outcome = claim
            .execute(&env.bob.actor, input(item, env.bob.session, &["search"]))
            .await
            .unwrap();
        let ClaimOutcome::Renewed { claim, .. } = &outcome.outcome else {
            panic!("expected a renewal, got {outcome:?}");
        };
        assert_eq!(
            claim.areas,
            BTreeSet::from([area("default:billing"), area("default:search")])
        );
        let kinds = env.kinds_after(before).await;
        assert!(
            matches!(kinds.as_slice(), [EventKind::Renewed(_)]),
            "{kinds:?}"
        );
    }

    #[tokio::test]
    async fn a_live_claim_of_another_member_refuses_and_names_them() {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#1").await;
        let claim = ClaimItem::new(&env.deps);
        claim
            .execute(&env.bob.actor, input(item, env.bob.session, &[]))
            .await
            .unwrap();
        let before = env.events().await.len();
        let error = claim
            .execute(&env.alice.actor, input(item, env.alice.session, &[]))
            .await
            .unwrap_err();
        assert_eq!(error.code(), "held");
        let AppError::Claim(Refusal {
            reason: ClaimRefused::HeldBy { member, .. },
            member: Some(handle),
            ..
        }) = &error
        else {
            panic!("expected held, naming the holder, got {error:?}");
        };
        assert_eq!(*member, env.bob.actor.member);
        assert_eq!(handle.as_str(), "bob");
        assert_eq!(env.events().await.len(), before);
    }

    #[tokio::test]
    async fn a_stale_claim_of_another_member_needs_a_takeover() {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#1").await;
        let claim = ClaimItem::new(&env.deps);
        claim
            .execute(&env.bob.actor, input(item, env.bob.session, &[]))
            .await
            .unwrap();
        env.advance(Duration::hours(25));
        let error = claim
            .execute(&env.alice.actor, input(item, env.alice.session, &[]))
            .await
            .unwrap_err();
        assert_eq!(error.code(), "stale");
        assert!(matches!(
            &error,
            AppError::Claim(Refusal { member: Some(handle), .. }) if handle.as_str() == "bob"
        ));
    }

    #[tokio::test]
    async fn an_area_another_member_holds_refuses_the_claim() {
        let env = Env::new().await;
        let first = env.item("gh:acme/widgets#1").await;
        let second = env.item("gh:acme/widgets#2").await;
        let claim = ClaimItem::new(&env.deps);
        claim
            .execute(&env.bob.actor, input(first, env.bob.session, &["billing"]))
            .await
            .unwrap();
        let error = claim
            .execute(
                &env.alice.actor,
                input(second, env.alice.session, &["default:billing"]),
            )
            .await
            .unwrap_err();
        assert_eq!(error.code(), "area_held");
        assert!(matches!(
            &error,
            AppError::Claim(Refusal {
                reason: ClaimRefused::AreaHeld { item, .. },
                member: Some(handle),
                item_ref: Some(reference),
            }) if *item == first && handle.as_str() == "bob"
                && reference.to_string() == "gh:acme/widgets#1"
        ));
        let mut tx = env.deps.store.begin().await.unwrap();
        assert_eq!(tx.claim(env.project, second).await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_closed_item_cannot_be_claimed() {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#1").await;
        let claim = ClaimItem::new(&env.deps);
        claim
            .execute(&env.bob.actor, input(item, env.bob.session, &[]))
            .await
            .unwrap();
        Complete::new(&env.deps)
            .execute(&env.bob.actor, item)
            .await
            .unwrap();
        let error = claim
            .execute(&env.alice.actor, input(item, env.alice.session, &[]))
            .await
            .unwrap_err();
        assert_eq!(error.code(), "item_closed");
        assert!(matches!(
            error,
            AppError::ItemClosed {
                status: ItemStatus::Done
            }
        ));
    }

    #[tokio::test]
    async fn a_completed_item_its_tracker_still_has_open_is_claimed_again_and_the_log_says_so() {
        let env = Env::new().await;
        let item = import(&env, "gh:acme/widgets#1", false).await;
        let claim = ClaimItem::new(&env.deps);
        claim
            .execute(&env.bob.actor, input(item, env.bob.session, &[]))
            .await
            .unwrap();
        Complete::new(&env.deps)
            .execute(&env.bob.actor, item)
            .await
            .unwrap();
        let before = env.events().await.len();

        let made = claim
            .execute(
                &env.alice.actor,
                input(item, env.alice.session, &["billing"]),
            )
            .await
            .unwrap();

        assert!(matches!(made.outcome, ClaimOutcome::New { .. }));
        assert_eq!(made.holder.as_str(), "alice");
        let stored = {
            let mut tx = env.deps.store.begin().await.unwrap();
            tx.item(env.project, item).await.unwrap().unwrap()
        };
        assert_eq!(stored.status, ItemStatus::Claimed);
        let appended: Vec<EventKind> = env.events().await[before..]
            .iter()
            .map(|event| event.kind.clone())
            .collect();
        assert_eq!(
            appended[0],
            EventKind::ItemReopened(ItemReopened {
                item,
                by: env.alice.actor.member,
            })
        );
        assert_eq!(appended[1].name(), "claimed");
    }

    #[tokio::test]
    async fn a_completed_item_its_tracker_closed_stays_shut() {
        let env = Env::new().await;
        let item = import(&env, "gh:acme/widgets#1", false).await;
        let claim = ClaimItem::new(&env.deps);
        claim
            .execute(&env.bob.actor, input(item, env.bob.session, &[]))
            .await
            .unwrap();
        Complete::new(&env.deps)
            .execute(&env.bob.actor, item)
            .await
            .unwrap();
        import(&env, "gh:acme/widgets#1", true).await;

        let error = claim
            .execute(&env.bob.actor, input(item, env.bob.session, &[]))
            .await
            .unwrap_err();

        assert!(matches!(
            error,
            AppError::ItemClosed {
                status: ItemStatus::Done
            }
        ));
    }

    #[tokio::test]
    async fn the_request_is_checked_before_anything_is_decided() {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#1").await;
        let claim = ClaimItem::new(&env.deps);
        let cases = [
            (
                env.importer.clone(),
                input(item, env.bob.session, &[]),
                "forbidden",
            ),
            (
                env.bob.actor.clone(),
                input(item, env.alice.session, &[]),
                "not_found",
            ),
            (
                env.bob.actor.clone(),
                input(ItemId(9999), env.bob.session, &[]),
                "not_found",
            ),
            (
                env.bob.actor.clone(),
                input(item, env.bob.session, &["nowhere"]),
                "unknown_area",
            ),
            (
                env.bob.actor.clone(),
                input(item, env.bob.session, &["Not An Area"]),
                "invalid_area",
            ),
        ];
        for (actor, input, code) in cases {
            let error = claim.execute(&actor, input).await.unwrap_err();
            assert_eq!(error.code(), code);
        }
        assert!(
            env.events()
                .await
                .iter()
                .all(|e| !matches!(e.kind, EventKind::Claimed(_)))
        );
    }

    #[tokio::test]
    async fn an_item_of_another_project_cannot_be_claimed() {
        let env = Env::new().await;
        let other = InitProject::new(&env.deps)
            .execute(InitProjectInput {
                slug: yw_domain::project::ProjectSlug::parse("gadgets").unwrap(),
                admin: crate::use_cases::testing::new_member("dave"),
            })
            .await
            .unwrap();
        let dave = crate::use_cases::Authenticate::new(&env.deps)
            .execute(other.token.expose())
            .await
            .unwrap();
        let theirs = CreateItem::new(&env.deps)
            .execute(
                &dave,
                CreateItemInput::new(None, yw_domain::item::Title::parse("Theirs").unwrap()),
            )
            .await
            .unwrap()
            .item
            .item
            .id;
        let error = ClaimItem::new(&env.deps)
            .execute(&env.bob.actor, input(theirs, env.bob.session, &[]))
            .await
            .unwrap_err();
        assert_eq!(error.code(), "not_found");
    }

    #[tokio::test]
    async fn a_renewal_that_loses_an_area_ends_the_grants_given_in_it() {
        let env = Env::new().await;
        let alices = env.item("gh:acme/widgets#1").await;
        let bobs = env.item("gh:acme/widgets#2").await;
        let carols = env.item("gh:acme/widgets#3").await;
        let claim = ClaimItem::new(&env.deps);
        claim
            .execute(
                &env.alice.actor,
                input(alices, env.alice.session, &["billing"]),
            )
            .await
            .unwrap();
        claim
            .execute(&env.bob.actor, input(bobs, env.bob.session, &[]))
            .await
            .unwrap();
        let granted = Grant::new(&env.deps)
            .execute(
                &env.alice.actor,
                GrantInput {
                    item: bobs,
                    area: "billing".to_owned(),
                    to: Handle::parse("bob").unwrap(),
                },
            )
            .await
            .unwrap();
        env.advance(Duration::hours(25));
        claim
            .execute(&env.bob.actor, input(bobs, env.bob.session, &[]))
            .await
            .unwrap();
        claim
            .execute(&env.bob.actor, input(carols, env.bob.session, &["billing"]))
            .await
            .unwrap();
        let before = env.events().await.len();
        let outcome = claim
            .execute(&env.alice.actor, input(alices, env.alice.session, &[]))
            .await
            .unwrap();
        let ClaimOutcome::Renewed { dropped_areas, .. } = &outcome.outcome else {
            panic!("expected a renewal, got {outcome:?}");
        };
        assert_eq!(*dropped_areas, [area("default:billing")].into());
        let kinds = env.kinds_after(before).await;
        assert_eq!(kinds.len(), 2, "{kinds:?}");
        assert!(matches!(kinds[0], EventKind::Renewed(_)));
        assert_eq!(
            kinds[1],
            EventKind::GrantRevoked(GrantRevoked {
                grant: granted.grant.record.id,
                item: bobs,
                area: area("default:billing"),
                from: env.alice.actor.member,
                to: env.bob.actor.member,
                cause: GrantEnd::GrantorLeft,
                by: None,
            })
        );
    }

    /// A project of two repositories.
    const TWO_REPOS: &str = r#"{"repos": [
        {"id": "api", "remote": "github.com/acme/api"},
        {"id": "web", "remote": "github.com/acme/web"}]}"#;

    /// A claim of `item` with no area, naming `branches` as `(repository, branch)`.
    fn naming(item: ItemId, session: SessionId, branches: &[(&str, &str)]) -> ClaimItemInput {
        ClaimItemInput {
            branches: branches
                .iter()
                .map(|(repo, name)| ((*repo).to_owned(), BranchName::parse(name).unwrap()))
                .collect(),
            ..input(item, session, &[])
        }
    }

    /// The branch `item`'s claim records in `repo`, and where it was learned from.
    async fn branch_of(env: &Env, item: ItemId, repo: &str) -> Option<(String, BranchSource)> {
        let mut tx = env.deps.store.begin().await.unwrap();
        let stored = tx.claim(env.project, item).await.unwrap()?;
        let recorded = stored.branches.get(&RepoId::parse(repo).unwrap())?;
        Some((recorded.branch.to_string(), recorded.source.clone()))
    }

    /// The branches the log recorded after the first `skip` events: repository, branch, source.
    async fn recordings(env: &Env, skip: usize) -> Vec<(String, String, BranchSourceKind)> {
        env.kinds_after(skip)
            .await
            .into_iter()
            .filter_map(|kind| match kind {
                EventKind::BranchRecorded(recorded) => Some((
                    recorded.repo.to_string(),
                    recorded.branch.to_string(),
                    recorded.source,
                )),
                _ => None,
            })
            .collect()
    }

    fn named(repo: &str, branch: &str) -> (String, String, BranchSourceKind) {
        (repo.to_owned(), branch.to_owned(), BranchSourceKind::Named)
    }

    #[tokio::test]
    async fn a_branch_the_claim_names_is_recorded_as_named_and_a_renewal_replaces_it() {
        let env = Env::with_settings(TWO_REPOS).await;
        let item = env.item("gh:acme/api#42").await;
        let claim = ClaimItem::new(&env.deps);
        let before = env.events().await.len();
        let made = claim
            .execute(
                &env.bob.actor,
                naming(item, env.bob.session, &[("api", "bob/42-refunds")]),
            )
            .await
            .unwrap();
        let api = RepoId::parse("api").unwrap();
        let answered = made.outcome.claim();
        assert_eq!(answered.branch_source(&api), Some(&BranchSource::Named));
        let names: Vec<&str> = env
            .kinds_after(before)
            .await
            .iter()
            .map(EventKind::name)
            .collect();
        assert_eq!(names, ["claimed", "branch_recorded"]);
        assert_eq!(
            recordings(&env, before).await,
            [named("api", "bob/42-refunds")]
        );

        let renewed = env.events().await.len();
        let by_remote = naming(item, env.bob.session, &[("acme/api", "bob/42-rounding")]);
        claim.execute(&env.bob.actor, by_remote).await.unwrap();
        assert_eq!(
            recordings(&env, renewed).await,
            [named("api", "bob/42-rounding")],
            "a renewal naming the repository by its remote's path replaces the branch"
        );
        assert_eq!(
            branch_of(&env, item, "api").await,
            Some(("bob/42-rounding".to_owned(), BranchSource::Named))
        );
        assert_eq!(branch_of(&env, item, "web").await, None);

        let again = env.events().await.len();
        let same = naming(item, env.bob.session, &[("api", "bob/42-rounding")]);
        claim.execute(&env.bob.actor, same).await.unwrap();
        assert!(recordings(&env, again).await.is_empty(), "the same branch");
    }

    #[tokio::test]
    async fn a_heartbeat_from_the_claiming_sessions_own_checkout_keeps_a_named_branch() {
        use crate::use_cases::Heartbeat;
        use crate::use_cases::testing::in_checkout;

        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#1").await;
        ClaimItem::new(&env.deps)
            .execute(
                &env.bob.actor,
                naming(item, env.bob.session, &[("default", "bob/1-named")]),
            )
            .await
            .unwrap();
        let before = env.events().await.len();
        for name in ["bob/9-elsewhere", "bob/1-named-2"] {
            Heartbeat::new(&env.deps)
                .execute(
                    &env.bob.actor,
                    env.bob.session,
                    Some(&in_checkout('a', Some(name))),
                )
                .await
                .unwrap();
        }
        assert!(recordings(&env, before).await.is_empty());
        assert_eq!(
            branch_of(&env, item, "default").await,
            Some(("bob/1-named".to_owned(), BranchSource::Named))
        );
    }

    #[tokio::test]
    async fn a_branch_in_an_unlisted_repository_refuses_the_claim_before_anything_is_written() {
        let env = Env::with_settings(TWO_REPOS).await;
        let item = env.item("gh:acme/api#42").await;
        let claim = ClaimItem::new(&env.deps);
        let before = env.events().await.len();
        let unlisted = claim
            .execute(
                &env.bob.actor,
                naming(
                    item,
                    env.bob.session,
                    &[("api", "bob/42-refunds"), ("elsewhere", "bob/42-refunds")],
                ),
            )
            .await
            .unwrap_err();
        assert_eq!(unlisted.code(), "unlisted_repository");
        assert!(
            matches!(&unlisted, AppError::UnlistedRepository { repo } if repo == "elsewhere"),
            "{unlisted:?}"
        );
        let twice = claim
            .execute(
                &env.bob.actor,
                naming(
                    item,
                    env.bob.session,
                    &[("api", "bob/42-refunds"), ("acme/api", "bob/42-rounding")],
                ),
            )
            .await
            .unwrap_err();
        assert_eq!(twice.code(), "invalid_request");
        assert_eq!(env.events().await.len(), before, "nothing appended");
        let mut tx = env.deps.store.begin().await.unwrap();
        assert_eq!(tx.claim(env.project, item).await.unwrap(), None);
        drop(tx);

        claim
            .execute(
                &env.bob.actor,
                naming(
                    item,
                    env.bob.session,
                    &[("api", "bob/42-refunds"), ("acme/api", "bob/42-refunds")],
                ),
            )
            .await
            .unwrap();
        assert_eq!(
            recordings(&env, before).await,
            [named("api", "bob/42-refunds")],
            "two names of one repository with one branch record it once"
        );
    }
}
