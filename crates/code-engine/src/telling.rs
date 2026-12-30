//! One part of an answer, cut out of the fixed sequence of everything that the whole answer tells.
//!
//! The sequence is made of definitions that are gone through, and of what is told of each. It is
//! gone through from its start for every part: what stands before the cursor was told by the parts
//! before this one and is only counted.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use yw_code_model::answer::{
    Change, Consumer, Cursor, Implementation, Node, NodeKey, PathBetween, RelatedTest, Root,
};
use yw_code_model::evidence::Confidence;
use yw_code_model::gaps::{Gap, StopReason};
use yw_code_model::reader::Budget;

use crate::error::EngineError;
use crate::limits::Limits;
use crate::proof::each_once;

/// The most definitions that a walk as a whole goes to.
pub(crate) const MOST_VISITED: usize = 5000;

/// The budget of a part. It is not asked before the part has come further than the one before it:
/// otherwise an answer whose every part has little time would never end.
pub(crate) struct Patience<'a> {
    budget: &'a dyn Budget,
    has_begun: &'a Cell<bool>,
}

/// One thing that an answer tells, with the definitions that it names.
pub(crate) struct Piece {
    pub what: Told,
    pub nodes: Vec<Node>,
    pub gaps: Vec<Gap>,
}

pub(crate) enum Told {
    /// Something was looked at, and there is nothing to say of it but what is not known.
    Nothing,
    Root(Root),
    Change(Box<Change>),
    Link(Box<Consumer>),
    Implementation(Implementation, Confidence),
    Test(RelatedTest),
    Path(PathBetween),
}

/// What a part tells, in the order of the sequence.
#[derive(Default)]
pub(crate) struct Part {
    pub roots: Vec<Root>,
    pub changes: Vec<Change>,
    pub links: Vec<Consumer>,
    pub implementations: Vec<(Implementation, Confidence)>,
    pub tests: Vec<RelatedTest>,
    pub paths: Vec<PathBetween>,
    pub nodes: BTreeMap<NodeKey, Node>,
    pub gaps: Vec<Gap>,
}

/// How a part ended.
pub(crate) struct Ending {
    pub reason: Option<StopReason>,
    /// Where the next part begins; none when nothing is left that a next part could tell.
    pub next: Option<Cursor>,
}

pub(crate) struct Telling<'t> {
    limits: Limits,
    /// The most definitions that the walk goes to.
    most: usize,
    has_begun: &'t Cell<bool>,
    from: Cursor,
    at: Cursor,
    /// How long the part is.
    size: usize,
    is_empty: bool,
    heads: usize,
    reached: usize,
    visited: BTreeSet<NodeKey>,
    /// What this part or one before it has shown.
    shown: BTreeSet<NodeKey>,
    known_gaps: BTreeSet<Gap>,
    /// The limit that left something out which no next part tells.
    noted: Option<StopReason>,
    is_over: bool,
    pub part: Part,
}

impl<'a> Patience<'a> {
    pub const fn new(budget: &'a dyn Budget, has_begun: &'a Cell<bool>) -> Self {
        Self { budget, has_begun }
    }
}

impl Budget for Patience<'_> {
    fn stop(&self) -> Option<StopReason> {
        if self.has_begun.get() {
            self.budget.stop()
        } else {
            None
        }
    }
}

impl Piece {
    pub const fn of(what: Told, nodes: Vec<Node>) -> Self {
        Self {
            what,
            nodes,
            gaps: Vec::new(),
        }
    }

    pub const fn gaps(gaps: Vec<Gap>) -> Self {
        Self {
            what: Told::Nothing,
            nodes: Vec::new(),
            gaps,
        }
    }

    const fn is_nothing(&self) -> bool {
        matches!(self.what, Told::Nothing) && self.nodes.is_empty() && self.gaps.is_empty()
    }
}

impl<'t> Telling<'t> {
    /// A part that begins behind a cursor. `size` is the length of the answer without its result.
    pub fn new(
        limits: Limits,
        most: usize,
        from: Cursor,
        size: usize,
        has_begun: &'t Cell<bool>,
    ) -> Self {
        Self {
            limits,
            most,
            has_begun,
            from,
            at: Cursor { nodes: 0, links: 0 },
            size,
            is_empty: true,
            heads: 0,
            reached: 0,
            visited: BTreeSet::new(),
            shown: BTreeSet::new(),
            known_gaps: BTreeSet::new(),
            noted: None,
            is_over: false,
            part: Part::default(),
        }
    }

    pub const fn depth(&self) -> u32 {
        self.limits.depth()
    }

    /// The most definitions that a walk goes to.
    pub const fn most(&self) -> usize {
        self.most
    }

    /// Counts a definition that the walk goes to, and ends the walk when it has seen too many.
    pub fn visit(&mut self, key: &NodeKey) -> Result<(), EngineError> {
        if self.visited.contains(key) {
            return Ok(());
        }
        if self.visited.len() >= self.most {
            self.is_over = true;
            return Err(EngineError::Stopped(StopReason::Nodes));
        }
        self.visited.insert(key.clone());
        Ok(())
    }

    /// Goes past something of which there is nothing to say.
    pub fn step(&mut self) -> Result<(), EngineError> {
        self.tell(Piece::gaps(Vec::new()))
    }

