//! What is said of a candidate, and which changes are found to break it. The trials are played: a rule says
//! how each set of changes ends.

use std::collections::BTreeSet;

use super::*;
use crate::change::{Change, Need, Needed, Revision};
use crate::composition::{Scenario, Step};
use crate::trial::{Ahead, Attempt, StepRan, Tree};

/// The commands of every candidate here, in their order. The first prepares, the others check.
const STEPS: [&str; 3] = ["install", "tests", "lint"];

fn name(text: &str) -> ChangeName {
    ChangeName::parse(text).unwrap()
}

/// Changes on a base, each with those that it needs, in this order.
fn candidate_of(changes: &[(&str, &[&str])], clean: bool) -> Candidate {
    let step = |name: &str| Step {
        name: name.to_owned(),
        command: format!("./{name}"),
        timeout_ms: None,
    };
    let [install, tests, lint] = STEPS.map(step);
    let scenario = Scenario::new(vec![install], vec![tests, lint], clean, BTreeSet::new()).unwrap();
    let order: Vec<Change> = changes
        .iter()
        .map(|(called, needs)| Change {
            name: name(called),
            revision: commit(),
            needs: needs
                .iter()
                .map(|one| Need {
                    of: Needed::Change(name(one)),
                    known_from: "git".to_owned(),
                })
                .collect(),
            is_in_base: false,
        })
        .collect();
    Candidate::new(commit(), &order, scenario, "staging".to_owned())
}

fn candidate(changes: &[(&str, &[&str])]) -> Candidate {
    candidate_of(changes, false)
}

/// `count` changes that need nothing, called by their numbers from 1.
fn many(count: usize) -> Candidate {
    let names: Vec<String> = (1..=count).map(|one| one.to_string()).collect();
    let changes: Vec<(&str, &[&str])> = names.iter().map(|one| (one.as_str(), &[][..])).collect();
    candidate(&changes)
}

fn commit() -> Revision {
    Revision::parse("a".repeat(40)).unwrap()
}

/// The commands ran and ended so, those that prepare and those that check.
fn ran(ends: &[(&str, StepEnd)]) -> Outcome {
    let steps = ends.iter().map(|(step, end)| StepRan {
        step: (*step).to_owned(),
        end: end.clone(),
        took_ms: 1,
        output: None,
    });
    Outcome::Ran {
        commit: commit(),
        steps: steps.collect(),
    }
}

fn failed() -> StepEnd {
    StepEnd::Failed {
        how: "exit status 1".to_owned(),
    }
}

fn passes() -> Outcome {
    ran(&STEPS.map(|step| (step, StepEnd::Passed)))
}

/// Every command passes but `step`, which ends as `end` says.
fn all_but(step: &str, end: StepEnd) -> Outcome {
    ran(&STEPS.map(|one| {
        (
            one,
            if one == step {
                end.clone()
            } else {
                StepEnd::Passed
            },
        )
    }))
}

fn tests_fail() -> Outcome {
    all_but("tests", failed())
}

/// The commands ended with the first of them.
fn install_fails() -> Outcome {
    ran(&[("install", failed())])
}

fn silent() -> Outcome {
    Outcome::NoAnswer {
        why: "the registry did not answer".to_owned(),
    }
}

fn does_not_join(change: &str) -> Outcome {
    Outcome::Conflict {
        change: name(change),
        files: vec!["src/shared.txt".to_owned()],
    }
}

/// Trials that end as a rule says, told the changes and how many trials of just them were made before.
struct Played<R> {
    rule: R,
    ran: Vec<(Vec<String>, Tree)>,
    joined: Vec<Vec<String>>,
    kept: Vec<Trial>,
    ahead: Option<Ahead>,
    /// After how many trials the time is up.
    time_for: usize,
}

impl<R: Fn(&[&str], usize) -> Outcome> Played<R> {
    fn new(rule: R) -> Self {
        Self {
            rule,
            ran: Vec::new(),
            joined: Vec::new(),
            kept: Vec::new(),
            ahead: None,
            time_for: usize::MAX,
        }
    }

    fn end(&self, changes: &[String]) -> Outcome {
        let before = self.ran.iter().filter(|(one, _)| one == changes).count();
        let changes: Vec<&str> = changes.iter().map(String::as_str).collect();
        (self.rule)(&changes, before)
    }
}

