use std::fs;
use std::io::{self, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::time::{Duration, SystemTime};

use yw_domain::ids::RunOrderId;

use super::super::journal::record::{Beginning, CiOutcome, Record};
use super::super::sample::{asked_for_in_a_pull, published, record};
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

/// A run that is written by a contract no yw here knows.
fn newer(run: &str, item: u64) -> NewerRun {
    NewerRun {
        contract: 99,
        run: key(run),
        item: ItemId(item),
        state: "stopped".to_owned(),
        pipeline: "bug".to_owned(),
        pull: None,
    }
}

#[test]
fn a_run_begins_beside_no_run_of_its_item_or_key_that_a_newer_yw_wrote_down() {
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

/// Two would push to one branch. Of a run that names no pull request nobody here can say where it is.
#[test]
fn a_run_goes_on_in_no_pull_request_of_a_run_that_a_newer_yw_wrote_down_and_hears_of_one_that_names_none()
 {
    let there = "acme/widgets#7".parse().unwrap();
    let at = |pull: Option<&str>| NewerRun {
        pull: pull.map(|pull| pull.parse().unwrap()),
        ..newer("r-00000000000a", 43)
    };
    let refused = may_go_on_beside(&there, &[at(Some("acme/widgets#7"))]).unwrap_err();
    assert_eq!(refused.code, "newer_yw_needed");
    let elsewhere = [at(Some("acme/widgets#8"))];
    assert_eq!(may_go_on_beside(&there, &elsewhere), Ok(None));
    let told = may_go_on_beside(&there, &[at(None)]).unwrap().unwrap();
    for part in ["r-00000000000a", "#43", "acme/widgets#7"] {
        assert!(told.contains(part), "{part}: {told}");
    }
}

#[test]
fn a_run_goes_on_in_no_pull_request_that_one_which_is_not_over_is_in_whatever_its_item_is() {
    use yw_domain::run::start_point::PullWay;
    use yw_run::{Spent, Step};
    let there = "acme/widgets#7".parse().unwrap();
    let begins = |way| {
        let Beginning::Pull(mut then) = asked_for_in_a_pull() else {
            panic!("it begins from a pull request");
        };
        then.asked.way = way;
        Record {
            beginning: Some(Beginning::Pull(then)),
            ..record(Vec::new(), true)
        }
    };
    let waits = || published(CiOutcome::Accepted, false);
    let mut merged = waits();
    let ended = merged.progress.run.after(Step::Merged, Spent::default());
    merged.progress.run = ended.unwrap();
    for (run, pull, code) in [
        (waits(), &there, Some("run_waits_there")),
        (waits(), &"acme/widgets#8".parse().unwrap(), None),
        (begins(PullWay::GoOn), &there, Some("run_at_work")),
        (begins(PullWay::Beside), &there, None),
        (merged, &there, None),
    ] {
        let refused = may_go_on_in(pull, [run]).err();
        let refused = refused.map(|failure| (failure.code, failure.message));
        assert_eq!(refused.as_ref().map(|(code, _)| code.as_str()), code);
        for part in ["r-0123456789ab", "#1 ", "acme/widgets#7"] {
            let is_said = |(_, why): &(String, String)| why.contains(part);
            assert!(refused.as_ref().is_none_or(is_said), "{part}: {refused:?}");
        }
    }

    let mut spent = waits();
    let limit = spent.progress.run.limits().time();
    spent.progress.run.record_stage_spent(Spent::time(limit));
    let why = may_go_on_in(&there, [spent]).unwrap_err().message;
    assert!(why.contains("its time was up"), "{why}");
    assert!(why.contains("--from r-0123456789ab"), "{why}");
    assert!(!why.contains("go on instead"), "{why}");
}
