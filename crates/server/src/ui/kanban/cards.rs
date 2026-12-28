//! The cards of the board: one for each item somebody holds, one for each that waits to be claimed,
//! and one for each completed lately, or longer ago while its check waits for a person. A card stands in
//! one column, and the column says how far the work got as yw knows it — never what a person dragged.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use time::OffsetDateTime;

use yw_app::item_facts::ReportedPr;
use yw_app::records::ItemRecord;
use yw_app::use_cases::{
    AnsweredItem, CompletedItem, HeldItem, ItemReport, MAX_COMPLETED, NamedNotReady,
    NamedQaOutcome, NamedRun, RunQuestion, StatusView, SubtaskOverview,
};
use yw_domain::claim::Claim;
use yw_domain::handle::Handle;
use yw_domain::ids::{HoldId, ItemId, MemberId};
use yw_domain::item::{Hold, ItemState, Stage};
use yw_domain::label::LabelName;
use yw_domain::review::ClaimState;
use yw_domain::run::changes::ChangesTally;
use yw_domain::run::listener::RunMachine;
use yw_domain::run::pipeline::PipelinePlace;
use yw_domain::run::{KeptRun, RunKey, RunStanding, RunState, run_of_claim};

use crate::ui::claims::classify::finished;
use crate::ui::item::holds::{HoldRow, needs_person};
use crate::ui::item::qa::QaRow;
use crate::ui::item::view::PullRequestRow;
use crate::ui::kanban::areas::{Way, way};
use crate::ui::links::{AreaView, LinkContext, PersonView, PullRequestView, TicketView};
use crate::ui::moments::{Moment, moment};
use crate::ui::queue::listing::{Standing, listed};
use crate::views::items::SubtaskCountView;

/// Where a card stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Column {
    /// It can be claimed now.
    Ready,
    /// It cannot be claimed now.
    Waiting,
    /// A claim works on it.
    Working,
    /// Checks judge the work of a run.
    Checks,
    /// Its claim waits in a pull request, or its run has the work reviewed.
    Review,
    /// Its claim or its run waits for a person, or its last run answered and the answer waits for one.
    NeedsYou,
    /// Its claim is handed over to QA.
    Qa,
    /// It is completed.
    History,
}

impl Column {
    /// The column of an item somebody holds, with the managed run at work on it when there is one.
    /// What was handed to QA stays there whatever holds it; before that, a hold only a person lifts
    /// comes first, as nothing moves until they do. A run at work knows better than the claim how
    /// far it got; one that is over says nothing any more.
    fn of_claimed(stage: Stage, holds: &[Hold], run: Option<&RunStanding>) -> Self {
        if stage == Stage::ReadyForQa {
            Self::Qa
        } else if holds.iter().any(needs_person) {
            Self::NeedsYou
        } else if let Some(at_work) = run.and_then(Self::of_run) {
            at_work
        } else if stage == Stage::InReview {
            Self::Review
        } else {
            Self::Working
        }
    }

    /// Where a run at work puts its item; `None` for one that is over.
    const fn of_run(run: &RunStanding) -> Option<Self> {
        let column = match run.state {
            RunState::Merged
            | RunState::Rejected
            | RunState::Answered
            | RunState::Failed
            | RunState::Stopped => return None,
            _ if run.held_up => Self::NeedsYou,
            RunState::WaitingForAnswer | RunState::WaitingForPerson => Self::NeedsYou,
            RunState::Checking | RunState::Rechecking | RunState::WaitingForCi => Self::Checks,
            RunState::Reviewing | RunState::Publishing => Self::Review,
            RunState::Preparing | RunState::Implementing => Self::Working,
        };
        Some(column)
    }
}