fn called(attempt: &Attempt<'_>) -> Vec<String> {
    let changes = attempt.changes.iter();
    changes.map(|one| one.name.to_string()).collect()
}

impl<R: Fn(&[&str], usize) -> Outcome> Trials for Played<R> {
    type Error = &'static str;

    fn run(&mut self, attempt: &Attempt<'_>) -> Result<Outcome, Self::Error> {
        let changes = called(attempt);
        let outcome = self.end(&changes);
        self.ran.push((changes, attempt.tree));
        Ok(outcome)
    }

    fn join(&mut self, attempt: &Attempt<'_>) -> Result<Outcome, Self::Error> {
        let changes = called(attempt);
        let outcome = self.end(&changes);
        self.joined.push(changes);
        Ok(match outcome {
            Outcome::Conflict { .. } => outcome,
            Outcome::Ran { .. } | Outcome::Joined { .. } | Outcome::NoAnswer { .. } => {
                Outcome::Joined { commit: commit() }
            }
        })
    }

    fn keep(&mut self, trial: &Trial) -> Result<(), Self::Error> {
        self.kept.push(trial.clone());
        Ok(())
    }

    fn is_time_up(&self) -> bool {
        self.ran.len() >= self.time_for
    }

    fn narrows(&mut self, ahead: &Ahead) {
        self.ahead = Some(*ahead);
    }
}

/// What a candidate comes to with more trials than it needs.
fn examined<R>(candidate: &Candidate, played: &mut Played<R>) -> Verdict
where
    R: Fn(&[&str], usize) -> Outcome,
{
    examine(candidate, played, Vec::new(), 100).unwrap().verdict
}

fn has(changes: &[&str], all_of: &[&str]) -> bool {
    all_of.iter().all(|one| changes.contains(one))
}

fn tests() -> Failure {
    Failure::Step {
        step: "tests".to_owned(),
        has_started: true,
    }
}

/// What was found, where the changes broke the candidate.
fn found(verdict: Verdict) -> Found {
    match verdict {
        Verdict::Broken { found, .. } => found,
        other => panic!("not broken by its changes: {other:?}"),
    }
}

fn names(changes: &[ChangeName]) -> Vec<&str> {
    changes.iter().map(ChangeName::as_str).collect()
}

/// The changes of every trial that ran commands, in the order in which they were made.
fn sets<R>(played: &Played<R>) -> Vec<String> {
    played.ran.iter().map(|(set, _)| set.join("+")).collect()
}

#[test]
fn a_candidate_that_every_command_passes_needs_one_trial() {
    let mut played = Played::new(|_, _| passes());
    assert_eq!(examined(&many(3), &mut played), Verdict::Passed);
    assert_eq!(sets(&played), ["1+2+3"]);
}

#[test]
fn two_changes_that_pass_alone_and_fail_together_are_named_without_a_third_that_has_no_part() {
    let candidate = candidate(&[("A", &[]), ("B", &[]), ("C", &[])]);
    let mut played = Played::new(|changes, _| {
        if has(changes, &["A", "B"]) {
            tests_fail()
        } else {
            passes()
        }
    });
    let all = examine(&candidate, &mut played, Vec::new(), 100).unwrap();
    let found = found(all.verdict);
    assert_eq!(names(&found.changes), ["A", "B"]);
    assert!(found.is_minimal());
    let passed = |changes: &[&str]| {
        let mut trials = all.trials.iter();
        trials.any(|trial| names(&trial.changes) == changes && trial.outcome == passes())
    };
    assert!(passed(&["A"]) && passed(&["B"]));
    assert_eq!(all.trials, played.kept);
}

#[test]
fn the_changes_are_found_wherever_they_stand_and_within_the_trials_told_ahead() {
    for count in [1, 2, 3, 10, 30] {
        let candidate = many(count);
        for first in 1..=count {
            for second in first..=count {
                let guilty = [first.to_string(), second.to_string()];
                let guilty = guilty.each_ref().map(String::as_str);
                let mut played = Played::new(|changes, _| {
                    if has(changes, &guilty) {
                        tests_fail()
                    } else {
                        passes()
                    }
                });
                let found = found(examined(&candidate, &mut played));
                assert!(found.is_minimal());
                let ahead = played.ahead.unwrap();
                // The whole twice and the base came before that was told.
                let made = u32::try_from(played.ran.len() - 3).unwrap();
                if first == second {
                    assert_eq!(names(&found.changes), guilty[..1]);
                    assert!(made <= ahead.for_one, "{guilty:?} of {count}: {made}");
                } else {
                    assert_eq!(names(&found.changes), guilty);
                    assert!(made <= ahead.for_two, "{guilty:?} of {count}: {made}");
                }
            }
        }
    }
}

