//! What a type holds that others are put into: the elements of a collection, what a promise gives.

use yw_code_model::evidence::StepKind;
use yw_code_model::gaps::GapReason;
use yw_code_model::reader::GraphReader;
use yw_code_model::terms::{Origin, Term, TermKind};

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::trail::Trail;
use crate::values::{Foreign, Given, Value, ValueKind};

/// What stands behind the first type of a row when it has any number of values of that type.
const ANY_NUMBER: &str = "...";

/// The type of Python whose values stand under keys. Going through it gives its keys, which are its
/// first argument.
const MAP: &str = "dict";

/// The types with several arguments that are known to hold the first one, by the names that the
/// languages give them.
const HOLDING_THE_FIRST: [&str; 16] = [
    "AsyncGenerator",
    "AsyncIterable",
    "AsyncIterableIterator",
    "AsyncIterator",
    "BTreeSet",
    "BinaryHeap",
    "Generator",
    "HashSet",
    "Iterable",
    "IterableIterator",
    "Iterator",
    "LinkedList",
    "Result",
    "Vec",
    "VecDeque",
    MAP,
];

/// The types at the places of a row.
enum Row<'v> {
    /// Each place has its own.
    Fixed(&'v [Term]),
    /// Any number of places have this one.
    Open(&'v Term),
}

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// What a collection holds: what it is given as its argument. That the type is a collection at all
    /// is certain only of a type of the language. Of several arguments it is the first one where the
    /// type is known for that, and otherwise it is not known which. Of a row with a type for each place
    /// it may be any of them.
    pub fn element(
        &self,
        value: Value,
        origin: Origin,
        at: &Spot,
    ) -> Result<Vec<Value>, EngineError> {
        if let ValueKind::Foreign(of) = &value.kind
            && let Some((row, given)) = row_of(of)
        {
            return match row {
                Row::Fixed(held) => self.held_in_row(held, given, &value.trail, origin, at),
                Row::Open(held) => {
                    let held = std::slice::from_ref(held);
                    self.held_in_row(held, given, &value.trail, origin, at)
                }
            };
        }
        match &value.kind {
            ValueKind::Null => Ok(Vec::new()),
            ValueKind::Foreign(
                of @ Foreign {
                    given: Some(given), ..
                },
            ) => {
                let is_first = HOLDING_THE_FIRST.contains(&of.written.as_str());
                if given.arguments.len() > 1 && !is_first {
                    return Ok(vec![nothing_known(&value, at)]);
                }
                let of_language = of.missing.is_none();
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
            | ValueKind::All(_) => Ok(vec![nothing_known(&value, at)]),
        }
    }

    /// What stands at one place of the values that a value gives one after the other, counted from 0.
    /// A collection that is no row holds the same at each of them. What stands in a map at a number may
    /// be a key as well as the value under it.
    pub fn place(
        &self,
        value: Value,
        place: u32,
        origin: Origin,
        at: &Spot,
    ) -> Result<Vec<Value>, EngineError> {
        if let ValueKind::Foreign(of) = &value.kind
            && let Some((Row::Fixed(held), given)) = row_of(of)
        {
            let place = usize::try_from(place).ok();
            let Some(held) = place.and_then(|place| held.get(place)) else {
                return Ok(vec![nothing_known(&value, at)]);
            };
            let held = std::slice::from_ref(held);
            return self.held_in_row(held, given, &value.trail, origin, at);
        }
        if matches!(&value.kind, ValueKind::Foreign(of) if of.written == MAP) {
            return Ok(vec![nothing_known(&value, at)]);
        }
        self.element(value, origin, at)
    }

    /// The types at some places of a row.
    fn held_in_row(
        &self,
        held: &[Term],
        given: &Given,
        way: &Trail,
        origin: Origin,
        at: &Spot,
    ) -> Result<Vec<Value>, EngineError> {
        let step = self.step(at, StepKind::Element, None, origin);
        let way = way.clone().then(Trail::of(step));
        let mut values = Vec::new();
        for one in held {
            let types = self.evaluate(one, &given.setting)?;
            values.extend(types.into_iter().map(|value| value.behind(&way)));
        }
        Ok(values)
    }

    /// What waiting for a value gives. A value that is no promise as far as is known may still be
    /// one of a type that says so elsewhere. Which of several arguments a promise gives is not known.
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
                if given.arguments.len() > 1 {
                    return Ok(vec![nothing_known(&value, at)]);
                }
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

/// The places of a tuple, with what it was given; none for any other type.
fn row_of(of: &Foreign) -> Option<(Row<'_>, &Given)> {
    // By these names the readers of the languages tell one.
    let is_row = of.missing.is_none()
        && (matches!(of.written.as_str(), "tuple" | "[_, _]") || of.written.starts_with('('));
    let given = of.given.as_deref().filter(|_| is_row)?;
    let row = match given.arguments.as_slice() {
        [own, more] if is_any_number(more) => Row::Open(own),
        held => Row::Fixed(held),
    };
    Some((row, given))
}

fn is_any_number(term: &Term) -> bool {
    matches!(
        &term.kind,
        TermKind::Named { path, .. } if path.candidates.is_empty() && path.written == ANY_NUMBER
    )
}

fn nothing_known(value: &Value, at: &Spot) -> Value {
    Value::unknown(at.gap(GapReason::UnknownReceiver, Some(value.kind.name())))
}
