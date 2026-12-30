//! An answer in parts, and one text for one question.

use std::cell::Cell;
use std::collections::BTreeSet;

use yw_code_model::answer::{
    Answer, Continuation, ContinuationRefused, Exploration, Found, Impact, PathBetween,
};
use yw_code_model::digest::Digest;
use yw_code_model::fakes::MemoryGraph;
use yw_code_model::gaps::StopReason;
use yw_code_model::reader::GraphReader;

use super::programs::{begins, limits, program, wide};
use super::renumbered::Renumbered;
use super::support::{Endless, Ends, Graph};
use crate::{Delta, Engine, EngineError, Likely, Limits, Question, impact};

/// Calls both ways over three files, a circle, contracts, tests, and names of which nothing is known.
///
/// One of the names is passed on by another file until the change takes that out.
fn world(changed: &str) -> Graph {
    let lib = if changed == "1" {
        "pass lookup = mail::lookup"
    } else {
        ""
    };
    let mail = format!(
        "
        trait Transport
          fn send
        end
        type Client
        end
        block Client : Transport
          fn send {{ connect .retry }}
        end
        fn connect {{ {changed} lookup shop::order }}
        fn lookup {{ connect }}
        "
    );
    program(&[
        ("mail", &mail),
        ("lib", lib),
        ("through", "fn finds { lib::lookup }\nfn asks { finds }"),
        (
            "shop",
            "
            fn order { mail::Transport.send ~mail::connect .send }
            fn cancel { order mail::connect }
            fn refund { cancel order .connect }
            top order !connect
            ",
        ),
        (
            "tests",
            "
            test type Mock
            end
            test block Mock : mail::Transport
              test fn send
            end
            test fn orders { shop::order }
            test fn refunds { shop::refund mail::lookup }
            test fn sends { mail::Transport.send }
            ",
        ),
    ])
}

const ASKED: &str = "`refund` Transport::send `connect`";

/// Everything that parts of an answer told, each thing once, and how often a link was told.
#[derive(Debug, Default, PartialEq)]
struct Told {
    things: BTreeSet<String>,
    links: usize,
}

impl Told {
    fn add<T: serde::Serialize>(&mut self, kind: &str, things: &[T]) {
        for thing in things {
            let text = serde_json::to_string(thing).unwrap();
            self.things.insert(format!("{kind} {text}"));
        }
    }

    fn explored(parts: &[Answer<Exploration>]) -> Self {
        let mut told = Self::default();
        for part in parts {
            let result = &part.result;
            told.add("root", &result.roots);
            told.add("node", &result.nodes);
            told.add("link", &result.links);
            told.add("implementation", &result.implementations);
            told.add("test", &result.tests);
            told.add("gap", part.gaps());
            // A search that ended early is told again when it has come to its end.
            let ended = |path: &&PathBetween| path.found != Found::Incomplete;
            let paths: Vec<&PathBetween> = result.paths.iter().filter(ended).collect();
            told.add("path", &paths);
            told.links += result.links.len();
        }
        told
    }

    fn reached(parts: &[Answer<Impact>]) -> Self {
        let mut told = Self::default();
        for part in parts {
            let result = &part.result;
            told.add("change", &result.changes);
            told.add("node", &result.nodes);
            told.add("link", &result.consumers);
            told.add("implementation", &result.implementations);
            told.add("test", &result.tests);
            told.add("gap", part.gaps());
            told.links += result.consumers.len();
        }
        told
    }
}

/// Asks for one part after another, each with the time that its number gives it once it has begun.
fn in_parts<T>(
    time: impl Fn(u32) -> u32,
    ask: impl Fn(&Ends, Option<&Continuation>) -> Answer<T>,
) -> Vec<Answer<T>> {
    let mut parts: Vec<Answer<T>> = Vec::new();
    let begins = begins(|budget| ask(budget, None));
    loop {
        let time = time(u32::try_from(parts.len()).unwrap());
        let budget = Ends(Cell::new(begins + time));
        let part = ask(&budget, parts.last().and_then(|part| part.more.as_ref()));
        assert_eq!(part.stopped().is_some(), part.more.is_some());
        let ends = part.more.is_none();
        parts.push(part);
        if ends {
            return parts;
        }
        assert!(parts.len() < 2_000, "the parts have no end");
    }
}

const NO_END: u32 = 1_000_000;

fn exploration_in_parts(
    graph: &MemoryGraph,
    limits: Limits,
    time: impl Fn(u32) -> u32,
) -> Vec<Answer<Exploration>> {
    let question = Question::parse(ASKED).unwrap();
    in_parts(time, |budget, more| {
        Engine::new(graph, budget)
            .explore(&question, Likely::Own, &limits, more)
            .unwrap()
    })
}

