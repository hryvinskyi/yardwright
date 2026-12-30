//! What a condition says of the variables in it.

use yw_code_model::place::Span;
use yw_code_model::terms::{Term, TermKind};

use super::values::Value;
use super::{Reader, terms};
use crate::parts::scopes::Narrowing;

/// A condition that says more of variables than this is not followed further.
const MOST_CHECKS: usize = 32;

/// What a check says of one variable.
#[derive(Debug, Clone)]
pub(super) struct Check<'t> {
    name: &'t str,
    narrowing: Narrowing,
    /// Where the check stands.
    at: Span,
}

/// What a value says of variables by being true, and by being false.
#[derive(Debug, Clone, Default)]
pub(super) struct Checks<'t> {
    pub(super) when_true: Vec<Check<'t>>,
    pub(super) when_false: Vec<Check<'t>>,
}

impl<'t> Checks<'t> {
    fn when_true(check: Check<'t>) -> Self {
        Self {
            when_true: vec![check],
            when_false: Vec::new(),
        }
    }

    /// The same said by the opposite.
    pub(super) fn turned(self) -> Self {
        Self {
            when_true: self.when_false,
            when_false: self.when_true,
        }
    }

    /// A check that a variable is of a type.
    pub(super) fn is(name: Option<&'t str>, term: Term, at: Span) -> Self {
        let Some(name) = name else {
            return Self::default();
        };
        let check = |narrowing| {
            vec![Check {
                name,
                narrowing,
                at,
            }]
        };
        Self {
            when_true: check(Narrowing::Only(term.clone())),
            when_false: check(Narrowing::Without(term)),
        }
    }

    /// Being true says that a variable is there and is no `null`.
    pub(super) fn is_set(name: Option<&'t str>, at: Span) -> Self {
        name.map(|name| {
            let narrowing = Narrowing::Without(terms::null(at));
            Self::when_true(Check {
                name,
                narrowing,
                at,
            })
        })
        .unwrap_or_default()
    }

    /// Both say what they say.
    pub(super) fn beside(mut self, other: Self) -> Self {
        self.when_true = both(self.when_true, other.when_true);
        self.when_false = both(self.when_false, other.when_false);
        self
    }

    /// What two conditions say that both have to be true.
    pub(super) fn and(self, other: Self) -> Self {
        Self {
            when_true: both(self.when_true, other.when_true),
            when_false: either(self.when_false, other.when_false),
        }
    }

    /// The same for an assertion, which a program may be run without.
    pub(super) fn assumed(self) -> Vec<Check<'t>> {
        let checks = self.when_true.into_iter();
        checks
            .filter_map(|check| match check.narrowing {
                Narrowing::Only(term) => Some(Check {
                    narrowing: Narrowing::Only(terms::assumed(term)),
                    ..check
                }),
                Narrowing::Without(_) => None,
            })
            .collect()
    }
}

fn both<'t>(mut one: Vec<Check<'t>>, other: Vec<Check<'t>>) -> Vec<Check<'t>> {
    one.extend(other);
    one.truncate(MOST_CHECKS);
    one
}

/// What holds when one of two conditions does: only that a variable is of one of two types, when
/// that is all that either says.
fn either<'t>(one: Vec<Check<'t>>, other: Vec<Check<'t>>) -> Vec<Check<'t>> {
    let ([first], [second]) = (one.as_slice(), other.as_slice()) else {
        return Vec::new();
    };
    let (Narrowing::Only(kept), Narrowing::Only(more)) = (&first.narrowing, &second.narrowing)
    else {
        return Vec::new();
    };
    if first.name != second.name {
        return Vec::new();
    }
    let kept = terms::union([kept.clone(), more.clone()], first.at);
    kept.map(|kept| Check {
        narrowing: Narrowing::Only(kept),
        ..first.clone()
    })
    .into_iter()
    .collect()
}

impl<'t> Reader<'t, '_> {
    /// What a value says of variables when it is used as a condition.
    pub(super) fn checks(&self, value: Value<'t>) -> Checks<'t> {
        let truth = value.place.map(|name| {
            let at = value.at;
            let narrowing = Narrowing::Without(terms::falsy(at));
            Checks::when_true(Check {
                name,
                narrowing,
                at,
            })
        });
        truth.unwrap_or_default().beside(value.checks)
    }

    /// The checks of a condition that hold behind another one. One of a variable that the other one
    /// gives a new value to says nothing any more.
    pub(super) fn still_holding(&self, mut checks: Checks<'t>, since: usize) -> Checks<'t> {
        let holds = |check: &Check<'t>| {
            let given = self.given.get(check.name);
            given.is_none_or(|given| *given < since)
        };
        checks.when_true.retain(holds);
        checks.when_false.retain(holds);
        checks
    }

    /// Takes over what a condition says, for the rest of the way.
    pub(super) fn apply(&mut self, checks: Vec<Check<'t>>) {
        for check in checks {
            if self.is_out_of_sight(check.name) {
                continue;
            }
            if self.scopes.get(check.name).is_none() {
                let term = self.type_of_variable(check.name, check.at);
                if term.kind == TermKind::This {
                    if matches!(check.narrowing, Narrowing::Without(_)) {
                        // The present object is always there.
                        continue;
                    }
                    self.set(check.name, term);
                } else {
                    self.scopes.widen(check.name);
                }
            }
            self.scopes
                .narrow(check.name, check.narrowing, Some(check.at));
        }
    }

    /// What a comparison with a value that is written out says.
    pub(super) fn compared(&self, operator: &str, left: Value<'t>, right: Value<'t>) -> Checks<'t> {
        let (value, literal) = if right.is_written {
            (left, right)
        } else if left.is_written {
            (right, left)
        } else {
            return Checks::default();
        };
        let at = value.at;
        let is_null = literal.term.kind == TermKind::Null;
        let is_true = matches!(&literal.term.kind, TermKind::Builtin(own) if own == "true");
        // What a value says by being true says nothing of whether it is `null`.
        let truth = if is_null {
            Checks::default()
        } else {
            value.checks
        };
        match operator {
            "===" if is_true => truth,
            "!==" if is_true => truth.turned(),
            "===" => Checks::is(value.place, literal.term, at).beside(truth.turned()),
            "!==" => Checks::is(value.place, literal.term, at)
                .turned()
                .beside(truth),
            // What is only equal to `null` may be something else that is empty.
            "==" if is_null => Checks::is_set(value.place, at).turned(),
            "!=" | "<>" if is_null => Checks::is_set(value.place, at),
            _ => Checks::default(),
        }
    }
}
