//! The types that calling or reading a declaration gives.

use std::sync::Arc;

use yw_code_model::evidence::StepKind;
use yw_code_model::facts::DeclarationKind;
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::reader::{DeclarationRow, GraphReader};
use yw_code_model::terms::{Origin, Term, TermKind};

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::trail::{Lead, Leads, Missing, Trail};
use crate::types::as_type;
use crate::values::{DeclaredType, Given, Setting, Value, ValueKind};
use crate::wanted::{Wanted, holds_a_value};

/// What is done with a declaration.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Using<'q> {
    /// It is called, with the types that the call gives to its parameters.
    Calling(Option<&'q Arc<Given>>),
    Reading,
}

/// A member that is taken of a value.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Taken<'q> {
    pub receiver: &'q Term,
    pub name: &'q str,
    pub wanted: Wanted,
    /// How firmly the text says that it is taken.
    pub origin: Origin,
}

/// Where a member leads that is taken of one of the types of a value.
pub(crate) struct MemberOf {
    pub receiver: Value,
    pub leads: Leads,
}

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// Where a member of a value leads, for each type that the value may have. The absence of a
    /// value has no members, and says nothing of them.
    pub fn member_of(
        &self,
        taken: Taken<'_>,
        setting: &Setting,
        at: &Spot,
    ) -> Result<Vec<MemberOf>, EngineError> {
        let mut all = Vec::new();
        for value in self.evaluate(taken.receiver, setting)? {
            if matches!(value.kind, ValueKind::Null) {
                continue;
            }
            let leads = self.member(&value, taken, at)?;
            all.push(MemberOf {
                receiver: value,
                leads,
            });
        }
        if all.is_empty() {
            let detail = Some(format!("null::{}", taken.name));
            let missing = Missing::of(at.gap(GapReason::UnresolvedName, detail));
            all.push(MemberOf {
                receiver: Value::new(ValueKind::Null, Trail::default()),
                leads: Leads::lacking(missing),
            });
        }
        Ok(all)
    }

    pub fn use_member(
        &self,
        taken: Taken<'_>,
        using: Using<'_>,
        setting: &Setting,
        at: &Spot,
    ) -> Result<Vec<Value>, EngineError> {
        // What a type extends is named to run its member for the same object.
        let same_object = if matches!(taken.receiver.kind, TermKind::Parent) {
            let this = self.this(setting, at, taken.origin)?;
            this.into_iter().next().map(|value| value.kind)
        } else {
            None
        };
        let mut values = Vec::new();
        for member in self.member_of(taken, setting, at)? {
            // A function without code here is itself what runs when it is called.
            if member.leads.is_silent()
                && matches!(member.receiver.kind, ValueKind::Function { .. })
            {
                match using {
                    Using::Reading => values.push(member.receiver),
                    Using::Calling(_) => {
                        values.extend(self.call(member.receiver, at, taken.origin)?);
                    }
                }
                continue;
            }
            let this = same_object
                .clone()
                .unwrap_or_else(|| member.receiver.kind.as_this());
            values.extend(self.use_all(member.leads, using, Some(this), at, taken.origin)?);
        }
        Ok(values)
    }

    /// What using each of the finds gives, and what is not known beside them.
    pub fn use_all(
        &self,
        leads: Leads,
        using: Using<'_>,
        this: Option<ValueKind>,
        at: &Spot,
        origin: Origin,
    ) -> Result<Vec<Value>, EngineError> {
        let leads = leads.in_doubt(at);
        let mut values = Vec::new();
        for lead in leads.modules {
            let module = ValueKind::Module(lead.module);
            values.push(match using {
                Using::Reading => Value::new(module, lead.trail),
                Using::Calling(_) => {
                    Value::unknown(at.gap(GapReason::UnknownReceiver, Some(module.name())))
                }
            });
        }
        for lead in leads.found {
            values.extend(self.used(lead, using, this.clone(), at, origin)?);
        }
        for missing in leads.missing {
            let mut gap = missing.gap;
            // That no code here gives the member says nothing of what the member gives.
            if gap.reason == GapReason::MemberNotHere {
                gap.reason = GapReason::UnknownReceiver;
            }
            values.push(Value::unknown(gap));
        }
        Ok(values)
    }

    /// The type that a variant belongs to.
    pub fn of_variant(
        &self,
        variant: Arc<DeclarationRow>,
        way: Trail,
        at: &Spot,
        origin: Origin,
    ) -> Result<Value, EngineError> {
        let Some(row) = self.holder(Some(variant.id()))? else {
            return Ok(Value::unknown(at.gap(GapReason::UnknownReceiver, None)));
        };
        let step = self.step(at, StepKind::Result, Some(&row), origin);
        let of = DeclaredType {
            variant: Some(variant),
            ..DeclaredType::bare(row)
        };
        Ok(Value::new(
            ValueKind::Instance(of),
            way.then(Trail::of(step)),
        ))
    }

    /// The types that using a declaration gives.
    pub fn used(
        &self,
        lead: Lead,
        using: Using<'_>,
        this: Option<ValueKind>,
        at: &Spot,
        origin: Origin,
    ) -> Result<Vec<Value>, EngineError> {
        use DeclarationKind::{
            Alias, Constant, Enum, Field, Function, Implementation, Interface, Method, Module,
            Other, Trait, Type, Variant,
        };
        let Lead { row, mut trail } = lead;
        // What its text says of a call is all that is known, and another one may be called.
        let origin = match using {
            Using::Reading => origin,
            Using::Calling(_) if row.declaration.rebound => Origin::Assumed,
            Using::Calling(_) => origin,
        };
        // What a field is stated to hold covers every value that it is given.
        if matches!(using, Using::Reading) && !holds_a_value(row.declaration.kind) {
            trail.by_name_of(&row);
        }
        let given = |to: &Arc<DeclarationRow>| {
            trail
                .clone()
                .then(Trail::of(self.step(at, StepKind::Result, Some(to), origin)))
        };
        match row.declaration.kind {
            Type | Interface | Trait | Enum => Ok(vec![match using {
                Using::Calling(arguments) => {
                    let way = given(&row);
                    let of = DeclaredType {
                        given: arguments.cloned(),
                        ..DeclaredType::bare(row)
                    };
                    Value::new(ValueKind::Instance(of), way)
                }
                Using::Reading => Value::new(ValueKind::Itself(DeclaredType::bare(row)), trail),
            }]),
            Alias => {
                let arguments = match using {
                    Using::Calling(arguments) => arguments.cloned(),
                    Using::Reading => None,
                };
                let named = self.named_by(&row, arguments, at)?;
                let way = given(&row);
                Ok(named
                    .into_iter()
                    .map(|value| match using {
                        Using::Calling(_) => value,
                        Using::Reading => as_type(value),
                    })
                    .map(|value| value.behind(&way))
                    .collect())
            }
            Variant => Ok(vec![self.of_variant(row, trail, at, origin)?]),
            Function | Method | Other => match using {
                Using::Calling(arguments) => {
                    if let Some(gap) = self.circle(&row, this.as_ref(), at) {
                        return Ok(vec![Value::unknown(gap).behind(&trail)]);
                    }
                    let setting = Setting {
                        at: Spot::of_declaration(&row),
                        inside: Some(row.id()),
                        this: this.map(Arc::new),
                        given: arguments.cloned(),
                        own: false,
                    };
                    let results = self.stated_in(&row, &setting, at)?;
                    let way = given(&row);
                    Ok(results
                        .into_iter()
                        .map(|value| value.behind(&way))
                        .collect())
                }
                Using::Reading => Ok(vec![Value::new(
                    ValueKind::Function {
                        result: row.declaration.result.clone(),
                        setting: Setting {
                            at: Spot::of_declaration(&row),
                            inside: Some(row.id()),
                            this: this.map(Arc::new),
                            given: None,
                            own: false,
                        },
                    },
                    trail,
                )]),
            },
            Field | Constant => {
                let mut values = Vec::new();
                for value in self.stated_by(&row, this, false, at)? {
                    let value = value.behind(&trail);
                    match using {
                        Using::Reading => values.push(value),
                        // What is given to a value that is a function is not told by its type.
                        Using::Calling(_) => values.extend(self.call(value, at, origin)?),
                    }
                }
                Ok(values)
            }
            Module | Implementation => Ok(vec![Value::unknown(
                at.gap(GapReason::UnknownReceiver, Some(row.qualified.clone())),
            )]),
        }
    }

    /// What calling a value gives.
    fn call(&self, value: Value, at: &Spot, origin: Origin) -> Result<Vec<Value>, EngineError> {
        let Value { kind, trail } = value;
        match kind {
            ValueKind::Function { result, setting } => {
                let way = trail.then(Trail::of(self.step(at, StepKind::Result, None, origin)));
                let results = self.evaluate(&result, &setting)?;
                Ok(results
                    .into_iter()
                    .map(|value| value.behind(&way))
                    .collect())
            }
            ValueKind::Unknown(_) => Ok(vec![Value::new(kind, trail)]),
            ValueKind::Null
            | ValueKind::Builtin(_)
            | ValueKind::Instance(_)
            | ValueKind::Itself(_)
            | ValueKind::Module(_)
            | ValueKind::All(_)
            | ValueKind::Foreign(_) => Ok(vec![Value::unknown(
                at.gap(GapReason::UnknownReceiver, Some(kind.name())),
            )]),
        }
    }

    /// What is told where a declaration is asked for its type while that is still being found.
    fn circle(&self, row: &DeclarationRow, this: Option<&ValueKind>, at: &Spot) -> Option<Gap> {
        let asked = (row.id(), this.map(ValueKind::key));
        self.asked
            .borrow()
            .contains(&asked)
            .then(|| at.gap(GapReason::TypeCycle, Some(row.qualified.clone())))
    }

    /// The type that a declaration states.
    pub fn stated_by(
        &self,
        row: &Arc<DeclarationRow>,
        this: Option<ValueKind>,
        own: bool,
        at: &Spot,
    ) -> Result<Vec<Value>, EngineError> {
        let setting = Setting {
            at: Spot::of_declaration(row),
            inside: Some(row.id()),
            this: this.map(Arc::new),
            given: None,
            own,
        };
        self.stated_in(row, &setting, at)
    }

    /// The type that another name of a type stands for.
    pub fn named_by(
        &self,
        alias: &Arc<DeclarationRow>,
        given: Option<Arc<Given>>,
        at: &Spot,
    ) -> Result<Vec<Value>, EngineError> {
        let setting = Setting {
            at: Spot::of_declaration(alias),
            inside: Some(alias.id()),
            this: None,
            given,
            own: false,
        };
        self.stated_in(alias, &setting, at)
    }

    fn stated_in(
        &self,
        row: &Arc<DeclarationRow>,
        setting: &Setting,
        at: &Spot,
    ) -> Result<Vec<Value>, EngineError> {
        let this = setting.this.as_deref();
        if let Some(gap) = self.circle(row, this, at) {
            return Ok(vec![Value::unknown(gap)]);
        }
        let asked = (row.id(), this.map(ValueKind::key));
        self.asked.borrow_mut().push(asked);
        let values = self.evaluate(&row.declaration.result, setting);
        self.asked.borrow_mut().pop();
        values
    }
}
