use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::terms::{Origin, Term, TermKind};

use super::{Narrowing, Reach, Scopes};

fn builtin(name: &str) -> Term {
    Term::new(TermKind::Builtin(name.to_owned()), None, Origin::Declared)
}

fn null() -> Term {
    Term::new(TermKind::Null, None, Origin::Declared)
}

/// The names in a type: `a|b` for one of two, `a-b` and `a&b` for what a check leaves.
fn told(term: Option<&Term>) -> String {
    let Some(term) = term else {
        return "nothing".to_owned();
    };
    match &term.kind {
        TermKind::Builtin(name) => name.clone(),
        TermKind::Null => "null".to_owned(),
        TermKind::Unknown(reason) => format!("?{reason:?}"),
        TermKind::Union(terms) => {
            let terms: Vec<String> = terms.iter().map(|term| told(Some(term))).collect();
            terms.join("|")
        }
        TermKind::Without { term, removed } => {
            format!("({}-{})", told(Some(term)), told(Some(removed)))
        }
        TermKind::Only { term, kept } => format!("({}&{})", told(Some(term)), told(Some(kept))),
        other => panic!("{other:?}"),
    }
}

/// Scopes in which `x` has the type `a`.
fn with_x() -> Scopes {
    let mut scopes = Scopes::new();
    scopes.open(Reach::Function);
    scopes.bind("x", Some(builtin("a")));
    scopes
}

#[test]
fn after_branches_a_variable_is_what_any_of_them_made_it() {
    let cases: [(&str, &[&str], &str); 7] = [
        ("each gives another value", &["b", "c"], "b|c"),
        ("one leaves it as it was", &["b", ""], "b|a"),
        ("they agree", &["b", "b"], "b"),
        ("none touches it", &["", ""], "a"),
        ("one ends early", &["b", "c!"], "b"),
        ("only one gets here and it did nothing", &["b!", ""], "a"),
        ("each gives several", &["b", "c", "b", ""], "b|c|a"),
    ];
    for (what, branches, expected) in cases {
        let mut scopes = with_x();
        scopes.fork();
        for branch in branches {
            scopes.branch();
            assert_eq!(told(scopes.get("x")), "a", "{what}: each way begins alike");
            let value = branch.trim_end_matches('!');
            if !value.is_empty() {
                scopes.assign("x", builtin(value));
            }
            if value != *branch {
                scopes.leave();
            }
        }
        scopes.join();
        assert_eq!(told(scopes.get("x")), expected, "{what}");
    }
}

#[test]
fn a_way_whose_branches_all_end_ends_itself() {
    let mut scopes = with_x();
    scopes.fork();
    scopes.branch();
    scopes.assign("x", builtin("b"));
    scopes.fork();
    scopes.branch();
    scopes.leave();
    scopes.branch();
    scopes.leave();
    scopes.join();
    scopes.branch();
    scopes.join();
    assert_eq!(told(scopes.get("x")), "a");
}

#[test]
fn a_check_narrows_its_own_branch_and_what_follows_when_the_other_one_ends() {
    for (ends, inside, after) in [(false, "(a-null)", "a"), (true, "(a-null)", "(a&null)")] {
        let mut scopes = with_x();
        scopes.fork();
        scopes.branch();
        scopes.narrow("x", Narrowing::Without(null()), None);
        assert_eq!(told(scopes.get("x")), inside);
        if ends {
            scopes.leave();
        }
        scopes.branch();
        scopes.narrow("x", Narrowing::Only(null()), None);
        scopes.join();
        assert_eq!(
            told(scopes.get("x")),
            after,
            "the checked branch ends: {ends}"
        );
    }
}

#[test]
fn a_narrowed_type_says_where_the_check_stands() {
    let mut scopes = with_x();
    let at = Span { start: 4, end: 9 };
    scopes.narrow("x", Narrowing::Only(builtin("b")), Some(at));
    assert_eq!(scopes.get("x").and_then(|term| term.at), Some(at));
}

#[test]
fn after_a_loop_a_variable_is_what_it_was_or_anything_the_body_gave_it() {
    let mut scopes = with_x();
    scopes.enter_loop();
    scopes.assign("x", builtin("b"));
    scopes.fork();
    scopes.branch();
    scopes.assign("x", builtin("c"));
    scopes.leave();
    scopes.join();
    scopes.assign("x", builtin("d"));
    scopes.leave_loop();
    assert_eq!(told(scopes.get("x")), "a|b|c|d");
}

#[test]
fn a_variable_without_a_value_adds_nothing_where_ways_meet() {
    let mut scopes = Scopes::new();
    scopes.open(Reach::Function);
    scopes.bind("x", None);
    assert!(scopes.knows("x"));
    assert_eq!(told(scopes.get("x")), "nothing");
    scopes.fork();
    scopes.branch();
    scopes.assign("x", builtin("b"));
    scopes.branch();
    scopes.join();
    assert_eq!(told(scopes.get("x")), "b");
}

#[test]
fn a_block_sees_what_its_reach_allows_and_hides_a_name_only_while_it_is_open() {
    for (reach, seen) in [
        (Reach::Block, "a"),
        (Reach::Closure, "a"),
        (Reach::Function, "nothing"),
    ] {
        let mut scopes = with_x();
        scopes.open(reach);
        assert_eq!(told(scopes.get("x")), seen, "{reach:?}");
        assert_eq!(scopes.knows("x"), seen != "nothing", "{reach:?}");
        scopes.bind("x", Some(builtin("b")));
        assert_eq!(told(scopes.get("x")), "b", "{reach:?}");
        scopes.close();
        assert_eq!(told(scopes.get("x")), "a", "{reach:?}");
    }
}

#[test]
fn the_end_of_a_closure_ends_nothing_outside_it() {
    for (reach, after) in [(Reach::Block, "a"), (Reach::Closure, "b|a")] {
        let mut scopes = with_x();
        scopes.fork();
        scopes.branch();
        scopes.assign("x", builtin("b"));
        scopes.open(reach);
        scopes.leave();
        scopes.close();
        scopes.branch();
        scopes.join();
        assert_eq!(told(scopes.get("x")), after, "{reach:?}");
    }
}

#[test]
fn a_value_given_deeper_than_ways_are_followed_is_not_known() {
    let mut scopes = with_x();
    let depth = 1000;
    for _ in 0..depth {
        scopes.fork();
        scopes.branch();
    }
    scopes.assign("x", builtin("b"));
    for _ in 0..depth {
        scopes.join();
    }
    assert_eq!(
        told(scopes.get("x")),
        format!("?{:?}", GapReason::TermTooLarge)
    );
    scopes.assign("x", builtin("c"));
    assert_eq!(told(scopes.get("x")), "c", "a later value is known again");
}
