//! Types put together from types, with what the languages are known to do.

use yw_code_model::facts::NamePath;
use yw_code_model::place::Span;
use yw_code_model::terms::{Call, Callee, Origin, Term, TermKind};

pub(super) use crate::parts::terms::{
    assumed, builtin, called_with, class, falsy, function, inferred, is_deferred, is_unknown,
    member, named, nameless, null, result_of, result_of_member, stated, union, unknown, value_of,
    without,
};

/// How a list of values with a type for each place is written.
const TUPLE: &str = "[_, _]";
const ARRAY: &str = "Array";
const PROMISE: &str = "Promise";

/// The types that are gone through value by value, with the type of these as their first argument.
const COLLECTIONS: [&str; 7] = [
    "Set",
    "ReadonlySet",
    "Iterable",
    "Iterator",
    "IterableIterator",
    "Generator",
    "NodeListOf",
];

/// An array whose values have this type.
pub(super) fn array_of(element: Term, at: Span) -> Term {
    nameless(ARRAY, vec![element], at)
}

pub(super) fn tuple(elements: Vec<Term>, at: Span) -> Term {
    nameless(TUPLE, elements, at)
}

pub(super) fn promise_of(term: Term, at: Span) -> Term {
    nameless(PROMISE, vec![term], at)
}

/// A type that the languages bring along, by its name and what it holds; none when the name is not
/// one that is known here.
pub(super) fn of_library(name: &str, arguments: &[Term], at: Span) -> Option<Term> {
    let first = arguments.first();
    match (name, first) {
        ("Array" | "ReadonlyArray", Some(own)) => Some(array_of(own.clone(), at)),
        ("Promise" | "PromiseLike", Some(own)) => Some(promise_of(own.clone(), at)),
        // What is changed of a type is whether a member may be written or left out.
        ("Readonly" | "Partial" | "Required", Some(own)) => Some(own.clone()),
        ("NonNullable", Some(own)) => Some(without(own.clone(), null(at), at)),
        ("ReturnType", Some(own)) => Some(called(own, at)),
        ("InstanceType", Some(own)) => {
            Some(instance(own, Vec::new(), at).unwrap_or_else(|| unknown(at)))
        }
        _ => None,
    }
}

/// The name and the arguments of a type that no file declares.
fn foreign(term: &Term) -> Option<(&str, &[Term])> {
    let TermKind::Named { path, arguments } = &term.kind else {
        return None;
    };
    path.candidates
        .is_empty()
        .then_some((path.written.as_str(), arguments))
}

/// Whether only the graph tells what a value holds. A type that a file declares may be another name
/// of a list.
fn is_told_by_the_graph(term: &Term) -> bool {
    let is_declared =
        matches!(&term.kind, TermKind::Named { path, .. } if !path.candidates.is_empty());
    is_declared || is_deferred(term)
}

/// What going through a value gives.
pub(super) fn element(term: &Term, at: Span) -> Term {
    if is_unknown(term) {
        return term.clone();
    }
    if is_told_by_the_graph(term) {
        return stated(TermKind::Element(Box::new(term.clone())), at);
    }
    let held = match foreign(term) {
        Some((ARRAY, held)) => held.first().cloned(),
        Some((TUPLE, held)) => union(held.iter().cloned(), at),
        Some((name, held)) if COLLECTIONS.contains(&name) => held.first().cloned(),
        _ => None,
    };
    held.unwrap_or_else(|| unknown(at))
}

/// The value at a place of a list. Of one that only the graph knows, it is the graph too that tells
/// whether each place has a type of its own.
pub(super) fn at_index(term: &Term, index: usize, at: Span) -> Term {
    match foreign(term) {
        Some((TUPLE, held)) => held.get(index).cloned().unwrap_or_else(|| unknown(at)),
        Some((ARRAY, _)) => element(term, at),
        Some(_) => unknown(at),
        None => match u32::try_from(index) {
            Ok(place) if is_told_by_the_graph(term) => {
                let of = Box::new(term.clone());
                stated(TermKind::Place { of, at: place }, at)
            }
            Ok(_) | Err(_) => element(term, at),
        },
    }
}

/// The value at a place that only the program knows. Of anything but a list it may be a member.
pub(super) fn at_some_index(term: &Term, at: Span) -> Term {
    match foreign(term) {
        Some((ARRAY | TUPLE, _)) => element(term, at),
        _ => unknown(at),
    }
}

/// What a promise at hand holds.
pub(super) fn promised(term: &Term) -> Option<&Term> {
    match foreign(term) {
        Some((PROMISE, held)) => held.first(),
        _ => None,
    }
}

/// A value that may be missing as well, for which `null` stands.
pub(super) fn or_null(term: Term, null: Term, at: Span) -> Term {
    if is_unknown(&term) {
        return term;
    }
    union([term, null], at).unwrap_or_else(|| unknown(at))
}

/// The type of a value that is known not to be missing.
pub(super) fn there(term: Term, at: Span) -> Term {
    if is_deferred(&term) {
        return without(term, null(at), at);
    }
    term
}

/// A function type that a comment states.
pub(super) fn assumed_function(result: Term, at: Span) -> Term {
    function(result, at, Origin::Assumed)
}

/// What calling a value gives, as far as its type tells.
pub(super) fn called(term: &Term, at: Span) -> Term {
    if let TermKind::ValueOf(path) = &term.kind {
        return result_of(path.clone(), at);
    }
    if let TermKind::Function { result } = &term.kind {
        return (**result).clone();
    }
    unknown(at)
}

/// What `new` makes of a value that is a class; none when it is not known to be one.
///
/// It is what using the name gives, and not the type of that name: another class may stand under it.
pub(super) fn instance(of: &Term, arguments: Vec<Term>, at: Span) -> Option<Term> {
    let path = if let TermKind::ValueOf(path) = &of.kind {
        path
    } else {
        let TermKind::Class(of) = &of.kind else {
            return None;
        };
        let TermKind::Named { path, .. } = &of.kind else {
            return Some(stated(of.kind.clone(), at));
        };
        path
    };
    Some(called_with(result_of(path.clone(), at), arguments))
}

/// Whether a type is what calling a name gives.
pub(super) fn is_result_of(term: &Term, path: &NamePath) -> bool {
    matches!(&term.kind, TermKind::ResultOf(Call { callee: Callee::Path(own), .. })
        if own == path && !path.candidates.is_empty())
}

/// Whether a type names a parameter anywhere.
pub(super) fn names_parameter(term: &Term) -> bool {
    matches!(term.kind, TermKind::Parameter { .. }) || term.parts().into_iter().any(names_parameter)
}
