//! The contract of what the browser asks of a member's machines: one listener per checkout, and one
//! order per kind and target, read by their own member and gone with them.

use super::*;

use yw_domain::ids::RunOrderId;
use yw_domain::program::ProgramVersion;
use yw_domain::report::MachineId;
use yw_domain::retention::RunOrdersPast;
use yw_domain::review::PrRef;
use yw_domain::run::agents::{
    AgentChoice, AgentProgramName, AgentWord, MachineAgents, ProfileName, Profiles, Reviewer,
    RunAgent, RunAgents,
};
use yw_domain::run::listener::{MachineLack, RestingRuns, RunListener, RunMachine};
use yw_domain::run::order::{ItemDigest, OrderState, RunOrder, Wanted};
use yw_domain::run::pipeline::{
    AnswerOnly, MachinePipelines, PipelineChoice, PipelineName, PipelineTitle,
};
use yw_domain::run::start_point::{Agreed, FromPull, NewBranchName, OpensAs, PullWay, StartsFrom};
use yw_domain::run::{
    KeptRun, KeptSteps, RunItem, RunItems, RunKey, RunReason, RunReport, RunStanding, RunState,
};

contract!(
    a_listener_is_one_per_checkout_of_a_member_and_is_replaced_whole,
    an_order_is_kept_whole_and_replaced_whole,
    an_order_is_one_per_kind_and_target_of_a_member,
    a_listener_or_an_order_naming_a_missing_record_fails_the_commit,
    the_orders_and_listeners_of_a_member_go_and_no_others,
    orders_and_listeners_go_when_their_own_date_is_past,
);

const KEY: &str = "r-0123456789ab";

fn key(text: &str) -> RunKey {
    RunKey::parse(text).unwrap()
}

fn checkout(digit: &str) -> CheckoutToken {
    CheckoutToken::parse(&digit.repeat(32)).unwrap()
}

fn quick() -> ProfileName {
    ProfileName::parse("quick").unwrap()
}

/// One agent for both roles, and a profile no run can work with.
fn agents() -> MachineAgents {
    let word = |text: &str| Some(AgentWord::parse(text).unwrap());
    let agent = RunAgent {
        program: AgentProgramName::parse("Some Agent").unwrap(),
        model: word("example-1"),
        effort: None,
    };
    let unready = AgentChoice::Unready(RunReason::parse("none is installed").unwrap());
    MachineAgents {
        usual: AgentChoice::Ready(RunAgents {
            implementer: agent.clone(),
            reviewer: Reviewer::Ready(RunAgent {
                effort: word("high"),
                ..agent
            }),
        }),
        profiles: Profiles::new([(quick(), unready)].into()).unwrap(),
    }
}

fn plan() -> PipelineName {
    PipelineName::parse("plan").unwrap()
}

/// A pipeline a run can follow, and one none can.
fn pipelines() -> MachinePipelines {
    let title = PipelineTitle::parse("A plan first").unwrap();
    let named = [
        (plan(), PipelineChoice::Fit(title)),
        (
            PipelineName::parse("broken").unwrap(),
            PipelineChoice::Unfit,
        ),
    ];
    MachinePipelines::new(named.into()).unwrap()
}

fn listener(member: MemberId, digit: &str, seen: i64) -> RunListener {
    RunListener {
        member,
        checkout: checkout(digit),
        machine: RunMachine {
            id: MachineId::from_bits(1),
            host: HostName::parse("alice-mac").unwrap(),
        },
        repository: RepoId::parse("web").unwrap(),
        room: 3,
        resting: RestingRuns::new(BTreeSet::from([key(KEY)])).unwrap(),
        lacks: BTreeSet::from([MachineLack::ForgeTool]),
        agents: Some(agents()),
        pipelines: Some(pipelines()),
        answer_only: AnswerOnly::new([plan()].into()).unwrap(),
        shows_setup: true,
        takes_commands: true,
        names_files: false,
        begins_from: true,
        ends_and_checks: true,
        keeps_candidates: true,
        version: Some(ProgramVersion::parse("0.9.1").unwrap()),
        seen_at: at(seen),
    }
}

