//! What a condition says of the variables in it.

use super::values::Value;
use super::{Reader, terms};
use crate::parts::checks::{Check, Checks};
use crate::parts::scopes::Narrowing;
use crate::typescript::outline::Kind;
use crate::typescript::written::Fixed;

impl<'t> Reader<'t, '_> {
    /// What a value says of variables when it is used as a condition.
    pub(super) fn checks(&self, value: &Value<'t>) -> Checks<'t> {
        let truth = value.place.map(|name| {
            let at = value.at;
            let narrowing = Narrowing::Without(terms::falsy(at));
            Checks::when_true(Check {
                name,
                narrowing,
                at,
            })
        });
        truth.unwrap_or_default().beside(value.checks.clone())
    }

    /// The checks of a condition that hold behind another one. One of a variable that the other one
    /// gives a new value to says nothing any more.
    pub(super) fn still_holding(&self, mut checks: Checks<'t>, since: usize) -> Checks<'t> {
        let holds = |check: &Check<'t>| {
            let changed = self.changed.get(check.name);
            changed.is_none_or(|changed| *changed < since)
        };
        checks.when_true.retain(holds);
        checks.when_false.retain(holds);
        checks
    }

    /// The other way out of a condition that ends with its left side.
    pub(super) fn next_way(&mut self, checks: Vec<Check<'t>>) {
        self.scopes.branch();
        self.apply(checks);
    }

    /// Takes over what a condition says, for the rest of the way.
    pub(super) fn apply(&mut self, checks: Vec<Check<'t>>) {
        for check in checks {
            let id = self.lookup(check.name, false);
            let own = id.and_then(|id| self.outline.binding(id));
            if !own.is_some_and(|own| matches!(own.kind, Kind::Variable) && self.is_in_sight(own)) {
                continue;
            }
            if self.scopes.get(check.name).is_none() {
                self.scopes.widen(check.name);
            }
            self.scopes
                .narrow(check.name, check.narrowing, Some(check.at));
        }
    }

    /// What a comparison with a value that is written out says.
    pub(super) fn compared(
        &mut self,
        operator: &str,
        one: &Value<'t>,
        other: &Value<'t>,
    ) -> Checks<'t> {
        let (value, literal) = match (one.fixed, other.fixed) {
            (_, Some(literal)) => (one, literal),
            (Some(literal), None) => (other, literal),
            (None, None) => return Checks::default(),
        };
        let at = value.at;
        let is_exact = matches!(operator, "===" | "!==");
        let equal = match literal {
            Fixed::Text(kind) if value.kind_of.is_some() => match kind {
                "string" | "number" | "boolean" | "symbol" | "bigint" => {
                    Checks::is(value.kind_of, terms::builtin(kind, at), at)
                }
                "undefined" => Checks::is(value.kind_of, terms::null(at), at),
                _ => Checks::default(),
            },
            Fixed::Null if is_exact => Checks::is(value.place, terms::null(at), at),
            // What is only equal to `null` may be something else that is empty.
            Fixed::Null => Checks::is_set(value.place, at).turned(),
            // What a condition says by being true.
            Fixed::True if is_exact => value.checks.clone(),
            Fixed::False if is_exact => value.checks.clone().turned(),
            Fixed::Text(_) | Fixed::Number(_) | Fixed::True | Fixed::False => Checks::default(),
        };
        let by_tag = value.tag.map(|tag| self.told_by_tag(tag, &[literal]));
        let equal = equal.beside(by_tag.unwrap_or_default());
        if operator.starts_with('!') {
            equal.turned()
        } else {
            equal
        }
    }
}
