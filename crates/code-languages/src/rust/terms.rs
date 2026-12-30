//! Types put together from types, with what the standard library is known to do.

use yw_code_model::facts::NamePath;
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::terms::{Callee, Origin, Term, TermKind};

use super::library::{holds_its_argument, is_map, name_in};
use crate::parts::limits::shortened;

/// How something is written that stands between `[` and `]` behind a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Index {
    Number,
    Range,
    /// It may be a number, a range or the key of a map.
    Any,
}

pub(super) fn stated(kind: TermKind, at: Span) -> Term {
    whole(kind, at, Origin::Declared)
}

pub(super) fn builtin(name: &str, at: Span) -> Term {
    stated(TermKind::Builtin(name.to_owned()), at)
}

pub(super) fn unknown(at: Span) -> Term {
    Term::unknown(GapReason::UnknownReceiver, Some(at))
}

/// The same type, for which only the library or a cast speaks.
pub(super) fn assumed(term: Term) -> Term {
    if matches!(term.kind, TermKind::Unknown(_)) {
        return term;
    }
    Term {
        origin: Origin::Assumed,
        ..term
    }
}

/// A type itself as a value.
pub(super) fn class(term: Term) -> Term {
    let at = term.at;
    let kind = TermKind::Class(Box::new(term));
    collapsed(Term::new(kind, at, Origin::Declared))
}

pub(super) fn member(receiver: Term, name: &str, at: Span) -> Term {
    let kind = TermKind::Member {
        receiver: Box::new(receiver),
        name: name.to_owned(),
    };
    stated(kind, at)
}

pub(super) fn function(result: Term, at: Span, origin: Origin) -> Term {
    let result = Box::new(result);
    Term::new(TermKind::Function { result }, Some(at), origin)
}

pub(super) fn result_of(path: NamePath, at: Span) -> Term {
    stated(TermKind::ResultOf(Callee::Path(path)), at)
}

pub(super) fn result_of_member(receiver: Term, name: &str, at: Span) -> Term {
    let kind = TermKind::ResultOf(Callee::Member {
        receiver: Box::new(receiver),
        name: name.to_owned(),
    });
    stated(kind, at)
}

/// A type that has no declaration, as `[_]` with what it holds.
pub(super) fn nameless(written: &str, arguments: Vec<Term>, at: Span) -> Term {
    let path = NamePath {
        candidates: Vec::new(),
        written: shortened(written),
    };
    Term::new(
        TermKind::Named { path, arguments },
        Some(at),
        Origin::Declared,
    )
}

pub(super) fn tuple(parts: Vec<Term>, at: Span) -> Term {
    let written = match parts.len() {
        1 => "(_,)".to_owned(),
        // More than are kept of a type need not be counted here.
        length => format!("({})", vec!["_"; length.min(64)].join(", ")),
    };
    nameless(&written, parts, at)
}

pub(super) fn slice(element: Term, at: Span) -> Term {
    nameless("[_]", vec![element], at)
}

/// The parts of a tuple whose type is at hand.
pub(super) fn tuple_parts(term: &Term) -> Option<&[Term]> {
    let TermKind::Named { path, arguments } = &term.kind else {
        return None;
    };
    let is_tuple = path.candidates.is_empty() && path.written.starts_with('(');
    is_tuple.then_some(arguments)
}

/// The name of a type that has one.
pub(super) fn name_of(term: &Term) -> Option<&NamePath> {
    if let TermKind::Named { path, .. } = &term.kind {
        Some(path)
    } else {
        None
    }
}

/// The member of a value by its position, as `.0`.
pub(super) fn part(term: Term, index: usize, at: Span) -> Term {
    match tuple_parts(&term) {
        Some(parts) => parts.get(index).cloned().unwrap_or_else(|| unknown(at)),
        None => member(term, &index.to_string(), at),
    }
}