#[test]
fn three_changes_among_thirty_are_found_within_the_usual_number_of_trials() {
    for guilty in [
        ["1", "2", "3"],
        ["9", "17", "30"],
        ["28", "29", "30"],
        ["1", "15", "30"],
    ] {
        let mut played = Played::new(|changes, _| {
            if has(changes, &guilty) {
                tests_fail()
            } else {
                passes()
            }
        });
        let found = found(examined(&many(30), &mut played));
        assert_eq!(names(&found.changes), guilty);
        assert!(found.is_minimal());
        assert!(played.ran.len() <= 25, "{guilty:?}: {}", played.ran.len());
    }
}

#[test]
fn no_change_is_ever_tried_without_what_it_needs() {
    let candidate = candidate(&[
        ("A", &[]),
        ("B", &[]),
        ("C", &["B"]),
        ("D", &["C"]),
        ("E", &[]),
    ]);
    let mut played = Played::new(|changes, _| {
        if has(changes, &["D"]) {
            tests_fail()
        } else {
            passes()
        }
    });
    let found = found(examined(&candidate, &mut played));
    assert_eq!(names(&found.changes), ["B", "C", "D"]);
    assert_eq!(names(&found.needed), ["B", "C"]);
    assert!(found.is_minimal());
    for (set, _) in &played.ran {
        let holds = |one: &str| set.iter().any(|other| other == one);
        assert!(!holds("C") || holds("B"), "{set:?}");
        assert!(!holds("D") || holds("C"), "{set:?}");
    }
}

#[test]
fn a_failure_of_another_command_is_not_the_one_that_is_looked_for() {
    let candidate = candidate(&[("A", &[]), ("B", &[])]);
    let mut played = Played::new(|changes, _| match changes {
        ["A", "B"] => ran(&[
            ("install", StepEnd::Passed),
            ("tests", failed()),
            ("lint", failed()),
        ]),
        ["A"] => all_but("lint", failed()),
        _ => passes(),
    });
    let verdict = examined(&candidate, &mut played);
    let Verdict::Broken {
        failure,
        also_failed,
        found,
    } = verdict
    else {
        panic!("{verdict:?}");
    };
    assert_eq!((failure, also_failed), (tests(), vec!["lint".to_owned()]));
    assert_eq!(names(&found.changes), ["A", "B"]);
    assert!(found.is_minimal());
}

#[test]
fn a_removal_that_shows_nothing_leaves_the_set_unproven_and_is_named_with_its_trial() {
    let candidate = candidate(&[("A", &[]), ("B", &[])]);
    // Each says nothing of the tests: they were not reached, did not start, or had no answer. Only the
    // last can say more when it is asked again.
    for (says_nothing, is_open) in [
        (install_fails(), false),
        (all_but("tests", StepEnd::NotStarted), false),
        (silent(), true),
    ] {
        let mut played = Played::new(|changes, _| match changes {
            ["A", "B"] => tests_fail(),
            ["A"] => says_nothing.clone(),
            _ => passes(),
        });
        let verdict = examined(&candidate, &mut played);
        assert_eq!(verdict.is_open(&played.kept), is_open);
        let found = found(verdict);
        assert_eq!(names(&found.changes), ["A", "B"]);
        assert!(!found.is_minimal());
        let trial = played.kept.iter().find(|one| names(&one.changes) == ["A"]);
        let removal = Removal {
            without: vec![name("B")],
            trial: Some(trial.unwrap().number),
        };
        assert_eq!((found.unproven, found.stopped), (vec![removal], None));
    }
}

#[test]
fn a_trial_without_an_answer_can_mislead_the_search_and_not_the_result() {
    let mut played = Played::new(|changes, _| {
        if changes == ["1", "2", "3"] {
            silent()
        } else if has(changes, &["3"]) {
            tests_fail()
        } else {
            passes()
        }
    });
    let verdict = examined(&many(4), &mut played);
    assert!(!verdict.is_open(&played.kept));
    let found = found(verdict);
    assert_eq!(names(&found.changes), ["3"]);
    assert!(found.is_minimal());
}

