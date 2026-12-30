//! Types put together from types, with what the language is known to do.

use yw_code_model::place::Span;
use yw_code_model::terms::{Origin, Term, TermKind};

pub(super) use crate::parts::terms::{
    assumed, builtin, class, function, inferred, is_unknown, member, named, nameless, null,
    result_of, result_of_member, stated, union, unknown,
};

/// An array whose values have this type.
pub(super) fn array_of(element: Term, at: Span) -> Term {
    nameless("array", vec![element], at)
}

/// The type of the values of an array that is at hand; none for anything else.
fn held(term: &Term) -> Option<&[Term]> {
    let TermKind::Named { path, arguments } = &term.kind else {
        return None;
    };
    (path.candidates.is_empty() && path.written == "array").then_some(arguments)
}

/// What a value holds: what going through it gives, or a key of it.
pub(super) fn element(term: &Term, at: Span) -> Term {
    if let Some(held) = held(term) {
        return held.first().cloned().unwrap_or_else(|| unknown(at));
    }
    match &term.kind {
        TermKind::Unknown(_) => term.clone(),
        TermKind::ResultOf(_)
        | TermKind::Member { .. }
        | TermKind::Element(_)
        | TermKind::Union(_)
        | TermKind::Without { .. }
        | TermKind::Only { .. } => stated(TermKind::Element(Box::new(term.clone())), at),
        TermKind::Null
        | TermKind::Builtin(_)
        | TermKind::Named { .. }
        | TermKind::Parameter { .. }
        | TermKind::This
        | TermKind::Parent
        | TermKind::Class(_)
        | TermKind::Function { .. }
        | TermKind::Awaited(_) => unknown(at),
    }
}

/// What an array is after a value was put into it.
pub(super) fn filled(array: Option<Term>, value: Term, at: Span) -> Term {
    let Some(array) = array else {
        return array_of(value, at);
    };
    if array.origin == Origin::Declared
        && let Some(held) = held(&array)
    {
        let all = held.iter().cloned().chain([value]);
        return union(all, at).map_or_else(|| unknown(at), |all| array_of(all, at));
    }
    if is_unknown(&array) {
        return array;
    }
    union([array, array_of(value, at)], at).unwrap_or_else(|| unknown(at))
}

/// The type without a part that a check or an operator takes away.
pub(super) fn without(term: Term, removed: Term, at: Span) -> Term {
    if is_unknown(&term) {
        return term;
    }
    let (term, removed) = (Box::new(term), Box::new(removed));
    stated(TermKind::Without { term, removed }, at)
}

/// Everything that counts as false and is no object.
pub(super) fn falsy(at: Span) -> Term {
    union([null(at), builtin("false", at)], at).unwrap_or_else(|| null(at))
}

/// Whether a type says of a value less than that it is of a class: only that it is some array, some
/// object, something that can be called or anything at all.
fn is_loose(term: &Term) -> bool {
    match &term.kind {
        TermKind::Builtin(name) => matches!(
            name.as_str(),
            "array" | "iterable" | "mixed" | "object" | "callable"
        ),
        TermKind::Unknown(_)
        | TermKind::Null
        | TermKind::Named { .. }
        | TermKind::Parameter { .. }
        | TermKind::This
        | TermKind::Parent
        | TermKind::Class(_)
        | TermKind::Function { .. }
        | TermKind::ResultOf(_)
        | TermKind::Member { .. }
        | TermKind::Element(_)
        | TermKind::Awaited(_)
        | TermKind::Union(_)
        | TermKind::Without { .. }
        | TermKind::Only { .. } => false,
    }
}

/// The type of something that the code and a comment speak of. The code is right about a class,
/// because one file does not tell which of two classes says more.
pub(super) fn settled(native: Option<Term>, said: Option<Term>, at: Span) -> Option<Term> {
    let (Some(native), Some(said)) = (&native, &said) else {
        return native.or(said);
    };
    if is_loose(native) {
        return Some(said.clone());
    }
    if let TermKind::Union(parts) = &native.kind
        && let [one, other] = parts.as_slice()
    {
        let nothing = |term: &Term| term.kind == TermKind::Null;
        if is_loose(one) && nothing(other) || nothing(one) && is_loose(other) {
            return union([said.clone(), null(at)], at);
        }
    }
    Some(native.clone())
}

/// What a variable is given of which a comment before the statement speaks too.
pub(super) fn given_as(value: Term, said: Term, at: Span) -> Term {
    match &value.kind {
        TermKind::Unknown(_) => said,
        // The narrower of the two is the one that counts, and only the graph can tell which that is.
        TermKind::ResultOf(_)
        | TermKind::Member { .. }
        | TermKind::Element(_)
        | TermKind::Awaited(_)
        | TermKind::Union(_)
        | TermKind::Without { .. }
        | TermKind::Only { .. } => {
            let (term, kept) = (Box::new(value), Box::new(said));
            stated(TermKind::Only { term, kept }, at)
        }
        TermKind::Builtin(_) if is_loose(&value) => said,
        TermKind::Named { .. } if held(&value).is_some_and(<[Term]>::is_empty) => said,
        TermKind::Null
        | TermKind::Builtin(_)
        | TermKind::Named { .. }
        | TermKind::Parameter { .. }
        | TermKind::This
        | TermKind::Parent
        | TermKind::Class(_)
        | TermKind::Function { .. } => value,
    }
}
