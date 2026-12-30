use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt as _;
use std::process::Command;

use yw_client::private_file::Principal;
use yw_domain::run::start_point::PullWay;
use yw_run::{PublicationPhase, Spent, Step};

use super::*;
use crate::commands::run::journal::record::tests::attempt;
use crate::commands::run::journal::record::{Beginning, BranchDeletion, CiOutcome};
use crate::commands::run::sample::{
    answered, asked_for_in_a_pull, asked_to_look, begun_in_a_pull, place, published, record,
    record_at,
};

/// The record of a run that holds a worktree of the pool.
fn with_a_lease(record: &Record) -> Record {
    let at = "2026-01-02T03:04:05Z";
    let mut written = serde_json::to_value(record).unwrap();
    written["lease"] = serde_json::json!({
        "session": 5, "path": "/home/alice/widgets-1", "checkout": "/home/alice/widgets", "item": 1,
        "purpose": "run r-0123456789ab", "machine": "0123456789abcdef0123456789abcdef",
        "pool": "0123456789abcdef0123456789abcdef", "worktree": "widgets-1",
        "taken_at": at, "recorded_at": at,
    });
    serde_json::from_value(written).unwrap()
}

/// A run whose process ended while it pushed its work.
fn pushing() -> Record {
    let mut run = record(Vec::new(), true);
    run.publication = Some(attempt("Bills were a cent off.", PublicationPhase::Push));
    run
}

/// A run whose pull request its person has, on every claim of the run.
fn given_to_its_person() -> Record {
    let mut run = published(CiOutcome::Accepted, false);
    run.acknowledged.insert(run.item());
    run
}

/// A run that waits for what the forge's checks say.
fn waits_for_checks() -> Record {
    let mut record = given_to_its_person();
    let run = &record.progress.run;
    record.progress.run = run.after(Step::AwaitsCi, Spent::default()).unwrap();
    record
}