fn start(item: ItemId) -> Wanted {
    Wanted::Start {
        item,
        areas: areas(&["web:billing", "web:search"]),
        seen: ItemDigest::parse(&"d".repeat(64)).unwrap(),
        base: Some(BranchName::parse("release/2").unwrap()),
        profile: Some(quick()),
        pipeline: Some(plan()),
        from: None,
        branch: Some(NewBranchName::parse("alice/42-round").unwrap()),
        opens: Some(OpensAs::Draft),
    }
}

/// One that begins from a pull request, with all that was agreed to.
fn start_from_pull(item: ItemId) -> Wanted {
    Wanted::Start {
        item,
        areas: areas(&["web:billing"]),
        seen: ItemDigest::parse(&"d".repeat(64)).unwrap(),
        base: None,
        profile: None,
        pipeline: None,
        from: Some(StartsFrom::Pull(FromPull {
            pr: PrRef::parse("acme/widgets#12").unwrap(),
            head: head(),
            way: PullWay::Beside,
            agreed: Agreed {
                their_branch: false,
                fork_code: true,
            },
        })),
        branch: None,
        opens: Some(OpensAs::Ready),
    }
}

fn head() -> CommitSha {
    CommitSha::parse(&"c".repeat(40)).unwrap()
}

fn stop() -> Wanted {
    Wanted::Stop { run: key(KEY) }
}

fn resume() -> Wanted {
    Wanted::Resume { run: key(KEY) }
}

fn bring_in() -> Wanted {
    Wanted::BringInBase { run: key(KEY) }
}

/// An order of Alice's, placed at the moment of its id.
fn order(id: u64, wanted: Wanted, state: OrderState) -> RunOrder {
    RunOrder {
        id: RunOrderId(id),
        member: ALICE,
        listener: checkout("a"),
        host: HostName::parse("alice-mac").unwrap(),
        wanted,
        placed_at: at(i64::try_from(id).unwrap()),
        state,
    }
}

fn waiting(id: u64, wanted: Wanted) -> RunOrder {
    order(id, wanted, OrderState::Waiting)
}

fn taken(seconds: i64, run: Option<&str>) -> OrderState {
    OrderState::Taken {
        at: at(seconds),
        run: run.map(key),
    }
}

fn refused(seconds: i64) -> OrderState {
    OrderState::Refused {
        at: at(seconds),
        why: RunReason::parse("the pool is full").unwrap(),
    }
}

/// The project's records, with a run of Alice's an order may name.
async fn seed_run(store: &Arc<dyn Store>) {
    seed(store).await;
    let run = KeptRun {
        run: key(KEY),
        member: ALICE,
        report: RunReport {
            seq: 1,
            standing: RunStanding {
                state: RunState::Implementing,
                held_up: false,
                round: 1,
                checks: None,
            },
            reason: None,
            items: RunItems::new(vec![RunItem {
                item: FIRST,
                claimed_at: None,
            }])
            .unwrap(),
            machine: None,
            spending: None,
            story: None,
            pipeline: None,
            sessions: None,
            began: None,
            drift: None,
        },
        started_at: at(1),
        reported_at: at(1),
        ended_at: None,
        steps: KeptSteps::default(),
        changed: None,
        turned_seq: 0,
    };
    let mut tx = store.begin().await.unwrap();
    tx.save_reported_run(A, &run).await.unwrap();
    tx.commit().await.unwrap();
}

async fn save(store: &Arc<dyn Store>, orders: &[RunOrder], listeners: &[RunListener]) {
    let mut tx = store.begin().await.unwrap();
    for order in orders {
        tx.save_run_order(A, order).await.unwrap();
    }
    for listener in listeners {
        tx.save_run_listener(A, listener).await.unwrap();
    }
    tx.commit().await.unwrap();
}