/// A card.
#[derive(Debug, Serialize)]
pub(super) struct Card {
    /// The item's id.
    pub id: ItemId,
    /// The item as a ticket.
    pub ticket: TicketView,
    /// Its title.
    pub title: String,
    /// Its labels, by name; the board's forms have their colours.
    pub labels: BTreeSet<LabelName>,
    /// How soon it should be done, 0 to 4; lower is sooner.
    pub priority: u8,
    /// Its place in the queue, whoever holds it: the smaller is sooner.
    pub place: usize,
    /// When it was created.
    pub created: Moment,
    /// When it last changed, as its history tells it: what its claim's machine reports by itself is no
    /// change.
    pub changed: Moment,
    /// The item it is part of, on the board or not.
    pub parent: Option<ParentTag>,
    /// How many of its subtasks are done; none when there is none to count.
    pub subtasks: Option<SubtaskCountView>,
    /// The areas its claim holds, or the ones the work will probably touch.
    pub areas: Vec<AreaView>,
    /// Where it stands.
    pub column: Column,
    /// Who holds it.
    pub claim: Option<ClaimTag>,
    /// The managed run that works under the claim, or worked under it last; on an item nobody holds,
    /// one that is being made ready, the one whose answer it waits with, or the last one while a
    /// person has to decide what its check left.
    pub run: Option<RunTag>,
    /// Who completed it, and when.
    pub done: Option<DoneTag>,
    /// Why it cannot be claimed now, or what holds a claimed item back.
    pub reasons: Vec<Reason>,
    /// Whether a run of the viewer's waits for their answer on it.
    pub question: bool,
    /// Whether the tracker closed it while a claim still holds it.
    pub closed_in_tracker: bool,
    /// What the last check of its work came to, when it was checked.
    pub qa: Option<QaRow>,
    /// Its pull requests, the one its work stands in first.
    pub pulls: Vec<PullTag>,
}

/// A pull request on a card.
#[derive(Debug, Serialize)]
pub(super) struct PullTag {
    /// The pull request.
    pub pr: PullRequestView,
    /// `open`, `merged` or `closed`.
    pub state: &'static str,
}

impl PullTag {
    fn of(reported: &ReportedPr, links: &LinkContext) -> Self {
        let PullRequestRow { pr, state, .. } = PullRequestRow::of(reported, links);
        Self { pr, state }
    }
}

/// The item another one is part of.
#[derive(Debug, Serialize)]
pub(super) struct ParentTag {
    /// Its id.
    pub id: ItemId,
    /// The item as a ticket.
    pub ticket: TicketView,
    /// Its title.
    pub title: String,
}

impl ParentTag {
    fn of(item: &ItemRecord, links: &LinkContext) -> Self {
        Self {
            id: item.id,
            ticket: TicketView::of(item.id, item.external_ref.as_ref(), links),
            title: item.title.as_str().to_owned(),
        }
    }
}

/// The claim on a card.
#[derive(Debug, Serialize)]
pub(super) struct ClaimTag {
    /// The holder.
    pub holder: PersonView,
    /// Whether that is the viewer.
    pub mine: bool,
    /// Whether a managed run made it.
    pub by_run: bool,
    /// Whether it went silent.
    pub silent: bool,
    /// When it was taken.
    pub since: Moment,
}

/// The run on a card, as everybody may know it.
#[derive(Debug, Serialize)]
pub(super) struct RunTag {
    /// Its key.
    pub run: RunKey,
    /// Where it stands.
    #[serde(flatten)]
    pub standing: RunStanding,
    /// The step of its pipeline it stands on; `None` when it follows the usual order.
    pub pipeline: Option<PipelinePlace>,
    /// The machine it works on; only its own member is told.
    pub machine: Option<RunMachine>,
    /// When it was started.
    pub started: Moment,
    /// How many files and lines it changed; `None` while its machine told nothing of it, and once
    /// that is no longer kept.
    pub changed: Option<ChangesTally>,
    /// Whose it is, where there is no claim to say it.
    #[serde(flatten)]
    pub runner: Option<RunnerTag>,
}

/// The member who runs a run.
#[derive(Debug, Serialize)]
pub(super) struct RunnerTag {
    /// The member.
    pub holder: PersonView,
    /// Whether that is the viewer.
    pub mine: bool,
}

impl RunTag {
    fn of(run: &KeptRun, runner: Option<RunnerTag>, now: OffsetDateTime) -> Self {
        Self {
            run: run.run.clone(),
            standing: run.report.standing,
            pipeline: run.report.pipeline.clone(),
            machine: run.report.machine.clone(),
            started: moment(run.started_at, now),
            changed: run.changed.map(|changed| changed.tally),
            runner,
        }
    }
}

/// The completion on a card.
#[derive(Debug, Serialize)]
pub(super) struct DoneTag {
    /// The member whose claim completed it.
    pub by: PersonView,
    /// When.
    pub at: Moment,
}

