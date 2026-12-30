//! How far the code of a fork goes from run to run, and what a person agrees to.

use std::fs;

use tempfile::TempDir;
use yw_run::StartCommit;

use super::super::super::super::journal::record::{CiOutcome, RunThen};
use super::super::super::super::sample::{
    asked_for_in_a_pull, begun_in_a_pull, clones, has_branch, published,
};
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
    let agreed_to = Record {
        agreed_fork_code: Some(AgreedCode { run: None }),
        ..from_its_base
    };
    assert!(agreed_to.works_with_fork_code());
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

/// A run gets only a name that is free in its clone and at the remote. So the branch with such code was gone
/// there before a later run had it, and once that one published it, whatever another clone still has can only
/// be told from it by looking there.
#[test]
fn a_branch_has_fork_code_when_a_run_left_it_there_until_a_later_run_has_the_name() {
    let minute = |minute: i64| Some(OffsetDateTime::UNIX_EPOCH + time::Duration::minutes(minute));
    let with_it = || from_a_pull(|then| then.from_fork = true);
    let (first, later) = ("r-00000000000a", "r-00000000000b");
    let [gone, stands] = [(); 2].map(|()| tempfile::tempdir().unwrap());
    for state in [&gone, &stands] {
        clones(state.path());
    }
    has_branch(&stands.path().join("widgets"), "alice/1-work");
    let removed = tempfile::tempdir().unwrap();
    clones(removed.path());
    fs::remove_dir_all(removed.path().join("widgets")).unwrap();
    let run = |state: &TempDir, clone: &str, key: &str, beginning| Record {
        checkout: state.path().join(clone),
        ..of_widgets(key, beginning)
    };
    let left = |state: &TempDir| (run(state, "widgets", first, Some(with_it())), minute(5));
    let ordinary = |state: &TempDir, clone: &str| run(state, clone, later, None);
    let unpublished = |state: &TempDir| Record {
        publication: None,
        ..ordinary(state, "gadgets")
    };
    let mut showed_nothing = begun_in_a_pull();
    showed_nothing.beginning = Some(with_it());
    showed_nothing.destination = Some(Destination::new("acme/widgets", "main"));
    let from_the_first = from_a_pull(|then| then.fork_run = Some(first.parse().unwrap()));
    let on_in_its_pull = run(&gone, "widgets", later, Some(from_the_first));
    let beside = |then: &mut PullThen| {
        then.from_fork = true;
        then.asked.way = PullWay::Beside;
    };
    let with_it_too = |clone| run(&gone, clone, later, Some(from_a_pull(beside)));
    let first_beside = |state: &TempDir| {
        let first = run(state, "widgets", first, Some(from_a_pull(beside)));
        (first, minute(5))
    };
    for (case, runs, known) in [
        ("alone", vec![left(&gone)], Some(first)),
        (
            "a later run",
            vec![left(&gone), (ordinary(&gone, "widgets"), minute(6))],
            None,
        ),
        (
            "an earlier run",
            vec![(ordinary(&gone, "widgets"), minute(4)), left(&gone)],
            Some(first),
        ),
        (
            "nobody knows when",
            vec![left(&gone), (ordinary(&gone, "widgets"), None)],
            Some(first),
        ),
        (
            "in another clone, and published nothing",
            vec![left(&gone), (unpublished(&gone), minute(6))],
            Some(first),
        ),
        (
            "in another clone, and the branch is still here",
            vec![left(&stands), (ordinary(&stands, "gadgets"), minute(6))],
            Some(first),
        ),
        (
            "in another clone, and the branch is gone here",
            vec![left(&gone), (ordinary(&gone, "gadgets"), minute(6))],
            None,
        ),
        (
            "in another clone, and this one is gone",
            vec![left(&removed), (ordinary(&removed, "gadgets"), minute(6))],
            None,
        ),
        (
            "a later run with such code",
            vec![first_beside(&gone), (with_it_too("widgets"), minute(6))],
            Some(later),
        ),
        (
            "one with such code in another clone",
            vec![(with_it_too("gadgets"), minute(6)), first_beside(&stands)],
            Some(later),
        ),
        (
            "one that went on in its pull request",
            vec![(on_in_its_pull, minute(6)), first_beside(&gone)],
            Some(first),
        ),
        (
            "it left nothing there",
            vec![(showed_nothing, minute(5))],
            None,
        ),
    ] {
        let runs = ForkRuns::among(&runs);
        let by = runs.on("Acme/Widgets", "alice/1-work").map(RunKey::as_str);
        assert_eq!(by, known, "{case}");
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
    let next = serde_json::to_string(&of_widgets("r-00000000000b", None)).unwrap();
    let next = next.replace("alice/1-work", "alice/2-work");
    let mut next: Record = serde_json::from_str(&next).unwrap();
    let run = Some("r-00000000000a".parse().unwrap());
    next.agreed_fork_code = Some(AgreedCode { run });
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
        assert!(!goes("release/2", beginning).unwrap());
    }
    for beginning in [from("r-00000000000a"), from("r-00000000000b")] {
        assert!(goes("alice/1-work", Some(beginning)).unwrap());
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

/// What the base has is told only by the journals of this machine, so the word of the person counts without them.
#[test]
fn what_a_person_agrees_to_beside_the_place_a_run_begins_from_is_written_down_with_or_without_a_known_run()
 {
    let first = "r-00000000000a";
    let runs = that_left("alice/1-work", None, first);
    let towards = |base: &str, beginning: Option<&Beginning>, is_agreed| {
        let to = Destination::new("acme/widgets", base);
        agreed_beside(&to, &runs, beginning, is_agreed, ItemId(42))
    };
    let by = |run: Option<&str>| {
        let run = run.map(|run| run.parse().unwrap());
        Some(AgreedCode { run })
    };
    let from_a_run_without = from_a_run(false);
    for (beginning, options) in [
        (None, "--base 'alice/1-work'"),
        (Some(&from_a_run_without), "--from r-00000000000a"),
    ] {
        let refused = towards("alice/1-work", beginning, false).unwrap_err();
        assert_eq!(refused.code, OF_A_FORK);
        let command = format!("yw run 42 {options} --run-fork-code");
        assert!(refused.message.contains(&command), "{}", refused.message);
        let agreed = |base| towards(base, beginning, true).unwrap();
        assert_eq!(agreed("alice/1-work"), by(Some(first)), "{options}");
        assert_eq!(agreed("release/2"), by(None), "{options}");
        let unasked = towards("release/2", beginning, false).unwrap();
        assert_eq!(unasked, None, "{options}");
    }
    let with_it = from_a_run(true);
    assert_eq!(towards("release/2", Some(&with_it), true).unwrap(), None);
}
