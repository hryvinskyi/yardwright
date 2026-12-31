//! Who is given an order, how long, and what a later one does to it.

use time::{Duration, OffsetDateTime};

use super::listener::{RestingRuns, RunListener, RunMachine};
use super::order::{ItemDigest, OrderRefusal, OrderStanding, OrderState, RunOrder, Wanted};
use super::pipeline::AnswerOnly;
use super::start_point::{Agreed, FromPull, NewBranchName, OpensAs, PullWay, StartsFrom};
use super::{RunKey, RunReason};
use crate::commit::CommitSha;
use crate::ids::{ItemId, RunOrderId};
use crate::radar::BranchName;
use crate::repo::RepoId;
use crate::report::MachineId;
use crate::review::PrRef;
use crate::session::{CheckoutToken, HostName};
use crate::testing::{ALICE, areas};

pub(super) const KEY: &str = "r-0123456789ab";
pub(super) const OTHER_KEY: &str = "r-ba9876543210";

/// When every order of these tests was placed.
const PLACED: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

const SECOND: Duration = Duration::SECOND;

pub(super) fn key(text: &str) -> RunKey {
    RunKey::parse(text).unwrap()
}

fn checkout(digit: &str) -> CheckoutToken {
    CheckoutToken::parse(&digit.repeat(32)).unwrap()
}

pub(super) fn digest(digit: &str) -> ItemDigest {
    ItemDigest::parse(&digit.repeat(64)).unwrap()
}

fn why(text: &str) -> RunReason {
    RunReason::parse(text).unwrap()
}

fn start(item: u64) -> Wanted {
    Wanted::Start {
        item: ItemId(item),
        areas: areas(&["web:orders"]),
        seen: digest("a"),
        base: None,
        profile: None,
        pipeline: None,
        from: None,
        branch: None,
        opens: None,
    }
}

fn stop(run: &str) -> Wanted {
    Wanted::Stop { run: key(run) }
}

fn resume(run: &str) -> Wanted {
    Wanted::Resume { run: key(run) }
}

fn bring_in(run: &str) -> Wanted {
    Wanted::BringInBase { run: key(run) }
}

fn publish(run: &str) -> Wanted {
    Wanted::Publish { run: key(run) }
}

fn retarget(run: &str) -> Wanted {
    Wanted::Retarget {
        run: key(run),
        base: BranchName::parse("release").unwrap(),
        moved: false,
    }
}

fn go_on_from(run: &str) -> Wanted {
    Wanted::GoOnFrom {
        run: key(run),
        head: CommitSha::parse(&"c".repeat(40)).unwrap(),
    }
}

/// What works on the pull request of a run or on the branch it is to have.
const CHANGES: [fn(&str) -> Wanted; 4] = [bring_in, publish, retarget, go_on_from];

fn order(wanted: Wanted, state: OrderState) -> RunOrder {
    RunOrder {
        id: RunOrderId(7),
        member: ALICE,
        listener: checkout("a"),
        host: HostName::parse("alice-mac").unwrap(),
        wanted,
        placed_at: PLACED,
        state,
    }
}

fn taken(run: Option<&str>) -> OrderState {
    OrderState::Taken {
        at: PLACED,
        run: run.map(key),
    }
}

fn refused() -> OrderState {
    OrderState::Refused {
        at: PLACED,
        why: why("the pool is full"),
    }
}

#[test]
fn an_order_waits_for_12_hours_and_an_answer_to_a_taken_one_for_10_minutes() {
    let waits = PLACED + Duration::hours(12);
    let answers = PLACED + Duration::minutes(10);
    for (state, now, standing, open) in [
        (
            OrderState::Waiting,
            waits - SECOND,
            OrderStanding::Waiting,
            true,
        ),
        (OrderState::Waiting, waits, OrderStanding::Lapsed, false),
        (
            taken(Some(KEY)),
            answers - SECOND,
            OrderStanding::Taken,
            true,
        ),
        (taken(Some(KEY)), answers, OrderStanding::Unheard, false),
        (refused(), PLACED, OrderStanding::Refused, false),
    ] {
        let order = order(start(42), state);
        assert_eq!(order.standing(now), standing, "{now}");
        assert_eq!(order.is_open(now), open, "{standing:?}");
    }
}

