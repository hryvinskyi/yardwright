//! The walk away from some definitions along the uses of them and of what they use.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::answer::{Address, Consumer, Implementation, NodeKey, RelatedTest, ViewSide};
use yw_code_model::evidence::Relation;
use yw_code_model::gaps::{Gap, GapReason, StopReason};
use yw_code_model::names::RelativePath;
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId};

use crate::chains::Chains;
use crate::error::EngineError;
use crate::evaluation::Spot;
use crate::fates::{Fate, FateOf};
use crate::telling::{Piece, Telling, Told};
use crate::view::{Joint, Met};
use crate::views::Sight;
use crate::wanted::is_type;
use crate::wires::unserved;

/// How many things that are not known are told one by one for each definition that is gone through.
/// The others are told by their number.
const MOST_DOUBTS: usize = 5;

/// The most runs of one definition that are told.
const MOST_RUNS: usize = 100;

/// Which links the walk follows from a definition. Behind one it goes on the same way: who else is
/// used by a user has nothing to do with the start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Way {
    /// To those who use it.
    Inwards,
    /// To what it uses.
    Outwards,
    /// To those whose use of it the change closed the way of. The definition itself is as it was,
    /// so that its other users are none of the change; behind the first step this is `Inwards`.
    Through,
}

/// When a definition is gone through: the nearest first, then in the order of the addresses.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Turn {
    distance: u32,
    side: ViewSide,
    address: Address,
    way: Way,
}

/// What makes a link the same one, whichever end the walk came to it from.
type SameLink = (ViewSide, (NodeKey, NodeKey, Relation), (RelativePath, u32));

pub(crate) struct Walk<'w, 't, R: GraphReader + ?Sized> {
    telling: &'w mut Telling<'t>,
    fate_of: &'w FateOf<'w>,
    turns: BTreeMap<Turn, (Sight<'w, R>, Arc<DeclarationRow>)>,
    queued: BTreeSet<(ViewSide, usize, SymbolId, Way)>,
    links: BTreeSet<SameLink>,
    chains: Chains,
}

/// What is not known around one definition, each thing once.
#[derive(Default)]
struct Doubts {
    seen: BTreeSet<Gap>,
    left: BTreeMap<GapReason, usize>,
}

impl<'w, 't, R: GraphReader + ?Sized> Walk<'w, 't, R> {
    pub fn new(telling: &'w mut Telling<'t>, fate_of: &'w FateOf<'w>) -> Self {
        Self {
            telling,
            fate_of,
            turns: BTreeMap::new(),
            queued: BTreeSet::new(),
            links: BTreeSet::new(),
            chains: Chains::default(),
        }
    }

    /// Adds a definition that the walk starts from.
    pub fn start(&mut self, sight: Sight<'w, R>, row: &Arc<DeclarationRow>, way: Way) {
        if way != Way::Outwards {
            self.chains.start(sight.side(), sight.node(row));
        }
        self.queue(sight, row, way, 0);
    }

    fn queue(&mut self, sight: Sight<'w, R>, row: &Arc<DeclarationRow>, way: Way, distance: u32) {
        let member = sight.view.member;
        if self.queued.insert((sight.side(), member, row.id(), way)) {
            let turn = Turn {
                distance,
                side: sight.side(),
                address: sight.view.address(row),
                way,
            };
            self.turns.insert(turn, (sight, Arc::clone(row)));
        }
    }

