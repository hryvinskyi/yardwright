//! From which tests calls lead to the start of a walk.

use std::collections::{BTreeMap, VecDeque};

use yw_code_model::answer::{Node, NodeKey, RelatedTest, ViewSide};
use yw_code_model::evidence::Evidence;

use crate::view::Joint;

/// A definition in one of the states that a walk goes through.
type Point = (ViewSide, NodeKey);

/// One step of a chain of calls towards a start of the walk.
#[derive(Clone)]
struct Step {
    to: Point,
    evidence: Option<Evidence>,
}

/// The calls that a walk has met, and from where they lead to its starts.
#[derive(Default)]
pub(crate) struct Chains {
    starts: BTreeMap<Point, Node>,
    /// The tests that call something.
    tests: BTreeMap<Point, Node>,
    /// Who leads to each definition.
    callers: BTreeMap<Point, Vec<(Point, Option<Evidence>)>>,
    /// The next step from a definition towards each start that it leads to.
    ways: BTreeMap<Point, BTreeMap<Point, Step>>,
}

impl Chains {
    pub fn start(&mut self, side: ViewSide, node: Node) {
        self.starts.insert((side, node.key.clone()), node);
    }

    /// Takes in what leads towards a start, and gives the tests of which it is known only now that
    /// they lead to one, each with the start.
    pub fn join(&mut self, side: ViewSide, joint: &Joint) -> Vec<(RelatedTest, Vec<Node>)> {
        let (other, own) = if joint.comes_from_other {
            (&joint.from, &joint.to)
        } else {
            (&joint.to, &joint.from)
        };
        let from = (side, other.key.clone());
        let to = (side, own.key.clone());
        let is_test_now = joint.is_a_call()
            && other.test
            && self.tests.insert(from.clone(), other.clone()).is_none();
        let evidence = joint.evidence.first().cloned();
        let callers = self.callers.entry(to.clone()).or_default();
        callers.push((from.clone(), evidence.clone()));

        let mut found = Vec::new();
        if is_test_now {
            // The ways that something else than a call has opened count from its first call on.
            for (start, step) in self.ways.get_mut(&from).into_iter().flatten() {
                if step.to == to {
                    step.evidence.clone_from(&evidence);
                }
                found.push((from.clone(), start.clone()));
            }
        }
        let mut waiting = VecDeque::from([(from, Step { to, evidence })]);
        while let Some((from, step)) = waiting.pop_front() {
            let new = self.new_starts(&from, &step.to);
            if new.is_empty() {
                continue;
            }
            let ways = self.ways.entry(from.clone()).or_default();
            for start in new {
                ways.insert(start.clone(), step.clone());
                found.push((from.clone(), start));
            }
            for (caller, evidence) in self.callers.get(&from).into_iter().flatten() {
                let step = Step {
                    to: from.clone(),
                    evidence: evidence.clone(),
                };
                waiting.push_back((caller.clone(), step));
            }
        }
        found
            .into_iter()
            .filter_map(|(test, start)| self.related(&test, &start))
            .collect()
    }

    /// The starts to which one definition leads through another and did not lead before.
    fn new_starts(&self, from: &Point, through: &Point) -> Vec<Point> {
        let known = self.ways.get(from);
        let is_new = |start: &&Point| {
            *start != from && !known.is_some_and(|known| known.contains_key(*start))
        };
        let itself = self.starts.get_key_value(through).map(|(start, _)| start);
        let behind = self.ways.get(through).into_iter().flat_map(BTreeMap::keys);
        itself
            .into_iter()
            .chain(behind)
            .filter(is_new)
            .cloned()
            .collect()
    }

    fn related(&self, test: &Point, start: &Point) -> Option<(RelatedTest, Vec<Node>)> {
        let nodes = vec![
            self.tests.get(test)?.clone(),
            self.starts.get(start)?.clone(),
        ];
        let mut evidence = Vec::new();
        let mut at = test;
        while at != start {
            let step = self.ways.get(at)?.get(start)?;
            evidence.extend(step.evidence.clone());
            at = &step.to;
        }
        let test = RelatedTest {
            of: start.1.clone(),
            test: Some(test.1.clone()),
            name: None,
            observed: false,
            evidence,
        };
        Some((test, nodes))
    }
}