/// The ids of a member's orders and the moments their listeners were seen, in the store's order.
async fn kept(store: &Arc<dyn Store>, member: MemberId) -> (Vec<u64>, Vec<OffsetDateTime>) {
    let mut tx = store.read().await.unwrap();
    let orders = tx.run_orders_of(A, member).await.unwrap();
    let listeners = tx.run_listeners_of(A, member).await.unwrap();
    (
        orders.iter().map(|order| order.id.get()).collect(),
        listeners.iter().map(|listener| listener.seen_at).collect(),
    )
}

async fn a_listener_is_one_per_checkout_of_a_member_and_is_replaced_whole(store: Arc<dyn Store>) {
    seed(&store).await;
    let first = listener(ALICE, "a", 10);
    let bobs = listener(BOB, "a", 20);
    save(&store, &[], &[first.clone(), bobs.clone()]).await;
    let moved = RunListener {
        machine: RunMachine {
            id: MachineId::from_bits(2),
            host: HostName::parse("alice-air").unwrap(),
        },
        repository: RepoId::parse("api").unwrap(),
        room: 0,
        resting: RestingRuns::default(),
        lacks: BTreeSet::from([MachineLack::ForgeSignIn]),
        agents: None,
        pipelines: None,
        answer_only: AnswerOnly::default(),
        shows_setup: false,
        takes_commands: false,
        names_files: true,
        begins_from: false,
        ends_and_checks: false,
        keeps_candidates: false,
        version: None,
        seen_at: at(30),
        ..first.clone()
    };
    let other = listener(ALICE, "b", 40);
    let mut tx = store.begin().await.unwrap();
    assert_eq!(tx.run_listeners_of(A, ALICE).await.unwrap(), [first]);
    tx.save_run_listener(A, &moved).await.unwrap();
    tx.save_run_listener(A, &other).await.unwrap();
    let hers = tx.run_listeners_of(A, ALICE).await.unwrap();
    assert_eq!(hers, [moved, other.clone()]);
    assert_eq!(tx.run_listeners_of(B, ALICE).await.unwrap(), []);
    for _ in 0..2 {
        let gone = tx.delete_run_listener(A, ALICE, &checkout("a")).await;
        gone.unwrap();
    }
    assert_eq!(tx.run_listeners_of(A, ALICE).await.unwrap(), [other]);
    assert_eq!(tx.run_listeners_of(A, BOB).await.unwrap(), [bobs]);
}

async fn an_order_is_kept_whole_and_replaced_whole(store: Arc<dyn Store>) {
    seed_run(&store).await;
    let orders = [
        order(1, start(FIRST), taken(5, Some(KEY))),
        order(2, stop(), refused(6)),
        order(3, resume(), OrderState::Waiting),
        order(4, bring_in(), OrderState::Waiting),
        order(5, start_from_pull(SECOND), OrderState::Waiting),
        order(6, Wanted::Publish { run: key(KEY) }, OrderState::Waiting),
        order(
            7,
            Wanted::Retarget {
                run: key(KEY),
                base: BranchName::parse("release/3").unwrap(),
                moved: true,
            },
            OrderState::Waiting,
        ),
        order(
            8,
            Wanted::GoOnFrom {
                run: key(KEY),
                head: head(),
            },
            OrderState::Waiting,
        ),
    ];
    // The one placed last is stored first.
    let mut stored = orders.clone();
    stored.reverse();
    save(&store, &stored, &[]).await;
    let mut tx = store.begin().await.unwrap();
    assert_eq!(tx.run_orders_of(A, ALICE).await.unwrap(), orders);
    assert_eq!(tx.run_orders_of(A, BOB).await.unwrap(), []);
    let [first, second, third, ..] = &orders;
    let read = tx.run_order(A, first.id).await.unwrap();
    assert_eq!(read.as_ref(), Some(first));
    assert_eq!(tx.run_order(B, first.id).await.unwrap(), None);

    let now = order(1, start(FIRST), refused(7));
    tx.save_run_order(A, &now).await.unwrap();
    let kept = tx.run_orders_of(A, ALICE).await.unwrap();
    assert_eq!(kept, [&[now][..], &orders[1..]].concat());
    for _ in 0..2 {
        tx.delete_run_order(A, second.id).await.unwrap();
    }
    assert_eq!(tx.run_order(A, second.id).await.unwrap(), None);
    assert!(tx.run_order(A, third.id).await.unwrap().is_some());
}

