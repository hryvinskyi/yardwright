//! The types of local variables, at the place in the text that was reached.
//!
//! The text is gone through in the order in which it runs. The caller says where a block opens and
//! closes, where ways part and meet, and where one ends early; what a variable is after that follows
//! from it.

#[cfg(test)]
#[path = "scopes_tests.rs"]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::terms::{MOST_TERM_NODES, Origin, Term, TermKind};

/// How many ways may lie inside each other. Deeper ones are not told apart: a variable that is given
/// a value there is not known until it is given another one, so that no value has to be carried out
/// through more ways than these.
const DEEPEST_WAYS: usize = 64;

/// How far outside a block its text can see and leave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// It sees the variables around it, and what ends in it ends for the way it stands on.
    Block,
    /// It sees the variables around it, and an early end in it ends nothing outside: a function
    /// written as a value.
    Closure,
    /// It sees no variable around it: a declared function.
    Function,
}

/// What a check leaves of the type of a variable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Narrowing {
    /// Everything but this part.
    Without(Term),
    /// Only this part.
    Only(Term),
}

/// The local variables that can be seen from the place that was reached, each with its type there.
///
/// A name may be any text that stands for one place of a value, such as `this.store` for a member
/// that a check narrows.
///
/// At the top of the body of a loop a variable has only what it had before the loop. A language whose
/// variables change their type has to widen there those that the body may change, with
/// [`Self::widen`].
#[derive(Debug, Default)]
pub struct Scopes {
    /// Every variable that was declared, in the order of the text.
    variables: Vec<Variable>,
    /// The variables of each name, the innermost last.
    names: HashMap<String, Vec<usize>>,
    blocks: Vec<Block>,
    /// For each function that the place is in, how many blocks are not seen from it.
    floors: Vec<usize>,
    /// What was changed on the ways that are still open.
    changes: Vec<Change>,
    ways: Vec<Ways>,
    /// How many blocks there were around each of the ways that are not told apart.
    deep: Vec<usize>,
}

#[derive(Debug)]
struct Variable {
    /// How many blocks are around it.
    depth: usize,
    term: Option<Term>,
}

#[derive(Debug)]
struct Block {
    reach: Reach,
    names: Vec<String>,
}

#[derive(Debug)]
struct Change {
    variable: usize,
    before: Option<Term>,
    /// Whether it got a value, and was not only checked.
    given: bool,
}

/// A place where ways part, or a body that may run any number of times.
#[derive(Debug)]
struct Ways {
    kind: WaysKind,
    /// How many changes there were before it.
    since: usize,
    /// How many blocks there were around it.
    depth: usize,
}

#[derive(Debug)]
enum WaysKind {
    Fork(Fork),
    Loop {
        /// Everything that a variable is given in the body.
        given: BTreeMap<usize, Vec<Term>>,
    },
}

#[derive(Debug, Default)]
struct Fork {
    /// Whether one of the ways has begun.
    begun: bool,
    /// Whether the present way ended early.
    ends: bool,
    /// Whether any way did.
    ended: bool,
    /// How many ways got to their end.
    arrived: usize,
    /// What the ways that did made of the variables that they changed.
    outcomes: BTreeMap<usize, Vec<Outcome>>,
}

/// What one way made of a variable.
#[derive(Debug)]
struct Outcome {
    /// Its number among the ways that arrived.
    way: usize,
    term: Option<Term>,
    given: bool,
}

impl Scopes {
    /// No variable.
    pub fn new() -> Self {
        Self::default()
    }

    /// Opens a block.
    pub fn open(&mut self, reach: Reach) {
        if reach == Reach::Function {
            self.floors.push(self.blocks.len());
        }
        self.blocks.push(Block {
            reach,
            names: Vec::new(),
        });
    }

    /// Closes the innermost block and forgets its variables.
    pub fn close(&mut self) {
        let Some(block) = self.blocks.pop() else {
            return;
        };
        if block.reach == Reach::Function {
            self.floors.pop();
        }
        for name in block.names {
            if let Some(variables) = self.names.get_mut(&name) {
                variables.pop();
            }
        }
    }

    /// Declares a variable in the innermost block. One without a type has none until it is assigned.
    pub fn bind(&mut self, name: &str, term: Option<Term>) {
        let variable = self.variables.len();
        let depth = self.blocks.len();
        self.variables.push(Variable { depth, term: None });
        self.names
            .entry(name.to_owned())
            .or_default()
            .push(variable);
        if let Some(block) = self.blocks.last_mut() {
            block.names.push(name.to_owned());
        }
        let Some(term) = term else { return };
        if self.deep.last().is_some_and(|around| depth > *around) {
            // Only the block that it is in can see it.
            self.set(variable, Some(term));
        } else {
            self.give(variable, term);
        }
    }

