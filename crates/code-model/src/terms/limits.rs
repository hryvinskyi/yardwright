//! How large a term may be, and what becomes of one that is larger.

use std::collections::VecDeque;

use super::{Call, Callee, Origin, Term, TermKind};
use crate::gaps::GapReason;
use crate::place::Span;

/// The most terms that one term may be made of, itself counted.
pub const MOST_TERM_NODES: usize = 64;

/// How many terms may lie inside each other, the outermost counted. Written as JSON a term nests four
/// levels for each of its own, and a reader of JSON takes no more than 128.
pub const DEEPEST_TERM: usize = 24;

impl Term {
    /// A type stated at a place.
    ///
    /// Parts that would make it larger than a term may be are replaced by
    /// [`GapReason::TermTooLarge`]. What stands nearer to the outside is kept, so the last member of
    /// a long chain stays known.
    pub fn new(kind: TermKind, at: Option<Span>, origin: Origin) -> Self {
        let mut term = Self { kind, at, origin };
        term.limit();
        term
    }

    /// A type that is not known.
    pub const fn unknown(reason: GapReason, at: Option<Span>) -> Self {
        Self {
            kind: TermKind::Unknown(reason),
            at,
            origin: Origin::Inferred,
        }
    }

    /// The terms that it is directly made of.
    pub fn parts(&self) -> Vec<&Self> {
        match &self.kind {
            TermKind::Unknown(_)
            | TermKind::Null
            | TermKind::Builtin(_)
            | TermKind::Parameter { .. }
            | TermKind::This
            | TermKind::Parent
            | TermKind::ValueOf(_) => Vec::new(),
            TermKind::Named { arguments, .. } => arguments.iter().collect(),
            TermKind::ResultOf(Call { callee, arguments }) => {
                let receiver = match callee {
                    Callee::Path(_) => None,
                    Callee::Member { receiver, .. } => Some(&**receiver),
                };
                receiver.into_iter().chain(arguments).collect()
            }
            TermKind::Union(variants) => variants.iter().collect(),
            TermKind::Class(term)
            | TermKind::Element(term)
            | TermKind::Awaited(term)
            | TermKind::Place { of: term, .. }
            | TermKind::Function { result: term }
            | TermKind::Member { receiver: term, .. } => vec![term],
            TermKind::Without { term, removed } => vec![term, removed],
            TermKind::Only { term, kept } => vec![term, kept],
            TermKind::AsContract { of, contract } => vec![of, contract],
        }
    }

    /// How many terms it is made of, itself counted.
    pub fn nodes(&self) -> usize {
        let mut waiting = vec![self];
        let mut nodes = 0;
        while let Some(term) = waiting.pop() {
            nodes += 1;
            waiting.extend(term.parts());
        }
        nodes
    }

    /// Whether it is as small as a term has to be. One that was built by [`Term::new`] is.
    pub fn is_within_limits(&self) -> bool {
        let mut waiting = vec![(self, 1)];
        let mut nodes = 0;
        while let Some((term, depth)) = waiting.pop() {
            nodes += 1;
            if nodes > MOST_TERM_NODES || depth > DEEPEST_TERM {
                return false;
            }
            waiting.extend(term.parts().into_iter().map(|part| (part, depth + 1)));
        }
        true
    }

    /// Walks from the outside in and gives up every term whose parts there is no room for.
    fn limit(&mut self) {
        let mut waiting = VecDeque::from([(self, 1)]);
        let mut nodes = 1;
        while let Some((term, depth)) = waiting.pop_front() {
            let parts = term.parts().len();
            if parts == 0 {
                continue;
            }
            if depth == DEEPEST_TERM || nodes + parts > MOST_TERM_NODES {
                *term = Self::unknown(GapReason::TermTooLarge, term.at);
                continue;
            }
            nodes += parts;
            waiting.extend(term.parts_mut().into_iter().map(|part| (part, depth + 1)));
        }
    }

    fn parts_mut(&mut self) -> Vec<&mut Self> {
        match &mut self.kind {
            TermKind::Unknown(_)
            | TermKind::Null
            | TermKind::Builtin(_)
            | TermKind::Parameter { .. }
            | TermKind::This
            | TermKind::Parent
            | TermKind::ValueOf(_) => Vec::new(),
            TermKind::Named { arguments, .. } => arguments.iter_mut().collect(),
            TermKind::ResultOf(Call { callee, arguments }) => {
                let receiver = match callee {
                    Callee::Path(_) => None,
                    Callee::Member { receiver, .. } => Some(&mut **receiver),
                };
                receiver.into_iter().chain(arguments).collect()
            }
            TermKind::Union(variants) => variants.iter_mut().collect(),
            TermKind::Class(term)
            | TermKind::Element(term)
            | TermKind::Awaited(term)
            | TermKind::Place { of: term, .. }
            | TermKind::Function { result: term }
            | TermKind::Member { receiver: term, .. } => vec![term],
            TermKind::Without { term, removed } => vec![term, removed],
            TermKind::Only { term, kept } => vec![term, kept],
            TermKind::AsContract { of, contract } => vec![of, contract],
        }
    }
}
