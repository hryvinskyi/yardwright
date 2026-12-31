//! Where the work of another run is found, and when no run begins from it.

use yw_run::{HeadRepository, NamedPullRequest, PrState, Run, Spent, Step};

use super::super::super::super::journal::record::{
    Beginning, BranchDeletion, CiOutcome, Destination,
};
use super::super::super::super::sample::{asked_for_in_a_pull, published, record};
use super::super::from_pull::tests::named;
use super::*;

const REPOSITORY: &str = "acme/widgets";

fn of_widgets(mut record: Record) -> Record {
    record.destination = Some(Destination::new(REPOSITORY, "release/2"));
    record
}

#[test]
fn the_work_of_a_run_is_what_its_pull_request_shows_and_without_one_what_its_branch_holds_here() {
    let shown = of_widgets(published(CiOutcome::Accepted, false));
    let pull = "acme/widgets#7".parse().unwrap();
    assert_eq!(
        left(&shown, Some(REPOSITORY), &BranchNames::default()).unwrap(),
        Left::Shown(&pull)
    );

    let stopped = of_widgets(record(vec![Step::Stopped], true));
    let here = Left::Here(Kept {
        checkout: Path::new("widgets"),
        branch: &"alice/1-work".parse().unwrap(),
        base: "release/2",
    });
    // Nobody knows the repository of a checkout that lost its remote.
    for repository in [Some(REPOSITORY), None] {
        let left = left(&stopped, repository, &BranchNames::default());
        assert_eq!(left.unwrap(), here);
    }
}

#[test]
fn a_run_with_no_work_for_another_one_is_named_with_what_is_missing() {
    let at_work = of_widgets(record(vec![], true));
    let mut never_had_a_branch = at_work.clone();
    let run = &never_had_a_branch.progress.run;
    let stopped = Run::new(run.key().clone(), run.item(), run.limits());
    let stopped = stopped.after(Step::Stopped, Spent::default()).unwrap();
    never_had_a_branch.progress.run = stopped;
    let ended = of_widgets(record(vec![Step::Stopped], true));
    let mut of_an_old_yw = ended.clone();
    of_an_old_yw.destination = None;
    // A later run of its item can have the name of its branch.
    let mut deleted = ended.clone();
    deleted.branch_deletion = Some(BranchDeletion::Done);
    for (record, repository, code) in [
        (at_work, REPOSITORY, AT_WORK),
        (never_had_a_branch, REPOSITORY, GONE),
        (deleted, REPOSITORY, GONE),
        (ended, "acme/api", ELSEWHERE),
        (of_an_old_yw, REPOSITORY, ELSEWHERE),
    ] {
        let refused = left(&record, Some(repository), &BranchNames::default()).unwrap_err();
        assert_eq!(refused.code, code);
        let why = refused.message;
        assert!(why.contains("r-0123456789ab"), "{why}");
    }
}

/// Whether its person agrees to that code is asked where all beginnings are judged alike.
#[test]
fn a_run_that_worked_with_the_code_of_a_fork_and_showed_nothing_has_work_on_its_branch_too() {
    let Beginning::Pull(mut then) = asked_for_in_a_pull() else {
        panic!("it begins from a pull request");
    };
    then.from_fork = true;
    let mut ended = of_widgets(record(vec![Step::Stopped], true));
    ended.beginning = Some(Beginning::Pull(then));
    let left = left(&ended, Some(REPOSITORY), &BranchNames::default());
    assert!(matches!(left, Ok(Left::Here(_))), "{left:?}");
}

/// The forge is asked, as the journal may not have heard of it.
#[test]
fn a_run_is_based_on_the_branch_of_another_ones_pull_request_only_while_that_is_open() {
    let run = "r-0123456789ab".parse().unwrap();
    let open = named("alice", false);
    let branch = |named: &NamedPullRequest| branch_of(&run, &named.pull_request, named.state);
    assert_eq!(branch(&open).unwrap().as_str(), "alice/rates");

    let in_state = |state| NamedPullRequest {
        state,
        ..open.clone()
    };
    let mut elsewhere = open.clone();
    elsewhere.pull_request.head_repository = HeadRepository::Gone;
    for (named, says) in [
        (in_state(PrState::Merged), "was merged"),
        (in_state(PrState::Closed), "was closed"),
        (elsewhere, "not in this repository"),
    ] {
        let refused = branch(&named).unwrap_err();
        assert_eq!(refused.code, OVER);
        assert!(refused.message.contains(says), "{}", refused.message);
    }
}