#[test]
fn trials_that_run_out_leave_the_fewest_changes_so_far_and_all_that_was_not_tried() {
    let rule = |changes: &[&str], _| {
        if has(changes, &["2", "3"]) {
            tests_fail()
        } else {
            passes()
        }
    };
    let removal = |without: &str| Removal {
        without: vec![name(without)],
        trial: None,
    };
    // After the third trial the base is known to pass; after the fifth, that 4 has no part in it.
    for (most, changes, comes_back) in [
        (3, vec!["1", "2", "3", "4"], true),
        (5, vec!["1", "2", "3"], false),
    ] {
        let mut played = Played::new(rule);
        let all = examine(&many(4), &mut played, Vec::new(), most).unwrap();
        assert!(all.verdict.is_open(&all.trials));
        let found = found(all.verdict);
        assert_eq!(
            (names(&found.changes), found.comes_back),
            (changes.clone(), comes_back)
        );
        assert_eq!(found.stopped, Some(Stopped::Trials));
        assert!(!found.is_minimal());
        // Without 3 the trial of 1 and 2 passed.
        let untried = changes.iter().filter(|one| most < 5 || **one != "3");
        assert_eq!(
            found.unproven,
            untried.map(|one| removal(one)).collect::<Vec<_>>()
        );
    }
}

#[test]
fn no_change_is_blamed_before_the_failure_came_back_and_the_base_was_tried() {
    let second_is_silent = |_: &[&str], before| if before == 1 { silent() } else { tests_fail() };
    let fails = |_: &[&str], _| tests_fail();
    for (rule, most, time_for) in [
        (fails as fn(&[&str], usize) -> Outcome, 1, usize::MAX),
        (fails, 2, usize::MAX),
        (fails, 100, 1),
        (fails, 100, 2),
        (second_is_silent, 100, 2),
    ] {
        let mut played = Played::new(rule);
        played.time_for = time_for;
        let verdict = examine(&many(3), &mut played, Vec::new(), most)
            .unwrap()
            .verdict;
        assert!(matches!(verdict, Verdict::NoAnswer { .. }), "{verdict:?}");
    }
}

#[test]
fn trials_known_from_before_are_not_made_again_but_for_those_without_an_answer() {
    let rule = |changes: &[&str], before| match changes {
        ["1", "2"] if before == 0 => silent(),
        _ if has(changes, &["2", "3"]) => tests_fail(),
        _ => passes(),
    };
    let mut stopped = Played::new(rule);
    examine(&many(4), &mut stopped, Vec::new(), 5).unwrap();
    let mut whole = Played::new(rule);
    // The registry answers by now.
    whole
        .ran
        .push((vec!["1".to_owned(), "2".to_owned()], Tree::Used));
    let all = examine(&many(4), &mut whole, stopped.kept.clone(), 100).unwrap();
    assert!(found(all.verdict).is_minimal());
    let answered = |trial: &&Trial| trial.outcome != silent();
    let known: Vec<String> = stopped
        .kept
        .iter()
        .filter(answered)
        .map(|trial| names(&trial.changes).join("+"))
        .collect();
    let made = sets(&whole).split_off(1);
    assert!(made.contains(&"1+2".to_owned()));
    assert!(
        made.iter().all(|one| !known.contains(one)),
        "{made:?} after {known:?}"
    );
    let numbers: BTreeSet<u32> = all.trials.iter().map(|trial| trial.number).collect();
    assert_eq!(numbers.len(), all.trials.len());
}

#[test]
fn an_environment_that_stopped_answering_ends_the_trials() {
    let mut played = Played::new(|changes, _| match changes.len() {
        8 => tests_fail(),
        0 => passes(),
        _ => silent(),
    });
    let found = found(examined(&many(8), &mut played));
    assert_eq!(found.stopped, Some(Stopped::NoAnswers));
    assert_eq!(played.ran.len(), 5);
}

#[test]
fn time_that_is_up_ends_the_trials_and_is_told_as_that() {
    let mut played = Played::new(|changes, _| match changes.len() {
        8 => tests_fail(),
        0 => passes(),
        _ => silent(),
    });
    played.time_for = 4;
    let found = found(examined(&many(8), &mut played));
    assert_eq!(found.stopped, Some(Stopped::Time));
    assert_eq!(played.ran.len(), 4);
}

