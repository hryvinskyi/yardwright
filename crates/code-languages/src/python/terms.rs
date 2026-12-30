//! Types put together from types, with what Python is known to do.

use yw_code_model::place::Span;
use yw_code_model::terms::{Term, TermKind};

pub(super) use crate::parts::terms::{
    assumed, builtin, class, function, inferred, is_deferred, is_unknown, member, named, nameless,
    null, result_of, result_of_member, stated, union, unknown, value_of,
};

/// What `async def` gives before it is waited for.
const COROUTINE: &str = "Coroutine";

/// The types of the language and its library that are gone through value by value.
const COLLECTIONS: [&str; 13] = [
    "list",
    "set",
    "tuple",
    "dict",
    "Iterable",
    "Iterator",
    "AsyncIterable",
    "AsyncIterator",
    "Generator",
    "AsyncGenerator",
    "Sequence",
    "MutableSequence",
    "Collection",
];

/// Whether a type is one that the language brings, so that what it does with an operator is known.
pub(super) fn is_of_the_language(term: &Term) -> bool {
    matches!(term.kind, TermKind::Builtin(_) | TermKind::Null) || brought(term).is_some()
}

/// What a call of an `async` function gives.
pub(super) fn coroutine(result: Term, at: Span) -> Term {
    nameless(COROUTINE, vec![result], at)
}

/// The name of a type that the language brings, with the types of what it holds.
fn brought(term: &Term) -> Option<(&str, &[Term])> {
    let TermKind::Named { path, arguments } = &term.kind else {
        return None;
    };
    (path.candidates.is_empty()).then_some((path.written.as_str(), arguments.as_slice()))
}

/// What going through a value gives.
pub(super) fn element(term: &Term, at: Span) -> Term {
    if let Some((name, arguments)) = brought(term) {
        let held = arguments.first().filter(|_| COLLECTIONS.contains(&name));
        return held.cloned().unwrap_or_else(|| unknown(at));
    }
    if is_unknown(term) {
        return term.clone();
    }
    if is_deferred(term) {
        return stated(TermKind::Element(Box::new(term.clone())), at);
    }
    unknown(at)
}

/// What a value holds at a key: at a number, or at one that is not told.
pub(super) fn item(term: &Term, is_numbered: bool, at: Span) -> Term {
    if let Some((name, arguments)) = brought(term) {
        let position = usize::from(name == "dict");
        let held = arguments
            .get(position)
            .filter(|_| COLLECTIONS.contains(&name));
        return held.cloned().unwrap_or_else(|| unknown(at));
    }
    // Only the graph knows what another file declares, and it takes the first type that one holds:
    // for a key that is not a number that may be the type of the keys.
    if is_numbered && is_deferred(term) {
        return stated(TermKind::Element(Box::new(term.clone())), at);
    }
    unknown(at)
}

/// What waiting for a value gives.
pub(super) fn awaited(term: &Term, at: Span) -> Term {
    if let Some((COROUTINE, [result])) = brought(term) {
        return result.clone();
    }
    if is_unknown(term) {
        return term.clone();
    }
    if is_deferred(term) {
        return stated(TermKind::Awaited(Box::new(term.clone())), at);
    }
    unknown(at)
}

/// A collection that the text writes out, with what its values are.
pub(super) fn collection(name: &str, held: Vec<Vec<Term>>, at: Span) -> Term {
    let held = held.into_iter().map(|values| union(values, at));
    let held: Option<Vec<Term>> = held.collect();
    nameless(name, held.unwrap_or_default(), at)
}
