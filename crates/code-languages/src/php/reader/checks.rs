//! What a condition says of the variables in it.

use yw_code_model::terms::TermKind;

use super::values::Value;
use super::{Reader, terms};
use crate::parts::checks::{Check, Checks};
use crate::parts::scopes::Narrowing;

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
