//! One state of the code as a walk goes through it: definitions as an answer shows them, and what
//! joins them.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use yw_code_model::answer::{Address, Link, LinkParts, Node, ViewSide};
use yw_code_model::digest::Digest;
use yw_code_model::evidence::{Confidence, Evidence, Relation, StepKind};
use yw_code_model::facts::DeclarationKind;
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{RelativePath, RepositoryId};
use yw_code_model::packages::Package;
use yw_code_model::place::{Place, Site, Span};
use yw_code_model::reader::{
    Budget, DeclarationRow, GraphReader, ReferenceRow, Resolution, SourceFile, SymbolId,
};
use yw_code_model::terms::Origin;

use crate::engine::{Engine, Implementation, Use};
use crate::error::EngineError;
use crate::evaluation::Spot;
use crate::hidden::{unexplained, unread};
use crate::packages::{package_of, stands_among_tests};
use crate::places::{leads_out, relation};
use crate::uses::Judged;
use crate::wanted::{Wanted, is_type};

/// What an answer calls the code of a file that stands in no definition.
const TOP_OF_FILE: &str = "<file>";

pub(crate) struct View<'v, R: GraphReader + ?Sized> {
    pub engine: Engine<'v, R>,
    pub side: ViewSide,
    /// Which of the repositories it is that a question goes through; 0 for the one it is asked of.
    pub member: usize,
    /// Whether what is not known has to say of which repository it is.
    is_one_of_several: bool,
    pub packages: Arc<[Package]>,
    replaced: RefCell<BTreeMap<SymbolId, Arc<[Implementation]>>>,
}

/// What stands at one place around a definition.
pub(crate) enum Met {
    Joint(Box<Joint>),
    /// It may have to do with the definition, for all that is known.
    Unknown(Vec<Gap>),
    Nothing,
}

/// How a definition is joined to another one.
pub(crate) struct Joint {
    pub from: Node,
    pub to: Node,
    pub relation: Relation,
    pub confidence: Confidence,
    pub at: Site,
    pub path: RelativePath,
    pub evidence: Vec<Evidence>,
    /// Whether the other one is what the link comes from.
    pub comes_from_other: bool,
    /// The other one, when it is a definition.
    pub other: Option<Arc<DeclarationRow>>,
    /// The repository that the other one is of.
    pub member: usize,
    /// What was not known on the way.
    pub gaps: Vec<Gap>,
    /// The use that joins them, if it is one.
    pub reference: Option<ReferenceRow>,
}

/// What is done with each thing that stands around a definition.
pub(crate) type Then<'t> = &'t mut dyn FnMut(Met) -> Result<(), EngineError>;

impl<'v, R: GraphReader + ?Sized> View<'v, R> {
    /// The state that a graph holds. `member` says which of the repositories it is, and
    /// `is_one_of_several` whether there are others.
    pub fn new(
        reader: &'v R,
        budget: &'v dyn Budget,
        side: ViewSide,
        (member, is_one_of_several): (usize, bool),
    ) -> Result<Self, EngineError> {
        let engine = Engine::new(reader, budget);
        let packages = engine.question().lookups.packages()?;
        Ok(Self {
            engine,
            side,
            member,
            is_one_of_several,
            packages,
            replaced: RefCell::new(BTreeMap::new()),
        })
    }

