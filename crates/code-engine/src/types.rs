//! The types that a stated type stands for.

use std::sync::Arc;

use yw_code_model::evidence::StepKind;
use yw_code_model::facts::{DeclarationKind, NamePath, SupertypeRole};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId};
use yw_code_model::terms::{Callee, Origin, Term, TermKind};

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::trail::{Lead, Leads, Missing, Trail};
use crate::values::{DeclaredType, Foreign, Given, Key, Setting, Value, ValueKind, merge};
use crate::wanted::{Wanted, is_type};

/// A declaration whose type was asked for, and for which object.
pub(crate) type Asked = (SymbolId, Option<Key>);

/// What is done with a declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Using {
    Calling,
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
    pub receiver: ValueKind,
    pub leads: Leads,
}

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// The types that a stated type stands for, each once. There is always one, and be it that it is
    /// not known.
    pub fn evaluate(&self, term: &Term, setting: &Setting) -> Result<Vec<Value>, EngineError> {
        let at = self.spot_of(term, setting)?;
        let too_large = || vec![Value::unknown(at.gap(GapReason::TermTooLarge, None))];
        if !self.takes_a_step() {
            return Ok(too_large());
        }
        let Some(values) = self.deeper(|| self.evaluate_kind(term, setting, &at)) else {
            return Ok(too_large());
        };
        let mut values = values?;
        if values.is_empty() {
            let detail = "no type is left".to_owned();
            values.push(Value::unknown(
                at.gap(GapReason::UnknownReceiver, Some(detail)),
            ));
        }
        for value in &mut values {
            // A part of the type may be stated more firmly than the whole, as in a cast.
            let steps = &value.trail.steps;
            if term.origin != Origin::Declared && steps.iter().all(|step| step.origin < term.origin)
            {
                let step = self.step(&at, StepKind::Type, None, term.origin);
                value.trail.steps.push(step);
            }
        }
        Ok(merge(values))
    }

    fn spot_of(&self, term: &Term, setting: &Setting) -> Result<Spot, EngineError> {
        let site = match term.at {
            Some(span) => self.lookups.site(&setting.at.file.path, span)?,
            None => None,
        };
        Ok(Spot {
            file: Arc::clone(&setting.at.file),
            site: site.unwrap_or(setting.at.site),
        })
    }

    fn evaluate_kind(
        &self,
        term: &Term,
        setting: &Setting,
        at: &Spot,
    ) -> Result<Vec<Value>, EngineError> {
        let stated = |kind| {
            let step = self.step(at, StepKind::Type, None, term.origin);
            vec![Value::new(kind, Trail::of(step))]
        };
        match &term.kind {
            TermKind::Unknown(reason) => Ok(vec![Value::unknown(at.gap(*reason, None))]),
            TermKind::Null => Ok(stated(ValueKind::Null)),
            TermKind::Builtin(name) => Ok(stated(ValueKind::Builtin(name.clone()))),
            TermKind::Named { path, arguments } => {
                self.named_type(path, arguments, term.origin, setting, at)
            }
            TermKind::Parameter { name, bounds } => {
                self.parameter(name, bounds, term.origin, setting, at)
            }
            TermKind::This => self.this(setting, at, term.origin),
            TermKind::Parent => self.parent(setting, at),
            TermKind::Class(of) => Ok(self
                .evaluate(of, setting)?
                .into_iter()
                .map(as_type)
                .collect()),
            TermKind::Function { result } => Ok(stated(ValueKind::Function {
                result: Term::clone(result),
                setting: setting.clone(),
            })),
            TermKind::ResultOf(Callee::Path(path)) => {
                let leads = self.lead(path, at, Wanted::Called)?;
                self.use_all(leads, Using::Calling, None, at, term.origin)
            }
            TermKind::ValueOf(path) => {
                let leads = self.lead(path, at, Wanted::Value)?;
                self.use_all(leads, Using::Reading, None, at, term.origin)
            }
            TermKind::ResultOf(Callee::Member { receiver, name }) => {
                let taken = Taken {
                    receiver,
                    name,
                    wanted: Wanted::CalledMember,
                    origin: term.origin,
                };
                self.use_member(taken, Using::Calling, setting, at)
            }
            TermKind::Member { receiver, name } => {
                let taken = Taken {
                    receiver,
                    name,
                    wanted: Wanted::Value,
                    origin: term.origin,
                };
                self.use_member(taken, Using::Reading, setting, at)
            }
            TermKind::Element(of) => {
                let mut held = Vec::new();
                for value in self.evaluate(of, setting)? {
                    held.extend(self.element(value, term.origin, at)?);
                }
                Ok(held)
            }
            TermKind::Awaited(of) => {
                let mut given = Vec::new();
                for value in self.evaluate(of, setting)? {
                    given.extend(self.awaited(value, term.origin, at)?);
                }
                Ok(given)
            }
            TermKind::Union(parts) => {
                let mut values = Vec::new();
                for part in parts {
                    values.extend(self.evaluate(part, setting)?);
                }
                Ok(values)
            }
            TermKind::Without { term: of, removed } => {
                let values = self.evaluate(of, setting)?;
                let removed = self.surely_meant(removed, setting)?;
                self.without(values, &removed, term.origin, at)
            }
            TermKind::Only { term: of, kept } => {
                let values = self.evaluate(of, setting)?;
                let kept = self.evaluate(kept, setting)?;
                self.only(&values, &kept, term.origin, at)
            }
        }
    }

    /// The types that a check surely means. One name that may lead to several types means one of
    /// them, and it is not known which; only the types of a union are meant all together.
    fn surely_meant(&self, term: &Term, setting: &Setting) -> Result<Vec<Value>, EngineError> {
        if term.origin != Origin::Declared {
            return Ok(Vec::new());
        }
        let parts = if let TermKind::Union(parts) = &term.kind {
            parts.as_slice()
        } else {
            std::slice::from_ref(term)
        };
        let mut meant = Vec::new();
        for part in parts {
            let mut values = self.evaluate(part, setting)?;
            if values.len() == 1 {
                meant.append(&mut values);
            }
        }
        Ok(meant)
    }

    fn named_type(
        &self,
        path: &NamePath,
        arguments: &[Term],
        origin: Origin,
        setting: &Setting,
        at: &Spot,
    ) -> Result<Vec<Value>, EngineError> {
        let given = Given::new(arguments, setting);
        if given.as_ref().is_some_and(|given| given.is_too_large()) {
            let detail = Some(path.written.clone());
            let gap = at.gap(GapReason::TermTooLarge, detail);
            return Ok(vec![Value::unknown(gap)]);
        }
        let foreign = |missing| {
            let step = self.step(at, StepKind::Type, None, origin);
            let foreign = Foreign {
                written: path.written.clone(),
                missing,
                given: given.clone(),
            };
            Value::new(ValueKind::Foreign(foreign), Trail::of(step))
        };
        if path.candidates.is_empty() {
            return Ok(vec![foreign(None)]);
        }
        let leads = self.lead(path, at, Wanted::Holder)?.in_doubt(at);
        let mut values = Vec::new();
        for lead in leads.modules {
            let way = Trail::of(self.step(at, StepKind::Type, None, origin)).then(lead.trail);
            values.push(Value::new(ValueKind::Module(lead.module), way));
        }
        for lead in leads.found {
            let way =
                Trail::of(self.step(at, StepKind::Type, Some(&lead.row), origin)).then(lead.trail);
            if lead.row.declaration.kind == DeclarationKind::Alias {
                let named = self.named_by(&lead.row, given.clone(), at)?;
                values.extend(named.into_iter().map(|value| value.behind(&way)));
            } else if lead.row.declaration.kind == DeclarationKind::Variant {
                values.push(self.of_variant(lead.row, way, at, origin)?);
            } else {
                let of = DeclaredType {
                    row: lead.row,
                    given: given.clone(),
                    variant: None,
                };
                values.push(Value::new(ValueKind::Instance(of), way));
            }
        }
        values.extend(leads.missing.into_iter().map(|one| foreign(Some(one))));
        Ok(values)
    }

    /// A parameter of a generic declaration stands for the argument that is given for it. Where none
    /// is known, it has the members of each of its bounds, and only inside the declaration is that
    /// all there is to know of it.
    fn parameter(
        &self,
        name: &str,
        bounds: &[NamePath],
        origin: Origin,
        setting: &Setting,
        at: &Spot,
    ) -> Result<Vec<Value>, EngineError> {
        if let Some((argument, given)) = self.given_for(name, setting)? {
            let way = Trail::of(self.step(at, StepKind::Argument, None, origin));
            let values = self.evaluate(&argument, &given.setting)?;
            let is_known = |value: &Value| !matches!(value.kind, ValueKind::Unknown(_));
            if bounds.is_empty() || values.iter().any(is_known) {
                return Ok(values.into_iter().map(|value| value.behind(&way)).collect());
            }
        }
        let origin = if setting.own { origin } else { Origin::Assumed };
        let mut parts = Vec::new();
        for bound in bounds {
            let leads = self.lead(bound, at, Wanted::Type)?.in_doubt(at);
            for lead in leads.found {
                let step = self.step(at, StepKind::Bound, Some(&lead.row), origin);
                let way = Trail::of(step).then(lead.trail);
                let of = DeclaredType::bare(lead.row);
                parts.push(Value::new(ValueKind::Instance(of), way));
            }
            for missing in leads.missing {
                let step = self.step(at, StepKind::Bound, None, origin);
                let foreign = Foreign {
                    written: bound.written.clone(),
                    missing: Some(missing),
                    given: None,
                };
                parts.push(Value::new(ValueKind::Foreign(foreign), Trail::of(step)));
            }
        }
        if parts.len() > 1 {
            return Ok(vec![Value::new(ValueKind::All(parts), Trail::default())]);
        }
        if parts.is_empty() {
            let gap = at.gap(GapReason::UnknownReceiver, Some(name.to_owned()));
            parts.push(Value::unknown(gap));
        }
        Ok(parts)
    }

    /// The argument that a parameter stands for, with the text that gives it. The parameter is that
    /// of the nearest declaration around the text that has one of this name.
    fn given_for(
        &self,
        name: &str,
        setting: &Setting,
    ) -> Result<Option<(Term, Arc<Given>)>, EngineError> {
        let mut next = setting.inside;
        while let Some(id) = next {
            let Some(row) = self.lookups.declaration(id)? else {
                return Ok(None);
            };
            let mut own = row.declaration.generics.iter();
            let Some(position) = own.position(|own| own == name) else {
                next = container_of(&row);
                continue;
            };
            if let Some(given) = setting
                .given
                .as_ref()
                .filter(|_| setting.inside == Some(id))
            {
                return Ok(argument_of(&row, given, position));
            }
            let Some(this) = &setting.this else {
                return Ok(None);
            };
            let is_block = row.declaration.kind == DeclarationKind::Implementation;
            for of in this.declared() {
                let position = if is_block {
                    self.position_in_type(&row, name, of)?
                } else {
                    (of.row.id() == id).then_some(position)
                };
                if let (Some(position), Some(given)) = (position, &of.given) {
                    return Ok(argument_of(&of.row, given, position));
                }
            }
            return Ok(None);
        }
        Ok(None)
    }

    /// Which parameter of a type a parameter of a block stands for; none when the block is not one of
    /// the type.
    fn position_in_type(
        &self,
        block: &DeclarationRow,
        name: &str,
        of: &DeclaredType,
    ) -> Result<Option<usize>, EngineError> {
        let mut arguments = arguments_of_block(block).iter();
        let position = arguments.position(
            |one| matches!(&one.kind, TermKind::Parameter { name: own, .. } if own == name),
        );
        let way = self.way_from_block(&of.row, block)?;
        Ok(position.filter(|_| way.is_some()))
    }

    /// The type of the object whose member is running.
    pub fn this(
        &self,
        setting: &Setting,
        at: &Spot,
        origin: Origin,
    ) -> Result<Vec<Value>, EngineError> {
        if let Some(this) = &setting.this {
            let step = self.step(at, StepKind::Type, None, origin);
            return Ok(vec![Value::new(ValueKind::clone(this), Trail::of(step))]);
        }
        let Some(holder) = self.holder(setting.inside)? else {
            let gap = at.gap(GapReason::UnknownReceiver, None);
            return Ok(vec![Value::unknown(gap)]);
        };
        if let Some(target) = &holder.declaration.target {
            let stated = Spot::of_declaration(&holder);
            let setting = Setting {
                at: stated.clone(),
                inside: Some(holder.id()),
                this: None,
                given: None,
                own: setting.own,
            };
            // A block for every type has only what it asks of the type.
            if matches!(holder.declaration.result.kind, TermKind::Parameter { .. }) {
                return self.evaluate(&holder.declaration.result, &setting);
            }
            let arguments = arguments_of_block(&holder);
            return self.named_type(target, arguments, origin, &setting, &stated);
        }
        let step = self.step(at, StepKind::Type, Some(&holder), origin);
        Ok(vec![Value::new(
            ValueKind::Instance(DeclaredType::bare(holder)),
            Trail::of(step),
        )])
    }

    /// The type that the type of the running member extends, whatever the object is.
    fn parent(&self, setting: &Setting, at: &Spot) -> Result<Vec<Value>, EngineError> {
        let mut values = Vec::new();
        if let Some(holder) = self.holder(setting.inside)? {
            let above = self.above(&holder, &[SupertypeRole::Extends])?;
            values.extend(
                above
                    .found
                    .into_iter()
                    .map(|lead| (DeclaredType::bare(lead.row), lead.trail))
                    .map(|(of, trail)| Value::new(ValueKind::Instance(of), trail)),
            );
            values.extend(
                above
                    .missing
                    .into_iter()
                    .map(|missing| Value::unknown(missing.gap)),
            );
        }
        if values.is_empty() {
            values.push(Value::unknown(at.gap(GapReason::UnknownReceiver, None)));
        }
        Ok(values)
    }

    /// The type or the implementation that holds a declaration, or that is it.
    fn holder(&self, inside: Option<SymbolId>) -> Result<Option<Arc<DeclarationRow>>, EngineError> {
        let mut next = inside;
        while let Some(id) = next {
            let Some(row) = self.lookups.declaration(id)? else {
                return Ok(None);
            };
            let kind = row.declaration.kind;
            if is_type(kind) || kind == DeclarationKind::Implementation {
                return Ok(Some(row));
            }
            next = container_of(&row);
        }
        Ok(None)
    }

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
                receiver: value.kind,
                leads,
            });
        }
        if all.is_empty() {
            let detail = Some(format!("null::{}", taken.name));
            let missing = Missing::of(at.gap(GapReason::UnresolvedName, detail));
            all.push(MemberOf {
                receiver: ValueKind::Null,
                leads: Leads::lacking(missing),
            });
        }
        Ok(all)
    }

    fn use_member(
        &self,
        taken: Taken<'_>,
        using: Using,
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
            let this = same_object
                .clone()
                .unwrap_or_else(|| member.receiver.as_this());
            values.extend(self.use_all(member.leads, using, Some(this), at, taken.origin)?);
        }
        Ok(values)
    }

    /// What using each of the finds gives, and what is not known beside them.
    fn use_all(
        &self,
        leads: Leads,
        using: Using,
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
                Using::Calling => {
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
    fn of_variant(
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
        using: Using,
        this: Option<ValueKind>,
        at: &Spot,
        origin: Origin,
    ) -> Result<Vec<Value>, EngineError> {
        use DeclarationKind::{
            Alias, Constant, Enum, Field, Function, Implementation, Interface, Method, Module,
            Other, Trait, Type, Variant,
        };
        let Lead { row, trail } = lead;
        let given = |to: &Arc<DeclarationRow>| {
            trail
                .clone()
                .then(Trail::of(self.step(at, StepKind::Result, Some(to), origin)))
        };
        match row.declaration.kind {
            Type | Interface | Trait | Enum => Ok(vec![match using {
                Using::Calling => {
                    let way = given(&row);
                    Value::new(ValueKind::Instance(DeclaredType::bare(row)), way)
                }
                Using::Reading => Value::new(ValueKind::Itself(DeclaredType::bare(row)), trail),
            }]),
            Alias => {
                let named = self.named_by(&row, None, at)?;
                let way = given(&row);
                Ok(named
                    .into_iter()
                    .map(|value| match using {
                        Using::Calling => value,
                        Using::Reading => as_type(value),
                    })
                    .map(|value| value.behind(&way))
                    .collect())
            }
            Variant => Ok(vec![self.of_variant(row, trail, at, origin)?]),
            Function | Method | Other => match using {
                Using::Calling => {
                    if let Some(gap) = self.circle(&row, this.as_ref(), at) {
                        return Ok(vec![Value::unknown(gap).behind(&trail)]);
                    }
                    let results = self.stated_by(&row, this, false, at)?;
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
                        Using::Calling => values.extend(self.call(value, at, origin)?),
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

    /// What a collection holds: what it is given as its argument. Which argument that is, and that
    /// the type is a collection at all, is certain only of a type of the language with one.
    fn element(&self, value: Value, origin: Origin, at: &Spot) -> Result<Vec<Value>, EngineError> {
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
    fn awaited(&self, value: Value, origin: Origin, at: &Spot) -> Result<Vec<Value>, EngineError> {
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

/// The type of an object as a value of its own.
fn as_type(value: Value) -> Value {
    let kind = match value.kind {
        ValueKind::Instance(of) => ValueKind::Itself(of),
        ValueKind::Null
        | ValueKind::Builtin(_)
        | ValueKind::Itself(_)
        | ValueKind::Module(_)
        | ValueKind::Function { .. }
        | ValueKind::All(_)
        | ValueKind::Foreign(_)
        | ValueKind::Unknown(_) => value.kind,
    };
    Value::new(kind, value.trail)
}

/// The declaration that holds another one in the same file.
fn container_of(row: &DeclarationRow) -> Option<SymbolId> {
    let id = row.id();
    // What holds a declaration stands before it, so that going on ends for facts nobody checked.
    let above = row.declaration.container.filter(|above| *above < id.local);
    above.map(|local| SymbolId { local, ..id })
}

/// The argument for one parameter of a declaration; none when what is given does not fit it.
fn argument_of(
    row: &DeclarationRow,
    given: &Arc<Given>,
    position: usize,
) -> Option<(Term, Arc<Given>)> {
    if given.arguments.len() > row.declaration.generics.len() {
        return None;
    }
    let argument = given.arguments.get(position)?;
    Some((argument.clone(), Arc::clone(given)))
}

/// What a block gives for the parameters of the type whose members it holds.
pub(crate) fn arguments_of_block(block: &DeclarationRow) -> &[Term] {
    if let TermKind::Named { arguments, .. } = &block.declaration.result.kind {
        arguments
    } else {
        &[]
    }
}