    /// Goes from one definition to the next until all of them were gone through.
    pub fn run(mut self) -> Result<(), EngineError> {
        while let Some((turn, (sight, row))) = self.turns.pop_first() {
            if turn.distance >= self.telling.depth() {
                self.telling.note(StopReason::Depth);
                break;
            }
            self.telling.visit(&turn.address.key())?;
            let mut doubts = Doubts::default();
            if turn.distance == 0 && turn.way == Way::Inwards {
                self.around_a_start(sight, &row, &mut doubts)?;
            }
            let mut then = |met| self.take((sight, &row), &turn, met, &mut doubts);
            match turn.way {
                Way::Inwards => {
                    sight.each_contract(&row, &mut then)?;
                    sight.each_use(&row, &mut then)?;
                    let hidden = sight.where_it_is_hidden(&row)?;
                    self.telling.tell(Piece::gaps(doubts.first(hidden)))?;
                }
                Way::Outwards => {
                    if turn.distance == 0 {
                        sight.each_member(&row, &mut then)?;
                    }
                    sight.each_used(&row, &mut then)?;
                }
                Way::Through => {
                    sight.each_use(&row, &mut then)?;
                    let hidden = sight.where_it_is_hidden(&row)?;
                    self.telling.tell(Piece::gaps(doubts.first(hidden)))?;
                }
            }
            for gap in doubts.rest(&row) {
                let gap = sight.view.signed(gap);
                self.telling.tell(Piece::gaps(vec![gap]))?;
            }
            self.telling.finish();
        }
        Ok(())
    }

    /// What is told of a definition only because the question is about it.
    fn around_a_start(
        &mut self,
        sight: Sight<'w, R>,
        row: &Arc<DeclarationRow>,
        doubts: &mut Doubts,
    ) -> Result<(), EngineError> {
        let view = sight.view;
        let mut gaps = view.all_signed(view.engine.question().lookups.gaps_in(row)?);
        gaps.extend(unserved(view, row)?);
        gaps.sort();
        self.telling.tell(Piece::gaps(doubts.first(gaps)))?;
        let node = view.node(row);
        for one in view.replacements(row)?.iter() {
            let other = view.node(&one.declaration);
            let told = Implementation {
                contract: node.key.clone(),
                implementation: other.key.clone(),
                chosen_by: Some(one.chosen_by.clone()),
                confidence: one.confidence,
                evidence: one.evidence.clone(),
            };
            let piece = Piece::of(Told::Implementation(told), vec![node.clone(), other]);
            self.telling.tell(piece)?;
        }
        let elsewhere = sight.elsewhere(row)?;
        for one in elsewhere.found {
            let other = sight.of(one.member).node(&one.by.declaration);
            let told = Implementation {
                contract: node.key.clone(),
                implementation: other.key.clone(),
                chosen_by: Some(one.by.chosen_by),
                confidence: one.by.confidence,
                evidence: one.by.evidence,
            };
            self.telling.tell(Piece {
                what: Told::Implementation(told),
                nodes: vec![node.clone(), other],
                gaps: doubts.first(one.gaps),
            })?;
        }
        self.telling
            .tell(Piece::gaps(doubts.first(elsewhere.open)))?;
        let lookups = view.engine.question().lookups;
        let mut runs = lookups.observations(row.id(), MOST_RUNS + 1)?;
        let has_more = runs.len() > MOST_RUNS;
        runs.truncate(MOST_RUNS);
        runs.sort_by(|one, other| {
            (&one.test, one.report, one.result).cmp(&(&other.test, other.report, other.result))
        });
        for run in runs {
            let test = RelatedTest {
                of: node.key.clone(),
                test: None,
                name: run.test.clone(),
                observed: true,
                evidence: vec![run.evidence()],
            };
            let piece = Piece::of(Told::Test(test), vec![node.clone()]);
            self.telling.tell(piece)?;
        }
        if has_more {
            let detail = format!("reports saw more than {MOST_RUNS} runs of it");
            let gap = Spot::of_declaration(row).gap(GapReason::TooManyFacts, Some(detail));
            let gap = view.signed(gap);
            self.telling.tell(Piece::gaps(vec![gap]))?;
        }
        Ok(())
    }