    pub fn repository(&self) -> &'v RepositoryId {
        &self.engine.reader().version().repository
    }

    /// Something that is not known, with the repository where there are several.
    pub fn signed(&self, mut gap: Gap) -> Gap {
        if self.is_one_of_several && gap.repository.is_none() {
            gap.repository = Some(self.repository().clone());
        }
        gap
    }

    pub fn all_signed(&self, gaps: Vec<Gap>) -> Vec<Gap> {
        gaps.into_iter().map(|gap| self.signed(gap)).collect()
    }

    pub fn address(&self, row: &DeclarationRow) -> Address {
        self.engine.question().address(row)
    }

    pub fn node(&self, row: &DeclarationRow) -> Node {
        self.engine.question().node(row, &self.packages)
    }

    /// The code of a file outside every definition, as an answer shows it.
    pub fn top_of(&self, file: &SourceFile) -> Result<Node, EngineError> {
        let row = self.engine.question().lookups.file(&file.path)?;
        let (facts, length) = row.map_or((file.content, 0), |row| (row.facts, row.lines.length()));
        let start = Site {
            span: Span::default(),
            place: Place { line: 1, column: 1 },
        };
        let address = Address {
            repository: self.repository().clone(),
            path: file.path.clone(),
            module: file.module.clone(),
            qualified: TOP_OF_FILE.to_owned(),
            site: start,
            extent: Span {
                start: 0,
                end: length,
            },
            digest: file.content,
        };
        Ok(Node {
            key: address.key(),
            address,
            kind: DeclarationKind::Module,
            test: stands_among_tests(&self.packages, &file.path),
            conditions: file.conditions.clone(),
            signature: Digest::of(TOP_OF_FILE.as_bytes()),
            body: facts,
            package: package_of(&self.packages, &file.path).map(|package| package.name.clone()),
        })
    }

    /// What may run in place of a definition.
    pub fn replacements(&self, row: &DeclarationRow) -> Result<Arc<[Implementation]>, EngineError> {
        if let Some(known) = self.replaced.borrow().get(&row.id()) {
            return Ok(Arc::clone(known));
        }
        let found: Arc<[Implementation]> = self.engine.replacements(row.id())?.into();
        let mut replaced = self.replaced.borrow_mut();
        replaced.insert(row.id(), Arc::clone(&found));
        Ok(found)
    }

    /// Everything that uses a definition, in the order of the places.
    pub fn each_use(&self, row: &Arc<DeclarationRow>, then: Then<'_>) -> Result<(), EngineError> {
        for place in self.engine.all_places(row)? {
            let met = match self.engine.judge(place, row)? {
                Judged::Use(one, confidence) => self.use_of(row, one, confidence)?,
                Judged::Unknown(one) => Met::Unknown(
                    place_unknown(&one.reference, &one.gaps)
                        .into_iter()
                        .collect(),
                ),
                Judged::Elsewhere => Met::Nothing,
            };
            then(met)?;
        }
        Ok(())
    }

    /// The definition that a place stands in, if it stands in one, and what an answer shows of it.
    pub fn user_at(
        &self,
        reference: &ReferenceRow,
    ) -> Result<(Node, Option<Arc<DeclarationRow>>), EngineError> {
        let source = match reference.source() {
            Some(id) => self.engine.question().lookups.declaration(id)?,
            None => None,
        };
        let node = match &source {
            Some(source) => self.node(source),
            None => self.top_of(&reference.file)?,
        };
        Ok((node, source))
    }

    fn use_of(
        &self,
        row: &DeclarationRow,
        one: Use,
        confidence: Confidence,
    ) -> Result<Met, EngineError> {
        let (from, source) = self.user_at(&one.reference)?;
        Ok(Met::Joint(Box::new(Joint {
            from,
            to: self.node(row),
            relation: one.relation,
            confidence,
            at: one.reference.reference.site,
            path: one.reference.file.path.clone(),
            evidence: in_order(one.evidence),
            comes_from_other: true,
            other: source,
            member: self.member,
            gaps: one.gaps,
            reference: Some(one.reference),
        })))
    }

    /// The definitions of this repository to which a reference of a definition leads. Gives whether
    /// there is one.
    pub fn each_target(
        &self,
        row: &Arc<DeclarationRow>,
        reference: &ReferenceRow,
        resolution: &Resolution,
        then: Then<'_>,
    ) -> Result<bool, EngineError> {
        let question = self.engine.question();
        let mut targets = Vec::new();
        for target in &resolution.targets {
            let found = question.lookups.declaration(target.symbol)?;
            targets.extend(found.map(|row| (self.address(&row), row, target)));
        }
        targets.sort_by(|(one, ..), (other, ..)| one.cmp(other));
        let leads_here = !targets.is_empty();
        let mut gaps = resolution.gaps.clone();
        for (_, target, resolved) in targets {
            then(Met::Joint(Box::new(Joint {
                from: self.node(row),
                to: self.node(&target),
                relation: relation(reference.reference.role, &target, resolved.confidence),
                confidence: resolved.confidence,
                at: reference.reference.site,
                path: reference.file.path.clone(),
                evidence: in_order(resolved.evidence.clone()),
                comes_from_other: false,
                other: Some(target),
                member: self.member,
                gaps: std::mem::take(&mut gaps),
                reference: Some(reference.clone()),
            })))?;
        }
        Ok(leads_here)
    }

    /// Everything that may run in place of a definition.
    pub fn each_replacement(
        &self,
        row: &Arc<DeclarationRow>,
        then: Then<'_>,
    ) -> Result<(), EngineError> {
        for one in self.replacements(row)?.iter() {
            let other = Arc::new(one.declaration.clone());
            then(Met::Joint(Box::new(self.fulfils(&other, row, one, true))))?;
        }
        Ok(())
    }

    /// Everything that a definition may run in place of.
    pub fn each_contract(
        &self,
        row: &Arc<DeclarationRow>,
        then: Then<'_>,
    ) -> Result<(), EngineError> {
        for contract in self.engine.contracts_above(row)? {
            let replacements = self.replacements(&contract)?;
            let own = replacements
                .iter()
                .find(|one| one.declaration.id() == row.id());
            if let Some(own) = own {
                let joint = self.fulfils(row, &contract, own, false);
                then(Met::Joint(Box::new(joint)))?;
            }
        }
        Ok(())
    }

    fn fulfils(
        &self,
        one: &Arc<DeclarationRow>,
        contract: &Arc<DeclarationRow>,
        by: &Implementation,
        comes_from_other: bool,
    ) -> Joint {
        Joint {
            from: self.node(one),
            to: self.node(contract),
            relation: Relation::Implements,
            confidence: by.confidence,
            at: one.declaration.site,
            path: one.file.path.clone(),
            evidence: by.evidence.clone(),
            comes_from_other,
            other: Some(Arc::clone(if comes_from_other { one } else { contract })),
            member: self.member,
            gaps: Vec::new(),
            reference: None,
        }
    }

    /// The files that hold the name of a definition where no reference covers it.
    pub fn where_it_is_hidden(&self, row: &DeclarationRow) -> Result<Vec<Gap>, EngineError> {
        let hidden = self.engine.hidden(row)?;
        let name = &row.declaration.name;
        let lookups = &self.engine.question().lookups;
        let mut gaps = Vec::new();
        for path in hidden.files {
            gaps.push(unexplained(lookups, name, path)?);
        }
        for path in hidden.unread {
            gaps.push(unread(lookups, name, path)?);
        }
        if hidden.more {
            gaps.push(Gap {
                detail: Some(format!(
                    "more files hold {name} where no reference covers it"
                )),
                ..Gap::new(GapReason::UnresolvedName)
            });
        }
        gaps.extend(hidden.unknown);
        Ok(gaps)
    }

    /// What holds a definition, and what it holds itself.
    pub fn each_relative(
        &self,
        row: &Arc<DeclarationRow>,
        then: Then<'_>,
    ) -> Result<(), EngineError> {
        let question = self.engine.question();
        if let Some(container) = row.declaration.container {
            let container = question.lookups.declaration(SymbolId {
                file: row.file.id,
                local: container,
            })?;
            for holder in self.types_of(container)? {
                then(self.defines(&holder, row, true)?)?;
            }
        }
        if !is_type(row.declaration.kind) {
            return Ok(());
        }
        let mut members = question.members_of_type(row)?;
        members.sort_by_cached_key(|member| self.address(member));
        for member in members {
            then(self.defines(row, &member, false)?)?;
        }
        Ok(())
    }

    /// Everything that a type holds, in the order of the places. A definition that is no type holds
    /// nothing of which this tells.
    pub fn each_member(
        &self,
        row: &Arc<DeclarationRow>,
        then: Then<'_>,
    ) -> Result<(), EngineError> {
        if !is_type(row.declaration.kind) {
            return Ok(());
        }
        let mut members = self.engine.question().members_of_type(row)?;
        members.sort_by_cached_key(|one| (one.file.path.clone(), one.declaration.site));
        for member in members {
            then(self.defines(row, &member, false)?)?;
        }
        Ok(())
    }

    /// The types whose members a declaration holds: itself, or those that a block is of.
    fn types_of(
        &self,
        holder: Option<Arc<DeclarationRow>>,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let Some(holder) = holder else {
            return Ok(Vec::new());
        };
        let Some(target) = &holder.declaration.target else {
            return Ok(vec![holder]);
        };
        let at = Spot::of_declaration(&holder);
        let mut leads = self.engine.question().lead(target, &at, Wanted::Type)?;
        leads.merge();
        let mut types: Vec<_> = leads.found.into_iter().map(|lead| lead.row).collect();
        types.sort_by_cached_key(|row| self.address(row));
        Ok(types)
    }

    fn defines(
        &self,
        holder: &Arc<DeclarationRow>,
        member: &Arc<DeclarationRow>,
        comes_from_other: bool,
    ) -> Result<Met, EngineError> {
        let at = Spot::of_declaration(member);
        let question = self.engine.question();
        let step = question.step(&at, StepKind::Member, Some(member), Origin::Declared);
        let evidence = question.chain(&[step], &[&holder.file, &member.file])?;
        Ok(Met::Joint(Box::new(Joint {
            from: self.node(holder),
            to: self.node(member),
            relation: Relation::Defines,
            confidence: Confidence::Proven,
            at: at.site,
            path: at.file.path.clone(),
            evidence,
            comes_from_other,
            other: Some(Arc::clone(if comes_from_other { holder } else { member })),
            member: self.member,
            gaps: Vec::new(),
            reference: None,
        })))
    }
}

