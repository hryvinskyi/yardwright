//! What may run in place of a definition that is called.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use yw_code_model::evidence::{Evidence, StepKind};
use yw_code_model::facts::{Condition, DeclarationKind, Visibility};
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId};
use yw_code_model::terms::Origin;

use crate::engine::{Engine, Implementation};
use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::modules::{declared_here, share_names};
use crate::proof::confidence;
use crate::shadows::{Member, Side};
use crate::trail::{Lead, Leads, Trail, is_firm};
use crate::values::DeclaredType;
use crate::wanted::{Wanted, is_contract, is_type};

/// How many of the types that choose one definition are told.
const MOST_TOLD: usize = 3;

/// A definition in whose place another one may be used.
struct Replaceable {
    /// The type itself, or the one that holds the member.
    holder: Arc<DeclarationRow>,
    /// The name of the member and what has it; none when the type is what is replaced.
    member: Option<(String, Side)>,
}

/// A type that stands under another one.
pub(crate) struct Below {
    /// The type; none when a block gives its members to every type that fits it.
    pub row: Option<Arc<DeclarationRow>>,
    /// The block that fulfils the contract for it.
    block: Option<Arc<DeclarationRow>>,
    /// The way up to the other one.
    way: Trail,
}

/// A definition that may run, with every type for which it does.
struct Choice {
    row: Arc<DeclarationRow>,
    types: BTreeSet<String>,
    /// Whether all of the types are there for tests only.
    test: bool,
    /// The surest of the ways to it.
    way: Trail,
}

