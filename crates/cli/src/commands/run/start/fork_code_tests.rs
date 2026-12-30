//! How far the code of a fork goes from run to run, and what a person agrees to.

use yw_run::StartCommit;

use super::super::super::super::journal::record::{CiOutcome, RunThen};
use super::super::super::super::sample::{asked_for_in_a_pull, begun_in_a_pull, clones, published};
use super::super::from_pull::tests::named;
use super::*;

/// What is known where the run `run` left such code on this `branch`, and published it in `pull`.
pub(in super::super) fn that_left(branch: &str, pull: Option<&str>, run: &str) -> ForkRuns {
    ForkRuns(vec![ForkRun {
        run: run.parse().unwrap(),
        from: None,
        pull: pull.map(|pull| pull.parse().unwrap()),
        branch: Some(("acme/widgets".to_owned(), branch.parse().unwrap())),
    }])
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
    let with_it_in_there = Record {
        base_of_fork_run: Some(run.parse().unwrap()),
        ..from_its_base
    };
    assert!(with_it_in_there.works_with_fork_code());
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
        let mut pull = named("alice", false).pull_request;
        pull.reference = format!("acme/widgets#{number}").parse().unwrap();
        let known: Vec<_> = known.iter().map(|run| (run.clone(), None)).collect();
        ForkRuns::among(&known).behind(&pull).cloned()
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

/// The run `run` with this `beginning`, which works for `acme/widgets` on the branch `alice/1-work`.
fn of_widgets(run: &str, beginning: Option<Beginning>) -> Record {
    let mut record = of(&published(CiOutcome::Accepted, false), run, 8, beginning);
    record.destination = Some(Destination::new("acme/widgets", "main"));
    record
}

/// A run gets only a name that is free in its clone, so the branch with such code was gone there before the
/// later one had it.
#[test]
fn a_branch_has_fork_code_when_a_run_left_it_there_until_a_later_run_has_the_name() {
    let minute = |minute: i64| {
        let began = OffsetDateTime::UNIX_EPOCH + time::Duration::minutes(minute);
        Some(began)
    };
    let with_it = || from_a_pull(|then| then.from_fork = true);
    let mut showed_nothing = begun_in_a_pull();
    showed_nothing.beginning = Some(with_it());
    showed_nothing.destination = Some(Destination::new("acme/widgets", "main"));
    let run = "r-00000000000a";
    let state = tempfile::tempdir().unwrap();
    clones(state.path());
    let worked_in = |clone: &str, record: Record| Record {
        checkout: state.path().join(clone),
        ..record
    };
    let left = || {
        let left = worked_in("widgets", of_widgets(run, Some(with_it())));
        (left, minute(5))
    };
    let ordinary = |clone: &str, began| {
        let ordinary = worked_in(clone, of_widgets("r-00000000000b", None));
        (ordinary, began)
    };
    for (case, runs, is_known) in [
        ("alone", vec![left()], true),
        (
            "a later run",
            vec![left(), ordinary("widgets", minute(6))],
            false,
        ),
        (
            "a later run in another clone",
            vec![left(), ordinary("gadgets", minute(6))],
            true,
        ),
        (
            "an earlier run",
            vec![ordinary("widgets", minute(4)), left()],
            true,
        ),
        (
            "nobody knows when",
            vec![left(), ordinary("widgets", None)],
            true,
        ),
        (
            "it left nothing there",
            vec![(showed_nothing, minute(5))],
            false,
        ),
    ] {
        let runs = ForkRuns::among(&runs);
        let by = runs.on("Acme/Widgets", "alice/1-work").map(RunKey::as_str);
        assert_eq!(by, is_known.then_some(run), "{case}");
        assert_eq!(runs.on("acme/gadgets", "alice/1-work"), None, "{case}");
        assert_eq!(runs.on("acme/widgets", "main"), None, "{case}");
    }
}

/// Its tree holds private files, and nobody was asked about the code. One that began from that work was, and so
/// was one that began from what came of it.
#[test]
fn only_a_run_that_began_from_work_with_fork_code_may_have_its_pull_request_go_where_that_is() {
    let of_a_fork = from_a_pull(|then| then.from_fork = true);
    let from = |run: &str| {
        let Beginning::Run(then) = from_a_run(true) else {
            panic!("it begins from a run");
        };
        let run = run.parse().unwrap();
        Beginning::Run(RunThen { run, ..then })
    };
    let first = of_widgets("r-00000000000a", Some(of_a_fork.clone()));
    let mut next = of_widgets("r-00000000000b", None);
    next.base_of_fork_run = Some("r-00000000000a".parse().unwrap());
    let runs = ForkRuns::among(&[(first, None), (next, None)]);
    let goes = |to: &str, beginning| {
        let run = of_widgets("r-00000000000c", beginning);
        may_go_onto(&to.parse().unwrap(), &run, &runs)
    };
    for beginning in [None, Some(of_a_fork), Some(from("r-00000000000d"))] {
        let refused = goes("alice/1-work", beginning.clone()).unwrap_err();
        assert_eq!(refused.code, OF_A_FORK, "{beginning:?}");
        let command = "yw run <ITEM> --base 'alice/1-work' --run-fork-code";
        assert!(refused.message.contains(command), "{}", refused.message);
        goes("release/2", beginning).unwrap();
    }
    for beginning in [from("r-00000000000a"), from("r-00000000000b")] {
        goes("alice/1-work", Some(beginning)).unwrap();
    }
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
