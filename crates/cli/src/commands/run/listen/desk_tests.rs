use std::fs::{self, File};
use std::os::unix::fs::symlink;
use std::path::Path;

use yw_client::api::{GivenRunAsk, RunOrderWork};
use yw_client::private_file::Principal;
use yw_domain::ids::RunAskId;
use yw_domain::run::ask::RunWant;
use yw_domain::run::order::ItemDigest;
use yw_domain::session::CheckoutToken;
use yw_domain::worktree::settings::PoolAnswer;

use super::super::super::order::{Kept, OrderDir};
use super::super::super::setup::{PoolDone, Told};
use super::orders::ON_ITS_WAY;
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
    desk_of(token('a'), state)
}

fn desk_of(token: CheckoutToken, state: &Path) -> Desk {
    let place = Place {
        checkout: state.join("widgets"),
        token,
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
        pipeline: None,
        from: None,
        branch: None,
        opens: None,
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

#[test]
fn a_run_that_a_newer_yw_wrote_down_is_neither_over_nor_at_rest_and_an_order_about_it_says_why() {
    let state = tempfile::tempdir().unwrap();
    let mut desk = desk(state.path());
    let run = RunKey::parse("r-00000000000b").unwrap();
    let head = serde_json::json!({
        "contract": 4, "run": run, "item": 42, "state": "stopped", "pipeline": "bug", "record": {},
    });
    let journal = state
        .path()
        .join("runs")
        .join(run.as_str())
        .join("run.json");
    yw_client::private_file::write(&journal, &head.to_string(), &Principal::from_env(&|_| None))
        .unwrap();

    desk.look();
    let here = desk.look();
    let stands = RunHere {
        standing: Standing::Unreadable,
        driven: false,
    };
    assert_eq!(here.runs.get(&run), Some(&stands));
    assert!(here.resting().all().is_empty());

    let id = RunOrderId(8);
    let wanted = Wanted::Resume { run };
    let kept = Kept {
        listener: token('a'),
        wanted: wanted.clone(),
    };
    let dir = OrderDir::of(&state.path().join("run-orders"), id);
    dir.write(&kept).unwrap();
    desk.begin(id, &wanted);
    let Some(Word::Refused { refusal, .. }) = dir.word() else {
        panic!("{:?}", dir.word());
    };
    assert!(refusal.why.contains("needs a newer yw"), "{refusal:?}");
}

/// A pool that was changed so that there are worktrees to prepare.
fn has_worktrees_to_prepare() -> Told<PoolDone> {
    let standing = serde_json::json!({
        "says": "none",
        "defaults": {"root": null, "prefix": "worktree", "base": "main", "idle_after": "30m"},
        "digest": "a".repeat(64), "made": [], "worktrees": {"ready": 0, "preparing": false},
    });
    let done = PoolDone {
        answer: PoolAnswer::Stands(serde_json::from_value(standing).unwrap()),
        prepares: true,
    };
    done.into()
}

#[test]
fn worktrees_are_told_to_be_in_the_making_once_the_process_for_it_has_begun() {
    let state = tempfile::tempdir().unwrap();
    fs::create_dir(state.path().join("widgets")).unwrap();
    let tells = |desk: &mut Desk| {
        let told = desk.answered(has_worktrees_to_prepare());
        let PoolAnswer::Stands(standing) = told.answer else {
            panic!("{:?}", told.answer);
        };
        (standing.worktrees.unwrap().preparing, told.news.unwrap())
    };
    let (preparing, news) = tells(&mut desk(state.path()));
    assert!(!preparing, "there is no program to begin: {news}");
    assert!(news.contains("yw worktree prepare <name>"), "{news}");

    symlink("/bin/sh", state.path().join("yw")).unwrap();
    let (preparing, news) = tells(&mut desk(state.path()));
    assert!(preparing, "{news}");
}

#[test]
fn what_is_printed_of_the_worktrees_of_two_checkouts_is_kept_apart() {
    let state = tempfile::tempdir().unwrap();
    for digit in ['a', 'b'] {
        desk_of(token(digit), state.path()).answered(has_worktrees_to_prepare());
    }
    let kept = fs::read_dir(state.path().join("run-orders")).unwrap();
    assert_eq!(kept.count(), 2);
}

/// Whoever asked waits for an answer, and is asked for again until there is one.
#[tokio::test]
async fn files_that_cannot_be_listed_are_told_as_a_list_without_a_name_that_is_not_whole() {
    let state = tempfile::tempdir().unwrap();
    let mut desk = desk(state.path());
    let unlisted = serde_json::json!({"names": [], "whole": false});
    let here = desk.files_here(None).await;
    assert_eq!(serde_json::to_value(here).unwrap(), unlisted);

    let ask = GivenRunAsk {
        id: RunAskId(3),
        run: RunKey::parse("r-00000000000b").unwrap(),
        want: RunWant::Files { sought: None },
    };
    let here = desk.look();
    let (answer, _) = desk.answer(&ask, &here).await.unwrap();
    let answer = serde_json::to_value(answer).unwrap();
    assert_eq!(answer, serde_json::json!({"files": unlisted}));
}
