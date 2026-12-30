//! What a type holds that others are put into: the elements of a collection, what a promise gives.

use yw_code_model::evidence::StepKind;
use yw_code_model::gaps::GapReason;
use yw_code_model::reader::GraphReader;
use yw_code_model::terms::Origin;

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::trail::Trail;
use crate::values::{Foreign, Given, Value, ValueKind};

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// What a collection holds: what it is given as its argument. Which argument that is, and that
    /// the type is a collection at all, is certain only of a type of the language with one.
    pub fn element(
        &self,
        value: Value,
        origin: Origin,
        at: &Spot,
    ) -> Result<Vec<Value>, EngineError> {
        match &value.kind {
            ValueKind::Null => Ok(Vec::new()),
            ValueKind::Foreign(Foreign {
                given: Some(given),
                missing,
                ..
            }) => {
                let of_language = missing.is_none();
                let way = &value.trail;
                self.argument(given, of_language, way, StepKind::Element, origin, at)
            }
            ValueKind::Unknown(_) => Ok(vec![value]),
            ValueKind::Foreign(_)
            | ValueKind::Builtin(_)
            | ValueKind::Instance(_)
            | ValueKind::Itself(_)
            | ValueKind::Module(_)
            | ValueKind::Function { .. }
            | ValueKind::All(_) => {
                let detail = Some(value.kind.name());
                let gap = at.gap(GapReason::UnknownReceiver, detail);
                Ok(vec![Value::unknown(gap)])
            }
        }
    }

    /// What waiting for a value gives. A value that is no promise as far as is known may still be
    /// one of a type that says so elsewhere.
    pub fn awaited(
        &self,
        value: Value,
        origin: Origin,
        at: &Spot,
    ) -> Result<Vec<Value>, EngineError> {
        match &value.kind {
            ValueKind::Foreign(Foreign {
                given: Some(given),
                missing,
                ..
            }) => {
                let of_language = missing.is_none();
                let way = &value.trail;
                self.argument(given, of_language, way, StepKind::Awaited, origin, at)
            }
            ValueKind::Null | ValueKind::Unknown(_) => Ok(vec![value]),
            ValueKind::Foreign(_)
            | ValueKind::Builtin(_)
            | ValueKind::Instance(_)
            | ValueKind::Itself(_)
            | ValueKind::Module(_)
            | ValueKind::Function { .. }
            | ValueKind::All(_) => {
                let step = self.step(at, StepKind::Awaited, None, Origin::Assumed);
                let trail = value.trail.then(Trail::of(step));
                Ok(vec![Value::new(value.kind, trail)])
            }
        }
    }

    fn argument(
        &self,
        given: &Given,
        of_language: bool,
        way: &Trail,
        what: StepKind,
        origin: Origin,
        at: &Spot,
    ) -> Result<Vec<Value>, EngineError> {
        let is_certain = of_language && given.arguments.len() == 1;
        let origin = if is_certain { origin } else { Origin::Assumed };
        let way = way
            .clone()
            .then(Trail::of(self.step(at, what, None, origin)));
        let mut values = Vec::new();
        if let Some(argument) = given.arguments.first() {
            for value in self.evaluate(argument, &given.setting)? {
                values.push(value.behind(&way));
            }
        }
        Ok(values)
    }
}