fn impact_in_parts(
    before: &MemoryGraph,
    after: &MemoryGraph,
    limits: Limits,
    time: impl Fn(u32) -> u32,
) -> Vec<Answer<Impact>> {
    let delta = Delta::between(before, after).unwrap();
    in_parts(time, |budget, more| {
        let (before, after) = (Engine::new(before, budget), Engine::new(after, budget));
        impact(&before, &after, &delta, &limits, more).unwrap()
    })
}

#[test]
fn parts_of_any_size_together_say_what_one_answer_says() {
    let (before, after) = (world("1"), world("2"));
    let whole = exploration_in_parts(&before.reader, wide(), |_| NO_END);
    assert_eq!(whole.len(), 1);
    let whole = Told::explored(&whole);
    let changed = impact_in_parts(&before.reader, &after.reader, wide(), |_| NO_END);
    assert_eq!(changed.len(), 1);
    let changed = Told::reached(&changed);
    assert!(whole.links > 10 && changed.links > 5);

    let by_nodes = [1, 2, 3, 5].map(|nodes| limits(8, nodes));
    let by_bytes = [1, 4_000, 9_000].map(|bytes| Limits::new(8, 200, bytes).unwrap());
    for limits in by_nodes.into_iter().chain(by_bytes) {
        let parts = exploration_in_parts(&before.reader, limits, |_| NO_END);
        assert!(parts.len() > 1);
        assert_eq!(Told::explored(&parts), whole, "{limits:?}");
        let parts = impact_in_parts(&before.reader, &after.reader, limits, |_| NO_END);
        assert!(parts.len() > 1);
        assert_eq!(Told::reached(&parts), changed, "{limits:?}");
    }
    // Time ends each part somewhere else, in the middle of a distance and of a definition too.
    for seed in 0..40_u32 {
        let time = |part: u32| (seed * 37 + part * 53) % 97;
        let parts = exploration_in_parts(&world("1").reader, wide(), time);
        assert!(parts.len() > 1);
        assert_eq!(Told::explored(&parts), whole, "{seed}");
        let parts = impact_in_parts(&world("1").reader, &world("2").reader, wide(), time);
        assert_eq!(Told::reached(&parts), changed, "{seed}");
    }
}

#[test]
fn a_part_whose_time_ends_when_it_has_begun_still_goes_one_step_on() {
    let graph = world("1");
    let parts = exploration_in_parts(&graph.reader, wide(), |_| 0);
    let last = parts.len() - 1;
    assert!(last > 5);
    let ends = |part: &Answer<Exploration>| part.stopped() == Some(StopReason::Time);
    assert!(parts.iter().take(last).all(ends));
}

#[test]
fn a_part_whose_time_ends_before_it_begins_goes_on_where_the_one_before_it_ended() {
    let graph = world("1");
    let question = Question::parse(ASKED).unwrap();
    let ask = |budget: &Ends, more: Option<&Continuation>| {
        Engine::new(&graph.reader, budget)
            .explore(&question, Likely::Own, &limits(8, 1), more)
            .unwrap()
    };
    let first = ask(&Ends(Cell::new(NO_END)), None);
    assert!(first.more.is_some());
    let begins = begins(|budget| ask(budget, None));
    let late = ask(&Ends(Cell::new(begins - 1)), first.more.as_ref());
    assert_eq!(late.stopped(), Some(StopReason::Time));
    assert_eq!(late.result, Exploration::default());
    assert_eq!(late.more, first.more);
}

