//! How far the code of a fork goes from run to run, and what a person agrees to.

use std::fs;

use tempfile::TempDir;
use yw_run::StartCommit;

use super::super::super::super::journal::record::{CiOutcome, Destination, RunThen};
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
        branch: Some((Some("acme/widgets".to_owned()), branch.parse().unwrap())),
        got_it_with: Vec::new(),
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

/// The consent to such code in `base`, where the work of this `run` was.
fn agreed(base: &str, run: Option<&str>) -> Option<AgreedCode> {
    Some(AgreedCode {
        base: base.to_owned(),
        run: run.map(|run| run.parse().unwrap()),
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
    let brought_by = |record: &Record, commit: &CommitSha| {
        ForkRuns::among(&[(record.clone(), None)])
            .commits()
            .contains(commit)
    };
    let by = |then: &mut PullThen| then.fork_run = Some(run.parse().unwrap());
    let below = |then: &mut PullThen| {
        by(then);
        then.in_its_base = true;
    };
    for (beginning, does, has_it) in [
        (from_a_pull(|_| {}), false, false),
        (from_a_pull(|then| then.from_fork = true), true, true),
        (from_a_pull(by), true, true),
        (from_a_pull(below), true, false),
        (from_a_run(false), false, false),
        (from_a_run(true), true, true),
    ] {
        let case = format!("{beginning:?}");
        let record = of(&begun_in_a_pull(), run, 7, Some(beginning));
        assert_eq!(record.works_with_fork_code(), does, "{case}");
        let began = record.beginning.as_ref().unwrap().commit().unwrap();
        assert_eq!(brought_by(&record, began), has_it, "{case}");
        let base = &record.place().unwrap().base;
        assert_eq!(brought_by(&record, base), does, "{case}");
    }
    // Where no journal tells of such code, it can be in what the run began from as well as in its base.
    for (left_by, has_it) in [(None, true), (Some("r-00000000000b"), false)] {
        let record = Record {
            agreed_fork_code: agreed("main", left_by),
            ..of(&begun_in_a_pull(), run, 7, Some(from_a_pull(|_| {})))
        };
        let began = record.beginning.as_ref().unwrap().commit().unwrap();
        assert_eq!(brought_by(&record, began), has_it, "{left_by:?}");
    }
    let from_its_base = of(&begun_in_a_pull(), run, 7, None);
    assert!(!from_its_base.works_with_fork_code());
    let base = from_its_base.place().unwrap().base.clone();
    assert!(!brought_by(&from_its_base, &base));
    let agreed_to = Record {
        agreed_fork_code: agreed("main", None),
        ..from_its_base
    };
    assert!(agreed_to.works_with_fork_code());
    assert!(brought_by(&agreed_to, &base));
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

/// Until a later run published the name, the remote can still have the branch with such code, whoever deleted it
/// here. Once it did, whatever another clone still has can only be told from it by looking there.
#[test]
fn a_branch_has_fork_code_when_a_run_left_it_there_until_a_later_run_published_the_name() {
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
    let unpublished = |clone: &str| Record {
        publication: None,
        ..ordinary(&gone, clone)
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
    let nowhere = |state: &TempDir| {
        let (first, began) = first_beside(state);
        let first = Record {
            destination: None,
            publication: None,
            ..first
        };
        (first, began)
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
            "a later run that published nothing",
            vec![left(&gone), (unpublished("widgets"), minute(6))],
            Some(first),
        ),
        (
            "in another clone, and published nothing",
            vec![left(&gone), (unpublished("gadgets"), minute(6))],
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
            "a later run, where nobody knows which repository the first was for",
            vec![nowhere(&gone), (ordinary(&gone, "widgets"), minute(6))],
            None,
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
        // Where nobody knows which repository it is, it can be that one.
        for repository in [Some("Acme/Widgets"), None] {
            let by = runs.on(repository, "alice/1-work").map(RunKey::as_str);
            assert_eq!(by, known, "{case}");
        }
        let elsewhere = Some("acme/gadgets");
        assert_eq!(runs.on(elsewhere, "alice/1-work"), None, "{case}");
        assert_eq!(runs.on(Some("acme/widgets"), "main"), None, "{case}");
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
    next.agreed_fork_code = agreed("alice/1-work", Some("r-00000000000a"));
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

/// They agreed to the code they were told of, and a base can get that of anybody after that.
#[test]
fn a_run_takes_from_its_base_the_code_of_no_fork_that_its_person_did_not_agree_to() {
    let runs = that_left("alice/1-work", None, "r-00000000000a");
    let takes = |base: &str, beginning: Option<&Beginning>, agreed_fork_code| {
        let run = Record {
            destination: Some(Destination::new("acme/widgets", base)),
            agreed_fork_code,
            ..of_widgets("r-00000000000c", beginning.cloned())
        };
        gets_what_is_agreed(&run, &runs)
    };
    let of_a_fork = from_a_pull(|then| then.from_fork = true);
    let [without, with_it] = [false, true].map(|has_it| {
        let mut beginning = from_a_run(has_it);
        if let Beginning::Run(then) = &mut beginning {
            then.run = "r-00000000000b".parse().unwrap();
        }
        beginning
    });
    // Whoever begins from such code agrees to that, and not to all that the base gets.
    for (beginning, covers_the_base) in [
        (None, true),
        (Some(&without), true),
        (Some(&of_a_fork), false),
        (Some(&with_it), false),
    ] {
        let refused = takes("alice/1-work", beginning, None).unwrap_err();
        assert_eq!(refused.code, OF_A_FORK, "{beginning:?}");
        assert!(refused.message.contains("r-00000000000a"), "{beginning:?}");
        takes("release/2", beginning, None).unwrap();
        let another = agreed("alice/1-work", Some("r-00000000000d"));
        let gets_another = takes("alice/1-work", beginning, another);
        assert_eq!(gets_another.is_ok(), covers_the_base, "{beginning:?}");
        let this_one = agreed("alice/1-work", Some("r-00000000000a"));
        takes("alice/1-work", beginning, this_one).unwrap();
        // Its pull request went into another base then.
        takes("alice/1-work", beginning, agreed("main", None)).unwrap_err();
    }
    takes("alice/1-work", Some(&from_a_run(true)), None).unwrap();
}

/// A run that publishes nothing can have no repository. Its base is told by the name alone then, as is the
/// branch that it leaves such code on.
#[test]
fn a_run_whose_work_goes_nowhere_gets_the_code_of_a_fork_by_its_consent_too_and_so_does_who_begins_from_it()
 {
    let first = "r-00000000000a";
    let nowhere = |record: Record, base: &str| Record {
        destination: None,
        base_here: Some(base.to_owned()),
        ..record
    };
    let left_by = |record: Record| ForkRuns::among(&[(record, None)]);
    let of_a_fork = from_a_pull(|then| then.from_fork = true);
    let with_a_repository = of_widgets(first, Some(of_a_fork));
    let without = nowhere(with_a_repository.clone(), "main");
    for runs in [left_by(with_a_repository), left_by(without.clone())] {
        let base = BaseBranch {
            repository: None,
            name: "alice/1-work".to_owned(),
        };
        let begins = |is_agreed| agreed_beside(&base, &runs, None, is_agreed, ItemId(42));
        assert_eq!(begins(false).unwrap_err().code, OF_A_FORK);
        let written = begins(true).unwrap();
        assert_eq!(written, agreed("alice/1-work", Some(first)));

        let next = |base, agreed_fork_code| Record {
            agreed_fork_code,
            ..nowhere(of_widgets("r-00000000000c", None), base)
        };
        let refused = gets_what_is_agreed(&next("alice/1-work", None), &runs);
        assert_eq!(refused.unwrap_err().code, OF_A_FORK);
        gets_what_is_agreed(&next("alice/1-work", written), &runs).unwrap();
        gets_what_is_agreed(&next("main", None), &runs).unwrap();
    }
    let runs = left_by(without);
    let by = runs.on(Some("acme/widgets"), "alice/1-work");
    assert_eq!(by.map(RunKey::as_str), Some(first));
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
        agreed_to(&beginning, true, ItemId(42)).unwrap();
    }
    // Whoever sees a pull request of a fork in the browser agrees to that alone.
    let seen = from_a_pull(|then| {
        by(then);
        then.from_fork = true;
        then.asked.agreed.fork_code = true;
    });
    agreed_to(&seen, false, ItemId(42)).unwrap_err();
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
        let base = BaseBranch {
            repository: Some("acme/widgets".to_owned()),
            name: base.to_owned(),
        };
        agreed_beside(&base, &runs, beginning, is_agreed, ItemId(42))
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
        for (base, run) in [("alice/1-work", Some(first)), ("release/2", None)] {
            let written = towards(base, beginning, true).unwrap();
            assert_eq!(written, agreed(base, run), "{options}");
        }
        let unasked = towards("release/2", beginning, false).unwrap();
        assert_eq!(unasked, None, "{options}");
    }
    let with_it = from_a_run(true);
    let of_a_fork = from_a_pull(|then| {
        then.from_fork = true;
        then.asked.agreed.fork_code = true;
    });
    for (base, beginning) in [
        ("release/2", &with_it),
        ("alice/1-work", &with_it),
        ("release/2", &of_a_fork),
    ] {
        assert_eq!(towards(base, Some(beginning), true).unwrap(), None);
    }
    // What the base has beside the code of that fork is agreed to by the same command, and not in the browser.
    let refused = towards("alice/1-work", Some(&of_a_fork), false).unwrap_err();
    let command = "yw run 42 --pull 7 --run-fork-code";
    assert!(refused.message.contains(command), "{}", refused.message);
    let written = towards("alice/1-work", Some(&of_a_fork), true).unwrap();
    assert_eq!(written, agreed("alice/1-work", Some(first)));
}

#[test]
fn a_person_is_told_whose_code_their_consent_covers_beside_what_they_named() {
    let told = |beginning: Option<Beginning>, agreed_fork_code| {
        told_of_consent(&Record {
            agreed_fork_code,
            ..of_widgets("r-00000000000c", beginning)
        })
    };
    let known = || agreed("release/3", Some("r-00000000000a"));
    for (beginning, later) in [
        (None, "and such code that"),
        (Some(from_a_run(true)), "and no such code that"),
    ] {
        let said = told(beginning, known()).unwrap();
        for part in ["release/3", "r-00000000000a", later] {
            assert!(said.contains(part), "{part}: {said}");
        }
    }
    let unknown = told(None, agreed("release/3", None)).unwrap();
    assert!(unknown.contains("knows of no code"), "{unknown}");
    assert_eq!(told(Some(from_a_run(true)), None), None);
}
