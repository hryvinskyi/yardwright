//! Types put together from types, with what Python is known to do.

use yw_code_model::place::Span;
use yw_code_model::terms::{Call, Callee, Origin, Term, TermKind};

pub(super) use crate::parts::terms::{
    assumed, builtin, class, function, inferred, is_deferred, is_unknown, member, named, nameless,
    null, result_of, result_of_member, stated, union, unknown, value_of, without_places,
};

/// What `async def` gives before it is waited for.
const COROUTINE: &str = "Coroutine";

/// The type of a row of values with a type for each of its places.
const TUPLE: &str = "tuple";

/// What stands for any number of places more.
const ANY_NUMBER: &str = "...";

/// How many places of a tuple that the text writes out are told apart.
const MOST_PLACES: usize = 16;

/// The types of the language and its library that are gone through value by value.
const COLLECTIONS: [&str; 13] = [
    "list",
    "set",
    TUPLE,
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

/// The same type with every part of it, for which nothing but a cast speaks.
pub(super) fn assumed_throughout(term: Term) -> Term {
    let boxed = |term: Box<Term>| Box::new(assumed_throughout(*term));
    let all = |terms: Vec<Term>| terms.into_iter().map(assumed_throughout).collect();
    let kind = match term.kind {
        TermKind::Named { path, arguments } => TermKind::Named {
            path,
            arguments: all(arguments),
        },
        TermKind::Union(variants) => TermKind::Union(all(variants)),
        TermKind::Class(of) => TermKind::Class(boxed(of)),
        TermKind::Function { result } => TermKind::Function {
            result: boxed(result),
        },
        // These have no parts, or only an expression gives them.
        kind @ (TermKind::Unknown(_)
        | TermKind::Null
        | TermKind::Builtin(_)
        | TermKind::Parameter { .. }
        | TermKind::This
        | TermKind::Parent
        | TermKind::ResultOf(_)
        | TermKind::ValueOf(_)
        | TermKind::Member { .. }
        | TermKind::Element(_)
        | TermKind::Place { .. }
        | TermKind::Awaited(_)
        | TermKind::Without { .. }
        | TermKind::Only { .. }
        | TermKind::AsContract { .. }) => kind,
    };
    assumed(Term { kind, ..term })
}

/// The same type, of whose unions no part holds the variants that are named.
pub(super) fn without_variants(term: Term, is_named: &dyn Fn(&Term) -> bool) -> Term {
    let own = |term: Term| without_variants(term, is_named);
    let boxed = |term: Box<Term>| Box::new(own(*term));
    let all = |terms: Vec<Term>| terms.into_iter().map(own).collect();
    let kind = match term.kind {
        TermKind::Union(variants) => {
            let kept = variants.into_iter().filter(|variant| !is_named(variant));
            let mut kept: Vec<Term> = kept.map(own).collect();
            if kept.len() == 1
                && let Some(only) = kept.pop()
            {
                return match term.origin {
                    Origin::Declared => only,
                    Origin::Inferred => inferred(only),
                    Origin::Assumed => assumed(only),
                };
            }
            TermKind::Union(kept)
        }
        TermKind::Named { path, arguments } => TermKind::Named {
            path,
            arguments: all(arguments),
        },
        TermKind::ResultOf(Call { callee, arguments }) => TermKind::ResultOf(Call {
            callee: match callee {
                Callee::Path(path) => Callee::Path(path),
                Callee::Member { receiver, name } => Callee::Member {
                    receiver: boxed(receiver),
                    name,
                },
            },
            arguments: all(arguments),
        }),
        TermKind::Member { receiver, name } => TermKind::Member {
            receiver: boxed(receiver),
            name,
        },
        TermKind::Class(of) => TermKind::Class(boxed(of)),
        TermKind::Function { result } => TermKind::Function {
            result: boxed(result),
        },
        TermKind::Element(of) => TermKind::Element(boxed(of)),
        TermKind::Place { of, at } => TermKind::Place { of: boxed(of), at },
        TermKind::Awaited(of) => TermKind::Awaited(boxed(of)),
        TermKind::Without { term, removed } => TermKind::Without {
            term: boxed(term),
            removed: boxed(removed),
        },
        TermKind::Only { term, kept } => TermKind::Only {
            term: boxed(term),
            kept: boxed(kept),
        },
        TermKind::AsContract { of, contract } => TermKind::AsContract {
            of: boxed(of),
            contract: boxed(contract),
        },
        kind @ (TermKind::Unknown(_)
        | TermKind::Null
        | TermKind::Builtin(_)
        | TermKind::Parameter { .. }
        | TermKind::This
        | TermKind::Parent
        | TermKind::ValueOf(_)) => kind,
    };
    Term { kind, ..term }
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

/// The types at the places of a tuple, and whether the first of them stands at each of any number of
/// places; none for any other type.
fn row(term: &Term) -> Option<(&[Term], bool)> {
    let (TUPLE, held) = brought(term)? else {
        return None;
    };
    Some(match held {
        [own, more] if brought(more).is_some_and(|(name, _)| name == ANY_NUMBER) => {
            (std::slice::from_ref(own), true)
        }
        _ => (held, false),
    })
}

/// What stands behind the type of a tuple that has any number of values of it.
pub(super) fn any_number(at: Span) -> Term {
    nameless(ANY_NUMBER, Vec::new(), at)
}

/// A tuple of any number of values of one type.
pub(super) fn tuple_of_any(held: Term, at: Span) -> Term {
    nameless(TUPLE, vec![held, any_number(at)], at)
}

/// A tuple with a type for each of its places, of which each says whether a star stands before it. A
/// star puts any number of values there, so that what stands behind it, and before it from the end, is
/// at no place that could be told.
pub(super) fn tuple_of(places: Vec<(Term, bool)>, at: Span) -> Term {
    let is_told = places.iter().all(|(_, is_starred)| !is_starred);
    let held = places.into_iter().map(|(term, _)| term);
    if is_told {
        return nameless(TUPLE, held.collect(), at);
    }
    tuple_of_any(union(held, at).unwrap_or_else(|| unknown(at)), at)
}

/// What going through a value gives.
pub(super) fn element(term: &Term, at: Span) -> Term {
    if let Some((held, _)) = row(term) {
        return union(held.iter().cloned(), at).unwrap_or_else(|| unknown(at));
    }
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

/// What stands at one place of the values that a value gives one after the other.
pub(super) fn place(term: &Term, place: usize, at: Span) -> Term {
    if let Some((held, is_any_number)) = row(term) {
        let place = if is_any_number { 0 } else { place };
        return held.get(place).cloned().unwrap_or_else(|| unknown(at));
    }
    match u32::try_from(place) {
        Ok(place) if is_deferred(term) => {
            let of = Box::new(term.clone());
            stated(TermKind::Place { of, at: place }, at)
        }
        Ok(_) | Err(_) => element(term, at),
    }
}

/// What stands between the brackets behind a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Key {
    /// A place, counted from 0.
    Place(usize),
    /// A place counted from the end, of which the last one is 1.
    FromEnd(usize),
    /// Anything else: a name, a text, several of them.
    Other,
}

impl Key {
    /// The key that this text is; none stands for one of several parts.
    pub(super) fn written(text: Option<&str>) -> Self {
        let text = text.unwrap_or_default();
        let (from_end, digits) = match text.strip_prefix('-') {
            Some(digits) => (true, digits.trim_start()),
            None => (false, text),
        };
        match digits.parse::<usize>() {
            Ok(place) if from_end && place > 0 => Self::FromEnd(place),
            Ok(place) => Self::Place(place),
            Err(_) => Self::Other,
        }
    }
}

/// What a value holds at a key.
pub(super) fn item(term: &Term, key: Key, at: Span) -> Term {
    if let Some((held, is_any_number)) = row(term) {
        let from_start = match key {
            Key::Place(number) => Some(number),
            Key::FromEnd(number) if !is_any_number => {
                return held
                    .len()
                    .checked_sub(number)
                    .and_then(|number| held.get(number))
                    .cloned()
                    .unwrap_or_else(|| unknown(at));
            }
            Key::FromEnd(_) | Key::Other => None,
        };
        return from_start.map_or_else(|| element(term, at), |number| place(term, number, at));
    }
    if let Some((name, arguments)) = brought(term) {
        let position = usize::from(name == "dict");
        let held = arguments
            .get(position)
            .filter(|_| COLLECTIONS.contains(&name));
        return held.cloned().unwrap_or_else(|| unknown(at));
    }
    // Only the graph knows what another file declares, and of what is no tuple it takes the first type
    // that it holds: for a key that is not a number that may be the type of the keys.
    match key {
        Key::Place(number) if is_deferred(term) => place(term, number, at),
        Key::FromEnd(_) if is_deferred(term) => element(term, at),
        Key::Place(_) | Key::FromEnd(_) | Key::Other => unknown(at),
    }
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

/// A collection that the text writes out, with what its values are. What stands at each place of a
/// tuple is kept, unless there are too many of them.
pub(super) fn collection(name: &str, held: Vec<Vec<Term>>, at: Span) -> Term {
    if name == TUPLE
        && let [places] = held.as_slice()
        && places.len() <= MOST_PLACES
    {
        return nameless(TUPLE, places.clone(), at);
    }
    let held = held.into_iter().map(|values| union(values, at));
    let held: Option<Vec<Term>> = held.collect();
    let mut held = held.unwrap_or_default();
    if name == TUPLE && !held.is_empty() {
        held.push(any_number(at));
    }
    nameless(name, held, at)
}
