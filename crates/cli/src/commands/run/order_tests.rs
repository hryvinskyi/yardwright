use std::fs;
use std::io::{self, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::time::{Duration, SystemTime};

use yw_domain::ids::RunOrderId;

use super::*;
use crate::commands::run::journal::envelope::NewerRun;

fn key(text: &str) -> RunKey {
    RunKey::parse(text).unwrap()
}

fn wanted() -> Wanted {
    Wanted::Start {
        item: ItemId(42),
        areas: BTreeSet::from([QualifiedArea::parse("web:orders").unwrap()]),
        seen: ItemDigest::parse(&"a".repeat(64)).unwrap(),
        base: Some(BranchName::parse("release/2").unwrap()),
        profile: Some(ProfileName::parse("quick").unwrap()),
        pipeline: Some(PipelineName::parse("plan").unwrap()),
        from: None,
        branch: None,
        opens: None,
        run: key("r-0123456789ab"),
    }
}

fn kept() -> Kept {
    Kept {
        listener: CheckoutToken::parse(&"a".repeat(32)).unwrap(),
        wanted: wanted(),
    }
}

/// An order written down among others in a directory of its own.
fn order(orders: &Path) -> OrderDir {
    let dir = OrderDir::of(orders, RunOrderId(7));
    dir.write(&kept()).unwrap();
    dir
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn an_order_is_found_again_as_it_was_written_and_nobody_else_can_read_it() {
    let orders = tempfile::tempdir().unwrap();
    let dir = order(orders.path());
    dir.output().unwrap();
    dir.start().unwrap();
    dir.say(&Word::Begun).unwrap();
    let _held = dir.hold().unwrap().unwrap();

    let all = OrderDir::all(orders.path());
    let [(id, found)] = &all[..] else {
        panic!("{all:?}");
    };
    assert_eq!((*id, found.kept()), (RunOrderId(7), Some(kept())));
    let path = orders.path().join("7");
    assert_eq!(mode(&path), 0o700);
    let files: Vec<_> = fs::read_dir(&path).unwrap().flatten().collect();
    assert_eq!(files.len(), 5);
    for file in files {
        assert_eq!(mode(&file.path()), 0o600, "{:?}", file.path());
    }
}

#[test]
fn one_order_is_started_once() {
    let orders = tempfile::tempdir().unwrap();
    let dir = order(orders.path());
    assert!(!dir.is_started());
    dir.start().unwrap();
    assert!(dir.is_started());
    let again = dir.start().unwrap_err();
    assert_eq!(again.kind(), io::ErrorKind::AlreadyExists);
}

#[test]
fn only_the_first_process_of_an_order_carries_it_out() {
    let orders = tempfile::tempdir().unwrap();
    let dir = order(orders.path());
    let first = Carrying::begin(orders.path().join("7").as_path()).unwrap();
    let first = first.unwrap();
    assert!(Carrying::begin(&orders.path().join("7")).unwrap().is_none());
    first.begun();
    drop(first);
    assert!(Carrying::begin(&orders.path().join("7")).unwrap().is_none());
    assert_eq!(dir.word(), Some(Word::Begun));
}

#[test]
fn the_first_word_said_of_an_order_stands() {
    let orders = tempfile::tempdir().unwrap();
    let dir = order(orders.path());
    let carrying = Carrying::begin(&orders.path().join("7")).unwrap().unwrap();
    carrying.begun();
    carrying.refused("The agent failed.");
    assert_eq!(dir.word(), Some(Word::Begun));
}

#[test]
fn an_order_to_stop_a_run_that_is_not_stopped_yet_is_not_said_to_be_carried_out() {
    for is_stopped in [true, false] {
        let orders = tempfile::tempdir().unwrap();
        let dir = order(orders.path());
        let carrying = Carrying::begin(&orders.path().join("7")).unwrap().unwrap();
        carrying.stopped(is_stopped);
        match dir.word().unwrap() {
            Word::Begun => assert!(is_stopped),
            Word::Refused { refusal, .. } => {
                assert!(!is_stopped);
                let why = refusal.why;
                assert!(why.contains("is not stopped yet"), "{why}");
            }
        }
    }
}

#[test]
fn what_an_unexplained_end_printed_is_kept_for_a_while_and_no_longer() {
    let orders = tempfile::tempdir().unwrap();
    let dir = order(orders.path());
    writeln!(dir.output().unwrap(), "a panic").unwrap();
    dir.start().unwrap();
    dir.say(&Word::refused("It ended.")).unwrap();
    dir.keep_output();
    assert_eq!(dir.kept(), None, "it is no order any more");
    let output = orders.path().join("7/output");
    assert!(output.is_file());

    let at_work = OrderDir::of(orders.path(), RunOrderId(8));
    at_work.write(&kept()).unwrap();
    let _held = at_work.hold().unwrap().unwrap();
    let day = Duration::from_secs(24 * 60 * 60);
    clear_old(orders.path(), SystemTime::now() + day * 6);
    assert!(output.is_file());
    clear_old(orders.path(), SystemTime::now() + day * 8);
    assert!(!output.exists());
    assert!(at_work.kept().is_some(), "a process is at it");
}

#[test]
fn a_run_begins_beside_no_open_run_of_its_item_and_under_no_key_there_is() {
    use yw_run::{Limits, Run, Spent, Step};
    let limits = Limits::new(time::Duration::minutes(1), 0, None).unwrap();
    let run = |run: &str, item| Run::new(key(run), ItemId(item), limits);
    let (new, item) = (key("r-0123456789ab"), ItemId(42));
    let open = run("r-00000000000a", 42);
    let over = open.after(Step::Stopped, Spent::default()).unwrap();
    let elsewhere = run("r-00000000000b", 43);
    assert_eq!(may_begin(&[over.clone(), elsewhere], &new, item), Ok(()));
    let refused = may_begin(&[open], &new, item).unwrap_err();
    assert!(refused.message.contains("r-00000000000a"), "{refused:?}");
    let same = run("r-0123456789ab", 43).after(Step::Stopped, Spent::default());
    assert!(may_begin(&[same.unwrap()], &new, item).is_err());
}

#[test]
fn a_run_begins_beside_no_run_of_its_item_or_key_that_a_newer_yw_wrote_down() {
    let newer = |run: &str, item| NewerRun {
        contract: 2,
        run: key(run),
        item: ItemId(item),
        state: "stopped".to_owned(),
        pipeline: "bug".to_owned(),
    };
    let (new, item) = (key("r-0123456789ab"), ItemId(42));
    for (run, may) in [
        (newer("r-00000000000a", 43), true),
        (newer("r-00000000000a", 42), false),
        (newer("r-0123456789ab", 43), false),
    ] {
        let begins = may_begin_beside(&[run], &new, item);
        let code = begins.err().map(|failure| failure.code);
        assert_eq!(code.as_deref(), (!may).then_some("newer_yw_needed"));
    }
}
