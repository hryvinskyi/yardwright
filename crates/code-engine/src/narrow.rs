//! What a check leaves of the types that a value may have.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_code_model::evidence::StepKind;
use yw_code_model::facts::SupertypeRole;
use yw_code_model::reader::{DeclarationRow, GraphReader};
use yw_code_model::terms::Origin;

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::trail::Trail;
use crate::values::{Value, ValueKind};
use crate::wanted::is_contract;

/// How one type stands to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    /// It is the other, or stands under it.
    Under,
    /// Everything above it is known, and the other is not there.
    Apart,
    /// Something above it is not known.
    Unknown,
}

const EVERY_ROLE: [SupertypeRole; 3] = [
    SupertypeRole::Extends,
    SupertypeRole::Implements,
    SupertypeRole::Mixes,
];

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// The types without those that a check takes away. Only what surely stands under a type that
    /// is surely meant goes.
    pub fn without(
        &self,
        values: Vec<Value>,
        removed: &[Value],
        origin: Origin,
        at: &Spot,
    ) -> Result<Vec<Value>, EngineError> {
        let mut left = Vec::new();
        for value in values {
            let mut goes = false;
            for one in removed {
                goes |= one.trail.is_firm()
                    && one.trail.conditions.is_empty()
                    && self.standing(&value.kind, &one.kind)? == Standing::Under;
            }
            if !goes {
                left.push(self.narrowed(value, origin, at));
            }
        }
        Ok(left)
    }

    /// The types of which a check says that they are one of these too. What the value was before
    /// stays only where it says more than the check does.
    pub fn only(
        &self,
        values: &[Value],
        kept: &[Value],
        origin: Origin,
        at: &Spot,
    ) -> Result<Vec<Value>, EngineError> {
        let mut left = Vec::new();
        for one in kept {
            let before = left.len();
            for value in values {
                let both = self.both(value, one)?;
                left.extend(both.map(|both| self.narrowed(both, origin, at)));
            }
            if left.len() == before {
                left.push(self.narrowed(one.clone(), origin, at));
            }
        }
        Ok(left)
    }

    /// What a value is when it was this and a check says that it is that; none when it cannot be.
    fn both(&self, value: &Value, checked: &Value) -> Result<Option<Value>, EngineError> {
        if let Some(gap) = checked.kind.gap() {
            let mut value = value.clone();
            value.trail.gaps.push(gap.clone());
            return Ok(Some(value));
        }
        if matches!(value.kind, ValueKind::Null) || matches!(checked.kind, ValueKind::Null) {
            return Ok((value.kind.key() == checked.kind.key()).then(|| value.clone()));
        }
        match self.standing(&value.kind, &checked.kind)? {
            Standing::Under => return Ok(Some(value.clone())),
            Standing::Unknown => return Ok(Some(checked.clone())),
            Standing::Apart => {}
        }
        if self.standing(&checked.kind, &value.kind)? != Standing::Apart {
            return Ok(Some(checked.clone()));
        }
        let (Some(mut parts), Some(more)) = (declared(value), declared(checked)) else {
            return Ok(Some(checked.clone()));
        };
        let may_be_both = parts.iter().chain(&more).any(
            |part| matches!(&part.kind, ValueKind::Instance(of) if is_contract(of.row.declaration.kind)),
        );
        if !may_be_both {
            return Ok(Some(checked.clone()));
        }
        parts.extend(more);
        Ok(Some(Value::new(ValueKind::All(parts), Trail::default())))
    }

    fn narrowed(&self, value: Value, origin: Origin, at: &Spot) -> Value {
        let step = self.step(at, StepKind::Narrowed, None, origin);
        Value::new(value.kind, value.trail.then(Trail::of(step)))
    }

    fn standing(&self, one: &ValueKind, other: &ValueKind) -> Result<Standing, EngineError> {
        let is_the_same = if let (ValueKind::Foreign(one), ValueKind::Foreign(other)) = (one, other)
        {
            one.is_one_of(other)
        } else {
            one.key() == other.key()
        };
        if is_the_same {
            return Ok(Standing::Under);
        }
        if let ValueKind::All(parts) = one {
            let mut standing = Standing::Apart;
            for part in parts {
                match self.standing(&part.kind, other)? {
                    Standing::Under => return Ok(Standing::Under),
                    Standing::Unknown => standing = Standing::Unknown,
                    Standing::Apart => {}
                }
            }
            return Ok(standing);
        }
        if let (ValueKind::Instance(of), ValueKind::Instance(above)) = (one, other) {
            let standing = self.standing_of(&of.row, &above.row)?;
            // Without arguments the other one stands for all that it may be given. With some, they
            // may be others than those of this one.
            return Ok(match standing {
                Standing::Under if above.given.is_some() => Standing::Unknown,
                Standing::Under | Standing::Apart | Standing::Unknown => standing,
            });
        }
        Ok(Standing::Apart)
    }

    /// Whether two values are surely of one and the same type.
    pub fn are_the_same(&self, one: &[Value], other: &[Value]) -> Result<bool, EngineError> {
        let ([one], [other]) = (one, other) else {
            return Ok(false);
        };
        Ok(one.trail.is_firm()
            && other.trail.is_firm()
            && self.standing(&one.kind, &other.kind)? == Standing::Under
            && self.standing(&other.kind, &one.kind)? == Standing::Under)
    }

    fn standing_of(
        &self,
        row: &Arc<DeclarationRow>,
        above: &DeclarationRow,
    ) -> Result<Standing, EngineError> {
        let mut standing = Standing::Apart;
        let mut seen = BTreeSet::new();
        let mut waiting = vec![Arc::clone(row)];
        while let Some(row) = waiting.pop() {
            if row.id() == above.id() {
                return Ok(Standing::Under);
            }
            if !seen.insert(row.id()) {
                continue;
            }
            if !self.takes_a_step() {
                return Ok(Standing::Unknown);
            }
            let mut next = self.above(&row, &EVERY_ROLE)?;
            next.join(self.contracts_given(&row)?);
            if !next.missing.is_empty() {
                standing = Standing::Unknown;
            }
            for lead in next.found {
                if lead.trail.is_firm() && lead.trail.conditions.is_empty() {
                    waiting.push(lead.row);
                } else {
                    standing = Standing::Unknown;
                }
            }
        }
        Ok(standing)
    }
}

/// The types that a value is known to be of, when all of them are declared ones.
fn declared(value: &Value) -> Option<Vec<Value>> {
    let whole = std::slice::from_ref(value);
    let parts = value.kind.parts();
    let types = if parts.is_empty() { whole } else { parts };
    if !types
        .iter()
        .all(|one| matches!(one.kind, ValueKind::Instance(_)))
    {
        return None;
    }
    if parts.is_empty() {
        return Some(whole.to_vec());
    }
    let parts = parts.iter().cloned();
    Some(parts.map(|part| part.behind(&value.trail)).collect())
}