/// Something that holds an item back.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Reason {
    /// A hold somebody set.
    Hold {
        /// The hold.
        hold: HoldRow,
        /// Whether a run at work on the item set it to ask its holder something. The run lifts it
        /// itself once it has read the answer; lifted by anyone else, the question is gone and the
        /// run waits on. Once another member holds the item, that run is not at work on it any more
        /// and its hold is like any other.
        question: bool,
    },
    /// Another item that must be finished first.
    Item {
        /// That item.
        ticket: TicketView,
    },
    /// An area it will touch that another member's claim holds.
    Area {
        /// The area.
        area: AreaView,
        /// The member holding it.
        holder: PersonView,
        /// The ticket of the holder's claim.
        ticket: TicketView,
        /// Whether a claim made on the board can take the area too and wait for it.
        hands_over: bool,
    },
}

/// What the cards are made from.
pub(super) struct Reading<'a> {
    /// The member looking.
    pub viewer: &'a Handle,
    /// The claims, and what waits to be claimed.
    pub status: &'a StatusView,
    /// The items somebody holds, with their stages and holds.
    pub held: &'a BTreeMap<ItemId, ItemState>,
    /// The questions of the viewer's runs.
    pub questions: &'a [RunQuestion],
    /// What the checks of the items came to.
    pub qa: &'a BTreeMap<ItemId, NamedQaOutcome>,
    /// The runs that work or worked on the items somebody holds, on those that wait to be claimed and
    /// on the completed ones whose last check left a hold.
    pub runs: &'a [NamedRun],
    /// The items that wait for their person with the answer of their last run.
    pub answered: &'a BTreeMap<ItemId, AnsweredItem>,
    /// The holds with which any member's run waits for an answer.
    pub asking: &'a BTreeSet<HoldId>,
    /// The items completed lately, newest first, and after them older ones whose last check waits for a
    /// person. An item can be among both.
    pub completed: &'a [CompletedItem],
    /// How the items of the board belong together.
    pub subtasks: &'a SubtaskOverview,
    /// What was told of each item.
    pub reports: &'a BTreeMap<ItemId, ItemReport>,
    /// The place of every item in the queue.
    pub places: &'a BTreeMap<ItemId, usize>,
    /// Where names lead.
    pub links: &'a LinkContext,
    /// The time.
    pub now: OffsetDateTime,
}

/// The members who set a hold that waits for a person on an item somebody holds: those whose runs may
/// be asking.
pub(super) fn askers(held: &BTreeMap<ItemId, ItemState>) -> BTreeSet<MemberId> {
    held.values()
        .flat_map(|state| &state.holds)
        .filter(|hold| needs_person(hold))
        .map(|hold| hold.set_by)
        .collect()
}

/// How many items stand before each one in the queue.
pub(super) fn places_of(status: &StatusView) -> BTreeMap<ItemId, usize> {
    let queue = status.ready.queue.iter().enumerate();
    queue.map(|(place, item)| (*item, place)).collect()
}

/// The items whose last check left a hold that still waits for a person.
pub(super) fn waiting_after_qa(
    qa: &BTreeMap<ItemId, NamedQaOutcome>,
) -> impl Iterator<Item = ItemId> {
    qa.iter()
        .filter(|(_, outcome)| outcome.waits.is_some())
        .map(|(item, _)| *item)
}

/// Whether more may have been completed than one reading answers, so the oldest are left out.
pub(super) fn cut(completed: &[CompletedItem]) -> bool {
    completed.len() >= MAX_COMPLETED
}

