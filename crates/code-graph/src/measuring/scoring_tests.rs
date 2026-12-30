use yw_code_model::names::RelativePath;
use yw_code_model::place::Place;

use super::super::examples::{Asks, Expected, Kind, Named};
use super::*;

const CALLERS: Around = Around::UsedBy(Kind::Calls);

fn named(name: &str) -> Named {
    Named::Address(format!("src/a.rs#{name}"))
}

/// A question to which these definitions belong, each with whether the code proves it.
fn example(id: &str, asks: Asks, expected: &[(&str, bool)]) -> Example {
    let expected = expected.iter().map(|(name, proven)| Expected {
        definition: named(name),
        proven: *proven,
    });
    Example {
        id: id.into(),
        query: String::new(),
        asks,
        expected: expected.collect(),
        tolerated: Vec::new(),
        why: String::new(),
    }
}

/// Definitions that an answer tells, each with whether as proven.
fn told(all: &[(&str, bool)]) -> Told {
    let all = all.iter();
    all.map(|(name, proven)| (format!("src/a.rs#{name}"), *proven))
        .collect()
}

fn names(findings: &[Finding]) -> Vec<String> {
    let findings = findings.iter();
    findings
        .map(|one| format!("{} {}", one.id, one.definition))
        .collect()
}

#[test]
fn precision_is_of_what_was_told_and_recall_of_what_belongs_to_the_answers() {
    let one = example(
        "one",
        Asks::Around(CALLERS),
        &[("a", true), ("b", true), ("c", true), ("d", true)],
    );
    let two = example("two", Asks::Around(CALLERS), &[("e", true)]);
    let scores = Scores::of([
        (
            &one,
            Reply::Around(CALLERS, told(&[("a", true), ("b", false), ("x", false)])),
        ),
        (&two, Reply::Around(CALLERS, told(&[("e", true)]))),
    ]);
    assert_eq!(
        scores.around,
        [Group {
            around: CALLERS,
            questions: 2,
            expected: 5,
            told: 4,
            right: 3,
            wrong: 1,
            missed: 2,
            precision: Some(0.75),
            recall: Some(0.6),
        }]
    );
    assert_eq!(names(&scores.wrong), ["one src/a.rs#x"]);
    assert_eq!(names(&scores.missed), ["one src/a.rs#c", "one src/a.rs#d"]);
}

#[test]
fn a_share_of_nothing_is_none_and_not_zero() {
    let unused = example("unused", Asks::Around(CALLERS), &[]);
    let shares = |told| {
        let scores = Scores::of([(&unused, Reply::Around(CALLERS, told))]);
        (scores.around[0].precision, scores.around[0].recall)
    };
    assert_eq!(shares(Told::new()), (None, None));
    assert_eq!(shares(told(&[("x", false)])), (Some(0.0), None));
}

#[test]
fn a_false_proof_is_told_apart_from_a_wrong_guess_and_from_too_sure_a_word() {
    let open = example(
        "open",
        Asks::Around(CALLERS),
        &[("a", true), ("b", false), ("c", false)],
    );
    let told = told(&[
        ("a", true),
        ("b", true),
        ("c", false),
        ("x", true),
        ("y", false),
    ]);
    let scores = Scores::of([(&open, Reply::Around(CALLERS, told))]);
    assert_eq!(names(&scores.proven_wrong), ["open src/a.rs#x"]);
    assert_eq!(names(&scores.proven_open), ["open src/a.rs#b"]);
    assert_eq!(names(&scores.wrong), ["open src/a.rs#x", "open src/a.rs#y"]);
}

#[test]
fn what_is_right_to_tell_and_right_to_leave_out_counts_nowhere() {
    let mut made = example("made", Asks::Around(CALLERS), &[("a", true)]);
    made.tolerated.push(named("x"));
    let with = [("a", true), ("x", true)];
    let [with, without] =
        [&with[..], &with[..1]].map(|all| Scores::of([(&made, Reply::Around(CALLERS, told(all)))]));
    assert_eq!(with, without);
}

#[test]
fn a_question_without_a_start_misses_all_and_one_out_of_time_misses_nothing() {
    let lost = example("lost", Asks::Around(CALLERS), &[("a", true)]);
    let slow = example("slow", Asks::Around(CALLERS), &[("b", true)]);
    let scores = Scores::of([(&lost, Reply::NoStart(CALLERS)), (&slow, Reply::OutOfTime)]);
    assert_eq!(scores.around[0].questions, 1);
    assert_eq!(names(&scores.missed), ["lost src/a.rs#a"]);
    assert_eq!(scores.without_start, ["lost"]);
    assert_eq!(scores.out_of_time, ["slow"]);
}

#[test]
fn a_type_is_right_only_when_exactly_the_expected_ones_are_told() {
    let path = RelativePath::parse("src/a.rs").unwrap();
    let place = Place { line: 1, column: 1 };
    let either = example(
        "either",
        Asks::Type(path, place),
        &[("A", true), ("B", true)],
    );
    for (all, right) in [
        (&[("A", true), ("B", true)][..], 1),
        (&[("A", true)], 0),
        (&[("A", true), ("B", true), ("C", true)], 0),
    ] {
        let scores = Scores::of([(&either, Reply::Types(told(all)))]);
        assert_eq!((scores.types.questions, scores.types.right), (1, right));
    }
}

#[test]
fn a_search_has_found_it_only_among_the_first_five() {
    let words = example("words", Asks::Search, &[("it", true)]);
    for (before, place) in [(0, Some(1)), (4, Some(5)), (5, None)] {
        let mut roots = vec!["src/a.rs#other".to_owned(); before];
        roots.push("src/a.rs#it".into());
        let scores = Scores::of([(&words, Reply::Roots(roots))]);
        assert_eq!(scores.searches.places[0].place, place);
        assert_eq!(scores.searches.found, u32::from(place.is_some()));
    }
}