    fn take(
        &mut self,
        (sight, row): (Sight<'w, R>, &DeclarationRow),
        turn: &Turn,
        met: Met,
        doubts: &mut Doubts,
    ) -> Result<(), EngineError> {
        let mut joint = match met {
            Met::Nothing => return self.telling.step(),
            Met::Unknown(mut gaps) => {
                // That code uses what is not of the repository is told of the start only.
                gaps.retain(|gap| turn.distance == 0 || !gap.reason.leads_out());
                return self.telling.tell(Piece::gaps(doubts.first(gaps)));
            }
            Met::Joint(joint) => joint,
        };
        let fate = match (turn.way, turn.distance) {
            (Way::Inwards | Way::Through, 0) => (self.fate_of)(sight.side(), row, &joint)?,
            (Way::Inwards | Way::Outwards | Way::Through, _) => Fate::Same,
        };
        let next = match (turn.way, &fate) {
            (Way::Through, Fate::Same) => return self.telling.step(),
            (Way::Through, Fate::Unknown) => {
                let gap = sight.view.signed(way_unknown(row, &joint));
                return self.telling.tell(Piece::gaps(doubts.first(vec![gap])));
            }
            (Way::Through, Fate::Other | Fate::Broken | Fate::Open(_)) => Way::Inwards,
            (way @ (Way::Inwards | Way::Outwards), _) => way,
        };
        let broken = fate == Fate::Broken;
        if let Fate::Open(gaps) = fate {
            joint.gaps.extend(gaps);
        }
        // Who uses a contract does not use every type that fulfils it, and what a type holds is
        // told and not gone through.
        let goes_on = joint.relation != Relation::Defines
            && (turn.way == Way::Outwards
                || joint.comes_from_other
                || !is_type(row.declaration.kind));
        if let Some(other) = &joint.other
            && goes_on
        {
            self.telling.visit(&joint.other_node().key)?;
            self.queue(sight.of(joint.member), other, next, turn.distance + 1);
        }
        let same = (
            sight.side(),
            (joint.from.key.clone(), joint.to.key.clone(), joint.relation),
            (joint.path.clone(), joint.at.span.start),
        );
        if self.links.insert(same) {
            let gaps = doubts.first(std::mem::take(&mut joint.gaps));
            let consumer = Consumer {
                side: sight.side(),
                broken,
                link: joint.link(turn.distance + 1),
            };
            self.telling.tell(Piece {
                what: Told::Link(Box::new(consumer)),
                nodes: vec![joint.from.clone(), joint.to.clone()],
                gaps,
            })?;
        } else {
            self.telling.step()?;
        }
        if next == Way::Inwards && goes_on {
            for (test, nodes) in self.chains.join(sight.side(), &joint) {
                self.telling.tell(Piece::of(Told::Test(test), nodes))?;
            }
        }
        Ok(())
    }
}

/// What is said of a use that leads elsewhere now and of which only a build says where it led.
fn way_unknown(row: &DeclarationRow, joint: &Joint) -> Gap {
    let name = &row.qualified;
    Gap {
        path: Some(joint.path.clone()),
        site: Some(joint.at),
        detail: Some(format!(
            "a build led it to {name}, and nothing says through which files"
        )),
        ..Gap::new(GapReason::Other)
    }
}

impl Doubts {
    /// The gaps that are told one by one; the others are counted.
    fn first(&mut self, mut gaps: Vec<Gap>) -> Vec<Gap> {
        gaps.sort();
        gaps.retain(|gap| {
            if !self.seen.insert(gap.clone()) {
                return false;
            }
            let is_told = self.seen.len() <= MOST_DOUBTS;
            if !is_told {
                *self.left.entry(gap.reason).or_default() += 1;
            }
            is_told
        });
        gaps
    }

    /// How many more there are around a definition, by their reasons.
    fn rest(self, row: &DeclarationRow) -> Vec<Gap> {
        self.left
            .into_iter()
            .map(|(reason, count)| Gap {
                path: Some(row.file.path.clone()),
                detail: Some(format!("{count} more around {}", row.qualified)),
                ..Gap::new(reason)
            })
            .collect()
    }
}