#[test]
fn a_failure_of_the_base_is_laid_to_no_change() {
    let mut played = Played::new(|_, _| tests_fail());
    assert_eq!(
        examined(&many(3), &mut played),
        Verdict::BaseFails { failure: tests() }
    );
    assert_eq!(sets(&played), ["1+2+3", "1+2+3", ""]);
}

#[test]
fn a_program_that_is_missing_is_the_machines_fault_unless_a_change_took_it_away() {
    let missing = || all_but("tests", StepEnd::NotStarted);
    let mut nowhere = Played::new(|_, _| missing());
    let verdict = examined(&many(3), &mut nowhere);
    assert!(matches!(verdict, Verdict::NoAnswer { .. }), "{verdict:?}");
    let mut taken = Played::new(|changes, _| {
        if has(changes, &["2"]) {
            missing()
        } else {
            passes()
        }
    });
    let found = found(examined(&many(3), &mut taken));
    assert_eq!(names(&found.changes), ["2"]);
}

#[test]
fn a_program_that_is_missing_is_laid_to_no_change_where_the_base_ended_before_it_was_needed() {
    let mut played = Played::new(|changes, _| {
        if has(changes, &["2"]) {
            all_but("tests", StepEnd::NotStarted)
        } else {
            install_fails()
        }
    });
    let verdict = examined(&many(3), &mut played);
    assert!(matches!(verdict, Verdict::NoAnswer { .. }), "{verdict:?}");
    assert_eq!(sets(&played), ["1+2+3", "1+2+3", ""]);
}

#[test]
fn a_program_that_the_base_starts_is_looked_for_where_the_trials_ended() {
    // On the base the command passes, or fails after its program was started.
    for base in [passes(), tests_fail()] {
        let rule = |changes: &[&str], _| {
            if has(changes, &["2", "3"]) {
                all_but("tests", StepEnd::NotStarted)
            } else {
                base.clone()
            }
        };
        let mut stopped = Played::new(rule);
        examine(&many(4), &mut stopped, Vec::new(), 5).unwrap();
        let mut whole = Played::new(rule);
        let all = examine(&many(4), &mut whole, stopped.kept.clone(), 100).unwrap();
        assert_eq!(names(&found(all.verdict).changes), ["2", "3"], "{base:?}");
        let (known, made) = (sets(&stopped), sets(&whole));
        assert!(
            made.iter().all(|one| !known.contains(one)),
            "{made:?} after {known:?}"
        );
    }
}

#[test]
fn a_program_that_was_missing_is_looked_for_again_once_a_person_could_install_it() {
    let lacks_it = || all_but("tests", StepEnd::NotStarted);
    // The base lacked it too, or ended before that could show; it had no answer; it was not tried.
    for (base, most) in [
        (lacks_it(), 100),
        (install_fails(), 100),
        (silent(), 100),
        (lacks_it(), 2),
    ] {
        let mut without = Played::new(|changes, _| {
            if changes.is_empty() {
                base.clone()
            } else {
                lacks_it()
            }
        });
        examine(&many(2), &mut without, Vec::new(), most).unwrap();
        let mut with = Played::new(|_, _| passes());
        let all = examine(&many(2), &mut with, without.kept, 100).unwrap();
        assert_eq!(all.verdict, Verdict::Passed, "{base:?}, {most}");
    }
}

#[test]
fn a_program_that_no_trial_has_takes_none_away_that_tells_of_another_command() {
    let rule = |changes: &[&str], _| {
        let tests = if has(changes, &["2", "3"]) {
            failed()
        } else {
            StepEnd::Passed
        };
        ran(&[
            ("install", StepEnd::Passed),
            ("tests", tests),
            ("lint", StepEnd::NotStarted),
        ])
    };
    let mut stopped = Played::new(rule);
    examine(&many(4), &mut stopped, Vec::new(), 5).unwrap();
    let mut whole = Played::new(rule);
    let all = examine(&many(4), &mut whole, stopped.kept.clone(), 100).unwrap();
    assert!(found(all.verdict).is_minimal());
    let known = sets(&stopped);
    let made = sets(&whole);
    assert!(
        made.iter().all(|one| !known.contains(one)),
        "{made:?} after {known:?}"
    );
}

