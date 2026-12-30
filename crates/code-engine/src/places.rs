//! What stands at a place, and which definitions have a name.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_code_model::answer::{
    Answer, Exploration, Found, FoundBy, Link, LinkParts, Location, Node, Requested, Root,
    TypeAnswer, Variant,
};
use yw_code_model::evidence::{Confidence, Relation, Step, StepKind};
use yw_code_model::facts::{Condition, DeclarationKind, ReferenceRole};
use yw_code_model::gaps::{Gap, GapReason, StopReason};
use yw_code_model::names::RelativePath;
use yw_code_model::packages::Package;
use yw_code_model::place::{Site, Span};
use yw_code_model::reader::{
    DeclarationRow, GraphReader, ReferenceRow, Resolution, ResolvedTarget, SymbolId,
};
use yw_code_model::terms::Origin;

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::inside::innermost;
use crate::modules::declared_here;
use crate::packages::{name_of, package_of, stands_among_tests};
use crate::proof::{conditions_of, confidence, each_once};
use crate::trail::{Lead, Trail};
use crate::using::Using;
use crate::values::{DeclaredType, Setting, Value, ValueKind, merge, merge_by};
use crate::wanted::is_contract;

/// The types of what stands at a place, before they are held to the rules of proof.
struct Seen {
    site: Site,
    conditions: BTreeSet<Condition>,
    values: Vec<Value>,
}

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    pub fn answer<T>(&self, result: T, found: Found) -> Answer<T> {
        let version = self.lookups.version().clone();
        Answer::new(Requested::Version(version.clone()), version, found, result)
    }

    fn spot_at(&self, path: &RelativePath, offset: u32) -> Result<Spot, EngineError> {
        let row = self
            .lookups
            .file(path)?
            .ok_or_else(|| EngineError::NoSuchFile(path.clone()))?;
        let place = row
            .lines
            .place(offset)
            .ok_or_else(|| EngineError::NoSuchPlace {
                path: path.clone(),
                offset,
            })?;
        let site = Site {
            span: Span {
                start: offset,
                end: offset,
            },
            place,
        };
        Ok(Spot {
            file: Arc::clone(&row.file),
            site,
        })
    }

    /// The types of what stands at an offset.
    pub fn type_there(
        &self,
        path: &RelativePath,
        offset: u32,
    ) -> Result<Answer<TypeAnswer>, EngineError> {
        let spot = self.spot_at(path, offset)?;
        let nothing = self.type_answer(&spot, spot.site);
        self.within_limits(nothing, |mut result| {
            let Some(mut seen) = self.seen_at(&spot, offset)? else {
                let mut answer = self.answer(result, Found::No);
                answer.add_gaps([nothing_stands(&spot)]);
                return Ok(answer);
            };
            result.at.site = seen.site;
            seen.values = merge_by(seen.values, ValueKind::told_key);
            let gaps = self.tell(&mut result, &seen, &spot);
            let found = if result.variants.is_empty() {
                Found::No
            } else {
                Found::Yes
            };
            let mut answer = self.answer(result, found);
            answer.add_gaps(gaps);
            Ok(answer)
        })
    }

    /// An answer, or the word that a limit ended it before there was one.
    fn within_limits<T: Clone>(
        &self,
        nothing: T,
        work: impl FnOnce(T) -> Result<Answer<T>, EngineError>,
    ) -> Result<Answer<T>, EngineError> {
        match work(nothing.clone()) {
            Err(EngineError::Stopped(reason)) => {
                let mut answer = self.answer(nothing, Found::No);
                answer.stop(Some(reason));
                Ok(answer)
            }
            answered => answered,
        }
    }

    fn type_answer(&self, spot: &Spot, site: Site) -> TypeAnswer {
        TypeAnswer {
            at: Location {
                path: spot.file.path.clone(),
                site,
            },
            variants: Vec::new(),
            steps: Vec::new(),
        }
    }

    /// A definition, a use of one, or a local variable, in this order.
    fn seen_at(&self, spot: &Spot, offset: u32) -> Result<Option<Seen>, EngineError> {
        let path = &spot.file.path;
        if let Some(row) = self.lookups.declaration_at(path, offset)? {
            let conditions = row
                .declaration
                .conditions
                .iter()
                .chain(&row.file.conditions);
            return Ok(Some(Seen {
                site: row.declaration.site,
                conditions: conditions.cloned().collect(),
                values: self.type_of_definition(&row)?,
            }));
        }
        if let Some(row) = self.lookups.reference_at(path, offset)? {
            return Ok(Some(Seen {
                site: row.reference.site,
                conditions: conditions_of(&row),
                values: self.type_of_use(&row)?,
            }));
        }
        let Some(local) = self.lookups.local_at(path, offset)? else {
            return Ok(None);
        };
        let skeleton = self.lookups.skeleton(&spot.file)?;
        let around = skeleton.and_then(|skeleton| innermost(&skeleton, local.site.span));
        let holder = around.map(|local| SymbolId {
            file: spot.file.id,
            local,
        });
        let row = holder.map(|id| self.lookups.declaration(id)).transpose()?;
        let row = row.flatten();
        let conditions = row.iter().flat_map(|row| &row.declaration.conditions);
        let conditions = conditions.chain(&spot.file.conditions).cloned().collect();
        let setting = Setting {
            at: Spot {
                file: Arc::clone(&spot.file),
                site: local.site,
            },
            inside: holder,
            this: None,
            given: None,
            own: true,
        };
        Ok(Some(Seen {
            site: local.site,
            conditions,
            values: self.evaluate(&local.term, &setting)?,
        }))
    }

    fn type_of_definition(&self, row: &Arc<DeclarationRow>) -> Result<Vec<Value>, EngineError> {
        use DeclarationKind::{
            Alias, Constant, Enum, Field, Function, Implementation, Interface, Method, Module,
            Other, Trait, Type, Variant,
        };
        let at = Spot::of_declaration(row);
        match row.declaration.kind {
            Function | Method | Field | Constant | Alias | Other => {
                self.stated_by(row, None, true, &at)
            }
            Type | Interface | Trait | Enum => {
                let step = self.step(&at, StepKind::Type, Some(row), Origin::Declared);
                let kind = ValueKind::Instance(DeclaredType::bare(Arc::clone(row)));
                Ok(vec![Value::new(kind, Trail::of(step))])
            }
            Implementation => {
                let setting = Setting {
                    at: at.clone(),
                    inside: Some(row.id()),
                    this: None,
                    given: None,
                    own: true,
                };
                self.this(&setting, &at, Origin::Declared)
            }
            Variant | Module => {
                let lead = declared_here(Arc::clone(row));
                self.used(lead, Using::Calling(None), None, &at, Origin::Declared)
            }
        }
    }

    /// What using a definition gives. Where a build and the text disagree, or only a build knows
    /// what is used, no step of the text says so.
    fn type_of_use(&self, row: &ReferenceRow) -> Result<Vec<Value>, EngineError> {
        let at = Spot::of_reference(row);
        let resolution = self.resolve(row)?;
        let leads = self.leads_of(row)?;
        let mut values = Vec::new();
        for target in &resolution.targets {
            let stated = leads
                .found
                .iter()
                .filter(|lead| lead.row.id() == target.symbol);
            let mut ways: Vec<Lead> = stated.cloned().collect();
            if ways.is_empty() {
                let bound = self.lookups.declaration(target.symbol)?;
                ways.extend(bound.map(|bound| {
                    let step = self.step(&at, StepKind::Other, Some(&bound), Origin::Declared);
                    Lead {
                        row: bound,
                        trail: Trail::of(step),
                    }
                }));
            }
            for mut lead in ways {
                if resolution.targets.len() > 1 || is_disputed(&resolution) {
                    lead.trail.gaps.extend(resolution.gaps.iter().cloned());
                }
                let using = match lead.row.declaration.kind {
                    DeclarationKind::Field | DeclarationKind::Constant => Using::Reading,
                    DeclarationKind::Function
                    | DeclarationKind::Method
                    | DeclarationKind::Type
                    | DeclarationKind::Interface
                    | DeclarationKind::Trait
                    | DeclarationKind::Enum
                    | DeclarationKind::Variant
                    | DeclarationKind::Alias
                    | DeclarationKind::Module
                    | DeclarationKind::Implementation
                    | DeclarationKind::Other => Using::Calling(None),
                };
                values.extend(self.used(lead, using, None, &at, Origin::Declared)?);
            }
        }
        if resolution.targets.is_empty() || !leads.missing.is_empty() {
            let gaps = resolution.gaps.iter().cloned();
            values.extend(gaps.chain(leads_out(&resolution, &at)).map(Value::unknown));
        }
        Ok(merge(values))
    }

    /// Puts the types into an answer, each no surer than the way to it, and gives what was not
    /// known.
    fn tell(&self, result: &mut TypeAnswer, seen: &Seen, spot: &Spot) -> Vec<Gap> {
        let mut gaps = Vec::new();
        let is_absence = |value: &Value| matches!(value.kind, ValueKind::Null);
        let is_only = seen
            .values
            .iter()
            .filter(|value| !is_absence(value))
            .count()
            < 2;
        let shared = shared_steps(&seen.values);
        for value in &seen.values {
            let steps = value.trail.steps.iter();
            result.steps = steps.clone().take(shared).cloned().collect();
            let whole: Vec<&Value> = [value].into_iter().chain(value.kind.parts()).collect();
            let unknown = gaps.len();
            for part in &whole {
                // Of what is not known, no step says how surely it is.
                if part.kind.gap().is_some() {
                    gaps.extend(part.trail.gaps.iter().cloned());
                } else {
                    gaps.extend(part.trail.doubts());
                }
                gaps.extend(part.kind.gap().cloned());
            }
            let beyond: BTreeSet<&str> = whole
                .iter()
                .flat_map(|part| part.trail.conditions_beyond(&seen.conditions))
                .map(Condition::as_str)
                .collect();
            if !beyond.is_empty() {
                let conditions: Vec<&str> = beyond.into_iter().collect();
                gaps.push(spot.gap(GapReason::Conditional, Some(conditions.join(", "))));
            }
            let address = match &value.kind {
                ValueKind::Unknown(_) => continue,
                ValueKind::Instance(of) | ValueKind::Itself(of) => Some(self.address(&of.row)),
                ValueKind::Null
                | ValueKind::Builtin(_)
                | ValueKind::Module(_)
                | ValueKind::Function { .. }
                | ValueKind::All(_)
                | ValueKind::Foreign(_) => None,
            };
            let is_proven = gaps.len() == unknown && (is_only || is_absence(value));
            result.variants.push(Variant {
                name: value.kind.name(),
                address,
                confidence: confidence(is_proven),
                steps: steps.skip(shared).cloned().collect(),
            });
        }
        each_once(gaps)
    }

    /// The definition at an offset, or those that the name there leads to.
    pub fn definition_there(
        &self,
        path: &RelativePath,
        offset: u32,
    ) -> Result<Answer<Exploration>, EngineError> {
        let spot = self.spot_at(path, offset)?;
        self.within_limits(Exploration::default(), |nothing| {
            if let Some(row) = self.lookups.declaration_at(path, offset)? {
                let result = self.explored(&[row], FoundBy::Address)?;
                return Ok(self.answer(result, Found::Yes));
            }
            let Some(reference) = self.lookups.reference_at(path, offset)? else {
                let mut answer = self.answer(nothing, Found::No);
                answer.add_gaps([nothing_stands(&spot)]);
                return Ok(answer);
            };
            let resolution = self.resolve(&reference)?;
            let leads_out = leads_out(&resolution, &Spot::of_reference(&reference));
            // Where the evidence disagrees, what is meant outside is a choice too.
            let elsewhere = if is_disputed(&resolution) {
                resolution.outside.len()
            } else {
                0
            };
            let mut targets = Vec::new();
            for target in resolution.targets {
                let row = self.lookups.declaration(target.symbol)?;
                targets.extend(row.map(|row| (target, row)));
            }
            let rows: Vec<Arc<DeclarationRow>> =
                targets.iter().map(|(_, row)| Arc::clone(row)).collect();
            let mut result = self.explored(&rows, FoundBy::Address)?;
            self.link(&mut result, &reference, targets)?;
            let mut answer = self.answer(result, how_many(rows.len() + elsewhere));
            answer.add_gaps(leads_out);
            answer.add_gaps(resolution.gaps);
            Ok(answer)
        })
    }

    /// The definitions of a name.
    pub fn definitions_named(&self, name: &str) -> Result<Answer<Exploration>, EngineError> {
        self.within_limits(Exploration::default(), |_| {
            let namesakes = self.lookups.named(name, |row| {
                row.declaration.kind != DeclarationKind::Implementation
            })?;
            let result = self.explored(&namesakes.rows, FoundBy::Name)?;
            let mut answer = self.answer(result, how_many(namesakes.rows.len()));
            answer.stop(namesakes.cut.then_some(StopReason::Nodes));
            Ok(answer)
        })
    }

    fn explored(
        &self,
        rows: &[Arc<DeclarationRow>],
        found_by: FoundBy,
    ) -> Result<Exploration, EngineError> {
        let packages = self.lookups.packages()?;
        Ok(Exploration {
            roots: rows
                .iter()
                .map(|row| Root {
                    address: self.address(row),
                    found_by,
                })
                .collect(),
            nodes: rows.iter().map(|row| self.node(row, &packages)).collect(),
            ..Exploration::default()
        })
    }

    /// A definition as an answer shows it. What stands among tests is there for tests only.
    pub fn node(&self, row: &DeclarationRow, packages: &[Package]) -> Node {
        let address = self.address(row);
        let conditions: BTreeSet<Condition> = row
            .declaration
            .conditions
            .iter()
            .chain(&row.file.conditions)
            .cloned()
            .collect();
        Node {
            key: address.key(),
            address,
            kind: row.declaration.kind,
            test: row.declaration.test || stands_among_tests(packages, &row.file.path),
            conditions: conditions.into_iter().collect(),
            signature: row.declaration.signature,
            body: row.declaration.body,
            package: package_of(packages, &row.file.path).map(|package| package.name.clone()),
        }
    }

    /// Joins the definition around a reference to what the reference leads to.
    fn link(
        &self,
        result: &mut Exploration,
        reference: &ReferenceRow,
        targets: Vec<(ResolvedTarget, Arc<DeclarationRow>)>,
    ) -> Result<(), EngineError> {
        let source = match reference.source() {
            Some(id) => self.lookups.declaration(id)?,
            None => None,
        };
        let Some(source) = source else {
            return Ok(());
        };
        let from = self.address(&source).key();
        for (target, row) in targets {
            result.links.push(Link::new(LinkParts {
                from: from.clone(),
                to: self.address(&row).key(),
                relation: relation(reference.reference.role, &row, target.confidence),
                confidence: target.confidence,
                at: reference.reference.site,
                path: reference.file.path.clone(),
                evidence: target.evidence,
                distance: 1,
            }));
        }
        if result.nodes.iter().all(|node| node.key != from) {
            let packages = self.lookups.packages()?;
            result.nodes.push(self.node(&source, &packages));
        }
        Ok(())
    }
}