#[test]
fn an_order_is_given_once_to_the_listener_it_was_placed_for() {
    let mine = checkout("a");
    let now = PLACED + Duration::minutes(5);
    let mut given = order(start(42), OrderState::Waiting);
    assert_eq!(
        given.take(&checkout("b"), Some(key(KEY)), now),
        Err(OrderRefusal::Gone)
    );
    assert_eq!(given.take(&mine, Some(key(KEY)), now), Ok(()));
    let once = OrderState::Taken {
        at: now,
        run: Some(key(KEY)),
    };
    assert_eq!(given.state, once);

    let answers = now + Duration::minutes(10);
    assert_eq!(given.take(&mine, Some(key(KEY)), answers - SECOND), Ok(()));
    assert_eq!(given.state, once, "a repeated request changes nothing");
    for (run, at) in [(OTHER_KEY, now), (KEY, answers)] {
        let again = given.take(&mine, Some(key(run)), at);
        assert_eq!(again, Err(OrderRefusal::Gone), "{run} {at}");
    }

    let lapsed = (OrderState::Waiting, PLACED + Duration::hours(12));
    for (state, now) in [lapsed, (refused(), PLACED)] {
        let mut late = order(start(42), state);
        let given = late.take(&mine, Some(key(KEY)), now);
        assert_eq!(given, Err(OrderRefusal::Gone), "{:?}", late.state);
    }
}

#[test]
fn only_a_start_names_the_key_of_the_run_it_begins_and_one_yw_made() {
    for (wanted, run, given) in [
        (start(42), None, Err(OrderRefusal::Key)),
        (start(42), Some("r-1"), Err(OrderRefusal::Key)),
        (stop(KEY), Some(OTHER_KEY), Err(OrderRefusal::Key)),
        (resume(KEY), Some(OTHER_KEY), Err(OrderRefusal::Key)),
        (stop(KEY), None, Ok(())),
        (resume(KEY), None, Ok(())),
    ] {
        let mut order = order(wanted, OrderState::Waiting);
        let answer = order.take(&checkout("a"), run.map(key), PLACED);
        assert_eq!(answer, given, "{:?} {run:?}", order.wanted);
        assert_eq!(order.state == OrderState::Waiting, given.is_err());
    }
}

#[test]
fn its_listener_alone_says_why_it_was_not_done_and_the_first_reason_stays() {
    let late = PLACED + Duration::hours(1);
    let full = || why("the pool is full");
    for state in [OrderState::Waiting, taken(Some(KEY))] {
        let mut order = order(start(42), state.clone());
        let others = order.refuse(&checkout("b"), full(), late);
        assert_eq!(others, Err(OrderRefusal::Gone));
        assert_eq!(order.state, state);
        order.refuse(&checkout("a"), full(), late).unwrap();
        let again = order.refuse(&checkout("a"), why("another"), late + SECOND);
        assert_eq!(again, Ok(()));
        let kept = OrderState::Refused {
            at: late,
            why: full(),
        };
        assert_eq!(order.state, kept);
    }
    let order = order(stop(KEY), taken(None));
    assert_eq!(order.finish(&checkout("a")), Ok(()));
    assert_eq!(order.finish(&checkout("b")), Err(OrderRefusal::Gone));
}

pub(super) fn machine() -> RunMachine {
    RunMachine {
        id: MachineId::from_bits(1),
        host: HostName::parse("alice-mac").unwrap(),
    }
}

/// The checkout of these digits on the machine `id`, last heard at the start of these tests.
fn listener(digit: &str, id: u128) -> RunListener {
    RunListener {
        member: ALICE,
        checkout: checkout(digit),
        machine: RunMachine {
            id: MachineId::from_bits(id),
            host: HostName::parse("alice-mini").unwrap(),
        },
        repository: RepoId::parse("web").unwrap(),
        room: 1,
        resting: RestingRuns::default(),
        lacks: std::collections::BTreeSet::new(),
        agents: None,
        pipelines: None,
        answer_only: AnswerOnly::default(),
        shows_setup: false,
        takes_commands: false,
        names_files: false,
        begins_from: false,
        ends_and_checks: false,
        keeps_candidates: false,
        version: None,
        seen_at: PLACED,
    }
}