    /// Gives a variable another value.
    pub fn assign(&mut self, name: &str, term: Term) {
        if let Some(variable) = self.find(name) {
            self.give(variable, term);
        }
    }

    /// Takes over what a check says of a variable, for the rest of the way.
    pub fn narrow(&mut self, name: &str, narrowing: Narrowing, at: Option<Span>) {
        if !self.deep.is_empty() {
            return;
        }
        let Some(variable) = self.find(name) else {
            return;
        };
        let Some(term) = self.term(variable).cloned().map(Box::new) else {
            return;
        };
        let kind = match narrowing {
            Narrowing::Without(removed) => TermKind::Without {
                term,
                removed: Box::new(removed),
            },
            Narrowing::Only(kept) => TermKind::Only {
                term,
                kept: Box::new(kept),
            },
        };
        let term = Term::new(kind, at, Origin::Declared);
        self.change(variable, Some(term), false);
    }

    /// Something that comes later in the text, or that the text does not show, may have given a
    /// variable any value by now: at the top of a loop, or where ways meet that the caller does not
    /// follow. It keeps what it has as one of the types that it may be of. As with a check, nothing
    /// is given to it: past the place where ways meet it is again what they made of it.
    pub fn widen(&mut self, name: &str) {
        if !self.knows(name) {
            self.bind(name, None);
        }
        if let Some(variable) = self.find(name) {
            self.doubt(variable);
        }
    }

    /// The same for every variable that is seen from here.
    pub fn widen_all(&mut self) {
        let seen: BTreeSet<usize> = self
            .names
            .keys()
            .filter_map(|name| self.find(name))
            .collect();
        for variable in seen {
            self.doubt(variable);
        }
    }

    /// Whether the ways lie so deep in each other that they are not told apart. A value given there is
    /// not known, whichever way it was given on.
    pub fn is_deep(&self) -> bool {
        !self.deep.is_empty()
    }

    /// Whether a variable of this name is seen from here.
    pub fn knows(&self, name: &str) -> bool {
        self.find(name).is_some()
    }

    /// The type that a variable has here; none when no variable of this name is seen or it was given
    /// no value yet.
    pub fn get(&self, name: &str) -> Option<&Term> {
        self.term(self.find(name)?)
    }

    /// Ways part here. Each begins with [`Self::branch`].
    pub fn fork(&mut self) {
        self.part(WaysKind::Fork(Fork::default()));
    }

    /// The next of the ways begins, with what each variable was where they parted. A way that does
    /// nothing is one too, as when a check has no other branch.
    pub fn branch(&mut self) {
        if self.deep.is_empty() {
            self.finish_way();
        }
    }

    /// The ways meet. A variable is now what any of those made it that got here. When none did, what
    /// follows is not reached, and the way around them ends as well.
    pub fn join(&mut self) {
        if self.deep.pop().is_some() {
            return;
        }
        self.finish_way();
        let Some(ways) = self.ways.pop() else { return };
        let WaysKind::Fork(fork) = ways.kind else {
            return;
        };
        if fork.arrived == 0 {
            self.leave();
            return;
        }
        for (variable, outcomes) in fork.outcomes {
            let given = outcomes.iter().any(|outcome| outcome.given);
            if !given && !fork.ended {
                // What was checked on one way is not checked on the others.
                continue;
            }
            let before = self.term(variable).cloned();
            let untouched = (0..fork.arrived)
                .find(|way| outcomes.get(*way).is_none_or(|outcome| outcome.way != *way));
            let mut terms: Vec<Option<Term>> =
                outcomes.into_iter().map(|outcome| outcome.term).collect();
            if let Some(way) = untouched {
                terms.insert(way, before);
            }
            let term = any_of(terms.into_iter().flatten());
            self.change(variable, term, given);
        }
    }

    /// The present way ends here, as by a return: what it did is of no matter where ways meet.
    pub fn leave(&mut self) {
        if !self.deep.is_empty() {
            return;
        }
        let Some(ways) = self.ways.last_mut() else {
            return;
        };
        let opened = self.blocks.get(ways.depth..).unwrap_or_default();
        if opened.iter().any(|block| block.reach != Reach::Block) {
            return;
        }
        if let WaysKind::Fork(fork) = &mut ways.kind {
            fork.ends = true;
        }
    }

    /// The body of a loop begins, which may run any number of times.
    pub fn enter_loop(&mut self) {
        self.part(WaysKind::Loop {
            given: BTreeMap::new(),
        });
    }

