//! The walk away from some definitions along the uses of them and of what they use.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::answer::{Address, Consumer, Implementation, NodeKey, RelatedTest, ViewSide};
use yw_code_model::evidence::Relation;
use yw_code_model::gaps::{Gap, GapReason, StopReason};
use yw_code_model::names::RelativePath;
use yw_code_model::reader::{DeclarationRow, GraphReader, ReferenceRow, SymbolId};

use crate::chains::Chains;
use crate::error::EngineError;
use crate::evaluation::Spot;
use crate::telling::{Piece, Telling, Told};
use crate::view::{Met, View};
use crate::wanted::is_type;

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

/// Says whether a use of a changed definition is broken by the change.
pub(crate) type IsBroken<'w> =
    dyn Fn(ViewSide, SymbolId, &ReferenceRow) -> Result<bool, EngineError> + 'w;

pub(crate) struct Walk<'w, 't, R: GraphReader + ?Sized> {
    telling: &'w mut Telling<'t>,
    is_broken: &'w IsBroken<'w>,
    turns: BTreeMap<Turn, (&'w View<'w, R>, Arc<DeclarationRow>)>,
    queued: BTreeSet<(ViewSide, SymbolId, Way)>,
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
    pub fn new(telling: &'w mut Telling<'t>, is_broken: &'w IsBroken<'w>) -> Self {
        Self {
            telling,
            is_broken,
            turns: BTreeMap::new(),
            queued: BTreeSet::new(),
            links: BTreeSet::new(),
            chains: Chains::default(),
        }
    }

    /// Adds a definition that the walk starts from.
    pub fn start(&mut self, view: &'w View<'w, R>, row: &Arc<DeclarationRow>, way: Way) {
        if way == Way::Inwards {
            self.chains.start(view.side, view.node(row));
        }
        self.queue(view, row, way, 0);
    }

    fn queue(&mut self, view: &'w View<'w, R>, row: &Arc<DeclarationRow>, way: Way, distance: u32) {
        if self.queued.insert((view.side, row.id(), way)) {
            let turn = Turn {
                distance,
                side: view.side,
                address: view.address(row),
                way,
            };
            self.turns.insert(turn, (view, Arc::clone(row)));
        }
    }

    /// Goes from one definition to the next until all of them were gone through.
    pub fn run(mut self) -> Result<(), EngineError> {
        while let Some((turn, (view, row))) = self.turns.pop_first() {
            if turn.distance >= self.telling.depth() {
                self.telling.note(StopReason::Depth);
                break;
            }
            self.telling.visit(&turn.address.key())?;
            let mut doubts = Doubts::default();
            if turn.distance == 0 && turn.way == Way::Inwards {
                self.around_a_start(view, &row, &mut doubts)?;
            }
            let mut then = |met| self.take((view, &row), &turn, met, &mut doubts);
            match turn.way {
                Way::Inwards => {
                    view.each_contract(&row, &mut then)?;
                    view.each_use(&row, &mut then)?;
                    let hidden = view.where_it_is_hidden(&row)?;
                    self.telling.tell(Piece::gaps(doubts.first(hidden)))?;
                }
                Way::Outwards => view.each_used(&row, &mut then)?,
            }
            for gap in doubts.rest(&row) {
                self.telling.tell(Piece::gaps(vec![gap]))?;
            }
            self.telling.finish();
        }
        Ok(())
    }

    /// What is told of a definition only because the question is about it.
    fn around_a_start(
        &mut self,
        view: &'w View<'w, R>,
        row: &Arc<DeclarationRow>,
        doubts: &mut Doubts,
    ) -> Result<(), EngineError> {
        let mut gaps = view.engine.question().lookups.gaps_in(row)?;
        gaps.sort();
        self.telling.tell(Piece::gaps(doubts.first(gaps)))?;
        let node = view.node(row);
        for one in view.replacements(row)?.iter() {
            let other = view.node(&one.declaration);
            let told = Implementation {
                contract: node.key.clone(),
                implementation: other.key.clone(),
                chosen_by: Some(one.chosen_by.clone()),
                evidence: one.evidence.clone(),
            };
            let told = Told::Implementation(told, one.confidence);
            self.telling
                .tell(Piece::of(told, vec![node.clone(), other]))?;
        }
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
            self.telling.tell(Piece::gaps(vec![gap]))?;
        }
        Ok(())
    }

    fn take(
        &mut self,
        (view, row): (&'w View<'w, R>, &DeclarationRow),
        turn: &Turn,
        met: Met,
        doubts: &mut Doubts,
    ) -> Result<(), EngineError> {
        let mut joint = match met {
            Met::Nothing => return self.telling.step(),
            Met::Unknown(mut gaps) => {
                // That code uses other packages is told of the start only.
                gaps.retain(|gap| turn.distance == 0 || gap.reason != GapReason::ExternalPackage);
                return self.telling.tell(Piece::gaps(doubts.first(gaps)));
            }
            Met::Joint(joint) => joint,
        };
        // Who uses a contract does not use every type that fulfils it.
        let goes_on =
            turn.way == Way::Outwards || joint.comes_from_other || !is_type(row.declaration.kind);
        if let Some(other) = &joint.other
            && goes_on
        {
            self.telling.visit(&joint.other_node().key)?;
            self.queue(view, other, turn.way, turn.distance + 1);
        }
        let same = (
            view.side,
            (joint.from.key.clone(), joint.to.key.clone(), joint.relation),
            (joint.path.clone(), joint.at.span.start),
        );
        if self.links.insert(same) {
            let broken = match (&joint.reference, turn.distance) {
                (Some(reference), 0) if turn.way == Way::Inwards => {
                    (self.is_broken)(view.side, row.id(), reference)?
                }
                _ => false,
            };
            let gaps = doubts.first(std::mem::take(&mut joint.gaps));
            let consumer = Consumer {
                side: view.side,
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
        if turn.way == Way::Inwards && goes_on {
            for (test, nodes) in self.chains.join(view.side, &joint) {
                self.telling.tell(Piece::of(Told::Test(test), nodes))?;
            }
        }
        Ok(())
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
