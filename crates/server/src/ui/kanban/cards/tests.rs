use std::sync::Arc;

use time::Duration;
use time::macros::datetime;

use yw_app::named::{ItemName, NamedClaim, NamedItem};
use yw_app::ports::PictureStands;
use yw_app::use_cases::{ExcludedEntry, ReadyEntry, ReadyView};
use yw_domain::area::QualifiedArea;
use yw_domain::claim::ClaimAreas;
use yw_domain::forge::ForgeRegistry;
use yw_domain::handover::{ClaimKind, PendingArea};
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{HoldId, MemberId, SessionId};
use yw_domain::item::{
    Hold, HoldKind, HoldText, ItemMilestone, ItemRepository, ItemStatus, NeedsPerson, Priority,
    QaOutcome, QaReport, QaResult, QaStanding, QaSummary, Rank, Summary, Title, UntilItem,
};
use yw_domain::ref_scheme::RefSchemeRegistry;
use yw_domain::review::{PrRef, Review};
use yw_domain::run::{KeptRun, KeptSteps, RunItem, RunItems, RunReport, RunState};
use yw_domain::session::HostName;
use yw_domain::settings::{ProjectSettings, SettingsDocument};

use super::*;

const NOW: OffsetDateTime = datetime!(2026-03-10 12:00:00 UTC);

fn handle(text: &str) -> Handle {
    Handle::parse(text).unwrap()
}

fn area(text: &str) -> QualifiedArea {
    QualifiedArea::parse(text).unwrap()
}

fn named(id: u64, priority: u8) -> NamedItem {
    let mut item = ItemRecord::new(
        ItemId(id),
        None,
        Title::parse(&format!("Item {id}")).unwrap(),
        ItemRepository::Unnamed,
        MemberId(1),
        NOW - Duration::days(60),
    );
    item.priority = Priority::new(priority).unwrap();
    NamedItem {
        item,
        created_by: handle("alice"),
    }
}

fn name(id: u64) -> ItemName {
    ItemName {
        id: ItemId(id),
        external_ref: None,
        title: Title::parse("Other work").unwrap(),
        link: None,
    }
}

/// `holder`'s claim on item `id`, taken `held` before now.
fn held(id: u64, holder: &str, held: Duration) -> HeldItem {
    HeldItem {
        claim: NamedClaim {
            claim: Claim {
                item: ItemId(id),
                member: MemberId(1),
                session: SessionId(1),
                run: None,
                host: HostName::parse("laptop").unwrap(),
                areas: ClaimAreas::default(),
                wide: None,
                claimed_at: NOW - held,
                renewed_at: NOW - held,
                last_seen: NOW,
                state: ClaimState::Working,
                branches: BTreeMap::new(),
                kind: ClaimKind::Feature,
                pending: BTreeMap::new(),
            },
            holder: handle(holder),
        },
        item: named(id, 2),
        link: None,
    }
}

fn in_review(mut held: HeldItem) -> HeldItem {
    let prs = BTreeSet::from([PrRef::parse("acme/widgets#12").unwrap()]);
    held.claim.claim.state = ClaimState::InReview(Review::new(prs, NOW, false).unwrap());
    held
}

fn hold(id: u64, kind: HoldKind) -> Hold {
    Hold {
        id: HoldId(id),
        kind,
        text: HoldText::parse("Which rounding?").unwrap(),
        set_by: MemberId(1),
        set_at: NOW,
    }
}

fn for_a_person() -> Hold {
    hold(1, HoldKind::NeedsPerson(NeedsPerson {}))
}

fn until_merged(item: u64) -> Hold {
    hold(
        2,
        HoldKind::UntilItem(UntilItem {
            item: ItemId(item),
            reaches: ItemMilestone::Merged,
        }),
    )
}

fn state(id: u64, stage: Stage, holds: Vec<Hold>) -> ItemState {
    ItemState {
        id: ItemId(id),
        external_ref: None,
        title: Title::parse("Work").unwrap(),
        status: ItemStatus::Claimed,
        repository: ItemRepository::Unnamed,
        areas_hint: BTreeSet::new(),
        priority: Priority::default(),
        source_status: None,
        closed: false,
        source: None,
        created_by: MemberId(1),
        tracker_author: None,
        created_at: NOW,
        severity: None,
        module: None,
        environment: None,
        work_type: None,
        summary: Summary::default(),
        parent: None,
        labels: BTreeSet::new(),
        rank: Rank::between(None, None).unwrap(),
        holds,
        stage,
        evidence: BTreeSet::new(),
        qa: None,
    }
}

