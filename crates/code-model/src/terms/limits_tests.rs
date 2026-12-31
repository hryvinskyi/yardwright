use super::{Call, Callee, DEEPEST_TERM, MOST_TERM_NODES, Origin, Term, TermKind};
use crate::gaps::GapReason;

fn declared(kind: TermKind) -> Term {
    Term::new(kind, None, Origin::Declared)
}

fn called(receiver: Term, name: &str) -> Term {
    declared(TermKind::ResultOf(Call::of(Callee::Member {
        receiver: Box::new(receiver),
        name: name.to_owned(),
    })))
}

/// The names of a chain of calls, the last call first, and what the first one is called on.
fn chain(term: &Term) -> (Vec<&str>, &TermKind) {
    let mut names = Vec::new();
    let mut kind = &term.kind;
    while let TermKind::ResultOf(Call {
        callee: Callee::Member { receiver, name },
        ..
    }) = kind
    {
        names.push(name.as_str());
        kind = &receiver.kind;
    }
    (names, kind)
}

#[test]
fn a_chain_of_any_length_keeps_its_last_calls_and_says_that_the_rest_is_unknown() {
    let mut term = declared(TermKind::This);
    for call in 0..100_000 {
        term = called(term, &format!("step_{call}"));
    }
    let (names, innermost) = chain(&term);
    assert_eq!(names.first(), Some(&"step_99999"));
    assert_eq!(names.len(), DEEPEST_TERM - 1);
    assert_eq!(innermost, &TermKind::Unknown(GapReason::TermTooLarge));
    assert!(term.is_within_limits());
}

#[test]
fn a_chain_of_the_greatest_depth_is_kept_whole() {
    let mut term = declared(TermKind::This);
    for _ in 1..DEEPEST_TERM {
        term = called(term, "next");
    }
    assert_eq!(chain(&term).1, &TermKind::This);
}

#[test]
fn a_type_of_too_many_parts_is_unknown_and_what_stands_beside_it_is_kept() {
    let union = |parts: usize| declared(TermKind::Union(vec![declared(TermKind::Null); parts]));
    assert_eq!(
        union(MOST_TERM_NODES).kind,
        TermKind::Unknown(GapReason::TermTooLarge)
    );
    let whole = union(MOST_TERM_NODES - 1);
    assert!(matches!(whole.kind, TermKind::Union(_)));

    let small = declared(TermKind::Element(Box::new(declared(TermKind::This))));
    let pair = declared(TermKind::Union(vec![whole, small.clone()]));
    let TermKind::Union(parts) = pair.kind else {
        panic!("the pair is a union");
    };
    assert_eq!(parts[0].kind, TermKind::Unknown(GapReason::TermTooLarge));
    assert_eq!(parts[1], small);
}

#[test]
fn a_term_that_was_not_built_here_can_be_told_to_be_too_large() {
    let leaf = declared(TermKind::Null);
    let wide = Term {
        kind: TermKind::Union(vec![leaf.clone(); MOST_TERM_NODES]),
        ..leaf.clone()
    };
    assert!(!wide.is_within_limits());
    let mut deep = leaf.clone();
    for _ in 0..DEEPEST_TERM {
        deep = Term {
            kind: TermKind::Awaited(Box::new(deep)),
            ..leaf.clone()
        };
    }
    assert!(!deep.is_within_limits());
}