/// The cards, each item once: the claimed ones by priority and then the longest held, those that wait
/// to be claimed in the order of the queue, and the completed ones newest first. A claimed item the
/// queue also lists, because its claim went silent, is on the board as claimed, and an item
/// completed and opened again as what it is now.
pub(super) fn cards(reading: &Reading<'_>) -> Vec<Card> {
    let status = reading.status;
    let mut claimed: Vec<_> = (status.live.iter().map(|held| (held, false)))
        .chain(status.stale.iter().map(|held| (held, true)))
        .collect();
    claimed.sort_by_key(|(held, _)| {
        let claim = &held.claim.claim;
        (held.item.item.priority.get(), claim.claimed_at, claim.item)
    });
    let claimed = claimed
        .into_iter()
        .map(|(held, silent)| claimed_card(held, silent, reading));
    let queued = listed(status).map(|entry| {
        let (column, reasons) = match entry.standing {
            Standing::Ready { .. } => (Column::Ready, Vec::new()),
            Standing::NotReady { reasons } => (Column::Waiting, reasons_of(reasons, reading)),
        };
        let item = entry.item.id;
        let (column, run) = if let Some(preparing) = being_made_ready(item, reading) {
            (column, Some(preparing))
        } else if let Some(answered) = answered(item, &reasons, reading) {
            (Column::NeedsYou, Some(answered))
        } else {
            let waits = left_for_a_person(item, reading).is_some();
            (column, waits.then(|| last_run(item, reading)).flatten())
        };
        Card {
            reasons,
            run,
            ..open_card(entry.item, column, reading)
        }
    });
    let completed = reading.completed.iter().map(|completed| {
        let item = &completed.item.item;
        let left = left_for_a_person(item.id, reading);
        Card {
            done: Some(DoneTag {
                by: PersonView::of(&completed.member),
                at: moment(completed.at, reading.now),
            }),
            run: left.and_then(|_| last_run(item.id, reading)),
            reasons: left
                .map(|hold| Reason::Hold {
                    hold: HoldRow::of(hold, reading.links, reading.now),
                    question: false,
                })
                .into_iter()
                .collect(),
            ..open_card(item, Column::History, reading)
        }
    });
    let mut seen = BTreeSet::new();
    claimed
        .chain(queued)
        .chain(completed)
        .filter(|card| seen.insert(card.id))
        .collect()
}

/// The run being made ready for an item nobody holds: it claims the item only once its worktree
/// stands. Of several it is the viewer's own, and among those the one started last.
fn being_made_ready(item: ItemId, reading: &Reading<'_>) -> Option<RunTag> {
    reading
        .runs
        .iter()
        .filter(|named| {
            let report = &named.run.report;
            report.standing.state == RunState::Preparing
                && report.items.all().iter().any(|of| of.item == item)
                && named.run.is_at_work(None, reading.now)
        })
        .map(|named| (named.holder == *reading.viewer, named))
        .max_by_key(|(mine, named)| (*mine, named.run.started_at))
        .map(|(_, named)| unclaimed_run(named, reading))
}

/// The run whose answer an item nobody holds waits with. The hold that puts it before its person has
/// to be among its `reasons`: the card is where they lift it.
fn answered(item: ItemId, reasons: &[Reason], reading: &Reading<'_>) -> Option<RunTag> {
    let waits = reading.answered.get(&item)?;
    let is_its_hold =
        |reason: &Reason| matches!(reason, Reason::Hold { hold, .. } if hold.id == waits.hold);
    if !reasons.iter().any(is_its_hold) {
        return None;
    }
    let named = reading
        .runs
        .iter()
        .find(|named| named.run.run == waits.run)?;
    Some(unclaimed_run(named, reading))
}

/// The hold the last check of an item left for a person, while it stands.
fn left_for_a_person<'a>(item: ItemId, reading: &Reading<'a>) -> Option<&'a Hold> {
    reading.qa.get(&item)?.waits.as_ref()
}

/// The run that worked on an item nobody holds any more: the one started last of those that claimed
/// it, which a run that ended while it was made ready never did. It stands before a person with what its
/// work's check left.
fn last_run(item: ItemId, reading: &Reading<'_>) -> Option<RunTag> {
    reading
        .runs
        .iter()
        .filter(|named| {
            let mut items = named.run.report.items.all().iter();
            items.any(|of| of.item == item && of.claimed_at.is_some())
        })
        .max_by_key(|named| named.run.started_at)
        .map(|named| unclaimed_run(named, reading))
}

/// The row of a run on an item nobody holds, which says whose it is.
fn unclaimed_run(named: &NamedRun, reading: &Reading<'_>) -> RunTag {
    let runner = RunnerTag {
        holder: PersonView::of(&named.holder),
        mine: named.holder == *reading.viewer,
    };
    RunTag::of(&named.run, Some(runner), reading.now)
}

