//! What a condition says of the variables in it.

use yw_code_model::place::Span;
use yw_code_model::terms::Term;

use super::scopes::Narrowing;
use super::terms;

/// A condition that says more of variables than this is not followed further.
const MOST_CHECKS: usize = 32;

/// What a check says of one variable.
#[derive(Debug, Clone)]
pub struct Check<'t> {
    /// The variable.
    pub name: &'t str,
    /// What is left of its type.
    pub narrowing: Narrowing,
    /// Where the check stands.
    pub at: Span,
}

/// What a value says of variables by being true, and by being false.
#[derive(Debug, Clone, Default)]
pub struct Checks<'t> {
    /// What holds when the value is true.
    pub when_true: Vec<Check<'t>>,
    /// What holds when it is false.
    pub when_false: Vec<Check<'t>>,
}

impl<'t> Checks<'t> {
    /// A check that is known to hold only when the value is true.
    pub fn when_true(check: Check<'t>) -> Self {
        Self {
            when_true: vec![check],
            when_false: Vec::new(),
        }
    }

    /// The same said by the opposite.
    pub fn turned(self) -> Self {
        Self {
            when_true: self.when_false,
            when_false: self.when_true,
        }
    }

    /// A check that a variable is of a type.
    pub fn is(name: Option<&'t str>, term: Term, at: Span) -> Self {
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
    pub fn is_set(name: Option<&'t str>, at: Span) -> Self {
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
    pub fn beside(mut self, other: Self) -> Self {
        self.when_true = both(self.when_true, other.when_true);
        self.when_false = both(self.when_false, other.when_false);
        self
    }

    /// What two conditions say that both have to be true.
    pub fn and(self, other: Self) -> Self {
        Self {
            when_true: both(self.when_true, other.when_true),
            when_false: either(self.when_false, other.when_false),
        }
    }

    /// The same for an assertion, which a program may be run without.
    pub fn assumed(self) -> Vec<Check<'t>> {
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