impl<R: GraphReader + ?Sized> Engine<'_, R> {
    pub(crate) fn replacements(
        &self,
        symbol: SymbolId,
    ) -> Result<Vec<Implementation>, EngineError> {
        let question = self.question();
        let row = question
            .lookups
            .declaration(symbol)?
            .ok_or(EngineError::NoSuchDeclaration)?;
        let Some(Replaceable { holder, member }) = question.replaceable(&row)? else {
            return Ok(Vec::new());
        };
        let own: BTreeSet<Condition> = row
            .declaration
            .conditions
            .iter()
            .chain(&row.file.conditions)
            .cloned()
            .collect();

        let sought = member.as_ref().map(|(name, of)| Member {
            name,
            wanted: Wanted::CalledMember,
            of: *of,
        });
        let mut choices: BTreeMap<SymbolId, Choice> = BTreeMap::new();
        let mut seen = BTreeSet::from([holder.id()]);
        let mut waiting = VecDeque::from([(holder, Trail::default())]);
        while let Some((above, way)) = waiting.pop_front() {
            // Each type is a question of its own, so that many of them do not use up one.
            for below in self.question().directly_below(&above)? {
                let up = below.way.clone().then(way.clone());
                for lead in self.question().chosen(&below, sought)? {
                    if lead.row.id() == symbol {
                        continue;
                    }
                    let is_for_tests =
                        lead.row.declaration.test || question.is_for_tests(&lead.row.file.path)?;
                    let choice = Choice {
                        test: is_for_tests || below.is_for_tests(),
                        types: below.type_name().into_iter().collect(),
                        way: up.clone().then(lead.trail),
                        row: lead.row,
                    };
                    match choices.get_mut(&choice.row.id()) {
                        None => {
                            choices.insert(choice.row.id(), choice);
                        }
                        Some(known) => known.join(choice, is_for_tests),
                    }
                }
                if let Some(row) = below.row
                    && seen.insert(row.id())
                {
                    waiting.push_back((row, up));
                }
            }
        }
        let mut all = Vec::new();
        for choice in choices.into_values() {
            let evidence = question.chain(&choice.way.steps, &[&row.file, &choice.row.file])?;
            all.push(choice.told(&own, evidence));
        }
        all.sort_by(|one, other| {
            let place = |one: &Implementation| one.declaration.declaration.site.span.start;
            let files = (&one.declaration.file.path, &other.declaration.file.path);
            let by_test = one.test.cmp(&other.test).then(files.0.cmp(files.1));
            by_test.then(place(one).cmp(&place(other)))
        });
        Ok(all)
    }
}

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// What of a definition can be replaced; none when nothing can stand in its place.
    fn replaceable(&self, row: &Arc<DeclarationRow>) -> Result<Option<Replaceable>, EngineError> {
        let is_replaceable = row.declaration.replaceable;
        if is_type(row.declaration.kind) {
            let holder = Arc::clone(row);
            let can_be = is_contract(row.declaration.kind) || is_replaceable;
            return Ok(can_be.then_some(Replaceable {
                holder,
                member: None,
            }));
        }
        if !is_member_to_fulfil(row) {
            return Ok(None);
        }
        let Some(container) = row.declaration.container else {
            return Ok(None);
        };
        let holder = self.lookups.declaration(SymbolId {
            file: row.file.id,
            local: container,
        })?;
        Ok(holder
            .filter(|holder| is_type(holder.declaration.kind))
            .filter(|holder| {
                is_contract(holder.declaration.kind)
                    || (is_replaceable && row.declaration.visibility != Visibility::Private)
            })
            .map(|holder| Replaceable {
                holder,
                member: Some((row.declaration.name.clone(), Side::of(&row.declaration))),
            }))
    }

    /// The types that name a type as one they stand under, or for which a block fulfils it.
    pub fn directly_below(&self, above: &DeclarationRow) -> Result<Vec<Below>, EngineError> {
        let mut all = Vec::new();
        for name in self.names_of(above)? {
            for row in self.lookups.subtypes(&name)? {
                for supertype in &row.declaration.supertypes {
                    if !supertype.path.may_lead_to(&name) {
                        continue;
                    }
                    let at = Spot {
                        file: Arc::clone(&row.file),
                        site: supertype.site,
                    };
                    let leads = self.lead(&supertype.path, &at, Wanted::Type)?;
                    let Some(way) = leads.way_to(above.id(), &at) else {
                        continue;
                    };
                    let step = self.step(&at, StepKind::Supertype, Some(above), Origin::Declared);
                    let mut trail = Trail::of(step);
                    trail.through(&row);
                    trail.by_name_of(above);
                    all.push(Below {
                        row: Some(Arc::clone(&row)),
                        block: None,
                        way: trail.then(way),
                    });
                    break;
                }
            }
            all.extend(self.blocks_below(above, &name)?);
        }
        Ok(all)
    }

    fn blocks_below(&self, above: &DeclarationRow, name: &str) -> Result<Vec<Below>, EngineError> {
        let mut all = Vec::new();
        let blocks = self.lookups.implementations(name, |block| {
            block
                .contract
                .as_ref()
                .is_some_and(|contract| contract.may_lead_to(name))
        })?;
        for block in blocks {
            let at = Spot::of_declaration(&block);
            let Some(contract) = &block.declaration.contract else {
                continue;
            };
            let leads = self.lead(contract, &at, Wanted::Type)?;
            let Some(way) = leads.way_to(above.id(), &at) else {
                continue;
            };
            let step = self.step(
                &at,
                StepKind::Implementation,
                Some(&block),
                Origin::Declared,
            );
            let mut trail = Trail::of(step);
            trail.through(&block);
            let way = trail.then(way);
            let types = match &block.declaration.target {
                Some(target) => self.types_behind(self.lead(target, &at, Wanted::Type)?, &at)?,
                None => Leads::default(),
            };
            for lead in &types.found {
                // Which type it is weakens the way as much as which contract.
                let mut way = way.clone();
                if let Some(to_type) = types.way_to(lead.row.id(), &at) {
                    way.gaps.extend(to_type.gaps);
                    way.conditions.extend(to_type.conditions);
                    way.steps
                        .extend(to_type.steps.into_iter().filter(|step| !is_firm(step)));
                }
                all.push(Below {
                    row: Some(Arc::clone(&lead.row)),
                    block: Some(Arc::clone(&block)),
                    way,
                });
            }
            if types.found.is_empty() {
                all.push(Below {
                    row: None,
                    block: Some(Arc::clone(&block)),
                    way,
                });
            }
        }
        Ok(all)
    }

    /// What a type puts in the place of a member of the type above it, or the type itself.
    fn chosen(&self, below: &Below, member: Option<Member<'_>>) -> Result<Vec<Lead>, EngineError> {
        let is_abstract = |row: &DeclarationRow| is_contract(row.declaration.kind);
        let Some(sought) = member else {
            let row = below.row.iter().filter(|row| !is_abstract(row));
            return Ok(row
                .map(|row| Lead {
                    row: Arc::clone(row),
                    trail: Trail::default(),
                })
                .collect());
        };
        let mut leads = Vec::new();
        if let Some(block) = &below.block {
            let members = self.members_named(block, sought)?;
            leads.extend(members.into_iter().map(declared_here));
        } else if let Some(row) = below.row.as_ref().filter(|row| !is_abstract(row)) {
            let at = Spot::of_declaration(row);
            let of = DeclaredType::bare(Arc::clone(row));
            // An object fulfils its contracts by what it has itself.
            let sought = if self.is_an_object(row)? {
                Member {
                    of: Side::Class,
                    ..sought
                }
            } else {
                sought
            };
            let mut held = self.held(&of, sought, &at)?.leads;
            self.beside_what_is_given(&mut held, &of, sought, &at)?;
            let doubt = held.missing.iter().map(|missing| missing.gap.clone());
            let doubt: Vec<_> = doubt
                .chain(held.choice().map(|reason| at.gap(reason, None)))
                .collect();
            leads.extend(held.found);
            for lead in &mut leads {
                lead.trail.gaps.extend(doubt.iter().cloned());
            }
        }
        for lead in &mut leads {
            let at = Spot::of_declaration(&lead.row);
            let step = self.step(&at, StepKind::Member, Some(&lead.row), Origin::Declared);
            lead.trail.steps.push(step);
            lead.trail.by_name_of(&lead.row);
        }
        Ok(leads)
    }
}

