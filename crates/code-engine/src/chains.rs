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

/// A link that leads to a definition.
#[derive(Clone)]
struct Caller {
    from: Point,
    evidence: Option<Evidence>,
    is_call: bool,
}

/// The links that a walk has met, and from where they lead to its starts.
#[derive(Default)]
pub(crate) struct Chains {
    starts: BTreeMap<Point, Node>,
    /// The tests that call something.
    tests: BTreeMap<Point, Node>,
    /// Who leads to each definition.
    callers: BTreeMap<Point, Vec<Caller>>,
    /// The next step from a definition towards each start that it leads to.
    ways: BTreeMap<Point, BTreeMap<Point, Step>>,
    /// The first call of a test towards each start to which its calls lead. What a test only
    /// mentions, it may never run.
    called: BTreeMap<Point, BTreeMap<Point, Step>>,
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
        if joint.is_a_call() && other.test {
            self.tests.insert(from.clone(), other.clone());
        }
        let caller = Caller {
            from,
            evidence: joint.evidence.first().cloned(),
            is_call: joint.is_a_call(),
        };
        let callers = self.callers.entry(to.clone()).or_default();
        callers.push(caller.clone());

        let mut found = Vec::new();
        let mut waiting = VecDeque::from([(caller, to)]);
        while let Some((caller, to)) = waiting.pop_front() {
            let from = caller.from;
            let step = Step {
                to,
                evidence: caller.evidence,
            };
            // A test that calls itself gets nowhere by that.
            if caller.is_call && from != step.to && self.tests.contains_key(&from) {
                let new = self.new_starts(&self.called, &from, &step.to);
                let called = self.called.entry(from.clone()).or_default();
                for start in new {
                    called.insert(start.clone(), step.clone());
                    found.push((from.clone(), start));
                }
            }
            let new = self.new_starts(&self.ways, &from, &step.to);
            if new.is_empty() {
                continue;
            }
            let ways = self.ways.entry(from.clone()).or_default();
            ways.extend(new.into_iter().map(|start| (start, step.clone())));
            for caller in self.callers.get(&from).into_iter().flatten() {
                waiting.push_back((caller.clone(), from.clone()));
            }
        }
        found
            .into_iter()
            .filter_map(|(test, start)| self.related(&test, &start))
            .collect()
    }

    /// The starts to which one definition leads through another and that are not among those known
    /// of it.
    fn new_starts(
        &self,
        known: &BTreeMap<Point, BTreeMap<Point, Step>>,
        from: &Point,
        through: &Point,
    ) -> Vec<Point> {
        let known = known.get(from);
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
        let mut step = self.called.get(test)?.get(start)?;
        let mut evidence = Vec::from_iter(step.evidence.clone());
        while step.to != *start {
            step = self.ways.get(&step.to)?.get(start)?;
            evidence.extend(step.evidence.clone());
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