    /// Tells the next thing of the sequence, or ends the part when it has no room for it.
    pub fn tell(&mut self, mut piece: Piece) -> Result<(), EngineError> {
        piece.gaps = each_once(std::mem::take(&mut piece.gaps));
        piece.gaps.retain(|gap| !self.known_gaps.contains(gap));
        if self.is_replaying() {
            self.at.links += 1;
            self.remember(&piece);
            return Ok(());
        }
        let is_head = matches!(piece.what, Told::Root(_) | Told::Change(_));
        let mut keys = BTreeSet::new();
        let (mut new, mut size) = (0, length_of(&piece));
        for node in &piece.nodes {
            if keys.insert(&node.key) && !self.part.nodes.contains_key(&node.key) {
                size += length(node);
                new += usize::from(!self.shown.contains(&node.key));
            }
        }
        let (heads, reached) = if is_head { (1, 0) } else { (0, new) };
        if !self.is_empty && !piece.is_nothing() {
            let most = self.limits.nodes();
            let is_full = (heads > 0 && self.heads + heads > most)
                || (reached > 0 && self.reached + reached > most);
            if is_full {
                return Err(EngineError::Stopped(StopReason::Nodes));
            }
            if self.size.saturating_add(size) > self.limits.bytes() {
                return Err(EngineError::Stopped(StopReason::Size));
            }
        }
        self.is_empty &= piece.is_nothing();
        self.heads += heads;
        self.reached += reached;
        self.size = self.size.saturating_add(size);
        self.at.links += 1;
        self.has_begun.set(true);
        self.remember(&piece);
        self.part.add(piece);
        Ok(())
    }

    /// Says that all is told of the definition that was gone through.
    pub fn finish(&mut self) {
        self.at = Cursor {
            nodes: self.at.nodes + 1,
            links: 0,
        };
        if !self.is_replaying() && self.at != self.from {
            self.has_begun.set(true);
        }
    }

    /// Notes a limit that leaves something out which no next part tells.
    pub fn note(&mut self, reason: StopReason) {
        self.noted.get_or_insert(reason);
    }

    /// How the part ended, when the walk ended so.
    pub fn ending(&self, walked: Result<(), EngineError>) -> Result<Ending, EngineError> {
        match walked {
            Ok(()) => Ok(Ending {
                reason: self.noted,
                next: None,
            }),
            Err(EngineError::Stopped(reason)) => Ok(Ending {
                reason: Some(reason),
                next: (!self.is_over).then_some(self.at),
            }),
            Err(error) => Err(error),
        }
    }

    fn is_replaying(&self) -> bool {
        (self.at.nodes, self.at.links) < (self.from.nodes, self.from.links)
    }

    fn remember(&mut self, piece: &Piece) {
        self.known_gaps.extend(piece.gaps.iter().cloned());
        let keys = piece.nodes.iter().map(|node| node.key.clone());
        self.shown.extend(keys);
    }
}

impl Part {
    fn add(&mut self, piece: Piece) {
        for node in piece.nodes {
            self.nodes.entry(node.key.clone()).or_insert(node);
        }
        self.gaps.extend(piece.gaps);
        match piece.what {
            Told::Nothing => {}
            Told::Root(root) => self.roots.push(root),
            Told::Change(change) => self.changes.push(*change),
            Told::Link(link) => self.links.push(*link),
            Told::Implementation(one, confidence) => self.implementations.push((one, confidence)),
            Told::Test(test) => self.tests.push(test),
            Told::Path(path) => self.paths.push(path),
        }
    }

    /// Puts what the part tells into the order in which it is read: the nearest first, inside one
    /// distance the surest, then production before tests and the same package before others.
    pub fn sort(&mut self) {
        let nodes = &self.nodes;
        let is_for_tests = |key: &NodeKey| nodes.get(key).is_some_and(|node| node.test);
        let package = |key: &NodeKey| nodes.get(key).and_then(|node| node.package.as_deref());
        self.links.sort_by_cached_key(|consumer| {
            let link = &consumer.link;
            (
                (!consumer.broken, link.distance(), link.confidence()),
                is_for_tests(link.from()) || is_for_tests(link.to()),
                package(link.from()) != package(link.to()),
                (link.path().clone(), link.at(), link.to().clone()),
                (link.from().clone(), link.relation(), consumer.side),
            )
        });
        self.implementations
            .sort_by_cached_key(|(one, confidence)| {
                (
                    *confidence,
                    is_for_tests(&one.implementation),
                    package(&one.implementation) != package(&one.contract),
                    one.implementation.clone(),
                    one.contract.clone(),
                )
            });
        self.tests.sort_by_cached_key(|one| {
            (
                !one.observed,
                one.evidence.len(),
                one.name.clone(),
                one.test.clone(),
                one.of.clone(),
            )
        });
        self.gaps.sort();
    }

    /// The definitions, in the order of their addresses.
    pub fn sorted_nodes(&mut self) -> Vec<Node> {
        let mut nodes: Vec<Node> = std::mem::take(&mut self.nodes).into_values().collect();
        nodes.sort_by(|one, other| one.address.cmp(&other.address));
        nodes
    }
}

/// How long a piece is without its definitions.
fn length_of(piece: &Piece) -> usize {
    let what = match &piece.what {
        Told::Nothing => 0,
        Told::Root(root) => length(root),
        Told::Change(change) => length(change),
        Told::Link(link) => length(link),
        Told::Implementation(one, _) => length(one),
        Told::Test(test) => length(test),
        Told::Path(path) => length(path),
    };
    piece
        .gaps
        .iter()
        .map(length)
        .fold(what, usize::saturating_add)
}

/// How long a value is as JSON, with the comma behind it. What cannot be written fits nowhere.
pub(crate) fn length<T: Serialize>(value: &T) -> usize {
    serde_json::to_vec(value).map_or(usize::MAX, |written| written.len() + 1)
}