fn ready(id: u64) -> ReadyEntry {
    ReadyEntry {
        item: named(id, 2),
        link: None,
        stale_holder: None,
    }
}

fn completed(id: u64, member: &str, ago: Duration) -> CompletedItem {
    CompletedItem {
        item: named(id, 2),
        member: handle(member),
        at: NOW - ago,
        link: None,
    }
}

/// `holder`'s run of item 1, started that many minutes ago and reported `heard` minutes ago.
fn run(holder: &str, state: RunState, started: i64, heard: i64) -> NamedRun {
    let of_item = RunItem {
        item: ItemId(1),
        claimed_at: Some(NOW - Duration::minutes(started)),
    };
    NamedRun {
        run: KeptRun {
            run: RunKey::parse(&format!("{holder}-{started}")).unwrap(),
            member: MemberId(1),
            report: RunReport {
                seq: 1,
                standing: RunStanding {
                    state,
                    held_up: false,
                    round: 1,
                    checks: None,
                },
                reason: None,
                items: RunItems::new(vec![of_item]).unwrap(),
                machine: None,
                spending: None,
                story: None,
                pipeline: None,
                sessions: None,
                began: None,
                drift: None,
            },
            started_at: NOW - Duration::minutes(started),
            reported_at: NOW - Duration::minutes(heard),
            ended_at: None,
            steps: KeptSteps::default(),
            changed: None,
            turned_seq: 0,
        },
        holder: handle(holder),
        pictures: PictureStands::new(),
    }
}

/// The board alice looks at.
struct World {
    status: StatusView,
    held: BTreeMap<ItemId, ItemState>,
    asking: BTreeSet<HoldId>,
    runs: Vec<NamedRun>,
    answered: BTreeMap<ItemId, AnsweredItem>,
    completed: Vec<CompletedItem>,
    qa: BTreeMap<ItemId, NamedQaOutcome>,
}

impl World {
    fn new() -> Self {
        Self {
            status: StatusView {
                live: Vec::new(),
                stale: Vec::new(),
                holds: Vec::new(),
                wide: Vec::new(),
                ready: ReadyView::default(),
                slots: Vec::new(),
                worktrees: Vec::new(),
                escalations: Vec::new(),
                integration_silent_since: None,
                overlaps: Vec::new(),
            },
            held: BTreeMap::new(),
            asking: BTreeSet::new(),
            runs: Vec::new(),
            answered: BTreeMap::new(),
            completed: Vec::new(),
            qa: BTreeMap::new(),
        }
    }

    fn cards(&self) -> Vec<Card> {
        self.cards_for("alice")
    }

    /// The board as `viewer` sees it.
    fn cards_for(&self, viewer: &str) -> Vec<Card> {
        let settings =
            ProjectSettings::parse(&SettingsDocument::default(), &HotRuleRegistry::standard())
                .unwrap();
        cards(&Reading {
            viewer: &handle(viewer),
            status: &self.status,
            held: &self.held,
            questions: &[],
            qa: &self.qa,
            runs: &self.runs,
            answered: &self.answered,
            asking: &self.asking,
            completed: &self.completed,
            subtasks: &SubtaskOverview::default(),
            reports: &BTreeMap::new(),
            places: &BTreeMap::new(),
            links: &LinkContext::new(
                settings,
                Arc::new(RefSchemeRegistry::standard()),
                Arc::new(ForgeRegistry::standard()),
                Vec::new(),
            ),
            now: NOW,
        })
    }

    /// Each card's item and column.
    fn places(&self) -> Vec<(u64, Column)> {
        self.cards()
            .iter()
            .map(|card| (card.id.0, card.column))
            .collect()
    }
}