impl Joint {
    pub const fn other_node(&self) -> &Node {
        if self.comes_from_other {
            &self.from
        } else {
            &self.to
        }
    }

    pub const fn is_a_call(&self) -> bool {
        matches!(self.relation, Relation::Calls | Relation::MayCall)
    }

    pub fn link(&self, distance: u32) -> Link {
        Link::new(LinkParts {
            from: self.from.key.clone(),
            to: self.to.key.clone(),
            relation: self.relation,
            confidence: self.confidence,
            at: self.at,
            path: self.path.clone(),
            evidence: self.evidence.clone(),
            distance,
        })
    }
}

/// The evidence in an order that no order of rows decides.
fn in_order(mut evidence: Vec<Evidence>) -> Vec<Evidence> {
    evidence.sort();
    evidence
}

/// Why it is not known where a place leads, said of the place itself.
pub(crate) fn place_unknown(reference: &ReferenceRow, gaps: &[Gap]) -> Option<Gap> {
    let gap = gaps.iter().min()?;
    let detail = gap.detail.clone();
    let detail = detail.or_else(|| Some(reference.reference.name.clone()));
    Some(Spot::of_reference(reference).gap(gap.reason, detail))
}

/// What is said of a name that leads to no definition here.
pub(crate) fn led_nowhere(reference: &ReferenceRow, resolution: &Resolution) -> Met {
    let outside = leads_out(resolution, &Spot::of_reference(reference));
    // Why a name leads outside says more than that nothing else is known of it.
    let away = resolution.gaps.iter();
    let away = away.filter(|gap| gap.reason == GapReason::ExternalPackage);
    let gap = place_unknown(reference, &away.cloned().collect::<Vec<_>>())
        .or_else(|| place_unknown(reference, &resolution.gaps))
        .or(outside);
    gap.map_or(Met::Nothing, |gap| Met::Unknown(vec![gap]))
}
