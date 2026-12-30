//! Which variables each function changes, and where.
//!
//! What is done to names is noted in the order of the text while the names are learned, and is then
//! held against the blocks that they are seen from.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use super::captures::{Captures, Capturing};
use super::{Binding, BindingId, Kind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::typescript) enum Change {
    One(BindingId),
    /// Any variable there is.
    All,
}

/// What each function changes, by its node, in the order of the text.
#[derive(Debug, Default)]
pub(super) struct Changes(HashMap<usize, Vec<(usize, Change)>>);

/// Something that is done to a name.
#[derive(Debug, Clone, Copy)]
pub(super) enum Event<'t> {
    /// It is given the value of its declaration, which may run again.
    Given(&'t str, usize),
    Changed(&'t str, usize),
    AllChanged(usize),
    Used(&'t str),
}

/// What happens on the way through the text.
#[derive(Debug, Clone, Copy)]
enum Step<'t> {
    /// A block begins, with its node, and with whether it is a function that can run before its line
    /// is reached. None for what is no function.
    Enter(usize, Option<bool>),
    Leave,
    Done(Event<'t>),
}

/// The way through the text, as far as it matters to what variables hold.
#[derive(Debug, Default)]
pub(super) struct Steps<'t>(Vec<Step<'t>>);

impl<'t> Steps<'t> {
    pub(super) fn enter(&mut self, node: usize, function: Option<bool>) {
        self.0.push(Step::Enter(node, function));
    }

    pub(super) fn leave(&mut self) {
        self.0.push(Step::Leave);
    }

    pub(super) fn note(&mut self, event: Event<'t>) {
        self.0.push(Step::Done(event));
    }

    /// Holds what is done to names against the blocks that they are seen from.
    pub(super) fn settle(
        self,
        bindings: &mut [Binding<'t>],
        blocks: &HashMap<usize, Vec<BindingId>>,
    ) -> (Changes, Captures) {
        let mut settling = Settling {
            bindings,
            blocks,
            seen: HashMap::new(),
            entered: Vec::new(),
            functions: Vec::new(),
            changes: Changes::default(),
            capturing: Capturing::default(),
        };
        for step in self.0 {
            match step {
                Step::Enter(node, function) => settling.enter(node, function),
                Step::Leave => settling.leave(),
                Step::Done(event) => settling.meet(event),
            }
        }
        for changes in settling.changes.0.values_mut() {
            changes.sort_by_key(|(at, _)| *at);
        }
        (settling.changes, settling.capturing.finish())
    }
}

/// The way through the text a second time, when all names are known.
struct Settling<'t, 'o> {
    bindings: &'o mut [Binding<'t>],
    blocks: &'o HashMap<usize, Vec<BindingId>>,
    /// What each name stands for here, the innermost last.
    seen: HashMap<&'t str, Vec<BindingId>>,
    entered: Vec<(usize, Option<bool>)>,
    functions: Vec<usize>,
    changes: Changes,
    capturing: Capturing,
}

impl<'t> Settling<'t, '_> {
    fn enter(&mut self, node: usize, function: Option<bool>) {
        self.entered.push((node, function));
        if let Some(can_run_early) = function {
            self.functions.push(node);
            if can_run_early {
                self.capturing.enter(self.functions.len(), node);
            }
        }
        for id in self.blocks.get(&node).into_iter().flatten() {
            if let Some(own) = self.bindings.get(*id).filter(|own| own.is_value()) {
                self.seen.entry(own.name).or_default().push(*id);
            }
        }
    }

    fn leave(&mut self) {
        let Some((node, function)) = self.entered.pop() else {
            return;
        };
        if function.is_some() {
            self.capturing.leave(self.functions.len());
            self.functions.pop();
        }
        for id in self.blocks.get(&node).into_iter().flatten() {
            if let Some(own) = self.bindings.get(*id).filter(|own| own.is_value())
                && let Some(own) = self.seen.get_mut(own.name)
            {
                own.pop();
            }
        }
    }

    fn meet(&mut self, event: Event<'t>) {
        match event {
            Event::Given(name, at) => self.give(name, at, false),
            Event::Changed(name, at) => self.give(name, at, true),
            Event::AllChanged(at) => self.note(at, Change::All),
            Event::Used(name) => {
                let id = self.nearest(name);
                let own = id.and_then(|id| Some((id, self.bindings.get(id)?)));
                if let Some((id, own)) = own
                    && matches!(own.kind, Kind::Variable)
                {
                    self.capturing.name(id, own.depth);
                }
            }
        }
    }

    fn nearest(&self, name: &str) -> Option<BindingId> {
        self.seen.get(name)?.last().copied()
    }

    /// Notes that a name is given a value, which is another one than that of its declaration or not.
    fn give(&mut self, name: &str, at: usize, is_other: bool) {
        let Some(id) = self.nearest(name) else { return };
        let Some(own) = self.bindings.get_mut(id) else {
            return;
        };
        own.is_changed |= is_other;
        own.is_shared |= own.depth != self.functions.len();
        self.note(at, Change::One(id));
    }

    fn note(&mut self, at: usize, change: Change) {
        if let Some(function) = self.functions.last() {
            let own = self.changes.0.entry(*function).or_default();
            own.push((at, change));
        }
    }
}

impl Changes {
    /// What a function changes within a part of the text, each once. A variable that only this part
    /// sees is left out.
    pub(super) fn within(
        &self,
        function: usize,
        range: &Range<usize>,
        bindings: &[Binding<'_>],
    ) -> Vec<Change> {
        let changes = self.0.get(&function);
        let changes = changes.map(Vec::as_slice).unwrap_or_default();
        let first = changes.partition_point(|(at, _)| *at < range.start);
        let mut met = HashSet::new();
        changes
            .iter()
            .skip(first)
            .take_while(|(at, _)| *at < range.end)
            .map(|(_, change)| *change)
            .filter(|change| met.insert(*change))
            .filter(|change| match change {
                Change::One(id) => bindings
                    .get(*id)
                    .is_some_and(|own| own.seen.start < range.start || own.seen.end > range.end),
                Change::All => true,
            })
            .collect()
    }
}
