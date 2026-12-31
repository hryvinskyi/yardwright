//! Types put together from types.
//!
//! What is taken of an unknown type is as unknown as that. Without this a long chain of calls would
//! carry its last links along for nothing.

use yw_code_model::facts::NamePath;
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::terms::{Call, Callee, MOST_TERM_NODES, Origin, Term, TermKind};

use super::limits::{is_name, shortened};

/// A type that the text states.
pub fn stated(kind: TermKind, at: Span) -> Term {
    whole(kind, at, Origin::Declared)
}

/// A type with its place, or the reason alone when what it is taken of is not known.
pub fn whole(kind: TermKind, at: Span, origin: Origin) -> Term {
    collapsed(Term::new(kind, Some(at), origin))
}

/// A type that the language brings.
pub fn builtin(name: &str, at: Span) -> Term {
    if !is_name(name) {
        return unknown(at);
    }
    stated(TermKind::Builtin(name.to_owned()), at)
}

/// The absence of a value.
pub fn null(at: Span) -> Term {
    stated(TermKind::Null, at)
}

/// The type of a value of which nothing is known.
pub fn unknown(at: Span) -> Term {
    Term::unknown(GapReason::UnknownReceiver, Some(at))
}

/// Whether nothing at all is known of a type.
pub const fn is_unknown(term: &Term) -> bool {
    matches!(term.kind, TermKind::Unknown(_))
}

/// The same type, for which something speaks that holds the program to nothing: a comment, a cast, a
/// library that is known to do it.
pub fn assumed(term: Term) -> Term {
    with_origin(term, Origin::Assumed)
}

/// The same type, which was found from what the code does and which nobody stated.
pub fn inferred(term: Term) -> Term {
    with_origin(term, Origin::Inferred)
}

fn with_origin(term: Term, origin: Origin) -> Term {
    if is_unknown(&term) {
        return term;
    }
    Term { origin, ..term }
}

/// A type itself as a value.
pub fn class(term: Term) -> Term {
    let at = term.at;
    let kind = TermKind::Class(Box::new(term));
    collapsed(Term::new(kind, at, Origin::Declared))
}

/// The type of a member of a value.
pub fn member(receiver: Term, name: &str, at: Span) -> Term {
    if !is_name(name) {
        return unknown(at);
    }
    let kind = TermKind::Member {
        receiver: Box::new(receiver),
        name: name.to_owned(),
    };
    stated(kind, at)
}

/// A function that is not called, by what it gives.
pub fn function(result: Term, at: Span, origin: Origin) -> Term {
    let result = Box::new(result);
    Term::new(TermKind::Function { result }, Some(at), origin)
}

/// What a named function gives.
pub fn result_of(path: NamePath, at: Span) -> Term {
    stated(TermKind::ResultOf(Call::of(Callee::Path(path))), at)
}

/// The type of whatever a name stands for when it is read and not called.
pub fn value_of(path: NamePath, at: Span) -> Term {
    if path.candidates.is_empty() {
        return unknown(at);
    }
    stated(TermKind::ValueOf(path), at)
}

/// What a method of a value gives.
pub fn result_of_member(receiver: Term, name: &str, at: Span) -> Term {
    if !is_name(name) {
        return unknown(at);
    }
    let callee = Callee::Member {
        receiver: Box::new(receiver),
        name: name.to_owned(),
    };
    stated(TermKind::ResultOf(Call::of(callee)), at)
}

/// The same call with the types that it writes itself for the parameters of what it calls. Nothing else
/// than a call takes any.
pub fn called_with(call: Term, arguments: Vec<Term>) -> Term {
    let Term { kind, at, origin } = call;
    let kind = match kind {
        TermKind::ResultOf(Call { callee, .. }) => TermKind::ResultOf(Call { callee, arguments }),
        other @ (TermKind::Unknown(_)
        | TermKind::Null
        | TermKind::Builtin(_)
        | TermKind::Named { .. }
        | TermKind::Parameter { .. }
        | TermKind::This
        | TermKind::Parent
        | TermKind::Class(_)
        | TermKind::Function { .. }
        | TermKind::ValueOf(_)
        | TermKind::Member { .. }
        | TermKind::Element(_)
        | TermKind::Place { .. }
        | TermKind::Awaited(_)
        | TermKind::Union(_)
        | TermKind::Without { .. }
        | TermKind::Only { .. }
        | TermKind::AsContract { .. }) => other,
    };
    Term::new(kind, at, origin)
}

/// A type that a name states.
pub fn named(path: NamePath, arguments: Vec<Term>, at: Span) -> Term {
    stated(TermKind::Named { path, arguments }, at)
}

/// A type that has no declaration, with what it holds.
pub fn nameless(written: &str, arguments: Vec<Term>, at: Span) -> Term {
    let path = NamePath {
        candidates: Vec::new(),
        written: shortened(written),
    };
    named(path, arguments, at)
}

