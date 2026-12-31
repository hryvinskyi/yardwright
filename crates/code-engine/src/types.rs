//! The types that a stated type stands for.

use std::sync::Arc;

use yw_code_model::evidence::StepKind;
use yw_code_model::facts::{DeclarationKind, NamePath, SupertypeRole};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::Language;
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId};
use yw_code_model::terms::{Call, Callee, Origin, Term, TermKind};

use crate::blocks::arguments_of_block;
use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::trail::{Lead, Leads, Missing, ModuleLead, Trail};
use crate::using::{Taken, Using};
use crate::values::{DeclaredType, Foreign, Given, Key, Setting, Value, ValueKind, merge};
use crate::wanted::{Wanted, is_type};

/// A declaration whose type was asked for, and for which object.
pub(crate) type Asked = (SymbolId, Option<Key>);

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
            TermKind::ResultOf(call) => self.result_of(call, term.origin, setting, at),
            TermKind::ValueOf(path) => {
                let leads = self.lead(path, at, Wanted::Value)?;
                self.use_all(leads, Using::Reading, None, at, term.origin)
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
            TermKind::Place { of, at: place } => {
                let mut held = Vec::new();
                for value in self.evaluate(of, setting)? {
                    held.extend(self.place(value, *place, term.origin, at)?);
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
            TermKind::AsContract { of, contract } => {
                let contracts = self.evaluate(contract, setting)?;
                let mut seen = Vec::new();
                for value in self.evaluate(of, setting)? {
                    for contract in &contracts {
                        seen.push(seen_as(value.clone(), contract));
                    }
                }
                Ok(seen)
            }
        }
    }

    /// The types that a call gives. The types that the call itself writes stand for the parameters of
    /// whatever is called.
    fn result_of(
        &self,
        call: &Call,
        origin: Origin,
        setting: &Setting,
        at: &Spot,
    ) -> Result<Vec<Value>, EngineError> {
        let given = Given::new(&call.arguments, setting);
        if given.as_ref().is_some_and(|given| given.is_too_large()) {
            let name = match &call.callee {
                Callee::Path(path) => &path.written,
                Callee::Member { name, .. } => name,
            };
            let gap = at.gap(GapReason::TermTooLarge, Some(name.clone()));
            return Ok(vec![Value::unknown(gap)]);
        }
        let using = Using::Calling(given.as_ref());
        match &call.callee {
            Callee::Path(path) => {
                let leads = self.lead(path, at, Wanted::Called)?;
                self.use_all(leads, using, None, at, origin)
            }
            Callee::Member { receiver, name } => {
                let taken = Taken {
                    receiver,
                    name,
                    wanted: Wanted::CalledMember,
                    origin,
                };
                self.use_member(taken, using, setting, at)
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
                contract: None,
            };
            Value::new(ValueKind::Foreign(foreign), Trail::of(step))
        };
        if path.candidates.is_empty() {
            return Ok(vec![foreign(None)]);
        }
        let leads = self.type_named(path, at, Wanted::Holder)?.in_doubt(at);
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
                    given: given.clone(),
                    ..DeclaredType::bare(lead.row)
                };
                values.push(Value::new(ValueKind::Instance(of), way));
            }
        }
        values.extend(leads.missing.into_iter().map(|one| foreign(Some(one))));
        Ok(values)
    }

    /// Where a name leads that stands for a type. In Python a type is a value like any other: a
    /// variable or a field may hold it, and its name stands then for the type that it holds.
    pub fn type_named(
        &self,
        path: &NamePath,
        at: &Spot,
        wanted: Wanted,
    ) -> Result<Leads, EngineError> {
        use DeclarationKind::{
            Alias, Constant, Enum, Field, Function, Implementation, Interface, Method, Module,
            Other, Trait, Type, Variant,
        };
        if at.file.language != Language::python() {
            return self.lead(path, at, wanted);
        }
        let named = self.lead(path, at, Wanted::Anything)?;
        let mut leads = Leads {
            missing: named.missing,
            modules: named.modules,
            found: Vec::new(),
        };
        let no_type = || Missing::of(at.gap(GapReason::UnresolvedName, Some(path.written.clone())));
        for lead in named.found {
            match lead.row.declaration.kind {
                Field | Constant => {
                    for mut value in self.used(lead, Using::Reading, None, at, Origin::Declared)? {
                        match value.kind {
                            ValueKind::Itself(of) => {
                                // Of a stated type it may hold every class that stands under it.
                                if value.trail.is_firm() {
                                    let detail = Some(path.written.clone());
                                    let gap = at.gap(GapReason::NotStated, detail);
                                    value.trail.gaps.push(gap);
                                }
                                leads.found.push(Lead {
                                    row: of.row,
                                    trail: value.trail,
                                });
                            }
                            ValueKind::Module(module) => leads.modules.push(ModuleLead {
                                module,
                                trail: value.trail,
                            }),
                            ValueKind::Unknown(gap) => leads.missing.push(Missing::of(gap)),
                            ValueKind::Null
                            | ValueKind::Builtin(_)
                            | ValueKind::Instance(_)
                            | ValueKind::Function { .. }
                            | ValueKind::All(_)
                            | ValueKind::Foreign(_) => leads.missing.push(no_type()),
                        }
                    }
                }
                Function | Method => leads.missing.push(no_type()),
                Type | Interface | Trait | Enum | Variant | Alias | Other | Module
                | Implementation => leads.found.push(lead),
            }
        }
        // That a class surely has no such member says nothing of the type that is meant.
        for missing in &mut leads.missing {
            if missing.gap.reason == GapReason::MemberNotHere {
                missing.gap.reason = GapReason::UnresolvedName;
            }
        }
        leads.merge();
        Ok(leads)
    }

    /// Where a name leads by which a type says what it stands under. In Python another name of a class
    /// stands there for the class, and one of something else for a type of which nothing is known.
    pub fn base_named(&self, path: &NamePath, at: &Spot) -> Result<Leads, EngineError> {
        let mut leads = self.type_named(path, at, Wanted::Type)?;
        if at.file.language != Language::python() {
            return Ok(leads);
        }
        for lead in &mut leads.found {
            if lead.row.declaration.kind == DeclarationKind::Alias {
                lead.trail.by_name_of(&lead.row);
            }
        }
        let leads = self.types_behind(leads, at)?;
        Ok(if leads.is_silent() {
            let gap = at.gap(GapReason::UnresolvedName, Some(path.written.clone()));
            Leads::lacking(Missing::of(gap))
        } else {
            leads
        })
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
            let leads = self.type_named(bound, at, Wanted::Type)?.in_doubt(at);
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
                    contract: None,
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
            for missing in above.missing {
                // Of a type in a package it is known which one it is, and its members are named by it.
                let written = missing.outside.as_ref().map(|outside| outside.name.clone());
                values.push(match written {
                    Some(written) => {
                        let step = self.step(at, StepKind::Type, None, Origin::Declared);
                        let foreign = Foreign {
                            written,
                            missing: Some(missing),
                            given: None,
                            contract: None,
                        };
                        Value::new(ValueKind::Foreign(foreign), Trail::of(step))
                    }
                    None => Value::unknown(missing.gap),
                });
            }
        }
        if values.is_empty() {
            values.push(Value::unknown(at.gap(GapReason::UnknownReceiver, None)));
        }
        Ok(values)
    }

    /// The type or the implementation that holds a declaration, or that is it.
    pub fn holder(
        &self,
        inside: Option<SymbolId>,
    ) -> Result<Option<Arc<DeclarationRow>>, EngineError> {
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
}

