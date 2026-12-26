use std::fs::File;
use std::path::Path;

use yw_client::private_file::Principal;
use yw_domain::session::CheckoutToken;

use yw_domain::run::order::ItemDigest;

use super::*;

fn token(digit: char) -> CheckoutToken {
    CheckoutToken::parse(&digit.to_string().repeat(32)).unwrap()
}

/// What a listener of another checkout wrote down.
fn elsewhere(wanted: Wanted) -> Kept {
    Kept {
        listener: token('b'),
        wanted,
    }
}

/// The desk of the listener of a checkout, on a machine whose state is in `state`.
fn desk(state: &Path) -> Desk {
    let place = Place {
        checkout: state.join("widgets"),
        token: token('a'),
        state: state.to_owned(),
        runs: state.join("runs"),
        orders: state.join("run-orders"),
    };
    let principal = Principal::from_env(&|_| None);
    let runs = Runs::new(place.runs.clone(), principal, state.join("yw"));
    Desk::at(place, runs, 2)
}

/// An order to stop a run, and the same as another checkout's listener wrote it down in `state`.
fn passed_on(state: &Path) -> (GivenRunOrder, OrderDir) {
    let run = RunKey::parse("r-00000000000b").unwrap();
    let order = GivenRunOrder {
        id: RunOrderId(7),
        work: RunOrderWork::Stop { run: run.clone() },
    };
    let dir = OrderDir::of(&state.join("run-orders"), order.id);
    dir.write(&elsewhere(Wanted::Stop { run })).unwrap();
    (order, dir)
}

#[test]
fn an_order_another_checkouts_listener_left_is_answered_for_by_the_one_it_is_given_to() {
    let state = tempfile::tempdir().unwrap();
    let mut desk = desk(state.path());
    let (order, _) = passed_on(state.path());

    let wanted = desk.ask(&order).unwrap();
    assert!(desk.look().orders.contains_key(&order.id));
    desk.begin(order.id, &wanted);
    assert_eq!(desk.look().said(), [order.id]);
}

#[test]
fn an_order_another_checkouts_listener_has_begun_stays_with_it() {
    let state = tempfile::tempdir().unwrap();
    let mut desk = desk(state.path());
    let (order, dir) = passed_on(state.path());
    dir.start().unwrap();

    desk.ask(&order).unwrap();
    desk.forget(order.id);
    assert_eq!(dir.kept().map(|kept| kept.listener), Some(token('b')));
    assert!(dir.is_started());
}

#[test]
fn a_run_another_checkouts_listener_has_just_begun_takes_a_place_on_the_machine() {
    let state = tempfile::tempdir().unwrap();
    let mut desk = desk(state.path());
    let mut room = || desk.look().room();

    let run = |key: &str| RunKey::parse(key).unwrap();
    let start = Wanted::Start {
        item: ItemId(42),
        areas: BTreeSet::new(),
        seen: ItemDigest::parse(&"a".repeat(64)).unwrap(),
        base: None,
        profile: None,
        run: run("r-00000000000a"),
    };
    let stop = Wanted::Stop {
        run: run("r-00000000000b"),
    };
    let order = |id, wanted| {
        let order = OrderDir::of(&state.path().join("run-orders"), RunOrderId(id));
        order.write(&elsewhere(wanted)).unwrap();
        order
    };
    let begun = order(1, start);
    assert_eq!(room(), 2, "it is not begun yet");
    begun.start().unwrap();
    order(2, stop).start().unwrap();
    assert_eq!(room(), 1);

    let started = begun.path().join("started");
    let started = File::options().write(true).open(started).unwrap();
    let now = SystemTime::now();
    started.set_modified(now - ON_ITS_WAY).unwrap();
    assert_eq!(room(), 2, "the run itself shows by now who is at it");
    started.set_modified(now).unwrap();
    begun.say(&Word::refused("The pool is full.")).unwrap();
    assert_eq!(room(), 2, "nothing came of it");
}