/// Whether a declaration is a member that one of a type below can stand in the place of.
pub(crate) fn is_member_to_fulfil(row: &DeclarationRow) -> bool {
    match row.declaration.kind {
        DeclarationKind::Method => true,
        // A field and a method of one space fulfil each other.
        DeclarationKind::Field => share_names(&row.file.language),
        DeclarationKind::Type
        | DeclarationKind::Interface
        | DeclarationKind::Trait
        | DeclarationKind::Enum
        | DeclarationKind::Alias
        | DeclarationKind::Variant
        | DeclarationKind::Function
        | DeclarationKind::Constant
        | DeclarationKind::Module
        | DeclarationKind::Implementation
        | DeclarationKind::Other => false,
    }
}

impl Below {
    fn type_name(&self) -> Option<String> {
        let row = self.row.as_ref().or(self.block.as_ref())?;
        Some(row.declaration.name.clone())
    }

    fn is_for_tests(&self) -> bool {
        self.row
            .iter()
            .chain(&self.block)
            .any(|row| row.declaration.test)
    }
}

impl Choice {
    /// Takes in another type for which the same definition runs.
    fn join(&mut self, other: Self, is_for_tests: bool) {
        self.types.extend(other.types);
        self.test = is_for_tests || (self.test && other.test);
        if other.way.weakness() < self.way.weakness() {
            self.way = other.way;
        }
    }

    fn told(self, own: &BTreeSet<Condition>, evidence: Vec<Evidence>) -> Implementation {
        let mut names: Vec<String> = self.types.iter().take(MOST_TOLD).cloned().collect();
        if self.types.len() > MOST_TOLD {
            names.push(format!("{} more", self.types.len() - MOST_TOLD));
        }
        let beyond: Vec<&str> = self
            .way
            .conditions_beyond(own)
            .into_iter()
            .map(Condition::as_str)
            .collect();
        let mut chosen_by = format!("a value of type {}", names.join(" or "));
        if !beyond.is_empty() {
            chosen_by = format!("{chosen_by}, compiled under {}", beyond.join(", "));
        }
        Implementation {
            declaration: DeclarationRow::clone(&self.row),
            test: self.test,
            chosen_by,
            confidence: confidence(self.way.is_firm() && beyond.is_empty()),
            evidence,
        }
    }
}