#[test]
fn a_claimed_item_stands_where_its_stage_and_a_hold_for_a_person_put_it() {
    for (stage, holds, column) in [
        (Stage::Claimed, vec![], Column::Working),
        (Stage::Claimed, vec![until_merged(9)], Column::Working),
        (Stage::Claimed, vec![for_a_person()], Column::NeedsYou),
        (Stage::InReview, vec![], Column::Review),
        (
            Stage::InReview,
            vec![until_merged(9), for_a_person()],
            Column::NeedsYou,
        ),
        (Stage::ReadyForQa, vec![], Column::Qa),
        (Stage::ReadyForQa, vec![for_a_person()], Column::Qa),
    ] {
        assert_eq!(
            Column::of_claimed(stage, &holds, None),
            column,
            "{stage:?} {holds:?}"
        );
    }
}

#[test]
fn a_run_at_work_says_where_the_item_stands_and_one_that_is_over_says_nothing() {
    let placed = |stage, holds: &[Hold], state, held_up| {
        let run = RunStanding {
            state,
            held_up,
            round: 1,
            checks: None,
        };
        Column::of_claimed(stage, holds, Some(&run))
    };
    for (state, column) in [
        (RunState::Preparing, Column::Working),
        (RunState::Implementing, Column::Working),
        (RunState::Checking, Column::Checks),
        (RunState::Rechecking, Column::Checks),
        (RunState::WaitingForCi, Column::Checks),
        (RunState::Reviewing, Column::Review),
        (RunState::Publishing, Column::Review),
        (RunState::WaitingForAnswer, Column::NeedsYou),
        (RunState::WaitingForPerson, Column::NeedsYou),
    ] {
        assert_eq!(placed(Stage::Claimed, &[], state, false), column, "{state}");
        let stuck = placed(Stage::Claimed, &[], state, true);
        assert_eq!(stuck, Column::NeedsYou, "{state}, held up");
    }
    for over in [
        RunState::Merged,
        RunState::Rejected,
        RunState::Answered,
        RunState::Failed,
        RunState::Stopped,
    ] {
        let left = placed(Stage::InReview, &[], over, true);
        assert_eq!(left, Column::Review, "{over}");
    }
    let checking = |stage, holds: &[Hold]| placed(stage, holds, RunState::Checking, false);
    assert_eq!(
        checking(Stage::Claimed, &[for_a_person()]),
        Column::NeedsYou
    );
    assert_eq!(checking(Stage::ReadyForQa, &[]), Column::Qa);
}

#[test]
fn a_claim_taken_back_from_review_is_working_and_one_not_read_yet_stands_where_its_claim_says() {
    let mut world = World::new();
    world.status.live = vec![
        in_review(held(1, "bob", Duration::hours(3))),
        in_review(held(2, "bob", Duration::hours(2))),
        held(3, "bob", Duration::hours(1)),
    ];
    world
        .held
        .insert(ItemId(1), state(1, Stage::Claimed, Vec::new()));
    assert_eq!(
        world.places(),
        [
            (1, Column::Working),
            (2, Column::Review),
            (3, Column::Working)
        ]
    );
}

#[test]
fn an_item_whose_history_is_empty_changed_last_when_it_was_created() {
    let mut world = World::new();
    world.status.ready.ready = vec![ready(1)];
    let cards = world.cards();
    assert_eq!(cards[0].changed, moment(NOW - Duration::days(60), NOW));
}