#[test]
fn one_question_over_one_snapshot_has_one_text() {
    fn asked<R: GraphReader>(reader: &R) -> String {
        let question = Question::parse(ASKED).unwrap();
        let engine = Engine::new(reader, &Endless);
        let answer = engine
            .explore(&question, Likely::Own, &wide(), None)
            .unwrap();
        let several = Question::parse("`send*`").unwrap();
        let several = engine
            .explore(&several, Likely::Own, &wide(), None)
            .unwrap();
        let words = Question::parse("orders of a client").unwrap();
        let words = engine.explore(&words, Likely::Own, &wide(), None).unwrap();
        // Another store of the snapshot may be asked for the next part.
        let mut parts = Vec::new();
        for _ in 0..8 {
            let more = parts.last().and_then(|part: &Answer<_>| part.more.as_ref());
            let part = engine.explore(&question, Likely::Own, &limits(8, 1), more);
            parts.push(part.unwrap());
        }
        serde_json::to_string(&(answer, several, words, parts)).unwrap()
    }
    fn reached<R: GraphReader>(before: &R, after: &R) -> String {
        let delta = Delta::between(before, after).unwrap();
        let (before, after) = (Engine::new(before, &Endless), Engine::new(after, &Endless));
        let answer = impact(&before, &after, &delta, &wide(), None).unwrap();
        serde_json::to_string(&answer).unwrap()
    }
    let (before, after) = (world("1").reader, world("2").reader);
    let (first, change) = (asked(&before), reached(&before, &after));
    // What the first question kept changes nothing.
    assert_eq!(asked(&before), first);
    let (before, after) = (Renumbered(before), Renumbered(after));
    assert_eq!(asked(&before), first);
    assert_eq!(reached(&before, &after), change);

    // Two ways up to one contract are as short as each other.
    let ways = [
        ("a", "type One : c::Transport\nend"),
        ("b", "type Two : c::Transport\nend"),
        ("c", "trait Transport\n  fn send\nend"),
        ("d", "type Both < a::One : b::Two\n  fn send\nend"),
        ("e", "type Also : c::Transport\n  fn send\nend"),
    ];
    let question = Question::parse("Transport::send").unwrap();
    let reader = program(&ways).reader;
    let engine = Engine::new(&reader, &Endless);
    let first = engine
        .explore(&question, Likely::Own, &wide(), None)
        .unwrap();
    assert_eq!(first.result.implementations.len(), 2);
    let first_part = engine
        .explore(&question, Likely::Own, &limits(8, 1), None)
        .unwrap();
    assert_eq!(first_part.result.implementations.len(), 1);
    let turned = Renumbered(program(&ways).reader);
    let engine = Engine::new(&turned, &Endless);
    let second = engine
        .explore(&question, Likely::Own, &wide(), None)
        .unwrap();
    assert_eq!(second, first);
    // Which of the two comes in the first part is no matter of the store either.
    let second_part = engine
        .explore(&question, Likely::Own, &limits(8, 1), None)
        .unwrap();
    assert_eq!(second_part, first_part);
}

#[test]
fn an_answer_goes_on_only_for_the_same_question_code_and_rights() {
    let graph = world("1");
    let question = Question::parse(ASKED).unwrap();
    let rights = Digest::of(b"all");
    let small = limits(8, 1);
    let ask = |graph: &Graph, scope, question: &Question, limits: &Limits, more: &Continuation| {
        let engine = Engine::new(&graph.reader, &Endless).seen_by(scope);
        engine.explore(question, Likely::Own, limits, Some(more))
    };
    let first = Engine::new(&graph.reader, &Endless)
        .seen_by(rights)
        .explore(&question, Likely::Own, &small, None)
        .unwrap();
    let more = first.more.unwrap();
    assert!(ask(&graph, rights, &question, &small, &more).is_ok());
    // How much a part holds is no matter of the question.
    assert!(ask(&graph, rights, &question, &limits(8, 7), &more).is_ok());

    let other = Question::parse("`refund`").unwrap();
    let refusals = [
        (
            ask(&world("2"), rights, &question, &small, &more),
            ContinuationRefused::SnapshotChanged,
        ),
        (
            ask(&graph, Digest::of(b"less"), &question, &small, &more),
            ContinuationRefused::ScopeChanged,
        ),
        (
            ask(&graph, rights, &other, &small, &more),
            ContinuationRefused::OtherQuestion,
        ),
        // Another depth asks for another walk.
        (
            ask(&graph, rights, &question, &limits(7, 1), &more),
            ContinuationRefused::OtherQuestion,
        ),
        (
            ask(
                &graph,
                rights,
                &question,
                &small,
                &Continuation::from("cut".to_owned()),
            ),
            ContinuationRefused::Damaged,
        ),
    ];
    for (refused, reason) in refusals {
        let Err(EngineError::Continuation(refused)) = refused else {
            panic!("not refused as {reason:?}");
        };
        assert_eq!(refused, reason);
    }
}

#[test]
fn an_impact_goes_on_only_between_the_same_two_states_with_the_same_rights() {
    let (before, after) = (world("1"), world("2"));
    let delta = Delta::between(&before.reader, &after.reader).unwrap();
    let small = limits(8, 1);
    let ask = |before: &Graph, scope: &[u8], more: Option<&Continuation>| {
        let old = Engine::new(&before.reader, &Endless).seen_by(Digest::of(scope));
        impact(&old, &after.engine(), &delta, &small, more)
    };
    let first = ask(&before, b"all", None).unwrap();
    let more = first.more.as_ref();
    assert!(ask(&before, b"all", more).is_ok());
    for (refused, reason) in [
        (
            ask(&world("3"), b"all", more),
            ContinuationRefused::SnapshotChanged,
        ),
        (
            ask(&before, b"less", more),
            ContinuationRefused::ScopeChanged,
        ),
    ] {
        let Err(EngineError::Continuation(refused)) = refused else {
            panic!("not refused as {reason:?}");
        };
        assert_eq!(refused, reason);
    }
}