#[test]
fn what_is_asked_of_a_run_passes_to_another_checkout_of_its_machine_once_its_own_left() {
    let gone = PLACED + RunListener::SILENT + SECOND;
    let lapsed = PLACED + RunOrder::WAITS;
    let chosen = listener("a", 1);
    let (there, elsewhere) = (listener("b", 1), listener("b", 2));
    let newer = RunListener {
        begins_from: true,
        ..there.clone()
    };
    let waiting = || OrderState::Waiting;
    for (what, wanted, state, chosen, to, now, passes) in [
        ("a stop", stop(KEY), waiting(), None, &there, PLACED, true),
        (
            "a resume",
            resume(KEY),
            waiting(),
            None,
            &there,
            PLACED,
            true,
        ),
        ("a start", start(42), waiting(), None, &there, PLACED, false),
        (
            "silent",
            stop(KEY),
            waiting(),
            Some(&chosen),
            &there,
            gone,
            true,
        ),
        (
            "listens",
            stop(KEY),
            waiting(),
            Some(&chosen),
            &there,
            gone - SECOND,
            false,
        ),
        (
            "another machine",
            stop(KEY),
            waiting(),
            None,
            &elsewhere,
            PLACED,
            false,
        ),
        (
            "to an older yw",
            publish(KEY),
            waiting(),
            None,
            &there,
            PLACED,
            false,
        ),
        (
            "to a yw that knows it, while its own listens and does not",
            publish(KEY),
            waiting(),
            Some(&chosen),
            &newer,
            PLACED,
            true,
        ),
        ("taken", stop(KEY), taken(None), None, &there, PLACED, false),
        ("lapsed", stop(KEY), waiting(), None, &there, lapsed, false),
    ] {
        let mut passed = order(wanted, state);
        let before = passed.clone();
        assert_eq!(
            passed.pass_on(chosen, &machine(), to, now),
            passes,
            "{what}"
        );
        let after = RunOrder {
            listener: checkout("b"),
            host: HostName::parse("alice-mini").unwrap(),
            ..before.clone()
        };
        assert_eq!(passed, if passes { after } else { before }, "{what}");
    }
}

#[test]
fn an_order_is_taken_back_unless_a_machine_is_at_it() {
    let now = PLACED + Duration::minutes(9);
    let withdraw = |state, now| order(start(42), state).withdraw(now);
    assert_eq!(withdraw(OrderState::Waiting, now), Ok(()));
    assert_eq!(withdraw(taken(Some(KEY)), now), Err(OrderRefusal::Taken));
    let unheard = PLACED + Duration::minutes(10);
    assert_eq!(withdraw(taken(Some(KEY)), unheard), Ok(()));
    assert_eq!(withdraw(refused(), now), Ok(()));
}

#[test]
fn an_open_order_stands_against_the_same_one_and_a_stop_against_a_resume() {
    let now = PLACED + Duration::minutes(9);
    let open = Err(OrderRefusal::Open);
    for (kept, state, new, gives_way) in [
        (start(42), OrderState::Waiting, start(42), open),
        (start(42), refused(), start(42), Ok(true)),
        (start(42), OrderState::Waiting, start(43), Ok(false)),
        (stop(KEY), taken(None), stop(KEY), open),
        (stop(KEY), refused(), stop(KEY), Ok(true)),
        (stop(KEY), OrderState::Waiting, stop(OTHER_KEY), Ok(false)),
        (resume(KEY), OrderState::Waiting, resume(KEY), open),
        (resume(KEY), refused(), resume(KEY), Ok(true)),
        (resume(KEY), OrderState::Waiting, stop(KEY), Ok(true)),
        (resume(KEY), taken(None), stop(KEY), Ok(false)),
        (resume(KEY), OrderState::Waiting, stop(OTHER_KEY), Ok(false)),
        (stop(KEY), OrderState::Waiting, resume(KEY), open),
        (stop(KEY), refused(), resume(KEY), Ok(false)),
    ] {
        let kept = order(kept, state);
        let answer = kept.gives_way_to(&new, now);
        assert_eq!(answer, gives_way, "{kept:?} for {new:?}");
    }
}