#[test]
fn an_item_is_on_the_board_once_as_what_it_is_now() {
    let mut world = World::new();
    world.status.stale = vec![held(1, "bob", Duration::hours(30))];
    world.status.ready.ready = vec![ready(1), ready(2)];
    world.completed = vec![
        completed(2, "alice", Duration::hours(1)),
        completed(3, "alice", Duration::hours(2)),
        completed(3, "bob", Duration::hours(9)),
    ];
    let cards = world.cards();
    let shown: Vec<_> = cards
        .iter()
        .map(|card| {
            (
                card.id.0,
                card.column,
                card.claim.as_ref().map(|claim| claim.silent),
                card.done.as_ref().map(|done| done.by.handle.as_str()),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (1, Column::Working, Some(true), None),
            (2, Column::Ready, None, None),
            (3, Column::History, None, Some("alice")),
        ]
    );
}

#[test]
fn the_board_says_when_the_oldest_completed_items_are_left_out() {
    let lately: Vec<_> = (0..MAX_COMPLETED as u64)
        .map(|id| completed(id + 1, "alice", Duration::hours(1)))
        .collect();
    assert!(cut(&lately));
    assert!(!cut(&lately[1..]));
}

#[test]
fn claimed_cards_come_by_priority_and_then_the_longest_held() {
    let mut world = World::new();
    let mut urgent = held(1, "bob", Duration::hours(1));
    urgent.item = named(1, 0);
    world.status.live = vec![
        held(2, "alice", Duration::hours(2)),
        held(3, "bob", Duration::hours(5)),
        urgent,
    ];
    let order: Vec<_> = world.cards().iter().map(|card| card.id.0).collect();
    assert_eq!(order, [1, 3, 2]);
}

#[test]
fn a_waiting_card_names_each_thing_that_holds_it_back_and_a_run_that_left_asks_nothing() {
    let mut world = World::new();
    world.asking = BTreeSet::from([HoldId(1)]);
    world.status.ready.excluded = vec![ExcludedEntry {
        item: named(1, 2),
        link: None,
        reasons: vec![
            NamedNotReady::Held {
                holds: vec![for_a_person(), until_merged(9)],
            },
            NamedNotReady::BlockedBy {
                items: vec![name(5), name(6)],
            },
            NamedNotReady::AreaHeld {
                area: area("api:billing"),
                holder: handle("bob"),
                item: name(7),
            },
        ],
    }];
    let cards = world.cards();
    assert_eq!(cards[0].column, Column::Waiting);
    let named: Vec<_> = cards[0]
        .reasons
        .iter()
        .map(|reason| match reason {
            Reason::Hold { hold, question } => format!(
                "hold {} person={} question={question}",
                hold.id, hold.needs_person
            ),
            Reason::Item { ticket } => format!("item {}", ticket.title),
            Reason::Area {
                area,
                holder,
                ticket,
                ..
            } => format!("{} {} {}", area.full, holder.handle, ticket.title),
        })
        .collect();
    assert_eq!(
        named,
        [
            "hold 1 person=true question=false",
            "hold 2 person=false question=false",
            "item #5",
            "item #6",
            "api:billing bob #7",
        ]
    );
}

#[test]
fn a_question_is_its_runs_only_while_the_member_who_set_it_holds_the_item() {
    let mut world = World::new();
    world.asking = BTreeSet::from([HoldId(1)]);
    let mut taken_over = held(2, "carol", Duration::hours(1));
    taken_over.claim.claim.member = MemberId(3);
    world.status.live = vec![held(1, "alice", Duration::hours(2)), taken_over];
    for id in [1, 2] {
        world
            .held
            .insert(ItemId(id), state(id, Stage::Claimed, vec![for_a_person()]));
    }
    let questions: Vec<_> = world
        .cards()
        .iter()
        .flat_map(|card| &card.reasons)
        .map(|reason| matches!(reason, Reason::Hold { question: true, .. }))
        .collect();
    assert_eq!(questions, [true, false]);
}

#[test]
fn an_area_is_kept_waited_for_already_or_handed_over_and_a_card_offers_to_wait_for_the_last_alone()
{
    let billing = area("api:billing");
    let holding = |id, holder, kind| {
        let mut held = held(id, holder, Duration::hours(1));
        held.claim.claim.areas = ClaimAreas::declared([billing.clone()], NOW);
        held.claim.claim.kind = kind;
        held
    };
    let waiting = |id, holder| {
        let mut held = held(id, holder, Duration::hours(1));
        held.claim.claim.pending =
            BTreeMap::from([(billing.clone(), PendingArea::waiting_for(ItemId(2)))]);
        held
    };
    let feature = |id, holder| holding(id, holder, ClaimKind::Feature);
    let clean_up = || holding(2, "bob", ClaimKind::Debt);
    for (live, stale, stands) in [
        (vec![feature(1, "alice")], vec![feature(2, "bob")], None),
        (vec![feature(2, "bob")], vec![], Some((Way::Held, 2))),
        (vec![clean_up()], vec![], Some((Way::HandedOver, 2))),
        (
            vec![clean_up(), feature(4, "carol")],
            vec![],
            Some((Way::Held, 4)),
        ),
        (
            vec![clean_up(), waiting(5, "carol")],
            vec![],
            Some((Way::Waited, 5)),
        ),
        (
            vec![clean_up()],
            vec![waiting(5, "alice")],
            Some((Way::Waited, 5)),
        ),
    ] {
        let mut world = World::new();
        world.status.live = live;
        world.status.stale = stale;
        world.status.ready.excluded = vec![ExcludedEntry {
            item: named(3, 2),
            link: None,
            reasons: vec![NamedNotReady::AreaHeld {
                area: billing.clone(),
                holder: handle("bob"),
                item: name(2),
            }],
        }];

        let found = way(&billing, &world.status, &handle("alice"));
        assert_eq!(found.map(|(way, held)| (way, held.item.item.id.0)), stands);
        let offers = world.cards().iter().any(|card| {
            matches!(
                card.reasons[..],
                [Reason::Area {
                    hands_over: true,
                    ..
                }]
            )
        });
        assert_eq!(offers, matches!(stands, Some((Way::HandedOver, _))));
    }
}

#[test]
fn a_claimed_card_shows_the_areas_its_claim_holds_and_the_likely_ones_when_it_holds_none() {
    let mut world = World::new();
    let mut declared = held(1, "alice", Duration::hours(2));
    declared.item.item.areas_hint = BTreeSet::from([area("api:billing")]);
    declared.claim.claim.areas = ClaimAreas::declared([area("api:search")], NOW);
    let mut bare = held(2, "alice", Duration::hours(1));
    bare.item.item.areas_hint = BTreeSet::from([area("api:billing")]);
    world.status.live = vec![declared, bare];
    let areas: Vec<Vec<_>> = world
        .cards()
        .into_iter()
        .map(|card| card.areas.into_iter().map(|area| area.full).collect())
        .collect();
    assert_eq!(areas, [["api:search"], ["api:billing"]]);
}

#[test]
fn a_free_card_shows_the_viewers_run_being_made_ready_and_else_the_one_started_last() {
    let preparing = |holder, started| run(holder, RunState::Preparing, started, 1);
    for (runs, shown) in [
        (vec![preparing("bob", 9), preparing("carol", 5)], "carol-5"),
        (vec![preparing("bob", 5), preparing("alice", 9)], "alice-9"),
        (vec![run("alice", RunState::Implementing, 5, 1)], "none"),
        (vec![run("alice", RunState::Preparing, 50, 31)], "none"),
    ] {
        let mut world = World::new();
        world.runs = runs;
        world.status.ready.ready = vec![ready(1), ready(2)];
        let keys = |world: &World| {
            let key = |card: Card| card.run.map(|run| run.run.to_string());
            let keys = world.cards().into_iter().map(key);
            keys.map(|key| key.unwrap_or("none".to_owned()))
                .collect::<Vec<_>>()
        };
        assert_eq!(keys(&world), [shown, "none"]);

        world.status.ready.ready = Vec::new();
        world.status.ready.excluded = vec![ExcludedEntry {
            item: named(1, 2),
            link: None,
            reasons: vec![NamedNotReady::BlockedBy {
                items: vec![name(5)],
            }],
        }];
        assert_eq!(keys(&world), [shown], "an item that waits");
    }
}

/// Item 1, which nobody holds, held for a person and until another item is merged, once bob's run of
/// it answered.
fn answered() -> World {
    let mut world = World::new();
    let answer = run("bob", RunState::Answered, 9, 5);
    let waits = AnsweredItem {
        run: answer.run.run.clone(),
        hold: for_a_person().id,
    };
    world.answered = BTreeMap::from([(ItemId(1), waits)]);
    world.runs = vec![run("carol", RunState::Failed, 20, 15), answer];
    world.status.ready.excluded = vec![ExcludedEntry {
        item: named(1, 2),
        link: None,
        reasons: vec![NamedNotReady::Held {
            holds: vec![until_merged(9), for_a_person()],
        }],
    }];
    world
}

/// The column of the first card, and the run it shows.
fn first(cards: &[Card]) -> (Column, Option<String>) {
    let card = &cards[0];
    (
        card.column,
        card.run.as_ref().map(|run| run.run.to_string()),
    )
}

#[test]
fn an_answered_item_stands_in_needs_you_with_its_run_and_its_holds_whoever_looks() {
    let world = answered();
    for (viewer, mine) in [("alice", false), ("bob", true)] {
        let cards = world.cards_for(viewer);
        let shown = first(&cards);
        assert_eq!(shown, (Column::NeedsYou, Some("bob-9".to_owned())));
        let runner = cards[0].run.as_ref().and_then(|run| run.runner.as_ref());
        let runner = runner.map(|runner| (runner.holder.handle.as_str(), runner.mine));
        assert_eq!(runner, Some(("bob", mine)));
        let holds = cards[0].reasons.iter().map(|reason| match reason {
            Reason::Hold { hold, .. } => hold.id.get(),
            other => panic!("{other:?}"),
        });
        assert_eq!(Vec::from_iter(holds), [2, 1]);
    }
}

#[test]
fn an_answer_gives_way_to_a_run_being_made_ready_to_a_claim_and_to_a_hold_the_card_does_not_name() {
    assert_eq!(first(&answered().cards()).0, Column::NeedsYou);

    let mut preparing = answered();
    let next = run("carol", RunState::Preparing, 2, 1);
    preparing.runs.push(next);
    let shown = first(&preparing.cards());
    assert_eq!(shown, (Column::Waiting, Some("carol-2".to_owned())));

    let mut claimed = answered();
    claimed.status.live = vec![held(1, "alice", Duration::hours(1))];
    assert_eq!(first(&claimed.cards()), (Column::Working, None));

    let mut unnamed = answered();
    unnamed.status.ready.excluded[0].reasons = vec![NamedNotReady::Held {
        holds: vec![until_merged(9)],
    }];
    assert_eq!(first(&unnamed.cards()), (Column::Waiting, None));
}

/// What bob's check of an item came to: blocked, with a hold that `waits` for a person or not any more.
fn checked(waits: bool) -> NamedQaOutcome {
    let hold = for_a_person();
    NamedQaOutcome {
        outcome: QaOutcome {
            report: QaReport {
                result: QaResult::Blocked,
                commit: None,
                summary: QaSummary::parse("The invoice shows two addresses").unwrap(),
                needs_person: Some(hold.text.clone()),
            },
            hold: Some(hold.id),
            by: MemberId(1),
            at: NOW,
            went_back: false,
        },
        by: handle("bob"),
        standing: QaStanding::Current,
        waits: waits.then_some(hold),
    }
}

#[test]
fn an_item_nobody_holds_names_what_its_check_left_for_a_person_and_the_run_started_last() {
    let ended = |holder, started| run(holder, RunState::Merged, started, started - 1);
    let mut done = World::new();
    done.completed = vec![completed(1, "alice", Duration::hours(1))];
    let mut released = World::new();
    released.status.ready.excluded = vec![ExcludedEntry {
        item: named(1, 2),
        link: None,
        reasons: vec![NamedNotReady::Held {
            holds: vec![for_a_person()],
        }],
    }];
    for (mut world, column) in [(done, Column::History), (released, Column::Waiting)] {
        let mut unclaimed = run("dave", RunState::Stopped, 35, 31);
        unclaimed.run.report.items = RunItems::new(vec![RunItem {
            item: ItemId(1),
            claimed_at: None,
        }])
        .unwrap();
        world.runs = vec![ended("bob", 40), ended("alice", 60), unclaimed];
        world.qa = BTreeMap::from([(ItemId(1), checked(true))]);
        let cards = world.cards();
        assert_eq!(first(&cards), (column, Some("bob-40".to_owned())));
        let holds = cards[0].reasons.iter().map(|reason| match reason {
            Reason::Hold { hold, .. } => hold.id.get(),
            other => panic!("{other:?}"),
        });
        assert_eq!(Vec::from_iter(holds), [1], "{column:?}");

        world.qa = BTreeMap::from([(ItemId(1), checked(false))]);
        assert_eq!(first(&world.cards()), (column, None), "somebody decided");

        if column == Column::Waiting {
            world.qa = BTreeMap::from([(ItemId(1), checked(true))]);
            world.runs.push(run("carol", RunState::Preparing, 30, 1));
            let shown = first(&world.cards());
            assert_eq!(shown, (column, Some("carol-30".to_owned())));
        }
    }
}
