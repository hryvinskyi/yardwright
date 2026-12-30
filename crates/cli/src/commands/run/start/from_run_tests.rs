//! Where the work of another run is found, and when no run begins from it.

use yw_run::{HeadRepository, NamedPullRequest, PrState, Run, Spent, Step};

use super::super::super::super::journal::record::{Beginning, CiOutcome, Destination};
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
    assert_eq!(left(&shown, REPOSITORY).unwrap(), Left::Shown(&pull));

    let stopped = of_widgets(record(vec![Step::Stopped], true));
    let here = Left::Here {
        branch: &"alice/1-work".parse().unwrap(),
        base: "release/2",
    };
    assert_eq!(left(&stopped, REPOSITORY).unwrap(), here);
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
    for (record, repository, code) in [
        (at_work, REPOSITORY, AT_WORK),
        (never_had_a_branch, REPOSITORY, GONE),
        (ended, "acme/api", ELSEWHERE),
        (of_an_old_yw, REPOSITORY, ELSEWHERE),
    ] {
        let refused = left(&record, repository).unwrap_err();
        assert_eq!(refused.code, code);
        let why = refused.message;
        assert!(why.contains("r-0123456789ab"), "{why}");
    }
}

/// What its person agreed to was for that run. A pull request of it is on a branch of the repository, as
/// any other is.
#[test]
fn work_with_the_code_of_a_fork_is_begun_from_only_where_its_pull_request_shows_it() {
    let Beginning::Pull(mut then) = asked_for_in_a_pull() else {
        panic!("it begins from a pull request");
    };
    then.from_fork = true;
    let from_a_fork = |mut record: Record| {
        record.beginning = Some(Beginning::Pull(then.clone()));
        of_widgets(record)
    };
    let ended = from_a_fork(record(vec![Step::Stopped], true));
    let refused = left(&ended, REPOSITORY).unwrap_err();
    assert_eq!(refused.code, OF_A_FORK);
    assert!(
        refused.message.contains("acme/widgets#7"),
        "{}",
        refused.message
    );
    let shown = from_a_fork(published(CiOutcome::Accepted, false));
    assert!(matches!(left(&shown, REPOSITORY), Ok(Left::Shown(_))));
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