#[test]
fn an_open_start_in_a_pull_request_stands_against_one_of_another_item_that_goes_on_there() {
    use PullWay::{Beside, GoOn};
    let now = PLACED + Duration::minutes(9);
    let start_in = |item, named: &str, way| {
        let mut wanted = start(item);
        if let Wanted::Start { from, .. } = &mut wanted {
            *from = Some(StartsFrom::Pull(FromPull {
                pr: PrRef::parse(named).unwrap(),
                head: CommitSha::parse(&"c".repeat(40)).unwrap(),
                way,
                agreed: Agreed::default(),
            }));
        }
        wanted
    };
    let (there, elsewhere) = ("acme/widgets#12", "acme/api#12");
    let open = Err(OrderRefusal::Open);
    for (state, way, new, gives_way) in [
        (OrderState::Waiting, GoOn, (there, GoOn), open),
        (taken(Some(KEY)), GoOn, (there, GoOn), open),
        (refused(), GoOn, (there, GoOn), Ok(false)),
        (OrderState::Waiting, GoOn, (elsewhere, GoOn), Ok(false)),
        (OrderState::Waiting, GoOn, (there, Beside), Ok(false)),
        (OrderState::Waiting, Beside, (there, GoOn), Ok(false)),
    ] {
        let kept = order(start_in(42, there, way), state);
        let new = start_in(43, new.0, new.1);
        let answer = kept.gives_way_to(&new, now);
        assert_eq!(answer, gives_way, "{kept:?} for {new:?}");
    }
}

#[test]
fn what_works_on_a_pull_request_stands_against_all_that_does_and_gives_way_to_a_stop() {
    let now = PLACED + Duration::minutes(9);
    let open = Err(OrderRefusal::Open);
    let waiting = || OrderState::Waiting;
    for (index, change) in CHANGES.into_iter().enumerate() {
        for (kept, state, new, gives_way) in [
            (change(KEY), waiting(), stop(KEY), Ok(true)),
            (change(KEY), taken(None), stop(KEY), Ok(false)),
            (change(KEY), waiting(), resume(KEY), Ok(false)),
            (resume(KEY), waiting(), change(KEY), Ok(true)),
            (resume(KEY), taken(None), change(KEY), Ok(false)),
            (stop(KEY), waiting(), change(KEY), open),
            (stop(KEY), refused(), change(KEY), Ok(false)),
        ] {
            let kept = order(kept, state);
            let answer = kept.gives_way_to(&new, now);
            assert_eq!(answer, gives_way, "{kept:?} for {new:?}");
        }
        for (other_index, other) in CHANGES.into_iter().enumerate() {
            let is_same = index == other_index;
            for (state, run, gives_way) in [
                (taken(None), KEY, open),
                (refused(), KEY, Ok(is_same)),
                (waiting(), OTHER_KEY, Ok(false)),
            ] {
                let kept = order(change(KEY), state);
                let answer = kept.gives_way_to(&other(run), now);
                assert_eq!(answer, gives_way, "{kept:?} for {:?}", other(run));
            }
        }
    }
}

#[test]
fn only_a_newer_yw_carries_out_a_start_from_elsewhere_and_the_changes_of_a_pull_request() {
    type Point = (Option<StartsFrom>, Option<NewBranchName>, Option<OpensAs>);
    let began = |(from_that, called, opened): Point| {
        let mut wanted = start(42);
        if let Wanted::Start {
            base,
            from,
            branch,
            opens,
            ..
        } = &mut wanted
        {
            *base = Some(BranchName::parse("release").unwrap());
            (*from, *branch, *opens) = (from_that, called, opened);
        }
        wanted
    };
    let name = NewBranchName::parse("alice/42-round").unwrap();
    for (wanted, is_newer) in [
        (began((None, None, None)), false),
        (began((Some(StartsFrom::Run(key(KEY))), None, None)), true),
        (began((None, Some(name), None)), true),
        (began((None, None, Some(OpensAs::Ready))), true),
        (stop(KEY), false),
        (resume(KEY), false),
        (bring_in(KEY), false),
        (publish(KEY), true),
        (retarget(KEY), true),
        (go_on_from(KEY), true),
    ] {
        assert_eq!(wanted.needs_begins_from(), is_newer, "{wanted:?}");
    }
}