/// What is at hand of a type: enough to say what the library does with it.
enum AtHand<'a> {
    /// A type of the library that gives its first argument.
    Holder(&'a [Term]),
    Map(&'a [Term]),
    Slice(&'a [Term]),
    /// Another type of the library.
    Library,
    /// A type that something else declares, or none that holds anything.
    Other,
    /// The type of a member or a result, which only another file may tell.
    Deferred,
    Unknown,
}

fn at_hand(term: &Term) -> AtHand<'_> {
    match &term.kind {
        TermKind::Unknown(_) => AtHand::Unknown,
        TermKind::Named { path, arguments } => match name_in(path) {
            Some(name) if holds_its_argument(name) => AtHand::Holder(arguments),
            Some(name) if is_map(name) => AtHand::Map(arguments),
            Some(_) => AtHand::Library,
            None if path.candidates.is_empty() && path.written == "[_]" => AtHand::Slice(arguments),
            // By this name packages give the result of the library with an error of their own.
            None if path.name() == "Result" => AtHand::Holder(arguments),
            None => AtHand::Other,
        },
        TermKind::ResultOf(_)
        | TermKind::Member { .. }
        | TermKind::Element(_)
        | TermKind::Awaited(_)
        | TermKind::Union(_)
        | TermKind::Without { .. }
        | TermKind::Only { .. } => AtHand::Deferred,
        TermKind::Null
        | TermKind::Builtin(_)
        | TermKind::Parameter { .. }
        | TermKind::This
        | TermKind::Parent
        | TermKind::Class(_)
        | TermKind::Function { .. } => AtHand::Other,
    }
}

/// What a value holds: what `?` or `unwrap` gives of it, or going through it.
pub(super) fn element(term: Term, at: Span) -> Term {
    let held = match at_hand(&term) {
        AtHand::Unknown => return term,
        AtHand::Holder(arguments) | AtHand::Slice(arguments) => arguments.first().cloned(),
        AtHand::Map([key, value]) => Some(tuple(vec![key.clone(), value.clone()], at)),
        AtHand::Map(_) | AtHand::Library | AtHand::Other => None,
        AtHand::Deferred => Some(collapsed(Term::new(
            TermKind::Element(Box::new(term.clone())),
            Some(at),
            Origin::Assumed,
        ))),
    };
    held.map_or_else(|| unknown(at), assumed)
}

/// What the other of the two arguments of a type is, as the error of a result.
pub(super) fn second(term: &Term, at: Span) -> Term {
    match at_hand(term) {
        AtHand::Holder([_, second, ..]) | AtHand::Map([_, second, ..]) => assumed(second.clone()),
        AtHand::Holder(_)
        | AtHand::Map(_)
        | AtHand::Slice(_)
        | AtHand::Library
        | AtHand::Other
        | AtHand::Deferred
        | AtHand::Unknown => unknown(at),
    }
}

/// What waiting for a value gives.
pub(super) fn awaited(term: Term, at: Span) -> Term {
    if let TermKind::Named { path, arguments } = &term.kind
        && name_in(path) == Some("Future")
    {
        let result = arguments.first().cloned();
        return result.map_or_else(|| unknown(at), assumed);
    }
    match at_hand(&term) {
        AtHand::Unknown => term,
        AtHand::Holder(_)
        | AtHand::Map(_)
        | AtHand::Slice(_)
        | AtHand::Library
        | AtHand::Other
        | AtHand::Deferred => {
            let kind = TermKind::Awaited(Box::new(term));
            whole(kind, at, Origin::Assumed)
        }
    }
}

/// What a value gives behind `[` and `]`.
pub(super) fn indexed(term: Term, index: Index, at: Span) -> Term {
    let is_range = index == Index::Range;
    match at_hand(&term) {
        AtHand::Unknown => term,
        AtHand::Map(_) => second(&term, at),
        AtHand::Holder(_) | AtHand::Slice(_) | AtHand::Deferred if is_range => assumed(term),
        AtHand::Holder(_) | AtHand::Slice(_) => element(term, at),
        AtHand::Deferred if index == Index::Number => element(term, at),
        AtHand::Deferred | AtHand::Library | AtHand::Other => unknown(at),
    }
}

/// What a method gives, by its name where the library is known to do the same for every type that
/// can be meant.
pub(super) fn called(receiver: Term, name: &str, at: Span) -> Term {
    let hand = at_hand(&receiver);
    let is_of_library = match hand {
        AtHand::Holder(_)
        | AtHand::Map(_)
        | AtHand::Slice(_)
        | AtHand::Library
        | AtHand::Deferred => true,
        AtHand::Unknown => return receiver,
        AtHand::Other => false,
    };
    match name {
        // Whatever can be cloned gives its own type.
        "clone" => assumed(receiver),
        "as_ref" | "as_mut" | "iter" | "iter_mut" | "into_iter" if is_of_library => {
            assumed(receiver)
        }
        "unwrap" | "expect" if is_of_library => element(receiver, at),
        _ => result_of_member(receiver, name, at),
    }
}

/// A type with its place, or the reason alone when what it is taken of is not known.
fn whole(kind: TermKind, at: Span, origin: Origin) -> Term {
    collapsed(Term::new(kind, Some(at), origin))
}

/// A member of something unknown is as unknown as that. Without this a long chain would carry its
/// last links along for nothing.
fn collapsed(term: Term) -> Term {
    let mut inner = &term;
    loop {
        match &inner.kind {
            TermKind::Class(of)
            | TermKind::Element(of)
            | TermKind::Awaited(of)
            | TermKind::Member { receiver: of, .. }
            | TermKind::ResultOf(Callee::Member { receiver: of, .. }) => inner = of,
            TermKind::Unknown(reason) => return Term::unknown(*reason, inner.at),
            TermKind::Null
            | TermKind::Builtin(_)
            | TermKind::Named { .. }
            | TermKind::Parameter { .. }
            | TermKind::This
            | TermKind::Parent
            | TermKind::Function { .. }
            | TermKind::ResultOf(Callee::Path(_))
            | TermKind::Union(_)
            | TermKind::Without { .. }
            | TermKind::Only { .. } => return term,
        }
    }
}