/// How the definition around a reference stands to what the reference leads to.
pub(crate) fn relation(
    role: ReferenceRole,
    target: &DeclarationRow,
    confidence: Confidence,
) -> Relation {
    match role {
        ReferenceRole::Call => match confidence {
            Confidence::Proven => Relation::Calls,
            Confidence::Observed | Confidence::Possible => Relation::MayCall,
        },
        ReferenceRole::Supertype if is_contract(target.declaration.kind) => Relation::Implements,
        // What an expanded macro runs is hidden, and nothing is called where it stands.
        ReferenceRole::Macro
        | ReferenceRole::Value
        | ReferenceRole::Type
        | ReferenceRole::Field
        | ReferenceRole::Import
        | ReferenceRole::Supertype => Relation::References,
    }
}

/// Whether something says that the reference leads elsewhere than another thing says.
fn is_disputed(resolution: &Resolution) -> bool {
    let mut gaps = resolution.gaps.iter();
    gaps.any(|gap| gap.reason == GapReason::ConflictingEvidence)
}

/// Why an answer has nothing to show of a name of which it is known that it leads outside.
pub(crate) fn leads_out(resolution: &Resolution, at: &Spot) -> Option<Gap> {
    if !resolution.targets.is_empty() || !resolution.gaps.is_empty() {
        return None;
    }
    let outside = resolution.outside.first()?;
    Some(at.gap(GapReason::ExternalPackage, Some(name_of(outside))))
}

fn how_many(rows: usize) -> Found {
    match rows {
        0 => Found::No,
        1 => Found::Yes,
        _ => Found::Ambiguous,
    }
}

pub(crate) fn nothing_stands(spot: &Spot) -> Gap {
    let detail = "no name of a definition or of a variable stands here".to_owned();
    spot.gap(GapReason::UnresolvedName, Some(detail))
}

/// How many steps all ways begin with together.
fn shared_steps(values: &[Value]) -> usize {
    let Some((first, rest)) = values.split_first() else {
        return 0;
    };
    let same = |other: &Value| {
        let pairs = first.trail.steps.iter().zip(&other.trail.steps);
        pairs
            .take_while(|(one, other): &(&Step, &Step)| one == other)
            .count()
    };
    rest.iter()
        .map(same)
        .min()
        .unwrap_or(first.trail.steps.len())
}
