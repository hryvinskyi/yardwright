//! How far the code of a fork goes from run to run, and what a person agrees to.

use yw_run::StartCommit;

use super::super::super::super::journal::record::{CiOutcome, RunThen};
use super::super::super::super::sample::{asked_for_in_a_pull, begun_in_a_pull, published};
use super::*;

/// What is known where the run `run` published such code in `pull`.
pub(in super::super) fn that_published(pull: &str, run: &str) -> ForkRuns {
    ForkRuns(vec![(pull.parse().unwrap(), run.parse().unwrap())])
}

fn from_a_pull(change: impl FnOnce(&mut PullThen)) -> Beginning {
    let Beginning::Pull(mut then) = asked_for_in_a_pull() else {
        panic!("it begins from a pull request");
    };
    change(&mut then);
    Beginning::Pull(then)
}

fn from_a_run(fork_code: bool) -> Beginning {
    Beginning::Run(RunThen {
        run: "r-00000000000a".parse().unwrap(),
        from: Some(StartCommit::OnlyHere {
            commit: "aaaaaaa".parse().unwrap(),
            shown: None,
        }),
        fork_code,
    })
}

/// The `record` as that of the run `run` with this `beginning`, whose pull request is the one with `number`.
fn of(record: &Record, run: &str, number: u32, beginning: Option<Beginning>) -> Record {
    let written = serde_json::to_string(record).unwrap();
    let written = written.replace("r-0123456789ab", run);
    let written = written.replace("acme/widgets#7", &format!("acme/widgets#{number}"));
    Record {
        beginning,
        ..serde_json::from_str(&written).unwrap()
    }
}

#[test]
fn a_run_works_with_fork_code_when_it_begins_from_a_fork_or_from_a_run_that_worked_with_it() {
    let run = "r-00000000000a";
    for (beginning, does) in [
        (from_a_pull(|_| {}), false),
        (from_a_pull(|then| then.from_fork = true), true),
        (
            from_a_pull(|then| then.fork_run = Some(run.parse().unwrap())),
            true,
        ),
        (from_a_run(false), false),
        (from_a_run(true), true),
    ] {
        let case = format!("{beginning:?}");
        let record = of(&begun_in_a_pull(), run, 7, Some(beginning));
        assert_eq!(record.works_with_fork_code(), does, "{case}");
    }
    let from_its_base = of(&begun_in_a_pull(), run, 7, None);
    assert!(!from_its_base.works_with_fork_code());
}

#[test]
fn a_pull_request_has_fork_code_when_a_run_that_worked_with_it_published_there_and_so_on_without_end()
 {
    let shown = published(CiOutcome::Accepted, false);
    let of_the_fork = |then: &mut PullThen| then.from_fork = true;
    let mut known = vec![
        of(&shown, "r-00000000000a", 8, Some(from_a_pull(of_the_fork))),
        of(&shown, "r-00000000000b", 9, None),
        // It began there and showed nothing, so what is there is what was there before it.
        of(
            &begun_in_a_pull(),
            "r-00000000000c",
            10,
            Some(from_a_pull(of_the_fork)),
        ),
    ];
    let published_by = |known: &[Record], number: u32| {
        let pull = format!("acme/widgets#{number}").parse().unwrap();
        let runs = ForkRuns::among(known.iter().cloned());
        runs.that_published(&pull).cloned()
    };
    for number in [9, 10, 11] {
        assert_eq!(published_by(&known, number), None, "{number}");
    }
    for number in 8..=9 {
        let by = published_by(&known, number);
        assert!(by.is_some(), "{number}");
        let next = format!("r-0000000000{number:02}");
        let begins = from_a_pull(|then| then.fork_run = by);
        known.retain(|record| record.progress.run.published().unwrap().number() != 9);
        known.push(of(&shown, &next, number + 1, Some(begins)));
    }
    assert_eq!(published_by(&known, 10).unwrap().as_str(), "r-000000000009");
}

/// The command does what was asked for before, with the consent beside it.
#[test]
fn a_run_begins_from_work_with_fork_code_only_once_its_person_agreed_to_that_for_this_run() {
    let by = |then: &mut PullThen| then.fork_run = Some("r-00000000000a".parse().unwrap());
    let beside = |then: &mut PullThen| {
        by(then);
        then.asked.way = PullWay::Beside;
    };
    let in_theirs = |then: &mut PullThen| {
        by(then);
        then.asked.agreed.their_branch = true;
    };
    for (beginning, options) in [
        (from_a_run(true), "--from r-00000000000a"),
        (from_a_pull(by), "--pull 7"),
        (from_a_pull(beside), "--pull 7 --beside"),
        (from_a_pull(in_theirs), "--pull 7 --push-to-their-branch"),
    ] {
        let refused = agreed_to(&beginning, false, ItemId(42)).unwrap_err();
        assert_eq!(refused.code, OF_A_FORK);
        let command = format!("yw run 42 {options} --run-fork-code");
        for says in ["r-00000000000a", "the code of a fork", &command] {
            assert!(refused.message.contains(says), "{}", refused.message);
        }
        let agreed = match beginning {
            Beginning::Run(_) => agreed_to(&beginning, true, ItemId(42)),
            Beginning::Pull(mut then) => {
                then.asked.agreed.fork_code = true;
                agreed_to(&Beginning::Pull(then), false, ItemId(42))
            }
        };
        agreed.unwrap();
    }
    for ordinary in [from_a_run(false), from_a_pull(|_| {})] {
        agreed_to(&ordinary, false, ItemId(42)).unwrap();
    }
}