/// The card of an item nobody holds.
fn open_card(item: &ItemRecord, column: Column, reading: &Reading<'_>) -> Card {
    let report = reading.reports.get(&item.id);
    let changed = report.and_then(|report| report.changed);
    let pulls = report.map_or(&[][..], |report| &report.pull_requests);
    Card {
        id: item.id,
        ticket: TicketView::of(item.id, item.external_ref.as_ref(), reading.links),
        title: item.title.as_str().to_owned(),
        labels: report.map_or_else(BTreeSet::new, |report| report.labels.clone()),
        priority: item.priority.get(),
        place: reading
            .places
            .get(&item.id)
            .copied()
            .unwrap_or(reading.places.len()),
        created: moment(item.created_at, reading.now),
        changed: moment(changed.unwrap_or(item.created_at), reading.now),
        parent: reading
            .subtasks
            .parents
            .get(&item.id)
            .map(|parent| ParentTag::of(parent, reading.links)),
        subtasks: reading
            .subtasks
            .counts
            .get(&item.id)
            .copied()
            .map(SubtaskCountView::of),
        areas: item.areas_hint.iter().map(AreaView::of).collect(),
        column,
        claim: None,
        run: None,
        done: None,
        reasons: Vec::new(),
        question: false,
        closed_in_tracker: false,
        qa: (reading.qa.get(&item.id))
            .map(|outcome| QaRow::of(outcome, reading.links, reading.now)),
        pulls: (pulls.iter())
            .map(|pull| PullTag::of(pull, reading.links))
            .collect(),
    }
}

/// The card of an item somebody holds. A claim made between the readings has no state yet; it
/// stands where its claim alone puts it.
fn claimed_card(held: &HeldItem, silent: bool, reading: &Reading<'_>) -> Card {
    let claim = &held.claim.claim;
    let item = &held.item.item;
    let state = reading.held.get(&item.id);
    let holds = state.map_or(&[][..], |state| state.holds.as_slice());
    let stage = state.map_or_else(|| stage_of(claim), |state| state.stage);
    let areas: Vec<_> = claim.areas.iter().map(AreaView::of).collect();
    let run = run_of_claim(
        &claim.instance(),
        reading.runs.iter().map(|named| &named.run),
    );
    let standing = run.map(|run| &run.report.standing);
    let card = open_card(item, Column::of_claimed(stage, holds, standing), reading);
    Card {
        areas: if areas.is_empty() { card.areas } else { areas },
        claim: Some(ClaimTag {
            holder: PersonView::of(&held.claim.holder),
            mine: held.claim.holder == *reading.viewer,
            by_run: claim.run.is_some(),
            silent,
            since: moment(claim.claimed_at, reading.now),
        }),
        run: run.map(|run| RunTag::of(run, None, reading.now)),
        reasons: holds
            .iter()
            .map(|hold| Reason::Hold {
                hold: HoldRow::of(hold, reading.links, reading.now),
                question: hold.set_by == claim.member && reading.asking.contains(&hold.id),
            })
            .collect(),
        question: reading
            .questions
            .iter()
            .any(|question| question.item == item.id && question.answer.is_none()),
        closed_in_tracker: finished(item),
        ..card
    }
}

/// How far the work got as the claim alone says it.
fn stage_of(claim: &Claim) -> Stage {
    match claim.state {
        ClaimState::InReview(_) => Stage::InReview,
        ClaimState::Working => Stage::Claimed,
    }
}

/// What holds back an item nobody holds, in the order the status gives.
fn reasons_of(reasons: &[NamedNotReady], reading: &Reading<'_>) -> Vec<Reason> {
    let links = reading.links;
    reasons
        .iter()
        .flat_map(|reason| match reason {
            NamedNotReady::Claimed { .. } => Vec::new(),
            NamedNotReady::Held { holds } => holds
                .iter()
                .map(|hold| Reason::Hold {
                    hold: HoldRow::of(hold, links, reading.now),
                    question: false,
                })
                .collect(),
            NamedNotReady::BlockedBy { items } => items
                .iter()
                .map(|item| Reason::Item {
                    ticket: TicketView::of(item.id, item.external_ref.as_ref(), links),
                })
                .collect(),
            NamedNotReady::AreaHeld { area, holder, item } => vec![Reason::Area {
                area: AreaView::of(area),
                holder: PersonView::of(holder),
                ticket: TicketView::of(item.id, item.external_ref.as_ref(), links),
                hands_over: way(area, reading.status, reading.viewer)
                    .is_some_and(|(way, _)| way == Way::HandedOver),
            }],
        })
        .collect()
}

#[cfg(test)]
mod tests;