#[test]
fn nothing_is_known_of_a_candidate_when_a_trial_that_all_rests_on_has_no_answer() {
    // The first, the second and the base.
    for silent_at in 0..3 {
        let mut played = Played::new(|changes, before| match (changes.len(), before) {
            (3, at) if at == silent_at => silent(),
            (0, _) if silent_at == 2 => silent(),
            _ => tests_fail(),
        });
        let why = "the registry did not answer".to_owned();
        assert_eq!(examined(&many(3), &mut played), Verdict::NoAnswer { why });
        assert_eq!(played.ran.len(), silent_at + 1);
    }
}

#[test]
fn a_failure_that_does_not_come_back_is_unsteady() {
    let mut once = Played::new(|_, before| if before == 0 { tests_fail() } else { passes() });
    let unsteady = |changes: &[&str]| Verdict::Unsteady {
        failure: tests(),
        changes: changes.iter().map(|one| name(one)).collect(),
    };
    assert_eq!(examined(&many(2), &mut once), unsteady(&["1", "2"]));
    let mut found_once = Played::new(|changes, before| match changes {
        ["2"] if before > 0 => passes(),
        _ if has(changes, &["2"]) => tests_fail(),
        _ => passes(),
    });
    assert_eq!(examined(&many(3), &mut found_once), unsteady(&["2"]));
}

#[test]
fn what_decides_a_verdict_is_tried_with_nothing_left_of_other_trials() {
    let changes: [(&str, &[&str]); 3] = [("A", &[]), ("B", &[]), ("C", &[])];
    let rule = |changes: &[&str], _| {
        if has(changes, &["B"]) {
            tests_fail()
        } else {
            passes()
        }
    };
    for clean in [false, true] {
        let mut played = Played::new(rule);
        examined(&candidate_of(&changes, clean), &mut played);
        for purpose in [
            Purpose::Whole,
            Purpose::WholeAgain,
            Purpose::Base,
            Purpose::Narrowing,
            Purpose::FoundAgain,
        ] {
            let is_used = purpose == Purpose::Narrowing && !clean;
            let tree = if is_used { Tree::Used } else { Tree::Clean };
            let mut trials = played
                .kept
                .iter()
                .filter(|one| one.purpose == purpose)
                .peekable();
            assert!(trials.peek().is_some(), "{purpose:?}");
            assert!(trials.all(|one| one.tree == tree), "{purpose:?} of {clean}");
        }
    }
}

#[test]
fn a_change_that_does_not_join_is_named_with_those_it_disagrees_with_and_no_command_runs() {
    let candidate = candidate(&[
        ("A", &[]),
        ("B", &[]),
        ("C", &[]),
        ("X", &["B"]),
        ("Z", &[]),
    ]);
    let mut played = Played::new(|changes, _| {
        if has(changes, &["A", "X"]) {
            does_not_join("X")
        } else {
            passes()
        }
    });
    let verdict = examined(&candidate, &mut played);
    let Verdict::Broken { failure, found, .. } = verdict else {
        panic!("{verdict:?}");
    };
    assert_eq!(failure, Failure::Conflict { change: name("X") });
    assert_eq!(names(&found.changes), ["A", "B", "X"]);
    assert_eq!(names(&found.needed), ["B"]);
    assert!(found.is_minimal());
    assert_eq!(sets(&played), ["A+B+C+X+Z"]);
    assert!(
        played
            .joined
            .iter()
            .all(|set| set.contains(&"X".to_owned()))
    );
}

#[test]
fn a_change_that_the_base_itself_disagrees_with_stands_alone() {
    let mut played = Played::new(|changes, _| {
        if has(changes, &["2"]) {
            does_not_join("2")
        } else {
            passes()
        }
    });
    let found = found(examined(&many(3), &mut played));
    assert_eq!(names(&found.changes), ["2"]);
    assert!(found.is_minimal());
}

#[test]
fn a_person_who_stops_it_ends_it_at_once() {
    struct Stops;
    impl Trials for Stops {
        type Error = &'static str;
        fn run(&mut self, _: &Attempt<'_>) -> Result<Outcome, Self::Error> {
            Err("stopped")
        }
        fn join(&mut self, _: &Attempt<'_>) -> Result<Outcome, Self::Error> {
            Err("stopped")
        }
        fn keep(&mut self, _: &Trial) -> Result<(), Self::Error> {
            panic!("a trial that did not end is not kept")
        }
        fn is_time_up(&self) -> bool {
            false
        }
        fn narrows(&mut self, _: &Ahead) {}
    }
    assert_eq!(examine(&many(2), &mut Stops, Vec::new(), 9), Err("stopped"));
}