#[test]
fn only_a_run_that_is_over_and_holds_nothing_has_work_to_delete_and_the_others_say_how_they_end() {
    let over = record(vec![Step::Stopped], true);
    let stop = "yw run stop r-0123456789ab";
    let resume = "yw run resume r-0123456789ab";
    let settle = "merge or close acme/widgets#7 and use yw run status.";
    let not_over = |ways: &[&'static str]| Some(("run_not_over", ways.to_vec()));
    for (run, refused) in [
        (record(Vec::new(), true), not_over(&[stop])),
        (pushing(), not_over(&[resume])),
        (
            given_to_its_person(),
            not_over(&["Merge or close acme/widgets#7, then use yw run status."]),
        ),
        // The claim does not know its pull request yet.
        (
            published(CiOutcome::Accepted, false),
            not_over(&[resume, settle]),
        ),
        (waits_for_checks(), not_over(&[stop, settle])),
        (
            asked_to_look(given_to_its_person(), Vec::new()),
            not_over(&[stop, settle]),
        ),
        (answered(false), not_over(&[resume])),
        (
            with_a_lease(&over),
            Some(("run_holds_worktree", vec![resume])),
        ),
        (answered(true), None),
        (over, None),
    ] {
        let state = run.progress.run.state().clone();
        let failure = is_left(&run).err();
        let code = failure.as_ref().map(|failure| failure.code.as_ref());
        let (expected, ways) = refused.unzip();
        assert_eq!(code, expected, "{state:?}");
        let said = failure.map(|failure| failure.message).unwrap_or_default();
        let ways = ways.unwrap_or_default();
        for way in [stop, resume, settle] {
            assert_eq!(said.contains(way), ways.contains(&way), "{way}: {said}");
        }
        assert!(
            ways.iter().all(|way| said.contains(way)),
            "{ways:?}: {said}"
        );
    }
}

/// The run was asked to go on in the pull request, or to begin beside it.
fn asked_for(way: PullWay) -> Record {
    let mut run = record(vec![Step::Stopped], true);
    let mut asked = asked_for_in_a_pull();
    if let Beginning::Pull(then) = &mut asked {
        then.asked.way = way;
    }
    run.beginning = Some(asked);
    run
}

#[test]
fn a_run_that_went_on_in_a_pull_request_leaves_its_branch_and_asks_after_that_pull_request() {
    let at = CommitSha::parse(&"b".repeat(40)).unwrap();
    let own = record(vec![Step::Stopped], true);
    let mut in_it = begun_in_a_pull();
    in_it.beginning = Some(asked_for_in_a_pull());
    for (run, is_its_own, asks) in [
        (own, true, false),
        (published(CiOutcome::Accepted, false), true, true),
        (asked_for(PullWay::Beside), true, false),
        (asked_for(PullWay::GoOn), false, true),
        (in_it, false, true),
    ] {
        let began = &run.beginning;
        assert_eq!(own_branch(&run, &at).is_some(), is_its_own, "{began:?}");
        let pulls: Vec<_> = pulls_of(&run).iter().map(ToString::to_string).collect();
        let asked: &[&str] = if asks { &["acme/widgets#7"] } else { &[] };
        assert_eq!(pulls, asked, "{began:?}");
    }
}

#[test]
fn a_branch_whose_deletion_was_written_down_is_the_runs_only_where_it_was_about_to_go() {
    let [then, since] = ["b", "c"].map(|digit| CommitSha::parse(&digit.repeat(40)).unwrap());
    let begun = || Some(BranchDeletion::Begun { at: then.clone() });
    for (deletion, at, is_its_own) in [
        (None, &since, true),
        (begun(), &then, true),
        (begun(), &since, false),
        (Some(BranchDeletion::Done), &then, false),
    ] {
        let mut run = record(vec![Step::Stopped], true);
        run.branch_deletion = deletion;
        let own = own_branch(&run, at);
        assert_eq!(
            own.is_some(),
            is_its_own,
            "{:?} {at:?}",
            run.branch_deletion
        );
    }
}

fn git(checkout: &Path, arguments: &[&str]) {
    let mut git = Command::new("git");
    let done = git.arg("-C").arg(checkout).args(arguments).status();
    assert!(done.unwrap().success(), "{arguments:?}");
}

/// A process can end between the two, and a later run can have the name then.
#[test]
fn the_commit_a_branch_goes_with_is_written_down_before_it_goes_and_not_of_one_that_stays() {
    let dir = tempfile::tempdir().unwrap();
    let checkout = dir.path().join("widgets");
    fs::create_dir(&checkout).unwrap();
    let commit = ["commit", "-q", "--allow-empty", "-m", "More"];
    for arguments in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "Alice"],
        &["config", "user.email", "alice@example.com"],
        &["config", "commit.gpgsign", "false"],
        &commit,
        &["checkout", "-q", "-b", "alice/1-work"],
        &commit,
        &["checkout", "-q", "main"],
    ] {
        git(&checkout, arguments);
    }
    let checkout_name = checkout.to_str().unwrap();
    let mut run = record_at(place(), checkout_name, vec![Step::Stopped], true);
    let key = run.progress.run.key().clone();
    let journal = Journal::of(dir.path(), &key, Principal::from_env(&|_| None));
    journal.write(&run).unwrap();
    let written = || journal.read().ok().unwrap().branch_deletion;
    let branch = place().branch;
    let stands = || branch_at(&checkout, &branch).unwrap();
    let tip = stands().unwrap();
    let trees = run_trees(&run);

    let stays = branch_goes(&trees, &journal, &mut run, &branch, None).unwrap();
    assert!(matches!(stays, LetGo::Stays(_)), "{stays:?}");
    assert_eq!((written(), stands()), (None, Some(tip.clone())));

    let may =
        |mode| fs::set_permissions(dir.path().join(key.as_str()), Permissions::from_mode(mode));
    may(0o500).unwrap();
    let unwritten = branch_goes(&trees, &journal, &mut run, &branch, Some(&tip));
    may(0o700).unwrap();
    assert!(unwritten.is_err(), "{unwritten:?}");
    assert_eq!(stands(), Some(tip.clone()));

    let gone = branch_goes(&trees, &journal, &mut run, &branch, Some(&tip)).unwrap();
    assert_eq!((gone, stands()), (LetGo::Gone, None));
    assert_eq!(written(), Some(BranchDeletion::Begun { at: tip }));
}