/// The type of an object as a value of its own.
pub(crate) fn as_type(value: Value) -> Value {
    let mut trail = value.trail;
    let kind = match value.kind {
        ValueKind::Instance(of) => {
            trail.by_name_of(&of.row);
            ValueKind::Itself(of)
        }
        ValueKind::Null
        | ValueKind::Builtin(_)
        | ValueKind::Itself(_)
        | ValueKind::Module(_)
        | ValueKind::Function { .. }
        | ValueKind::All(_)
        | ValueKind::Foreign(_)
        | ValueKind::Unknown(_) => value.kind,
    };
    Value::new(kind, trail)
}

/// A type seen as one of the contracts that it fulfils. Of a value whose type is not told, only the
/// contract says which member is meant.
fn seen_as(value: Value, contract: &Value) -> Value {
    let kind = match value.kind {
        ValueKind::Instance(of) => ValueKind::Instance(DeclaredType {
            contract: Some(Arc::new(contract.clone())),
            ..of
        }),
        ValueKind::Foreign(of) => ValueKind::Foreign(Foreign {
            contract: Some(Arc::new(contract.clone())),
            ..of
        }),
        ValueKind::Builtin(written) => ValueKind::Foreign(Foreign {
            written,
            missing: None,
            given: None,
            contract: Some(Arc::new(contract.clone())),
        }),
        ValueKind::Null
        | ValueKind::Itself(_)
        | ValueKind::Module(_)
        | ValueKind::Function { .. }
        | ValueKind::All(_)
        | ValueKind::Unknown(_) => return contract.clone(),
    };
    Value::new(kind, value.trail)
}

/// The declaration that holds another one in the same file.
pub(crate) fn container_of(row: &DeclarationRow) -> Option<SymbolId> {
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