async fn an_order_is_one_per_kind_and_target_of_a_member(store: Arc<dyn Store>) {
    seed_run(&store).await;
    let kept = [waiting(1, start(FIRST)), waiting(2, stop())];
    save(&store, &kept, &[]).await;
    let mut tx = store.begin().await.unwrap();
    for twin in [waiting(3, start(FIRST)), waiting(4, stop())] {
        let refused = tx.save_run_order(A, &twin).await;
        assert!(matches!(refused, Err(StoreError::Duplicate)), "{twin:?}");
    }
    let bobs = RunOrder {
        member: BOB,
        ..waiting(5, start(FIRST))
    };
    for other in [waiting(6, start(SECOND)), waiting(7, resume()), bobs] {
        tx.save_run_order(A, &other).await.unwrap();
    }
}

async fn a_listener_or_an_order_naming_a_missing_record_fails_the_commit(store: Arc<dyn Store>) {
    seed(&store).await;
    let nobodys = RunOrder {
        member: DAVE,
        ..waiting(1, start(FIRST))
    };
    for order in [nobodys, waiting(2, start(GADGET)), waiting(3, stop())] {
        let mut tx = store.begin().await.unwrap();
        tx.save_run_order(A, &order).await.unwrap();
        assert!(tx.commit().await.is_err(), "{order:?}");
    }
    let mut tx = store.begin().await.unwrap();
    let nobodys = listener(DAVE, "a", 1);
    tx.save_run_listener(A, &nobodys).await.unwrap();
    assert!(tx.commit().await.is_err());
}

async fn the_orders_and_listeners_of_a_member_go_and_no_others(store: Arc<dyn Store>) {
    seed(&store).await;
    let bobs = RunOrder {
        member: BOB,
        ..waiting(2, start(FIRST))
    };
    let listeners = [listener(ALICE, "a", 1), listener(BOB, "b", 2)];
    save(&store, &[waiting(1, start(FIRST)), bobs], &listeners).await;
    let mut tx = store.begin().await.unwrap();
    tx.delete_run_orders_of(A, ALICE).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(kept(&store, ALICE).await, (vec![], vec![]));
    assert_eq!(kept(&store, BOB).await, (vec![2], vec![at(2)]));
}

async fn orders_and_listeners_go_when_their_own_date_is_past(store: Arc<dyn Store>) {
    seed_run(&store).await;
    let past = RunOrdersPast {
        placed: at(100),
        taken: at(200),
        refused: at(300),
        heard: at(400),
    };
    // Each kind of order stands on its date and one moment before it.
    save(
        &store,
        &[
            waiting(99, start(FIRST)),
            waiting(100, start(SECOND)),
            order(1, start(THIRD), taken(199, Some(KEY))),
            order(2, stop(), taken(200, None)),
        ],
        &[listener(ALICE, "a", 399), listener(ALICE, "b", 400)],
    )
    .await;
    let clear = || async {
        let mut tx = store.begin().await.unwrap();
        tx.delete_old_run_orders(A, &past).await.unwrap();
        tx.commit().await.unwrap();
        kept(&store, ALICE).await
    };
    assert_eq!(clear().await, (vec![2, 100], vec![at(400)]));
    let answered = [
        order(2, stop(), refused(299)),
        order(3, resume(), refused(300)),
    ];
    save(&store, &answered, &[]).await;
    assert_eq!(clear().await, (vec![3, 100], vec![at(400)]));
}