    /// The body of a loop ends. A variable is now what it was before, or anything that the body gives
    /// it.
    pub fn leave_loop(&mut self) {
        if self.deep.pop().is_some() {
            return;
        }
        let Some(ways) = self.ways.pop() else { return };
        self.take_back(&ways);
        if let WaysKind::Loop { given } = ways.kind {
            for (variable, terms) in given {
                let before = self.term(variable).cloned();
                let term = any_of(before.into_iter().chain(terms));
                self.change(variable, term, true);
            }
        }
    }

    fn part(&mut self, kind: WaysKind) {
        let depth = self.blocks.len();
        if self.ways.len() == DEEPEST_WAYS {
            self.deep.push(depth);
            return;
        }
        self.ways.push(Ways {
            kind,
            since: self.changes.len(),
            depth,
        });
    }

    /// Keeps what the present way made of the variables, and begins another one.
    fn finish_way(&mut self) {
        let Some(mut ways) = self.ways.pop() else {
            return;
        };
        let outcomes = self.take_back(&ways);
        if let WaysKind::Fork(fork) = &mut ways.kind {
            if !fork.begun {
                fork.begun = true;
            } else if fork.ends {
                fork.ended = true;
            } else {
                for (variable, (term, given)) in outcomes {
                    let way = fork.arrived;
                    let outcome = Outcome { way, term, given };
                    fork.outcomes.entry(variable).or_default().push(outcome);
                }
                fork.arrived += 1;
            }
            fork.ends = false;
        }
        self.ways.push(ways);
    }

    /// Takes back every change since ways parted. Tells what each variable that can be seen where
    /// they meet was in the end, and whether it was given that.
    fn take_back(&mut self, ways: &Ways) -> BTreeMap<usize, (Option<Term>, bool)> {
        let mut ends = BTreeMap::new();
        while self.changes.len() > ways.since {
            let Some(change) = self.changes.pop() else {
                break;
            };
            let Some(variable) = self.variables.get_mut(change.variable) else {
                continue;
            };
            let end = std::mem::replace(&mut variable.term, change.before);
            if variable.depth <= ways.depth {
                let kept = ends.entry(change.variable).or_insert((end, false));
                kept.1 |= change.given;
            }
        }
        ends
    }

    fn doubt(&mut self, variable: usize) {
        let before = self.term(variable).cloned();
        let doubt = Term::unknown(GapReason::UnknownReceiver, None);
        let term = any_of(before.into_iter().chain([doubt]));
        self.change(variable, term, false);
    }

    fn find(&self, name: &str) -> Option<usize> {
        let variable = *self.names.get(name)?.last()?;
        let hidden = self.floors.last().copied();
        let depth = self.variables.get(variable)?.depth;
        hidden
            .is_none_or(|hidden| depth > hidden)
            .then_some(variable)
    }

    fn term(&self, variable: usize) -> Option<&Term> {
        self.variables.get(variable)?.term.as_ref()
    }

    fn give(&mut self, variable: usize, term: Term) {
        let term = if self.deep.is_empty() {
            term
        } else {
            Term::unknown(GapReason::TermTooLarge, term.at)
        };
        let depth = self.variables.get(variable).map_or(0, |own| own.depth);
        for ways in self.ways.iter_mut().filter(|ways| depth <= ways.depth) {
            if let WaysKind::Loop { given } = &mut ways.kind {
                let terms = given.entry(variable).or_default();
                // One more than a type can hold says that they are too many.
                if terms.len() <= MOST_TERM_NODES && !terms.contains(&term) {
                    terms.push(term.clone());
                }
            }
        }
        self.change(variable, Some(term), true);
    }

    fn change(&mut self, variable: usize, term: Option<Term>, given: bool) {
        let before = self.set(variable, term);
        if !self.ways.is_empty() {
            self.changes.push(Change {
                variable,
                before,
                given,
            });
        }
    }

    fn set(&mut self, variable: usize, term: Option<Term>) -> Option<Term> {
        let own = self.variables.get_mut(variable)?;
        std::mem::replace(&mut own.term, term)
    }
}

/// The type of a value that has one of these.
fn any_of(terms: impl Iterator<Item = Term>) -> Option<Term> {
    let mut variants: Vec<Term> = Vec::new();
    for term in terms {
        let parts = if let TermKind::Union(parts) = term.kind {
            parts
        } else {
            vec![term]
        };
        for part in parts {
            // One more than a type can hold says that they are too many.
            if variants.len() <= MOST_TERM_NODES && !variants.contains(&part) {
                variants.push(part);
            }
        }
    }
    let first = variants.pop()?;
    if variants.is_empty() {
        return Some(first);
    }
    variants.push(first);
    Some(Term::new(TermKind::Union(variants), None, Origin::Declared))
}