/// The type of a value that has one of these. Each is kept once, and that of one alone is itself;
/// none when there is none.
pub fn union(terms: impl IntoIterator<Item = Term>, at: Span) -> Option<Term> {
    let mut variants: Vec<Term> = Vec::new();
    for term in terms {
        let parts = if let Term {
            kind: TermKind::Union(parts),
            origin: Origin::Declared,
            ..
        } = term
        {
            parts
        } else {
            vec![term]
        };
        for part in parts {
            let is_known = |known: &Term| known.kind == part.kind && known.origin == part.origin;
            // One more than a type can hold says that they are too many.
            if variants.len() <= MOST_TERM_NODES && !variants.iter().any(is_known) {
                variants.push(part);
            }
        }
    }
    if variants.len() > 1 {
        return Some(stated(TermKind::Union(variants), at));
    }
    variants.pop()
}

/// The type without a part that a check or an operator takes away.
pub fn without(term: Term, removed: Term, at: Span) -> Term {
    if is_unknown(&term) {
        return term;
    }
    let (term, removed) = (Box::new(term), Box::new(removed));
    stated(TermKind::Without { term, removed }, at)
}

/// Everything that counts as false and is no object.
pub fn falsy(at: Span) -> Term {
    union([null(at), builtin("false", at)], at).unwrap_or_else(|| null(at))
}

/// Whether a type is one that only the graph finds: what something gives or holds that another file
/// may declare, or several types together.
pub const fn is_deferred(term: &Term) -> bool {
    match &term.kind {
        TermKind::ResultOf(_)
        | TermKind::ValueOf(_)
        | TermKind::Member { .. }
        | TermKind::Element(_)
        | TermKind::Place { .. }
        | TermKind::Awaited(_)
        | TermKind::Union(_)
        | TermKind::Without { .. }
        | TermKind::Only { .. } => true,
        TermKind::Unknown(_)
        | TermKind::Null
        | TermKind::Builtin(_)
        | TermKind::Named { .. }
        | TermKind::Parameter { .. }
        | TermKind::This
        | TermKind::Parent
        | TermKind::Class(_)
        | TermKind::Function { .. }
        | TermKind::AsContract { .. } => false,
    }
}

fn collapsed(term: Term) -> Term {
    let mut inner = &term;
    loop {
        match &inner.kind {
            TermKind::Class(of)
            | TermKind::Element(of)
            | TermKind::Place { of, .. }
            | TermKind::Awaited(of)
            | TermKind::Member { receiver: of, .. }
            | TermKind::ResultOf(Call {
                callee: Callee::Member { receiver: of, .. },
                ..
            }) => inner = of,
            TermKind::Unknown(reason) => return Term::unknown(*reason, inner.at),
            TermKind::Null
            | TermKind::Builtin(_)
            | TermKind::Named { .. }
            | TermKind::Parameter { .. }
            | TermKind::This
            | TermKind::Parent
            | TermKind::Function { .. }
            | TermKind::ResultOf(Call {
                callee: Callee::Path(_),
                ..
            })
            | TermKind::ValueOf(_)
            | TermKind::Union(_)
            | TermKind::Without { .. }
            | TermKind::Only { .. }
            | TermKind::AsContract { .. } => return term,
        }
    }
}

/// Whether the text states every part of a type.
pub fn is_all_stated(term: &Term) -> bool {
    let mut waiting = vec![term];
    while let Some(term) = waiting.pop() {
        if term.origin != Origin::Declared {
            return false;
        }
        waiting.extend(term.parts());
    }
    true
}

/// The same type without the places that state it. Its depth is that of a type, which has a limit.
pub fn without_places(term: &Term) -> Term {
    let boxed = |term: &Term| Box::new(without_places(term));
    let all = |terms: &[Term]| terms.iter().map(without_places).collect();
    let kind = match &term.kind {
        TermKind::Class(of) => TermKind::Class(boxed(of)),
        TermKind::Function { result } => TermKind::Function {
            result: boxed(result),
        },
        TermKind::Named { path, arguments } => TermKind::Named {
            path: path.clone(),
            arguments: all(arguments),
        },
        TermKind::ResultOf(Call { callee, arguments }) => TermKind::ResultOf(Call {
            callee: match callee {
                Callee::Path(path) => Callee::Path(path.clone()),
                Callee::Member { receiver, name } => Callee::Member {
                    receiver: boxed(receiver),
                    name: name.clone(),
                },
            },
            arguments: all(arguments),
        }),
        TermKind::Member { receiver, name } => TermKind::Member {
            receiver: boxed(receiver),
            name: name.clone(),
        },
        TermKind::Element(of) => TermKind::Element(boxed(of)),
        TermKind::Place { of, at } => TermKind::Place {
            of: boxed(of),
            at: *at,
        },
        TermKind::Awaited(of) => TermKind::Awaited(boxed(of)),
        TermKind::Union(terms) => TermKind::Union(all(terms)),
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
        TermKind::Unknown(_)
        | TermKind::Null
        | TermKind::Builtin(_)
        | TermKind::Parameter { .. }
        | TermKind::This
        | TermKind::Parent
        | TermKind::ValueOf(_) => term.kind.clone(),
    };
    Term {
        kind,
        at: None,
        origin: term.origin,
    }
}
