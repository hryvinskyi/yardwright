//! Time that ends before an answer has begun.

use std::cell::Cell;

use yw_code_model::answer::{Answer, Continuation, Exploration, Found, Impact};
use yw_code_model::gaps::StopReason;

use super::programs::{begins, program, wide};
use super::support::Ends;
use crate::{Delta, Engine, Likely, Question, impact};

/// Asks with ever more time until an answer begins, and gives what is told with the most time that
/// is too little. What was begun has to go on part by part with no more time than that.
fn told_too_early<T>(ask: impl Fn(&Ends, Option<&Continuation>) -> Answer<T>) -> Answer<T> {
    let begins = begins(|budget| ask(budget, None));
    assert!(begins > 0, "an answer begins without any time");
    let ends = |time: u32| Ends(Cell::new(time));
    let first = ask(&ends(begins), None);
    let second = ask(&ends(begins), first.more.as_ref());
    assert!(second.more.is_some() && second.more != first.more);

    let early = ask(&ends(begins - 1), None);
    assert_eq!(early.stopped(), Some(StopReason::Time));
    assert_eq!(early.found(), Found::Incomplete);
    assert!(early.more.is_none() && early.gaps().is_empty());
    early
}

#[test]
fn time_that_ends_while_roots_are_looked_for_leaves_nothing_to_go_on_with() {
    let graph = program(&[("a", "fn one\nfn two { one }\nfn three { two }")]);
    let question = Question::parse("`one` words around `two`").unwrap();
    let early = told_too_early(|budget, more| {
        let engine = Engine::new(&graph.reader, budget);
        engine
            .explore(&question, Likely::Own, &wide(), more)
            .unwrap()
    });
    assert_eq!(early.result, Exploration::default());
}

#[test]
fn time_that_ends_while_two_states_are_compared_leaves_nothing_to_go_on_with() {
    let of = |body: &str| {
        let mail = format!("fn one {{ {body} }}\nfn two {{ one }}\nfn old{body}");
        program(&[("a", &mail)])
    };
    let (before, after) = (of("1"), of("2"));
    let delta = Delta::between(&before.reader, &after.reader).unwrap();
    let early = told_too_early(|budget, more| {
        let before = Engine::new(&before.reader, budget);
        let after = Engine::new(&after.reader, budget);
        impact(&before, &after, &delta, &wide(), more).unwrap()
    });
    let Impact {
        changes, consumers, ..
    } = early.result;
    assert!(changes.is_empty() && consumers.is_empty());
}

/// What is done without a look at the graph takes time as well.
#[test]
fn time_is_looked_at_for_each_definition_that_is_compared() {
    let of = |count: u32, body: &str| {
        let one = |number: u32| format!("fn f{number} {{ {body} }}\n");
        let text: String = (0..count).map(one).collect();
        program(&[("a", &text)])
    };
    let begins = |count: u32| {
        let (before, after) = (of(count, "1"), of(count, "2"));
        let delta = Delta::between(&before.reader, &after.reader).unwrap();
        begins(|budget| {
            let before = Engine::new(&before.reader, budget);
            let after = Engine::new(&after.reader, budget);
            impact(&before, &after, &delta, &wide(), None).unwrap()
        })
    };
    // They are gone through again for each thing that two of them can have in common.
    assert!(begins(40) >= begins(20) + 100);
}
